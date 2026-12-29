use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::core::{GUID, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, HWND, LPARAM};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetIfTable2, GAA_FLAG_SKIP_ANYCAST,
    GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
    IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowTextW, IsWindowVisible, SM_REMOTESESSION,
};

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---- Network throughput (bytes/sec) ----------------------------------------

struct NetTotals {
    rx: u64,
    tx: u64,
    at: Instant,
}

static NET_PREV: OnceLock<Mutex<Option<NetTotals>>> = OnceLock::new();

pub struct NetSpeed;

impl NetSpeed {
    /// Returns `(rx_bytes_per_sec, tx_bytes_per_sec)` across active non-loopback/non-tunnel adapters.
    pub fn sample() -> (f64, f64) {
        let mut rx_total = 0u64;
        let mut tx_total = 0u64;
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_err() || table.is_null() {
                return (0.0, 0.0);
            }
            let num = (*table).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), num);
            for r in rows {
                if r.OperStatus != IfOperStatusUp {
                    continue;
                }
                if r.Type == IF_TYPE_SOFTWARE_LOOPBACK || r.Type == IF_TYPE_TUNNEL {
                    continue;
                }
                // Filter virtual/filter miniports: keep hardware interfaces only
                if (r.InterfaceAndOperStatusFlags._bitfield & 1) == 0 {
                    continue;
                }
                rx_total = rx_total.saturating_add(r.InOctets);
                tx_total = tx_total.saturating_add(r.OutOctets);
            }
            FreeMibTable(table as *const c_void);
        }

        let now = Instant::now();
        let lock = NET_PREV.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().unwrap();
        let out = if let Some(ref prev) = *guard {
            let dt = now.duration_since(prev.at).as_secs_f64();
            if dt >= 0.25 && rx_total >= prev.rx && tx_total >= prev.tx {
                ((rx_total - prev.rx) as f64 / dt, (tx_total - prev.tx) as f64 / dt)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };
        *guard = Some(NetTotals {
            rx: rx_total,
            tx: tx_total,
            at: now,
        });
        out
    }

    pub fn format_rate(bps: f64) -> String {
        if bps < 1024.0 {
            format!("{:.0} B/s", bps.max(0.0))
        } else if bps < 1024.0 * 1024.0 {
            format!("{:.0} KB/s", bps / 1024.0)
        } else {
            format!("{:.1} MB/s", bps / (1024.0 * 1024.0))
        }
    }
}

// ---- Remote Desktop / Screen Capture detection -----------------------------

/// Returns true when the current interactive session is being viewed over Windows RDP
/// or an active Chrome Remote Desktop session.
pub fn is_remote_session_active() -> bool {
    unsafe {
        if GetSystemMetrics(SM_REMOTESESSION) != 0 {
            return true;
        }
        let mut my_session = 0u32;
        if ProcessIdToSessionId(GetCurrentProcessId(), &mut my_session) == 0 {
            return false;
        }

        // Check for active CRD desktop capture helper in the user's own session
        // (background idle remoting_host.exe lives in Session 0, so we require matching session ID).
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut pe = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut pe).is_ok() {
                loop {
                    let end = pe
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(pe.szExeFile.len());
                    let name = String::from_utf16_lossy(&pe.szExeFile[..end]).to_lowercase();
                    if name == "remoting_desktop.exe" || name == "remoting_host.exe" {
                        let mut proc_session = 0u32;
                        if ProcessIdToSessionId(pe.th32ProcessID, &mut proc_session) != 0
                            && proc_session == my_session
                        {
                            let _ = CloseHandle(snap);
                            return true;
                        }
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        // Also check for Chrome Remote Desktop's visible disconnect bar window.
        let mut found = false;
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 128];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                if title.contains("your desktop is currently shared")
                    || title == "chrome remote desktop"
                {
                    *(lparam.0 as *mut bool) = true;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut found as *mut bool as isize));
        found
    }
}

// ---- Network & Wi-Fi Sheet Data + wlanapi.dll FFI --------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetwork {
    pub ssid: String,
    pub profile_name: String,
    pub signal: u32, // 0..100
    pub secured: bool,
    pub connected: bool,
    pub saved: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkSnapshot {
    pub connected: bool,
    pub is_wifi: bool,
    pub adapter_name: String,
    pub ssid: String,
    pub ipv4: String,
    pub link_mbps: u64,
    pub has_wifi_iface: bool,
    pub wifi_iface_guid: Option<GUID>,
    pub networks: Vec<WifiNetwork>,
}

