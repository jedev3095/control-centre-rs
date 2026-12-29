#![windows_subsystem = "windows"]

mod audio;
mod bluetooth;
mod brightness_keys;
mod config;
mod d2d;
mod glass;
mod gpu;
mod hotkey;
mod network;
mod overlay;
mod power;
mod selftest;
mod sheets;
mod switches;
mod system_controls;
mod ui_widgets;

use crate::brightness_keys::BrightnessKeys;
use crate::config::Config;
use crate::d2d::save_bgra_png;
use crate::gpu::{GlassShape, GpuBackdrop};
use crate::hotkey::{Hotkey, ShortcutWindow};
use crate::overlay::{
    capture_screen_bgra, generate_preview_wallpaper, log_error, monitor_bounds_at_cursor, Overlay,
};
use crate::system_controls::{Shell, SystemToggles};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, FILETIME, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, MonitorFromPoint, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, GetProcessTimes, SetEvent,
    WaitForMultipleObjects, INFINITE,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    IsWindow, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenu, TranslateMessage, GWLP_USERDATA,
    HICON, ICONINFO, MF_CHECKED, MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    WM_APP, WM_COMMAND, WM_HOTKEY, WM_INPUT, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

const INSTANCE_ID: &str = "Local\\ControlCentre.9f2c";
const TOGGLE_ID: &str = "Local\\ControlCentre.9f2c.toggle";

const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_TOGGLE: u32 = WM_APP + 2;
const WM_APP_OPEN: u32 = WM_APP + 3;
const WM_APP_WARMUP: u32 = WM_APP + 4;
const WM_APP_SHORTCUT_CLOSED: u32 = WM_APP + 5;

const CMD_OPEN: usize = 1001;
const CMD_STARTUP: usize = 1002;
const CMD_LIVE: usize = 1003;
const CMD_AUTO_STILL_REMOTE: usize = 1008;
const CMD_KEYS: usize = 1004;
const CMD_FOLDER: usize = 1005;
const CMD_SHORTCUT: usize = 1006;
const CMD_QUIT: usize = 1007;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // Install panic hook to log to %APPDATA%\ControlCentre\error.log
    std::panic::set_hook(Box::new(|info| {
        log_error(&format!("panic: {info}"));
    }));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run_app(&args);

    unsafe {
        CoUninitialize();
    }
    std::process::exit(code);
}

