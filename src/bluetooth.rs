use crate::audio::Audio;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{implement, GUID, HSTRING, Interface, PCSTR, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::Collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};
use windows::Foundation::IPropertyValue;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothItem {
    pub container: GUID,
    pub name: String,
    pub connected: bool,
    pub can_connect: bool,
    pub address: u64,
}

static CHANGING: OnceLock<Mutex<HashMap<GUID, bool>>> = OnceLock::new();

fn changing_map() -> &'static Mutex<HashMap<GUID, bool>> {
    CHANGING.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct BluetoothDevices;

impl BluetoothDevices {
    pub fn changing_snapshot() -> HashMap<GUID, bool> {
        changing_map().lock().unwrap().clone()
    }

    pub fn parse_address(text: Option<&str>) -> u64 {
        let Some(s) = text else { return 0 };
        let clean = s.replace(':', "");
        u64::from_str_radix(&clean, 16).unwrap_or(0)
    }

    pub fn all_sync() -> Vec<BluetoothItem> {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let result = Self::all_inner();
            RoUninitialize();
            result
        }
    }

    fn all_inner() -> Vec<BluetoothItem> {
        let k_container = HSTRING::from("System.Devices.Aep.ContainerId");
        let k_connected = HSTRING::from("System.Devices.Aep.IsConnected");
        let k_address = HSTRING::from("System.Devices.Aep.DeviceAddress");

        let props_iter: Option<IIterable<HSTRING>> = Some(
            HStringList {
                items: vec![k_container.clone(), k_connected.clone(), k_address.clone()],
            }
            .into(),
        );

        let sound = Audio::bluetooth_sound();
        let mut found: HashMap<GUID, BluetoothItem> = HashMap::new();

        let selectors = [
            BluetoothDevice::GetDeviceSelectorFromPairingState(true).ok(),
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).ok(),
        ];

        for selector in selectors.into_iter().flatten() {
            let Ok(op) = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
                &selector,
                props_iter.as_ref(),
                DeviceInformationKind::AssociationEndpoint,
            ) else {
                continue;
            };
            let Ok(devices) = op.get() else {
                continue;
            };
            for d in devices {
                let name = d.Name().map(|h| h.to_string()).unwrap_or_default();
                if name.trim().is_empty() {
                    continue;
                }
                let Ok(props) = d.Properties() else { continue };
                let Some(id) = props
                    .Lookup(&k_container)
                    .ok()
                    .and_then(|v| v.cast::<IPropertyValue>().ok())
                    .and_then(|pv| pv.GetGuid().ok())
                else {
                    continue;
                };
                let on = props
                    .Lookup(&k_connected)
                    .ok()
                    .and_then(|v| v.cast::<IPropertyValue>().ok())
                    .and_then(|pv| pv.GetBoolean().ok())
                    .unwrap_or(false);
                let addr_str = props
                    .Lookup(&k_address)
                    .ok()
                    .and_then(|v| v.cast::<IPropertyValue>().ok())
                    .and_then(|pv| pv.GetString().ok())
                    .map(|h| h.to_string());

                let known = found.get(&id).cloned();
                let at = known
                    .as_ref()
                    .map(|k| k.address)
                    .unwrap_or_else(|| Self::parse_address(addr_str.as_deref()));
                let (can_connect, playing) = match sound.get(&id) {
                    Some(&p) => (true, p),
                    None => (false, false),
                };
                let item = BluetoothItem {
                    container: id,
                    name: known.as_ref().map(|k| k.name.clone()).unwrap_or(name),
                    connected: if can_connect {
                        playing
                    } else {
                        on || known.as_ref().map(|k| k.connected).unwrap_or(false)
                    },
                    can_connect,
                    address: at,
                };
                found.insert(id, item);
            }
        }

        let mut list: Vec<BluetoothItem> = found.into_values().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.can_connect.cmp(&a.can_connect))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }

    pub fn set_sync(device: BluetoothItem, connect: bool) -> bool {
        {
            let mut map = changing_map().lock().unwrap();
            if map.contains_key(&device.container) {
                return true;
            }
            map.insert(device.container, connect);
        }
        let ok = unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let reached = |ms: u64| -> bool {
                let end = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < end {
                    let is_playing = Audio::bluetooth_sound()
                        .get(&device.container)
                        .copied()
                        .unwrap_or(false);
                    if is_playing == connect {
                        return true;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                false
            };
            let r = if !connect {
                Audio::ask_bluetooth(device.container, false);
                Self::drop_link(device.address);
                reached(8000)
            } else {
                let mut success = false;
                for _attempt in 0..2 {
                    Self::drop_link(device.address);
                    std::thread::sleep(Duration::from_millis(1000));
                    if Audio::ask_bluetooth(device.container, true) && reached(10000) {
                        success = true;
                        break;
                    }
                }
                success
            };
            RoUninitialize();
            r
        };
        changing_map().lock().unwrap().remove(&device.container);
        ok
    }

    fn drop_link(mut address: u64) {
        if address == 0 {
            return;
        }
        let Some((find_first, find_close)) = bth_procs() else {
            return;
        };
        unsafe {
            let mut opts = RadioSearch {
                size: std::mem::size_of::<RadioSearch>() as u32,
            };
            let mut radio = HANDLE::default();
            let search = find_first(&mut opts, &mut radio);
            if search.is_null() {
                return;
            }
            find_close(search);
            let mut returned = 0u32;
            let _ = DeviceIoControl(
                radio,
                0x41000C, // IOCTL_BTH_DISCONNECT_DEVICE
                Some(&mut address as *mut u64 as *const c_void),
                8,
                None,
                0,
                Some(&mut returned),
                None,
            );
            let _ = CloseHandle(radio);
        }
    }
}