// Dynamic wlanapi.dll ABI definitions (Windows SDK wlanapi.h)
#[repr(C)]
struct WlanInterfaceInfo {
    interface_guid: GUID,
    description: [u16; 256],
    state: u32,
}

#[repr(C)]
struct WlanInterfaceInfoList {
    number_of_items: u32,
    index: u32,
    interface_info: [WlanInterfaceInfo; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Dot11Ssid {
    ssid_length: u32,
    ssid: [u8; 32],
}

#[repr(C)]
struct WlanAvailableNetwork {
    profile_name: [u16; 256],
    dot11_ssid: Dot11Ssid,
    dot11_bss_type: u32,
    number_of_bssids: u32,
    network_connectable: i32,
    not_connectable_reason: u32,
    number_of_phy_types: u32,
    dot11_phy_types: [u32; 8],
    more_phy_types: i32,
    wlan_signal_quality: u32,
    security_enabled: i32,
    default_auth_algorithm: u32,
    default_cipher_algorithm: u32,
    flags: u32,
    reserved: u32,
}

#[repr(C)]
struct WlanAvailableNetworkList {
    number_of_items: u32,
    index: u32,
    network: [WlanAvailableNetwork; 1],
}

#[repr(C)]
struct WlanProfileInfo {
    profile_name: [u16; 256],
    flags: u32,
}

#[repr(C)]
struct WlanProfileInfoList {
    number_of_items: u32,
    index: u32,
    profile_info: [WlanProfileInfo; 1],
}

#[repr(C)]
struct WlanConnectionParameters {
    connection_mode: u32, // 0 = wlan_connection_mode_profile
    profile: *const u16,
    dot11_ssid: *const Dot11Ssid,
    desired_bssid_list: *const c_void,
    dot11_bss_type: u32, // 1 = dot11_BSS_type_infrastructure
    flags: u32,
}

type FnWlanOpenHandle = unsafe extern "system" fn(u32, *mut c_void, *mut u32, *mut HANDLE) -> u32;
type FnWlanCloseHandle = unsafe extern "system" fn(HANDLE, *mut c_void) -> u32;
type FnWlanEnumInterfaces =
    unsafe extern "system" fn(HANDLE, *mut c_void, *mut *mut WlanInterfaceInfoList) -> u32;
type FnWlanGetAvailableNetworkList = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    u32,
    *mut c_void,
    *mut *mut WlanAvailableNetworkList,
) -> u32;
type FnWlanGetProfileList = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    *mut c_void,
    *mut *mut WlanProfileInfoList,
) -> u32;
type FnWlanConnect = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    *const WlanConnectionParameters,
    *mut c_void,
) -> u32;
type FnWlanDisconnect = unsafe extern "system" fn(HANDLE, *const GUID, *mut c_void) -> u32;
type FnWlanFreeMemory = unsafe extern "system" fn(*mut c_void);

struct WlanApi {
    open_handle: FnWlanOpenHandle,
    close_handle: FnWlanCloseHandle,
    enum_interfaces: FnWlanEnumInterfaces,
    get_available_network_list: FnWlanGetAvailableNetworkList,
    get_profile_list: FnWlanGetProfileList,
    connect: FnWlanConnect,
    disconnect: FnWlanDisconnect,
    free_memory: FnWlanFreeMemory,
}

static WLAN_API: OnceLock<Option<WlanApi>> = OnceLock::new();

fn wlan_api() -> Option<&'static WlanApi> {
    WLAN_API
        .get_or_init(|| unsafe {
            let name = to_wide("wlanapi.dll");
            let lib =
                LoadLibraryExW(PCWSTR(name.as_ptr()), HANDLE::default(), LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .ok()?;
            let p_open = GetProcAddress(lib, PCSTR(b"WlanOpenHandle\0".as_ptr()))?;
            let p_close = GetProcAddress(lib, PCSTR(b"WlanCloseHandle\0".as_ptr()))?;
            let p_enum = GetProcAddress(lib, PCSTR(b"WlanEnumInterfaces\0".as_ptr()))?;
            let p_avail = GetProcAddress(lib, PCSTR(b"WlanGetAvailableNetworkList\0".as_ptr()))?;
            let p_prof = GetProcAddress(lib, PCSTR(b"WlanGetProfileList\0".as_ptr()))?;
            let p_conn = GetProcAddress(lib, PCSTR(b"WlanConnect\0".as_ptr()))?;
            let p_disc = GetProcAddress(lib, PCSTR(b"WlanDisconnect\0".as_ptr()))?;
            let p_free = GetProcAddress(lib, PCSTR(b"WlanFreeMemory\0".as_ptr()))?;
            Some(WlanApi {
                open_handle: std::mem::transmute(p_open),
                close_handle: std::mem::transmute(p_close),
                enum_interfaces: std::mem::transmute(p_enum),
                get_available_network_list: std::mem::transmute(p_avail),
                get_profile_list: std::mem::transmute(p_prof),
                connect: std::mem::transmute(p_conn),
                disconnect: std::mem::transmute(p_disc),
                free_memory: std::mem::transmute(p_free),
            })
        })
        .as_ref()
}

