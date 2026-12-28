use crate::audio::{Audio, AudioApp, AudioOutput};
use crate::bluetooth::{BluetoothDevices, BluetoothItem};
use crate::config::{Catalog, Config, Layout, LayoutFile, TileConfig, COLUMNS, MAX_ROWS};
use crate::d2d::{
    color_with_alpha, parse_color, save_bgra_png, ui_const, D2dRenderer, W_BOLD, W_MEDIUM,
    W_NORMAL, W_SEMIBOLD,
};
use crate::glass::Snapshot;
use crate::gpu::{GlassShape, GpuBackdrop};
use crate::power::{Hdr, Power};
use crate::sheets::{
    make_import_confirm_details, ActiveSheet, BluetoothSheetState, ConfirmAction, SheetClickAction,
    SheetKind, TileEditorState, PAGES,
};
use crate::switches::{DoNotDisturb, NightLight};
use crate::system_controls::{
    Brightness, Media, MediaSnapshot, RadioSnapshot, Radios, Shell, Stats, SystemToggles,
};
use crate::ui_widgets::{open_file_dialog, save_file_dialog, ScalarAnim};
use chrono::{Datelike, Local, NaiveDate};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Devices::Radios::RadioKind;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1Bitmap1, D2D1_ELLIPSE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11RenderTargetView,
    ID3D11ShaderResourceView, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGIOutput1, IDXGISurface, IDXGISwapChain1, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplaySettingsW, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromPoint, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DEVMODEW, DIB_RGB_COLORS,
    ENUM_CURRENT_SETTINGS, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, GetCurrentProcess, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetCursorPos, GetWindowLongPtrW, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, SWP_NOACTIVATE, SW_HIDE, SW_SHOW,
    SW_SHOWNOACTIVATE, WA_INACTIVE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_ACTIVATE, WM_APP,
    WM_CHAR, WM_CLOSE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_BG: u32 = WM_APP + 10;
const WM_APP_VSYNC: u32 = WM_APP + 11;
const TIMER_TICK: usize = 2;

const STRIPS_PER_ROW: usize = 9;

pub enum BgEvent {
    Radios(RadioSnapshot),
    Media(MediaSnapshot),
    Brightness { monitor: (i32, i32), value: Option<f64> },
    StepBrightness { monitor: (i32, i32), value: Option<f64> },
    BluetoothList { has_bt: bool, bt_on: bool, devices: Vec<BluetoothItem> },
    BluetoothSetResult { container: windows::core::GUID, ok: bool },
}

#[derive(Clone)]
enum HitAction {
    TileButton(usize),
    ConnectivityAirplane,
    ConnectivityWifi,
    ConnectivityBluetooth,
    ConnectivityBluetoothMore,
    ConnectivityNetwork,
    MediaKey(u8),
    PowerMode(usize),
    Slider { tile_idx: usize, is_brightness: bool, rect: D2D_RECT_F },
    EditRemove(usize),
    EditOptions(usize),
    EditResize(usize),
    EditDrag(usize),
    ToolbarAdd,
    ToolbarSmaller,
    ToolbarBigger,
    ToolbarImport,
    ToolbarExport,
    ToolbarDone,
    MixerOutputChip(String, bool),
    MixerSlider { strip_idx: usize, rect: D2D_RECT_F },
    MixerMute(usize),
    MixerRouteOpen(usize),
    MixerRoutePick(Option<String>),
    MixerRouteBack,
    MixerDone,
    Background,
}

struct HitItem {
    rect: D2D_RECT_F,
    action: HitAction,
    tooltip: Option<String>,
    cursor_hand: bool,
    cursor_move: bool,
    press_key: Option<u64>,
}

struct MixerStripData {
    name: String,
    is_master: bool,
    app_index: Option<usize>,
    level: f64,
    muted: bool,
    can_route: bool,
    route_label: String,
    route_tooltip: String,
    app_path: Option<String>,
    system_sounds: bool,
}

pub struct Overlay {
    pub hwnd: HWND,
    pub config: Config,
    pub visible: bool,
    pub editing: bool,
    pub monitor_point: (i32, i32),
    pub skip_unchanged: bool,
    pub live_frames: usize,

    // Monitor & DPI geometry
    bounds: RECT,
    dpi: f32,
    screen_w: f32,
    screen_h: f32,
    zoom: f32,

    // Lifecycle & animation
    closing: bool,
    busy: bool,
    warming: bool,
    open_frames: u32,
    opening_epoch: u64,
    lost_focus_at: Option<Instant>,
    fade_anim: ScalarAnim,
    pop_anim: ScalarAnim,
    edit_start: Instant,
    press_anims: HashMap<u64, ScalarAnim>,

    // Graphics: GPU live backdrop + D3D11/D2D swapchain + CPU still fallback
    gpu: Option<GpuBackdrop>,
    d3d_device: Option<ID3D11Device>,
    d3d_ctx: Option<ID3D11DeviceContext>,
    swap_chain: Option<IDXGISwapChain1>,
    d2d: Option<D2dRenderer>,
    ui_tex: Option<ID3D11Texture2D>,
    ui_srv: Option<ID3D11ShaderResourceView>,
    ui_d2d_target: Option<ID2D1Bitmap1>,
    ui_dirty: bool,
    ui_pop_drawn: f32,
    live: bool,
    capturing: bool,
    showing_live: bool,
    shot_bgra: Option<(u32, u32, Vec<u8>)>,
    plain_bmp: Option<ID2D1Bitmap>,
    backdrop_bmp: Option<ID2D1Bitmap>,
    glass_snap: Option<Snapshot>,
    tile_lenses: Vec<Option<ID2D1Bitmap>>,
    mixer_lenses: Vec<Option<ID2D1Bitmap>>,
    drawn_shapes: Vec<GlassShape>,
    drawn_amount: f32,
    dirty: bool,
    presented_last_frame: bool,

    // Live system data caches
    radios: RadioSnapshot,
    media: MediaSnapshot,
    media_art_bmp: Option<ID2D1Bitmap>,
    media_art_key: String,
    brightness_level: f64,
    brightness_available: bool,
    brightness_known: bool,
    brightness_touched: bool,
    cpu_val: f64,
    ram_val: f64,
    disk_val: f64,
    vol_level: Option<f64>,
    vol_muted: bool,
    mic_muted: bool,
    dark_mode: bool,
    hdr_on: bool,
    night_light_on: bool,
    focus_on: bool,
    battery_info: (Option<i32>, bool, Option<Duration>),
    power_has_modes: bool,
    power_mode: Option<windows::core::GUID>,

    // Brightness keys state
    brightness_steps: i32,
    reading_brightness: bool,

    // Mixer state
    mixer_open: bool,
    mixer_outputs: Vec<AudioOutput>,
    mixer_apps: Vec<AudioApp>,
    mixer_strips: Vec<MixerStripData>,
    mixer_choosing_app: Option<usize>,
    mixer_signature: String,
    app_icon_cache: HashMap<String, Option<ID2D1Bitmap>>,

    // Modal sheet
    sheet: Option<ActiveSheet>,

    // Input & hit testing
    hits: Vec<HitItem>,
    mouse: (f32, f32),
    hovered_tooltip: Option<String>,
    hovered_cursor: u8, // 0=arrow, 1=hand, 2=sizeall
    mouse_down_action: Option<HitAction>,
    mouse_down_press_key: Option<u64>,
    dragging_tile: Option<(usize, (f32, f32), (f32, f32))>, // (idx, start_board_xy, delta_board_xy)
    dragging_slider: Option<(bool, usize, D2D_RECT_F)>,     // (is_mixer, idx, screen_rect)
    drag_sheet_text: bool,

    // Async background channel
    bg_tx: Sender<BgEvent>,
    bg_rx: Receiver<BgEvent>,

    // VSync pacer thread state
    vsync_active: Arc<AtomicBool>,
    vsync_pending: Arc<AtomicBool>,
    vsync_output: Arc<Mutex<Option<IDXGIOutput1>>>,
    vsync_hz: Arc<AtomicU32>,
    vsync_thread: Option<std::thread::Thread>,
}

impl Overlay {
    const CLASS: &'static str = "ControlCentreOverlayWindow";

    pub fn new(config: Config) -> Box<Self> {
        let (bg_tx, bg_rx) = mpsc::channel();
        let mut boxed = Box::new(Self {
            hwnd: HWND::default(),
            config,
            visible: false,
            editing: false,
            monitor_point: (0, 0),
            skip_unchanged: true,
            live_frames: 0,
            bounds: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi: 96.0,
            screen_w: 1920.0,
            screen_h: 1080.0,
            zoom: 1.0,
            closing: false,
            busy: false,
            warming: false,
            open_frames: 0,
            opening_epoch: 0,
            lost_focus_at: None,
            fade_anim: ScalarAnim::constant(0.0),
            pop_anim: ScalarAnim::constant(1.0),
            edit_start: Instant::now(),
            press_anims: HashMap::new(),
            gpu: None,
            d3d_device: None,
            d3d_ctx: None,
            swap_chain: None,
            d2d: None,
            ui_tex: None,
            ui_srv: None,
            ui_d2d_target: None,
            ui_dirty: true,
            ui_pop_drawn: -1.0,
            live: false,
            capturing: false,
            showing_live: false,
            shot_bgra: None,
            plain_bmp: None,
            backdrop_bmp: None,
            glass_snap: None,
            tile_lenses: Vec::new(),
            mixer_lenses: Vec::new(),
            drawn_shapes: Vec::new(),
            drawn_amount: -1.0,
            dirty: true,
            presented_last_frame: false,
            radios: RadioSnapshot::default(),
            media: MediaSnapshot::default(),
            media_art_bmp: None,
            media_art_key: String::new(),
            brightness_level: 0.0,
            brightness_available: true,
            brightness_known: false,
            brightness_touched: false,
            cpu_val: 0.0,
            ram_val: 0.0,
            disk_val: 0.0,
            vol_level: None,
            vol_muted: false,
            mic_muted: false,
            dark_mode: false,
            hdr_on: false,
            night_light_on: false,
            focus_on: false,
            battery_info: (None, true, None),
            power_has_modes: false,
            power_mode: None,
            brightness_steps: 0,
            reading_brightness: false,
            mixer_open: false,
            mixer_outputs: Vec::new(),
            mixer_apps: Vec::new(),
            mixer_strips: Vec::new(),
            mixer_choosing_app: None,
            mixer_signature: String::new(),
            app_icon_cache: HashMap::new(),
            sheet: None,
            hits: Vec::new(),
            mouse: (-1000.0, -1000.0),
            hovered_tooltip: None,
            hovered_cursor: 0,
            mouse_down_action: None,
            mouse_down_press_key: None,
            dragging_tile: None,
            dragging_slider: None,
            drag_sheet_text: false,
            bg_tx,
            bg_rx,
            vsync_active: Arc::new(AtomicBool::new(false)),
            vsync_pending: Arc::new(AtomicBool::new(false)),
            vsync_output: Arc::new(Mutex::new(None)),
            vsync_hz: Arc::new(AtomicU32::new(60)),
            vsync_thread: None,
        });
        boxed.ensure_window();
        boxed.start_vsync_thread();
        boxed
    }

