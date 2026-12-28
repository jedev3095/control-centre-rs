use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{BSTR, PCWSTR, VARIANT};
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
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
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
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, SendMessageTimeoutW, HWND_BROADCAST, MB_OK, SMTO_ABORTIFHUNG, SW_SHOWNORMAL,
    WM_SETTINGCHANGE,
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
        let exp_target = expand_env(target);
        let exp_args = args.map(expand_env).unwrap_or_default();
        let target_w = to_wide(&exp_target);
        let args_w = to_wide(&exp_args);
        let open_w = to_wide("open");
        unsafe {
            let res = ShellExecuteW(
                HWND::default(),
                PCWSTR(open_w.as_ptr()),
                PCWSTR(target_w.as_ptr()),
                if exp_args.is_empty() {
                    PCWSTR::null()
                } else {
                    PCWSTR(args_w.as_ptr())
                },
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if (res.0 as isize) <= 32 {
                let msg = to_wide(&format!("Couldn't open {target}\n\nWindows couldn't launch it (code {}).", res.0 as isize));
                let title = to_wide("Control Centre");
                MessageBoxW(HWND::default(), PCWSTR(msg.as_ptr()), PCWSTR(title.as_ptr()), MB_OK);
            }
        }
    }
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
            thumbnail_bytes: None,
        }
    }
}

pub struct Media;

impl Media {
    pub fn snapshot_sync(last_art_key: &str) -> MediaSnapshot {
        unsafe {
            let ro_ok = RoInitialize(RO_INIT_MULTITHREADED).is_ok();
            let res = (|| -> windows::core::Result<MediaSnapshot> {
                let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
                let Ok(session) = manager.GetCurrentSession() else {
                    return Ok(MediaSnapshot::default());
                };
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                let playing = session
                    .GetPlaybackInfo()
                    .and_then(|i| i.PlaybackStatus())
                    .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    .unwrap_or(false);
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
                                            use windows::core::Interface;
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
}
