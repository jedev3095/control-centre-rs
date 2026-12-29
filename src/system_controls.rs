use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{Interface, BSTR, PCSTR, PCWSTR, VARIANT};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{BOOL, CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Power::{
    SetSuspendState, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LWIN,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MessageBoxW,
    SendMessageTimeoutW, SetForegroundWindow, ShowWindow, HWND_BROADCAST, MB_OK, SMTO_ABORTIFHUNG,
    SW_RESTORE, SW_SHOWNORMAL, WM_SETTINGCHANGE,
};

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn expand_env(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let wide = to_wide(s);
    unsafe {
        let len = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None);
        if len == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; len as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf));
        if written == 0 {
            return s.to_string();
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }
}

pub struct Shell;

impl Shell {
    pub fn open(target: &str, args: Option<&str>) {
        Self::open_custom(target, args, None, false, false);
    }

    pub fn open_custom(
        target: &str,
        args: Option<&str>,
        work_dir: Option<&str>,
        admin: bool,
        hidden: bool,
    ) {
        let exp_target = expand_env(target.trim());
        if exp_target.is_empty() {
            return;
        }
        let exp_args = args.map(expand_env).unwrap_or_default();
        let exp_dir = work_dir
            .map(|d| expand_env(d.trim()))
            .filter(|d| !d.is_empty());

        if hidden && !admin {
            // Run script / command silently with CREATE_NO_WINDOW (0x0800_0000).
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let lower = exp_target.to_lowercase();
            std::thread::spawn(move || {
                let mut cmd = if lower.ends_with(".ps1") {
                    let mut c = std::process::Command::new("powershell.exe");
                    c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File", &exp_target]);
                    if !exp_args.is_empty() {
                        c.raw_arg(&exp_args);
                    }
                    c
                } else if lower == "powershell" || lower == "powershell.exe" || lower == "pwsh" || lower == "pwsh.exe" {
                    let mut c = std::process::Command::new(&exp_target);
                    if !exp_args.is_empty() {
                        c.raw_arg(&exp_args);
                    }
                    c
                } else if lower == "cmd" || lower == "cmd.exe" {
                    let mut c = std::process::Command::new(&exp_target);
                    if !exp_args.is_empty() {
                        c.raw_arg(&exp_args);
                    }
                    c
                } else if exp_target.contains(' ') && !std::path::Path::new(&exp_target).exists() {
                    // Treat inline command snippets as hidden PowerShell one-liners
                    let mut c = std::process::Command::new("powershell.exe");
                    c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", &exp_target]);
                    c
                } else {
                    let mut c = std::process::Command::new(&exp_target);
                    if !exp_args.is_empty() {
                        c.raw_arg(&exp_args);
                    }
                    c
                };
                if let Some(ref d) = exp_dir {
                    cmd.current_dir(d);
                }
                cmd.creation_flags(CREATE_NO_WINDOW);
                let _ = cmd.spawn();
            });
            return;
        }

        let target_w = to_wide(&exp_target);
        let args_w = to_wide(&exp_args);
        let dir_w = exp_dir.as_deref().map(to_wide);
        let verb_w = to_wide(if admin { "runas" } else { "open" });
        let show_cmd = if hidden {
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE
        } else {
            SW_SHOWNORMAL
        };
        unsafe {
            let res = ShellExecuteW(
                HWND::default(),
                PCWSTR(verb_w.as_ptr()),
                PCWSTR(target_w.as_ptr()),
                if exp_args.is_empty() {
                    PCWSTR::null()
                } else {
                    PCWSTR(args_w.as_ptr())
                },
                dir_w
                    .as_ref()
                    .map(|w| PCWSTR(w.as_ptr()))
                    .unwrap_or(PCWSTR::null()),
                show_cmd,
            );
            if (res.0 as isize) <= 32 {
                // Ignore ERROR_CANCELLED (1223) when user cancels UAC prompt.
                if (res.0 as isize) != 5 {
                    let msg = to_wide(&format!(
                        "Couldn't open {target}\n\nWindows couldn't launch it (code {}).",
                        res.0 as isize
                    ));
                    let title = to_wide("Control Centre");
                    MessageBoxW(
                        HWND::default(),
                        PCWSTR(msg.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_OK,
                    );
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct MonitorDisplayInfo {
    pub name: String,
    pub resolution: String,
    pub midpoint: (i32, i32),
    pub primary: bool,
    pub brightness: Option<f64>,
}

// ---- Brightness: DDC/CI for external monitors, WMI for laptop panels -------

struct BrightnessState {
    pending: Option<(i32, i32, i32)>,
    writing: bool,
    last: Option<(i32, i32, f64, Instant)>,
}

static BRIGHTNESS_GATE: OnceLock<Mutex<()>> = OnceLock::new();
static BRIGHTNESS_STATE: OnceLock<Mutex<BrightnessState>> = OnceLock::new();

fn brightness_gate() -> &'static Mutex<()> {
    BRIGHTNESS_GATE.get_or_init(|| Mutex::new(()))
}

fn brightness_state() -> &'static Mutex<BrightnessState> {
    BRIGHTNESS_STATE.get_or_init(|| {
        Mutex::new(BrightnessState {
            pending: None,
            writing: false,
            last: None,
        })
    })
}

pub struct Brightness;

impl Brightness {
    fn with_monitor<T>(x: i32, y: i32, f: impl FnOnce(windows::Win32::Foundation::HANDLE) -> T) -> Option<T> {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut n).is_err() || n == 0 {
                return None;
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
                return None;
            }
            let result = f(monitors[0].hPhysicalMonitor);
            let _ = DestroyPhysicalMonitors(&monitors);
            Some(result)
        }
    }

    pub fn enumerate_monitors_sync() -> Vec<MonitorDisplayInfo> {
        let mut raw: Vec<(RECT, String, bool)> = Vec::new();
        unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, data: LPARAM) -> BOOL {
            let list = &mut *(data.0 as *mut Vec<(RECT, String, bool)>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let primary = (info.monitorInfo.dwFlags & 1) != 0;
                // Try physical monitor description first
                let mut friendly = String::new();
                let mut n = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut n).is_ok() && n > 0 {
                    let mut pms = vec![PHYSICAL_MONITOR::default(); n as usize];
                    if GetPhysicalMonitorsFromHMONITOR(hmon, &mut pms).is_ok() {
                        let desc = pms[0].szPhysicalMonitorDescription;
                        let end = desc.iter().position(|&c| c == 0).unwrap_or(desc.len());
                        friendly = String::from_utf16_lossy(&desc[..end]).trim().to_string();
                        let _ = DestroyPhysicalMonitors(&pms);
                    }
                }
                if friendly.is_empty() || friendly.eq_ignore_ascii_case("Generic PnP Monitor") {
                    let end = info
                        .szDevice
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.szDevice.len());
                    let dev = String::from_utf16_lossy(&info.szDevice[..end]);
                    let num = dev.trim_start_matches(r"\\.\DISPLAY");
                    friendly = format!("Display {num}");
                }
                list.push((r, friendly, primary));
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(cb),
                LPARAM(&mut raw as *mut _ as isize),
            );
        }
        // Sort primary first, then left-to-right
        raw.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.left.cmp(&b.0.left)));
        raw.into_iter()
            .map(|(r, name, primary)| {
                let mid = (r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2);
                let w = (r.right - r.left).max(1);
                let h = (r.bottom - r.top).max(1);
                let b = Self::get_sync(mid.0, mid.1, !primary);
                MonitorDisplayInfo {
                    name,
                    resolution: format!("{w}×{h}"),
                    midpoint: mid,
                    primary,
                    brightness: b,
                }
            })
            .collect()
    }

    pub fn get_sync(x: i32, y: i32, external_only: bool) -> Option<f64> {
        let _guard = brightness_gate().lock().ok()?;
        let ddc = Self::with_monitor(x, y, |h| unsafe {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(h, &mut min, &mut cur, &mut max) != 0 && max > min {
                Some((cur as f64 - min as f64) / (max as f64 - min as f64))
            } else {
                None
            }
        })
        .flatten();
        if ddc.is_some() || external_only {
            return ddc;
        }
        Self::wmi_get()
    }

    pub fn recent(x: i32, y: i32) -> Option<f64> {
        let st = brightness_state().lock().ok()?;
        if let Some((lx, ly, level, at)) = st.last {
            if lx == x && ly == y && at.elapsed() < Duration::from_millis(3000) {
                return Some(level);
            }
        }
        None
    }

    pub fn set(x: i32, y: i32, level: f64) {
        let clamped = level.clamp(0.0, 1.0);
        let percent = (clamped * 100.0).round() as i32;
        let should_spawn = {
            let mut st = brightness_state().lock().unwrap();
            st.last = Some((x, y, clamped, Instant::now()));
            st.pending = Some((x, y, percent));
            if st.writing {
                false
            } else {
                st.writing = true;
                true
            }
        };
        if should_spawn {
            std::thread::spawn(|| loop {
                let job = {
                    let mut st = brightness_state().lock().unwrap();
                    match st.pending.take() {
                        Some(v) => v,
                        None => {
                            st.writing = false;
                            return;
                        }
                    }
                };
                if let Ok(_g) = brightness_gate().lock() {
                    Self::apply(job.0, job.1, job.2);
                }
                std::thread::sleep(Duration::from_millis(40));
            });
        }
    }

    fn apply(x: i32, y: i32, percent: i32) {
        let ok = Self::with_monitor(x, y, |h| unsafe {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(h, &mut min, &mut cur, &mut max) != 0 && max > min {
                let val = min + ((max - min) * percent as u32 / 100);
                SetMonitorBrightness(h, val) != 0
            } else {
                false
            }
        })
        .unwrap_or(false);
        if !ok {
            Self::wmi_set(percent as u8);
        }
    }

    fn wmi_get() -> Option<f64> {
        unsafe {
            let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let res = (|| -> Option<f64> {
                let locator: IWbemLocator =
                    CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
                let svc = locator
                    .ConnectServer(
                        &BSTR::from(r"root\WMI"),
                        &BSTR::new(),
                        &BSTR::new(),
                        &BSTR::new(),
                        0,
                        &BSTR::new(),
                        None,
                    )
                    .ok()?;
                let _ = CoSetProxyBlanket(
                    &svc,
                    10, // RPC_C_AUTHN_WINNT
                    0,  // RPC_C_AUTHZ_NONE
                    None,
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                );
                let enumerator = svc
                    .ExecQuery(
                        &BSTR::from("WQL"),
                        &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"),
                        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                        None,
                    )
                    .ok()?;
                let mut objs: [Option<IWbemClassObject>; 1] = [None];
                let mut returned = 0u32;
                let _ = enumerator.Next(2000, &mut objs, &mut returned);
                if returned > 0 {
                    if let Some(ref obj) = objs[0] {
                        let mut val = VARIANT::default();
                        let prop = to_wide("CurrentBrightness");
                        if obj.Get(PCWSTR(prop.as_ptr()), 0, &mut val, None, None).is_ok() {
                            if let Ok(n) = u32::try_from(&val) {
                                return Some(n as f64 / 100.0);
                            }
                            if let Ok(n) = i32::try_from(&val) {
                                return Some(n as f64 / 100.0);
                            }
                            if let Ok(n) = val.to_string().trim().parse::<f64>() {
                                return Some(n / 100.0);
                            }
                        }
                    }
                }
                None
            })();
            if co_ok {
                CoUninitialize();
            }
            res
        }
    }

    fn wmi_set(percent: u8) {
        unsafe {
            let co_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let _ = (|| -> windows::core::Result<()> {
                let locator: IWbemLocator =
                    CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
                let svc = locator.ConnectServer(
                    &BSTR::from(r"root\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )?;
                let _ = CoSetProxyBlanket(
                    &svc,
                    10,
                    0,
                    None,
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                );
                let mut class_obj: Option<IWbemClassObject> = None;
                svc.GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    Default::default(),
                    None,
                    Some(&mut class_obj),
                    None,
                )?;
                let class_obj = match class_obj {
                    Some(c) => c,
                    None => return Ok(()),
                };
                let mut in_params_def: Option<IWbemClassObject> = None;
                let method_w = to_wide("WmiSetBrightness");
                class_obj.GetMethod(PCWSTR(method_w.as_ptr()), 0, &mut in_params_def, std::ptr::null_mut())?;
                let Some(in_params_def) = in_params_def else {
                    return Ok(());
                };
                let enumerator = svc.ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )?;
                loop {
                    let mut objs: [Option<IWbemClassObject>; 1] = [None];
                    let mut returned = 0u32;
                    let _ = enumerator.Next(2000, &mut objs, &mut returned);
                    if returned == 0 {
                        break;
                    }
                    let Some(ref obj) = objs[0] else {
                        break;
                    };
                    let mut path_var = VARIANT::default();
                    let relpath = to_wide("__RELPATH");
                    if obj.Get(PCWSTR(relpath.as_ptr()), 0, &mut path_var, None, None).is_err() {
                        continue;
                    }
                    let Ok(path_bstr) = BSTR::try_from(&path_var) else {
                        continue;
                    };
                    let in_params = in_params_def.SpawnInstance(0)?;
                    let timeout_w = to_wide("Timeout");
                    let bright_w = to_wide("Brightness");
                    let v_timeout = VARIANT::from(1u32);
                    let v_bright = VARIANT::from(percent);
                    let _ = in_params.Put(PCWSTR(timeout_w.as_ptr()), 0, &v_timeout, 0);
                    let _ = in_params.Put(PCWSTR(bright_w.as_ptr()), 0, &v_bright, 0);
                    let _ = svc.ExecMethod(
                        &path_bstr,
                        &BSTR::from("WmiSetBrightness"),
                        Default::default(),
                        None,
                        &in_params,
                        None,
                        None,
                    );
                }
                Ok(())
            })();
            if co_ok {
                CoUninitialize();
            }
        }
    }
}