    pub fn ensure_window(&mut self) -> HWND {
        if !self.hwnd.is_invalid() && self.hwnd.0 != std::ptr::null_mut() {
            return self.hwnd;
        }
        let class_w: Vec<u16> = Self::CLASS.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = "Control Centre\0".encode_utf16().collect();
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
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
            .expect("CreateWindowExW Overlay");
            self.hwnd = hwnd;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, self as *mut Overlay as isize);
            hwnd
        }
    }

    fn start_vsync_thread(&mut self) {
        if self.vsync_thread.is_some() {
            return;
        }
        let active = self.vsync_active.clone();
        let pending = self.vsync_pending.clone();
        let out_slot = self.vsync_output.clone();
        let hz_slot = self.vsync_hz.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        let handle = std::thread::spawn(move || {
            let timer = unsafe {
                CreateWaitableTimerExW(
                    None,
                    PCWSTR::null(),
                    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_ALL_ACCESS.0,
                )
                .ok()
            };
            let mut last_tick = Instant::now();
            loop {
                if !active.load(Ordering::Acquire) {
                    std::thread::park();
                    last_tick = Instant::now();
                    continue;
                }
                let hz = hz_slot.load(Ordering::Relaxed).clamp(30, 360) as f64;
                let period = Duration::from_secs_f64(1.0 / hz);

                let out_opt = out_slot.lock().ok().and_then(|g| g.clone());
                if let Some(ref out) = out_opt {
                    let _ = unsafe { out.WaitForVBlank() };
                } else {
                    let _ = unsafe { DwmFlush() };
                }

                // Enforce the monitor's refresh period if WaitForVBlank returns early (e.g. VRR/G-Sync).
                let elapsed = last_tick.elapsed();
                if elapsed < period {
                    let rem = period - elapsed;
                    if let Some(t) = timer {
                        let due_100ns = -((rem.as_nanos() / 100) as i64).max(1);
                        unsafe {
                            if SetWaitableTimer(t, &due_100ns, 0, None, None, false).is_ok() {
                                let _ = WaitForSingleObject(t, INFINITE);
                            }
                        }
                    } else {
                        std::thread::sleep(rem);
                    }
                }
                last_tick = Instant::now();

                if !active.load(Ordering::Acquire) {
                    continue;
                }
                if !pending.swap(true, Ordering::AcqRel) {
                    unsafe {
                        let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_VSYNC, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
        self.vsync_thread = Some(handle.thread().clone());
    }

    fn set_vsync_active(&self, on: bool) {
        self.vsync_active.store(on, Ordering::Release);
        if on {
            self.vsync_pending.store(false, Ordering::Release);
            if let Some(ref t) = self.vsync_thread {
                t.unpark();
            }
        }
    }

    pub fn has_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    pub fn gpu_captured_brightness(&self) -> f64 {
        self.gpu
            .as_ref()
            .map(|g| g.captured_brightness())
            .unwrap_or(-1.0)
    }

    pub fn toggle(&mut self) {
        if self.visible && !self.closing && !self.warming {
            self.dismiss();
        } else {
            self.open();
        }
    }

    pub fn toggle_from_click(&mut self, within_ms: u64) {
        let closed_by_click = self
            .lost_focus_at
            .map(|t| t.elapsed() < Duration::from_millis(within_ms))
            .unwrap_or(false);
        self.lost_focus_at = None;
        if !closed_by_click {
            self.toggle();
        }
    }

    pub fn warm_up(&mut self) {
        if self.visible {
            return;
        }
        // Pre-initialize only the D3D11 device, pre-compiled shaders, and Direct2D/fonts
        // (no 2560x1440 textures or swapchain allocated until the first open).
        if self.config.live {
            let bounds = monitor_bounds_at_cursor();
            let mid = rect_middle(bounds);
            let monitor =
                unsafe { MonitorFromPoint(POINT { x: mid.0, y: mid.1 }, MONITOR_DEFAULTTONEAREST) };
            if self.gpu.is_none() {
                if let Ok(g) = GpuBackdrop::new(monitor, self.config.blur) {
                    let dev = g.device.clone();
                    let ctx = g.context.clone();
                    if let Ok(d2d) = D2dRenderer::new(&dev) {
                        self.d3d_device = Some(dev);
                        self.d3d_ctx = Some(ctx);
                        self.d2d = Some(d2d);
                    }
                    if let Ok(mut slot) = self.vsync_output.lock() {
                        *slot = Some(g.output_clone());
                    }
                    self.gpu = Some(g);
                }
            }
        }
        if let Some(ref mut g) = self.gpu {
            g.release_surfaces();
        }
        trim_process_memory();
    }

    pub fn open(&mut self) {
        if self.warming {
            self.finish_closing();
        }
        let bounds = monitor_bounds_at_cursor();
        let mid = rect_middle(bounds);
        if self.visible && self.monitor_point == mid {
            self.closing = false;
            self.editing = false;
            self.close_sheet();
            self.close_mixer();
            self.rebuild();
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
                SetTimer(self.hwnd, TIMER_TICK, 1000, None);
            }
            self.set_vsync_active(true);
            self.animate(true);
            return;
        }
        if self.visible {
            self.finish_closing();
        }
        self.prepare(bounds, true);
        unsafe {
            let _ = SetForegroundWindow(self.hwnd);
            SetTimer(self.hwnd, TIMER_TICK, 1000, None);
        }
        self.set_vsync_active(true);
        // Draw initial un-cloaked frame, then reveal and start animation + live capture.
        self.render_frame();
        self.cloak(false);
        if !self.closing {
            self.animate(true);
        }
        self.start_live();
        self.render_frame();
    }

    fn prepare(&mut self, bounds: RECT, activate: bool) {
        self.closing = false;
        self.opening_epoch += 1;
        self.open_frames = 0;
        self.bounds = bounds;
        self.monitor_point = rect_middle(bounds);
        self.vsync_hz
            .store(monitor_refresh_hz(self.monitor_point), Ordering::Relaxed);
        self.presented_last_frame = false;
        let hwnd = self.ensure_window();
        self.cloak(true);
        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        self.shot_bgra = Some((w, h, capture_screen_bgra(bounds)));

        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
        }
        self.visible = true;
        let dpi_u = unsafe { GetDpiForWindow(hwnd) };
        self.dpi = if dpi_u > 0 { dpi_u as f32 } else { 96.0 };
        let scale = self.dpi / 96.0;
        self.screen_w = w as f32 / scale;
        self.screen_h = h as f32 / scale;

        self.fade_anim = ScalarAnim::constant(0.0);
        self.pop_anim = ScalarAnim::constant(0.86);
        self.editing = false;
        self.close_sheet();
        self.close_mixer();
        self.brightness_known = false;
        self.brightness_touched = false;

        if !self.prepare_live(bounds) {
            self.ensure_still_graphics(w, h);
            self.show_still();
        }
        self.refresh_sync_tiles();
        self.poll_async_tiles(true);
        self.rebuild();
    }

    fn cloak(&self, on: bool) {
        let val: i32 = if on { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CLOAK,
                &val as *const i32 as _,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub fn dismiss(&mut self) {
        if self.warming {
            self.finish_closing();
            return;
        }
        if !self.visible || self.closing {
            return;
        }
        self.closing = true;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TICK);
        }
        self.editing = false;
        self.animate(false);
    }

    fn finish_closing(&mut self) {
        self.closing = true;
        self.opening_epoch += 1;
        self.set_vsync_active(false);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TICK);
        }
        self.stop_live();
        unsafe {
            let _ = SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
        self.closing = false;
        self.warming = false;
        self.close_sheet();
        self.close_mixer();
        self.plain_bmp = None;
        self.backdrop_bmp = None;
        self.glass_snap = None;
        self.shot_bgra = None;
        self.tile_lenses.clear();
        self.mixer_lenses.clear();
        self.media_art_bmp = None;
        self.media_art_key.clear();
        self.app_icon_cache.clear();
        self.dragging_tile = None;
        self.dragging_slider = None;

        // Release all full-resolution GPU surfaces (~65 MB at 1440p) while keeping the
        // D3D11 device, compiled shaders, and Direct2D/font cache warm for instant re-open.
        if let Some(ref d2d) = self.d2d {
            unsafe {
                d2d.dc.SetTarget(None);
            }
        }
        self.ui_d2d_target = None;
        self.ui_srv = None;
        self.ui_tex = None;
        self.swap_chain = None;
        if let Some(ref mut g) = self.gpu {
            g.release_surfaces();
        }
        trim_process_memory();
    }

    fn animate(&mut self, opening: bool) {
        let cur_fade = self.fade_anim.value();
        if opening {
            self.fade_anim = ScalarAnim::new(cur_fade, 1.0, 260, 0.0);
            self.pop_anim = ScalarAnim::new(0.86, 1.0, 260, 0.45);
        } else {
            self.fade_anim = ScalarAnim::new(cur_fade, 0.0, 150, 0.0);
            self.pop_anim = ScalarAnim::new(1.0, 0.94, 150, 0.0);
        }
        self.dirty = true;
    }

    // ---- Live GPU & Still SwapChain setup ----------------------------------

    fn create_swapchain_and_d2d(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        w: u32,
        h: u32,
        reuse_d2d: bool,
    ) -> Result<(), String> {
        unsafe {
            let dxgi_dev: IDXGIDevice = device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let adapter = dxgi_dev.GetAdapter().map_err(|e| format!("GetAdapter: {e}"))?;
            let factory: IDXGIFactory2 = adapter.GetParent().map_err(|e| format!("IDXGIFactory2: {e}"))?;

            let mut desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: 0,
            };
            let sc = match factory.CreateSwapChainForHwnd(device, self.hwnd, &desc, None, None) {
                Ok(s) => s,
                Err(_) => {
                    desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;
                    factory
                        .CreateSwapChainForHwnd(device, self.hwnd, &desc, None, None)
                        .map_err(|e| format!("CreateSwapChainForHwnd: {e}"))?
                }
            };
            let d2d = if reuse_d2d && self.d2d.is_some() {
                self.d2d.take().unwrap()
            } else {
                D2dRenderer::new(device)?
            };

            // Allocate cached offscreen UI texture for 0-CPU live background compositing
            let ui_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                ..Default::default()
            };
            let mut ui_tex: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&ui_desc, None, Some(&mut ui_tex))
                .map_err(|e| format!("CreateTexture2D ui: {e}"))?;
            let ui_tex = ui_tex.unwrap();
            let mut ui_srv: Option<ID3D11ShaderResourceView> = None;
            device
                .CreateShaderResourceView(&ui_tex, None, Some(&mut ui_srv))
                .map_err(|e| format!("CreateSRV ui: {e}"))?;
            let ui_surface: IDXGISurface = ui_tex.cast().map_err(|e| format!("ui surface: {e}"))?;
            let ui_d2d_target = d2d.bind_surface(&ui_surface, self.dpi)?;
            d2d.dc.SetTarget(None);

            self.d3d_device = Some(device.clone());
            self.d3d_ctx = Some(ctx.clone());
            self.swap_chain = Some(sc);
            self.d2d = Some(d2d);
            self.ui_tex = Some(ui_tex);
            self.ui_srv = ui_srv;
            self.ui_d2d_target = Some(ui_d2d_target);
            self.ui_dirty = true;
            self.ui_pop_drawn = -1.0;
            // Clear bitmap caches tied to previous D2D device
            self.plain_bmp = None;
            self.backdrop_bmp = None;
            self.tile_lenses.clear();
            self.mixer_lenses.clear();
            if !reuse_d2d {
                self.media_art_bmp = None;
                self.app_icon_cache.clear();
            }
            Ok(())
        }
    }

    fn ensure_still_graphics(&mut self, w: u32, h: u32) {
        let need_new = self.swap_chain.is_none() || self.d2d.is_none();
        if !need_new {
            if let Some(ref sc) = self.swap_chain {
                if let Ok(desc) = unsafe { sc.GetDesc1() } {
                    if desc.Width == w && desc.Height == h {
                        return;
                    }
                }
            }
        }
        unsafe {
            let levels = [
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut dev = None;
            let mut ctx = None;
            if D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .is_err()
            {
                let _ = D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev),
                    None,
                    Some(&mut ctx),
                );
            }
            if let (Some(d), Some(c)) = (dev, ctx) {
                let _ = self.create_swapchain_and_d2d(&d, &c, w, h, false);
            }
        }
    }

    fn prepare_live(&mut self, bounds: RECT) -> bool {
        if !self.config.live {
            return false;
        }
        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        let mid = rect_middle(bounds);
        let monitor = unsafe { MonitorFromPoint(POINT { x: mid.0, y: mid.1 }, MONITOR_DEFAULTTONEAREST) };

        let need_gpu = match &self.gpu {
            Some(g) => g.monitor != monitor || g.width != w || g.height != h,
            None => true,
        };
        if need_gpu {
            self.gpu = None;
            match GpuBackdrop::new(monitor, self.config.blur) {
                Ok(g) => {
                    let dev = g.device.clone();
                    let ctx = g.context.clone();
                    if let Err(e) = self.create_swapchain_and_d2d(&dev, &ctx, w, h, false) {
                        self.fail_live(&e);
                        return false;
                    }
                    if let Ok(mut slot) = self.vsync_output.lock() {
                        *slot = Some(g.output_clone());
                    }
                    self.gpu = Some(g);
                }
                Err(e) => {
                    self.fail_live(&e);
                    return false;
                }
            }
        } else {
            if let Some(ref mut g) = self.gpu {
                g.set_blur_strength(self.config.blur);
            }
            let sc_mismatch = self
                .swap_chain
                .as_ref()
                .and_then(|sc| unsafe { sc.GetDesc1().ok() })
                .map(|d| d.Width != w || d.Height != h)
                .unwrap_or(true);
            if sc_mismatch {
                if let Some(ref g) = self.gpu {
                    let dev = g.device.clone();
                    let ctx = g.context.clone();
                    if let Err(e) = self.create_swapchain_and_d2d(&dev, &ctx, w, h, true) {
                        self.fail_live(&e);
                        return false;
                    }
                }
            }
        }

        if let (Some(ref mut g), Some((sw, _sh, ref px))) = (&mut self.gpu, &self.shot_bgra) {
            g.show(px, sw * 4);
        }
        // Screenshot is now on the GPU; free the ~15 MB CPU buffer immediately.
        self.shot_bgra = None;
        self.drawn_shapes.clear();
        self.drawn_amount = -1.0;
        self.live = true;
        self.showing_live = true;
        self.tile_lenses.clear();
        self.mixer_lenses.clear();
        true
    }

    fn start_live(&mut self) {
        if !self.live {
            return;
        }
        let excluded = unsafe { SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok() };
        if !excluded {
            self.stop_live();
            self.show_still();
            return;
        }
        if let Some(ref mut g) = self.gpu {
            if let Err(e) = g.start() {
                self.fail_live(&e);
                return;
            }
            self.capturing = true;
        }
    }

    fn stop_live(&mut self) {
        self.live = false;
        self.capturing = false;
        self.showing_live = false;
        if let Some(ref mut g) = self.gpu {
            g.stop();
        }
    }

    fn show_still(&mut self) {
        self.showing_live = false;
        if self.shot_bgra.is_none() {
            let w = (self.bounds.right - self.bounds.left).max(1) as u32;
            let h = (self.bounds.bottom - self.bounds.top).max(1) as u32;
            self.shot_bgra = Some((w, h, capture_screen_bgra(self.bounds)));
        }
        let (w, h, px_clone) = match &self.shot_bgra {
            Some((w, h, px)) => (*w, *h, px.clone()),
            None => return,
        };
        self.photograph(&px_clone, w as usize, h as usize);
        if let Some(ref d2d) = self.d2d {
            self.plain_bmp = d2d.create_bitmap_bgra(w, h, &px_clone);
        }
        self.apply_cpu_lenses();
        self.dirty = true;
    }

    fn fail_live(&mut self, err: &str) {
        self.stop_live();
        self.gpu = None;
        if let Ok(mut slot) = self.vsync_output.lock() {
            *slot = None;
        }
        unsafe {
            let _ = SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
        }
        let w = (self.bounds.right - self.bounds.left).max(1) as u32;
        let h = (self.bounds.bottom - self.bounds.top).max(1) as u32;
        self.ensure_still_graphics(w, h);
        self.show_still();
        log_error(&format!("live background unavailable: {err}"));
    }

    fn photograph(&mut self, shot_bgra: &[u8], w: usize, h: usize) {
        let radius = (3.0 * self.config.blur).round().max(1.0) as usize;
        let bg = Snapshot::make(shot_bgra, w, h, 4, radius, 1.25, 0.76, 6.0);
        if let Some(ref d2d) = self.d2d {
            self.backdrop_bmp = d2d.create_bitmap_bgra(bg.width as u32, bg.height as u32, &bg.pixels);
        }
        self.glass_snap = Some(Snapshot::make(shot_bgra, w, h, 2, radius, 1.6, 0.74, 30.0));
    }

    // ---- Layout math -------------------------------------------------------

    fn rows_shown(&self) -> i32 {
        let used = self
            .config
            .tiles
            .iter()
            .map(|t| t.row + t.h)
            .max()
            .unwrap_or(1);
        if self.editing {
            let base = if self.config.tiles.is_empty() { 3 } else { used + 1 };
            base.min(MAX_ROWS)
        } else {
            used
        }
    }

    fn fit_to_screen(&mut self) {
        let width = ui_const::size(COLUMNS);
        let height = ui_const::size(self.rows_shown().max(5)) + if self.editing { 90.0 } else { 0.0 };
        let fit = (self.screen_w * 0.37 / width)
            .min(self.screen_h * 0.53 / height)
            * self.config.scale as f32;
        let limit = (self.screen_w * 0.94 / width).min(self.screen_h * 0.92 / height);
        self.zoom = fit.min(limit);
    }

    fn board_origin_dip(&self) -> (f32, f32, f32, f32) {
        let bw = ui_const::size(COLUMNS);
        let bh = ui_const::size(self.rows_shown());
        let toolbar_h = if self.editing { 26.0 + 42.0 } else { 0.0 };
        let panel_h = bh + toolbar_h;
        let s = self.zoom;
        let left = (self.screen_w - bw * s) * 0.5;
        let top = (self.screen_h - panel_h * s) * 0.5;
        (left, top, bw, bh)
    }

    fn rebuild(&mut self) {
        self.fit_to_screen();
        self.apply_cpu_lenses();
        self.dirty = true;
    }

    fn apply_cpu_lenses(&mut self) {
        if self.showing_live {
            self.tile_lenses.clear();
            self.mixer_lenses.clear();
            return;
        }
        let Some(ref glass) = self.glass_snap else {
            return;
        };
        let Some(ref d2d) = self.d2d else {
            return;
        };
        let density = (self.dpi / 96.0) as f64;
        let s = self.zoom as f64;
        if !self.mixer_open {
            let (left, top, _, _) = self.board_origin_dip();
            self.tile_lenses = self
                .config
                .tiles
                .iter()
                .map(|t| {
                    let tw = ui_const::size(t.w) as f64;
                    let th = ui_const::size(t.h) as f64;
                    let ax = left as f64 + t.col as f64 * (ui_const::CELL + ui_const::GAP) as f64 * s;
                    let ay = top as f64 + t.row as f64 * (ui_const::CELL + ui_const::GAP) as f64 * s;
                    let (lw, lh, px) = glass.lens(
                        ax,
                        ay,
                        tw * s,
                        th * s,
                        self.screen_w as f64,
                        self.screen_h as f64,
                        ui_const::corner(t.w, t.h) as f64 * s,
                        ui_const::BEVEL as f64 * s,
                        density,
                    );
                    d2d.create_bitmap_bgra(lw as u32, lh as u32, &px)
                })
                .collect();
        } else {
            let rects = self.compute_mixer_slider_rects(1.0);
            self.mixer_lenses = rects
                .iter()
                .map(|r| {
                    let (lw, lh, px) = glass.lens(
                        r.left as f64,
                        r.top as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                        self.screen_w as f64,
                        self.screen_h as f64,
                        (ui_const::CELL * 0.5) as f64 * s,
                        ui_const::BEVEL as f64 * s,
                        density,
                    );
                    d2d.create_bitmap_bgra(lw as u32, lh as u32, &px)
                })
                .collect();
        }
    }

    // ---- Async & Sync Tile Data Refresh ------------------------------------

    fn refresh_sync_tiles(&mut self) {
        self.vol_level = Audio::volume();
        self.vol_muted = Audio::muted(0).unwrap_or(false);
        self.mic_muted = Audio::muted(1).unwrap_or(false);
        self.dark_mode = SystemToggles::dark_mode();
        self.hdr_on = Hdr::state(self.monitor_point).unwrap_or(false);
        self.night_light_on = NightLight::state().unwrap_or(false);
        self.focus_on = DoNotDisturb::state().unwrap_or(false);
        self.cpu_val = Stats::cpu();
        self.ram_val = Stats::ram();
        self.disk_val = Stats::disk();
        self.battery_info = Power::battery();
        self.power_has_modes = Power::has_modes();
        self.power_mode = if self.power_has_modes { Power::mode() } else { None };
        self.dirty = true;
    }

    fn poll_async_tiles(&self, include_brightness: bool) {
        let hwnd_raw = self.hwnd.0 as isize;
        let tx = self.bg_tx.clone();
        std::thread::spawn(move || {
            let snap = Radios::snapshot_sync();
            let _ = tx.send(BgEvent::Radios(snap));
            post_bg(hwnd_raw);
        });

        let tx = self.bg_tx.clone();
        let last_key = self.media_art_key.clone();
        std::thread::spawn(move || {
            let snap = Media::snapshot_sync(&last_key);
            let _ = tx.send(BgEvent::Media(snap));
            post_bg(hwnd_raw);
        });

        if include_brightness {
            let tx = self.bg_tx.clone();
            let pt = self.monitor_point;
            std::thread::spawn(move || {
                let v = Brightness::get_sync(pt.0, pt.1, false);
                let _ = tx.send(BgEvent::Brightness { monitor: pt, value: v });
                post_bg(hwnd_raw);
            });
        }
    }

    fn poll_bluetooth_sheet(&mut self) {
        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Bluetooth(ref mut bt) = sheet.kind {
                if bt.polling {
                    return;
                }
                bt.polling = true;
                bt.last_poll = Instant::now();
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let r = Radios::snapshot_sync();
                    let devices = if r.bt_on {
                        BluetoothDevices::all_sync()
                    } else {
                        Vec::new()
                    };
                    let _ = tx.send(BgEvent::BluetoothList {
                        has_bt: r.has_bt,
                        bt_on: r.bt_on,
                        devices,
                    });
                    post_bg(hwnd_raw);
                });
            }
        }
    }

    pub fn drain_bg_events(&mut self) {
        let mut changed = false;
        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::Radios(r) => {
                    if r != self.radios {
                        self.radios = r;
                        changed = true;
                    }
                }
                BgEvent::Media(m) => {
                    if let Some(ref bytes) = m.thumbnail_bytes {
                        if let Some(ref d2d) = self.d2d {
                            self.media_art_bmp = d2d.decode_image_bytes(bytes);
                            self.media_art_key = m.art_key.clone();
                        }
                    } else if !m.active || m.art_key.is_empty() {
                        self.media_art_bmp = None;
                        self.media_art_key.clear();
                    }
                    self.media = m;
                    changed = true;
                }
                BgEvent::Brightness { monitor, value } => {
                    if monitor == self.monitor_point {
                        self.brightness_available = value.is_some();
                        self.brightness_known = true;
                        let captured = matches!(self.dragging_slider, Some((false, _, _)));
                        if !captured && !(self.brightness_touched && self.brightness_available) {
                            self.brightness_level = value.unwrap_or(0.0);
                        }
                        changed = true;
                    }
                }
                BgEvent::StepBrightness { monitor, value } => {
                    self.reading_brightness = false;
                    let steps = self.brightness_steps;
                    self.brightness_steps = 0;
                    if let Some(level) = value {
                        if steps != 0 {
                            let next = (level + steps as f64 * 0.1).clamp(0.0, 1.0);
                            Brightness::set(monitor.0, monitor.1, next);
                            if self.visible && self.monitor_point == monitor {
                                let captured = matches!(self.dragging_slider, Some((false, _, _)));
                                if !captured {
                                    self.brightness_known = true;
                                    self.brightness_touched = true;
                                    self.brightness_level = next;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                BgEvent::BluetoothList { has_bt, bt_on, devices } => {
                    if let Some(ref mut sheet) = self.sheet {
                        if let SheetKind::Bluetooth(ref mut bt) = sheet.kind {
                            bt.polling = false;
                            bt.loaded = true;
                            bt.has_bt_radio = has_bt;
                            bt.bt_on = bt_on;
                            bt.devices = devices;
                            changed = true;
                        }
                    }
                }
                BgEvent::BluetoothSetResult { container, ok } => {
                    if let Some(ref mut sheet) = self.sheet {
                        if let SheetKind::Bluetooth(ref mut bt) = sheet.kind {
                            if !ok {
                                bt.failed.insert(container);
                            }
                            changed = true;
                        }
                    }
                    self.poll_bluetooth_sheet();
                }
            }
        }
        if changed {
            self.dirty = true;
        }
    }

    /// Keyboard brightness key handler (`BrightnessKeys`), works even when overlay is closed.
    pub fn step_brightness(&mut self, direction: i32) {
        self.brightness_steps += direction;
        if self.reading_brightness {
            return;
        }
        let at = if self.visible {
            self.monitor_point
        } else {
            rect_middle(monitor_bounds_at_cursor())
        };
        if let Some(level) = Brightness::recent(at.0, at.1) {
            let steps = self.brightness_steps;
            self.brightness_steps = 0;
            if steps != 0 {
                let next = (level + steps as f64 * 0.1).clamp(0.0, 1.0);
                Brightness::set(at.0, at.1, next);
                if self.visible && self.monitor_point == at {
                    self.brightness_known = true;
                    self.brightness_touched = true;
                    self.brightness_level = next;
                    self.dirty = true;
                }
            }
            return;
        }
        self.reading_brightness = true;
        let tx = self.bg_tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let level = Brightness::get_sync(at.0, at.1, true);
            let _ = tx.send(BgEvent::StepBrightness { monitor: at, value: level });
            post_bg(hwnd_raw);
        });
    }

    // ---- Mixer management --------------------------------------------------

    pub fn open_mixer(&mut self) {
        self.mixer_open = true;
        self.mixer_choosing_app = None;
        self.rebuild_mixer(Audio::outputs(), Audio::apps());
    }

    fn close_mixer(&mut self) {
        if !self.mixer_open {
            return;
        }
        self.mixer_open = false;
        self.mixer_choosing_app = None;
        self.mixer_outputs.clear();
        self.mixer_apps.clear();
        self.mixer_strips.clear();
        self.mixer_lenses.clear();
        self.apply_cpu_lenses();
        self.dirty = true;
    }

    fn mixer_sig(outputs: &[AudioOutput], apps: &[AudioApp]) -> String {
        let mut parts: Vec<String> = outputs
            .iter()
            .map(|o| format!("{}{}", o.id, o.is_default))
            .collect();
        for a in apps {
            let ids: Vec<&str> = a.session_ids.iter().map(|s| s.as_str()).collect();
            parts.push(format!(
                "{}>{}>{}",
                a.key,
                a.output.as_deref().unwrap_or(""),
                ids.join(",")
            ));
        }
        parts.join("|")
    }

    fn refresh_mixer(&mut self) {
        if self.mixer_choosing_app.is_some() {
            return;
        }
        let outputs = Audio::outputs();
        let apps = Audio::apps();
        let sig = Self::mixer_sig(&outputs, &apps);
        if sig != self.mixer_signature && self.dragging_slider.is_none() {
            self.rebuild_mixer(outputs, apps);
        } else {
            // Update strip levels/mutes
            for (i, s) in self.mixer_strips.iter_mut().enumerate() {
                if matches!(self.dragging_slider, Some((true, idx, _)) if idx == i) {
                    continue;
                }
                if s.is_master {
                    s.level = Audio::volume().unwrap_or(0.0);
                    s.muted = Audio::muted(0).unwrap_or(false);
                } else if let Some(ai) = s.app_index {
                    if let Some(app) = self.mixer_apps.get(ai) {
                        s.level = app.level();
                        s.muted = app.muted();
                    }
                }
            }
            self.dirty = true;
        }
    }

    fn rebuild_mixer(&mut self, outputs: Vec<AudioOutput>, apps: Vec<AudioApp>) {
        self.mixer_signature = Self::mixer_sig(&outputs, &apps);
        self.mixer_choosing_app = None;
        let can_route = Audio::can_route();
        let mut strips = Vec::new();
        strips.push(MixerStripData {
            name: "Master".to_string(),
            is_master: true,
            app_index: None,
            level: Audio::volume().unwrap_or(0.0),
            muted: Audio::muted(0).unwrap_or(false),
            can_route: false,
            route_label: String::new(),
            route_tooltip: String::new(),
            app_path: None,
            system_sounds: false,
        });
        for (i, app) in apps.iter().enumerate() {
            let pinned = app
                .output
                .as_deref()
                .and_then(|id| outputs.iter().find(|o| o.id == id));
            let (route_label, route_tooltip) = match pinned {
                Some(o) => (short_device_name(o, &outputs), format!("Plays through {}", o.name)),
                None => ("Default".to_string(), "Plays through the default device".to_string()),
            };
            // Pre-extract app icon if needed
            if let Some(ref path) = app.path {
                if !self.app_icon_cache.contains_key(path) {
                    let bmp = self.d2d.as_ref().and_then(|d| d.extract_app_icon(path));
                    self.app_icon_cache.insert(path.clone(), bmp);
                }
            }
            strips.push(MixerStripData {
                name: app.name.clone(),
                is_master: false,
                app_index: Some(i),
                level: app.level(),
                muted: app.muted(),
                can_route: !app.system_sounds && can_route,
                route_label,
                route_tooltip,
                app_path: app.path.clone(),
                system_sounds: app.system_sounds,
            });
        }
        self.mixer_outputs = outputs;
        self.mixer_apps = apps;
        self.mixer_strips = strips;
        self.apply_cpu_lenses();
        self.dirty = true;
    }

    fn compute_mixer_layout(&self) -> (f32, f32, f32, f32, f32, f32) {
        // Returns (panel_w, total_h, title_h, chips_h, strips_h, done_h) in unscaled DIPs
        let max_w = STRIPS_PER_ROW as f32 * (ui_const::CELL + ui_const::GAP);
        let title_h = 34.0 + 20.0;
        // Estimate chips wrap height
        let mut cx = 0.0f32;
        let mut chip_rows = if self.mixer_outputs.is_empty() { 0 } else { 1 };
        for o in &self.mixer_outputs {
            let cw = ((o.name.len() as f32 * 7.5).min(240.0) + 32.0 + 8.0).min(max_w);
            if cx + cw > max_w && cx > 0.0 {
                cx = 0.0;
                chip_rows += 1;
            }
            cx += cw;
        }
        let chips_h = if chip_rows == 0 {
            0.0
        } else {
            chip_rows as f32 * 46.0 + 14.0
        };
        let strip_count = self.mixer_strips.len().max(1);
        let strip_rows = (strip_count + STRIPS_PER_ROW - 1) / STRIPS_PER_ROW;
        let any_route = self.mixer_strips.iter().any(|s| s.can_route);
        let strip_h = ui_const::size(3) + 8.0 + 18.0 + 8.0 + 40.0 + if any_route { 32.0 } else { 0.0 } + 18.0;
        let strips_h = strip_rows as f32 * strip_h;
        let done_h = 14.0 + 42.0;
        let panel_w = (strip_count.min(STRIPS_PER_ROW) as f32 * (ui_const::CELL + ui_const::GAP)).max(420.0);
        (panel_w, title_h + chips_h + strips_h + done_h, title_h, chips_h, strip_h, done_h)
    }

    fn compute_mixer_slider_rects(&self, pop: f32) -> Vec<D2D_RECT_F> {
        if self.mixer_choosing_app.is_some() {
            return Vec::new();
        }
        let (_, total_h, title_h, chips_h, strip_h, _) = self.compute_mixer_layout();
        let s = self.zoom * pop;
        let top_y = (self.screen_h - total_h * s) * 0.5;
        let travel = ui_const::size(3);
        let col_w = ui_const::CELL + ui_const::GAP;
        let mut rects = Vec::with_capacity(self.mixer_strips.len());
        let n = self.mixer_strips.len();
        for i in 0..n {
            let row = i / STRIPS_PER_ROW;
            let col = i % STRIPS_PER_ROW;
            let row_count = (n - row * STRIPS_PER_ROW).min(STRIPS_PER_ROW);
            let row_w = row_count as f32 * col_w;
            let row_left = (self.screen_w - row_w * s) * 0.5;
            let sx = row_left + (col as f32 * col_w + ui_const::GAP * 0.5) * s;
            let sy = top_y + (title_h + chips_h + row as f32 * strip_h) * s;
            rects.push(D2D_RECT_F {
                left: sx,
                top: sy,
                right: sx + ui_const::CELL * s,
                bottom: sy + travel * s,
            });
        }
        rects
    }

    // ---- Sheets management -------------------------------------------------

    fn close_sheet(&mut self) {
        self.sheet = None;
        self.drag_sheet_text = false;
        self.dirty = true;
    }

    pub fn open_gallery(&mut self) {
        self.sheet = Some(ActiveSheet::new(SheetKind::Gallery, 0));
        self.dirty = true;
    }

    pub fn open_tile_options(&mut self, tile_idx: usize) {
        if let Some(tile) = self.config.tiles.get(tile_idx) {
            let ed = TileEditorState::new(tile_idx, tile);
            self.sheet = Some(ActiveSheet::new(SheetKind::Editor(ed), 0));
            self.dirty = true;
        }
    }

    pub fn open_bluetooth(&mut self) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Bluetooth(BluetoothSheetState::default()),
            0,
        ));
        self.poll_bluetooth_sheet();
        self.dirty = true;
    }

    fn open_confirm(&mut self, question: &str, details: Vec<(String, bool)>, action_label: &str, color: &str, width: f32, action: ConfirmAction) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Confirm {
                question: question.to_string(),
                details,
                action_label: action_label.to_string(),
                action_color: color.to_string(),
                width,
                action,
            },
            500,
        ));
        self.dirty = true;
    }

    fn open_message(&mut self, title: &str, text: &str) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Message {
                title: title.to_string(),
                text: text.to_string(),
            },
            0,
        ));
        self.dirty = true;
    }

    fn set_editing(&mut self, val: bool) {
        if self.editing == val {
            return;
        }
        self.editing = val;
        if val {
            self.edit_start = Instant::now();
        } else {
            self.config.save();
            self.close_sheet();
        }
        self.rebuild();
    }

    // ---- Rendering ---------------------------------------------------------

    fn collect_glass_shapes(&self, pop: f32) -> Vec<GlassShape> {
        let density = self.dpi / 96.0;
        let s = self.zoom * pop;
        let mut shapes = Vec::new();
        if self.mixer_open {
            for r in self.compute_mixer_slider_rects(pop) {
                shapes.push(GlassShape {
                    x: r.left * density,
                    y: r.top * density,
                    width: (r.right - r.left) * density,
                    height: (r.bottom - r.top) * density,
                    radius: (ui_const::CELL * 0.5 * s) * density,
                    bevel: (ui_const::BEVEL * s) * density,
                });
            }
        } else {
            let (left_unpopped, top_unpopped, bw, bh) = self.board_origin_dip();
            let toolbar_h = if self.editing { 68.0 } else { 0.0 };
            let panel_h = bh + toolbar_h;
            let cx = left_unpopped + bw * self.zoom * 0.5;
            let cy = top_unpopped + panel_h * self.zoom * 0.5;
            for (idx, t) in self.config.tiles.iter().enumerate() {
                let mut bx = t.col as f32 * (ui_const::CELL + ui_const::GAP);
                let mut by = t.row as f32 * (ui_const::CELL + ui_const::GAP);
                if let Some((di, _, delta)) = self.dragging_tile {
                    if di == idx {
                        bx += delta.0;
                        by += delta.1;
                    }
                }
                let tw = ui_const::size(t.w);
                let th = ui_const::size(t.h);
                let sx = cx + (bx - bw * 0.5) * s;
                let sy = cy + (by - panel_h * 0.5) * s;
                shapes.push(GlassShape {
                    x: sx * density,
                    y: sy * density,
                    width: tw * s * density,
                    height: th * s * density,
                    radius: ui_const::corner(t.w, t.h) * s * density,
                    bevel: ui_const::BEVEL * s * density,
                });
            }
        }
        shapes
    }

    pub fn render_frame(&mut self) {
        if !self.visible {
            return;
        }
        self.drain_bg_events();

        // Check closing completion
        if self.closing && !self.fade_anim.active() {
            self.finish_closing();
            return;
        }

        // Periodic Bluetooth sheet polling every 2s
        if let Some(ref sheet) = self.sheet {
            if let SheetKind::Bluetooth(ref bt) = sheet.kind {
                if !bt.polling && bt.last_poll.elapsed() >= Duration::from_secs(2) {
                    self.poll_bluetooth_sheet();
                }
            }
        }

        let fresh = if self.capturing {
            if let Some(ref mut g) = self.gpu {
                match g.capture(self.presented_last_frame && self.skip_unchanged) {
                    Ok(f) => f,
                    Err(e) => {
                        self.fail_live(&e);
                        false
                    }
                }
            } else {
                false
            }
        } else {
            false
        };

        let amount = self.fade_anim.value();
        let pop = self.pop_anim.value();
        let any_anim = self.fade_anim.active()
            || self.pop_anim.active()
            || self.editing
            || self.press_anims.values().any(|a| a.active())
            || matches!(
                self.sheet.as_ref().map(|s| &s.kind),
                Some(SheetKind::Editor(e)) if e.focused_field.is_some()
            );

        let shapes = self.collect_glass_shapes(pop);
        if self.skip_unchanged
            && !self.dirty
            && !fresh
            && !any_anim
            && self.showing_live
            && (amount - self.drawn_amount).abs() < 1e-4
            && shapes == self.drawn_shapes
        {
            self.presented_last_frame = false;
            return;
        }

        // Acquire swapchain backbuffer
        let Some(ref sc) = self.swap_chain else {
            return;
        };
        let back_tex: ID3D11Texture2D = match unsafe { sc.GetBuffer(0) } {
            Ok(t) => t,
            Err(_) => return,
        };

        let density = self.dpi / 96.0;
        if self.showing_live && self.ui_srv.is_some() && self.ui_d2d_target.is_some() {
            // Only re-render the foreground Direct2D UI layer when UI state/animations actually changed!
            let ui_needs_redraw = self.dirty
                || self.ui_dirty
                || self.editing
                || self.press_anims.values().any(|a| a.active())
                || (pop - self.ui_pop_drawn).abs() > 1e-4
                || matches!(
                    self.sheet.as_ref().map(|s| &s.kind),
                    Some(SheetKind::Editor(e)) if e.focused_field.is_some()
                );
            if ui_needs_redraw {
                if let (Some(ref d2d), Some(ref target)) = (&self.d2d, &self.ui_d2d_target) {
                    unsafe {
                        d2d.dc.SetTarget(target);
                        d2d.dc.SetDpi(self.dpi, self.dpi);
                    }
                }
                self.draw_ui_onto_dc(1.0, pop, true);
                if let Some(ref d2d) = self.d2d {
                    unsafe {
                        d2d.dc.SetTarget(None);
                    }
                }
                self.ui_dirty = false;
                self.ui_pop_drawn = pop;
            }

            if let (Some(ref mut g), Some(ref dev), Some(ref ui_srv)) =
                (&mut self.gpu, &self.d3d_device, &self.ui_srv)
            {
                let mut rtv: Option<ID3D11RenderTargetView> = None;
                if unsafe { dev.CreateRenderTargetView(&back_tex, None, Some(&mut rtv)) }.is_ok() {
                    if let Some(ref rtv) = rtv {
                        g.compose_to(rtv, &shapes, density, amount);
                        g.blit_ui(rtv, ui_srv, amount);
                    }
                }
            }
            drop(back_tex);
        } else {
            let surface: IDXGISurface = match back_tex.cast() {
                Ok(s) => s,
                Err(_) => return,
            };
            let target_bmp = match self.d2d.as_ref() {
                Some(d) => match d.bind_surface(&surface, self.dpi) {
                    Ok(b) => b,
                    Err(_) => return,
                },
                None => return,
            };

            self.draw_ui_onto_dc(amount, pop, false);

            if let Some(ref d2d) = self.d2d {
                unsafe {
                    d2d.dc.SetTarget(None);
                }
            }
            drop(target_bmp);
            drop(surface);
            drop(back_tex);
        }

        if let Some(ref sc) = self.swap_chain {
            unsafe {
                let _ = sc.Present(1, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0));
            }
        }

        self.drawn_shapes = shapes;
        self.drawn_amount = amount;
        self.dirty = false;
        self.presented_last_frame = true;
        if self.showing_live {
            self.live_frames += 1;
        }
    }

    fn draw_ui_onto_dc(&mut self, alpha: f32, pop: f32, transparent_clear: bool) {
        // Temporarily take `d2d` out so we can pass `&mut d2d` while reading `self`!
        let mut d2d = match self.d2d.take() {
            Some(d) => d,
            None => return,
        };

        self.hits.clear();
        unsafe {
            d2d.dc.BeginDraw();
            d2d.dc.SetTransform(&Matrix3x2::identity());
            if transparent_clear {
                d2d.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            }
        }

        let full = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.screen_w,
            bottom: self.screen_h,
        };

        // If still mode, draw plain screenshot + blurred backdrop with opacity = alpha
        if !self.showing_live {
            if let Some(ref plain) = self.plain_bmp {
                unsafe {
                    d2d.dc.DrawBitmap(
                        plain,
                        Some(&full),
                        1.0,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        None,
                        None,
                    );
                }
            } else {
                unsafe {
                    d2d.dc.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
                }
            }
            if let Some(ref bg) = self.backdrop_bmp {
                unsafe {
                    d2d.dc.DrawBitmap(
                        bg,
                        Some(&full),
                        alpha,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                }
            }
        }

        // Dim layer `#14000000`
        if let Some(dim) = d2d.solid(color_with_alpha(parse_color(Some("#14000000"), "#000000"), alpha)) {
            unsafe {
                d2d.dc.FillRectangle(&full, &dim);
            }
        }
        self.hits.push(HitItem {
            rect: full,
            action: HitAction::Background,
            tooltip: None,
            cursor_hand: false,
            cursor_move: false,
            press_key: None,
        });

        if self.mixer_open {
            self.draw_mixer(&mut d2d, alpha, pop);
        } else {
            self.draw_board(&mut d2d, alpha, pop);
        }

        // Modal sheet on top (unscaled screen DIPs)
        if let Some(ref mut sheet) = self.sheet {
            sheet.draw(&mut d2d, &self.config, self.screen_w, self.screen_h, self.mouse, alpha);
        }

        // Tooltip
        if let Some(ref tip) = self.hovered_tooltip {
            if !tip.is_empty() && alpha > 0.5 {
                self.draw_tooltip(&d2d, tip, alpha);
            }
        }

        unsafe {
            let _ = d2d.dc.EndDraw(None, None);
        }
        self.d2d = Some(d2d);
    }

    fn draw_tooltip(&self, d2d: &D2dRenderer, tip: &str, alpha: f32) {
        let max_w = 320.0;
        let (tw, th) = d2d.measure_text(tip, false, 12.0, W_NORMAL, max_w, true);
        let pad_x = 10.0;
        let pad_y = 6.0;
        let w = tw + pad_x * 2.0;
        let h = th + pad_y * 2.0;
        let mut x = self.mouse.0 + 14.0;
        let mut y = self.mouse.1 + 18.0;
        if x + w > self.screen_w - 8.0 {
            x = (self.screen_w - w - 8.0).max(8.0);
        }
        if y + h > self.screen_h - 8.0 {
            y = (self.mouse.1 - h - 10.0).max(8.0);
        }
        let r = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        d2d.fill_rounded_rect(r, 8.0, color_with_alpha(parse_color(Some("#EB1C1C1E"), "#1C1C1E"), alpha));
        d2d.draw_rounded_border(r, 8.0, 1.0, Some(parse_color(Some("#33FFFFFF"), "#FFFFFF")), alpha);
        d2d.draw_text(
            tip,
            false,
            12.0,
            W_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            true,
            false,
            D2D_RECT_F {
                left: x + pad_x,
                top: y + pad_y * 0.5,
                right: x + w - pad_x,
                bottom: y + h - pad_y * 0.5,
            },
            color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha),
        );
    }

    // ---- Main Tile Board Drawing -------------------------------------------

    fn draw_board(&mut self, d2d: &mut D2dRenderer, alpha: f32, pop: f32) {
        let (left_unpopped, top_unpopped, bw, bh) = self.board_origin_dip();
        let toolbar_h = if self.editing { 68.0 } else { 0.0 };
        let panel_h = bh + toolbar_h;
        let s = self.zoom * pop;
        let cx = left_unpopped + bw * self.zoom * 0.5;
        let cy = top_unpopped + panel_h * self.zoom * 0.5;
        let board_left = cx - bw * 0.5 * s;
        let board_top = cy - panel_h * 0.5 * s;

        // Draw empty edit slots
        if self.editing {
            let rows = self.rows_shown();
            let slot_border = parse_color(Some("#26FFFFFF"), "#FFFFFF");
            for r in 0..rows {
                for c in 0..COLUMNS {
                    let probe = TileConfig::new("", c, r, 1, 1);
                    if !self.config.tiles.iter().any(|t| t.overlaps(&probe)) {
                        let rect = D2D_RECT_F {
                            left: board_left + c as f32 * (ui_const::CELL + ui_const::GAP) * s,
                            top: board_top + r as f32 * (ui_const::CELL + ui_const::GAP) * s,
                            right: board_left + (c as f32 * (ui_const::CELL + ui_const::GAP) + ui_const::CELL) * s,
                            bottom: board_top + (r as f32 * (ui_const::CELL + ui_const::GAP) + ui_const::CELL) * s,
                        };
                        d2d.draw_rounded_border(rect, ui_const::CELL * 0.5 * s, 1.5 * s, Some(slot_border), alpha);
                    }
                }
            }
        }

        // Order tiles so dragged tile draws last (on top)
        let dragged_idx = self.dragging_tile.map(|(i, _, _)| i);
        let mut order: Vec<usize> = (0..self.config.tiles.len()).collect();
        if let Some(di) = dragged_idx {
            order.retain(|&i| i != di);
            order.push(di);
        }

        let elapsed_ms = self.edit_start.elapsed().as_secs_f32() * 1000.0;

        for idx in order {
            let tile = self.config.tiles[idx].clone();
            let Some(def) = Catalog::find(&tile.tile_type) else {
                continue;
            };
            let mut bx = tile.col as f32 * (ui_const::CELL + ui_const::GAP);
            let mut by = tile.row as f32 * (ui_const::CELL + ui_const::GAP);
            if let Some((di, _, delta)) = self.dragging_tile {
                if di == idx {
                    bx += delta.0;
                    by += delta.1;
                }
            }
            let tw = ui_const::size(tile.w);
            let th = ui_const::size(tile.h);
            let screen_rect = D2D_RECT_F {
                left: board_left + bx * s,
                top: board_top + by * s,
                right: board_left + (bx + tw) * s,
                bottom: board_top + (by + th) * s,
            };

            let press_key = 1000u64 + idx as u64;
            let press_scale = self
                .press_anims
                .get(&press_key)
                .map(|a| a.value())
                .unwrap_or(1.0);

            // Compute tile local->screen transform (scale + press + edit jiggle)
            let tile_cx = (screen_rect.left + screen_rect.right) * 0.5;
            let tile_cy = (screen_rect.top + screen_rect.bottom) * 0.5;
            let sc = s * press_scale;
            let scale_m = Matrix3x2 {
                M11: sc,
                M12: 0.0,
                M21: 0.0,
                M22: sc,
                M31: 0.0,
                M32: 0.0,
            };
            let mut xform = Matrix3x2::translation(-tw * 0.5, -th * 0.5) * scale_m;
            if self.editing {
                let phase = ((tile.col * 37 + tile.row * 71).rem_euclid(130)) as f32;
                let t = ((elapsed_ms + phase) / 130.0) % 2.0;
                let tri = if t <= 1.0 { t } else { 2.0 - t };
                let max_dim = tile.w.max(tile.h) as f32;
                let angle_deg = (tri * 2.0 - 1.0) * (1.6 / max_dim);
                xform = xform * Matrix3x2::rotation(angle_deg, 0.0, 0.0);
            }
            xform = xform * Matrix3x2::translation(tile_cx, tile_cy);

            unsafe {
                d2d.dc.SetTransform(&xform);
            }

            let local_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: tw,
                bottom: th,
            };
            let radius = ui_const::corner(tile.w, tile.h);

            // Draw CPU lens bitmap if in still mode
            if !self.showing_live {
                if let Some(Some(ref lens_bmp)) = self.tile_lenses.get(idx) {
                    unsafe {
                        d2d.dc.DrawBitmap(
                            lens_bmp,
                            Some(&local_rect),
                            alpha,
                            windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                            None,
                            None,
                        );
                    }
                }
            }

            let is_hovered = !self.editing
                && self.sheet.is_none()
                && point_in_rect(self.mouse, screen_rect);

            let accent = parse_color(tile.color.as_deref(), def.color);
            let white = color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha);
            let dim = color_with_alpha(parse_color(Some("#99FFFFFF"), "#FFFFFF"), alpha);
            let tint = color_with_alpha(parse_color(Some("#0FFFFFFF"), "#FFFFFF"), alpha);
            let tint_hover = color_with_alpha(parse_color(Some("#2EFFFFFF"), "#FFFFFF"), alpha);
            let glass = color_with_alpha(parse_color(Some("#2BFFFFFF"), "#FFFFFF"), alpha);

            // Determine button active state if applicable
            let toggle_on = match tile.tile_type.as_str() {
                "mute" => Some(self.vol_muted),
                "mic" => Some(self.mic_muted),
                "darkmode" => Some(self.dark_mode),
                "awake" => Some(SystemToggles::keep_awake()),
                "nightlight" => Some(self.night_light_on),
                "hdr" => Some(self.hdr_on),
                "focus" => Some(self.focus_on),
                _ => None,
            };

            let is_simple_button = !matches!(
                tile.tile_type.as_str(),
                "connectivity" | "media" | "volume" | "brightness" | "clock" | "calendar" | "system" | "battery"
            );

            let surface_bg = if is_simple_button {
                if toggle_on == Some(true) {
                    white
                } else if is_hovered {
                    tint_hover
                } else {
                    tint
                }
            } else {
                tint
            };

            d2d.fill_rounded_rect(local_rect, radius, surface_bg);
            d2d.draw_rounded_border(local_rect, radius, 1.0, None, alpha);

            // Draw tile content
            match tile.tile_type.as_str() {
                "connectivity" => self.draw_connectivity(d2d, screen_rect, s, alpha, white, glass),
                "media" => self.draw_now_playing(d2d, tw, th, screen_rect, s, alpha, white, dim, glass),
                "volume" => self.draw_slider_tile(d2d, idx, false, tw, th, radius, screen_rect, alpha, white),
                "brightness" => self.draw_slider_tile(d2d, idx, true, tw, th, radius, screen_rect, alpha, white),
                "clock" => self.draw_clock(d2d, tw, th, tile.h, white, dim),
                "calendar" => self.draw_calendar(d2d, tw, alpha, white, dim),
                "system" => self.draw_system_stats(d2d, tw, th, alpha, white, dim, glass),
                "battery" => self.draw_battery(d2d, tw, th, screen_rect, s, accent, alpha, white, dim, glass),
                _ => {
                    let custom = tile.tile_type == "custom";
                    let name = if custom {
                        tile.label.as_deref().unwrap_or("Button")
                    } else {
                        def.name
                    };
                    let mut glyph = if custom {
                        tile.glyph
                            .as_deref()
                            .filter(|g| !g.is_empty())
                            .unwrap_or(def.glyph)
                    } else {
                        def.glyph
                    };
                    if tile.tile_type == "mic" && toggle_on == Some(true) {
                        glyph = "\u{F781}";
                    }
                    let on = toggle_on == Some(true);
                    let fg = if on || tile.color.is_some() {
                        color_with_alpha(accent, alpha)
                    } else {
                        white
                    };
                    let icon_size = if tile.tile_type == "hdr" { 20.0 } else { 30.0 };
                    if tile.w == 1 {
                        d2d.draw_icon(glyph, icon_size, local_rect, fg);
                    } else {
                        let icon_r = D2D_RECT_F { left: 0.0, top: 0.0, right: ui_const::CELL, bottom: th };
                        d2d.draw_icon(glyph, icon_size, icon_r, fg);
                        let lbl_col = if on {
                            color_with_alpha(parse_color(Some("#1C1C1E"), "#1C1C1E"), alpha)
                        } else {
                            white
                        };
                        d2d.draw_text(
                            name,
                            false,
                            14.0,
                            W_SEMIBOLD,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                            true,
                            true,
                            D2D_RECT_F {
                                left: ui_const::CELL,
                                top: 0.0,
                                right: tw - 14.0,
                                bottom: th,
                            },
                            lbl_col,
                        );
                    }
                    if !self.editing {
                        self.hits.push(HitItem {
                            rect: screen_rect,
                            action: HitAction::TileButton(idx),
                            tooltip: Some(name.to_string()),
                            cursor_hand: true,
                            cursor_move: false,
                            press_key: Some(press_key),
                        });
                    }
                }
            }

            // Edit mode overlays & badges
            if self.editing {
                self.hits.push(HitItem {
                    rect: screen_rect,
                    action: HitAction::EditDrag(idx),
                    tooltip: None,
                    cursor_hand: false,
                    cursor_move: true,
                    press_key: None,
                });

                let mut draw_badge = |lx: f32, ly: f32, glyph: &str, col: &str, tip: &str, act: HitAction| {
                    let r = D2D_RECT_F {
                        left: lx,
                        top: ly,
                        right: lx + 26.0,
                        bottom: ly + 26.0,
                    };
                    d2d.fill_rounded_rect(r, 13.0, color_with_alpha(parse_color(Some(col), col), alpha));
                    d2d.draw_rounded_border(r, 13.0, 1.0, None, alpha);
                    d2d.draw_icon(glyph, 12.0, r, white);
                    let sr = D2D_RECT_F {
                        left: screen_rect.left + lx * s,
                        top: screen_rect.top + ly * s,
                        right: screen_rect.left + (lx + 26.0) * s,
                        bottom: screen_rect.top + (ly + 26.0) * s,
                    };
                    self.hits.push(HitItem {
                        rect: sr,
                        action: act,
                        tooltip: Some(tip.to_string()),
                        cursor_hand: true,
                        cursor_move: false,
                        press_key: None,
                    });
                };

                // Remove badge (top-left, -7)
                draw_badge(-7.0, -7.0, "\u{E738}", "#E6636366", "Remove", HitAction::EditRemove(idx));
                // Edit/Colour badge (top-right, -7) for buttons
                if def.is_button() {
                    let tip = if tile.tile_type == "custom" { "Edit button" } else { "Colour" };
                    draw_badge(tw - 19.0, -7.0, "\u{E713}", "#E6636366", tip, HitAction::EditOptions(idx));
                }
                // Resize badge (bottom-right, -7) for multi-size tiles
                if def.sizes.len() > 1 {
                    draw_badge(tw - 19.0, th - 19.0, "\u{E740}", "#E60A84FF", "Change size", HitAction::EditResize(idx));
                }
            }
        }

        unsafe {
            d2d.dc.SetTransform(&Matrix3x2::identity());
        }

        // Bottom edit toolbar
        if self.editing {
            self.draw_edit_toolbar(d2d, cx, board_top + (bh + 26.0) * s, s, alpha);
        }
    }

    fn draw_edit_toolbar(&mut self, d2d: &mut D2dRenderer, cx: f32, top_y: f32, s: f32, alpha: f32) {
        let items: &[(&str, &str, Option<&str>, HitAction)] = &[
            ("Add a control", "\u{E710}", None, HitAction::ToolbarAdd),
            ("Smaller", "\u{E738}", None, HitAction::ToolbarSmaller),
            ("Bigger", "\u{E710}", None, HitAction::ToolbarBigger),
            ("Import", "\u{E896}", None, HitAction::ToolbarImport),
            ("Export", "\u{E898}", None, HitAction::ToolbarExport),
            ("Done", "\u{E73E}", Some("#0A84FF"), HitAction::ToolbarDone),
        ];
        let widths: Vec<f32> = items
            .iter()
            .map(|(text, _, _, _)| 36.0 + text.len() as f32 * 8.0 + 22.0)
            .collect();
        let total_w: f32 = widths.iter().sum::<f32>() + items.len() as f32 * 10.0;
        let mut x = cx - total_w * 0.5 * s;
        let white = color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha);
        let glass = color_with_alpha(parse_color(Some("#2BFFFFFF"), "#FFFFFF"), alpha);
        let glass_hover = color_with_alpha(parse_color(Some("#40FFFFFF"), "#FFFFFF"), alpha);

        for (i, ((text, glyph, col, act), &w)) in items.iter().zip(widths.iter()).enumerate() {
            x += 5.0 * s;
            let rect = D2D_RECT_F {
                left: x,
                top: top_y,
                right: x + w * s,
                bottom: top_y + 42.0 * s,
            };
            let hov = self.sheet.is_none() && point_in_rect(self.mouse, rect);
            let bg = match col {
                Some(hex) => color_with_alpha(parse_color(Some(hex), hex), alpha),
                None => {
                    if hov {
                        glass_hover
                    } else {
                        glass
                    }
                }
            };
            let r = 21.0 * s;
            d2d.fill_rounded_rect(rect, r, bg);
            d2d.draw_rounded_border(rect, r, 1.0 * s, None, alpha);
            let (tw, _) = d2d.measure_text(text, false, 14.0 * s, W_SEMIBOLD, 400.0, false);
            let icon_w = 16.0 * s;
            let gap = 8.0 * s;
            let content_w = icon_w + gap + tw;
            let start_x = (rect.left + rect.right - content_w) * 0.5;
            d2d.draw_icon(
                glyph,
                14.0 * s,
                D2D_RECT_F {
                    left: start_x,
                    top: rect.top,
                    right: start_x + icon_w,
                    bottom: rect.bottom,
                },
                white,
            );
            d2d.draw_text(
                text,
                false,
                14.0 * s,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F {
                    left: start_x + icon_w + gap,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                },
                white,
            );
            self.hits.push(HitItem {
                rect,
                action: act.clone(),
                tooltip: None,
                cursor_hand: true,
                cursor_move: false,
                press_key: Some(5000 + i as u64),
            });
            x += (w + 5.0) * s;
        }
    }

    fn draw_connectivity(
        &mut self,
        d2d: &mut D2dRenderer,
        tile_screen: D2D_RECT_F,
        s: f32,
        alpha: f32,
        white: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        // 2x2 UniformGrid with margin 10 inside 184x184 -> each cell is 82x82, pill is 68x68 centered
        let cell_sz = (ui_const::size(2) - 20.0) * 0.5;
        let defs = [
            (
                0,
                0,
                "\u{E709}",
                "Airplane mode",
                self.radios.all_off,
                "#FF9F0A",
                self.radios.has_any,
                HitAction::ConnectivityAirplane,
                false,
            ),
            (
                1,
                0,
                "\u{E701}",
                "Wi-Fi",
                self.radios.wifi_on,
                "#0A84FF",
                self.radios.has_wifi,
                HitAction::ConnectivityWifi,
                false,
            ),
            (
                0,
                1,
                "\u{E702}",
                "Bluetooth",
                self.radios.bt_on,
                "#0A84FF",
                self.radios.has_bt,
                HitAction::ConnectivityBluetooth,
                true,
            ),
            (
                1,
                1,
                "\u{E839}",
                "Network settings",
                true,
                "#30D158",
                true,
                HitAction::ConnectivityNetwork,
                false,
            ),
        ];
        for (i, (c, r, glyph, tip, on, color, avail, act, has_more)) in defs.into_iter().enumerate() {
            let cx = 10.0 + c as f32 * cell_sz + (cell_sz - 68.0) * 0.5;
            let cy = 10.0 + r as f32 * cell_sz + (cell_sz - 68.0) * 0.5;
            let pill = D2D_RECT_F { left: cx, top: cy, right: cx + 68.0, bottom: cy + 68.0 };
            let a = if avail { alpha } else { alpha * 0.4 };
            let bg = if on {
                color_with_alpha(parse_color(Some(color), color), a)
            } else {
                color_with_alpha(glass, if avail { 1.0 } else { 0.4 })
            };
            d2d.fill_rounded_rect(pill, 34.0, bg);
            d2d.draw_rounded_border(pill, 34.0, 1.0, None, a);
            d2d.draw_icon(glyph, 26.0, pill, color_with_alpha(white, if avail { 1.0 } else { 0.4 }));
            if !self.editing {
                let sr = D2D_RECT_F {
                    left: tile_screen.left + pill.left * s,
                    top: tile_screen.top + pill.top * s,
                    right: tile_screen.left + pill.right * s,
                    bottom: tile_screen.top + pill.bottom * s,
                };
                self.hits.push(HitItem {
                    rect: sr,
                    action: act,
                    tooltip: Some(tip.to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2000 + i as u64),
                });
            }
            if has_more {
                let bx = 10.0 + (c + 1) as f32 * cell_sz - 28.0;
                let by = 10.0 + (r + 1) as f32 * cell_sz - 28.0;
                let badge = D2D_RECT_F { left: bx, top: by, right: bx + 28.0, bottom: by + 28.0 };
                d2d.fill_rounded_rect(badge, 14.0, color_with_alpha(parse_color(Some("#E6636366"), "#636366"), alpha));
                d2d.draw_rounded_border(badge, 14.0, 1.0, None, alpha);
                d2d.draw_icon("\u{E712}", 13.0, badge, white);
                if !self.editing {
                    let sr = D2D_RECT_F {
                        left: tile_screen.left + badge.left * s,
                        top: tile_screen.top + badge.top * s,
                        right: tile_screen.left + badge.right * s,
                        bottom: tile_screen.top + badge.bottom * s,
                    };
                    self.hits.push(HitItem {
                        rect: sr,
                        action: HitAction::ConnectivityBluetoothMore,
                        tooltip: Some("Bluetooth devices".to_string()),
                        cursor_hand: true,
                        cursor_move: false,
                        press_key: Some(2099),
                    });
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_now_playing(
        &mut self,
        d2d: &mut D2dRenderer,
        tw: f32,
        th: f32,
        tile_screen: D2D_RECT_F,
        s: f32,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let art = D2D_RECT_F { left: 21.0, top: 20.0, right: 67.0, bottom: 66.0 };
        if let Some(ref bmp) = self.media_art_bmp {
            if d2d.push_rounded_clip(art, 10.0).is_some() {
                unsafe {
                    d2d.dc.DrawBitmap(
                        bmp,
                        Some(&art),
                        alpha,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                }
                d2d.pop_clip();
            }
        } else {
            d2d.fill_rounded_rect(art, 10.0, glass);
            d2d.draw_icon("\u{E8D6}", 20.0, art, dim);
        }

        // Title & artist centered vertically in middle row (66..th-50)
        let mid_top = 66.0;
        let mid_bot = th - 50.0;
        let text_h = if self.media.artist.is_empty() { 20.0 } else { 36.0 };
        let ty = (mid_top + mid_bot - text_h) * 0.5;
        d2d.draw_text(
            &self.media.title,
            false,
            14.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            false,
            true,
            D2D_RECT_F { left: 21.0, top: ty, right: tw - 21.0, bottom: ty + 20.0 },
            white,
        );
        if !self.media.artist.is_empty() {
            d2d.draw_text(
                &self.media.artist,
                false,
                12.0,
                W_NORMAL,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                false,
                true,
                D2D_RECT_F { left: 21.0, top: ty + 19.0, right: tw - 21.0, bottom: ty + 36.0 },
                dim,
            );
        }

        // Bottom controls: Prev, Play/Pause, Next (each 48x36)
        let play_glyph = if self.media.playing { "\u{F8AE}" } else { "\u{F5B0}" };
        let btns = [
            ("\u{F8AC}", 18.0f32, 0xB1u8),
            (play_glyph, 24.0f32, 0xB3u8),
            ("\u{F8AD}", 18.0f32, 0xB0u8),
        ];
        let total_w = 48.0 * 3.0;
        let start_x = (tw - total_w) * 0.5;
        let cy = th - 14.0 - 36.0;
        for (i, (g, sz, vk)) in btns.into_iter().enumerate() {
            let r = D2D_RECT_F {
                left: start_x + i as f32 * 48.0,
                top: cy,
                right: start_x + (i + 1) as f32 * 48.0,
                bottom: cy + 36.0,
            };
            d2d.draw_icon(g, sz, r, white);
            if !self.editing {
                let sr = D2D_RECT_F {
                    left: tile_screen.left + r.left * s,
                    top: tile_screen.top + r.top * s,
                    right: tile_screen.left + r.right * s,
                    bottom: tile_screen.top + r.bottom * s,
                };
                self.hits.push(HitItem {
                    rect: sr,
                    action: HitAction::MediaKey(vk),
                    tooltip: None,
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2100 + i as u64),
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_tile(
        &mut self,
        d2d: &mut D2dRenderer,
        tile_idx: usize,
        is_brightness: bool,
        tw: f32,
        th: f32,
        radius: f32,
        tile_screen: D2D_RECT_F,
        alpha: f32,
        white: D2D1_COLOR_F,
    ) {
        let (available, level, tip) = if is_brightness {
            (
                self.brightness_available,
                self.brightness_level,
                if self.brightness_available {
                    None
                } else {
                    Some("This display doesn't allow brightness control. Turn on DDC/CI in the monitor's menu.".to_string())
                },
            )
        } else {
            let avail = self.vol_level.is_some();
            let lvl = if self.vol_muted { 0.0 } else { self.vol_level.unwrap_or(0.0) };
            (avail, lvl, if avail { None } else { Some("No audio output device".to_string()) })
        };

        let a = if available { alpha } else { alpha * 0.4 };
        let fill_h = (level.clamp(0.0, 1.0) as f32) * th;
        let full = D2D_RECT_F { left: 0.0, top: 0.0, right: tw, bottom: th };
        if fill_h > 0.5 {
            if d2d.push_rounded_clip(full, radius).is_some() {
                if let Some(wb) = d2d.solid(color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), a)) {
                    unsafe {
                        d2d.dc.FillRectangle(
                            &D2D_RECT_F { left: 0.0, top: th - fill_h, right: tw, bottom: th },
                            &wb,
                        );
                    }
                }
                d2d.pop_clip();
            }
        }

        let icon_color = if fill_h > 46.0 {
            color_with_alpha(
                parse_color(Some(if is_brightness { "#FF9F0A" } else { "#0A84FF" }), "#0A84FF"),
                a,
            )
        } else {
            color_with_alpha(white, if available { 1.0 } else { 0.4 })
        };
        let glyph = if is_brightness {
            "\u{E706}"
        } else if level <= 0.0 || self.vol_muted {
            "\u{E74F}"
        } else if level < 0.34 {
            "\u{E993}"
        } else if level < 0.67 {
            "\u{E994}"
        } else {
            "\u{E995}"
        };
        let icon_r = D2D_RECT_F {
            left: 0.0,
            top: th - 22.0 - 28.0,
            right: tw,
            bottom: th - 22.0,
        };
        d2d.draw_icon(glyph, 28.0, icon_r, icon_color);

        if !self.editing {
            self.hits.push(HitItem {
                rect: tile_screen,
                action: HitAction::Slider {
                    tile_idx,
                    is_brightness,
                    rect: tile_screen,
                },
                tooltip: tip,
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });
        }
    }

    fn draw_clock(&self, d2d: &D2dRenderer, tw: f32, th: f32, tile_h: i32, white: D2D1_COLOR_F, dim: D2D1_COLOR_F) {
        let now = Local::now();
        let time_str = local_short_time(&now);
        let date_str = now.format("%A, %-d %B").to_string();
        let font_sz = if tile_h == 1 { 34.0 } else { 50.0 };
        if tile_h > 1 {
            let total_h = 62.0 + 20.0;
            let top = (th - total_h) * 0.5;
            d2d.draw_text(
                &time_str,
                true,
                font_sz,
                W_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F { left: 4.0, top, right: tw - 4.0, bottom: top + 60.0 },
                white,
            );
            d2d.draw_text(
                &date_str,
                false,
                14.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                true,
                D2D_RECT_F { left: 8.0, top: top + 60.0, right: tw - 8.0, bottom: top + 82.0 },
                dim,
            );
        } else {
            d2d.draw_text(
                &time_str,
                true,
                font_sz,
                W_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F { left: 4.0, top: 0.0, right: tw - 4.0, bottom: th },
                white,
            );
        }
    }

    fn draw_calendar(&self, d2d: &D2dRenderer, tw: f32, alpha: f32, white: D2D1_COLOR_F, dim: D2D1_COLOR_F) {
        let today = Local::now().date_naive();
        let month = today.format("%B").to_string().to_uppercase();
        d2d.draw_text(
            &month,
            false,
            12.0,
            W_BOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            false,
            true,
            D2D_RECT_F { left: 20.0, top: 20.0, right: tw - 20.0, bottom: 38.0 },
            color_with_alpha(parse_color(Some("#FF6961"), "#FF6961"), alpha),
        );
        let grid_left = 20.0;
        let grid_w = tw - 40.0;
        let col_w = grid_w / 7.0;
        let mut y = 42.0;
        for (i, ch) in "MTWTFSS".chars().enumerate() {
            let s = ch.to_string();
            d2d.draw_text(
                &s,
                false,
                11.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F {
                    left: grid_left + i as f32 * col_w,
                    top: y,
                    right: grid_left + (i + 1) as f32 * col_w,
                    bottom: y + 18.0,
                },
                dim,
            );
        }
        y += 18.0;
        let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
        let next_month = if today.month() == 12 {
            NaiveDate::from_ymd_opt(today.year() + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1).unwrap()
        };
        let days = (next_month - first).num_days() as u32;
        let lead = first.weekday().num_days_from_monday();
        let rows = (lead + days + 6) / 7;
        let row_h = 100.0 / rows as f32;
        let red_brush = d2d.solid(color_with_alpha(parse_color(Some("#FF453A"), "#FF453A"), alpha));

        for d in 1..=days {
            let slot = lead + d - 1;
            let col = slot % 7;
            let row = slot / 7;
            let cell = D2D_RECT_F {
                left: grid_left + col as f32 * col_w,
                top: y + row as f32 * row_h,
                right: grid_left + (col + 1) as f32 * col_w,
                bottom: y + (row + 1) as f32 * row_h,
            };
            if d == today.day() {
                if let Some(ref b) = red_brush {
                    let ell = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: (cell.left + cell.right) * 0.5,
                            y: (cell.top + cell.bottom) * 0.5,
                        },
                        radiusX: 9.0,
                        radiusY: 9.0,
                    };
                    unsafe {
                        d2d.dc.FillEllipse(&ell, b);
                    }
                }
            }
            let ds = d.to_string();
            d2d.draw_text(
                &ds,
                false,
                11.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                cell,
                white,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_system_stats(
        &self,
        d2d: &D2dRenderer,
        tw: f32,
        th: f32,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let bar_w = tw - 40.0;
        let rows = [
            ("CPU", "#30D158", self.cpu_val),
            ("Memory", "#0A84FF", self.ram_val),
            ("Disk", "#FF9F0A", self.disk_val),
        ];
        let row_h = 40.0;
        let mut y = (th - row_h * 3.0 + 12.0) * 0.5;
        for (name, hex, val) in rows {
            let head = D2D_RECT_F { left: 20.0, top: y, right: tw - 20.0, bottom: y + 16.0 };
            d2d.draw_text(
                name,
                false,
                13.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                head,
                white,
            );
            let pct = format!("{}%", (val * 100.0).round() as i32);
            d2d.draw_text(
                &pct,
                false,
                13.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                head,
                dim,
            );
            let track = D2D_RECT_F { left: 20.0, top: y + 21.0, right: 20.0 + bar_w, bottom: y + 28.0 };
            d2d.fill_rounded_rect(track, 3.5, glass);
            let fw = (val as f32 * bar_w).max(7.0).min(bar_w);
            let fill = D2D_RECT_F { left: 20.0, top: y + 21.0, right: 20.0 + fw, bottom: y + 28.0 };
            d2d.fill_rounded_rect(fill, 3.5, color_with_alpha(parse_color(Some(hex), hex), alpha));
            y += row_h;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_battery(
        &mut self,
        d2d: &mut D2dRenderer,
        tw: f32,
        th: f32,
        tile_screen: D2D_RECT_F,
        s: f32,
        accent: D2D1_COLOR_F,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let (level, plugged_in, left) = self.battery_info;
        let usable = self.power_has_modes;
        let current = self.power_mode;
        let step = ((level.unwrap_or(0) as f64) / 10.0).round() as u32;
        let glyph_owned: String = match level {
            None => "\u{E945}".to_string(),
            Some(_) if step == 10 => (if plugged_in { "\u{EA93}" } else { "\u{E83F}" }).to_string(),
            Some(_) if plugged_in => {
                if step == 9 {
                    "\u{E83E}".to_string()
                } else {
                    char::from_u32(0xE85A + step).unwrap_or('\u{E83F}').to_string()
                }
            }
            Some(_) => char::from_u32(0xE850 + step).unwrap_or('\u{E83F}').to_string(),
        };
        let icon_col = if level.map(|l| l <= 20).unwrap_or(false) && !plugged_in {
            color_with_alpha(parse_color(Some("#FF453A"), "#FF453A"), alpha)
        } else {
            color_with_alpha(accent, alpha)
        };
        d2d.draw_icon(
            &glyph_owned,
            26.0,
            D2D_RECT_F { left: 20.0, top: 20.0, right: 50.0, bottom: 48.0 },
            icon_col,
        );
        if let Some(pct) = level {
            let ps = format!("{pct}%");
            d2d.draw_text(
                &ps,
                true,
                22.0,
                W_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                false,
                false,
                D2D_RECT_F { left: 54.0, top: 18.0, right: tw - 20.0, bottom: 48.0 },
                white,
            );
        }

        let mode_name = current
            .and_then(|cid| Power::MODES.iter().find(|m| m.id == cid).map(|m| m.name))
            .unwrap_or(if usable { "Custom" } else { "Modes need the Balanced power plan" });
        let power_str = level.map(|_| {
            if plugged_in {
                "Plugged in".to_string()
            } else if let Some(dur) = left {
                let hrs = dur.as_secs() / 3600;
                let mins = (dur.as_secs() % 3600) / 60;
                format!("{hrs} h {mins} min left")
            } else {
                "On battery".to_string()
            }
        });
        let status_text = match (usable, power_str) {
            (true, Some(p)) => format!("{p}\n{mode_name}"),
            _ => mode_name.to_string(),
        };
        d2d.draw_text(
            &status_text,
            false,
            12.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            true,
            true,
            D2D_RECT_F { left: 20.0, top: 50.0, right: tw - 20.0, bottom: th - 66.0 },
            dim,
        );

        let col_w = (tw - 40.0) / 3.0;
        let by = th - 16.0 - 44.0;
        for (i, m) in Power::MODES.iter().enumerate() {
            let bx = 20.0 + i as f32 * col_w + (col_w - 44.0) * 0.5;
            let pill = D2D_RECT_F { left: bx, top: by, right: bx + 44.0, bottom: by + 44.0 };
            let on = current == Some(m.id);
            let a = if usable { alpha } else { alpha * 0.4 };
            let bg = if on {
                color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), a)
            } else {
                color_with_alpha(glass, if usable { 1.0 } else { 0.4 })
            };
            let fg = if on {
                color_with_alpha(accent, a)
            } else {
                color_with_alpha(white, if usable { 1.0 } else { 0.4 })
            };
            d2d.fill_rounded_rect(pill, 22.0, bg);
            d2d.draw_rounded_border(pill, 22.0, 1.0, None, a);
            d2d.draw_icon(m.glyph, 19.0, pill, fg);
            if !self.editing {
                let sr = D2D_RECT_F {
                    left: tile_screen.left + pill.left * s,
                    top: tile_screen.top + pill.top * s,
                    right: tile_screen.left + pill.right * s,
                    bottom: tile_screen.top + pill.bottom * s,
                };
                self.hits.push(HitItem {
                    rect: sr,
                    action: HitAction::PowerMode(i),
                    tooltip: Some(if usable { m.name } else { "Opens the power settings" }.to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2200 + i as u64),
                });
            }
        }
    }

    // ---- Volume Mixer Drawing ----------------------------------------------

    fn draw_mixer(&mut self, d2d: &mut D2dRenderer, alpha: f32, pop: f32) {
        let s = self.zoom * pop;
        let white = color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha);
        let black = color_with_alpha(parse_color(Some("#000000"), "#000000"), alpha);
        let glass = color_with_alpha(parse_color(Some("#2BFFFFFF"), "#FFFFFF"), alpha);
        let glass_hover = color_with_alpha(parse_color(Some("#40FFFFFF"), "#FFFFFF"), alpha);
        let tint = color_with_alpha(parse_color(Some("#0FFFFFFF"), "#FFFFFF"), alpha);

        // Subview: choosing output device for one app
        if let Some(app_idx) = self.mixer_choosing_app {
            let Some(app) = self.mixer_apps.get(app_idx).cloned() else {
                self.mixer_choosing_app = None;
                return;
            };
            let rows = 1 + self.mixer_outputs.len();
            let total_h = 46.0 + rows as f32 * 52.0 + 14.0 + 42.0;
            let mut y = (self.screen_h - total_h * s) * 0.5;
            let title = format!("{} plays through", app.name);
            d2d.draw_text(
                &title,
                false,
                22.0 * s,
                W_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                true,
                D2D_RECT_F { left: 0.0, top: y, right: self.screen_w, bottom: y + 32.0 * s },
                white,
            );
            y += 46.0 * s;

            let mut choices: Vec<(String, Option<String>)> = vec![("Default device".to_string(), None)];
            for o in &self.mixer_outputs {
                choices.push((o.name.clone(), Some(o.id.clone())));
            }
            for (name, id) in choices {
                let chosen = app.output == id;
                let w = 420.0 * s;
                let h = 44.0 * s;
                let r = D2D_RECT_F {
                    left: (self.screen_w - w) * 0.5,
                    top: y + 4.0 * s,
                    right: (self.screen_w + w) * 0.5,
                    bottom: y + 4.0 * s + h,
                };
                let bg = if chosen {
                    white
                } else if point_in_rect(self.mouse, r) {
                    glass_hover
                } else {
                    glass
                };
                d2d.fill_rounded_rect(r, h * 0.5, bg);
                d2d.draw_rounded_border(r, h * 0.5, 1.0 * s, None, alpha);
                d2d.draw_text(
                    &name,
                    false,
                    14.0 * s,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                    true,
                    D2D_RECT_F { left: r.left + 18.0 * s, top: r.top, right: r.right - 18.0 * s, bottom: r.bottom },
                    if chosen { black } else { white },
                );
                self.hits.push(HitItem {
                    rect: r,
                    action: HitAction::MixerRoutePick(id),
                    tooltip: Some(name),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: None,
                });
                y += 52.0 * s;
            }
            y += 14.0 * s;
            let back = D2D_RECT_F {
                left: (self.screen_w - 130.0 * s) * 0.5,
                top: y,
                right: (self.screen_w + 130.0 * s) * 0.5,
                bottom: y + 42.0 * s,
            };
            d2d.fill_rounded_rect(back, 21.0 * s, if point_in_rect(self.mouse, back) { glass_hover } else { glass });
            d2d.draw_rounded_border(back, 21.0 * s, 1.0 * s, None, alpha);
            d2d.draw_text("Back", false, 14.0 * s, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, back, white);
            self.hits.push(HitItem {
                rect: back,
                action: HitAction::MixerRouteBack,
                tooltip: None,
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });
            return;
        }

        let (_, total_h, title_h, chips_h, strip_h, _) = self.compute_mixer_layout();
        let top_y = (self.screen_h - total_h * s) * 0.5;

        // Heading "Volume"
        d2d.draw_text(
            "Volume",
            false,
            26.0 * s,
            W_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            D2D_RECT_F { left: 0.0, top: top_y, right: self.screen_w, bottom: top_y + 34.0 * s },
            white,
        );

        // Output device chips
        let max_chip_row_w = STRIPS_PER_ROW as f32 * (ui_const::CELL + ui_const::GAP);
        let mut chip_rows: Vec<Vec<(usize, f32)>> = Vec::new();
        for (i, o) in self.mixer_outputs.iter().enumerate() {
            let (tw, _) = d2d.measure_text(&o.name, false, 13.0, W_SEMIBOLD, 240.0, false);
            let cw = tw.min(240.0) + 32.0;
            if chip_rows.is_empty() {
                chip_rows.push(vec![(i, cw)]);
            } else {
                let row_w: f32 = chip_rows.last().unwrap().iter().map(|(_, w)| w + 8.0).sum();
                if row_w + cw + 8.0 > max_chip_row_w {
                    chip_rows.push(vec![(i, cw)]);
                } else {
                    chip_rows.last_mut().unwrap().push((i, cw));
                }
            }
        }
        let mut cy = top_y + title_h * s;
        for row in chip_rows {
            let row_w: f32 = row.iter().map(|(_, w)| w + 8.0).sum();
            let mut cx = (self.screen_w - row_w * s) * 0.5;
            for (oi, cw) in row {
                let o = &self.mixer_outputs[oi];
                let r = D2D_RECT_F {
                    left: cx + 4.0 * s,
                    top: cy + 4.0 * s,
                    right: cx + (cw + 4.0) * s,
                    bottom: cy + 42.0 * s,
                };
                let bg = if o.is_default {
                    white
                } else if point_in_rect(self.mouse, r) {
                    glass_hover
                } else {
                    glass
                };
                d2d.fill_rounded_rect(r, 19.0 * s, bg);
                d2d.draw_rounded_border(r, 19.0 * s, 1.0 * s, None, alpha);
                d2d.draw_text(
                    &o.name,
                    false,
                    13.0 * s,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                    true,
                    D2D_RECT_F { left: r.left + 14.0 * s, top: r.top, right: r.right - 14.0 * s, bottom: r.bottom },
                    if o.is_default { black } else { white },
                );
                self.hits.push(HitItem {
                    rect: r,
                    action: HitAction::MixerOutputChip(o.id.clone(), o.is_default),
                    tooltip: Some(o.name.clone()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: None,
                });
                cx += (cw + 8.0) * s;
            }
            cy += 46.0 * s;
        }

        // Sliders
        let slider_rects = self.compute_mixer_slider_rects(pop);
        let travel = ui_const::size(3);
        let corner = ui_const::CELL * 0.5 * s;

        for (i, sr) in slider_rects.iter().enumerate() {
            let strip = &self.mixer_strips[i];
            if !self.showing_live {
                if let Some(Some(ref lens)) = self.mixer_lenses.get(i) {
                    unsafe {
                        d2d.dc.DrawBitmap(
                            lens,
                            Some(sr),
                            alpha,
                            windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                            None,
                            None,
                        );
                    }
                }
            }
            d2d.fill_rounded_rect(*sr, corner, tint);
            d2d.draw_rounded_border(*sr, corner, 1.0 * s, None, alpha);

            let eff = if strip.muted { 0.0 } else { strip.level.clamp(0.0, 1.0) as f32 };
            let fill_h = eff * travel * s;
            if fill_h > 0.5 {
                if d2d.push_rounded_clip(*sr, corner).is_some() {
                    if let Some(wb) = d2d.solid(white) {
                        unsafe {
                            d2d.dc.FillRectangle(
                                &D2D_RECT_F { left: sr.left, top: sr.bottom - fill_h, right: sr.right, bottom: sr.bottom },
                                &wb,
                            );
                        }
                    }
                    d2d.pop_clip();
                }
            }

            // Icon near bottom of slider
            let icon_r = D2D_RECT_F {
                left: sr.left + (ui_const::CELL - 36.0) * 0.5 * s,
                top: sr.bottom - (22.0 + 36.0) * s,
                right: sr.left + (ui_const::CELL + 36.0) * 0.5 * s,
                bottom: sr.bottom - 22.0 * s,
            };
            if strip.is_master {
                d2d.draw_icon(
                    "\u{E767}",
                    30.0 * s,
                    icon_r,
                    color_with_alpha(parse_color(Some("#0A84FF"), "#0A84FF"), alpha),
                );
            } else if let Some(Some(ref bmp)) = strip.app_path.as_ref().and_then(|p| self.app_icon_cache.get(p)) {
                unsafe {
                    d2d.dc.DrawBitmap(
                        bmp,
                        Some(&icon_r),
                        alpha,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                }
            } else {
                let g = if strip.system_sounds { "\u{EA8F}" } else { "\u{E71D}" };
                d2d.draw_icon(
                    g,
                    28.0 * s,
                    icon_r,
                    color_with_alpha(parse_color(Some("#8E8E93"), "#8E8E93"), alpha),
                );
            }

            self.hits.push(HitItem {
                rect: *sr,
                action: HitAction::MixerSlider { strip_idx: i, rect: *sr },
                tooltip: None,
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });

            // Label under slider
            let lbl_r = D2D_RECT_F {
                left: sr.left - 4.0 * s,
                top: sr.bottom + 8.0 * s,
                right: sr.right + 4.0 * s,
                bottom: sr.bottom + 26.0 * s,
            };
            d2d.draw_text(
                &strip.name,
                false,
                12.0 * s,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                true,
                lbl_r,
                white,
            );

            // Mute pill (40x40 centered)
            let mute_r = D2D_RECT_F {
                left: (sr.left + sr.right - 40.0 * s) * 0.5,
                top: sr.bottom + 34.0 * s,
                right: (sr.left + sr.right + 40.0 * s) * 0.5,
                bottom: sr.bottom + 74.0 * s,
            };
            let mute_bg = if strip.muted {
                white
            } else if point_in_rect(self.mouse, mute_r) {
                glass_hover
            } else {
                glass
            };
            d2d.fill_rounded_rect(mute_r, 20.0 * s, mute_bg);
            d2d.draw_rounded_border(mute_r, 20.0 * s, 1.0 * s, None, alpha);
            d2d.draw_icon(
                if strip.muted { "\u{E74F}" } else { "\u{E767}" },
                15.0 * s,
                mute_r,
                if strip.muted {
                    color_with_alpha(parse_color(Some("#FF453A"), "#FF453A"), alpha)
                } else {
                    white
                },
            );
            self.hits.push(HitItem {
                rect: mute_r,
                action: HitAction::MixerMute(i),
                tooltip: Some(strip.name.clone()),
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });

            // Per-app output route button
            if strip.can_route {
                let route_r = D2D_RECT_F {
                    left: sr.left,
                    top: mute_r.bottom + 6.0 * s,
                    right: sr.right,
                    bottom: mute_r.bottom + 32.0 * s,
                };
                d2d.fill_rounded_rect(
                    route_r,
                    13.0 * s,
                    if point_in_rect(self.mouse, route_r) { glass_hover } else { glass },
                );
                d2d.draw_rounded_border(route_r, 13.0 * s, 1.0 * s, None, alpha);
                d2d.draw_text(
                    &strip.route_label,
                    false,
                    11.0 * s,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                    true,
                    D2D_RECT_F { left: route_r.left + 8.0 * s, top: route_r.top, right: route_r.right - 8.0 * s, bottom: route_r.bottom },
                    white,
                );
                if let Some(ai) = strip.app_index {
                    self.hits.push(HitItem {
                        rect: route_r,
                        action: HitAction::MixerRouteOpen(ai),
                        tooltip: Some(strip.route_tooltip.clone()),
                        cursor_hand: true,
                        cursor_move: false,
                        press_key: None,
                    });
                }
            }
        }

        // Done pill at bottom
        let strip_rows = (self.mixer_strips.len().max(1) + STRIPS_PER_ROW - 1) / STRIPS_PER_ROW;
        let done_y = top_y + (title_h + chips_h + strip_rows as f32 * strip_h + 14.0) * s;
        let done_r = D2D_RECT_F {
            left: (self.screen_w - 130.0 * s) * 0.5,
            top: done_y,
            right: (self.screen_w + 130.0 * s) * 0.5,
            bottom: done_y + 42.0 * s,
        };
        d2d.fill_rounded_rect(done_r, 21.0 * s, if point_in_rect(self.mouse, done_r) { glass_hover } else { glass });
        d2d.draw_rounded_border(done_r, 21.0 * s, 1.0 * s, None, alpha);
        d2d.draw_text("Done", false, 14.0 * s, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, done_r, white);
        self.hits.push(HitItem {
            rect: done_r,
            action: HitAction::MixerDone,
            tooltip: None,
            cursor_hand: true,
            cursor_move: false,
            press_key: None,
        });
    }

    // ---- Input Handling ----------------------------------------------------

    fn dip_from_lparam(&self, lparam: LPARAM) -> (f32, f32) {
        let scale = self.dpi / 96.0;
        let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
        (x, y)
    }

    fn hit_test_board(&self, pt: (f32, f32)) -> Option<&HitItem> {
        self.hits.iter().rev().find(|h| point_in_rect(pt, h.rect))
    }

    fn on_mouse_move(&mut self, pt: (f32, f32)) {
        self.mouse = pt;

        // Active tile drag
        if let Some((idx, start_board, _)) = self.dragging_tile {
            let (left, top, _, _) = self.board_origin_dip();
            let s = self.zoom;
            let cur_board = ((pt.0 - left) / s, (pt.1 - top) / s);
            self.dragging_tile = Some((idx, start_board, (cur_board.0 - start_board.0, cur_board.1 - start_board.1)));
            self.dirty = true;
            return;
        }

        // Active slider drag
        if let Some((is_mixer, idx, rect)) = self.dragging_slider {
            self.apply_slider_y(is_mixer, idx, rect, pt.1);
            return;
        }

        // Active text selection drag in sheet editor
        if self.drag_sheet_text {
            if let (Some(ref mut sheet), Some(ref d2d)) = (&mut self.sheet, &self.d2d) {
                if let SheetKind::Editor(ref mut ed) = sheet.kind {
                    if let Some(tb) = ed.active_box_mut() {
                        tb.caret = tb.hit_test_x(d2d, pt.0);
                        self.dirty = true;
                    }
                }
            }
            return;
        }

        // Hover tooltip & cursor
        let mut tip = None;
        let mut cursor = 0u8;
        if let Some(ref sheet) = self.sheet {
            if let Some(h) = sheet.hits.iter().rev().find(|h| point_in_rect(pt, h.rect)) {
                tip = h.tooltip.clone();
                cursor = 1;
            }
        } else if let Some(h) = self.hit_test_board(pt) {
            tip = h.tooltip.clone();
            cursor = if h.cursor_move {
                2
            } else if h.cursor_hand {
                1
            } else {
                0
            };
        }
        if tip != self.hovered_tooltip || cursor != self.hovered_cursor {
            self.hovered_tooltip = tip;
            self.hovered_cursor = cursor;
        }
        self.dirty = true;
    }

    fn on_lbutton_down(&mut self, pt: (f32, f32)) {
        self.mouse = pt;
        // Modal sheet intercepts all clicks
        if let Some(ref mut sheet) = self.sheet {
            let in_card = point_in_rect(pt, sheet.card_rect);
            if !in_card {
                return;
            }
            let hit = sheet
                .hits
                .iter()
                .rev()
                .find(|h| point_in_rect(pt, h.rect))
                .map(|h| h.action.clone());
            if let Some(SheetClickAction::EditorFocusField(fi)) = hit {
                if let (SheetKind::Editor(ref mut ed), Some(ref d2d)) = (&mut sheet.kind, &self.d2d) {
                    ed.focus_field(Some(fi));
                    if let Some(tb) = ed.active_box_mut() {
                        let pos = tb.hit_test_x(d2d, pt.0);
                        tb.caret = pos;
                        tb.anchor = pos;
                        tb.blink_epoch = Instant::now();
                        self.drag_sheet_text = true;
                    }
                    self.dirty = true;
                }
            } else if let SheetKind::Editor(ref mut ed) = sheet.kind {
                ed.focus_field(None);
                self.dirty = true;
            }
            return;
        }

        let Some(hit) = self.hit_test_board(pt) else {
            return;
        };
        let action = hit.action.clone();
        let press_key = hit.press_key;

        if let Some(pk) = press_key {
            self.press_anims.insert(pk, ScalarAnim::new(1.0, 0.92, 140, 0.4));
            self.mouse_down_press_key = Some(pk);
            self.dirty = true;
        }

        match action {
            HitAction::EditDrag(idx) => {
                let (left, top, _, _) = self.board_origin_dip();
                let s = self.zoom;
                let start_board = ((pt.0 - left) / s, (pt.1 - top) / s);
                self.dragging_tile = Some((idx, start_board, (0.0, 0.0)));
                unsafe { SetCapture(self.hwnd); }
                self.dirty = true;
            }
            HitAction::Slider { tile_idx, rect, .. } => {
                self.dragging_slider = Some((false, tile_idx, rect));
                unsafe { SetCapture(self.hwnd); }
                self.apply_slider_y(false, tile_idx, rect, pt.1);
            }
            HitAction::MixerSlider { strip_idx, rect } => {
                self.dragging_slider = Some((true, strip_idx, rect));
                unsafe { SetCapture(self.hwnd); }
                self.apply_slider_y(true, strip_idx, rect, pt.1);
            }
            other => {
                self.mouse_down_action = Some(other);
            }
        }
    }

    fn on_lbutton_up(&mut self, pt: (f32, f32)) {
        self.mouse = pt;
        self.drag_sheet_text = false;

        if let Some(pk) = self.mouse_down_press_key.take() {
            let cur = self.press_anims.get(&pk).map(|a| a.value()).unwrap_or(1.0);
            self.press_anims.insert(pk, ScalarAnim::new(cur, 1.0, 140, 0.4));
            self.dirty = true;
        }

        if let Some((idx, _, delta)) = self.dragging_tile.take() {
            unsafe { let _ = ReleaseCapture(); }
            if let Some(tile) = self.config.tiles.get(idx).cloned() {
                let step = ui_const::CELL + ui_const::GAP;
                let col = (tile.col as f32 + delta.0 / step).round() as i32;
                let row = (tile.row as f32 + delta.1 / step).round() as i32;
                if Layout::move_tile(&mut self.config.tiles, idx, col, row, tile.w, tile.h) {
                    self.config.save();
                }
            }
            self.rebuild();
            return;
        }

        if let Some((is_mixer, _, _)) = self.dragging_slider.take() {
            unsafe { let _ = ReleaseCapture(); }
            if is_mixer {
                self.refresh_mixer();
            }
            self.dirty = true;
            return;
        }

        // Modal sheet clicks
        if let Some(ref sheet) = self.sheet {
            let ready = sheet.is_ready();
            let in_card = point_in_rect(pt, sheet.card_rect);
            if !in_card {
                if ready {
                    self.close_sheet();
                }
                return;
            }
            let hit = sheet
                .hits
                .iter()
                .rev()
                .find(|h| point_in_rect(pt, h.rect))
                .map(|h| h.action.clone());
            if let Some(act) = hit {
                self.handle_sheet_action(act, ready);
            }
            return;
        }

        let down = self.mouse_down_action.take();
        let up = self.hit_test_board(pt).map(|h| h.action.clone());
        if let (Some(d), Some(u)) = (down, up) {
            if std::mem::discriminant(&d) == std::mem::discriminant(&u) {
                self.handle_board_action(u);
            }
        }
    }

    fn on_rbutton_up(&mut self, pt: (f32, f32)) {
        if self.sheet.is_some() || self.mixer_open {
            return;
        }
        let _ = pt;
        self.set_editing(!self.editing);
    }

    fn on_mouse_wheel(&mut self, pt: (f32, f32), delta: i16) {
        let sign = if delta > 0 { 1.0 } else { -1.0 };
        if let Some(ref mut sheet) = self.sheet {
            // Check nested icon picker scroll first
            if let SheetKind::Editor(ref mut ed) = sheet.kind {
                if ed.is_custom && point_in_rect(pt, ed.icon_viewport) && ed.icon_content_h > (ed.icon_viewport.bottom - ed.icon_viewport.top) {
                    let max_s = (ed.icon_content_h - (ed.icon_viewport.bottom - ed.icon_viewport.top)).max(0.0);
                    ed.icon_scroll = (ed.icon_scroll - sign * 48.0).clamp(0.0, max_s);
                    self.dirty = true;
                    return;
                }
            }
            let view_h = sheet.viewport_rect.bottom - sheet.viewport_rect.top;
            let max_s = (sheet.content_h - view_h).max(0.0);
            sheet.scroll_y = (sheet.scroll_y - sign * 48.0).clamp(0.0, max_s);
            self.dirty = true;
            return;
        }

        if self.editing {
            return;
        }
        let Some(hit) = self.hit_test_board(pt).map(|h| h.action.clone()) else {
            return;
        };
        match hit {
            HitAction::Slider { is_brightness, .. } => {
                if is_brightness {
                    if self.brightness_available && (self.brightness_known || self.brightness_touched) {
                        self.brightness_touched = true;
                        self.brightness_level = (self.brightness_level + sign as f64 * 0.04).clamp(0.0, 1.0);
                        Brightness::set(self.monitor_point.0, self.monitor_point.1, self.brightness_level);
                        self.dirty = true;
                    }
                } else if let Some(v) = self.vol_level {
                    let base = if self.vol_muted { 0.0 } else { v };
                    let next = (base + sign as f64 * 0.04).clamp(0.0, 1.0);
                    Audio::set_volume(next);
                    self.vol_level = Some(next);
                    if next > 0.0 {
                        self.vol_muted = false;
                    }
                    self.dirty = true;
                }
            }
            HitAction::MixerSlider { strip_idx, .. } => {
                if let Some(strip) = self.mixer_strips.get_mut(strip_idx) {
                    let base = if strip.muted { 0.0 } else { strip.level };
                    let next = (base + sign as f64 * 0.04).clamp(0.0, 1.0);
                    strip.level = next;
                    if next > 0.0 {
                        strip.muted = false;
                    }
                    if strip.is_master {
                        Audio::set_volume(next);
                    } else if let Some(ai) = strip.app_index {
                        if let Some(app) = self.mixer_apps.get(ai) {
                            app.set_level(next);
                        }
                    }
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    fn apply_slider_y(&mut self, is_mixer: bool, idx: usize, rect: D2D_RECT_F, y: f32) {
        let h = (rect.bottom - rect.top).max(1.0);
        let level = (1.0 - (y - rect.top) / h).clamp(0.0, 1.0) as f64;
        if is_mixer {
            if let Some(strip) = self.mixer_strips.get_mut(idx) {
                strip.level = level;
                if level > 0.0 {
                    strip.muted = false;
                }
                if strip.is_master {
                    Audio::set_volume(level);
                } else if let Some(ai) = strip.app_index {
                    if let Some(app) = self.mixer_apps.get(ai) {
                        app.set_level(level);
                    }
                }
            }
        } else {
            let is_brightness = self
                .config
                .tiles
                .get(idx)
                .map(|t| t.tile_type == "brightness")
                .unwrap_or(false);
            if is_brightness {
                if !self.brightness_available {
                    return;
                }
                self.brightness_touched = true;
                self.brightness_level = level;
                Brightness::set(self.monitor_point.0, self.monitor_point.1, level);
            } else {
                if self.vol_level.is_none() {
                    return;
                }
                Audio::set_volume(level);
                self.vol_level = Some(level);
                if level > 0.0 {
                    self.vol_muted = false;
                }
            }
        }
        self.dirty = true;
    }

    fn handle_board_action(&mut self, action: HitAction) {
        match action {
            HitAction::Background => {
                if self.mixer_open {
                    self.close_mixer();
                } else if self.editing {
                    self.set_editing(false);
                } else {
                    self.dismiss();
                }
            }
            HitAction::TileButton(idx) => {
                let Some(tile) = self.config.tiles.get(idx).cloned() else {
                    return;
                };
                match tile.tile_type.as_str() {
                    "custom" => {
                        if let Some(ref target) = tile.target {
                            if !target.trim().is_empty() {
                                self.dismiss();
                                Shell::open(target, tile.args.as_deref());
                            }
                        }
                    }
                    "mixer" => self.open_mixer(),
                    "mute" => {
                        Audio::toggle_mute(0);
                        self.refresh_sync_tiles();
                    }
                    "mic" => {
                        Audio::toggle_mute(1);
                        self.refresh_sync_tiles();
                    }
                    "darkmode" => {
                        SystemToggles::set_dark_mode(!SystemToggles::dark_mode());
                        self.refresh_sync_tiles();
                    }
                    "awake" => {
                        SystemToggles::set_keep_awake(!SystemToggles::keep_awake());
                        self.refresh_sync_tiles();
                    }
                    "hdr" => {
                        if !Hdr::toggle(self.monitor_point) {
                            self.dismiss();
                            Shell::open("ms-settings:display", None);
                        } else {
                            self.refresh_sync_tiles();
                        }
                    }
                    "nightlight" => {
                        if !NightLight::toggle() {
                            self.dismiss();
                            Shell::open("ms-settings:nightlight", None);
                        } else {
                            self.refresh_sync_tiles();
                        }
                    }
                    "focus" => {
                        if !DoNotDisturb::toggle() {
                            self.dismiss();
                            Shell::open("ms-settings:notifications", None);
                        } else {
                            self.refresh_sync_tiles();
                        }
                    }
                    "screenshot" => { self.dismiss(); Shell::open("ms-screenclip:", None); }
                    "camera" => { self.dismiss(); Shell::open("microsoft.windows.camera:", None); }
                    "calculator" => { self.dismiss(); Shell::open("calc.exe", None); }
                    "timer" => { self.dismiss(); Shell::open("ms-clock:", None); }
                    "settings" => { self.dismiss(); Shell::open("ms-settings:", None); }
                    "explorer" => { self.dismiss(); Shell::open("explorer.exe", None); }
                    "taskmgr" => { self.dismiss(); Shell::open("taskmgr.exe", None); }
                    "project" => { self.dismiss(); Shell::open("DisplaySwitch.exe", None); }
                    "cast" => { self.dismiss(); Shell::open("ms-settings-connectabledevices:devicediscovery", None); }
                    "lock" => { self.dismiss(); SystemToggles::lock(); }
                    "sleep" => { self.dismiss(); SystemToggles::sleep(); }
                    "restart" => self.open_confirm(
                        "Restart your PC?",
                        vec![("Unsaved work may be lost.".to_string(), false)],
                        "Restart",
                        "#FF453A",
                        360.0,
                        ConfirmAction::Restart,
                    ),
                    "shutdown" => self.open_confirm(
                        "Shut down your PC?",
                        vec![("Unsaved work may be lost.".to_string(), false)],
                        "Shut down",
                        "#FF453A",
                        360.0,
                        ConfirmAction::Shutdown,
                    ),
                    _ => {}
                }
            }
            HitAction::ConnectivityAirplane => {
                if !self.radios.has_any {
                    self.dismiss();
                    Shell::open("ms-settings:network-airplanemode", None);
                    return;
                }
                let turn_on = self.radios.all_off;
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(None, turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios(snap));
                    post_bg(hwnd_raw);
                });
            }
            HitAction::ConnectivityWifi => {
                if !self.radios.has_wifi {
                    self.dismiss();
                    Shell::open("ms-settings:network", None);
                    return;
                }
                let turn_on = !self.radios.wifi_on;
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(Some(RadioKind::WiFi), turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios(snap));
                    post_bg(hwnd_raw);
                });
            }
            HitAction::ConnectivityBluetooth => {
                if !self.radios.has_bt {
                    self.dismiss();
                    Shell::open("ms-settings:bluetooth", None);
                    return;
                }
                let turn_on = !self.radios.bt_on;
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(Some(RadioKind::Bluetooth), turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios(snap));
                    post_bg(hwnd_raw);
                });
            }
            HitAction::ConnectivityBluetoothMore => self.open_bluetooth(),
            HitAction::ConnectivityNetwork => {
                self.dismiss();
                Shell::open("ms-settings:network-status", None);
            }
            HitAction::MediaKey(vk) => {
                Media::key(vk);
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                let key = self.media_art_key.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(350));
                    let snap = Media::snapshot_sync(&key);
                    let _ = tx.send(BgEvent::Media(snap));
                    post_bg(hwnd_raw);
                });
            }
            HitAction::PowerMode(i) => {
                if !self.power_has_modes {
                    self.dismiss();
                    Shell::open("ms-settings:powersleep", None);
                    return;
                }
                if let Some(m) = Power::MODES.get(i) {
                    Power::set_mode(m.id);
                    self.refresh_sync_tiles();
                }
            }
            HitAction::EditRemove(idx) => {
                if idx < self.config.tiles.len() {
                    self.config.tiles.remove(idx);
                    self.config.save();
                    self.rebuild();
                }
            }
            HitAction::EditOptions(idx) => self.open_tile_options(idx),
            HitAction::EditResize(idx) => {
                if let Some(tile) = self.config.tiles.get(idx).cloned() {
                    if let Some(def) = Catalog::find(&tile.tile_type) {
                        let cur = def
                            .sizes
                            .iter()
                            .position(|&(w, h)| w == tile.w && h == tile.h)
                            .unwrap_or(0);
                        let next = def.sizes[(cur + 1) % def.sizes.len()];
                        if Layout::move_tile(&mut self.config.tiles, idx, tile.col, tile.row, next.0, next.1) {
                            self.config.save();
                        }
                        self.rebuild();
                    }
                }
            }
            HitAction::ToolbarAdd => self.open_gallery(),
            HitAction::ToolbarSmaller => {
                self.config.scale = ((self.config.scale - 0.1) * 100.0).round() / 100.0;
                self.config.scale = self.config.scale.clamp(0.6, 1.5);
                self.config.save();
                self.rebuild();
            }
            HitAction::ToolbarBigger => {
                self.config.scale = ((self.config.scale + 0.1) * 100.0).round() / 100.0;
                self.config.scale = self.config.scale.clamp(0.6, 1.5);
                self.config.save();
                self.rebuild();
            }
            HitAction::ToolbarImport => {
                self.busy = true;
                let picked = open_file_dialog(self.hwnd, &[("Control Centre layout", "*.json")], true);
                self.busy = false;
                if let Some(path) = picked {
                    match LayoutFile::read(&path) {
                        Ok(tiles) => {
                            let details = make_import_confirm_details(&tiles);
                            self.open_confirm(
                                "Import this layout?",
                                details,
                                "Import",
                                "#0A84FF",
                                480.0,
                                ConfirmAction::ImportLayout(tiles),
                            );
                        }
                        Err(e) => self.open_message("Couldn't import", &e.to_string()),
                    }
                }
            }
            HitAction::ToolbarExport => {
                self.busy = true;
                let picked = save_file_dialog(
                    self.hwnd,
                    &[("Control Centre layout", "*.json")],
                    "Control Centre layout.json",
                );
                self.busy = false;
                if let Some(path) = picked {
                    match LayoutFile::write(&path, &self.config.tiles) {
                        Ok(()) => {
                            let has_custom = self.config.tiles.iter().any(|t| t.tile_type == "custom");
                            let msg = if has_custom {
                                "The file includes what your own buttons open. Check there is nothing private in them before you share it."
                            } else {
                                "Use Import on another PC to load it."
                            };
                            self.open_message("Layout exported", msg);
                        }
                        Err(e) => self.open_message("Couldn't export", &e.to_string()),
                    }
                }
            }
            HitAction::ToolbarDone => self.set_editing(false),
            HitAction::MixerOutputChip(id, is_def) => {
                if !is_def {
                    Audio::set_output(&id);
                    self.rebuild_mixer(Audio::outputs(), Audio::apps());
                }
            }
            HitAction::MixerMute(strip_idx) => {
                if let Some(strip) = self.mixer_strips.get(strip_idx) {
                    if strip.is_master {
                        Audio::toggle_mute(0);
                    } else if let Some(ai) = strip.app_index {
                        if let Some(app) = self.mixer_apps.get(ai) {
                            app.toggle_mute();
                        }
                    }
                }
                self.refresh_mixer();
            }
            HitAction::MixerRouteOpen(ai) => {
                self.mixer_choosing_app = Some(ai);
                self.mixer_lenses.clear();
                self.dirty = true;
            }
            HitAction::MixerRoutePick(dev_id) => {
                if let Some(ai) = self.mixer_choosing_app {
                    if let Some(app) = self.mixer_apps.get(ai) {
                        Audio::route(app, dev_id.as_deref());
                    }
                }
                self.rebuild_mixer(Audio::outputs(), Audio::apps());
            }
            HitAction::MixerRouteBack => {
                self.rebuild_mixer(Audio::outputs(), Audio::apps());
            }
            HitAction::MixerDone => self.close_mixer(),
            HitAction::Slider { .. } | HitAction::MixerSlider { .. } | HitAction::EditDrag(_) => {}
        }
    }

    fn handle_sheet_action(&mut self, action: SheetClickAction, ready: bool) {
        match action {
            SheetClickAction::Close => {
                if ready {
                    self.close_sheet();
                }
            }
            SheetClickAction::ConfirmYes => {
                if !ready {
                    return;
                }
                let act = match self.sheet.take() {
                    Some(ActiveSheet { kind: SheetKind::Confirm { action, .. }, .. }) => action,
                    other => {
                        self.sheet = other;
                        return;
                    }
                };
                match act {
                    ConfirmAction::Restart => {
                        self.dismiss();
                        Shell::open("shutdown.exe", Some("/r /t 0"));
                    }
                    ConfirmAction::Shutdown => {
                        self.dismiss();
                        Shell::open("shutdown.exe", Some("/s /t 0"));
                    }
                    ConfirmAction::ImportLayout(tiles) => {
                        if let Err(e) = LayoutFile::write(&LayoutFile::backup_path(), &self.config.tiles) {
                            self.open_message(
                                "Couldn't import",
                                &format!("Your current layout couldn't be backed up first. {e}"),
                            );
                            return;
                        }
                        self.config.tiles = tiles;
                        self.config.save();
                        self.rebuild();
                    }
                }
            }
            SheetClickAction::GalleryAdd(tile_type) => {
                let Some(def) = Catalog::find(tile_type) else {
                    return;
                };
                let (w, h) = def.sizes[0];
                let mut tile = TileConfig::new(def.tile_type, 0, 0, w, h);
                if def.tile_type == "custom" {
                    tile.label = Some("My button".to_string());
                    tile.glyph = Some(def.glyph.to_string());
                }
                if !Layout::find_free(&self.config.tiles, &mut tile) {
                    self.sheet = Some(ActiveSheet::new(SheetKind::NoRoom, 0));
                    self.dirty = true;
                    return;
                }
                self.config.tiles.push(tile);
                let new_idx = self.config.tiles.len() - 1;
                self.config.save();
                self.close_sheet();
                self.rebuild();
                if def.tile_type == "custom" {
                    self.open_tile_options(new_idx);
                }
            }
            SheetClickAction::EditorBrowse => {
                self.busy = true;
                let picked = open_file_dialog(
                    self.hwnd,
                    &[("Apps and shortcuts", "*.exe;*.lnk;*.url;*.bat"), ("All files", "*.*")],
                    false,
                );
                self.busy = false;
                if let (Some(path), Some(ref mut sheet)) = (picked, &mut self.sheet) {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        let s = path.to_string_lossy().to_string();
                        ed.target.text = s;
                        ed.target.caret = ed.target.text.len();
                        ed.target.anchor = ed.target.caret;
                        if ed.label.text.is_empty() || ed.label.text == "My button" {
                            if let Some(stem) = path.file_stem().and_then(|x| x.to_str()) {
                                ed.label.text = stem.to_string();
                                ed.label.caret = ed.label.text.len();
                                ed.label.anchor = ed.label.caret;
                            }
                        }
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorTogglePages => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.pages_open = !ed.pages_open;
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorPickPage(pi) => {
                if let (Some(page), Some(ref mut sheet)) = (PAGES.get(pi), &mut self.sheet) {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.label.text = page.0.to_string();
                        ed.label.caret = ed.label.text.len();
                        ed.label.anchor = ed.label.caret;
                        ed.target.text = page.1.to_string();
                        ed.target.caret = ed.target.text.len();
                        ed.target.anchor = ed.target.caret;
                        ed.args.text = page.2.to_string();
                        ed.args.caret = ed.args.text.len();
                        ed.args.anchor = ed.args.caret;
                        ed.glyph = Some(page.3.to_string());
                        ed.pages_open = false;
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorPickIcon(g) => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.glyph = Some(g);
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorShowAllIcons => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.show_all_icons();
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorPickColor(c) => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.color = c;
                        self.dirty = true;
                    }
                }
            }
            SheetClickAction::EditorSave => {
                if let Some(ActiveSheet { kind: SheetKind::Editor(ed), .. }) = self.sheet.take() {
                    if let Some(tile) = self.config.tiles.get_mut(ed.tile_index) {
                        tile.color = ed.color;
                        if ed.is_custom {
                            tile.label = Some(ed.label.text.trim().to_string());
                            tile.target = Some(ed.target.text.trim().trim_matches('"').to_string());
                            tile.args = Some(ed.args.text.trim().to_string());
                            tile.glyph = ed.glyph;
                        }
                    }
                    self.config.save();
                    self.rebuild();
                }
            }
            SheetClickAction::EditorFocusField(_) => {}
            SheetClickAction::BluetoothToggle(dev) => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Bluetooth(ref mut bt) = sheet.kind {
                        bt.failed.remove(&dev.container);
                    }
                }
                let connect = !dev.connected;
                let container = dev.container;
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let ok = BluetoothDevices::set_sync(dev, connect);
                    let _ = tx.send(BgEvent::BluetoothSetResult { container, ok });
                    post_bg(hwnd_raw);
                });
                self.dirty = true;
            }
            SheetClickAction::BluetoothSettings => {
                self.dismiss();
                Shell::open("ms-settings:bluetooth", None);
            }
        }
    }

    fn on_keydown(&mut self, vk: u32) {
        if vk == VK_ESCAPE.0 as u32 {
            if self.sheet.is_some() {
                self.close_sheet();
            } else if self.mixer_open {
                self.close_mixer();
            } else if self.editing {
                self.set_editing(false);
            } else {
                self.dismiss();
            }
            return;
        }
        let ctrl = unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
        let shift = unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };

        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Editor(ref mut ed) = sheet.kind {
                if ed.is_custom && vk == VK_TAB.0 as u32 {
                    let next = match ed.focused_field {
                        None => Some(0),
                        Some(f) => Some(if shift { (f + 2) % 3 } else { (f + 1) % 3 }),
                    };
                    ed.focus_field(next);
                    self.dirty = true;
                    return;
                }
                if let Some(tb) = ed.active_box_mut() {
                    if tb.on_keydown(vk, ctrl, shift) {
                        self.dirty = true;
                    }
                }
            }
        }
    }

    fn on_char(&mut self, ch: char) {
        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Editor(ref mut ed) = sheet.kind {
                if let Some(tb) = ed.active_box_mut() {
                    tb.on_char(ch);
                    self.dirty = true;
                }
            }
        }
    }

    // ---- Headless PNG Preview (`--render`) ---------------------------------

    pub fn render_preview(&mut self, out_path: &Path, width: u32, height: u32, editing: bool, sheet_name: &str) -> Result<(), String> {
        let wall = generate_preview_wallpaper(width as usize, height as usize);

        // Create offscreen D3D11 device + texture + D2D renderer
        unsafe {
            let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
            let mut dev = None;
            let mut ctx = None;
            if D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
            .is_err()
            {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut dev),
                    None,
                    Some(&mut ctx),
                )
                .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            }
            let dev = dev.unwrap();
            let ctx = ctx.unwrap();
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                ..Default::default()
            };
            let mut tex: Option<ID3D11Texture2D> = None;
            dev.CreateTexture2D(&desc, None, Some(&mut tex))
                .map_err(|e| format!("CreateTexture2D: {e}"))?;
            let tex = tex.unwrap();
            let surface: IDXGISurface = tex.cast().map_err(|e| format!("cast: {e}"))?;
            let d2d = D2dRenderer::new(&dev)?;
            let _target = d2d.bind_surface(&surface, 96.0)?;

            self.d3d_device = Some(dev.clone());
            self.d3d_ctx = Some(ctx.clone());
            self.d2d = Some(d2d);
            self.dpi = 96.0;
            self.screen_w = width as f32;
            self.screen_h = height as f32;
            self.monitor_point = (10, 10);
            self.showing_live = false;
            self.editing = editing;

            self.photograph(&wall, width as usize, height as usize);
            if let Some(ref d2d) = self.d2d {
                self.plain_bmp = d2d.create_bitmap_bgra(width, height, &wall);
            }

            self.refresh_sync_tiles();
            self.poll_async_tiles(true);
            self.rebuild();

            match sheet_name {
                "gallery" => self.open_gallery(),
                "mixer" => self.open_mixer(),
                "bluetooth" => self.open_bluetooth(),
                "editor" => {
                    if let Some(idx) = self.config.tiles.iter().position(|t| t.tile_type == "custom") {
                        self.open_tile_options(idx);
                    }
                }
                _ => {}
            }

            // Wait up to 1.5s for async tiles (radios, media, brightness, bluetooth) to arrive
            let deadline = Instant::now() + Duration::from_millis(1500);
            while Instant::now() < deadline {
                self.drain_bg_events();
                std::thread::sleep(Duration::from_millis(50));
            }
            self.drain_bg_events();
            self.refresh_sync_tiles();
            self.rebuild();

            self.draw_ui_onto_dc(1.0, 1.0, false);

            // Read back texture to PNG
            let mut sdesc = desc;
            sdesc.BindFlags = 0;
            sdesc.Usage = D3D11_USAGE_STAGING;
            sdesc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            dev.CreateTexture2D(&sdesc, None, Some(&mut staging))
                .map_err(|e| format!("staging: {e}"))?;
            let staging = staging.unwrap();
            ctx.CopyResource(&staging, &tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .map_err(|e| format!("Map: {e}"))?;
            let mut out = vec![0u8; (width * height * 4) as usize];
            let src = map.pData as *const u8;
            let row = (width * 4) as usize;
            for y in 0..height as usize {
                let s = std::slice::from_raw_parts(src.add(y * map.RowPitch as usize), row);
                out[y * row..(y + 1) * row].copy_from_slice(s);
            }
            ctx.Unmap(&staging, 0);
            save_bgra_png(out_path, width, height, &out)
        }
    }

    // ---- Win32 WndProc -----------------------------------------------------

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Overlay;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let this = &mut *ptr;
        match msg {
            WM_APP_VSYNC => {
                this.vsync_pending.store(false, Ordering::Release);
                this.render_frame();
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_TICK {
                    if this.mixer_open {
                        this.refresh_mixer();
                    } else {
                        this.refresh_sync_tiles();
                        this.poll_async_tiles(false);
                    }
                    this.render_frame();
                }
                LRESULT(0)
            }
            WM_APP_BG => {
                this.drain_bg_events();
                if this.visible {
                    this.render_frame();
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let pt = this.dip_from_lparam(lparam);
                this.on_mouse_move(pt);
                this.render_frame();
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let cur = match this.hovered_cursor {
                    1 => IDC_HAND,
                    2 => IDC_SIZEALL,
                    _ => IDC_ARROW,
                };
                if let Ok(c) = LoadCursorW(None, cur) {
                    windows::Win32::UI::WindowsAndMessaging::SetCursor(c);
                }
                LRESULT(1)
            }
            WM_LBUTTONDOWN => {
                let pt = this.dip_from_lparam(lparam);
                this.on_lbutton_down(pt);
                this.render_frame();
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let pt = this.dip_from_lparam(lparam);
                this.on_lbutton_up(pt);
                this.render_frame();
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let pt = this.dip_from_lparam(lparam);
                this.on_rbutton_up(pt);
                this.render_frame();
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                // WM_MOUSEWHEEL coordinates are in screen pixels
                let sx = (lparam.0 & 0xFFFF) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let scale = this.dpi / 96.0;
                let pt = (
                    (sx - this.bounds.left) as f32 / scale,
                    (sy - this.bounds.top) as f32 / scale,
                );
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                this.on_mouse_wheel(pt, delta);
                this.render_frame();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                this.on_keydown(wparam.0 as u32);
                this.render_frame();
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    this.on_char(ch);
                    this.render_frame();
                }
                LRESULT(0)
            }
            WM_ACTIVATE => {
                let state = (wparam.0 & 0xFFFF) as u32;
                if state == WA_INACTIVE
                    && !this.busy
                    && !this.editing
                    && !this.closing
                    && this.visible
                {
                    this.lost_focus_at = Some(Instant::now());
                    this.dismiss();
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // Alt+F4 must not destroy the overlay window: hide it instead.
                this.dismiss();
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn trim_process_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, Default::default());
    }
}

