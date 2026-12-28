use crate::d2d::{parse_color, D2dRenderer, W_BOLD, W_NORMAL, W_SEMIBOLD};
use std::cell::RefCell;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
    MAPVK_VK_TO_CHAR, MOD_NOREPEAT, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, GetWindowLongPtrW,
    LoadCursorW, PostMessageW, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    UpdateLayeredWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, IDC_ARROW, IDC_HAND, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOW, ULW_ALPHA, WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_SETCURSOR, WM_SYSKEYDOWN, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

/// Parses a hotkey string like `"Ctrl+Alt+C"` or `"Ctrl+Alt+1"` or `"F9"` into `(mods, vk)`.
/// Matches `Program.TryHotkey` in C# identically.
pub fn try_hotkey(text: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk = 0u32;
    for raw_part in text.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "alt" => mods |= MOD_ALT,
            "ctrl" | "control" => mods |= MOD_CTRL,
            "shift" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            _ => {
                let name = if part.len() == 1 && part.as_bytes()[0].is_ascii_digit() {
                    format!("D{part}")
                } else {
                    part.to_string()
                };
                if vk != 0 || !name.as_bytes()[0].is_ascii_alphabetic() {
                    return None;
                }
                vk = wpf_key_name_to_vk(&name)?;
            }
        }
    }
    if vk != 0 {
        Some((mods, vk))
    } else {
        None
    }
}

/// Maps WPF `System.Windows.Input.Key` enum names (case-insensitive) to Win32 virtual keys.
pub fn wpf_key_name_to_vk(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() {
        return Some(bytes[0].to_ascii_uppercase() as u32);
    }
    if bytes.len() == 2 && bytes[0] == b'd' && bytes[1].is_ascii_digit() {
        return Some(bytes[1] as u32); // '0'..='9'
    }
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
    }
    if let Some(rest) = lower.strip_prefix("numpad") {
        if let Ok(n) = rest.parse::<u32>() {
            if n <= 9 {
                return Some(0x60 + n);
            }
        }
    }
    let vk = match lower.as_str() {
        "back" => 0x08,
        "tab" => 0x09,
        "return" | "enter" => 0x0D,
        "pause" => 0x13,
        "capital" | "capslock" => 0x14,
        "escape" => 0x1B,
        "space" => 0x20,
        "prior" | "pageup" => 0x21,
        "next" | "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "snapshot" | "printscreen" => 0x2C,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "multiply" => 0x6A,
        "add" => 0x6B,
        "separator" => 0x6C,
        "subtract" => 0x6D,
        "decimal" => 0x6E,
        "divide" => 0x6F,
        "numlock" => 0x90,
        "scroll" => 0x91,
        "oemsemicolon" | "oem1" => 0xBA,
        "oemplus" => 0xBB,
        "oemcomma" => 0xBC,
        "oemminus" => 0xBD,
        "oemperiod" => 0xBE,
        "oemquestion" | "oem2" => 0xBF,
        "oemtilde" | "oem3" => 0xC0,
        "oemopenbrackets" | "oem4" => 0xDB,
        "oempipe" | "oem5" => 0xDC,
        "oemclosebrackets" | "oem6" => 0xDD,
        "oemquotes" | "oem7" => 0xDE,
        "oem8" => 0xDF,
        "oembackslash" | "oem102" => 0xE2,
        _ => return None,
    };
    Some(vk)
}

