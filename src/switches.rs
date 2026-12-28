use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_BINARY, REG_VALUE_TYPE,
};

pub struct NightLight;

impl NightLight {
    const KEY: &'static str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
    const START: &'static [u8] = &[0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6];
    const MIDDLE: &'static [u8] = &[0x2A, 0x2B, 0x0E];
    const BODY: &'static [u8] = &[0x43, 0x42, 1, 0];
    const ON: &'static [u8] = &[0x10, 0];
    const CHANGED: &'static [u8] = &[0xD0, 0x0A, 2, 0xC6, 0x14];

    pub fn state() -> Option<bool> {
        let data = read_reg_binary(Self::KEY, "Data")?;
        Self::read(Some(&data)).map(|(on, _)| on)
    }

    pub fn toggle() -> bool {
        let Some(data) = read_reg_binary(Self::KEY, "Data") else {
            return false;
        };
        let Some((on, written)) = Self::read(Some(&data)) else {
            return false;
        };
        let unix_now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let now = unix_now.max(written.saturating_add(1));
        // Windows FILETIME: 100-ns intervals since 1601-01-01.
        let filetime_utc = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| (d.as_nanos() / 100) as u64 + 116_444_736_000_000_000)
            .unwrap_or(0);
        let next = Self::write(!on, now, filetime_utc);
        write_reg_binary(Self::KEY, "Data", &next)
    }

    pub fn write(on: bool, written: u64, switched: u64) -> Vec<u8> {
        let mut body = Vec::from(Self::BODY);
        if on {
            body.extend_from_slice(Self::ON);
        }
        body.extend_from_slice(Self::CHANGED);
        add_number(&mut body, switched);
        body.push(0);

        let mut data = Vec::from(Self::START);
        add_number(&mut data, written);
        data.extend_from_slice(Self::MIDDLE);
        data.push(body.len() as u8);
        data.extend_from_slice(&body);
        data.extend_from_slice(&[0, 0, 0]);
        data
    }

    pub fn read(data: Option<&[u8]>) -> Option<(bool, u64)> {
        let data = data?;
        if !data.starts_with(Self::START) {
            return None;
        }
        let mut i = Self::START.len();
        let mut written = 0u64;
        let mut shift = 0u32;
        loop {
            if i >= data.len() || shift > 56 {
                return None;
            }
            let b = data[i];
            written |= ((b & 0x7F) as u64) << shift;
            i += 1;
            if b < 0x80 {
                break;
            }
            shift += 7;
        }
        let rest = &data[i..];
        if !rest.starts_with(Self::MIDDLE) || rest.len() < Self::MIDDLE.len() + 1 {
            return None;
        }
        let length = rest[Self::MIDDLE.len()] as usize;
        let rest = &rest[Self::MIDDLE.len() + 1..];
        if rest.len() < length || !rest.starts_with(Self::BODY) {
            return None;
        }
        Some((rest[Self::BODY.len()..].starts_with(Self::ON), written))
    }
}

fn add_number(to: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        to.push((value as u8) | 0x80);
        value >>= 7;
    }
    to.push(value as u8);
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_reg_binary(subkey: &str, value_name: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut hkey = HKEY::default();
        let key_w = to_wide(subkey);
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let val_w = to_wide(value_name);
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut size),
        );
        if res.is_err() || reg_type != REG_BINARY || size == 0 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        if res.is_ok() {
            buf.truncate(size as usize);
            Some(buf)
        } else {
            None
        }
    }
}

fn write_reg_binary(subkey: &str, value_name: &str, data: &[u8]) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let key_w = to_wide(subkey);
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_w.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let val_w = to_wide(value_name);
        let ok = RegSetValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            0,
            REG_BINARY,
            Some(data),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok
    }
}

// ---- Do Not Disturb (IQuietHoursSettings COM interface) --------------------

const CLSID_QUIET_HOURS_SETTINGS: GUID = GUID::from_u128(0xF53321FA_34F8_4B7F_B9A3_361877CB94CF);

#[windows_core::interface("6BFF4732-81EC-4FFB-AE67-B6C1BC29631F")]
unsafe trait IQuietHoursSettings: IUnknown {
    fn get_user_selected_profile(&self, profile: *mut PWSTR) -> HRESULT;
    fn set_user_selected_profile(&self, profile: PCWSTR) -> HRESULT;
}

pub struct DoNotDisturb;

impl DoNotDisturb {
    const OFF: &'static str = "Microsoft.QuietHoursProfile.Unrestricted";
    const PRIORITY_ONLY: &'static str = "Microsoft.QuietHoursProfile.PriorityOnly";

    pub fn state() -> Option<bool> {
        unsafe {
            let settings: IQuietHoursSettings =
                CoCreateInstance(&CLSID_QUIET_HOURS_SETTINGS, None, CLSCTX_ALL).ok()?;
            let mut ptr = PWSTR::null();
            if settings.get_user_selected_profile(&mut ptr).is_err() || ptr.is_null() {
                return None;
            }
            let s = ptr.to_string().ok();
            CoTaskMemFree(Some(ptr.0 as _));
            let profile = s?;
            if profile.is_empty() {
                return None;
            }
            Some(!profile.eq_ignore_ascii_case(Self::OFF))
        }
    }

    pub fn toggle() -> bool {
        let Some(on) = Self::state() else {
            return false;
        };
        unsafe {
            let Ok(settings) =
                CoCreateInstance::<_, IQuietHoursSettings>(&CLSID_QUIET_HOURS_SETTINGS, None, CLSCTX_ALL)
            else {
                return false;
            };
            let target = to_wide(if on { Self::OFF } else { Self::PRIORITY_ONLY });
            settings
                .set_user_selected_profile(PCWSTR(target.as_ptr()))
                .is_ok()
        }
    }
}