fn post_bg(hwnd_raw: isize) {
    if hwnd_raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_BG, WPARAM(0), LPARAM(0));
        }
    }
}

fn point_in_rect(pt: (f32, f32), r: D2D_RECT_F) -> bool {
    pt.0 >= r.left && pt.0 <= r.right && pt.1 >= r.top && pt.1 <= r.bottom
}

pub fn monitor_bounds_at_cursor() -> RECT {
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            info.rcMonitor
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

pub fn monitor_refresh_hz(point: (i32, i32)) -> u32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _).as_bool() {
            let mut dm = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            if EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool()
                && dm.dmDisplayFrequency >= 30
            {
                return dm.dmDisplayFrequency;
            }
        }
        60
    }
}

pub fn rect_middle(r: RECT) -> (i32, i32) {
    (r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2)
}

pub fn capture_screen_bgra(b: RECT) -> Vec<u8> {
    let w = (b.right - b.left).max(1) as i32;
    let h = (b.bottom - b.top).max(1) as i32;
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let hbmp = CreateCompatibleBitmap(screen_dc, w, h);
        let old = SelectObject(mem_dc, hbmp);
        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, b.left, b.top, SRCCOPY).is_ok();
        if ok {
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            GetDIBits(mem_dc, hbmp, 0, h as u32, Some(pixels.as_mut_ptr() as _), &mut bmi, DIB_RGB_COLORS);
            for p in pixels.chunks_exact_mut(4) {
                p[3] = 255;
            }
        } else {
            for p in pixels.chunks_exact_mut(4) {
                p[0] = 52;
                p[1] = 40;
                p[2] = 40;
                p[3] = 255;
            }
        }
        SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
    pixels
}