/// Maps Win32 virtual key to WPF `Key` name.
pub fn vk_to_wpf_key_name(vk: u32) -> Option<String> {
    match vk {
        0x30..=0x39 => Some(format!("D{}", (vk - 0x30))),
        0x41..=0x5A => Some(((vk as u8) as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x70 + 1)),
        0x60..=0x69 => Some(format!("NumPad{}", vk - 0x60)),
        0x08 => Some("Back".into()),
        0x09 => Some("Tab".into()),
        0x0D => Some("Return".into()),
        0x13 => Some("Pause".into()),
        0x14 => Some("Capital".into()),
        0x1B => Some("Escape".into()),
        0x20 => Some("Space".into()),
        0x21 => Some("PageUp".into()),
        0x22 => Some("Next".into()),
        0x23 => Some("End".into()),
        0x24 => Some("Home".into()),
        0x25 => Some("Left".into()),
        0x26 => Some("Up".into()),
        0x27 => Some("Right".into()),
        0x28 => Some("Down".into()),
        0x2C => Some("Snapshot".into()),
        0x2D => Some("Insert".into()),
        0x2E => Some("Delete".into()),
        0x6A => Some("Multiply".into()),
        0x6B => Some("Add".into()),
        0x6D => Some("Subtract".into()),
        0x6E => Some("Decimal".into()),
        0x6F => Some("Divide".into()),
        0x90 => Some("NumLock".into()),
        0x91 => Some("Scroll".into()),
        0xBA => Some("OemSemicolon".into()),
        0xBB => Some("OemPlus".into()),
        0xBC => Some("OemComma".into()),
        0xBD => Some("OemMinus".into()),
        0xBE => Some("OemPeriod".into()),
        0xBF => Some("OemQuestion".into()),
        0xC0 => Some("OemTilde".into()),
        0xDB => Some("OemOpenBrackets".into()),
        0xDC => Some("OemPipe".into()),
        0xDD => Some("OemCloseBrackets".into()),
        0xDE => Some("OemQuotes".into()),
        0xDF => Some("Oem8".into()),
        0xE2 => Some("OemBackslash".into()),
        _ => None,
    }
}

pub struct Hotkey {
    window: HWND,
}

impl Hotkey {
    pub fn new(window: HWND) -> Self {
        Self { window }
    }

    pub fn set(&self, text: &str) -> bool {
        self.clear();
        let Some((mods, vk)) = try_hotkey(text) else {
            return false;
        };
        unsafe { RegisterHotKey(self.window, 1, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).is_ok() }
    }

    pub fn clear(&self) {
        unsafe {
            let _ = UnregisterHotKey(self.window, 1);
        }
    }

    /// Formats a pressed virtual key + modifiers (`MOD_CTRL|MOD_ALT|MOD_SHIFT|MOD_WIN`),
    /// returning `None` for bare modifier keys or plain keys without Ctrl/Alt/Win (unless F1..F24).
    pub fn describe(vk: u32, mods: u32) -> Option<String> {
        if matches!(
            vk,
            0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C | 0x00
        ) {
            return None;
        }
        let is_function = (0x70..=0x87).contains(&vk);
        if !is_function && (mods & (MOD_CTRL | MOD_ALT | MOD_WIN)) == 0 {
            return None;
        }
        let key_name = vk_to_wpf_key_name(vk)?;
        let mut text = String::new();
        if (mods & MOD_CTRL) != 0 {
            text.push_str("Ctrl+");
        }
        if (mods & MOD_ALT) != 0 {
            text.push_str("Alt+");
        }
        if (mods & MOD_SHIFT) != 0 {
            text.push_str("Shift+");
        }
        if (mods & MOD_WIN) != 0 {
            text.push_str("Win+");
        }
        text.push_str(&key_name);
        Some(text)
    }

    pub fn pretty(text: &str) -> String {
        let mut parts: Vec<String> = text.split('+').map(|s| s.to_string()).collect();
        if let Some(last) = parts.last_mut() {
            if let Some(vk) = wpf_key_name_to_vk(last) {
                if (0x30..=0x39).contains(&vk) {
                    *last = (vk - 0x30).to_string();
                } else if last.len() >= 3 && last[..3].eq_ignore_ascii_case("oem") {
                    let ch = unsafe { MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR) } & 0xFFFF;
                    if let Some(c) = char::from_u32(ch) {
                        if c > ' ' {
                            *last = c.to_string();
                        }
                    }
                }
            }
        }
        parts.join(" + ")
    }
}

