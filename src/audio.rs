use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::core::{GUID, HRESULT, HSTRING, Interface, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eAll, eCapture, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IConnector,
    IDeviceTopology, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSPROPERTY_TYPE_SET};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---- Undocumented IPolicyConfig (switch default audio output) --------------

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);

#[windows_core::interface("F8679F50-850A-41CF-9C72-430F290290C8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self) -> HRESULT;
    fn get_device_format(&self) -> HRESULT;
    fn reset_device_format(&self) -> HRESULT;
    fn set_device_format(&self) -> HRESULT;
    fn get_processing_period(&self) -> HRESULT;
    fn set_processing_period(&self) -> HRESULT;
    fn get_share_mode(&self) -> HRESULT;
    fn set_share_mode(&self) -> HRESULT;
    fn get_property_value(&self) -> HRESULT;
    fn set_property_value(&self) -> HRESULT;
    fn set_default_endpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
}

// ---- Undocumented WinRT IAudioPolicyConfig (per-app audio routing) ---------

#[windows_core::interface("AB3D4648-E242-459F-B02F-541C70306324")]
unsafe trait IAudioPolicyConfig: IUnknown {
    fn p01(&self) -> HRESULT;
    fn p02(&self) -> HRESULT;
    fn p03(&self) -> HRESULT;
    fn p04(&self) -> HRESULT;
    fn p05(&self) -> HRESULT;
    fn p06(&self) -> HRESULT;
    fn p07(&self) -> HRESULT;
    fn p08(&self) -> HRESULT;
    fn p09(&self) -> HRESULT;
    fn p10(&self) -> HRESULT;
    fn p11(&self) -> HRESULT;
    fn p12(&self) -> HRESULT;
    fn p13(&self) -> HRESULT;
    fn p14(&self) -> HRESULT;
    fn p15(&self) -> HRESULT;
    fn p16(&self) -> HRESULT;
    fn p17(&self) -> HRESULT;
    fn p18(&self) -> HRESULT;
    fn p19(&self) -> HRESULT;
    fn p20(&self) -> HRESULT;
    fn p21(&self) -> HRESULT;
    fn p22(&self) -> HRESULT;
    fn set_persisted_default_audio_endpoint(
        &self,
        process: u32,
        flow: i32,
        role: i32,
        device: *mut c_void,
    ) -> HRESULT;
    fn get_persisted_default_audio_endpoint(
        &self,
        process: u32,
        flow: i32,
        role: i32,
        device: *mut HSTRING,
    ) -> HRESULT;
}

const DEVICE_PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
const RENDER_SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

fn get_routing_factory() -> Option<IAudioPolicyConfig> {
    unsafe {
        let name = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        RoGetActivationFactory::<IAudioPolicyConfig>(&name).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone)]
pub struct AudioApp {
    pub key: String,
    pub name: String,
    pub path: Option<String>,
    pub system_sounds: bool,
    pub output: Option<String>,
    pub processes: HashSet<u32>,
    pub session_ids: BTreeSet<String>,
    pub sessions: Vec<ISimpleAudioVolume>,
}

impl AudioApp {
    pub fn level(&self) -> f64 {
        unsafe {
            self.sessions
                .first()
                .and_then(|s| s.GetMasterVolume().ok())
                .map(|v| v as f64)
                .unwrap_or(0.0)
        }
    }

    pub fn muted(&self) -> bool {
        unsafe {
            self.sessions
                .first()
                .and_then(|s| s.GetMute().ok())
                .map(|b| b.as_bool())
                .unwrap_or(false)
        }
    }

    pub fn set_level(&self, level: f64) {
        let v = level.clamp(0.0, 1.0) as f32;
        let g = GUID::zeroed();
        unsafe {
            for s in &self.sessions {
                let _ = s.SetMasterVolume(v, &g);
                if level > 0.0 {
                    let _ = s.SetMute(BOOL(0), &g);
                }
            }
        }
    }

    pub fn toggle_mute(&self) {
        let next = !self.muted();
        let g = GUID::zeroed();
        unsafe {
            for s in &self.sessions {
                let _ = s.SetMute(BOOL(if next { 1 } else { 0 }), &g);
            }
        }
    }
}

