use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{GUID, PCSTR, PCWSTR};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{LocalFree, HLOCAL, POINT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerReadACValueIndex, SYSTEM_POWER_STATUS,
};

#[derive(Debug, Clone, Copy)]
pub struct PowerMode {
    pub id: GUID,
    pub name: &'static str,
    pub glyph: &'static str,
}

pub struct Power;

impl Power {
    pub const MODES: &'static [PowerMode] = &[
        PowerMode {
            id: GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a),
            name: "Best efficiency",
            glyph: "\u{EC48}",
        },
        PowerMode {
            id: GUID::zeroed(),
            name: "Balanced",
            glyph: "\u{EC49}",
        },
        PowerMode {
            id: GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238),
            name: "Best performance",
            glyph: "\u{EC4A}",
        },
    ];

    /// `(percent, plugged_in, time_left)`. Percent is `None` without a battery.
    pub fn battery() -> (Option<i32>, bool, Option<Duration>) {
        unsafe {
            let mut s = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut s).is_err() {
                return (None, true, None);
            }
            let none = s.BatteryFlag == 255 || (s.BatteryFlag & 128) != 0 || s.BatteryLifePercent > 100;
            let percent = if none { None } else { Some(s.BatteryLifePercent as i32) };
            let plugged_in = s.ACLineStatus != 0;
            let left = if !plugged_in && s.BatteryLifeTime != u32::MAX && s.BatteryLifeTime > 0 {
                Some(Duration::from_secs(s.BatteryLifeTime as u64))
            } else {
                None
            };
            (percent, plugged_in, left)
        }
    }

    pub fn has_modes() -> bool {
        unsafe {
            let mut scheme: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(None, &mut scheme).is_err() || scheme.is_null() {
                return false;
            }
            let none_guid = GUID::from_u128(0xfea3413e_7e05_4911_9a71_700331f1c294);
            let personality_guid = GUID::from_u128(0x245d8541_3943_4422_b025_13a784f679b7);
            let mut kind = 0u32;
            let res = PowerReadACValueIndex(
                None,
                Some(scheme),
                Some(&none_guid),
                Some(&personality_guid),
                &mut kind,
            );
            let _ = LocalFree(HLOCAL(scheme as _));
            res.is_ok() && kind == 2
        }
    }

    pub fn mode() -> Option<GUID> {
        let f = powrprof_procs().0?;
        let mut mode = GUID::zeroed();
        if unsafe { f(&mut mode) } == 0 {
            Some(mode)
        } else {
            None
        }
    }

    pub fn set_mode(mode: GUID) {
        if let Some(f) = powrprof_procs().1 {
            unsafe {
                let _ = f(mode);
            }
        }
    }
}

type FnGetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type FnSetOverlay = unsafe extern "system" fn(GUID) -> u32;

static POWRPROF_PROCS: OnceLock<(Option<FnGetOverlay>, Option<FnSetOverlay>)> = OnceLock::new();

fn powrprof_procs() -> &'static (Option<FnGetOverlay>, Option<FnSetOverlay>) {
    POWRPROF_PROCS.get_or_init(|| unsafe {
        let dll: Vec<u16> = "powrprof.dll\0".encode_utf16().collect();
        let Ok(module) = LoadLibraryExW(PCWSTR(dll.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return (None, None);
        };
        let get = GetProcAddress(module, PCSTR(b"PowerGetEffectiveOverlayScheme\0".as_ptr()))
            .map(|p| std::mem::transmute::<_, FnGetOverlay>(p));
        let set = GetProcAddress(module, PCSTR(b"PowerSetActiveOverlayScheme\0".as_ptr()))
            .map(|p| std::mem::transmute::<_, FnSetOverlay>(p));
        (get, set)
    })
}

// ---- HDR per monitor -------------------------------------------------------

static SWITCHING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);

pub struct Hdr;

impl Hdr {
    pub fn state(point: (i32, i32)) -> Option<bool> {
        if SWITCHING.load(Ordering::Acquire) {
            return Some(WANTED.load(Ordering::Acquire));
        }
        Self::find(point).map(|(on, _, _)| on)
    }

    pub fn toggle(point: (i32, i32)) -> bool {
        if SWITCHING.load(Ordering::Acquire) {
            return true;
        }
        let Some((on, target, modern)) = Self::find(point) else {
            return false;
        };
        let want = !on;
        WANTED.store(want, Ordering::Release);
        SWITCHING.store(true, Ordering::Release);
        std::thread::spawn(move || {
            let mut set = Self::packet(if modern { 16 } else { 10 }, 24, target.0, target.1);
            set[20] = if want { 1 } else { 0 };
            unsafe {
                let _ = DisplayConfigSetDeviceInfo(set.as_ptr() as *const DISPLAYCONFIG_DEVICE_INFO_HEADER);
            }
            SWITCHING.store(false, Ordering::Release);
        });
        true
    }

    fn packet(kind: u32, size: usize, adapter: u64, id: u32) -> Vec<u8> {
        let mut p = vec![0u8; size];
        p[0..4].copy_from_slice(&kind.to_le_bytes());
        p[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        p[8..16].copy_from_slice(&adapter.to_le_bytes());
        p[16..20].copy_from_slice(&id.to_le_bytes());
        p
    }

    fn monitor_device_name(point: (i32, i32)) -> Option<String> {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if !GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
                return None;
            }
            let len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            Some(String::from_utf16_lossy(&info.szDevice[..len]))
        }
    }

    fn find(point: (i32, i32)) -> Option<(bool, (u64, u32), bool)> {
        let screen = Self::monitor_device_name(point)?;
        unsafe {
            let mut path_count = 0u32;
            let mut mode_count = 0u32;
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count).0 != 0 {
                return None;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
            .0 != 0
            {
                return None;
            }
            for p in &paths[..path_count as usize] {
                let src_adapter = (p.sourceInfo.adapterId.LowPart as u64)
                    | ((p.sourceInfo.adapterId.HighPart as u32 as u64) << 32);
                let mut name_pkt = Self::packet(1, 84, src_adapter, p.sourceInfo.id);
                if DisplayConfigGetDeviceInfo(name_pkt.as_mut_ptr() as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) != 0 {
                    continue;
                }
                let u16s: Vec<u16> = name_pkt[20..84]
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .take_while(|&c| c != 0)
                    .collect();
                let dev_name = String::from_utf16_lossy(&u16s);
                if dev_name != screen {
                    continue;
                }

                let tgt_adapter = (p.targetInfo.adapterId.LowPart as u64)
                    | ((p.targetInfo.adapterId.HighPart as u32 as u64) << 32);
                let target = (tgt_adapter, p.targetInfo.id);

                let mut info = Self::packet(15, 36, target.0, target.1);
                if DisplayConfigGetDeviceInfo(info.as_mut_ptr() as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0 {
                    if (info[20] & 0x10) != 0 {
                        return Some(((info[20] & 0x20) != 0, target, true));
                    }
                    continue;
                }
                let mut info = Self::packet(9, 32, target.0, target.1);
                if DisplayConfigGetDeviceInfo(info.as_mut_ptr() as *mut DISPLAYCONFIG_DEVICE_INFO_HEADER) == 0
                    && (info[20] & 1) != 0
                    && (info[20] & 8) == 0
                {
                    return Some(((info[20] & 2) != 0, target, false));
                }
            }
        }
        None
    }
}