// ---- Standalone ShortcutWindow (rounded layered Direct2D window) -----------

struct ShortcutGfx {
    _device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    tex: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    d2d: D2dRenderer,
    _target: ID2D1Bitmap1,
    width: u32,
    height: u32,
}

impl ShortcutGfx {
    fn new(w: u32, h: u32, dpi: f32) -> Option<Self> {
        unsafe {
            let mut device = None;
            let mut ctx = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            if D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )
            .is_err()
            {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    windows::Win32::Foundation::HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )
                .ok()?;
            }
            let device = device?;
            let ctx = ctx?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            device.CreateTexture2D(&desc, None, Some(&mut tex)).ok()?;
            let tex = tex?;

            let mut sdesc = desc;
            sdesc.BindFlags = 0;
            sdesc.Usage = D3D11_USAGE_STAGING;
            sdesc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            device.CreateTexture2D(&sdesc, None, Some(&mut staging)).ok()?;
            let staging = staging?;

            let surface: IDXGISurface = tex.cast().ok()?;
            let d2d = D2dRenderer::new(&device).ok()?;
            let target = d2d.bind_surface(&surface, dpi).ok()?;

            Some(Self {
                _device: device,
                ctx,
                tex,
                staging,
                d2d,
                _target: target,
                width: w,
                height: h,
            })
        }
    }
}

pub struct ShortcutWindow {
    pub hwnd: HWND,
    apply: Box<dyn FnMut(&str) -> bool>,
    on_close: Option<Box<dyn FnOnce(bool)>>,
    shown: String,
    hint: String,
    chosen: Option<String>,
    saved: bool,
    hover_btn: Option<usize>, // 0 = Cancel, 1 = Save
    down_btn: Option<usize>,
    dpi: f32,
    width_dip: f32,
    height_dip: f32,
    gfx: Option<ShortcutGfx>,
}

impl ShortcutWindow {
    const CLASS: &'static str = "ControlCentreShortcutWindow";

    pub fn open(
        current: &str,
        apply: impl FnMut(&str) -> bool + 'static,
        on_close: impl FnOnce(bool) + 'static,
    ) -> Option<HWND> {
        let class_w: Vec<u16> = Self::CLASS.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = "Change shortcut\0".encode_utf16().collect();
        unsafe {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(Self::wndproc),
                hInstance: HINSTANCE::default(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let width_dip = 408.0f32;
            let height_dip = 228.0f32;

            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                (sw - width_dip as i32) / 2,
                (sh - height_dip as i32) / 2,
                width_dip as i32,
                height_dip as i32,
                None,
                None,
                None,
                None,
            )
            .ok()?;

            let dpi_u = GetDpiForWindow(hwnd);
            let dpi = if dpi_u > 0 { dpi_u as f32 } else { 96.0 };
            let scale = dpi / 96.0;
            let pw = (width_dip * scale).round() as i32;
            let ph = (height_dip * scale).round() as i32;
            let px = (sw - pw) / 2;
            let py = (sh - ph) / 2;

            let mut state = ShortcutWindow {
                hwnd,
                apply: Box::new(apply),
                on_close: Some(Box::new(on_close)),
                shown: Hotkey::pretty(current),
                hint: "Press the new keys".to_string(),
                chosen: None,
                saved: false,
                hover_btn: None,
                down_btn: None,
                dpi,
                width_dip,
                height_dip,
                gfx: ShortcutGfx::new(pw.max(1) as u32, ph.max(1) as u32, dpi),
            };
            state.render_layered(Some((px, py)));

            let boxed = Box::new(RefCell::new(state));
            let raw = Box::into_raw(boxed);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            Some(hwnd)
        }
    }

    fn cancel_rect(&self) -> D2D_RECT_F {
        let cx = self.width_dip * 0.5;
        D2D_RECT_F {
            left: cx - 136.0,
            top: self.height_dip - 64.0,
            right: cx - 6.0,
            bottom: self.height_dip - 24.0,
        }
    }