// ---- Wi-Fi / Bluetooth Radios ----------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioSnapshot {
    pub has_any: bool,
    pub all_off: bool,
    pub has_wifi: bool,
    pub wifi_on: bool,
    pub has_bt: bool,
    pub bt_on: bool,
}

impl Default for RadioSnapshot {
    fn default() -> Self {
        Self {
            has_any: false,
            all_off: false,
            has_wifi: false,
            wifi_on: false,
            has_bt: false,
            bt_on: false,
        }
    }
}

pub struct Radios;

impl Radios {
    pub fn snapshot_sync() -> RadioSnapshot {
        unsafe {
            let ro_ok = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let res = (|| -> windows::core::Result<RadioSnapshot> {
                let radios = Radio::GetRadiosAsync()?.get()?;
                let mut snap = RadioSnapshot::default();
                let mut any_on = false;
                for r in radios {
                    snap.has_any = true;
                    let kind = r.Kind()?;
                    let on = r.State()? == RadioState::On;
                    if on {
                        any_on = true;
                    }
                    if kind == RadioKind::WiFi {
                        snap.has_wifi = true;
                        if on {
                            snap.wifi_on = true;
                        }
                    } else if kind == RadioKind::Bluetooth {
                        snap.has_bt = true;
                        if on {
                            snap.bt_on = true;
                        }
                    }
                }
                snap.all_off = snap.has_any && !any_on;
                Ok(snap)
            })()
            .unwrap_or_default();
            if ro_ok {
                RoUninitialize();
            }
            res
        }
    }