static APP_NAME_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

pub struct Audio;

impl Audio {
    fn enumerator() -> Option<IMMDeviceEnumerator> {
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
    }

    fn endpoint(flow: i32) -> Option<IAudioEndpointVolume> {
        unsafe {
            let e = Self::enumerator()?;
            let df = if flow == 0 { eRender } else { eCapture };
            let dev = e.GetDefaultAudioEndpoint(df, eMultimedia).ok()?;
            dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
        }
    }

    pub fn volume() -> Option<f64> {
        unsafe { Self::endpoint(0)?.GetMasterVolumeLevelScalar().ok().map(|v| v as f64) }
    }

    pub fn set_volume(level: f64) {
        unsafe {
            let Some(v) = Self::endpoint(0) else {
                return;
            };
            let g = GUID::zeroed();
            let _ = v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0) as f32, &g);
            if level > 0.0 {
                let _ = v.SetMute(BOOL(0), &g);
            }
        }
    }

    pub fn mic_volume() -> Option<f64> {
        unsafe { Self::endpoint(1)?.GetMasterVolumeLevelScalar().ok().map(|v| v as f64) }
    }

    pub fn set_mic_volume(level: f64) {
        unsafe {
            let Some(v) = Self::endpoint(1) else {
                return;
            };
            let g = GUID::zeroed();
            let _ = v.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0) as f32, &g);
            if level > 0.0 {
                let _ = v.SetMute(BOOL(0), &g);
            }
        }
    }

    pub fn muted(flow: i32) -> Option<bool> {
        unsafe { Self::endpoint(flow)?.GetMute().ok().map(|b| b.as_bool()) }
    }

    pub fn toggle_mute(flow: i32) {
        unsafe {
            let Some(v) = Self::endpoint(flow) else {
                return;
            };
            if let Ok(m) = v.GetMute() {
                let g = GUID::zeroed();
                let _ = v.SetMute(BOOL(if m.as_bool() { 0 } else { 1 }), &g);
            }
        }
    }

    fn device_id(dev: &IMMDevice) -> Option<String> {
        unsafe {
            let pw: PWSTR = dev.GetId().ok()?;
            let s = pw.to_string().ok();
            CoTaskMemFree(Some(pw.0 as _));
            s
        }
    }

    fn device_name(dev: &IMMDevice) -> String {
        unsafe {
            let Ok(store) = dev.OpenPropertyStore(STGM_READ) else {
                return "Speakers".to_string();
            };
            let key = PROPERTYKEY {
                fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
                pid: 14,
            };
            let Ok(mut val) = store.GetValue(&key) else {
                return "Speakers".to_string();
            };
            let name = val.to_string();
            let _ = PropVariantClear(&mut val);
            if name.is_empty() {
                "Speakers".to_string()
            } else {
                name
            }
        }
    }

    pub fn outputs() -> Vec<AudioOutput> {
        let mut out = Vec::new();
        unsafe {
            let Some(e) = Self::enumerator() else {
                return out;
            };
            let current = e
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()
                .and_then(|d| Self::device_id(&d));
            let Ok(coll) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return out;
            };
            let count = coll.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(dev) = coll.Item(i) {
                    if let Some(id) = Self::device_id(&dev) {
                        let is_default = current.as_deref() == Some(id.as_str());
                        let name = Self::device_name(&dev);
                        out.push(AudioOutput {
                            id,
                            name,
                            is_default,
                        });
                    }
                }
            }
        }
        out
    }

    pub fn set_output(id: &str) {
        unsafe {
            let Ok(policy) = CoCreateInstance::<_, IPolicyConfig>(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)
            else {
                return;
            };
            let w = to_wide(id);
            for role in 0..3 {
                let _ = policy.set_default_endpoint(PCWSTR(w.as_ptr()), role);
            }
        }
    }

    pub fn inputs() -> Vec<AudioOutput> {
        let mut out = Vec::new();
        unsafe {
            let Some(e) = Self::enumerator() else {
                return out;
            };
            let current = e
                .GetDefaultAudioEndpoint(eCapture, eMultimedia)
                .ok()
                .and_then(|d| Self::device_id(&d));
            let Ok(coll) = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else {
                return out;
            };
            let count = coll.GetCount().unwrap_or(0);
            for i in 0..count {
                if let Ok(dev) = coll.Item(i) {
                    if let Some(id) = Self::device_id(&dev) {
                        let is_default = current.as_deref() == Some(id.as_str());
                        let name = Self::device_name(&dev);
                        out.push(AudioOutput {
                            id,
                            name,
                            is_default,
                        });
                    }
                }
            }
        }
        out
    }

    pub fn set_input(id: &str) {
        Self::set_output(id);
    }

    pub fn can_route() -> bool {
        get_routing_factory().is_some()
    }

    fn pinned(process: u32) -> Option<String> {
        unsafe {
            let routing = get_routing_factory()?;
            let mut hstr = HSTRING::new();
            if routing
                .get_persisted_default_audio_endpoint(process, 0, eMultimedia.0, &mut hstr)
                .is_err()
                || hstr.is_empty()
            {
                return None;
            }
            let mut id = hstr.to_string();

            if id.len() >= DEVICE_PREFIX.len()
                && id[..DEVICE_PREFIX.len()].eq_ignore_ascii_case(DEVICE_PREFIX)
            {
                id = id[DEVICE_PREFIX.len()..].to_string();
            }
            if id.len() >= RENDER_SUFFIX.len()
                && id[id.len() - RENDER_SUFFIX.len()..].eq_ignore_ascii_case(RENDER_SUFFIX)
            {
                id.truncate(id.len() - RENDER_SUFFIX.len());
            }
            if id.is_empty() {
                None
            } else {
                Some(id)
            }
        }
    }

    pub fn route(app: &AudioApp, device: Option<&str>) {
        unsafe {
            let Some(routing) = get_routing_factory() else {
                return;
            };
            let hstr_owned = device.map(|dev_id| HSTRING::from(format!("{DEVICE_PREFIX}{dev_id}{RENDER_SUFFIX}")));
            let raw_ptr: *mut c_void = match &hstr_owned {
                Some(h) => std::mem::transmute_copy(h),
                None => std::ptr::null_mut(),
            };
            for &pid in &app.processes {
                for role in [eConsole.0, eMultimedia.0] {
                    let _ = routing.set_persisted_default_audio_endpoint(pid, 0, role, raw_ptr);
                }
            }
            drop(hstr_owned);
        }
    }

    pub fn apps_for_outputs(outputs_in: &[AudioOutput]) -> Vec<AudioApp> {
        let mut apps: HashMap<String, AudioApp> = HashMap::new();
        let mut outputs: Vec<&AudioOutput> = outputs_in.iter().collect();
        outputs.sort_by_key(|o| !o.is_default);
        unsafe {
            let Some(e) = Self::enumerator() else {
                return Vec::new();
            };
            for output in outputs {
                let w = to_wide(&output.id);
                let Ok(dev) = e.GetDevice(PCWSTR(w.as_ptr())) else {
                    continue;
                };
                let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(sessions) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let count = sessions.GetCount().unwrap_or(0);
                for i in 0..count {
                    let Ok(ctrl) = sessions.GetSession(i) else {
                        continue;
                    };
                    let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    Self::add_session(&mut apps, &ctrl2, output);
                }
            }
        }
        let mut list: Vec<AudioApp> = apps.into_values().collect();
        list.sort_by(|a, b| {
            a.system_sounds
                .cmp(&b.system_sounds)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }

    fn add_session(
        apps: &mut HashMap<String, AudioApp>,
        session: &IAudioSessionControl2,
        output: &AudioOutput,
    ) {
        unsafe {
            let Ok(state) = session.GetState() else {
                return;
            };
            if state == AudioSessionStateExpired {
                return;
            }
            let mut system = session.IsSystemSoundsSession() == HRESULT(0);
            let pid = session.GetProcessId().unwrap_or(0);
            let mut path = if system { None } else { Self::image_path(pid) };
            let name = if system {
                None
            } else {
                Some(Self::name_of(path.as_deref(), pid))
            };
            if matches!(
                name.as_deref(),
                Some("svchost") | Some("Host Process for Windows Services")
            ) {
                system = true;
                path = None;
            }
            let pinned = if system { None } else { Self::pinned(pid) };
            if !output.is_default
                && (system
                    || (state != AudioSessionStateActive
                        && pinned.as_deref() != Some(output.id.as_str())))
            {
                return;
            }
            let key = if system {
                "system".to_string()
            } else {
                path.clone()
                    .map(|p| p.to_lowercase())
                    .unwrap_or_else(|| format!("pid {pid}"))
            };
            let entry = apps.entry(key.clone()).or_insert_with(|| AudioApp {
                key,
                path: path.clone(),
                system_sounds: system,
                name: if system {
                    "System sounds".to_string()
                } else {
                    name.unwrap_or_else(|| "App".to_string())
                },
                output: None,
                processes: HashSet::new(),
                session_ids: BTreeSet::new(),
                sessions: Vec::new(),
            });
            if !system {
                entry.processes.insert(pid);
            }
            if let Ok(inst_pw) = session.GetSessionInstanceIdentifier() {
                if let Ok(s) = inst_pw.to_string() {
                    entry.session_ids.insert(s);
                }
                CoTaskMemFree(Some(inst_pw.0 as _));
            }
            if entry.output.is_none() {
                entry.output = pinned.clone();
            }
            if let Ok(vol) = session.cast::<ISimpleAudioVolume>() {
                if pinned.as_deref() == Some(output.id.as_str()) {
                    entry.sessions.insert(0, vol);
                } else {
                    entry.sessions.push(vol);
                }
            }
        }
    }

    fn image_path(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(h);
            if ok && size > 0 {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            } else {
                None
            }
        }
    }

    fn name_of(path: Option<&str>, pid: u32) -> String {
        let Some(p) = path else {
            return Self::process_name_by_pid(pid).unwrap_or_else(|| "App".to_string());
        };
        let cache = APP_NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(known) = cache.lock().unwrap().get(p) {
            return known.clone();
        }
        let desc = Self::file_description(p)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                Path::new(p)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("App")
                    .to_string()
            });
        cache.lock().unwrap().insert(p.to_string(), desc.clone());
        desc
    }

    fn process_name_by_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut found = None;
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    if entry.th32ProcessID == pid {
                        let end = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let exe = String::from_utf16_lossy(&entry.szExeFile[..end]);
                        found = Some(
                            Path::new(&exe)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&exe)
                                .to_string(),
                        );
                        break;
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    fn file_description(path: &str) -> Option<String> {
        unsafe {
            let w = to_wide(path);
            let mut handle = 0u32;
            let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), Some(&mut handle));
            if size == 0 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            if GetFileVersionInfoW(PCWSTR(w.as_ptr()), handle, size, data.as_mut_ptr() as _).is_err() {
                return None;
            }
            // Query translation table
            let trans_q = to_wide(r"\VarFileInfo\Translation");
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let (lang, codepage) = if VerQueryValueW(
                data.as_ptr() as _,
                PCWSTR(trans_q.as_ptr()),
                &mut ptr,
                &mut len,
            )
            .as_bool()
                && len >= 4
                && !ptr.is_null()
            {
                let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
                (pair[0], pair[1])
            } else {
                (0x0409u16, 0x04B0u16)
            };
            let sub = to_wide(&format!(
                "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
                lang, codepage
            ));
            let mut str_ptr: *mut c_void = std::ptr::null_mut();
            let mut str_len = 0u32;
            if VerQueryValueW(
                data.as_ptr() as _,
                PCWSTR(sub.as_ptr()),
                &mut str_ptr,
                &mut str_len,
            )
            .as_bool()
                && str_len > 0
                && !str_ptr.is_null()
            {
                let slice = std::slice::from_raw_parts(str_ptr as *const u16, str_len as usize);
                let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                Some(String::from_utf16_lossy(&slice[..end]))
            } else {
                None
            }
        }
    }

    // ---- Bluetooth Audio Endpoints (IDeviceTopology + IKsControl) ----------

    pub fn bluetooth_sound() -> HashMap<GUID, bool> {
        let mut map: HashMap<GUID, bool> = HashMap::new();
        for (container, _driver, active) in Self::bluetooth_endpoints() {
            let entry = map.entry(container).or_insert(false);
            *entry |= active;
        }
        map
    }

    pub fn ask_bluetooth(container: GUID, connect: bool) -> bool {
        let mut asked = false;
        let drivers: HashSet<String> = Self::bluetooth_endpoints()
            .into_iter()
            .filter(|(c, _, _)| *c == container)
            .map(|(_, d, _)| d)
            .collect();
        unsafe {
            let Some(e) = Self::enumerator() else {
                return false;
            };
            for driver in drivers {
                let w = to_wide(&driver);
                let Ok(dev) = e.GetDevice(PCWSTR(w.as_ptr())) else {
                    continue;
                };
                let Ok(ctrl) = dev.Activate::<IKsControl>(CLSCTX_ALL, None) else {
                    continue;
                };
                let mut prop = KSIDENTIFIER::default();
                prop.Anonymous.Anonymous.Set =
                    GUID::from_u128(0x7FA06C40_B8F6_4C7E_8556_E8C33A12E54D);
                prop.Anonymous.Anonymous.Id = if connect { 0 } else { 1 };
                prop.Anonymous.Anonymous.Flags = KSPROPERTY_TYPE_SET;
                let mut returned = 0u32;
                if ctrl
                    .KsProperty(
                        &prop,
                        std::mem::size_of::<KSIDENTIFIER>() as u32,
                        std::ptr::null_mut(),
                        0,
                        &mut returned,
                    )
                    .is_ok()
                {
                    asked = true;
                }
            }
        }
        asked
    }

    fn bluetooth_endpoints() -> Vec<(GUID, String, bool)> {
        let mut found = Vec::new();
        unsafe {
            let Some(e) = Self::enumerator() else {
                return found;
            };
            let mask = DEVICE_STATE(
                DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_NOTPRESENT.0 | DEVICE_STATE_UNPLUGGED.0,
            );
            let Ok(coll) = e.EnumAudioEndpoints(eAll, mask) else {
                return found;
            };
            let count = coll.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = coll.Item(i) else { continue };
                let Ok(topo) = dev.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(conn): windows::core::Result<IConnector> = topo.GetConnector(0) else {
                    continue;
                };
                let Ok(driver_pw) = conn.GetDeviceIdConnectedTo() else {
                    continue;
                };
                let driver = driver_pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(driver_pw.0 as _));
                let lower = driver.to_lowercase();
                if !lower.contains("bthenum") && !lower.contains("bthhfenum") {
                    continue;
                }
                let state = dev.GetState().unwrap_or_default();
                if let Some(container) = Self::container_of(&dev) {
                    found.push((container, driver, state == DEVICE_STATE_ACTIVE));
                }
            }
        }
        found
    }

    fn container_of(dev: &IMMDevice) -> Option<GUID> {
        unsafe {
            let store = dev.OpenPropertyStore(STGM_READ).ok()?;
            let key = PROPERTYKEY {
                fmtid: GUID::from_u128(0x8C7ED206_3F8A_4827_B3AB_AE9E1FAEFC6C),
                pid: 2,
            };
            let mut val = store.GetValue(&key).ok()?;
            let raw = val.as_raw();
            // VT_CLSID == 72; puuid is stored at Anonymous.Anonymous.Anonymous.puuid
            let guid = if raw.Anonymous.Anonymous.vt == 72 {
                let ptr = raw.Anonymous.Anonymous.Anonymous.puuid as *const GUID;
                if !ptr.is_null() {
                    Some(*ptr)
                } else {
                    None
                }
            } else {
                None
            };
            let _ = PropVariantClear(&mut val);
            guid
        }
    }
}
