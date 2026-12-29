use crate::d2d::{color_with_alpha, parse_color, D2dRenderer, W_NORMAL};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

const CF_UNICODETEXT: u32 = 13;

/// WPF `BackEase` with `EasingMode.EaseOut`.
pub fn back_ease_out(t: f32, amplitude: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let s = 1.0 - t;
    1.0 - (s * s * s - s * amplitude * (s * std::f32::consts::PI).sin())
}

/// Simple spring/tween scalar animation.
#[derive(Clone)]
pub struct ScalarAnim {
    pub from: f32,
    pub to: f32,
    pub start: Instant,
    pub duration: Duration,
    pub back_amp: f32,
}

impl ScalarAnim {
    pub fn constant(val: f32) -> Self {
        Self {
            from: val,
            to: val,
            start: Instant::now() - Duration::from_secs(10),
            duration: Duration::from_millis(1),
            back_amp: 0.0,
        }
    }

    pub fn new(from: f32, to: f32, ms: u64, back_amp: f32) -> Self {
        Self {
            from,
            to,
            start: Instant::now(),
            duration: Duration::from_millis(ms.max(1)),
            back_amp,
        }
    }

    pub fn value(&self) -> f32 {
        let t = (self.start.elapsed().as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        if t >= 1.0 {
            return self.to;
        }
        let eased = if self.back_amp > 0.0 {
            back_ease_out(t, self.back_amp)
        } else {
            t
        };
        self.from + (self.to - self.from) * eased
    }

    pub fn active(&self) -> bool {
        self.start.elapsed() < self.duration
    }
}

/// Custom single-line Direct2D TextBox supporting keyboard, caret, selection, and clipboard.
#[derive(Clone, Debug)]
pub struct TextBoxState {
    pub text: String,
    pub caret: usize,  // byte index at char boundary
    pub anchor: usize, // selection start byte index
    pub scroll_x: f32,
    pub rect: D2D_RECT_F,
    pub focused: bool,
    pub blink_epoch: Instant,
}

impl TextBoxState {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let len = text.len();
        Self {
            text,
            caret: len,
            anchor: len,
            scroll_x: 0.0,
            rect: D2D_RECT_F::default(),
            focused: false,
            blink_epoch: Instant::now(),
        }
    }

    fn sel_range(&self) -> (usize, usize) {
        if self.caret <= self.anchor {
            (self.caret, self.anchor)
        } else {
            (self.anchor, self.caret)
        }
    }