    pub fn set_kind_sync(kind_filter: Option<RadioKind>, on: bool) {
        unsafe {
            let ro_ok = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let _ = (|| -> windows::core::Result<()> {
                let _ = Radio::RequestAccessAsync()?.get();
                let radios = Radio::GetRadiosAsync()?.get()?;
                let target = if on { RadioState::On } else { RadioState::Off };
                for r in radios {
                    if kind_filter.is_none() || r.Kind().ok() == kind_filter {
                        let _ = r.SetStateAsync(target)?.get();
                    }
                }
                Ok(())
            })();
            if ro_ok {
                RoUninitialize();
            }
        }
    }
}

// ---- Now Playing (SMTC) ----------------------------------------------------

#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub art_key: String,
    pub source_app_id: String,
    pub source_name: String,
    pub sessions: Vec<(String, String)>, // (source_app_id, friendly_name)
    pub timeline_pos_ms: u64,
    pub timeline_end_ms: u64,
    pub timeline_at: Instant,
    pub thumbnail_bytes: Option<Arc<Vec<u8>>>,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            playing: false,
            title: "Not Playing".to_string(),
            artist: String::new(),
            art_key: String::new(),
            source_app_id: String::new(),
            source_name: String::new(),
            sessions: Vec::new(),
            timeline_pos_ms: 0,
            timeline_end_ms: 0,
            timeline_at: Instant::now(),
            thumbnail_bytes: None,
        }
    }
}