fn run_app(args: &[String]) -> i32 {
    if args.len() >= 2 && args[0] == "--render" {
        return render_cmd(args);
    }
    if args.len() == 1 && args[0] == "--selftest" {
        return selftest::run_selftest();
    }
    if args.len() == 2 && args[0] == "--livetest" {
        return live_test_cmd(&args[1]);
    }
    if args.len() == 2 && args[0] == "--gputest" {
        return gpu_test_cmd(&args[1]);
    }

    // Single-instance mutex + toggle event so a second launch (e.g. taskbar pin) toggles the overlay.
    let signal_w = to_wide(TOGGLE_ID);
    let mutex_w = to_wide(INSTANCE_ID);
    let signal = unsafe { CreateEventW(None, false, false, PCWSTR(signal_w.as_ptr())) };
    let mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_w.as_ptr())) };
    let already_exists = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
    if already_exists {
        if let Ok(ev) = signal {
            unsafe {
                let _ = SetEvent(ev);
                let _ = CloseHandle(ev);
            }
        }
        if let Ok(m) = mutex {
            unsafe {
                let _ = CloseHandle(m);
            }
        }
        return 0;
    }

    let config = Config::load();
    if !Config::file_path().exists() {
        config.save();
    }
    let mut overlay = Overlay::new(config);

    let msg_hwnd = create_message_window();
    overlay.set_tray_hwnd(msg_hwnd);
    let hotkey = Hotkey::new(msg_hwnd);
    let mut brightness_keys = BrightnessKeys::new(msg_hwnd);
    if overlay.with_config(|c| c.brightness_keys) {
        brightness_keys.listen(true);
    }

    let tray_icon = create_tray_icon();
    add_tray_icon_with_retry(msg_hwnd, tray_icon);

    let initial_hotkey = overlay.with_config(|c| c.hotkey.clone());
    if !hotkey.set(&initial_hotkey) {
        show_balloon_warning(
            msg_hwnd,
            "Control Centre",
            &format!(
                "The shortcut {} is unavailable. Right-click the tray icon to change it.",
                initial_hotkey
            ),
        );
    }

    // Watch toggle event from second launches in a background thread with clean stop event.
    let signal_handle = signal.ok();
    let stop_event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok();
    let watcher_thread = if let (Some(ev), Some(stop)) = (signal_handle, stop_event) {
        let ev_raw = ev.0 as isize;
        let stop_raw = stop.0 as isize;
        let hwnd_raw = msg_hwnd.0 as isize;
        Some(std::thread::spawn(move || loop {
            let handles = [HANDLE(ev_raw as _), HANDLE(stop_raw as _)];
            let res = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if res.0 == 0 {
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_TOGGLE, WPARAM(0), LPARAM(0));
                }
            } else {
                break;
            }
        }))
    } else {
        None
    };

    let taskbar_created_msg = unsafe {
        let w = to_wide("TaskbarCreated");
        RegisterWindowMessageW(PCWSTR(w.as_ptr()))
    };

    let host = Box::new(RefCell::new(AppHost {
        msg_hwnd,
        tray_icon,
        taskbar_created_msg,
        overlay,
        hotkey,
        brightness_keys,
        shortcut_hwnd: None,
    }));
    let host_raw = Box::into_raw(host);
    unsafe {
        SetWindowLongPtrW(msg_hwnd, GWLP_USERDATA, host_raw as isize);
    }

    let background = args.iter().any(|a| a == "--background");
    unsafe {
        let _ = PostMessageW(
            msg_hwnd,
            if background { WM_APP_WARMUP } else { WM_APP_OPEN },
            WPARAM(0),
            LPARAM(0),
        );
    }

    // Main Win32 message loop
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        SetWindowLongPtrW(msg_hwnd, GWLP_USERDATA, 0);
    }

    // Stop and join watcher thread BEFORE closing its wait handles.
    if let Some(stop) = stop_event {
        unsafe {
            let _ = SetEvent(stop);
        }
    }
    if let Some(t) = watcher_thread {
        let _ = t.join();
    }

    let host_box = unsafe { Box::from_raw(host_raw) };
    let host_inner = host_box.into_inner();
    host_inner.hotkey.clear();
    remove_tray_icon(msg_hwnd);
    drop(host_inner);
    unsafe {
        let _ = DestroyIcon(tray_icon);
        if let Ok(m) = mutex {
            let _ = CloseHandle(m);
        }
        if let Some(ev) = signal_handle {
            let _ = CloseHandle(ev);
        }
        if let Some(stop) = stop_event {
            let _ = CloseHandle(stop);
        }
    }
    0
}

struct AppHost {
    msg_hwnd: HWND,
    tray_icon: HICON,
    taskbar_created_msg: u32,
    overlay: Box<Overlay>,
    hotkey: Hotkey,
    brightness_keys: BrightnessKeys,
    shortcut_hwnd: Option<HWND>,
}

impl AppHost {
    fn open_shortcut_dialog(host_ptr: *const RefCell<AppHost>) {
        let (msg_hwnd, current) = {
            let mut host = unsafe { (*host_ptr).borrow_mut() };
            if let Some(h) = host.shortcut_hwnd {
                if unsafe { IsWindow(h).as_bool() } {
                    drop(host);
                    unsafe {
                        let _ = SetForegroundWindow(h);
                    }
                    return;
                }
                host.shortcut_hwnd = None;
            }
            if host.overlay.is_visible() {
                host.overlay.dismiss();
            }
            host.hotkey.clear();
            (host.msg_hwnd, host.overlay.with_config(|c| c.hotkey.clone()))
        };
        let host_addr = host_ptr as usize;
        let msg_hwnd_raw = msg_hwnd.0 as isize;
        let hwnd = ShortcutWindow::open(
            &current,
            move |text| {
                let mut host = unsafe { (*(host_addr as *const RefCell<AppHost>)).borrow_mut() };
                if !host.hotkey.set(text) {
                    host.hotkey.clear();
                    return false;
                }
                host.overlay.with_config_mut(|c| {
                    c.hotkey = text.to_string();
                    c.save();
                });
                true
            },
            move |saved| {
                unsafe {
                    let _ = PostMessageW(
                        HWND(msg_hwnd_raw as _),
                        WM_APP_SHORTCUT_CLOSED,
                        WPARAM(if saved { 1 } else { 0 }),
                        LPARAM(0),
                    );
                }
            },
        );
        let mut host = unsafe { (*host_ptr).borrow_mut() };
        if hwnd.is_some() {
            host.shortcut_hwnd = hwnd;
        } else {
            // Restore original hotkey if dialog creation failed.
            let hk = host.overlay.with_config(|c| c.hotkey.clone());
            host.hotkey.set(&hk);
        }
    }