#[repr(C)]
struct RadioSearch {
    size: u32,
}
type FnFindFirst = unsafe extern "system" fn(*mut RadioSearch, *mut HANDLE) -> *mut c_void;
type FnFindClose = unsafe extern "system" fn(*mut c_void) -> i32;

static BTH_PROCS: OnceLock<Option<(FnFindFirst, FnFindClose)>> = OnceLock::new();

fn bth_procs() -> Option<(FnFindFirst, FnFindClose)> {
    *BTH_PROCS.get_or_init(|| unsafe {
        let dll: Vec<u16> = "bthprops.cpl\0".encode_utf16().collect();
        let module = LoadLibraryExW(PCWSTR(dll.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let p_first = GetProcAddress(module, PCSTR(b"BluetoothFindFirstRadio\0".as_ptr()))?;
        let p_close = GetProcAddress(module, PCSTR(b"BluetoothFindRadioClose\0".as_ptr()))?;
        Some((
            std::mem::transmute::<_, FnFindFirst>(p_first),
            std::mem::transmute::<_, FnFindClose>(p_close),
        ))
    })
}

#[implement(IIterable<HSTRING>)]
struct HStringList {
    items: Vec<HSTRING>,
}

impl IIterable_Impl<HSTRING> for HStringList_Impl {
    fn First(&self) -> windows::core::Result<IIterator<HSTRING>> {
        Ok(HStringIter {
            items: self.items.clone(),
            idx: AtomicUsize::new(0),
        }
        .into())
    }
}

#[implement(IIterator<HSTRING>)]
struct HStringIter {
    items: Vec<HSTRING>,
    idx: AtomicUsize,
}

impl IIterator_Impl<HSTRING> for HStringIter_Impl {
    fn Current(&self) -> windows::core::Result<HSTRING> {
        let i = self.idx.load(Ordering::Relaxed);
        self.items
            .get(i)
            .cloned()
            .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_BOUNDS))
    }

    fn HasCurrent(&self) -> windows::core::Result<bool> {
        Ok(self.idx.load(Ordering::Relaxed) < self.items.len())
    }

    fn MoveNext(&self) -> windows::core::Result<bool> {
        let next = self.idx.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(next < self.items.len())
    }

    fn GetMany(&self, items: &mut [HSTRING]) -> windows::core::Result<u32> {
        let start = self.idx.load(Ordering::Relaxed);
        let avail = self.items.len().saturating_sub(start);
        let n = items.len().min(avail);
        for k in 0..n {
            items[k] = self.items[start + k].clone();
        }
        self.idx.store(start + n, Ordering::Relaxed);
        Ok(n as u32)
    }
}