fn friendly_aumid(aumid: &str) -> String {
    let s = aumid.trim();
    if s.is_empty() {
        return "Media".to_string();
    }
    // Strip trailing .exe or UWP package suffix
    let base = s.split('!').next().unwrap_or(s);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.rsplit(['\\', '/', '.']).next().unwrap_or(base);
    let clean = if base.eq_ignore_ascii_case("exe") {
        s.rsplit(['\\', '/'])
            .next()
            .unwrap_or(s)
            .strip_suffix(".exe")
            .or_else(|| s.rsplit(['\\', '/']).next().unwrap_or(s).strip_suffix(".EXE"))
            .unwrap_or(s)
    } else if base.eq_ignore_ascii_case("SpotifyMusic") {
        "Spotify"
    } else {
        base
    };
    let mut chars = clean.chars();
    match chars.next() {
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
        None => "Media".to_string(),
    }
}

pub struct Media;

impl Media {
    pub fn snapshot_sync(last_art_key: &str, preferred_app_id: Option<&str>) -> MediaSnapshot {
        unsafe {
            let ro_ok = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let res = (|| -> windows::core::Result<MediaSnapshot> {
                let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
                let mut sessions_list = Vec::new();
                let mut chosen = None;
                if let Ok(all) = manager.GetSessions() {
                    let count = all.Size().unwrap_or(0);
                    for i in 0..count {
                        if let Ok(s) = all.GetAt(i) {
                            let aid = s
                                .SourceAppUserModelId()
                                .map(|h| h.to_string())
                                .unwrap_or_default();
                            if !aid.is_empty() && !sessions_list.iter().any(|(id, _)| id == &aid) {
                                let name = friendly_aumid(&aid);
                                sessions_list.push((aid.clone(), name));
                            }
                            if let Some(pref) = preferred_app_id {
                                if aid == pref && chosen.is_none() {
                                    chosen = Some(s);
                                }
                            }
                        }
                    }
                }
                let session = match chosen {
                    Some(s) => s,
                    None => match manager.GetCurrentSession() {
                        Ok(s) => s,
                        Err(_) => return Ok(MediaSnapshot::default()),
                    },
                };
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                let source_name = friendly_aumid(&app_id);
                let playing = session
                    .GetPlaybackInfo()
                    .and_then(|i| i.PlaybackStatus())
                    .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);
                let (timeline_pos_ms, timeline_end_ms) = session
                    .GetTimelineProperties()
                    .map(|tl| {
                        let pos = tl.Position().map(|d| (d.Duration / 10_000).max(0) as u64).unwrap_or(0);
                        let end = tl.EndTime().map(|d| (d.Duration / 10_000).max(0) as u64).unwrap_or(0);
                        (pos, end)
                    })
                    .unwrap_or((0, 0));
                let props = session.TryGetMediaPropertiesAsync()?.get()?;
                let raw_title = props.Title().map(|h| h.to_string()).unwrap_or_default();
                let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
                let title = if raw_title.is_empty() {
                    "Unknown".to_string()
                } else {
                    raw_title.clone()
                };
                let key = format!("{app_id}|{raw_title}|{artist}");
                let mut thumbnail_bytes = None;
                let mut art_key = key.clone();
                if key != last_art_key {
                    if let Ok(thumb_ref) = props.Thumbnail() {
                        if let Ok(stream) = thumb_ref.OpenReadAsync().and_then(|a| a.get()) {
                            let size = stream.Size().unwrap_or(0).min(8 * 1024 * 1024) as u32;
                            if size > 0 {
                                if let Ok(buf) = Buffer::Create(size) {
                                    if let Ok(read_buf) =
                                        stream.ReadAsync(&buf, size, InputStreamOptions::None).and_then(|a| a.get())
                                    {
                                        let len = read_buf.Length().unwrap_or(0) as usize;
                                        if len > 0 {
                                            use windows::Win32::System::WinRT::IBufferByteAccess;
                                            if let Ok(access) = read_buf.cast::<IBufferByteAccess>() {
                                                if let Ok(ptr) = access.Buffer() {
                                                    let slice = std::slice::from_raw_parts(ptr, len);
                                                    thumbnail_bytes = Some(Arc::new(slice.to_vec()));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if thumbnail_bytes.is_none() {
                        art_key.clear();
                    }
                }
                Ok(MediaSnapshot {
                    active: true,
                    playing,
                    title,
                    artist,
                    art_key,
                    source_app_id: app_id,
                    source_name,
                    sessions: sessions_list,
                    timeline_pos_ms,
                    timeline_end_ms,
                    timeline_at: Instant::now(),
                    thumbnail_bytes,
                })
            })()
            .unwrap_or_default();
            if ro_ok {
                RoUninitialize();
            }
            res
        }
    }

    pub fn focus_app(source_app_id: &str) {
        let needle = friendly_aumid(source_app_id).to_lowercase();
        if needle.is_empty() || needle == "media" {
            return;
        }
        struct Search {
            needle: String,
            found: HWND,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let st = &mut *(lparam.0 as *mut Search);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let mut matched = false;
            if pid != 0 {
                if let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut buf = [0u16; 260];
                    let mut len = buf.len() as u32;
                    if QueryFullProcessImageNameW(
                        proc_h,
                        PROCESS_NAME_WIN32,
                        windows::core::PWSTR(buf.as_mut_ptr()),
                        &mut len,
                    )
                    .is_ok()
                    {
                        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                        let stem = path
                            .rsplit(['\\', '/'])
                            .next()
                            .unwrap_or("")
                            .trim_end_matches(".exe");
                        if stem == st.needle || stem.contains(&st.needle) {
                            matched = true;
                        }
                    }
                    let _ = CloseHandle(proc_h);
                }
            }
            if !matched {
                let mut tbuf = [0u16; 128];
                let tlen = GetWindowTextW(hwnd, &mut tbuf);
                if tlen > 0 {
                    let title = String::from_utf16_lossy(&tbuf[..tlen as usize]).to_lowercase();
                    if title.contains(&st.needle) {
                        matched = true;
                    }
                }
            }
            if matched {
                st.found = hwnd;
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut search = Search {
            needle,
            found: HWND::default(),
        };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut search as *mut _ as isize));
            if !search.found.is_invalid() && !search.found.0.is_null() {
                if IsIconic(search.found).as_bool() {
                    let _ = ShowWindow(search.found, SW_RESTORE);
                }
                let _ = SetForegroundWindow(search.found);
            }
        }
    }

    pub fn key(vk: u8) {
        unsafe {
            keybd_event(vk, 0, Default::default(), 0);
            keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}

// ---- Misc System Toggles ---------------------------------------------------

static KEEP_AWAKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub struct SystemToggles;

impl SystemToggles {
    const PERSONALISE: &'static str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const RUN_KEY: &'static str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub fn dark_mode() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            let k = to_wide(Self::PERSONALISE);
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
                return false;
            }
            let val_name = to_wide("AppsUseLightTheme");
            let mut data = 1u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut ty = REG_VALUE_TYPE::default();
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut ty),
                Some(&mut data as *mut u32 as *mut u8),
                Some(&mut size),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            ok && ty == REG_DWORD && data == 0
        }
    }

    pub fn set_dark_mode(dark: bool) {
        unsafe {
            let mut hkey = HKEY::default();
            let k = to_wide(Self::PERSONALISE);
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
            .is_ok()
            {
                let v: u32 = if dark { 0 } else { 1 };
                let bytes = v.to_le_bytes();
                let a = to_wide("AppsUseLightTheme");
                let s = to_wide("SystemUsesLightTheme");
                let _ = RegSetValueExW(hkey, PCWSTR(a.as_ptr()), 0, REG_DWORD, Some(&bytes));
                let _ = RegSetValueExW(hkey, PCWSTR(s.as_ptr()), 0, REG_DWORD, Some(&bytes));
                let _ = RegCloseKey(hkey);
            }
        }
        std::thread::spawn(|| unsafe {
            let param = to_wide("ImmersiveColorSet");
            let mut res = 0usize;
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(param.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                200,
                Some(&mut res),
            );
        });
    }

    pub fn keep_awake() -> bool {
        KEEP_AWAKE.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_keep_awake(on: bool) {
        KEEP_AWAKE.store(on, std::sync::atomic::Ordering::Relaxed);
        unsafe {
            let flags = if on {
                ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
            } else {
                ES_CONTINUOUS
            };
            SetThreadExecutionState(flags);
        }
    }

    pub fn lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }

    pub fn sleep() {
        std::thread::spawn(|| unsafe {
            let _ = SetSuspendState(false, false, false);
        });
    }

    pub fn start_with_windows() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            let k = to_wide(Self::RUN_KEY);
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
                return false;
            }
            let val = to_wide("ControlCentre");
            let ok = RegQueryValueExW(hkey, PCWSTR(val.as_ptr()), None, None, None, None).is_ok();
            let _ = RegCloseKey(hkey);
            ok
        }
    }