    fn delete_selection(&mut self) -> bool {
        let (a, b) = self.sel_range();
        if a == b {
            return false;
        }
        self.text.replace_range(a..b, "");
        self.caret = a;
        self.anchor = a;
        true
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        self.text[..idx]
            .char_indices()
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0)
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        if idx >= self.text.len() {
            return self.text.len();
        }
        let ch = self.text[idx..].chars().next().unwrap();
        idx + ch.len_utf8()
    }

    pub fn insert_str(&mut self, s: &str) {
        let filtered: String = s.chars().filter(|&c| c != '\r' && c != '\n').collect();
        self.delete_selection();
        self.text.insert_str(self.caret, &filtered);
        self.caret += filtered.len();
        self.anchor = self.caret;
        self.blink_epoch = Instant::now();
    }

    pub fn on_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        let mut buf = [0u8; 4];
        self.insert_str(ch.encode_utf8(&mut buf));
    }

    pub fn on_keydown(&mut self, owner: HWND, vk: u32, ctrl: bool, shift: bool) -> bool {
        self.blink_epoch = Instant::now();
        match vk {
            0x25 => {
                // Left
                if !shift && self.caret != self.anchor {
                    let (a, _) = self.sel_range();
                    self.caret = a;
                    self.anchor = a;
                } else {
                    self.caret = self.prev_char_boundary(self.caret);
                    if !shift {
                        self.anchor = self.caret;
                    }
                }
                true
            }
            0x27 => {
                // Right
                if !shift && self.caret != self.anchor {
                    let (_, b) = self.sel_range();
                    self.caret = b;
                    self.anchor = b;
                } else {
                    self.caret = self.next_char_boundary(self.caret);
                    if !shift {
                        self.anchor = self.caret;
                    }
                }
                true
            }
            0x24 => {
                // Home
                self.caret = 0;
                if !shift {
                    self.anchor = 0;
                }
                true
            }
            0x23 => {
                // End
                self.caret = self.text.len();
                if !shift {
                    self.anchor = self.caret;
                }
                true
            }
            0x08 => {
                // Backspace
                if !self.delete_selection() && self.caret > 0 {
                    let prev = self.prev_char_boundary(self.caret);
                    self.text.replace_range(prev..self.caret, "");
                    self.caret = prev;
                    self.anchor = prev;
                }
                true
            }
            0x2E => {
                // Delete
                if !self.delete_selection() && self.caret < self.text.len() {
                    let next = self.next_char_boundary(self.caret);
                    self.text.replace_range(self.caret..next, "");
                }
                true
            }
            0x41 if ctrl => {
                // Ctrl+A
                self.anchor = 0;
                self.caret = self.text.len();
                true
            }
            0x43 if ctrl => {
                // Ctrl+C
                let (a, b) = self.sel_range();
                if a != b {
                    set_clipboard_text(owner, &self.text[a..b]);
                }
                true
            }
            0x58 if ctrl => {
                // Ctrl+X
                let (a, b) = self.sel_range();
                if a != b {
                    set_clipboard_text(owner, &self.text[a..b]);
                    self.delete_selection();
                }
                true
            }
            0x56 if ctrl => {
                // Ctrl+V
                if let Some(clip) = get_clipboard_text(owner) {
                    self.insert_str(&clip);
                }
                true
            }
            _ => false,
        }
    }

    pub fn hit_test_x(&self, d2d: &D2dRenderer, click_x: f32) -> usize {
        let local_x = (click_x - (self.rect.left + 8.0) + self.scroll_x).max(0.0);
        let Some(fmt) = d2d.fonts.text_format(
            false,
            14.0,
            W_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
        ) else {
            return self.text.len();
        };
        let Some(layout) = d2d.fonts.make_layout(&self.text, &fmt, 10000.0, 28.0) else {
            return self.text.len();
        };
        unsafe {
            let mut trailing = false.into();
            let mut inside = false.into();
            let mut metrics = Default::default();
            if layout
                .HitTestPoint(local_x, 14.0, &mut trailing, &mut inside, &mut metrics)
                .is_ok()
            {
                let utf16_pos = metrics.textPosition as usize
                    + if trailing.as_bool() {
                        metrics.length as usize
                    } else {
                        0
                    };
                utf16_offset_to_utf8(&self.text, utf16_pos)
            } else {
                self.text.len()
            }
        }
    }

    pub fn draw(&mut self, d2d: &D2dRenderer, rect: D2D_RECT_F, alpha: f32) {
        self.rect = rect;
        let bg = parse_color(Some("#2BFFFFFF"), "#FFFFFF");
        d2d.fill_rounded_rect(rect, 6.0, color_with_alpha(bg, alpha));
        if self.focused {
            d2d.draw_rounded_border(
                rect,
                6.0,
                1.2,
                Some(parse_color(Some("#88FFFFFF"), "#FFFFFF")),
                alpha,
            );
        }

        let inner_w = (rect.right - rect.left - 16.0).max(1.0);
        let Some(fmt) = d2d.fonts.text_format(
            false,
            14.0,
            W_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
        ) else {
            return;
        };
        let Some(layout) = d2d
            .fonts
            .make_layout(&self.text, &fmt, 10000.0, rect.bottom - rect.top)
        else {
            return;
        };

        let caret_u16 = self.text[..self.caret].encode_utf16().count() as u32;
        let mut caret_x = 0.0f32;
        let mut caret_y = 0.0f32;
        let mut caret_m = Default::default();
        unsafe {
            let _ = layout.HitTestTextPosition(caret_u16, false, &mut caret_x, &mut caret_y, &mut caret_m);
        }
        if caret_x - self.scroll_x > inner_w {
            self.scroll_x = caret_x - inner_w + 4.0;
        } else if caret_x - self.scroll_x < 0.0 {
            self.scroll_x = (caret_x - 4.0).max(0.0);
        }

        let clip = D2D_RECT_F {
            left: rect.left + 6.0,
            top: rect.top,
            right: rect.right - 6.0,
            bottom: rect.bottom,
        };
        unsafe {
            d2d.dc.PushAxisAlignedClip(
                &clip,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );

            // Selection highlight
            let (sa, sb) = self.sel_range();
            if self.focused && sa != sb {
                let u_a = self.text[..sa].encode_utf16().count() as u32;
                let u_b = self.text[..sb].encode_utf16().count() as u32;
                let (mut xa, mut ya, mut xb, mut yb) = (0.0, 0.0, 0.0, 0.0);
                let (mut ma, mut mb) = (Default::default(), Default::default());
                let _ = layout.HitTestTextPosition(u_a, false, &mut xa, &mut ya, &mut ma);
                let _ = layout.HitTestTextPosition(u_b, false, &mut xb, &mut yb, &mut mb);
                let sel_rect = D2D_RECT_F {
                    left: rect.left + 8.0 + xa - self.scroll_x,
                    top: rect.top + 5.0,
                    right: rect.left + 8.0 + xb - self.scroll_x,
                    bottom: rect.bottom - 5.0,
                };
                if let Some(sb_brush) =
                    d2d.solid(color_with_alpha(parse_color(Some("#880A84FF"), "#0A84FF"), alpha))
                {
                    d2d.dc.FillRectangle(&sel_rect, &sb_brush);
                }
            }

            if let Some(fg) = d2d.solid(color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha)) {
                d2d.dc.DrawTextLayout(
                    D2D_POINT_2F {
                        x: rect.left + 8.0 - self.scroll_x,
                        y: rect.top,
                    },
                    &layout,
                    &fg,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                );
            }

            // Caret
            if self.focused && ((self.blink_epoch.elapsed().as_millis() / 500) % 2 == 0) {
                let cx = rect.left + 8.0 + caret_x - self.scroll_x;
                if let Some(fg) = d2d.solid(color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha)) {
                    d2d.dc.DrawLine(
                        D2D_POINT_2F { x: cx, y: rect.top + 6.0 },
                        D2D_POINT_2F { x: cx, y: rect.bottom - 6.0 },
                        &fg,
                        1.5,
                        None,
                    );
                }
            }

            d2d.dc.PopAxisAlignedClip();
        }
    }
}