fn wide_buf_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub struct NetworkController;

impl NetworkController {
    pub fn snapshot_sync() -> NetworkSnapshot {
        let mut snap = NetworkSnapshot::default();
        Self::fill_ip_info(&mut snap);
        Self::fill_wlan_info(&mut snap);
        snap
    }

    fn fill_ip_info(snap: &mut NetworkSnapshot) {
        unsafe {
            let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
            let mut size = 16384u32;
            let mut buf = vec![0u8; size as usize];
            let res = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
            if res == 111 {
                // ERROR_BUFFER_OVERFLOW
                buf.resize(size as usize, 0);
                if GetAdaptersAddresses(
                    AF_INET.0 as u32,
                    flags,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                ) != 0
                {
                    return;
                }
            } else if res != 0 {
                return;
            }

            let mut best_priority = 0u8;
            let mut ptr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !ptr.is_null() {
                let a = &*ptr;
                if a.OperStatus == IfOperStatusUp
                    && a.IfType != IF_TYPE_SOFTWARE_LOOPBACK
                    && a.IfType != IF_TYPE_TUNNEL
                {
                    // Extract first IPv4 unicast address
                    let mut ip_str = String::new();
                    let mut ua = a.FirstUnicastAddress;
                    while !ua.is_null() {
                        let sa = (*ua).Address.lpSockaddr;
                        if !sa.is_null() && (*sa).sa_family == AF_INET {
                            let sin = &*(sa as *const SOCKADDR_IN);
                            let b = sin.sin_addr.S_un.S_un_b;
                            // Skip APIPA 169.254.x.x if another exists
                            if !(b.s_b1 == 169 && b.s_b2 == 254) {
                                ip_str = format!("{}.{}.{}.{}", b.s_b1, b.s_b2, b.s_b3, b.s_b4);
                                break;
                            }
                        }
                        ua = (*ua).Next;
                    }
                    if !ip_str.is_empty() {
                        let is_wifi = a.IfType == IF_TYPE_IEEE80211;
                        let is_eth = a.IfType == IF_TYPE_ETHERNET_CSMACD;
                        let prio = if is_eth {
                            3
                        } else if is_wifi {
                            2
                        } else {
                            1
                        };
                        if prio > best_priority {
                            best_priority = prio;
                            snap.connected = true;
                            snap.is_wifi = is_wifi;
                            snap.ipv4 = ip_str;
                            snap.adapter_name = a
                                .FriendlyName
                                .to_string()
                                .unwrap_or_else(|_| "Network".to_string());
                            snap.link_mbps = a.ReceiveLinkSpeed / 1_000_000;
                        }
                    }
                }
                ptr = a.Next;
            }
        }
    }