    pub fn set_start_with_windows(on: bool) {
        unsafe {
            let mut hkey = HKEY::default();
            let k = to_wide(Self::RUN_KEY);
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(k.as_ptr()),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
            .is_ok()
            {
                let val = to_wide("ControlCentre");
                if on {
                    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ControlCentre.exe"));
                    let cmd = to_wide(&format!("\"{}\" --background", exe.display()));
                    let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
                    let _ = RegSetValueExW(hkey, PCWSTR(val.as_ptr()), 0, REG_SZ, Some(bytes));
                } else {
                    let _ = RegDeleteValueW(hkey, PCWSTR(val.as_ptr()));
                }
                let _ = RegCloseKey(hkey);
            }
        }
    }
}

// ---- CPU / RAM / Disk Stats ------------------------------------------------

struct CpuState {
    last_idle: i64,
    last_total: i64,
    cpu: f64,
}

static CPU_STATE: OnceLock<Mutex<CpuState>> = OnceLock::new();

pub struct Stats;

impl Stats {
    fn ft_to_i64(ft: FILETIME) -> i64 {
        ((ft.dwHighDateTime as u64) << 32 | (ft.dwLowDateTime as u64)) as i64
    }

    pub fn cpu() -> f64 {
        let mut st = CPU_STATE
            .get_or_init(|| {
                Mutex::new(CpuState {
                    last_idle: 0,
                    last_total: 0,
                    cpu: 0.0,
                })
            })
            .lock()
            .unwrap();
        unsafe {
            let (mut idle, mut kernel, mut user) =
                (FILETIME::default(), FILETIME::default(), FILETIME::default());
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
                let i = Self::ft_to_i64(idle);
                let total = Self::ft_to_i64(kernel) + Self::ft_to_i64(user);
                let dt = total - st.last_total;
                if dt > 0 && st.last_total != 0 {
                    st.cpu = (1.0 - (i - st.last_idle) as f64 / dt as f64).clamp(0.0, 1.0);
                }
                st.last_idle = i;
                st.last_total = total;
            }
        }
        st.cpu
    }

    pub fn ram() -> f64 {
        unsafe {
            let mut m = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut m).is_ok() {
                m.dwMemoryLoad as f64 / 100.0
            } else {
                0.0
            }
        }
    }

    pub fn disk() -> f64 {
        unsafe {
            let mut sys_dir = [0u16; 260];
            let len = GetSystemDirectoryW(Some(&mut sys_dir)) as usize;
            let root = if len >= 3 {
                format!("{}\\", String::from_utf16_lossy(&sys_dir[..2]))
            } else {
                "C:\\".to_string()
            };
            let root_w = to_wide(&root);
            let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
            if GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut avail),
                Some(&mut total),
                Some(&mut free),
            )
            .is_ok()
                && total > 0
            {
                (1.0 - avail as f64 / total as f64).clamp(0.0, 1.0)
            } else {
                0.0
            }
        }
    }

    pub fn gpu() -> GpuSnapshot {
        if let Some(s) = nvml_gpu_sample() {
            return s;
        }
        // Fallback: query local VRAM via DXGI IDXGIAdapter3
        unsafe {
            if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
                if let Ok(adapter) = factory.EnumAdapters1(0) {
                    if let Ok(a3) = adapter.cast::<IDXGIAdapter3>() {
                        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                        if a3
                            .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                            .is_ok()
                            && info.Budget > 0
                        {
                            return GpuSnapshot {
                                available: true,
                                util_pct: None,
                                temp_c: None,
                                vram_used_mb: info.CurrentUsage / (1024 * 1024),
                                vram_total_mb: info.Budget / (1024 * 1024),
                            };
                        }
                    }
                }
            }
        }
        GpuSnapshot::default()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuSnapshot {
    pub available: bool,
    pub util_pct: Option<u32>,
    pub temp_c: Option<u32>,
    pub vram_used_mb: u64,
    pub vram_total_mb: u64,
}

