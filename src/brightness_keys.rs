use std::collections::{HashMap, HashSet};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidP_GetUsages, HidP_Input, HidP_MaxUsageListLength, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RegisterRawInputDevices, HRAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_PREPARSEDDATA, RID_INPUT,
};

const CONSUMER_PAGE: u16 = 0x0C;
const BRIGHTNESS_UP: u16 = 0x6F;
const BRIGHTNESS_DOWN: u16 = 0x70;

pub struct BrightnessKeys {
    window: HWND,
    layouts: HashMap<isize, Vec<u8>>,
    held: HashSet<isize>,
}

impl BrightnessKeys {
    pub fn new(window: HWND) -> Self {
        Self {
            window,
            layouts: HashMap::new(),
            held: HashSet::new(),
        }
    }

    pub fn listen(&mut self, on: bool) -> bool {
        if !on {
            self.layouts.clear();
            self.held.clear();
        }
        let device = RAWINPUTDEVICE {
            usUsagePage: CONSUMER_PAGE,
            usUsage: 1,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if on { self.window } else { HWND::default() },
        };
        unsafe {
            RegisterRawInputDevices(&[device], std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_ok()
        }
    }

    /// Processes `WM_INPUT` `lparam`. Returns accumulated signed steps (e.g. +1, -1, +2) across batched reports.
    pub fn input(&mut self, lparam: isize) -> i32 {
        let handle = HRAWINPUT(lparam as _);
        let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let mut size = 0u32;
        unsafe {
            GetRawInputData(handle, RID_INPUT, None, &mut size, header_size);
        }
        if (size as usize) < (header_size as usize) + 8 {
            return 0;
        }
        let mut data = vec![0u8; size as usize];
        let got = unsafe {
            GetRawInputData(
                handle,
                RID_INPUT,
                Some(data.as_mut_ptr() as _),
                &mut size,
                header_size,
            )
        };
        if got != size {
            return 0;
        }
        let Ok(dw_bytes) = data[0..4].try_into() else { return 0 };
        let dw_type = u32::from_le_bytes(dw_bytes);
        if dw_type != 2 {
            // RIM_TYPEHID == 2
            return 0;
        }
        let Ok(dev_bytes) = data[8..8 + std::mem::size_of::<isize>()].try_into() else { return 0 };
        let dev_ptr = isize::from_le_bytes(dev_bytes);
        if !self.layouts.contains_key(&dev_ptr) {
            let mut len = 0u32;
            unsafe {
                GetRawInputDeviceInfoW(HANDLE(dev_ptr as _), RIDI_PREPARSEDDATA, None, &mut len);
            }
            if len == 0 {
                return 0;
            }
            let mut layout = vec![0u8; len as usize];
            let res = unsafe {
                GetRawInputDeviceInfoW(
                    HANDLE(dev_ptr as _),
                    RIDI_PREPARSEDDATA,
                    Some(layout.as_mut_ptr() as _),
                    &mut len,
                )
            };
            if res == u32::MAX {
                return 0;
            }
            self.layouts.insert(dev_ptr, layout);
        }
        let Some(layout) = self.layouts.get(&dev_ptr) else { return 0 };
        let h = header_size as usize;
        let Ok(each_b) = data[h..h + 4].try_into() else { return 0 };
        let Ok(count_b) = data[h + 4..h + 8].try_into() else { return 0 };
        let each = i32::from_le_bytes(each_b).max(0) as usize;
        let count = i32::from_le_bytes(count_b).max(0) as usize;
        if each == 0 {
            return 0;
        }
        let mut steps = 0i32;
        for i in 0..count {
            let start = h + 8 + each.saturating_mul(i);
            let Some(end) = start.checked_add(each) else { break };
            if end > data.len() {
                break;
            }
            let dir = Self::direction(layout, &data[start..end]);
            if dir == 0 {
                self.held.remove(&dev_ptr);
            } else if self.held.insert(dev_ptr) {
                steps += dir;
            }
        }
        steps
    }

    pub fn direction(layout: &[u8], report: &[u8]) -> i32 {
        unsafe {
            let preparsed = PHIDP_PREPARSED_DATA(layout.as_ptr() as isize);
            let mut count = HidP_MaxUsageListLength(HidP_Input, CONSUMER_PAGE, preparsed);
            if count == 0 {
                return 0;
            }
            let mut usages = vec![0u16; count as usize];
            let mut report_buf = report.to_vec();
            let status = HidP_GetUsages(
                HidP_Input,
                CONSUMER_PAGE,
                0,
                usages.as_mut_ptr(),
                &mut count,
                preparsed,
                &mut report_buf,
            );
            if status != HIDP_STATUS_SUCCESS {
                return 0;
            }
            for &u in &usages[..count as usize] {
                if u == BRIGHTNESS_UP {
                    return 1;
                }
                if u == BRIGHTNESS_DOWN {
                    return -1;
                }
            }
            0
        }
    }
}