fn utf16_offset_to_utf8(s: &str, u16_off: usize) -> usize {
    let mut acc = 0usize;
    for (i, ch) in s.char_indices() {
        if acc >= u16_off {
            return i;
        }
        acc += ch.len_utf16();
    }
    s.len()
}

pub fn set_clipboard_text(owner: HWND, text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    unsafe {
        if OpenClipboard(owner).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                if SetClipboardData(CF_UNICODETEXT, windows::Win32::Foundation::HANDLE(hmem.0))
                    .is_err()
                {
                    let _ = GlobalFree(hmem);
                }
            } else {
                let _ = GlobalFree(hmem);
            }
        }
        let _ = CloseClipboard();
    }
}

fn get_clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(owner).is_err() {
            return None;
        }
        let res = (|| -> Option<String> {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hmem = HGLOBAL(h.0);
            let max_u16 = GlobalSize(hmem) / 2;
            if max_u16 == 0 {
                return None;
            }
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let slice = std::slice::from_raw_parts(ptr, max_u16);
            let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let s = String::from_utf16_lossy(&slice[..len]);
            let _ = GlobalUnlock(hmem);
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}

/// Draws a thin floating pill scrollbar matching `SlimScrollBar` in `Editing.cs`.
pub fn draw_slim_scrollbar(
    d2d: &D2dRenderer,
    viewport: D2D_RECT_F,
    scroll_y: f32,
    content_h: f32,
    hovered: bool,
    dragging: bool,
    alpha: f32,
) -> Option<D2D_RECT_F> {
    let view_h = viewport.bottom - viewport.top;
    if content_h <= view_h + 1.0 {
        return None;
    }
    let ratio = (view_h / content_h).clamp(0.05, 1.0);
    let thumb_h = (view_h * ratio).max(28.0);
    let max_scroll = (content_h - view_h).max(1.0);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let top = viewport.top + frac * (view_h - thumb_h);
    let w = if hovered || dragging { 7.0 } else { 4.0 };
    let color = if dragging {
        "#BBFFFFFF"
    } else if hovered {
        "#99FFFFFF"
    } else {
        "#55FFFFFF"
    };
    let thumb_rect = D2D_RECT_F {
        left: viewport.right - w,
        top,
        right: viewport.right,
        bottom: top + thumb_h,
    };
    d2d.fill_rounded_rect(
        thumb_rect,
        w * 0.5,
        color_with_alpha(parse_color(Some(color), "#FFFFFF"), alpha),
    );
    Some(D2D_RECT_F {
        left: viewport.right - 10.0,
        top,
        right: viewport.right + 2.0,
        bottom: top + thumb_h,
    })
}

/// Native Windows Open File Dialog.
pub fn open_file_dialog(owner: HWND, filter: &[(&str, &str)], deref_links: bool) -> Option<PathBuf> {
    let mut filter_w: Vec<u16> = Vec::new();
    for (desc, pat) in filter {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let mut file_buf = vec![0u16; 4096];
    let mut flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST;
    if !deref_links {
        flags |= OFN_NODEREFERENCELINKS;
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        Flags: flags,
        ..Default::default()
    };
    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
            Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..end])))
        } else {
            None
        }
    }
}

/// Native Windows Save File Dialog.
pub fn save_file_dialog(owner: HWND, filter: &[(&str, &str)], default_name: &str) -> Option<PathBuf> {
    let mut filter_w: Vec<u16> = Vec::new();
    for (desc, pat) in filter {
        filter_w.extend(desc.encode_utf16());
        filter_w.push(0);
        filter_w.extend(pat.encode_utf16());
        filter_w.push(0);
    }
    filter_w.push(0);

    let mut file_buf = vec![0u16; 4096];
    let def_w: Vec<u16> = default_name.encode_utf16().collect();
    let n = def_w.len().min(file_buf.len() - 1);
    file_buf[..n].copy_from_slice(&def_w[..n]);

    let def_ext: Vec<u16> = "json\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter_w.as_ptr()),
        lpstrFile: PWSTR(file_buf.as_mut_ptr()),
        nMaxFile: file_buf.len() as u32,
        lpstrDefExt: PCWSTR(def_ext.as_ptr()),
        Flags: OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe {
        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
            Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..end])))
        } else {
            None
        }
    }
}