    fn build_tray_menu_state(&self) -> (HWND, bool, bool, bool, bool) {
        (
            self.msg_hwnd,
            SystemToggles::start_with_windows(),
            self.overlay.with_config(|c| c.live),
            self.overlay.with_config(|c| c.auto_still_remote),
            self.overlay.with_config(|c| c.brightness_keys),
        )
    }
}

fn show_tray_menu_unborrowed(
    msg_hwnd: HWND,
    startup: bool,
    live: bool,
    auto_still_remote: bool,
    keys: bool,
) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let add_item = |id: usize, text: &str, checked: Option<bool>| {
            let w = to_wide(text);
            let flags = match checked {
                Some(true) => MF_STRING | MF_CHECKED,
                Some(false) => MF_STRING | MF_UNCHECKED,
                None => MF_STRING,
            };
            let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
        };
        add_item(CMD_OPEN, "Open", None);
        add_item(CMD_STARTUP, "Start with Windows", Some(startup));
        add_item(CMD_LIVE, "Live background", Some(live));
        add_item(
            CMD_AUTO_STILL_REMOTE,
            "Auto still mode on remote desktop",
            Some(auto_still_remote),
        );
        add_item(CMD_KEYS, "Keyboard brightness keys", Some(keys));
        add_item(CMD_FOLDER, "Settings folder", None);
        add_item(CMD_SHORTCUT, "Change shortcut\u{2026}", None);
        add_item(CMD_QUIT, "Quit", None);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(msg_hwnd);
        let _ = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            msg_hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
    }
}

fn create_message_window() -> HWND {
    let class_w = to_wide("ControlCentreHotkey");
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(msg_wndproc),
            hInstance: HINSTANCE::default(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(class_w.as_ptr()),
            Default::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
        .expect("CreateWindowExW message window")
    }
}

unsafe extern "system" fn msg_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<AppHost>;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    // Check TaskbarCreated (Explorer restart) to restore tray icon.
    let taskbar_msg = (*ptr).try_borrow().map(|h| h.taskbar_created_msg).unwrap_or(0);
    if taskbar_msg != 0 && msg == taskbar_msg {
        if let Ok(h) = (*ptr).try_borrow() {
            add_tray_icon_with_retry(h.msg_hwnd, h.tray_icon);
        }
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                host.overlay.toggle();
            }
            LRESULT(0)
        }
        WM_INPUT => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                let steps = host.brightness_keys.input(lparam.0);
                if steps != 0 {
                    host.overlay.step_brightness(steps);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_TOGGLE => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                host.overlay.toggle_from_click(1000);
            }
            LRESULT(0)
        }
        WM_APP_OPEN => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                host.overlay.open();
            }
            LRESULT(0)
        }
        WM_APP_WARMUP => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                host.overlay.warm_up();
            }
            LRESULT(0)
        }
        WM_APP_SHORTCUT_CLOSED => {
            if let Ok(mut host) = (*ptr).try_borrow_mut() {
                host.shortcut_hwnd = None;
                if wparam.0 == 0 {
                    let hk = host.overlay.with_config(|c| c.hotkey.clone());
                    host.hotkey.set(&hk);
                }
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                if let Ok(mut host) = (*ptr).try_borrow_mut() {
                    host.overlay.toggle_from_click(500);
                }
            } else if ev == WM_RBUTTONUP {
                // Drop borrow BEFORE TrackPopupMenu pumps nested messages!
                let menu_state = (*ptr).try_borrow().ok().map(|h| h.build_tray_menu_state());
                if let Some((mh, startup, live, auto_still, keys)) = menu_state {
                    show_tray_menu_unborrowed(mh, startup, live, auto_still, keys);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                CMD_OPEN => {
                    if let Ok(mut host) = (*ptr).try_borrow_mut() {
                        host.overlay.open();
                    }
                }
                CMD_STARTUP => {
                    let next = !SystemToggles::start_with_windows();
                    SystemToggles::set_start_with_windows(next);
                }
                CMD_LIVE => {
                    if let Ok(mut host) = (*ptr).try_borrow_mut() {
                        host.overlay.with_config_mut(|c| {
                            c.live = !c.live;
                            c.save();
                        });
                    }
                }
                CMD_AUTO_STILL_REMOTE => {
                    if let Ok(mut host) = (*ptr).try_borrow_mut() {
                        host.overlay.with_config_mut(|c| {
                            c.auto_still_remote = !c.auto_still_remote;
                            c.save();
                        });
                    }
                }
                CMD_KEYS => {
                    if let Ok(mut host) = (*ptr).try_borrow_mut() {
                        let next = host.overlay.with_config_mut(|c| {
                            c.brightness_keys = !c.brightness_keys;
                            c.save();
                            c.brightness_keys
                        });
                        host.brightness_keys.listen(next);
                    }
                }
                CMD_FOLDER => {
                    let folder = Config::folder();
                    let _ = std::fs::create_dir_all(&folder);
                    Shell::open(&folder.to_string_lossy(), None);
                }
                CMD_SHORTCUT => AppHost::open_shortcut_dialog(ptr),
                CMD_QUIT => PostQuitMessage(0),
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Builds the 32x32 4-dot tray icon (top-left `#0A84FF` blue, other three `#FFFFFF` white) with AA.
fn create_tray_icon() -> HICON {
    let mut pixels = vec![0u8; 32 * 32 * 4];
    let circles = [
        (8.0f32, 8.0f32, (255u8, 132u8, 10u8)), // BGRA for #0A84FF
        (24.0, 8.0, (255, 255, 255)),
        (8.0, 24.0, (255, 255, 255)),
        (24.0, 24.0, (255, 255, 255)),
    ];
    for y in 0..32 {
        for x in 0..32 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            for &(cx, cy, (b, g, r)) in &circles {
                let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - 7.0;
                let a = (0.5 - d).clamp(0.0, 1.0);
                if a > 0.0 {
                    let o = (y * 32 + x) * 4;
                    pixels[o] = (b as f32 * a) as u8;
                    pixels[o + 1] = (g as f32 * a) as u8;
                    pixels[o + 2] = (r as f32 * a) as u8;
                    pixels[o + 3] = (255.0 * a) as u8;
                }
            }
        }
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 32,
                biHeight: -32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hcolor = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
        }
        let mask_bits = [0u8; 32 * 4];
        let hmask = CreateBitmap(32, 32, 1, 1, Some(mask_bits.as_ptr() as _));
        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hmask,
            hbmColor: hcolor,
        };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(hcolor);
        let _ = DeleteObject(hmask);
        icon
    }
}