#[repr(C)]
#[derive(Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut std::ffi::c_void) -> i32;
type FnNvmlGetUtil = unsafe extern "C" fn(*mut std::ffi::c_void, *mut NvmlUtilization) -> i32;
type FnNvmlGetTemp = unsafe extern "C" fn(*mut std::ffi::c_void, u32, *mut u32) -> i32;
type FnNvmlGetMem = unsafe extern "C" fn(*mut std::ffi::c_void, *mut NvmlMemory) -> i32;

struct NvmlApi {
    device: usize, // *mut c_void as usize so Sync
    get_util: FnNvmlGetUtil,
    get_temp: FnNvmlGetTemp,
    get_mem: FnNvmlGetMem,
}

static NVML: OnceLock<Option<NvmlApi>> = OnceLock::new();

fn nvml_gpu_sample() -> Option<GpuSnapshot> {
    let api = NVML
        .get_or_init(|| unsafe {
            let name = to_wide("nvml.dll");
            let lib =
                LoadLibraryExW(PCWSTR(name.as_ptr()), HANDLE::default(), LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .ok()?;
            let init: FnNvmlInit =
                std::mem::transmute(GetProcAddress(lib, PCSTR(b"nvmlInit_v2\0".as_ptr()))?);
            let get_handle: FnNvmlGetHandle = std::mem::transmute(GetProcAddress(
                lib,
                PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr()),
            )?);
            let get_util: FnNvmlGetUtil = std::mem::transmute(GetProcAddress(
                lib,
                PCSTR(b"nvmlDeviceGetUtilizationRates\0".as_ptr()),
            )?);
            let get_temp: FnNvmlGetTemp = std::mem::transmute(GetProcAddress(
                lib,
                PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr()),
            )?);
            let get_mem: FnNvmlGetMem = std::mem::transmute(GetProcAddress(
                lib,
                PCSTR(b"nvmlDeviceGetMemoryInfo\0".as_ptr()),
            )?);
            if init() != 0 {
                return None;
            }
            let mut dev: *mut std::ffi::c_void = std::ptr::null_mut();
            if get_handle(0, &mut dev) != 0 || dev.is_null() {
                return None;
            }
            Some(NvmlApi {
                device: dev as usize,
                get_util,
                get_temp,
                get_mem,
            })
        })
        .as_ref()?;

    unsafe {
        let dev = api.device as *mut std::ffi::c_void;
        let mut util = NvmlUtilization::default();
        let u_ok = (api.get_util)(dev, &mut util) == 0;
        let mut temp = 0u32;
        let t_ok = (api.get_temp)(dev, 0, &mut temp) == 0;
        let mut mem = NvmlMemory::default();
        let m_ok = (api.get_mem)(dev, &mut mem) == 0;
        Some(GpuSnapshot {
            available: u_ok || t_ok || m_ok,
            util_pct: if u_ok { Some(util.gpu.min(100)) } else { None },
            temp_c: if t_ok { Some(temp) } else { None },
            vram_used_mb: if m_ok { mem.used / (1024 * 1024) } else { 0 },
            vram_total_mb: if m_ok { mem.total / (1024 * 1024) } else { 0 },
        })
    }
}