    fn save_rect(&self) -> D2D_RECT_F {
        let cx = self.width_dip * 0.5;
        D2D_RECT_F {
            left: cx + 6.0,
            top: self.height_dip - 64.0,
            right: cx + 136.0,
            bottom: self.height_dip - 24.0,
        }
    }

    fn hit_button(&self, x_px: i32, y_px: i32) -> Option<usize> {
        let scale = self.dpi / 96.0;
        let x = x_px as f32 / scale;
        let y = y_px as f32 / scale;
        let r0 = self.cancel_rect();
        if x >= r0.left && x <= r0.right && y >= r0.top && y <= r0.bottom {
            return Some(0);
        }
        let r1 = self.save_rect();
        if x >= r1.left && x <= r1.right && y >= r1.top && y <= r1.bottom {
            return Some(1);
        }
        None
    }

    fn press(&mut self, vk: u32, mods: u32) {
        if mods == 0 && vk == VK_ESCAPE.0 as u32 {
            self.request_close();
            return;
        }
        if mods == 0 && vk == VK_RETURN.0 as u32 {
            self.save();
            return;
        }
        match Hotkey::describe(vk, mods) {
            None => {
                self.hint = "Include Ctrl, Alt or Win, or use an F key".to_string();
                self.render_layered(None);
            }
            Some(text) => {
                self.shown = Hotkey::pretty(&text);
                self.chosen = Some(text);
                self.hint = "Press Save to use it".to_string();
                self.render_layered(None);
            }
        }
    }