fn add_tray_icon_with_retry(hwnd: HWND, icon: HICON) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    let tip: Vec<u16> = "Control Centre".encode_utf16().collect();
    let n = tip.len().min(nid.szTip.len() - 1);
    nid.szTip[..n].copy_from_slice(&tip[..n]);
    unsafe {
        for _ in 0..3 {
            if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn show_balloon_warning(hwnd: HWND, title: &str, msg: &str) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_WARNING,
        ..Default::default()
    };
    let t: Vec<u16> = title.encode_utf16().collect();
    let nt = t.len().min(nid.szInfoTitle.len() - 1);
    nid.szInfoTitle[..nt].copy_from_slice(&t[..nt]);
    let m: Vec<u16> = msg.encode_utf16().collect();
    let nm = m.len().min(nid.szInfo.len() - 1);
    nid.szInfo[..nm].copy_from_slice(&m[..nm]);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

// ---- CLI Test & Preview Modes ----------------------------------------------

/// `--render out.png [width height] [edit|gallery|editor|mixer|bluetooth]`
fn render_cmd(args: &[String]) -> i32 {
    let out = PathBuf::from(&args[1]);
    let w = args
        .get(2)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1707);
    let h = args
        .get(3)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(960);
    let mode = args.get(4).map(|s| s.as_str()).unwrap_or("");
    let mut overlay = Overlay::new(Config::default_layout());
    match overlay.render_preview(&out, w, h, !mode.is_empty(), mode) {
        Ok(()) => 0,
        Err(e) => {
            log_error(&format!("--render failed: {e}"));
            1
        }
    }
}