fn short_device_name(output: &AudioOutput, all: &[AudioOutput]) -> String {
    match output.name.split_once(" (") {
        Some((head, tail)) => {
            let prefix = format!("{head} (");
            let count = all.iter().filter(|o| o.name.starts_with(&prefix)).count();
            if count < 2 {
                head.to_string()
            } else {
                tail.trim_end_matches(')').to_string()
            }
        }
        None => output.name.clone(),
    }
}

fn local_short_time(now: &chrono::DateTime<Local>) -> String {
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    unsafe {
        let mut buf = [0u16; 64];
        let len = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buf));
        if len > 1 {
            return String::from_utf16_lossy(&buf[..(len as usize - 1)]);
        }
    }
    now.format("%H:%M").to_string()
}

pub fn log_error(msg: &str) {
    let folder = Config::folder();
    let _ = std::fs::create_dir_all(&folder);
    let path = folder.join("error.log");
    let ts = Local::now().format("%Y-%m-%dT%H:%M:%S");
    let line = format!("{ts} {msg}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Generates the procedural wallpaper used by `--render` and `--gputest`.
pub fn generate_preview_wallpaper(w: usize, h: usize) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    let angle = 35.0f32.to_radians();
    let dx = angle.cos();
    let dy = angle.sin();
    let max_proj = (w as f32 * dx + h as f32 * dy).max(1.0);
    for y in 0..h {
        for x in 0..w {
            let t = ((x as f32 * dx + y as f32 * dy) / max_proj).clamp(0.0, 1.0);
            let r = (30.0 + (200.0 - 30.0) * t) as u8;
            let g = (60.0 + (70.0 - 60.0) * t) as u8;
            let b = (160.0 + (120.0 - 160.0) * t) as u8;
            let o = (y * w + x) * 4;
            px[o] = b;
            px[o + 1] = g;
            px[o + 2] = r;
            px[o + 3] = 255;
        }
    }
    // Simple deterministic LCG matching Random(4)-style colorful ellipses
    let mut seed: u64 = 4;
    let mut next_usize = |bound: usize| -> usize {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % bound.max(1)
    };
    for _ in 0..40 {
        let r = next_usize(256) as u8;
        let g = next_usize(256) as u8;
        let b = next_usize(256) as u8;
        let ex = next_usize(w) as f32;
        let ey = next_usize(h) as f32;
        let ew = (80 + next_usize(420)) as f32;
        let eh = (80 + next_usize(320)) as f32;
        let rx = ew * 0.5;
        let ry = eh * 0.5;
        let cx = ex + rx;
        let cy = ey + ry;
        let y0 = (ey.max(0.0) as usize).min(h);
        let y1 = ((ey + eh).ceil().min(h as f32) as usize).min(h);
        let x0 = (ex.max(0.0) as usize).min(w);
        let x1 = ((ex + ew).ceil().min(w as f32) as usize).min(w);
        for y in y0..y1 {
            let ny = (y as f32 - cy) / ry;
            let ny2 = ny * ny;
            for x in x0..x1 {
                let nx = (x as f32 - cx) / rx;
                if nx * nx + ny2 <= 1.0 {
                    let o = (y * w + x) * 4;
                    px[o] = b;
                    px[o + 1] = g;
                    px[o + 2] = r;
                }
            }
        }
    }
    // Diagonal white stripes
    for y in 0..h {
        for x in 0..w {
            let d = ((x + y) % 150) as i32;
            if d < 10 || d > 140 {
                let o = (y * w + x) * 4;
                px[o] = 245;
                px[o + 1] = 240;
                px[o + 2] = 235;
            }
        }
    }
    px
}