    fn request_close(&self) {
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    fn save(&mut self) {
        let close = match &self.chosen {
            None => true,
            Some(c) => {
                if (self.apply)(c) {
                    self.saved = true;
                    true
                } else {
                    self.hint = "Another program is using that. Try a different one.".to_string();
                    self.render_layered(None);
                    false
                }
            }
        };
        if close {
            self.request_close();
        }
    }

    fn render_layered(&mut self, pos_override: Option<(i32, i32)>) {
        let scale = self.dpi / 96.0;
        let w = (self.width_dip * scale).round().max(1.0) as u32;
        let h = (self.height_dip * scale).round().max(1.0) as u32;
        let bgra = match self.draw_pixels(w, h) {
            Some(p) => p,
            None => return,
        };
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbmp) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                if !bits.is_null() {
                    std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
                }
                let old = SelectObject(mem_dc, hbmp);
                let sz = SIZE {
                    cx: w as i32,
                    cy: h as i32,
                };
                let pt_src = POINT { x: 0, y: 0 };
                let pt_dst = pos_override.map(|(x, y)| POINT { x, y });
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    self.hwnd,
                    None,
                    pt_dst.as_ref().map(|p| p as *const POINT),
                    Some(&sz),
                    mem_dc,
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(mem_dc, old);
                let _ = DeleteObject(hbmp);
            }
            let _ = DeleteDC(mem_dc);
        }
    }

    fn draw_pixels(&mut self, w: u32, h: u32) -> Option<Vec<u8>> {
        if self
            .gfx
            .as_ref()
            .is_none_or(|g| g.width != w || g.height != h)
        {
            self.gfx = ShortcutGfx::new(w, h, self.dpi);
        }
        let r_cancel = self.cancel_rect();
        let r_save = self.save_rect();
        let gfx = self.gfx.as_ref()?;
        let d2d = &gfx.d2d;
        unsafe {
            d2d.dc.BeginDraw();
            d2d.dc.Clear(Some(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let outer = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width_dip,
                bottom: self.height_dip,
            };
            d2d.fill_rounded_rect(outer, 28.0, parse_color(Some("#F22C2C2E"), "#2C2C2E"));
            d2d.draw_rounded_border(outer, 28.0, 1.2, None, 1.0);

            let white = parse_color(Some("#FFFFFF"), "#FFFFFF");
            let dim = parse_color(Some("#99FFFFFF"), "#FFFFFF");

            d2d.draw_text(
                "Change shortcut",
                false,
                20.0,
                W_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F {
                    left: 24.0,
                    top: 24.0,
                    right: self.width_dip - 24.0,
                    bottom: 54.0,
                },
                white,
            );

            d2d.draw_text(
                &self.shown,
                false,
                26.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F {
                    left: 24.0,
                    top: 66.0,
                    right: self.width_dip - 24.0,
                    bottom: 106.0,
                },
                white,
            );

            d2d.draw_text(
                &self.hint,
                false,
                13.0,
                W_NORMAL,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                true,
                false,
                D2D_RECT_F {
                    left: 24.0,
                    top: 112.0,
                    right: self.width_dip - 24.0,
                    bottom: 150.0,
                },
                dim,
            );

            let cancel_bg = if self.hover_btn == Some(0) {
                parse_color(Some("#3DFFFFFF"), "#FFFFFF")
            } else {
                parse_color(Some("#2BFFFFFF"), "#FFFFFF")
            };
            d2d.fill_rounded_rect(r_cancel, 20.0, cancel_bg);
            d2d.draw_rounded_border(r_cancel, 20.0, 1.0, None, 1.0);
            d2d.draw_text(
                "Cancel",
                false,
                14.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                r_cancel,
                white,
            );

            let save_bg = if self.hover_btn == Some(1) {
                parse_color(Some("#2494FF"), "#0A84FF")
            } else {
                parse_color(Some("#0A84FF"), "#0A84FF")
            };
            d2d.fill_rounded_rect(r_save, 20.0, save_bg);
            d2d.draw_rounded_border(r_save, 20.0, 1.0, None, 1.0);
            d2d.draw_text(
                "Save",
                false,
                14.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                r_save,
                white,
            );

            if d2d.dc.EndDraw(None, None).is_err() {
                self.gfx = None;
                return None;
            }

            gfx.ctx.CopyResource(&gfx.staging, &gfx.tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            gfx.ctx
                .Map(&gfx.staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .ok()?;
            let mut out = vec![0u8; (w * h * 4) as usize];
            let src = map.pData as *const u8;
            let row = (w * 4) as usize;
            for y in 0..h as usize {
                let s = std::slice::from_raw_parts(src.add(y * map.RowPitch as usize), row);
                out[y * row..(y + 1) * row].copy_from_slice(s);
            }
            gfx.ctx.Unmap(&gfx.staging, 0);
            Some(out)
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<ShortcutWindow>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let boxed = Box::from_raw(ptr);
            let mut state = boxed.into_inner();
            let saved = state.saved;
            if let Some(cb) = state.on_close.take() {
                cb(saved);
            }
            return LRESULT(0);
        }
        if msg == WM_CLOSE {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        let Ok(mut this) = (*ptr).try_borrow_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        match msg {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam.0 as u32;
                let mut mods = 0u32;
                if (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 {
                    mods |= MOD_CTRL;
                }
                if (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 {
                    mods |= MOD_ALT;
                }
                if (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 {
                    mods |= MOD_SHIFT;
                }
                if (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0
                {
                    mods |= MOD_WIN;
                }
                this.press(vk, mods);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let hit = this.hit_button(x, y);
                if hit != this.hover_btn {
                    this.hover_btn = hit;
                    this.render_layered(None);
                }
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let cur = if this.hover_btn.is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                if let Ok(c) = LoadCursorW(None, cur) {
                    windows::Win32::UI::WindowsAndMessaging::SetCursor(c);
                }
                LRESULT(1)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                this.down_btn = this.hit_button(x, y);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let hit = this.hit_button(x, y);
                let down = this.down_btn.take();
                if hit.is_some() && hit == down {
                    match hit {
                        Some(0) => this.request_close(),
                        Some(1) => this.save(),
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_NCHITTEST => DefWindowProcW(hwnd, msg, wparam, lparam),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