/// `--gputest out.png`
fn gpu_test_cmd(path: &str) -> i32 {
    let monitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut gpu = match GpuBackdrop::new(monitor, 1.0) {
        Ok(g) => g,
        Err(e) => {
            log_error(&format!("--gputest failed: {e}"));
            return 1;
        }
    };
    let wall = generate_preview_wallpaper(gpu.width as usize, gpu.height as usize);
    let shapes = [
        GlassShape { x: 700.0, y: 450.0, width: 260.0, height: 260.0, radius: 62.0, bevel: 28.0 },
        GlassShape { x: 980.0, y: 450.0, width: 260.0, height: 260.0, radius: 62.0, bevel: 28.0 },
        GlassShape { x: 700.0, y: 740.0, width: 118.0, height: 260.0, radius: 59.0, bevel: 28.0 },
        GlassShape { x: 842.0, y: 740.0, width: 118.0, height: 260.0, radius: 59.0, bevel: 28.0 },
        GlassShape { x: 980.0, y: 740.0, width: 118.0, height: 118.0, radius: 59.0, bevel: 28.0 },
        GlassShape { x: 1122.0, y: 740.0, width: 118.0, height: 118.0, radius: 59.0, bevel: 28.0 },
        GlassShape { x: 980.0, y: 882.0, width: 260.0, height: 118.0, radius: 59.0, bevel: 28.0 },
    ];
    match gpu.preview(&wall, &shapes, 1.5) {
        Ok(px) => match save_bgra_png(&PathBuf::from(path), gpu.width, gpu.height, &px) {
            Ok(()) => 0,
            Err(e) => {
                log_error(&format!("--gputest save failed: {e}"));
                1
            }
        },
        Err(e) => {
            log_error(&format!("--gputest preview failed: {e}"));
            1
        }
    }
}

/// `--livetest out.txt`
fn live_test_cmd(path: &str) -> i32 {
    let mut overlay = Overlay::new(Config::load());
    overlay.set_skip_unchanged(false);
    let screen = monitor_bounds_at_cursor();

    let screen_brightness = || -> f64 {
        let w = (screen.right - screen.left).max(1) as usize;
        let h = (screen.bottom - screen.top).max(1) as usize;
        let px = capture_screen_bgra(screen);
        let mut sum = 0.0;
        let mut n = 0usize;
        for y in (0..h).step_by(16) {
            for x in (0..w).step_by(16) {
                let o = (y * w + x) * 4;
                let b = px[o] as f64 / 255.0;
                let g = px[o + 1] as f64 / 255.0;
                let r = px[o + 2] as f64 / 255.0;
                sum += (r.max(g).max(b) + r.min(g).min(b)) * 0.5;
                n += 1;
            }
        }
        if n > 0 { sum / n as f64 } else { 0.0 }
    };

    let process_cpu_secs = || -> f64 {
        unsafe {
            let (mut c, mut e, mut k, mut u) = (
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
            );
            if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).is_ok() {
                let kt = ((k.dwHighDateTime as u64) << 32) | k.dwLowDateTime as u64;
                let ut = ((u.dwHighDateTime as u64) << 32) | u.dwLowDateTime as u64;
                (kt + ut) as f64 / 10_000_000.0
            } else {
                0.0
            }
        }
    };

    let pump_for = |dur: Duration| {
        let end = Instant::now() + dur;
        unsafe {
            let mut msg = MSG::default();
            while Instant::now() < end {
                while windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
                    &mut msg,
                    None,
                    0,
                    0,
                    windows::Win32::UI::WindowsAndMessaging::PM_REMOVE,
                )
                .as_bool()
                {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let rem = end
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(50) as u32;
                if rem == 0 {
                    break;
                }
                windows::Win32::UI::WindowsAndMessaging::MsgWaitForMultipleObjects(
                    None,
                    false,
                    rem,
                    windows::Win32::UI::WindowsAndMessaging::QS_ALLINPUT,
                );
            }
        }
    };

    let before = screen_brightness();
    overlay.open();
    pump_for(Duration::from_secs(1));

    let start = overlay.live_frames();
    let cpu0 = process_cpu_secs();
    pump_for(Duration::from_secs(4));
    let frames = overlay.live_frames().saturating_sub(start);
    let used = (process_cpu_secs() - cpu0) / 4.0;
    let during = screen_brightness();
    let seen = overlay.gpu_captured_brightness();

    overlay.set_skip_unchanged(true);
    let idle_cpu0 = process_cpu_secs();
    let idle_start = overlay.live_frames();
    pump_for(Duration::from_secs(4));
    let idle = (process_cpu_secs() - idle_cpu0) / 4.0;
    let idle_frames = overlay.live_frames().saturating_sub(idle_start);
    let open = overlay.is_visible();
    overlay.dismiss();
    pump_for(Duration::from_millis(250));

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let report = format!(
        "fps {:.1}\ncpu {:.1}% of {} threads\nwith screen as it is: fps {:.1} cpu {:.1}%\ncard drawing {} captured brightness {:.3}\nstayed open {}\nscreen brightness before {:.3} while open {:.3}\n",
        frames as f64 / 4.0,
        (used / threads as f64) * 100.0,
        threads,
        idle_frames as f64 / 4.0,
        (idle / threads as f64) * 100.0,
        overlay.has_gpu(),
        seen,
        open,
        before,
        during
    );
    let _ = std::fs::write(path, report);
    0
}