    fn fill_wlan_info(snap: &mut NetworkSnapshot) {
        let Some(api) = wlan_api() else {
            return;
        };
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if (api.open_handle)(2, std::ptr::null_mut(), &mut neg_ver, &mut client) != 0 {
                return;
            }

            let mut iface_list: *mut WlanInterfaceInfoList = std::ptr::null_mut();
            if (api.enum_interfaces)(client, std::ptr::null_mut(), &mut iface_list) == 0
                && !iface_list.is_null()
            {
                let count = (*iface_list).number_of_items as usize;
                let ifaces =
                    std::slice::from_raw_parts((*iface_list).interface_info.as_ptr(), count);
                if let Some(iface) = ifaces.first() {
                    snap.has_wifi_iface = true;
                    let guid = iface.interface_guid;
                    snap.wifi_iface_guid = Some(guid);

                    // Collect saved profile names
                    let mut saved_profiles = HashSet::new();
                    let mut prof_list: *mut WlanProfileInfoList = std::ptr::null_mut();
                    if (api.get_profile_list)(client, &guid, std::ptr::null_mut(), &mut prof_list)
                        == 0
                        && !prof_list.is_null()
                    {
                        let pcount = (*prof_list).number_of_items as usize;
                        let profs =
                            std::slice::from_raw_parts((*prof_list).profile_info.as_ptr(), pcount);
                        for p in profs {
                            let name = wide_buf_to_string(&p.profile_name);
                            if !name.is_empty() {
                                saved_profiles.insert(name);
                            }
                        }
                        (api.free_memory)(prof_list as *mut c_void);
                    }

                    // Collect available networks
                    let mut net_list: *mut WlanAvailableNetworkList = std::ptr::null_mut();
                    if (api.get_available_network_list)(
                        client,
                        &guid,
                        0,
                        std::ptr::null_mut(),
                        &mut net_list,
                    ) == 0
                        && !net_list.is_null()
                    {
                        let ncount = (*net_list).number_of_items as usize;
                        let nets =
                            std::slice::from_raw_parts((*net_list).network.as_ptr(), ncount);
                        let mut seen = HashSet::new();
                        let mut list = Vec::new();
                        for n in nets {
                            let slen = (n.dot11_ssid.ssid_length as usize).min(32);
                            let ssid =
                                String::from_utf8_lossy(&n.dot11_ssid.ssid[..slen]).trim().to_string();
                            if ssid.is_empty() {
                                continue;
                            }
                            let connected = (n.flags & 1) != 0; // WLAN_AVAILABLE_NETWORK_CONNECTED
                            let has_profile = (n.flags & 2) != 0; // WLAN_AVAILABLE_NETWORK_HAS_PROFILE
                            let prof = wide_buf_to_string(&n.profile_name);
                            let saved = has_profile
                                || (!prof.is_empty() && saved_profiles.contains(&prof))
                                || saved_profiles.contains(&ssid);

                            if connected {
                                snap.ssid = ssid.clone();
                                snap.is_wifi = true;
                                snap.connected = true;
                            }

                            if !seen.insert(ssid.clone()) {
                                // Upgrade existing entry if this duplicate is connected or stronger
                                if let Some(existing) =
                                    list.iter_mut().find(|w: &&mut WifiNetwork| w.ssid == ssid)
                                {
                                    if connected {
                                        existing.connected = true;
                                    }
                                    if n.wlan_signal_quality > existing.signal {
                                        existing.signal = n.wlan_signal_quality;
                                    }
                                    if saved && existing.profile_name.is_empty() {
                                        existing.saved = true;
                                        existing.profile_name =
                                            if !prof.is_empty() { prof } else { ssid.clone() };
                                    }
                                }
                                continue;
                            }

                            list.push(WifiNetwork {
                                profile_name: if !prof.is_empty() {
                                    prof
                                } else if saved {
                                    ssid.clone()
                                } else {
                                    String::new()
                                },
                                ssid,
                                signal: n.wlan_signal_quality.min(100),
                                secured: n.security_enabled != 0,
                                connected,
                                saved,
                            });
                        }
                        // Sort: connected first, then saved networks, then signal strength descending
                        list.sort_by(|a, b| {
                            b.connected
                                .cmp(&a.connected)
                                .then(b.saved.cmp(&a.saved))
                                .then(b.signal.cmp(&a.signal))
                                .then(a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
                        });
                        snap.networks = list;
                        (api.free_memory)(net_list as *mut c_void);
                    }
                }
                (api.free_memory)(iface_list as *mut c_void);
            }
            (api.close_handle)(client, std::ptr::null_mut());
        }
    }

    pub fn connect_profile_sync(iface: GUID, profile_name: &str) -> bool {
        let Some(api) = wlan_api() else {
            return false;
        };
        let wide = to_wide(profile_name);
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if (api.open_handle)(2, std::ptr::null_mut(), &mut neg_ver, &mut client) != 0 {
                return false;
            }
            let params = WlanConnectionParameters {
                connection_mode: 0, // wlan_connection_mode_profile
                profile: wide.as_ptr(),
                dot11_ssid: std::ptr::null(),
                desired_bssid_list: std::ptr::null(),
                dot11_bss_type: 1, // infrastructure
                flags: 0,
            };
            let ok = (api.connect)(client, &iface, &params, std::ptr::null_mut()) == 0;
            (api.close_handle)(client, std::ptr::null_mut());
            ok
        }
    }

    pub fn disconnect_sync(iface: GUID) -> bool {
        let Some(api) = wlan_api() else {
            return false;
        };
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if (api.open_handle)(2, std::ptr::null_mut(), &mut neg_ver, &mut client) != 0 {
                return false;
            }
            let ok = (api.disconnect)(client, &iface, std::ptr::null_mut()) == 0;
            (api.close_handle)(client, std::ptr::null_mut());
            ok
        }
    }
}