// ---- Clipboard Tools & Timer Chime -----------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardPreview {
    Empty,
    Text(String),
    Image,
    Files,
}

impl Default for ClipboardPreview {
    fn default() -> Self {
        Self::Empty
    }
}

pub struct ClipboardTools;

impl ClipboardTools {
    const CF_UNICODETEXT: u32 = 13;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    pub fn peek(owner: HWND) -> ClipboardPreview {
        unsafe {
            if OpenClipboard(owner).is_err() {
                return ClipboardPreview::Empty;
            }
            let res = if IsClipboardFormatAvailable(Self::CF_UNICODETEXT).is_ok() {
                let mut out = ClipboardPreview::Empty;
                if let Ok(hmem) = GetClipboardData(Self::CF_UNICODETEXT) {
                    let hglobal = windows::Win32::Foundation::HGLOBAL(hmem.0);
                    let max_u16 = GlobalSize(hglobal) / 2;
                    let ptr = GlobalLock(hglobal) as *const u16;
                    if !ptr.is_null() && max_u16 > 0 {
                        let slice = std::slice::from_raw_parts(ptr, max_u16.min(256));
                        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                        let s = String::from_utf16_lossy(&slice[..end])
                            .replace(['\r', '\n', '\t'], " ");
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            out = ClipboardPreview::Text(trimmed.chars().take(80).collect());
                        }
                        let _ = GlobalUnlock(hglobal);
                    }
                }
                out
            } else if IsClipboardFormatAvailable(Self::CF_DIB).is_ok() {
                ClipboardPreview::Image
            } else if IsClipboardFormatAvailable(Self::CF_HDROP).is_ok() {
                ClipboardPreview::Files
            } else {
                ClipboardPreview::Empty
            };
            let _ = CloseClipboard();
            res
        }
    }

    pub fn clear(owner: HWND) -> bool {
        unsafe {
            if OpenClipboard(owner).is_err() {
                return false;
            }
            let ok = EmptyClipboard().is_ok();
            let _ = CloseClipboard();
            ok
        }
    }

    pub fn open_history() {
        // Send Win+V after a short delay so overlay focus has dismissed cleanly.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(160));
            let inputs = [
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_LWIN,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(b'V' as u16),
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(b'V' as u16),
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
                INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_LWIN,
                            dwFlags: KEYEVENTF_KEYUP,
                            ..Default::default()
                        },
                    },
                },
            ];
            unsafe {
                SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        });
    }
}

pub fn play_timer_chime() {
    std::thread::spawn(|| unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(
            windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
        );
    });
}
