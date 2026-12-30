use crate::audio::{Audio, AudioApp, AudioOutput};
use crate::bluetooth::{BluetoothDevices, BluetoothItem};
use crate::config::{Catalog, Config, Layout, LayoutFile, TileConfig, COLUMNS, MAX_ROWS};
use crate::d2d::{
    color_with_alpha, parse_color, save_bgra_png, ui_const, D2dRenderer, W_BOLD, W_MEDIUM,
    W_NORMAL, W_SEMIBOLD,
};
use crate::glass::Snapshot;
use crate::gpu::{CaptureOutcome, GlassShape, GpuBackdrop};
use crate::network::{is_remote_session_active, NetSpeed, NetworkController, NetworkSnapshot};
use crate::power::{Hdr, Power};
use crate::sheets::{
    make_import_confirm_details, ActiveSheet, AudioInputSheetState, BluetoothSheetState,
    ConfirmAction, DisplaysSheetState, NetworkSheetState, SheetClickAction, SheetKind,
    TileEditorState, PAGES,
};
use crate::switches::{DoNotDisturb, NightLight};
use crate::system_controls::{
    play_timer_chime, Brightness, ClipboardPreview, ClipboardTools, GpuSnapshot, Media,
    MediaSnapshot, MonitorDisplayInfo, RadioSnapshot, Radios, Shell, Stats, SystemToggles,
};
use crate::ui_widgets::{open_file_dialog, save_file_dialog, set_clipboard_text, ScalarAnim};
use chrono::{Datelike, Local, NaiveDate, Timelike};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Interface, PCWSTR};
use windows::Devices::Radios::RadioKind;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{
    CloseHandle, D2DERR_RECREATE_TARGET, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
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
    IDXGIDevice, IDXGIFactory2, IDXGIOutput1, IDXGISurface, IDXGISwapChain1,
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_DISCARD, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EnumDisplaySettingsW,
    GetDC, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DEVMODEW, DIB_RGB_COLORS, ENUM_CURRENT_SETTINGS, MONITORINFO,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::System::Memory::SetProcessWorkingSetSizeEx;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, GetCurrentProcess, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE,
    VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_INFO, NIIF_INFO, NIM_MODIFY, NOTIFYICONDATAW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, KillTimer,
    LoadCursorW, PostMessageW, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, SWP_NOACTIVATE, SW_HIDE,
    SW_SHOW, WA_INACTIVE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_ACTIVATE,
    WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_BG: u32 = WM_APP + 10;
const WM_APP_VSYNC: u32 = WM_APP + 11;
const WM_APP_DIALOG: u32 = WM_APP + 12;
const TIMER_TICK: usize = 2;
const TIMER_CARET: usize = 3;
const TIMER_IDLE_TRIM: usize = 4;
const TIMER_POMODORO: usize = 5;

const STRIPS_PER_ROW: usize = 9;

pub enum BgEvent {
    Radios { epoch: u64, snap: RadioSnapshot },
    Media { epoch: u64, snap: MediaSnapshot },
    Brightness { epoch: u64, monitor: (i32, i32), value: Option<f64> },
    StepBrightness { monitor: (i32, i32), value: Option<f64> },
    BluetoothList { epoch: u64, has_bt: bool, bt_on: bool, devices: Vec<BluetoothItem> },
    BluetoothSetResult { epoch: u64, container: windows::core::GUID, ok: bool },
    DisplaysList { epoch: u64, monitors: Vec<MonitorDisplayInfo> },
    NetworkInfo { epoch: u64, has_wifi: bool, wifi_on: bool, snap: NetworkSnapshot },
    NetworkActionDone { epoch: u64 },
}

#[derive(Clone, Copy)]
enum PendingDialog {
    ImportLayout,
    ExportLayout,
    EditorBrowse,
    EditorBrowseIcon,
}

#[derive(Clone)]
enum HitAction {
    TileButton(usize),
    ConnectivityAirplane,
    ConnectivityWifi,
    ConnectivityWifiMore,
    ConnectivityBluetooth,
    ConnectivityBluetoothMore,
    ConnectivityNetwork,
    MediaKey(u8),
    MediaFocusApp,
    MediaNextSource,
    PowerMode(usize),
    Slider { tile_idx: usize, is_brightness: bool, rect: D2D_RECT_F },
    VolumeMore,
    BrightnessMore,
    MicMore,
    SystemOpenTaskMgr,
    PomodoroToggle,
    PomodoroReset,
    PomodoroPreset(u64),
    ClipboardClear,
    ClipboardHistory,
    EditRemove(usize),
    EditOptions(usize),
    EditResize(usize),
    EditDrag(usize),
    ToolbarAdd,
    ToolbarSmaller,
    ToolbarBigger,
    ToolbarBlurDown,
    ToolbarBlurUp,
    ToolbarImport,
    ToolbarExport,
    ToolbarDone,
    MixerOutputChip(String, bool),
    MixerSlider { strip_idx: usize, rect: D2D_RECT_F },
    MixerMute(usize),
    MixerRouteOpen(usize),
    MixerRoutePick(Option<String>),
    MixerRouteBack,
    MixerOpenInputs,
    MixerDone,
    Background,
}

impl HitAction {
    fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::TileButton(a), Self::TileButton(b)) => a == b,
            (Self::ConnectivityAirplane, Self::ConnectivityAirplane)
            | (Self::ConnectivityWifi, Self::ConnectivityWifi)
            | (Self::ConnectivityWifiMore, Self::ConnectivityWifiMore)
            | (Self::ConnectivityBluetooth, Self::ConnectivityBluetooth)
            | (Self::ConnectivityBluetoothMore, Self::ConnectivityBluetoothMore)
            | (Self::ConnectivityNetwork, Self::ConnectivityNetwork)
            | (Self::MediaFocusApp, Self::MediaFocusApp)
            | (Self::MediaNextSource, Self::MediaNextSource)
            | (Self::VolumeMore, Self::VolumeMore)
            | (Self::BrightnessMore, Self::BrightnessMore)
            | (Self::MicMore, Self::MicMore)
            | (Self::SystemOpenTaskMgr, Self::SystemOpenTaskMgr)
            | (Self::PomodoroToggle, Self::PomodoroToggle)
            | (Self::PomodoroReset, Self::PomodoroReset)
            | (Self::ClipboardClear, Self::ClipboardClear)
            | (Self::ClipboardHistory, Self::ClipboardHistory)
            | (Self::ToolbarAdd, Self::ToolbarAdd)
            | (Self::ToolbarSmaller, Self::ToolbarSmaller)
            | (Self::ToolbarBigger, Self::ToolbarBigger)
            | (Self::ToolbarBlurDown, Self::ToolbarBlurDown)
            | (Self::ToolbarBlurUp, Self::ToolbarBlurUp)
            | (Self::ToolbarImport, Self::ToolbarImport)
            | (Self::ToolbarExport, Self::ToolbarExport)
            | (Self::ToolbarDone, Self::ToolbarDone)
            | (Self::MixerRouteBack, Self::MixerRouteBack)
            | (Self::MixerOpenInputs, Self::MixerOpenInputs)
            | (Self::MixerDone, Self::MixerDone)
            | (Self::Background, Self::Background) => true,
            (Self::PomodoroPreset(a), Self::PomodoroPreset(b)) => a == b,
            (Self::MediaKey(a), Self::MediaKey(b)) => a == b,
            (Self::PowerMode(a), Self::PowerMode(b)) => a == b,
            (
                Self::Slider { tile_idx: a, is_brightness: ab, .. },
                Self::Slider { tile_idx: b, is_brightness: bb, .. },
            ) => a == b && ab == bb,
            (Self::EditRemove(a), Self::EditRemove(b)) => a == b,
            (Self::EditOptions(a), Self::EditOptions(b)) => a == b,
            (Self::EditResize(a), Self::EditResize(b)) => a == b,
            (Self::EditDrag(a), Self::EditDrag(b)) => a == b,
            (Self::MixerOutputChip(a, _), Self::MixerOutputChip(b, _)) => a == b,
            (Self::MixerSlider { strip_idx: a, .. }, Self::MixerSlider { strip_idx: b, .. }) => {
                a == b
            }
            (Self::MixerMute(a), Self::MixerMute(b)) => a == b,
            (Self::MixerRouteOpen(a), Self::MixerRouteOpen(b)) => a == b,
            (Self::MixerRoutePick(a), Self::MixerRoutePick(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
enum SheetSliderDrag {
    Display(usize, D2D_RECT_F),
    AudioInputGain(D2D_RECT_F),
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
    inner: Box<RefCell<OverlayInner>>,
}

struct OverlayInner {
    hwnd: HWND,
    tray_hwnd: Option<HWND>,
    config: Config,
    visible: bool,
    editing: bool,
    monitor_point: (i32, i32),
    skip_unchanged: bool,
    live_frames: usize,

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
    caret_timer_active: bool,
    pending_dialog: Option<PendingDialog>,

    // Live system data caches
    radios: RadioSnapshot,
    media: MediaSnapshot,
    media_art_bmp: Option<ID2D1Bitmap>,
    media_art_key: String,
    preferred_media_app: Option<String>,
    brightness_level: f64,
    brightness_available: bool,
    brightness_known: bool,
    brightness_touched: bool,
    cpu_val: f64,
    ram_val: f64,
    disk_val: f64,
    gpu_stats: GpuSnapshot,
    net_speed: (f64, f64),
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
    last_clock_key: (i32, u32, u32, u32, u32),
    radios_in_flight: bool,
    media_in_flight: bool,
    brightness_in_flight: bool,

    // Pomodoro timer state (continues running even while overlay is closed!)
    pomo_duration_secs: u64,
    pomo_remaining_secs: u64,
    pomo_running: bool,
    pomo_end_at: Option<Instant>,

    // Clipboard tile state
    clipboard_preview: ClipboardPreview,
    clipboard_cleared_at: Option<Instant>,

    // Slider percentage HUD & keyboard navigation & edit undo
    slider_hud: Option<(Instant, bool, usize, i32)>, // (at, is_mixer, idx, pct)
    kbd_focus_tile: Option<usize>,
    edit_undo: Vec<Vec<TileConfig>>,
    custom_icon_cache: HashMap<String, Option<ID2D1Bitmap>>,
    drag_sheet_slider: Option<SheetSliderDrag>,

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
    hovered_hit_idx: Option<usize>,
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
    vsync_stop: Arc<AtomicBool>,
    vsync_pending: Arc<AtomicBool>,
    vsync_output: Arc<Mutex<Option<IDXGIOutput1>>>,
    vsync_hz: Arc<AtomicU32>,
    vsync_join: Option<JoinHandle<()>>,
}

impl Overlay {
    const CLASS: &'static str = "ControlCentreOverlayWindow";

    pub fn new(config: Config) -> Box<Self> {
        let (bg_tx, bg_rx) = mpsc::channel();
        let inner = Box::new(RefCell::new(OverlayInner {
            hwnd: HWND::default(),
            tray_hwnd: None,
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
            caret_timer_active: false,
            pending_dialog: None,
            radios: RadioSnapshot::default(),
            media: MediaSnapshot::default(),
            media_art_bmp: None,
            media_art_key: String::new(),
            preferred_media_app: None,
            brightness_level: 0.0,
            brightness_available: true,
            brightness_known: false,
            brightness_touched: false,
            cpu_val: 0.0,
            ram_val: 0.0,
            disk_val: 0.0,
            gpu_stats: GpuSnapshot::default(),
            net_speed: (0.0, 0.0),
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
            last_clock_key: (0, 0, 0, 0, 0),
            radios_in_flight: false,
            media_in_flight: false,
            brightness_in_flight: false,
            pomo_duration_secs: 25 * 60,
            pomo_remaining_secs: 25 * 60,
            pomo_running: false,
            pomo_end_at: None,
            clipboard_preview: ClipboardPreview::Empty,
            clipboard_cleared_at: None,
            slider_hud: None,
            kbd_focus_tile: None,
            edit_undo: Vec::new(),
            custom_icon_cache: HashMap::new(),
            drag_sheet_slider: None,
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
            hovered_hit_idx: None,
            mouse_down_action: None,
            mouse_down_press_key: None,
            dragging_tile: None,
            dragging_slider: None,
            drag_sheet_text: false,
            bg_tx,
            bg_rx,
            vsync_active: Arc::new(AtomicBool::new(false)),
            vsync_stop: Arc::new(AtomicBool::new(false)),
            vsync_pending: Arc::new(AtomicBool::new(false)),
            vsync_output: Arc::new(Mutex::new(None)),
            vsync_hz: Arc::new(AtomicU32::new(60)),
            vsync_join: None,
        }));
        let inner_ptr = &*inner as *const RefCell<OverlayInner>;
        let hwnd = Self::create_window(inner_ptr);
        {
            let mut st = inner.borrow_mut();
            st.hwnd = hwnd;
            st.start_vsync_thread();
        }
        Box::new(Self { hwnd, inner })
    }

    fn create_window(inner_ptr: *const RefCell<OverlayInner>) -> HWND {
        let class_w: Vec<u16> = Self::CLASS.encode_utf16().chain(std::iter::once(0)).collect();
        let title_w: Vec<u16> = "Control Centre\0".encode_utf16().collect();
        unsafe {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(OverlayInner::wndproc),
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
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, inner_ptr as isize);
            hwnd
        }
    }

    pub fn set_tray_hwnd(&mut self, hwnd: HWND) {
        self.inner.borrow_mut().tray_hwnd = Some(hwnd);
    }

    pub fn with_config<R>(&self, f: impl FnOnce(&Config) -> R) -> R {
        f(&self.inner.borrow().config)
    }

    pub fn with_config_mut<R>(&mut self, f: impl FnOnce(&mut Config) -> R) -> R {
        f(&mut self.inner.borrow_mut().config)
    }

    pub fn is_visible(&self) -> bool {
        self.inner.borrow().visible
    }

    pub fn set_skip_unchanged(&mut self, v: bool) {
        self.inner.borrow_mut().skip_unchanged = v;
    }

    pub fn live_frames(&self) -> usize {
        self.inner.borrow().live_frames
    }

    pub fn has_gpu(&self) -> bool {
        self.inner.borrow().gpu.is_some()
    }

    pub fn gpu_captured_brightness(&self) -> f64 {
        self.inner
            .borrow()
            .gpu
            .as_ref()
            .map(|g| g.captured_brightness())
            .unwrap_or(-1.0)
    }

    pub fn toggle(&mut self) {
        let should_dismiss = {
            let st = self.inner.borrow();
            st.visible && !st.closing && !st.warming
        };
        if should_dismiss {
            self.dismiss();
        } else {
            self.open();
        }
    }

    pub fn toggle_from_click(&mut self, within_ms: u64) {
        let closed_by_click = {
            let mut st = self.inner.borrow_mut();
            let hit = st
                .lost_focus_at
                .map(|t| t.elapsed() < Duration::from_millis(within_ms))
                .unwrap_or(false);
            st.lost_focus_at = None;
            hit
        };
        if !closed_by_click {
            self.toggle();
        }
    }

    pub fn warm_up(&mut self) {
        self.inner.borrow_mut().warm_up();
    }

    pub fn open(&mut self) {
        // Release RefCell borrow around ShowWindow / SetForegroundWindow so nested WM_ACTIVATE cannot collide!
        let bounds = monitor_bounds_at_cursor();
        let mid = rect_middle(bounds);
        let hwnd = self.hwnd;

        let already_same_monitor = {
            let mut st = self.inner.borrow_mut();
            if st.warming {
                st.finish_closing_inner(false);
            }
            if st.visible && st.monitor_point == mid {
                st.closing = false;
                st.editing = false;
                st.close_sheet();
                st.close_mixer();
                st.rebuild();
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_IDLE_TRIM);
                    SetTimer(hwnd, TIMER_TICK, 1000, None);
                }
                st.set_vsync_active(true);
                st.animate(true);
                true
            } else {
                false
            }
        };
        if already_same_monitor {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
            return;
        }

        let was_visible = self.inner.borrow().visible;
        if was_visible {
            self.finish_closing();
        }

        let (w, h) = {
            let mut st = self.inner.borrow_mut();
            st.prepare_before_show(bounds)
        };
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
            let _ = ShowWindow(hwnd, SW_SHOW);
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
        {
            let mut st = self.inner.borrow_mut();
            st.prepare_after_show(bounds, w, h);
            unsafe {
                let _ = KillTimer(hwnd, TIMER_IDLE_TRIM);
                SetTimer(hwnd, TIMER_TICK, 1000, None);
            }
            st.set_vsync_active(true);
            st.render_frame();
            st.cloak(false);
            if !st.closing {
                st.animate(true);
            }
            st.start_live();
            st.render_frame();
        }
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }

    pub fn dismiss(&mut self) {
        let should_finish = {
            let mut st = self.inner.borrow_mut();
            if st.warming {
                true
            } else {
                st.dismiss();
                false
            }
        };
        if should_finish {
            self.finish_closing();
        }
    }

    fn finish_closing(&mut self) {
        let hwnd = self.hwnd;
        self.inner.borrow_mut().finish_closing_inner(false);
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_NONE);
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    pub fn step_brightness(&mut self, direction: i32) {
        self.inner.borrow_mut().step_brightness(direction);
    }

    pub fn render_preview(
        &mut self,
        out_path: &Path,
        width: u32,
        height: u32,
        editing: bool,
        sheet_name: &str,
    ) -> Result<(), String> {
        self.inner
            .borrow_mut()
            .render_preview(out_path, width, height, editing, sheet_name)
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let join = {
            let mut st = self.inner.borrow_mut();
            st.vsync_stop.store(true, Ordering::Release);
            st.vsync_active.store(false, Ordering::Release);
            if let Some(ref h) = st.vsync_join {
                h.thread().unpark();
            }
            st.vsync_join.take()
        };
        if let Some(h) = join {
            let _ = h.join();
        }
        if !self.hwnd.is_invalid() && !self.hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_TICK);
                let _ = KillTimer(self.hwnd, TIMER_CARET);
                let _ = KillTimer(self.hwnd, TIMER_IDLE_TRIM);
                let _ = KillTimer(self.hwnd, TIMER_POMODORO);
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

impl OverlayInner {
    fn mark_dirty(&mut self) {
        self.dirty = true;
        if self.visible {
            self.set_vsync_active(true);
        }
    }

    fn start_vsync_thread(&mut self) {
        if self.vsync_join.is_some() {
            return;
        }
        let active = self.vsync_active.clone();
        let stop = self.vsync_stop.clone();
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
                if stop.load(Ordering::Acquire) {
                    break;
                }
                if !active.load(Ordering::Acquire) {
                    std::thread::park();
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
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

                // Only sleep if WaitForVBlank/DwmFlush returned way too early (e.g. VRR/headless).
                // Using 0.85x period prevents beating against 59.94 / 119.88 / 143.99 Hz integer Hz reports.
                let elapsed = last_tick.elapsed();
                if elapsed < period.mul_f64(0.85) {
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

                if stop.load(Ordering::Acquire) {
                    break;
                }
                if !active.load(Ordering::Acquire) {
                    continue;
                }
                if !pending.swap(true, Ordering::AcqRel) {
                    let posted = unsafe {
                        PostMessageW(HWND(hwnd_raw as _), WM_APP_VSYNC, WPARAM(0), LPARAM(0))
                    };
                    if posted.is_err() {
                        pending.store(false, Ordering::Release);
                    }
                }
            }
            if let Some(t) = timer {
                unsafe {
                    let _ = CloseHandle(t);
                }
            }
        });
        self.vsync_join = Some(handle);
    }

    fn set_vsync_active(&self, on: bool) {
        self.vsync_active.store(on, Ordering::Release);
        if on {
            self.vsync_pending.store(false, Ordering::Release);
            if let Some(ref h) = self.vsync_join {
                h.thread().unpark();
            }
        }
    }

    fn warm_up(&mut self) {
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
        } else {
            // Still mode: release any unused live GPU, keep a warm D3D11 + D2D device + fonts.
            self.gpu = None;
            if let Ok(mut slot) = self.vsync_output.lock() {
                *slot = None;
            }
            self.ensure_still_device();
        }
        if let Some(ref mut g) = self.gpu {
            g.release_surfaces();
        }
        trim_process_memory();
    }

    fn prepare_before_show(&mut self, bounds: RECT) -> (u32, u32) {
        self.closing = false;
        self.opening_epoch += 1;
        self.open_frames = 0;
        self.radios_in_flight = false;
        self.media_in_flight = false;
        self.brightness_in_flight = false;
        self.bounds = bounds;
        self.monitor_point = rect_middle(bounds);
        self.vsync_hz
            .store(monitor_refresh_hz(self.monitor_point), Ordering::Relaxed);
        self.presented_last_frame = false;
        self.cloak(true);
        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        self.shot_bgra = Some((w, h, capture_screen_bgra(bounds)));
        (w, h)
    }

    fn prepare_after_show(&mut self, bounds: RECT, w: u32, h: u32) {
        self.visible = true;
        let dpi_u = unsafe { GetDpiForWindow(self.hwnd) };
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
            // Release unused live GPU if live mode was turned off in tray.
            if !self.config.live {
                self.gpu = None;
                if let Ok(mut slot) = self.vsync_output.lock() {
                    *slot = None;
                }
            }
            self.ensure_still_graphics(w, h);
            self.show_still(false);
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

    fn dismiss(&mut self) {
        if !self.visible || self.closing {
            return;
        }
        self.closing = true;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TICK);
        }
        self.sync_caret_timer(false);
        self.editing = false;
        self.animate(false);
    }

    fn finish_closing_inner(&mut self, hide_window: bool) {
        self.closing = true;
        self.opening_epoch += 1;
        self.radios_in_flight = false;
        self.media_in_flight = false;
        self.brightness_in_flight = false;
        self.set_vsync_active(false);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TICK);
        }
        self.sync_caret_timer(false);
        self.stop_live();
        if hide_window {
            unsafe {
                let _ = SetWindowDisplayAffinity(self.hwnd, WDA_NONE);
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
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
        self.custom_icon_cache.clear();
        self.dragging_tile = None;
        self.dragging_slider = None;
        self.drag_sheet_text = false;
        self.drag_sheet_slider = None;
        self.mouse_down_action = None;
        self.mouse_down_press_key = None;
        self.hovered_hit_idx = None;
        self.hovered_tooltip = None;
        self.kbd_focus_tile = None;
        self.slider_hud = None;

        // Release all full-resolution GPU surfaces (~65 MB at 1440p) + D2D caches while keeping
        // the D3D11 device, compiled shaders, and DirectWrite font set warm for instant re-open.
        if let Some(ref mut d2d) = self.d2d {
            unsafe {
                d2d.dc.SetTarget(None);
            }
            d2d.clear_caches();
        }
        self.ui_d2d_target = None;
        self.ui_srv = None;
        self.ui_tex = None;
        self.swap_chain = None;
        if let Some(ref mut g) = self.gpu {
            g.release_surfaces();
        }
        // Delay working-set trim by 15 seconds so quick re-opens have zero page-fault cost.
        unsafe {
            SetTimer(self.hwnd, TIMER_IDLE_TRIM, 15_000, None);
        }
    }

    fn sync_caret_timer(&mut self, active: bool) {
        if self.caret_timer_active == active {
            return;
        }
        self.caret_timer_active = active;
        unsafe {
            if active {
                SetTimer(self.hwnd, TIMER_CARET, 530, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_CARET);
            }
        }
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
        self.mark_dirty();
    }

    // ---- Live GPU & Still SwapChain setup ----------------------------------

    fn create_swapchain_and_d2d(
        &mut self,
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        w: u32,
        h: u32,
        reuse_d2d: bool,
        alloc_ui_surface: bool,
    ) -> Result<(), String> {
        unsafe {
            // Release old swapchain/targets first before creating a new swapchain for this HWND.
            if let Some(ref d2d) = self.d2d {
                d2d.dc.SetTarget(None);
            }
            self.ui_d2d_target = None;
            self.ui_srv = None;
            self.ui_tex = None;
            self.swap_chain = None;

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

            let target_dev_id = D2dRenderer::device_identity(device);
            let can_reuse = reuse_d2d
                && self
                    .d2d
                    .as_ref()
                    .map(|d| d.owner_device_id == target_dev_id)
                    .unwrap_or(false);
            let d2d = if can_reuse {
                self.d2d.take().unwrap()
            } else {
                D2dRenderer::new(device)?
            };

            let (ui_tex, ui_srv, ui_d2d_target) = if alloc_ui_surface {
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
                let mut tex: Option<ID3D11Texture2D> = None;
                device
                    .CreateTexture2D(&ui_desc, None, Some(&mut tex))
                    .map_err(|e| format!("CreateTexture2D ui: {e}"))?;
                let tex = tex.unwrap();
                let mut srv: Option<ID3D11ShaderResourceView> = None;
                device
                    .CreateShaderResourceView(&tex, None, Some(&mut srv))
                    .map_err(|e| format!("CreateSRV ui: {e}"))?;
                let ui_surface: IDXGISurface =
                    tex.cast().map_err(|e| format!("ui surface: {e}"))?;
                let target = d2d.bind_surface(&ui_surface, self.dpi)?;
                d2d.dc.SetTarget(None);
                (Some(tex), srv, Some(target))
            } else {
                (None, None, None)
            };

            self.d3d_device = Some(device.clone());
            self.d3d_ctx = Some(ctx.clone());
            self.swap_chain = Some(sc);
            self.d2d = Some(d2d);
            self.ui_tex = ui_tex;
            self.ui_srv = ui_srv;
            self.ui_d2d_target = ui_d2d_target;
            self.ui_dirty = true;
            self.ui_pop_drawn = -1.0;
            // Clear bitmap caches tied to previous D2D device
            self.plain_bmp = None;
            self.backdrop_bmp = None;
            self.tile_lenses.clear();
            self.mixer_lenses.clear();
            if !can_reuse {
                self.media_art_bmp = None;
                self.media_art_key.clear();
                self.app_icon_cache.clear();
                self.custom_icon_cache.clear();
            }
            Ok(())
        }
    }

    fn ensure_still_device(&mut self) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
        if let (Some(ref d), Some(ref c)) = (&self.d3d_device, &self.d3d_ctx) {
            if unsafe { d.GetDeviceRemovedReason() }.is_ok() {
                if self.d2d.is_none()
                    || self.d2d.as_ref().map(|r| r.owner_device_id)
                        != Some(D2dRenderer::device_identity(d))
                {
                    if let Ok(d2d) = D2dRenderer::new(d) {
                        self.d2d = Some(d2d);
                    }
                }
                return Some((d.clone(), c.clone()));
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
                self.d3d_device = Some(d.clone());
                self.d3d_ctx = Some(c.clone());
                if let Ok(d2d) = D2dRenderer::new(&d) {
                    self.d2d = Some(d2d);
                }
                Some((d, c))
            } else {
                None
            }
        }
    }

    fn ensure_still_graphics(&mut self, w: u32, h: u32) {
        let device_ok = self
            .d3d_device
            .as_ref()
            .map(|d| unsafe { d.GetDeviceRemovedReason() }.is_ok())
            .unwrap_or(false);
        if device_ok && self.swap_chain.is_some() && self.d2d.is_some() {
            if let Some(ref sc) = self.swap_chain {
                if let Ok(desc) = unsafe { sc.GetDesc1() } {
                    if desc.Width == w && desc.Height == h {
                        return;
                    }
                }
            }
        }
        if let Some((d, c)) = self.ensure_still_device() {
            let _ = self.create_swapchain_and_d2d(&d, &c, w, h, true, false);
        }
    }

    fn should_use_live(&self) -> bool {
        if !self.config.live {
            return false;
        }
        if self.config.auto_still_remote && is_remote_session_active() {
            return false;
        }
        true
    }

    fn prepare_live(&mut self, bounds: RECT) -> bool {
        if !self.should_use_live() {
            return false;
        }
        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        let mid = rect_middle(bounds);
        let monitor = unsafe { MonitorFromPoint(POINT { x: mid.0, y: mid.1 }, MONITOR_DEFAULTTONEAREST) };

        let need_gpu = match &self.gpu {
            Some(g) => {
                g.monitor != monitor
                    || g.width != w
                    || g.height != h
                    || unsafe { g.device.GetDeviceRemovedReason() }.is_err()
            }
            None => true,
        };
        if need_gpu {
            self.gpu = None;
            match GpuBackdrop::new(monitor, self.config.blur) {
                Ok(g) => {
                    let dev = g.device.clone();
                    let ctx = g.context.clone();
                    if let Err(e) = self.create_swapchain_and_d2d(&dev, &ctx, w, h, false, true) {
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
                .unwrap_or(true)
                || self.ui_srv.is_none()
                || self.ui_d2d_target.is_none();
            if sc_mismatch {
                if let Some(ref g) = self.gpu {
                    let dev = g.device.clone();
                    let ctx = g.context.clone();
                    if let Err(e) = self.create_swapchain_and_d2d(&dev, &ctx, w, h, true, true) {
                        self.fail_live(&e);
                        return false;
                    }
                }
            }
        }

        if let (Some(ref mut g), Some((sw, _sh, ref px))) = (&mut self.gpu, &self.shot_bgra) {
            if let Err(e) = g.show(px, sw * 4) {
                self.fail_live(&e);
                return false;
            }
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
            self.fail_live("SetWindowDisplayAffinity failed");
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

    fn show_still(&mut self, rebuild_lenses: bool) {
        self.showing_live = false;
        if self.shot_bgra.is_none() {
            let w = (self.bounds.right - self.bounds.left).max(1) as u32;
            let h = (self.bounds.bottom - self.bounds.top).max(1) as u32;
            if self.visible {
                self.cloak(true);
                unsafe {
                    let _ = DwmFlush();
                }
            }
            let px = capture_screen_bgra(self.bounds);
            if self.visible {
                self.cloak(false);
            }
            self.shot_bgra = Some((w, h, px));
        }
        let Some((w, h, px)) = self.shot_bgra.take() else {
            return;
        };
        self.photograph(&px, w as usize, h as usize);
        if let Some(ref d2d) = self.d2d {
            self.plain_bmp = d2d.create_bitmap_bgra(w, h, &px);
        }
        if rebuild_lenses {
            self.apply_cpu_lenses();
        }
        self.mark_dirty();
    }

    fn fail_live(&mut self, err: &str) {
        // Recover the desktop image from GPU before tearing down so we never photograph our own overlay.
        if self.shot_bgra.is_none() {
            if let Some(ref g) = self.gpu {
                if let Some(px) = g.readback_screen() {
                    self.shot_bgra = Some((g.width, g.height, px));
                }
            }
        }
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
        self.show_still(true);
        log_error(&format!("live background unavailable: {err}"));
    }

    fn handle_device_lost(&mut self) {
        log_error("graphics device lost; rebuilding");
        self.stop_live();
        if let Some(ref d2d) = self.d2d {
            unsafe {
                d2d.dc.SetTarget(None);
            }
        }
        self.ui_d2d_target = None;
        self.ui_srv = None;
        self.ui_tex = None;
        self.swap_chain = None;
        self.plain_bmp = None;
        self.backdrop_bmp = None;
        self.tile_lenses.clear();
        self.mixer_lenses.clear();
        self.media_art_bmp = None;
        self.media_art_key.clear();
        self.app_icon_cache.clear();
        self.custom_icon_cache.clear();
        self.d2d = None;
        self.d3d_ctx = None;
        self.d3d_device = None;
        self.gpu = None;
        if let Ok(mut slot) = self.vsync_output.lock() {
            *slot = None;
        }
        if !self.visible {
            return;
        }
        let bounds = self.bounds;
        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        self.cloak(true);
        unsafe {
            let _ = DwmFlush();
        }
        self.shot_bgra = Some((w, h, capture_screen_bgra(bounds)));
        if !self.prepare_live(bounds) {
            self.ensure_still_graphics(w, h);
            self.show_still(true);
        } else {
            self.start_live();
        }
        self.cloak(false);
        self.rebuild();
    }

    fn reconfigure_display(&mut self, new_bounds: RECT, new_dpi: Option<f32>) {
        if !self.visible {
            return;
        }
        self.bounds = new_bounds;
        self.monitor_point = rect_middle(new_bounds);
        self.vsync_hz
            .store(monitor_refresh_hz(self.monitor_point), Ordering::Relaxed);
        let w = (new_bounds.right - new_bounds.left).max(1) as u32;
        let h = (new_bounds.bottom - new_bounds.top).max(1) as u32;
        self.dpi = new_dpi.unwrap_or_else(|| {
            let d = unsafe { GetDpiForWindow(self.hwnd) };
            if d > 0 { d as f32 } else { 96.0 }
        });
        let scale = self.dpi / 96.0;
        self.screen_w = w as f32 / scale;
        self.screen_h = h as f32 / scale;

        self.cloak(true);
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                new_bounds.left,
                new_bounds.top,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
            let _ = DwmFlush();
        }
        self.shot_bgra = Some((w, h, capture_screen_bgra(new_bounds)));
        self.stop_live();
        if !self.prepare_live(new_bounds) {
            self.ensure_still_graphics(w, h);
            self.show_still(true);
        } else {
            self.start_live();
        }
        self.cloak(false);
        self.rebuild();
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
        self.mark_dirty();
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

    fn has_tile(&self, kind: &str) -> bool {
        self.config.tiles.iter().any(|t| t.tile_type == kind)
    }

    fn refresh_sync_tiles(&mut self) {
        let mut changed = false;

        if self.has_tile("volume") || self.has_tile("mute") {
            let vol = Audio::volume();
            let vol_changed = match (self.vol_level, vol) {
                (Some(a), Some(b)) => (a - b).abs() > 1e-4,
                (None, None) => false,
                _ => true,
            };
            if vol_changed {
                self.vol_level = vol;
                changed = true;
            }
            let vm = Audio::muted(0).unwrap_or(false);
            if vm != self.vol_muted {
                self.vol_muted = vm;
                changed = true;
            }
        }
        if self.has_tile("mic") {
            let mm = Audio::muted(1).unwrap_or(false);
            if mm != self.mic_muted {
                self.mic_muted = mm;
                changed = true;
            }
        }
        if self.has_tile("darkmode") {
            let dm = SystemToggles::dark_mode();
            if dm != self.dark_mode {
                self.dark_mode = dm;
                changed = true;
            }
        }
        if self.has_tile("hdr") {
            let hdr = Hdr::state(self.monitor_point).unwrap_or(false);
            if hdr != self.hdr_on {
                self.hdr_on = hdr;
                changed = true;
            }
        }
        if self.has_tile("nightlight") {
            let nl = NightLight::state().unwrap_or(false);
            if nl != self.night_light_on {
                self.night_light_on = nl;
                changed = true;
            }
        }
        if self.has_tile("focus") {
            let fc = DoNotDisturb::state().unwrap_or(false);
            if fc != self.focus_on {
                self.focus_on = fc;
                changed = true;
            }
        }
        if self.has_tile("system") {
            let cpu = Stats::cpu();
            let ram = Stats::ram();
            let disk = Stats::disk();
            let gpu = Stats::gpu();
            let net = NetSpeed::sample();
            if (cpu * 100.0).round() as i32 != (self.cpu_val * 100.0).round() as i32
                || (ram * 100.0).round() as i32 != (self.ram_val * 100.0).round() as i32
                || (disk * 100.0).round() as i32 != (self.disk_val * 100.0).round() as i32
                || gpu != self.gpu_stats
                || (net.0 - self.net_speed.0).abs() > 512.0
                || (net.1 - self.net_speed.1).abs() > 512.0
            {
                changed = true;
            }
            self.cpu_val = cpu;
            self.ram_val = ram;
            self.disk_val = disk;
            self.gpu_stats = gpu;
            self.net_speed = net;
        }
        if self.has_tile("clipboard") {
            let prev = ClipboardTools::peek(self.hwnd);
            if prev != self.clipboard_preview {
                self.clipboard_preview = prev;
                changed = true;
            }
            if let Some(at) = self.clipboard_cleared_at {
                if at.elapsed() >= Duration::from_secs(2) {
                    self.clipboard_cleared_at = None;
                    changed = true;
                }
            }
        }
        if self.has_tile("pomodoro") && self.pomo_running {
            changed = true;
        }
        if let Some((at, _, _, _)) = self.slider_hud {
            if at.elapsed() >= Duration::from_millis(1200) {
                self.slider_hud = None;
                changed = true;
            }
        }
        if self.has_tile("battery") {
            let bat = Power::battery();
            let has_m = Power::has_modes();
            let mode = if has_m { Power::mode() } else { None };
            if bat != self.battery_info || has_m != self.power_has_modes || mode != self.power_mode {
                self.battery_info = bat;
                self.power_has_modes = has_m;
                self.power_mode = mode;
                changed = true;
            }
        }
        if self.has_tile("clock") || self.has_tile("calendar") {
            let now = Local::now();
            let ck = (now.year(), now.month(), now.day(), now.hour(), now.minute());
            if ck != self.last_clock_key {
                self.last_clock_key = ck;
                changed = true;
            }
        }

        if changed {
            self.mark_dirty();
        }
    }

    fn poll_async_tiles(&mut self, include_brightness: bool) {
        let hwnd_raw = self.hwnd.0 as isize;
        let epoch = self.opening_epoch;

        if self.has_tile("connectivity") && !self.radios_in_flight {
            self.radios_in_flight = true;
            let tx = self.bg_tx.clone();
            std::thread::spawn(move || {
                let snap = Radios::snapshot_sync();
                let _ = tx.send(BgEvent::Radios { epoch, snap });
                post_bg(hwnd_raw);
            });
        }

        if self.has_tile("media") && !self.media_in_flight {
            self.media_in_flight = true;
            let tx = self.bg_tx.clone();
            let last_key = self.media_art_key.clone();
            let pref = self.preferred_media_app.clone();
            std::thread::spawn(move || {
                let snap = Media::snapshot_sync(&last_key, pref.as_deref());
                let _ = tx.send(BgEvent::Media { epoch, snap });
                post_bg(hwnd_raw);
            });
        }

        if include_brightness && self.has_tile("brightness") && !self.brightness_in_flight {
            self.brightness_in_flight = true;
            let tx = self.bg_tx.clone();
            let pt = self.monitor_point;
            std::thread::spawn(move || {
                let v = Brightness::get_sync(pt.0, pt.1, false);
                let _ = tx.send(BgEvent::Brightness {
                    epoch,
                    monitor: pt,
                    value: v,
                });
                post_bg(hwnd_raw);
            });
        }
    }

    fn poll_bluetooth_sheet(&mut self) {
        let epoch = self.opening_epoch;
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
                        epoch,
                        has_bt: r.has_bt,
                        bt_on: r.bt_on,
                        devices,
                    });
                    post_bg(hwnd_raw);
                });
            }
        }
    }

    fn poll_displays_sheet(&mut self) {
        let epoch = self.opening_epoch;
        let tx = self.bg_tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let monitors = Brightness::enumerate_monitors_sync();
            let _ = tx.send(BgEvent::DisplaysList { epoch, monitors });
            post_bg(hwnd_raw);
        });
    }

    fn poll_network_sheet(&mut self) {
        let epoch = self.opening_epoch;
        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Network(ref mut net) = sheet.kind {
                if net.polling {
                    return;
                }
                net.polling = true;
                net.last_poll = Instant::now();
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    let r = Radios::snapshot_sync();
                    let snap = NetworkController::snapshot_sync();
                    let _ = tx.send(BgEvent::NetworkInfo {
                        epoch,
                        has_wifi: r.has_wifi,
                        wifi_on: r.wifi_on,
                        snap,
                    });
                    post_bg(hwnd_raw);
                });
            }
        }
    }

    fn drain_bg_events(&mut self) {
        let mut changed = false;
        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::Radios { epoch, snap: r } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    self.radios_in_flight = false;
                    if r != self.radios {
                        self.radios = r;
                        changed = true;
                    }
                }
                BgEvent::Media { epoch, snap: m } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    self.media_in_flight = false;
                    let mut art_changed = false;
                    if let Some(ref bytes) = m.thumbnail_bytes {
                        if let Some(ref d2d) = self.d2d {
                            self.media_art_bmp = d2d.decode_image_bytes(bytes);
                            self.media_art_key = m.art_key.clone();
                            art_changed = true;
                        }
                    } else if !m.active || m.art_key.is_empty() || m.art_key != self.media_art_key {
                        if self.media_art_bmp.is_some() || self.media_art_key != m.art_key {
                            art_changed = true;
                        }
                        self.media_art_bmp = None;
                        self.media_art_key = m.art_key.clone();
                    }
                    if art_changed
                        || m.title != self.media.title
                        || m.artist != self.media.artist
                        || m.playing != self.media.playing
                        || m.active != self.media.active
                    {
                        changed = true;
                    }
                    self.media = m;
                }
                BgEvent::Brightness { epoch, monitor, value } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    self.brightness_in_flight = false;
                    if monitor == self.monitor_point {
                        let new_avail = value.is_some();
                        if new_avail != self.brightness_available || !self.brightness_known {
                            changed = true;
                        }
                        self.brightness_available = new_avail;
                        self.brightness_known = true;
                        let captured = matches!(self.dragging_slider, Some((false, _, _)));
                        if !captured && !(self.brightness_touched && self.brightness_available) {
                            let new_lvl = value.unwrap_or(0.0);
                            if (new_lvl - self.brightness_level).abs() > 1e-4 {
                                self.brightness_level = new_lvl;
                                changed = true;
                            }
                        }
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
                BgEvent::BluetoothList { epoch, has_bt, bt_on, devices } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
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
                BgEvent::BluetoothSetResult { epoch, container, ok } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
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
                BgEvent::DisplaysList { epoch, monitors } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    if let Some(ref mut sheet) = self.sheet {
                        if let SheetKind::Displays(ref mut disp) = sheet.kind {
                            disp.loaded = true;
                            disp.monitors = monitors;
                            changed = true;
                        }
                    }
                }
                BgEvent::NetworkInfo { epoch, has_wifi, wifi_on, snap } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    if let Some(ref mut sheet) = self.sheet {
                        if let SheetKind::Network(ref mut net) = sheet.kind {
                            net.polling = false;
                            net.loaded = true;
                            net.has_wifi_radio = has_wifi;
                            net.wifi_on = wifi_on;
                            net.snap = snap;
                            net.busy_ssid = None;
                            changed = true;
                        }
                    }
                }
                BgEvent::NetworkActionDone { epoch } => {
                    if epoch != self.opening_epoch || !self.visible {
                        continue;
                    }
                    self.poll_network_sheet();
                    self.poll_async_tiles(false);
                }
            }
        }
        if changed {
            self.mark_dirty();
        }
    }

    /// Keyboard brightness key handler (`BrightnessKeys`), works even when overlay is closed.
    fn step_brightness(&mut self, direction: i32) {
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
                    self.mark_dirty();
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

    fn open_mixer(&mut self) {
        self.mixer_open = true;
        self.mixer_choosing_app = None;
        let outputs = Audio::outputs();
        let apps = Audio::apps_for_outputs(&outputs);
        self.rebuild_mixer(outputs, apps);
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
        self.mark_dirty();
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
        let apps = Audio::apps_for_outputs(&outputs);
        let sig = Self::mixer_sig(&outputs, &apps);
        if sig != self.mixer_signature && self.dragging_slider.is_none() {
            self.rebuild_mixer(outputs, apps);
        } else {
            // Update strip levels/mutes; only mark dirty if something actually changed.
            let mut changed = false;
            for (i, s) in self.mixer_strips.iter_mut().enumerate() {
                if matches!(self.dragging_slider, Some((true, idx, _)) if idx == i) {
                    continue;
                }
                if s.is_master {
                    let lvl = Audio::volume().unwrap_or(0.0);
                    let mutd = Audio::muted(0).unwrap_or(false);
                    if (lvl - s.level).abs() > 1e-4 || mutd != s.muted {
                        s.level = lvl;
                        s.muted = mutd;
                        changed = true;
                    }
                } else if let Some(ai) = s.app_index {
                    if let Some(app) = self.mixer_apps.get(ai) {
                        let lvl = app.level();
                        let mutd = app.muted();
                        if (lvl - s.level).abs() > 1e-4 || mutd != s.muted {
                            s.level = lvl;
                            s.muted = mutd;
                            changed = true;
                        }
                    }
                }
            }
            if changed {
                self.mark_dirty();
            }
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
        self.mark_dirty();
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
        self.drag_sheet_slider = None;
        self.hovered_hit_idx = None;
        self.hovered_tooltip = None;
        self.ui_dirty = true;
        self.drawn_amount = -1.0;
        self.sync_caret_timer(false);
        self.mark_dirty();
    }

    fn open_gallery(&mut self) {
        self.sheet = Some(ActiveSheet::new(SheetKind::Gallery, 0));
        self.sync_caret_timer(false);
        self.mark_dirty();
    }

    fn open_tile_options(&mut self, tile_idx: usize) {
        if let Some(tile) = self.config.tiles.get(tile_idx) {
            let ed = TileEditorState::new(tile_idx, tile);
            self.sheet = Some(ActiveSheet::new(SheetKind::Editor(ed), 0));
            self.sync_caret_timer(false);
            self.mark_dirty();
        }
    }

    fn open_bluetooth(&mut self) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Bluetooth(BluetoothSheetState::default()),
            0,
        ));
        self.sync_caret_timer(false);
        self.poll_bluetooth_sheet();
        self.mark_dirty();
    }

    fn open_displays(&mut self) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Displays(DisplaysSheetState::default()),
            0,
        ));
        self.sync_caret_timer(false);
        self.poll_displays_sheet();
        self.mark_dirty();
    }

    fn open_audio_input(&mut self) {
        let state = AudioInputSheetState {
            inputs: Audio::inputs(),
            gain: Audio::mic_volume().unwrap_or(0.5),
            muted: Audio::muted(1).unwrap_or(false),
            gain_rect: D2D_RECT_F::default(),
        };
        self.sheet = Some(ActiveSheet::new(SheetKind::AudioInput(state), 0));
        self.sync_caret_timer(false);
        self.mark_dirty();
    }

    fn open_network(&mut self) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Network(NetworkSheetState::default()),
            0,
        ));
        self.sync_caret_timer(false);
        self.poll_network_sheet();
        self.mark_dirty();
    }

    // ---- Pomodoro Timer & Edit Undo & Blur Helpers -------------------------

    fn pomo_remaining_now(&self) -> u64 {
        if self.pomo_running {
            if let Some(end) = self.pomo_end_at {
                let now = Instant::now();
                if end > now {
                    return end.duration_since(now).as_secs();
                }
                return 0;
            }
        }
        self.pomo_remaining_secs
    }

    fn pomo_toggle(&mut self) {
        if self.pomo_running {
            self.pomo_remaining_secs = self.pomo_remaining_now();
            self.pomo_running = false;
            self.pomo_end_at = None;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_POMODORO);
            }
        } else {
            if self.pomo_remaining_secs == 0 {
                self.pomo_remaining_secs = self.pomo_duration_secs;
            }
            self.pomo_running = true;
            self.pomo_end_at = Some(Instant::now() + Duration::from_secs(self.pomo_remaining_secs));
            unsafe {
                SetTimer(self.hwnd, TIMER_POMODORO, 1000, None);
            }
        }
        self.mark_dirty();
    }

    fn pomo_reset(&mut self) {
        self.pomo_running = false;
        self.pomo_end_at = None;
        self.pomo_remaining_secs = self.pomo_duration_secs;
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_POMODORO);
        }
        self.mark_dirty();
    }

    fn pomo_set_preset(&mut self, secs: u64) {
        self.pomo_duration_secs = secs;
        self.pomo_remaining_secs = secs;
        if self.pomo_running {
            self.pomo_end_at = Some(Instant::now() + Duration::from_secs(secs));
        }
        self.mark_dirty();
    }

    fn tick_pomodoro(&mut self) {
        if !self.pomo_running {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_POMODORO);
            }
            return;
        }
        let rem = self.pomo_remaining_now();
        self.pomo_remaining_secs = rem;
        if rem == 0 {
            self.pomo_running = false;
            self.pomo_end_at = None;
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_POMODORO);
            }
            play_timer_chime();
            let mins = self.pomo_duration_secs / 60;
            self.show_tray_toast("Pomodoro finished", &format!("Your {mins}-minute timer is complete."));
        }
        if self.visible {
            self.mark_dirty();
        }
    }

    fn show_tray_toast(&self, title: &str, msg: &str) {
        let Some(hwnd) = self.tray_hwnd else {
            return;
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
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

    fn push_undo(&mut self) {
        self.edit_undo.push(self.config.tiles.clone());
        if self.edit_undo.len() > 30 {
            self.edit_undo.remove(0);
        }
    }

    fn undo_edit(&mut self) {
        if let Some(prev) = self.edit_undo.pop() {
            self.config.tiles = prev;
            self.config.save();
            self.rebuild();
        }
    }

    fn adjust_blur(&mut self, delta: f64) {
        self.config.blur = ((self.config.blur + delta) * 10.0).round() / 10.0;
        self.config.blur = self.config.blur.clamp(0.2, 2.0);
        self.config.save();
        if self.showing_live {
            if let Some(ref mut g) = self.gpu {
                g.set_blur_strength(self.config.blur);
            }
            self.drawn_amount = -1.0; // force live recompose
        } else {
            let w = (self.bounds.right - self.bounds.left).max(1) as u32;
            let h = (self.bounds.bottom - self.bounds.top).max(1) as u32;
            self.cloak(true);
            unsafe {
                let _ = DwmFlush();
            }
            let px = capture_screen_bgra(self.bounds);
            self.cloak(false);
            self.photograph(&px, w as usize, h as usize);
            if let Some(ref d2d) = self.d2d {
                self.plain_bmp = d2d.create_bitmap_bgra(w, h, &px);
            }
            self.apply_cpu_lenses();
        }
        self.mark_dirty();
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
        self.sync_caret_timer(false);
        self.mark_dirty();
    }

    fn open_message(&mut self, title: &str, text: &str) {
        self.sheet = Some(ActiveSheet::new(
            SheetKind::Message {
                title: title.to_string(),
                text: text.to_string(),
            },
            0,
        ));
        self.sync_caret_timer(false);
        self.mark_dirty();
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
                let press_key = 1000u64 + idx as u64;
                let press_scale = self
                    .press_anims
                    .get(&press_key)
                    .map(|a| a.value())
                    .unwrap_or(1.0);
                let base_sx = cx + (bx - bw * 0.5) * s;
                let base_sy = cy + (by - panel_h * 0.5) * s;
                let tile_cx = base_sx + tw * s * 0.5;
                let tile_cy = base_sy + th * s * 0.5;
                let sc = s * press_scale;
                let sx = tile_cx - tw * sc * 0.5;
                let sy = tile_cy - th * sc * 0.5;
                shapes.push(GlassShape {
                    x: sx * density,
                    y: sy * density,
                    width: tw * sc * density,
                    height: th * sc * density,
                    radius: ui_const::corner(t.w, t.h) * sc * density,
                    bevel: ui_const::BEVEL * sc * density,
                });
            }
        }
        shapes
    }

    /// Computes a conservative physical-pixel bounding box for the foreground UI blit pass
    /// so GPU blending skips untouched desktop margins whenever no sheet/tooltip/drag is active.
    fn compute_ui_bounds_px(&self, pop: f32, back_w: f32, back_h: f32) -> (f32, f32, f32, f32) {
        if self.sheet.is_some()
            || self.hovered_tooltip.is_some()
            || self.dragging_tile.is_some()
            || self.mixer_open
        {
            return (0.0, 0.0, back_w, back_h);
        }
        let density = self.dpi / 96.0;
        let (left_unpopped, top_unpopped, bw, bh) = self.board_origin_dip();
        let toolbar_h = if self.editing { 68.0 } else { 0.0 };
        let panel_h = bh + toolbar_h;
        let s = self.zoom * pop;
        let cx = left_unpopped + bw * self.zoom * 0.5;
        let cy = top_unpopped + panel_h * self.zoom * 0.5;
        // Include generous margin for edit badges, jiggle rotation, and wide edit toolbar.
        let extra_w = if self.editing { 180.0 } else { 24.0 };
        let extra_h = if self.editing { 36.0 } else { 24.0 };
        let half_w = (bw * 0.5 + extra_w) * s;
        let half_h = (panel_h * 0.5 + extra_h) * s;
        let x0 = ((cx - half_w) * density).floor().clamp(0.0, back_w);
        let y0 = ((cy - half_h) * density).floor().clamp(0.0, back_h);
        let x1 = ((cx + half_w) * density).ceil().clamp(x0, back_w);
        let y1 = ((cy + half_h) * density).ceil().clamp(y0, back_h);
        (x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }

    fn render_frame(&mut self) {
        if !self.visible {
            return;
        }
        self.drain_bg_events();

        // Check closing completion
        if self.closing && !self.fade_anim.active() {
            self.finish_closing_inner(true);
            return;
        }

        // Periodic Bluetooth / Network sheet polling
        if let Some(ref sheet) = self.sheet {
            match &sheet.kind {
                SheetKind::Bluetooth(bt) => {
                    if !bt.polling && bt.last_poll.elapsed() >= Duration::from_secs(2) {
                        self.poll_bluetooth_sheet();
                    }
                }
                SheetKind::Network(net) => {
                    if !net.polling && net.last_poll.elapsed() >= Duration::from_secs(4) {
                        self.poll_network_sheet();
                    }
                }
                _ => {}
            }
        }

        let mut fresh = false;
        let mut need_reconfigure = false;
        if self.capturing {
            if let Some(ref mut g) = self.gpu {
                match g.capture(self.presented_last_frame && self.skip_unchanged) {
                    Ok(CaptureOutcome::Fresh) => fresh = true,
                    Ok(CaptureOutcome::Unchanged) => {}
                    Ok(CaptureOutcome::NeedsReconfigure) => need_reconfigure = true,
                    Err(e) => {
                        self.fail_live(&e);
                    }
                }
            }
        }
        if need_reconfigure {
            let b = monitor_bounds_at_cursor();
            self.reconfigure_display(b, None);
            return;
        }

        let amount = self.fade_anim.value();
        let pop = self.pop_anim.value();
        let any_anim = self.fade_anim.active()
            || self.pop_anim.active()
            || self.editing
            || self.press_anims.values().any(|a| a.active());

        let shapes = self.collect_glass_shapes(pop);
        if self.skip_unchanged
            && !self.dirty
            && !fresh
            && !any_anim
            && (amount - self.drawn_amount).abs() < 1e-4
            && shapes == self.drawn_shapes
        {
            self.presented_last_frame = false;
            if !self.showing_live && !self.closing {
                self.set_vsync_active(false);
            }
            return;
        }

        // Acquire swapchain backbuffer
        let Some(ref sc) = self.swap_chain else {
            return;
        };
        let back_tex: ID3D11Texture2D = match unsafe { sc.GetBuffer(0) } {
            Ok(t) => t,
            Err(e) => {
                if e.code() == DXGI_ERROR_DEVICE_REMOVED || e.code() == DXGI_ERROR_DEVICE_RESET {
                    self.handle_device_lost();
                }
                return;
            }
        };

        let density = self.dpi / 96.0;
        let mut end_draw_err: Option<windows::core::Error> = None;

        if self.showing_live && self.ui_srv.is_some() && self.ui_d2d_target.is_some() {
            // Only re-render the foreground Direct2D UI layer when UI state/animations actually changed!
            let ui_needs_redraw = self.dirty
                || self.ui_dirty
                || self.editing
                || self.press_anims.values().any(|a| a.active())
                || (pop - self.ui_pop_drawn).abs() > 1e-4;
            if ui_needs_redraw {
                if let (Some(ref d2d), Some(ref target)) = (&self.d2d, &self.ui_d2d_target) {
                    unsafe {
                        d2d.dc.SetTarget(target);
                        d2d.dc.SetDpi(self.dpi, self.dpi);
                    }
                }
                if let Err(e) = self.draw_ui_onto_dc(1.0, pop, true) {
                    end_draw_err = Some(e);
                }
                if let Some(ref d2d) = self.d2d {
                    unsafe {
                        d2d.dc.SetTarget(None);
                    }
                }
                if end_draw_err.is_none() {
                    self.ui_dirty = false;
                    self.ui_pop_drawn = pop;
                }
            }

            if end_draw_err.is_none() {
                if let Some((gw, gh)) = self.gpu.as_ref().map(|g| (g.width as f32, g.height as f32))
                {
                    let (ux, uy, uw, uh) = self.compute_ui_bounds_px(pop, gw, gh);
                    if let (Some(ref mut g), Some(ref dev), Some(ref ui_srv)) =
                        (&mut self.gpu, &self.d3d_device, &self.ui_srv)
                    {
                        let mut rtv: Option<ID3D11RenderTargetView> = None;
                        if unsafe { dev.CreateRenderTargetView(&back_tex, None, Some(&mut rtv)) }
                            .is_ok()
                        {
                            if let Some(ref rtv) = rtv {
                                g.compose_to(rtv, &shapes, density, amount, 20.0 / 255.0);
                                g.blit_ui(rtv, ui_srv, ux, uy, uw, uh, amount);
                            }
                        }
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

            if let Err(e) = self.draw_ui_onto_dc(amount, pop, false) {
                end_draw_err = Some(e);
            }

            if let Some(ref d2d) = self.d2d {
                unsafe {
                    d2d.dc.SetTarget(None);
                }
            }
            drop(target_bmp);
            drop(surface);
            drop(back_tex);
        }

        if let Some(e) = end_draw_err {
            if e.code() == D2DERR_RECREATE_TARGET
                || e.code() == DXGI_ERROR_DEVICE_REMOVED
                || e.code() == DXGI_ERROR_DEVICE_RESET
            {
                self.handle_device_lost();
            }
            return;
        }

        let present_hr = if let Some(ref sc) = self.swap_chain {
            unsafe { sc.Present(1, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)) }
        } else {
            return;
        };
        if present_hr == DXGI_ERROR_DEVICE_REMOVED || present_hr == DXGI_ERROR_DEVICE_RESET {
            self.handle_device_lost();
            return;
        }
        if present_hr.is_err() {
            return;
        }

        self.drawn_shapes = shapes;
        self.drawn_amount = amount;
        self.dirty = false;
        self.presented_last_frame = true;
        if self.showing_live {
            self.live_frames += 1;
        } else if !any_anim && !self.closing {
            // Still mode frame is completely settled: park VSync until input/timer wakes it.
            self.set_vsync_active(false);
        }
    }

    fn draw_ui_onto_dc(
        &mut self,
        alpha: f32,
        pop: f32,
        transparent_clear: bool,
    ) -> Result<(), windows::core::Error> {
        // Temporarily take `d2d` out so we can pass `&mut d2d` while reading `self`!
        let mut d2d = match self.d2d.take() {
            Some(d) => d,
            None => return Ok(()),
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

        // Dim layer `#14000000` (in live mode this is already folded into the Background GPU shader!)
        if !transparent_clear {
            if let Some(dim) = d2d.solid(color_with_alpha(parse_color(Some("#14000000"), "#000000"), alpha)) {
                unsafe {
                    d2d.dc.FillRectangle(&full, &dim);
                }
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

        let res = unsafe { d2d.dc.EndDraw(None, None) };
        self.d2d = Some(d2d);
        res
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
                "connectivity"
                    | "media"
                    | "volume"
                    | "brightness"
                    | "clock"
                    | "calendar"
                    | "system"
                    | "battery"
                    | "pomodoro"
                    | "clipboard"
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
            if !self.editing && self.kbd_focus_tile == Some(idx) {
                d2d.draw_rounded_border(
                    local_rect,
                    radius,
                    2.4,
                    Some(parse_color(Some("#CC0A84FF"), "#0A84FF")),
                    alpha,
                );
            } else {
                d2d.draw_rounded_border(local_rect, radius, 1.0, None, alpha);
            }

            // Draw tile content
            match tile.tile_type.as_str() {
                "connectivity" => self.draw_connectivity(d2d, screen_rect, s, alpha, white, glass),
                "media" => self.draw_now_playing(d2d, tw, th, screen_rect, s, alpha, white, dim, glass),
                "volume" => self.draw_slider_tile(d2d, idx, false, tw, th, radius, screen_rect, s, alpha, white),
                "brightness" => self.draw_slider_tile(d2d, idx, true, tw, th, radius, screen_rect, s, alpha, white),
                "clock" => self.draw_clock(d2d, tw, th, tile.h, white, dim),
                "calendar" => self.draw_calendar(d2d, tw, alpha, white, dim),
                "system" => self.draw_system_stats(d2d, tw, th, screen_rect, alpha, white, dim, glass),
                "battery" => self.draw_battery(d2d, tw, th, screen_rect, s, accent, alpha, white, dim, glass),
                "pomodoro" => self.draw_pomodoro(d2d, tw, th, tile.w, screen_rect, s, alpha, white, dim, glass),
                "clipboard" => self.draw_clipboard(d2d, tw, th, tile.w, tile.h, screen_rect, s, alpha, white, dim, glass),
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

                    // Optional custom PNG/ICO/EXE image icon on custom buttons
                    let custom_bmp = if custom {
                        if let Some(ref ip) = tile.icon_path {
                            let exp = crate::system_controls::expand_env(ip);
                            if !self.custom_icon_cache.contains_key(&exp) {
                                let loaded = d2d.load_image_file(&exp);
                                self.custom_icon_cache.insert(exp.clone(), loaded);
                            }
                            self.custom_icon_cache.get(&exp).and_then(|o| o.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if tile.w == 1 {
                        if let Some(ref bmp) = custom_bmp {
                            let ir = D2D_RECT_F {
                                left: (tw - 38.0) * 0.5,
                                top: (th - 38.0) * 0.5,
                                right: (tw + 38.0) * 0.5,
                                bottom: (th + 38.0) * 0.5,
                            };
                            if d2d.push_rounded_clip(ir, 9.0).is_some() {
                                unsafe {
                                    d2d.dc.DrawBitmap(
                                        bmp,
                                        Some(&ir),
                                        alpha,
                                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                                        None,
                                        None,
                                    );
                                }
                                d2d.pop_clip();
                            }
                        } else {
                            d2d.draw_icon(glyph, icon_size, local_rect, fg);
                        }
                    } else {
                        let icon_r = D2D_RECT_F { left: 0.0, top: 0.0, right: ui_const::CELL, bottom: th };
                        if let Some(ref bmp) = custom_bmp {
                            let ir = D2D_RECT_F {
                                left: (ui_const::CELL - 36.0) * 0.5,
                                top: (th - 36.0) * 0.5,
                                right: (ui_const::CELL + 36.0) * 0.5,
                                bottom: (th + 36.0) * 0.5,
                            };
                            if d2d.push_rounded_clip(ir, 8.0).is_some() {
                                unsafe {
                                    d2d.dc.DrawBitmap(
                                        bmp,
                                        Some(&ir),
                                        alpha,
                                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                                        None,
                                        None,
                                    );
                                }
                                d2d.pop_clip();
                            }
                        } else {
                            d2d.draw_icon(glyph, icon_size, icon_r, fg);
                        }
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
                        // Show `…` badge on Mic off tile only on hover so resting state matches C# 100%.
                        if tile.tile_type == "mic" && is_hovered {
                            let bx = tw - 24.0;
                            let by = th - 24.0;
                            let badge = D2D_RECT_F { left: bx, top: by, right: bx + 24.0, bottom: by + 24.0 };
                            d2d.fill_rounded_rect(badge, 12.0, color_with_alpha(parse_color(Some("#E6636366"), "#636366"), alpha));
                            d2d.draw_rounded_border(badge, 12.0, 1.0, None, alpha);
                            d2d.draw_icon("\u{E712}", 11.0, badge, white);
                            let sr = D2D_RECT_F {
                                left: screen_rect.left + badge.left * s,
                                top: screen_rect.top + badge.top * s,
                                right: screen_rect.left + badge.right * s,
                                bottom: screen_rect.top + badge.bottom * s,
                            };
                            self.hits.push(HitItem {
                                rect: sr,
                                action: HitAction::MicMore,
                                tooltip: Some("Microphone switcher & gain".to_string()),
                                cursor_hand: true,
                                cursor_move: false,
                                press_key: Some(2301),
                            });
                        }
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
        let blur_pct = (self.config.blur * 100.0).round() as i32;
        let blur_less = "Less blur".to_string();
        let blur_more = format!("More blur ({blur_pct}%)");
        let items: Vec<(&str, &str, Option<&str>, HitAction)> = vec![
            ("Add a control", "\u{E710}", None, HitAction::ToolbarAdd),
            ("Smaller", "\u{E738}", None, HitAction::ToolbarSmaller),
            ("Bigger", "\u{E710}", None, HitAction::ToolbarBigger),
            (&blur_less, "\u{E738}", None, HitAction::ToolbarBlurDown),
            (&blur_more, "\u{E710}", None, HitAction::ToolbarBlurUp),
            ("Import", "\u{E896}", None, HitAction::ToolbarImport),
            ("Export", "\u{E898}", None, HitAction::ToolbarExport),
            ("Done", "\u{E73E}", Some("#0A84FF"), HitAction::ToolbarDone),
        ];
        let widths: Vec<f32> = items
            .iter()
            .map(|(text, _, _, _)| 34.0 + text.len() as f32 * 7.6 + 18.0)
            .collect();
        let total_w: f32 = widths.iter().sum::<f32>() + items.len() as f32 * 8.0;
        let mut x = cx - total_w * 0.5 * s;
        let white = color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha);
        let glass = color_with_alpha(parse_color(Some("#2BFFFFFF"), "#FFFFFF"), alpha);
        let glass_hover = color_with_alpha(parse_color(Some("#40FFFFFF"), "#FFFFFF"), alpha);

        for (i, ((text, glyph, col, act), &w)) in items.iter().zip(widths.iter()).enumerate() {
            x += 4.0 * s;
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
            let (tw, _) = d2d.measure_text(text, false, 13.5 * s, W_SEMIBOLD, 400.0, false);
            let icon_w = 15.0 * s;
            let gap = 7.0 * s;
            let content_w = icon_w + gap + tw;
            let start_x = (rect.left + rect.right - content_w) * 0.5;
            d2d.draw_icon(
                glyph,
                13.5 * s,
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
                13.5 * s,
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
            x += (w + 4.0) * s;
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
        // First tuple in connectivity defs needs None for more_opt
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
                None,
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
                Some((HitAction::ConnectivityWifiMore, "Network & Wi-Fi", 2098u64)),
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
                Some((HitAction::ConnectivityBluetoothMore, "Bluetooth devices", 2099u64)),
            ),
            (
                1,
                1,
                "\u{E839}",
                "Network & Wi-Fi",
                true,
                "#30D158",
                true,
                HitAction::ConnectivityNetwork,
                None,
            ),
        ];
        for (i, (c, r, glyph, tip, on, color, avail, act, more_opt)) in defs.into_iter().enumerate() {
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
            if let Some((more_act, more_tip, more_pk)) = more_opt {
                let is_bt = matches!(more_act, HitAction::ConnectivityBluetoothMore);
                let cell_sr = D2D_RECT_F {
                    left: tile_screen.left + (10.0 + c as f32 * cell_sz) * s,
                    top: tile_screen.top + (10.0 + r as f32 * cell_sz) * s,
                    right: tile_screen.left + (10.0 + (c + 1) as f32 * cell_sz) * s,
                    bottom: tile_screen.top + (10.0 + (r + 1) as f32 * cell_sz) * s,
                };
                // Keep Bluetooth `…` always visible (matching C#); show Wi-Fi `…` on hover for clean visual parity.
                if is_bt || (!self.editing && self.sheet.is_none() && point_in_rect(self.mouse, cell_sr)) {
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
                            action: more_act,
                            tooltip: Some(more_tip.to_string()),
                            cursor_hand: true,
                            cursor_move: false,
                            press_key: Some(more_pk),
                        });
                    }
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
                    let sz = bmp.GetSize();
                    let side = sz.width.min(sz.height).max(1.0);
                    let src = D2D_RECT_F {
                        left: (sz.width - side) * 0.5,
                        top: (sz.height - side) * 0.5,
                        right: (sz.width + side) * 0.5,
                        bottom: (sz.height + side) * 0.5,
                    };
                    d2d.dc.DrawBitmap(
                        bmp,
                        Some(&art),
                        alpha,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        Some(&src),
                        None,
                    );
                }
                d2d.pop_clip();
            }
        } else {
            d2d.fill_rounded_rect(art, 10.0, glass);
            d2d.draw_icon("\u{E8D6}", 20.0, art, dim);
        }

        let is_wide = tw > 260.0;
        let tile_hovered = !self.editing && self.sheet.is_none() && point_in_rect(self.mouse, tile_screen);

        // Title & artist centered vertically in middle row (66..th-50), matching C# Tiles.cs exactly
        let mid_top = 66.0;
        let mid_bot = th - 50.0;
        let text_h = if self.media.artist.is_empty() { 18.0 } else { 33.0 };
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
            D2D_RECT_F { left: 21.0, top: ty, right: tw - 21.0, bottom: ty + 19.0 },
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
                D2D_RECT_F { left: 21.0, top: ty + 17.5, right: tw - 21.0, bottom: ty + 34.0 },
                dim,
            );
        }

        // Click art / title area to focus the playing app
        if !self.editing && self.media.active && !self.media.source_app_id.is_empty() {
            let focus_r = D2D_RECT_F {
                left: tile_screen.left + 16.0 * s,
                top: tile_screen.top + 16.0 * s,
                right: tile_screen.left + (tw - 16.0) * s,
                bottom: tile_screen.top + (th - 50.0) * s,
            };
            self.hits.push(HitItem {
                rect: focus_r,
                action: HitAction::MediaFocusApp,
                tooltip: Some(format!("Open {}", self.media.source_name)),
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });
        }

        // Source switcher pill: always shown on spacious 4x2, hover-only on 2x2 so resting 2x2 matches C# 100%!
        if self.media.sessions.len() > 1 && (is_wide || tile_hovered) {
            let cur_idx = self
                .media
                .sessions
                .iter()
                .position(|(id, _)| id == &self.media.source_app_id)
                .unwrap_or(0);
            let short_name: String = self.media.source_name.chars().take(7).collect();
            let lbl = format!("{short_name} {}/{}", cur_idx + 1, self.media.sessions.len());
            let (lw, _) = d2d.measure_text(&lbl, false, 11.0, W_SEMIBOLD, tw - 92.0, false);
            let pw = (lw + 18.0).min(tw - 88.0).max(58.0);
            let pill = D2D_RECT_F {
                left: tw - 21.0 - pw,
                top: 22.0,
                right: tw - 21.0,
                bottom: 46.0,
            };
            d2d.fill_rounded_rect(pill, 12.0, glass);
            d2d.draw_rounded_border(pill, 12.0, 1.0, None, alpha);
            d2d.draw_text(
                &lbl,
                false,
                11.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                true,
                D2D_RECT_F { left: pill.left + 6.0, top: pill.top, right: pill.right - 6.0, bottom: pill.bottom },
                white,
            );
            if !self.editing {
                let sr = D2D_RECT_F {
                    left: tile_screen.left + pill.left * s,
                    top: tile_screen.top + pill.top * s,
                    right: tile_screen.left + pill.right * s,
                    bottom: tile_screen.top + pill.bottom * s,
                };
                self.hits.push(HitItem {
                    rect: sr,
                    action: HitAction::MediaNextSource,
                    tooltip: Some("Switch media source".to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2150),
                });
            }
        }

        // Bottom controls: Prev, Play/Pause, Next — exact C# Ui.Pill(48, 36) with 1px Ui.Edge glass rims!
        let play_glyph = if self.media.playing { "\u{F8AE}" } else { "\u{F5B0}" };
        let btns = [
            ("\u{F8AC}", 18.0f32, 0xB1u8),
            (play_glyph, 24.0f32, 0xB3u8),
            ("\u{F8AD}", 18.0f32, 0xB0u8),
        ];
        let total_w = 48.0 * 3.0;
        let start_x = (tw - total_w) * 0.5;
        let cy = if is_wide && self.media.active && self.media.timeline_end_ms > 0 {
            th - 18.0 - 36.0
        } else {
            th - 14.0 - 36.0
        };
        for (i, (g, sz, vk)) in btns.into_iter().enumerate() {
            let r = D2D_RECT_F {
                left: start_x + i as f32 * 48.0,
                top: cy,
                right: start_x + (i + 1) as f32 * 48.0,
                bottom: cy + 36.0,
            };
            let pk = 2100 + i as u64;
            let pscale = self.press_anims.get(&pk).map(|a| a.value()).unwrap_or(1.0);
            let btn_r = if (pscale - 1.0).abs() > 1e-3 {
                let bx = (r.left + r.right) * 0.5;
                let by = (r.top + r.bottom) * 0.5;
                let hw = 24.0 * pscale;
                let hh = 18.0 * pscale;
                D2D_RECT_F { left: bx - hw, top: by - hh, right: bx + hw, bottom: by + hh }
            } else {
                r
            };
            // Match C# Ui.Pill(48, 36): transparent fill with 1px Ui.Edge rim!
            d2d.draw_rounded_border(btn_r, 18.0 * pscale, 1.0, None, alpha);
            d2d.draw_icon(g, sz * pscale, btn_r, white);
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
                    press_key: Some(pk),
                });
            }
        }

        // Subtle progress bar along the bottom of the 4x2 Now Playing tile (keeps 2x2 100% pure like C#).
        if is_wide && self.media.active && self.media.timeline_end_ms > 0 {
            let extra = if self.media.playing {
                self.media.timeline_at.elapsed().as_millis() as u64
            } else {
                0
            };
            let pos = (self.media.timeline_pos_ms + extra).min(self.media.timeline_end_ms);
            let frac = (pos as f32 / self.media.timeline_end_ms as f32).clamp(0.0, 1.0);
            let bar_x = 22.0;
            let bar_w = tw - 44.0;
            let bar_y = th - 10.0;
            d2d.fill_rounded_rect(
                D2D_RECT_F { left: bar_x, top: bar_y, right: bar_x + bar_w, bottom: bar_y + 3.0 },
                1.5,
                color_with_alpha(glass, 0.7),
            );
            if frac > 0.005 {
                d2d.fill_rounded_rect(
                    D2D_RECT_F {
                        left: bar_x,
                        top: bar_y,
                        right: bar_x + (bar_w * frac).max(3.0),
                        bottom: bar_y + 3.0,
                    },
                    1.5,
                    color_with_alpha(white, 0.85),
                );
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
        s: f32,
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

        // Live percentage pill readout while dragging/scrolling this slider
        if let Some((at, false, idx, pct)) = self.slider_hud {
            if idx == tile_idx && at.elapsed() < Duration::from_millis(1200) {
                let hud_r = D2D_RECT_F {
                    left: (tw - 52.0) * 0.5,
                    top: 38.0,
                    right: (tw + 52.0) * 0.5,
                    bottom: 60.0,
                };
                d2d.fill_rounded_rect(hud_r, 11.0, color_with_alpha(parse_color(Some("#CC1C1C1E"), "#1C1C1E"), alpha));
                d2d.draw_text(
                    &format!("{pct}%"),
                    false,
                    12.0,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                    false,
                    hud_r,
                    white,
                );
            }
        }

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

            // Show top `…` badge ONLY when hovering this slider so resting capsules match C# 100%!
            if self.sheet.is_none() && point_in_rect(self.mouse, tile_screen) {
                let badge = D2D_RECT_F {
                    left: (tw - 28.0) * 0.5,
                    top: 10.0,
                    right: (tw + 28.0) * 0.5,
                    bottom: 30.0,
                };
                d2d.fill_rounded_rect(badge, 10.0, color_with_alpha(parse_color(Some("#A03A3A3C"), "#3A3A3C"), alpha));
                d2d.draw_rounded_border(badge, 10.0, 1.0, None, alpha);
                d2d.draw_icon("\u{E712}", 10.0, badge, white);
                let sr = D2D_RECT_F {
                    left: tile_screen.left + badge.left * s,
                    top: tile_screen.top + badge.top * s,
                    right: tile_screen.left + badge.right * s,
                    bottom: tile_screen.top + badge.bottom * s,
                };
                self.hits.push(HitItem {
                    rect: sr,
                    action: if is_brightness {
                        HitAction::BrightnessMore
                    } else {
                        HitAction::VolumeMore
                    },
                    tooltip: Some(if is_brightness {
                        "All displays brightness".to_string()
                    } else {
                        "Volume mixer & outputs".to_string()
                    }),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(if is_brightness { 2302 } else { 2303 }),
                });
            }
        }
    }

    fn draw_clock(&self, d2d: &D2dRenderer, tw: f32, th: f32, tile_h: i32, white: D2D1_COLOR_F, dim: D2D1_COLOR_F) {
        let now = Local::now();
        let time_str = local_short_time(&now);
        let date_str = now.format("%A, %-d %B").to_string();
        let font_sz = if tile_h == 1 { 34.0 } else { 50.0 };
        if tile_h > 1 {
            let total_h = 76.0;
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
                D2D_RECT_F { left: 4.0, top, right: tw - 4.0, bottom: top + 58.0 },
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
                D2D_RECT_F { left: 8.0, top: top + 55.0, right: tw - 8.0, bottom: top + 76.0 },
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
                // Set brush color immediately before FillEllipse so prior draw_text calls don't overwrite it!
                if let Some(b) = d2d.solid(color_with_alpha(parse_color(Some("#FF453A"), "#FF453A"), alpha)) {
                    let ell = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: (cell.left + cell.right) * 0.5,
                            y: (cell.top + cell.bottom) * 0.5,
                        },
                        radiusX: 9.0,
                        radiusY: 9.0,
                    };
                    unsafe {
                        d2d.dc.FillEllipse(&ell, &b);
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
        &mut self,
        d2d: &D2dRenderer,
        tw: f32,
        th: f32,
        tile_screen: D2D_RECT_F,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let wide = tw > 260.0;
        let left_w = if wide { (tw - 60.0) * 0.5 } else { tw - 40.0 };
        let rows = [
            ("CPU", "#30D158", self.cpu_val),
            ("Memory", "#0A84FF", self.ram_val),
            ("Disk", "#FF9F0A", self.disk_val),
        ];
        let row_h = 41.0;
        let start_y = (th - row_h * 3.0) * 0.5;
        let mut y = start_y;
        for (name, hex, val) in rows {
            let head = D2D_RECT_F { left: 20.0, top: y, right: 20.0 + left_w, bottom: y + 17.0 };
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
            let track = D2D_RECT_F { left: 20.0, top: y + 22.0, right: 20.0 + left_w, bottom: y + 29.0 };
            d2d.fill_rounded_rect(track, 3.5, glass);
            let fw = (val as f32 * left_w).max(7.0).min(left_w);
            let fill = D2D_RECT_F { left: 20.0, top: y + 22.0, right: 20.0 + fw, bottom: y + 29.0 };
            d2d.fill_rounded_rect(fill, 3.5, color_with_alpha(parse_color(Some(hex), hex), alpha));
            y += row_h;
        }

        // 4x2 wide column: GPU (+ temp), VRAM, and Network up/down speeds!
        if wide {
            let rx = 20.0 + left_w + 20.0;
            let mut ry = start_y;

            // Row 1: GPU usage + temperature
            let gpu_pct = self.gpu_stats.util_pct.unwrap_or(0) as f32 / 100.0;
            let gpu_right = match (self.gpu_stats.util_pct, self.gpu_stats.temp_c) {
                (Some(u), Some(t)) => format!("{u}% \u{2022} {t}\u{00B0}C"),
                (Some(u), None) => format!("{u}%"),
                (None, Some(t)) => format!("{t}\u{00B0}C"),
                (None, None) => "N/A".to_string(),
            };
            let head1 = D2D_RECT_F { left: rx, top: ry, right: rx + left_w, bottom: ry + 16.0 };
            d2d.draw_text("GPU", false, 13.0, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, head1, white);
            d2d.draw_text(&gpu_right, false, 12.5, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, head1, dim);
            let tr1 = D2D_RECT_F { left: rx, top: ry + 21.0, right: rx + left_w, bottom: ry + 28.0 };
            d2d.fill_rounded_rect(tr1, 3.5, glass);
            let fw1 = (gpu_pct * left_w).max(7.0).min(left_w);
            d2d.fill_rounded_rect(
                D2D_RECT_F { left: rx, top: ry + 21.0, right: rx + fw1, bottom: ry + 28.0 },
                3.5,
                color_with_alpha(parse_color(Some("#BF5AF2"), "#BF5AF2"), alpha),
            );
            ry += row_h;

            // Row 2: VRAM
            let vram_frac = if self.gpu_stats.vram_total_mb > 0 {
                (self.gpu_stats.vram_used_mb as f32 / self.gpu_stats.vram_total_mb as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let vram_txt = if self.gpu_stats.vram_total_mb > 0 {
                format!(
                    "{:.1}/{:.0} GB",
                    self.gpu_stats.vram_used_mb as f64 / 1024.0,
                    self.gpu_stats.vram_total_mb as f64 / 1024.0
                )
            } else {
                "N/A".to_string()
            };
            let head2 = D2D_RECT_F { left: rx, top: ry, right: rx + left_w, bottom: ry + 16.0 };
            d2d.draw_text("VRAM", false, 13.0, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, head2, white);
            d2d.draw_text(&vram_txt, false, 12.5, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, head2, dim);
            let tr2 = D2D_RECT_F { left: rx, top: ry + 21.0, right: rx + left_w, bottom: ry + 28.0 };
            d2d.fill_rounded_rect(tr2, 3.5, glass);
            let fw2 = (vram_frac * left_w).max(7.0).min(left_w);
            d2d.fill_rounded_rect(
                D2D_RECT_F { left: rx, top: ry + 21.0, right: rx + fw2, bottom: ry + 28.0 },
                3.5,
                color_with_alpha(parse_color(Some("#64D2FF"), "#64D2FF"), alpha),
            );
            ry += row_h;

            // Row 3: Network Down / Up
            let head3 = D2D_RECT_F { left: rx, top: ry, right: rx + left_w, bottom: ry + 16.0 };
            d2d.draw_text("Network", false, 13.0, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, head3, white);
            let net_txt = format!(
                "\u{2193} {}   \u{2191} {}",
                NetSpeed::format_rate(self.net_speed.0),
                NetSpeed::format_rate(self.net_speed.1)
            );
            d2d.draw_text(
                &net_txt,
                false,
                12.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                true,
                D2D_RECT_F { left: rx, top: ry + 17.0, right: rx + left_w, bottom: ry + 34.0 },
                color_with_alpha(parse_color(Some("#30D158"), "#30D158"), alpha),
            );
        }

        if !self.editing {
            self.hits.push(HitItem {
                rect: tile_screen,
                action: HitAction::SystemOpenTaskMgr,
                tooltip: Some("Open Task Manager".to_string()),
                cursor_hand: true,
                cursor_move: false,
                press_key: None,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pomodoro(
        &mut self,
        d2d: &mut D2dRenderer,
        tw: f32,
        th: f32,
        tile_w: i32,
        tile_screen: D2D_RECT_F,
        s: f32,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let rem = self.pomo_remaining_now();
        let dur = self.pomo_duration_secs.max(1);
        let frac = (rem as f32 / dur as f32).clamp(0.0, 1.0);
        let mins = rem / 60;
        let secs = rem % 60;
        let ring_col = if self.pomo_running {
            color_with_alpha(parse_color(Some("#FF9F0A"), "#FF9F0A"), alpha)
        } else {
            color_with_alpha(parse_color(Some("#64D2FF"), "#64D2FF"), alpha)
        };

        if tile_w == 1 {
            // Compact 1x1 Pomodoro ring + countdown
            d2d.draw_progress_ring(tw * 0.5, th * 0.5, 31.0, 4.5, frac, glass, ring_col);
            let txt = if self.pomo_running || rem < dur {
                format!("{mins:02}:{secs:02}")
            } else {
                format!("{mins}m")
            };
            d2d.draw_text(
                &txt,
                true,
                16.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                D2D_RECT_F { left: 4.0, top: 0.0, right: tw - 4.0, bottom: th },
                white,
            );
            if !self.editing {
                self.hits.push(HitItem {
                    rect: tile_screen,
                    action: HitAction::PomodoroToggle,
                    tooltip: Some(if self.pomo_running { "Pause timer" } else { "Start timer" }.to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2400),
                });
            }
            return;
        }

        // 2x2 Pomodoro widget: ring + countdown + presets (5m / 15m / 25m) + Play/Pause & Reset
        let ring_cx = tw * 0.5;
        let ring_cy = 62.0;
        d2d.draw_progress_ring(ring_cx, ring_cy, 44.0, 5.5, frac, glass, ring_col);
        let time_str = format!("{mins:02}:{secs:02}");
        d2d.draw_text(
            &time_str,
            true,
            23.0,
            W_MEDIUM,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            D2D_RECT_F { left: 16.0, top: ring_cy - 18.0, right: tw - 16.0, bottom: ring_cy + 14.0 },
            white,
        );
        d2d.draw_text(
            if self.pomo_running { "Running" } else { "Focus" },
            false,
            10.5,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            D2D_RECT_F { left: 16.0, top: ring_cy + 11.0, right: tw - 16.0, bottom: ring_cy + 26.0 },
            dim,
        );

        // Preset pills: 5m, 15m, 25m
        let presets: &[(u64, &str)] = &[(5 * 60, "5m"), (15 * 60, "15m"), (25 * 60, "25m")];
        let pw = 44.0;
        let gap = 6.0;
        let start_x = (tw - (pw * 3.0 + gap * 2.0)) * 0.5;
        let py = 114.0;
        for (i, &(psec, plbl)) in presets.iter().enumerate() {
            let pr = D2D_RECT_F {
                left: start_x + i as f32 * (pw + gap),
                top: py,
                right: start_x + i as f32 * (pw + gap) + pw,
                bottom: py + 24.0,
            };
            let active = self.pomo_duration_secs == psec;
            d2d.fill_rounded_rect(pr, 12.0, if active { ring_col } else { glass });
            d2d.draw_text(
                plbl,
                false,
                11.0,
                W_SEMIBOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                pr,
                white,
            );
            if !self.editing {
                self.hits.push(HitItem {
                    rect: D2D_RECT_F {
                        left: tile_screen.left + pr.left * s,
                        top: tile_screen.top + pr.top * s,
                        right: tile_screen.left + pr.right * s,
                        bottom: tile_screen.top + pr.bottom * s,
                    },
                    action: HitAction::PomodoroPreset(psec),
                    tooltip: None,
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2410 + i as u64),
                });
            }
        }

        // Play/Pause + Reset buttons along bottom
        let by = 144.0;
        let play_r = D2D_RECT_F { left: 22.0, top: by, right: tw - 66.0, bottom: by + 28.0 };
        let reset_r = D2D_RECT_F { left: tw - 60.0, top: by, right: tw - 22.0, bottom: by + 28.0 };
        d2d.fill_rounded_rect(play_r, 14.0, ring_col);
        d2d.draw_text(
            if self.pomo_running { "Pause" } else { "Start" },
            false,
            12.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            play_r,
            white,
        );
        d2d.fill_rounded_rect(reset_r, 14.0, glass);
        d2d.draw_icon("\u{E72C}", 13.0, reset_r, white);
        if !self.editing {
            self.hits.push(HitItem {
                rect: D2D_RECT_F {
                    left: tile_screen.left + play_r.left * s,
                    top: tile_screen.top + play_r.top * s,
                    right: tile_screen.left + play_r.right * s,
                    bottom: tile_screen.top + play_r.bottom * s,
                },
                action: HitAction::PomodoroToggle,
                tooltip: None,
                cursor_hand: true,
                cursor_move: false,
                press_key: Some(2401),
            });
            self.hits.push(HitItem {
                rect: D2D_RECT_F {
                    left: tile_screen.left + reset_r.left * s,
                    top: tile_screen.top + reset_r.top * s,
                    right: tile_screen.left + reset_r.right * s,
                    bottom: tile_screen.top + reset_r.bottom * s,
                },
                action: HitAction::PomodoroReset,
                tooltip: Some("Reset timer".to_string()),
                cursor_hand: true,
                cursor_move: false,
                press_key: Some(2402),
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_clipboard(
        &mut self,
        d2d: &mut D2dRenderer,
        tw: f32,
        th: f32,
        tile_w: i32,
        tile_h: i32,
        tile_screen: D2D_RECT_F,
        s: f32,
        alpha: f32,
        white: D2D1_COLOR_F,
        dim: D2D1_COLOR_F,
        glass: D2D1_COLOR_F,
    ) {
        let just_cleared = self
            .clipboard_cleared_at
            .map(|t| t.elapsed() < Duration::from_secs(2))
            .unwrap_or(false);
        let accent = if just_cleared {
            color_with_alpha(parse_color(Some("#30D158"), "#30D158"), alpha)
        } else {
            color_with_alpha(parse_color(Some("#64D2FF"), "#64D2FF"), alpha)
        };

        if tile_h == 1 {
            // 1x1 or 2x1 compact Clipboard clear button + `…` badge for Win+V history
            let glyph = if just_cleared { "\u{E73E}" } else { "\u{E77F}" };
            if tile_w == 1 {
                d2d.draw_icon(glyph, 28.0, D2D_RECT_F { left: 0.0, top: 0.0, right: tw, bottom: th }, accent);
            } else {
                d2d.draw_icon(glyph, 26.0, D2D_RECT_F { left: 0.0, top: 0.0, right: ui_const::CELL, bottom: th }, accent);
                d2d.draw_text(
                    if just_cleared { "Cleared" } else { "Clear clip" },
                    false,
                    14.0,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                    true,
                    D2D_RECT_F { left: ui_const::CELL, top: 0.0, right: tw - 26.0, bottom: th },
                    white,
                );
            }
            if !self.editing {
                self.hits.push(HitItem {
                    rect: tile_screen,
                    action: HitAction::ClipboardClear,
                    tooltip: Some("Clear clipboard".to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2450),
                });
                let badge = D2D_RECT_F { left: tw - 24.0, top: th - 24.0, right: tw, bottom: th };
                d2d.fill_rounded_rect(badge, 12.0, color_with_alpha(parse_color(Some("#E6636366"), "#636366"), alpha));
                d2d.draw_rounded_border(badge, 12.0, 1.0, None, alpha);
                d2d.draw_icon("\u{E712}", 11.0, badge, white);
                self.hits.push(HitItem {
                    rect: D2D_RECT_F {
                        left: tile_screen.left + badge.left * s,
                        top: tile_screen.top + badge.top * s,
                        right: tile_screen.left + badge.right * s,
                        bottom: tile_screen.top + badge.bottom * s,
                    },
                    action: HitAction::ClipboardHistory,
                    tooltip: Some("Clipboard history (Win+V)".to_string()),
                    cursor_hand: true,
                    cursor_move: false,
                    press_key: Some(2451),
                });
            }
            return;
        }

        // 2x2 Clipboard tile: Header + latest snippet + Clear & Win+V buttons
        d2d.draw_icon("\u{E77F}", 18.0, D2D_RECT_F { left: 18.0, top: 18.0, right: 40.0, bottom: 40.0 }, accent);
        d2d.draw_text(
            "Clipboard",
            false,
            13.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            true,
            D2D_RECT_F { left: 44.0, top: 18.0, right: tw - 18.0, bottom: 40.0 },
            white,
        );
        let snippet = if just_cleared {
            "Clipboard cleared.".to_string()
        } else {
            match &self.clipboard_preview {
                ClipboardPreview::Empty => "Clipboard is empty.".to_string(),
                ClipboardPreview::Text(t) => t.clone(),
                ClipboardPreview::Image => "Image copied to clipboard.".to_string(),
                ClipboardPreview::Files => "Files copied to clipboard.".to_string(),
            }
        };
        d2d.draw_text(
            &snippet,
            false,
            12.0,
            W_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
            true,
            D2D_RECT_F { left: 18.0, top: 48.0, right: tw - 18.0, bottom: th - 54.0 },
            dim,
        );

        let by = th - 46.0;
        let clear_r = D2D_RECT_F { left: 18.0, top: by, right: tw * 0.5 - 4.0, bottom: by + 30.0 };
        let hist_r = D2D_RECT_F { left: tw * 0.5 + 4.0, top: by, right: tw - 18.0, bottom: by + 30.0 };
        d2d.fill_rounded_rect(clear_r, 15.0, if just_cleared { accent } else { glass });
        d2d.draw_text(
            if just_cleared { "Cleared" } else { "Clear" },
            false,
            12.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            clear_r,
            white,
        );
        d2d.fill_rounded_rect(hist_r, 15.0, color_with_alpha(parse_color(Some("#0A84FF"), "#0A84FF"), alpha));
        d2d.draw_text(
            "History",
            false,
            12.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
            false,
            hist_r,
            white,
        );
        if !self.editing {
            self.hits.push(HitItem {
                rect: D2D_RECT_F {
                    left: tile_screen.left + clear_r.left * s,
                    top: tile_screen.top + clear_r.top * s,
                    right: tile_screen.left + clear_r.right * s,
                    bottom: tile_screen.top + clear_r.bottom * s,
                },
                action: HitAction::ClipboardClear,
                tooltip: Some("Clear clipboard".to_string()),
                cursor_hand: true,
                cursor_move: false,
                press_key: Some(2452),
            });
            self.hits.push(HitItem {
                rect: D2D_RECT_F {
                    left: tile_screen.left + hist_r.left * s,
                    top: tile_screen.top + hist_r.top * s,
                    right: tile_screen.left + hist_r.right * s,
                    bottom: tile_screen.top + hist_r.bottom * s,
                },
                action: HitAction::ClipboardHistory,
                tooltip: Some("Open Windows clipboard history (Win+V)".to_string()),
                cursor_hand: true,
                cursor_move: false,
                press_key: Some(2453),
            });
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

            // Live percentage pill readout while dragging/scrolling this mixer strip
            if let Some((at, true, hidx, pct)) = self.slider_hud {
                if hidx == i && at.elapsed() < Duration::from_millis(1200) {
                    let hud_r = D2D_RECT_F {
                        left: (sr.left + sr.right - 52.0 * s) * 0.5,
                        top: sr.top + 14.0 * s,
                        right: (sr.left + sr.right + 52.0 * s) * 0.5,
                        bottom: sr.top + 36.0 * s,
                    };
                    d2d.fill_rounded_rect(hud_r, 11.0 * s, color_with_alpha(parse_color(Some("#CC1C1C1E"), "#1C1C1E"), alpha));
                    d2d.draw_text(
                        &format!("{pct}%"),
                        false,
                        12.0 * s,
                        W_SEMIBOLD,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                        false,
                        false,
                        hud_r,
                        white,
                    );
                }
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

        // Inputs (Mic) & Done pills at bottom of Mixer
        let strip_rows = (self.mixer_strips.len().max(1) + STRIPS_PER_ROW - 1) / STRIPS_PER_ROW;
        let done_y = top_y + (title_h + chips_h + strip_rows as f32 * strip_h + 14.0) * s;
        let total_btn_w = (150.0 + 12.0 + 130.0) * s;
        let start_bx = (self.screen_w - total_btn_w) * 0.5;
        let inputs_r = D2D_RECT_F {
            left: start_bx,
            top: done_y,
            right: start_bx + 150.0 * s,
            bottom: done_y + 42.0 * s,
        };
        let done_r = D2D_RECT_F {
            left: inputs_r.right + 12.0 * s,
            top: done_y,
            right: inputs_r.right + (12.0 + 130.0) * s,
            bottom: done_y + 42.0 * s,
        };
        d2d.fill_rounded_rect(inputs_r, 21.0 * s, if point_in_rect(self.mouse, inputs_r) { glass_hover } else { glass });
        d2d.draw_rounded_border(inputs_r, 21.0 * s, 1.0 * s, None, alpha);
        d2d.draw_text("Mic / Inputs", false, 14.0 * s, W_SEMIBOLD, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false, false, inputs_r, white);
        self.hits.push(HitItem {
            rect: inputs_r,
            action: HitAction::MixerOpenInputs,
            tooltip: Some("Switch microphone & input gain".to_string()),
            cursor_hand: true,
            cursor_move: false,
            press_key: None,
        });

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

    fn queue_dialog(&mut self, dlg: PendingDialog) {
        self.pending_dialog = Some(dlg);
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_APP_DIALOG, WPARAM(0), LPARAM(0));
        }
    }

    fn on_capture_changed(&mut self) {
        let mut changed = false;
        if self.dragging_tile.take().is_some() {
            changed = true;
        }
        if self.dragging_slider.take().is_some() {
            changed = true;
        }
        if self.drag_sheet_text {
            self.drag_sheet_text = false;
            changed = true;
        }
        if self.drag_sheet_slider.take().is_some() {
            changed = true;
        }
        self.mouse_down_action = None;
        if let Some(pk) = self.mouse_down_press_key.take() {
            let cur = self.press_anims.get(&pk).map(|a| a.value()).unwrap_or(1.0);
            self.press_anims.insert(pk, ScalarAnim::new(cur, 1.0, 140, 0.4));
            changed = true;
        }
        if let Some(ref mut sheet) = self.sheet {
            sheet.mouse_down_action = None;
            sheet.mouse_down_outside = false;
        }
        if changed {
            self.mark_dirty();
        }
    }

    fn on_mouse_move(&mut self, pt: (f32, f32)) {
        self.mouse = pt;

        // Active tile drag
        if let Some((idx, start_board, _)) = self.dragging_tile {
            let (left, top, _, _) = self.board_origin_dip();
            let s = self.zoom;
            let cur_board = ((pt.0 - left) / s, (pt.1 - top) / s);
            self.dragging_tile = Some((idx, start_board, (cur_board.0 - start_board.0, cur_board.1 - start_board.1)));
            self.mark_dirty();
            return;
        }

        // Active slider drag
        if let Some((is_mixer, idx, rect)) = self.dragging_slider {
            self.apply_slider_y(is_mixer, idx, rect, pt.1);
            return;
        }

        // Active horizontal slider drag inside Displays or AudioInput sheet
        if let Some(drag) = self.drag_sheet_slider {
            self.apply_sheet_slider_x(drag, pt.0);
            return;
        }

        // Active text selection drag in sheet editor
        if self.drag_sheet_text {
            let mut moved = false;
            if let (Some(ref mut sheet), Some(ref d2d)) = (&mut self.sheet, &self.d2d) {
                if let SheetKind::Editor(ref mut ed) = sheet.kind {
                    if let Some(tb) = ed.active_box_mut() {
                        let next = tb.hit_test_x(d2d, pt.0);
                        if next != tb.caret {
                            tb.caret = next;
                            moved = true;
                        }
                    }
                }
            }
            if moved {
                self.mark_dirty();
            }
            return;
        }

        // Hover tooltip, cursor & hit index (only mark dirty when hover state actually changes or tooltip moves!)
        let mut tip = None;
        let mut cursor = 0u8;
        let mut hit_idx = None;
        if let Some(ref sheet) = self.sheet {
            if let Some((idx, h)) = sheet
                .hits
                .iter()
                .enumerate()
                .rev()
                .find(|(_, h)| point_in_rect(pt, h.rect))
            {
                tip = h.tooltip.clone();
                cursor = 1;
                hit_idx = Some(idx);
            }
        } else if let Some((idx, h)) = self
            .hits
            .iter()
            .enumerate()
            .rev()
            .find(|(_, h)| point_in_rect(pt, h.rect))
        {
            tip = h.tooltip.clone();
            cursor = if h.cursor_move {
                2
            } else if h.cursor_hand {
                1
            } else {
                0
            };
            hit_idx = Some(idx);
        }
        let had_tip = self.hovered_tooltip.is_some();
        let has_tip = tip.is_some();
        let hover_changed =
            tip != self.hovered_tooltip || cursor != self.hovered_cursor || hit_idx != self.hovered_hit_idx;
        if hover_changed {
            self.hovered_tooltip = tip;
            self.hovered_cursor = cursor;
            self.hovered_hit_idx = hit_idx;
            self.mark_dirty();
        } else if had_tip || has_tip {
            // Tooltip follows the cursor position.
            self.mark_dirty();
        }
    }

    fn apply_sheet_slider_x(&mut self, drag: SheetSliderDrag, x: f32) {
        match drag {
            SheetSliderDrag::Display(mi, rect) => {
                let w = (rect.right - rect.left).max(1.0);
                let level = ((x - rect.left) / w).clamp(0.0, 1.0) as f64;
                let mut targets: Vec<(i32, i32)> = Vec::new();
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Displays(ref mut disp) = sheet.kind {
                        if disp.sync_all {
                            for m in &mut disp.monitors {
                                if m.brightness.is_some() {
                                    m.brightness = Some(level);
                                    targets.push(m.midpoint);
                                }
                            }
                        } else if let Some(m) = disp.monitors.get_mut(mi) {
                            if m.brightness.is_some() {
                                m.brightness = Some(level);
                                targets.push(m.midpoint);
                            }
                        }
                    }
                }
                for pt in targets {
                    Brightness::set(pt.0, pt.1, level);
                    if pt == self.monitor_point {
                        self.brightness_touched = true;
                        self.brightness_level = level;
                    }
                }
                self.mark_dirty();
            }
            SheetSliderDrag::AudioInputGain(rect) => {
                let w = (rect.right - rect.left).max(1.0);
                let level = ((x - rect.left) / w).clamp(0.0, 1.0) as f64;
                Audio::set_mic_volume(level);
                if level > 0.0 {
                    self.mic_muted = false;
                }
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::AudioInput(ref mut ai) = sheet.kind {
                        ai.gain = level;
                        if level > 0.0 {
                            ai.muted = false;
                        }
                    }
                }
                self.mark_dirty();
            }
        }
    }

    fn on_lbutton_down(&mut self, pt: (f32, f32)) {
        self.mouse = pt;
        self.kbd_focus_tile = None;
        // Modal sheet intercepts all clicks
        if self.sheet.is_some() {
            let mut focused_editor = false;
            let mut start_text_drag = false;
            let mut start_sheet_slider = None;
            if let Some(ref mut sheet) = self.sheet {
                let in_card = point_in_rect(pt, sheet.card_rect);
                sheet.mouse_down_outside = !in_card;
                sheet.mouse_down_action = None;
                if !in_card {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.focus_field(None);
                    }
                    self.sync_caret_timer(false);
                    self.mark_dirty();
                    return;
                }
                let hit = sheet
                    .hits
                    .iter()
                    .rev()
                    .find(|h| point_in_rect(pt, h.rect))
                    .map(|h| h.action.clone());
                sheet.mouse_down_action = hit.clone();
                match hit {
                    Some(SheetClickAction::EditorFocusField(fi)) => {
                        if let (SheetKind::Editor(ref mut ed), Some(ref d2d)) = (&mut sheet.kind, &self.d2d) {
                            ed.focus_field(Some(fi));
                            focused_editor = true;
                            if let Some(tb) = ed.active_box_mut() {
                                let pos = tb.hit_test_x(d2d, pt.0);
                                tb.caret = pos;
                                tb.anchor = pos;
                                tb.blink_epoch = Instant::now();
                                start_text_drag = true;
                            }
                        }
                    }
                    Some(SheetClickAction::DisplaySlider(mi)) => {
                        if let SheetKind::Displays(ref disp) = sheet.kind {
                            if let Some(&r) = disp.slider_rects.get(mi) {
                                start_sheet_slider = Some(SheetSliderDrag::Display(mi, r));
                            }
                        }
                    }
                    Some(SheetClickAction::AudioInputGainSlider) => {
                        if let SheetKind::AudioInput(ref ai) = sheet.kind {
                            start_sheet_slider = Some(SheetSliderDrag::AudioInputGain(ai.gain_rect));
                        }
                    }
                    _ => {
                        if let SheetKind::Editor(ref mut ed) = sheet.kind {
                            ed.focus_field(None);
                        }
                    }
                }
            }
            if let Some(drag) = start_sheet_slider {
                self.drag_sheet_slider = Some(drag);
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.apply_sheet_slider_x(drag, pt.0);
                return;
            }
            if start_text_drag {
                self.drag_sheet_text = true;
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            self.sync_caret_timer(focused_editor);
            self.mark_dirty();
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
            self.mark_dirty();
        }

        match action {
            HitAction::EditDrag(idx) => {
                let (left, top, _, _) = self.board_origin_dip();
                let s = self.zoom;
                let start_board = ((pt.0 - left) / s, (pt.1 - top) / s);
                self.dragging_tile = Some((idx, start_board, (0.0, 0.0)));
                unsafe { SetCapture(self.hwnd); }
                self.mark_dirty();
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
        if self.drag_sheet_text {
            self.drag_sheet_text = false;
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(ref mut sheet) = self.sheet {
                sheet.mouse_down_action = None;
                sheet.mouse_down_outside = false;
            }
            self.mark_dirty();
            return;
        }

        if self.drag_sheet_slider.take().is_some() {
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(ref mut sheet) = self.sheet {
                sheet.mouse_down_action = None;
                sheet.mouse_down_outside = false;
            }
            self.mark_dirty();
            return;
        }

        if let Some(pk) = self.mouse_down_press_key.take() {
            let cur = self.press_anims.get(&pk).map(|a| a.value()).unwrap_or(1.0);
            self.press_anims.insert(pk, ScalarAnim::new(cur, 1.0, 140, 0.4));
            self.mark_dirty();
        }

        if let Some((idx, _, delta)) = self.dragging_tile.take() {
            unsafe { let _ = ReleaseCapture(); }
            if let Some(tile) = self.config.tiles.get(idx).cloned() {
                let step = ui_const::CELL + ui_const::GAP;
                let col = (tile.col as f32 + delta.0 / step).round() as i32;
                let row = (tile.row as f32 + delta.1 / step).round() as i32;
                if col != tile.col || row != tile.row {
                    self.push_undo();
                    if Layout::move_tile(&mut self.config.tiles, idx, col, row, tile.w, tile.h) {
                        self.config.save();
                    } else {
                        self.edit_undo.pop();
                    }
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
            self.mark_dirty();
            return;
        }

        // Modal sheet clicks: require mouse-down and mouse-up target to match!
        if self.sheet.is_some() {
            let (ready, in_card, down_outside, down_act, up_act) = {
                let sheet = self.sheet.as_mut().unwrap();
                let ready = sheet.is_ready();
                let in_card = point_in_rect(pt, sheet.card_rect);
                let down_outside = sheet.mouse_down_outside;
                let down_act = sheet.mouse_down_action.take();
                sheet.mouse_down_outside = false;
                let up_act = if in_card {
                    sheet
                        .hits
                        .iter()
                        .rev()
                        .find(|h| point_in_rect(pt, h.rect))
                        .map(|h| h.action.clone())
                } else {
                    None
                };
                (ready, in_card, down_outside, down_act, up_act)
            };
            if !in_card {
                if ready && down_outside {
                    self.close_sheet();
                }
                return;
            }
            if let (Some(d), Some(u)) = (down_act, up_act) {
                if d == u {
                    self.handle_sheet_action(u, ready);
                }
            }
            return;
        }

        let down = self.mouse_down_action.take();
        let up = self.hit_test_board(pt).map(|h| h.action.clone());
        if let (Some(d), Some(u)) = (down, up) {
            if d.same_target(&u) {
                self.handle_board_action(u);
            }
        }
    }

    fn on_mbutton_up(&mut self, pt: (f32, f32)) {
        if self.sheet.is_some() || self.editing {
            return;
        }
        let Some(hit) = self.hit_test_board(pt).map(|h| h.action.clone()) else {
            return;
        };
        match hit {
            HitAction::Slider { is_brightness: false, .. } => {
                // Middle-click on Volume slider toggles mute/unmute
                Audio::toggle_mute(0);
                self.refresh_sync_tiles();
            }
            HitAction::Slider { is_brightness: true, .. } => {
                // Middle-click on Brightness slider opens multi-monitor brightness sheet
                self.open_displays();
            }
            HitAction::MixerSlider { strip_idx, .. } => {
                self.handle_board_action(HitAction::MixerMute(strip_idx));
            }
            _ => {}
        }
    }

    fn on_rbutton_up(&mut self, pt: (f32, f32)) {
        if let Some(ref sheet) = self.sheet {
            if sheet.is_ready() && !point_in_rect(pt, sheet.card_rect) {
                self.close_sheet();
            }
            return;
        }
        if self.mixer_open {
            return;
        }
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
                    self.mark_dirty();
                    return;
                }
            }
            let view_h = sheet.viewport_rect.bottom - sheet.viewport_rect.top;
            let max_s = (sheet.content_h - view_h).max(0.0);
            sheet.scroll_y = (sheet.scroll_y - sign * 48.0).clamp(0.0, max_s);
            self.mark_dirty();
            return;
        }

        if self.editing {
            return;
        }
        let Some(hit) = self.hit_test_board(pt).map(|h| h.action.clone()) else {
            return;
        };
        match hit {
            HitAction::Slider { tile_idx, is_brightness, .. } => {
                if is_brightness {
                    if self.brightness_available && (self.brightness_known || self.brightness_touched) {
                        self.brightness_touched = true;
                        self.brightness_level = (self.brightness_level + sign as f64 * 0.04).clamp(0.0, 1.0);
                        Brightness::set(self.monitor_point.0, self.monitor_point.1, self.brightness_level);
                        self.slider_hud = Some((
                            Instant::now(),
                            false,
                            tile_idx,
                            (self.brightness_level * 100.0).round() as i32,
                        ));
                        self.mark_dirty();
                    }
                } else if let Some(v) = self.vol_level {
                    let base = if self.vol_muted { 0.0 } else { v };
                    let next = (base + sign as f64 * 0.04).clamp(0.0, 1.0);
                    Audio::set_volume(next);
                    self.vol_level = Some(next);
                    if next > 0.0 {
                        self.vol_muted = false;
                    }
                    self.slider_hud = Some((
                        Instant::now(),
                        false,
                        tile_idx,
                        (next * 100.0).round() as i32,
                    ));
                    self.mark_dirty();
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
                    self.slider_hud = Some((
                        Instant::now(),
                        true,
                        strip_idx,
                        (next * 100.0).round() as i32,
                    ));
                    self.mark_dirty();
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
            self.slider_hud = Some((Instant::now(), true, idx, (level * 100.0).round() as i32));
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
                self.slider_hud = Some((Instant::now(), false, idx, (level * 100.0).round() as i32));
            } else {
                if self.vol_level.is_none() {
                    return;
                }
                Audio::set_volume(level);
                self.vol_level = Some(level);
                if level > 0.0 {
                    self.vol_muted = false;
                }
                self.slider_hud = Some((Instant::now(), false, idx, (level * 100.0).round() as i32));
            }
        }
        self.mark_dirty();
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
                                Shell::open_custom(
                                    target,
                                    tile.args.as_deref(),
                                    tile.work_dir.as_deref(),
                                    tile.admin.unwrap_or(false),
                                    tile.hidden.unwrap_or(false),
                                );
                            }
                        }
                    }
                    "mixer" => self.open_mixer(),
                    "mic_input" => self.open_audio_input(),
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
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(None, turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios { epoch, snap });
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
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(Some(RadioKind::WiFi), turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios { epoch, snap });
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
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(Some(RadioKind::Bluetooth), turn_on);
                    let snap = Radios::snapshot_sync();
                    let _ = tx.send(BgEvent::Radios { epoch, snap });
                    post_bg(hwnd_raw);
                });
            }
            HitAction::ConnectivityWifiMore => self.open_network(),
            HitAction::ConnectivityBluetoothMore => self.open_bluetooth(),
            HitAction::ConnectivityNetwork => self.open_network(),
            HitAction::MediaFocusApp => {
                let app_id = self.media.source_app_id.clone();
                if !app_id.is_empty() {
                    self.dismiss();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(80));
                        Media::focus_app(&app_id);
                    });
                }
            }
            HitAction::MediaNextSource => {
                if self.media.sessions.len() > 1 {
                    let cur = self
                        .media
                        .sessions
                        .iter()
                        .position(|(id, _)| id == &self.media.source_app_id)
                        .unwrap_or(0);
                    let next = (cur + 1) % self.media.sessions.len();
                    self.preferred_media_app = Some(self.media.sessions[next].0.clone());
                    self.media_art_key.clear();
                    self.media_in_flight = false;
                    self.poll_async_tiles(false);
                }
            }
            HitAction::VolumeMore => self.open_mixer(),
            HitAction::BrightnessMore => self.open_displays(),
            HitAction::MicMore => self.open_audio_input(),
            HitAction::SystemOpenTaskMgr => {
                self.dismiss();
                Shell::open("taskmgr.exe", None);
            }
            HitAction::PomodoroToggle => self.pomo_toggle(),
            HitAction::PomodoroReset => self.pomo_reset(),
            HitAction::PomodoroPreset(secs) => self.pomo_set_preset(secs),
            HitAction::ClipboardClear => {
                if ClipboardTools::clear(self.hwnd) {
                    self.clipboard_preview = ClipboardPreview::Empty;
                    self.clipboard_cleared_at = Some(Instant::now());
                    self.mark_dirty();
                }
            }
            HitAction::ClipboardHistory => {
                self.dismiss();
                ClipboardTools::open_history();
            }
            HitAction::MediaKey(vk) => {
                Media::key(vk);
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                let key = self.media_art_key.clone();
                let pref = self.preferred_media_app.clone();
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(350));
                    let snap = Media::snapshot_sync(&key, pref.as_deref());
                    let _ = tx.send(BgEvent::Media { epoch, snap });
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
                    self.push_undo();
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
                        self.push_undo();
                        if Layout::move_tile(&mut self.config.tiles, idx, tile.col, tile.row, next.0, next.1) {
                            self.config.save();
                        } else {
                            self.edit_undo.pop();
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
            HitAction::ToolbarBlurDown => self.adjust_blur(-0.2),
            HitAction::ToolbarBlurUp => self.adjust_blur(0.2),
            HitAction::ToolbarImport => self.queue_dialog(PendingDialog::ImportLayout),
            HitAction::ToolbarExport => self.queue_dialog(PendingDialog::ExportLayout),
            HitAction::ToolbarDone => self.set_editing(false),
            HitAction::MixerOutputChip(id, is_def) => {
                if !is_def {
                    Audio::set_output(&id);
                    let outputs = Audio::outputs();
                    let apps = Audio::apps_for_outputs(&outputs);
                    self.rebuild_mixer(outputs, apps);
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
                self.mark_dirty();
            }
            HitAction::MixerRoutePick(dev_id) => {
                if let Some(ai) = self.mixer_choosing_app {
                    if let Some(app) = self.mixer_apps.get(ai) {
                        Audio::route(app, dev_id.as_deref());
                    }
                }
                let outputs = Audio::outputs();
                let apps = Audio::apps_for_outputs(&outputs);
                self.rebuild_mixer(outputs, apps);
            }
            HitAction::MixerRouteBack => {
                let outputs = Audio::outputs();
                let apps = Audio::apps_for_outputs(&outputs);
                self.rebuild_mixer(outputs, apps);
            }
            HitAction::MixerOpenInputs => self.open_audio_input(),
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
                        self.push_undo();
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
                    self.mark_dirty();
                    return;
                }
                self.push_undo();
                self.config.tiles.push(tile);
                let new_idx = self.config.tiles.len() - 1;
                self.config.save();
                self.close_sheet();
                self.rebuild();
                if def.tile_type == "custom" {
                    self.open_tile_options(new_idx);
                }
            }
            SheetClickAction::EditorBrowse => self.queue_dialog(PendingDialog::EditorBrowse),
            SheetClickAction::EditorBrowseIcon => self.queue_dialog(PendingDialog::EditorBrowseIcon),
            SheetClickAction::EditorClearIcon => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.icon_path = None;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorToggleAdmin => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.admin = !ed.admin;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorToggleHidden => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.hidden = !ed.hidden;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorTogglePages => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.pages_open = !ed.pages_open;
                        self.mark_dirty();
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
                        ed.admin = page.4;
                        ed.hidden = page.5;
                        ed.icon_path = None;
                        ed.pages_open = false;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorPickIcon(g) => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.glyph = Some(g);
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorShowAllIcons => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.show_all_icons();
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorPickColor(c) => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Editor(ref mut ed) = sheet.kind {
                        ed.color = c;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::EditorSave => {
                self.sync_caret_timer(false);
                if let Some(ActiveSheet { kind: SheetKind::Editor(ed), .. }) = self.sheet.take() {
                    self.push_undo();
                    if let Some(tile) = self.config.tiles.get_mut(ed.tile_index) {
                        tile.color = ed.color;
                        if ed.is_custom {
                            tile.label = Some(ed.label.text.trim().to_string());
                            tile.target = Some(ed.target.text.trim().trim_matches('"').to_string());
                            tile.args = Some(ed.args.text.trim().to_string());
                            let wd = ed.work_dir.text.trim().trim_matches('"').to_string();
                            tile.work_dir = if wd.is_empty() { None } else { Some(wd) };
                            tile.admin = if ed.admin { Some(true) } else { None };
                            tile.hidden = if ed.hidden { Some(true) } else { None };
                            tile.icon_path = ed.icon_path;
                            tile.glyph = ed.glyph;
                        }
                    }
                    self.custom_icon_cache.clear();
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
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    let ok = BluetoothDevices::set_sync(dev, connect);
                    let _ = tx.send(BgEvent::BluetoothSetResult { epoch, container, ok });
                    post_bg(hwnd_raw);
                });
                self.mark_dirty();
            }
            SheetClickAction::BluetoothSettings => {
                self.dismiss();
                Shell::open("ms-settings:bluetooth", None);
            }
            SheetClickAction::DisplayToggleSync => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Displays(ref mut disp) = sheet.kind {
                        disp.sync_all = !disp.sync_all;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::DisplaySlider(_) => {}
            SheetClickAction::AudioInputSelect(id) => {
                Audio::set_input(&id);
                let inputs = Audio::inputs();
                let gain = Audio::mic_volume().unwrap_or(0.5);
                let muted = Audio::muted(1).unwrap_or(false);
                self.mic_muted = muted;
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::AudioInput(ref mut ai) = sheet.kind {
                        ai.inputs = inputs;
                        ai.gain = gain;
                        ai.muted = muted;
                    }
                }
                self.mark_dirty();
            }
            SheetClickAction::AudioInputMute => {
                Audio::toggle_mute(1);
                let muted = Audio::muted(1).unwrap_or(false);
                self.mic_muted = muted;
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::AudioInput(ref mut ai) = sheet.kind {
                        ai.muted = muted;
                    }
                }
                self.mark_dirty();
            }
            SheetClickAction::AudioInputGainSlider => {}
            SheetClickAction::NetworkToggleReveal => {
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Network(ref mut net) = sheet.kind {
                        net.reveal_sensitive = !net.reveal_sensitive;
                        self.mark_dirty();
                    }
                }
            }
            SheetClickAction::NetworkCopyIp => {
                let mut ip = String::new();
                if let Some(ref mut sheet) = self.sheet {
                    if let SheetKind::Network(ref mut net) = sheet.kind {
                        ip = net.snap.ipv4.clone();
                        if !ip.is_empty() {
                            net.copied_ip_at = Some(Instant::now());
                        }
                    }
                }
                if !ip.is_empty() {
                    set_clipboard_text(self.hwnd, &ip);
                    self.mark_dirty();
                }
            }
            SheetClickAction::NetworkToggleWifi => {
                let target_on = match self.sheet.as_ref().map(|s| &s.kind) {
                    Some(SheetKind::Network(net)) => !net.wifi_on,
                    _ => return,
                };
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    Radios::set_kind_sync(Some(RadioKind::WiFi), target_on);
                    std::thread::sleep(Duration::from_millis(400));
                    let _ = tx.send(BgEvent::NetworkActionDone { epoch });
                    post_bg(hwnd_raw);
                });
            }
            SheetClickAction::NetworkConnect(w) => {
                let iface = match self.sheet.as_mut().map(|s| &mut s.kind) {
                    Some(SheetKind::Network(net)) => {
                        net.busy_ssid = Some(w.ssid.clone());
                        net.snap.wifi_iface_guid
                    }
                    _ => None,
                };
                let Some(guid) = iface else {
                    return;
                };
                let prof = if !w.profile_name.is_empty() {
                    w.profile_name
                } else {
                    w.ssid
                };
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    let _ = NetworkController::connect_profile_sync(guid, &prof);
                    std::thread::sleep(Duration::from_millis(900));
                    let _ = tx.send(BgEvent::NetworkActionDone { epoch });
                    post_bg(hwnd_raw);
                });
                self.mark_dirty();
            }
            SheetClickAction::NetworkDisconnect => {
                let iface = match self.sheet.as_mut().map(|s| &mut s.kind) {
                    Some(SheetKind::Network(net)) => {
                        net.busy_ssid = Some(net.snap.ssid.clone());
                        net.snap.wifi_iface_guid
                    }
                    _ => None,
                };
                let Some(guid) = iface else {
                    return;
                };
                let tx = self.bg_tx.clone();
                let hwnd_raw = self.hwnd.0 as isize;
                let epoch = self.opening_epoch;
                std::thread::spawn(move || {
                    let _ = NetworkController::disconnect_sync(guid);
                    std::thread::sleep(Duration::from_millis(500));
                    let _ = tx.send(BgEvent::NetworkActionDone { epoch });
                    post_bg(hwnd_raw);
                });
                self.mark_dirty();
            }
            SheetClickAction::NetworkSettings => {
                self.dismiss();
                Shell::open("ms-settings:network-status", None);
            }
        }
    }

    fn move_kbd_focus(&mut self, dx: i32, dy: i32) {
        if self.config.tiles.is_empty() {
            return;
        }
        let Some(cur_idx) = self.kbd_focus_tile else {
            self.kbd_focus_tile = Some(0);
            self.mark_dirty();
            return;
        };
        let Some(cur) = self.config.tiles.get(cur_idx) else {
            self.kbd_focus_tile = Some(0);
            self.mark_dirty();
            return;
        };
        let cx = cur.col as f32 + cur.w as f32 * 0.5;
        let cy = cur.row as f32 + cur.h as f32 * 0.5;
        let mut best: Option<(usize, f32)> = None;
        for (i, t) in self.config.tiles.iter().enumerate() {
            if i == cur_idx {
                continue;
            }
            let tx = t.col as f32 + t.w as f32 * 0.5;
            let ty = t.row as f32 + t.h as f32 * 0.5;
            let ddx = tx - cx;
            let ddy = ty - cy;
            let primary = ddx * dx as f32 + ddy * dy as f32;
            if primary <= 0.1 {
                continue;
            }
            let ortho = (ddx * dy as f32 - ddy * dx as f32).abs();
            let score = primary + ortho * 2.5;
            if best.map(|(_, s)| score < s).unwrap_or(true) {
                best = Some((i, score));
            }
        }
        if let Some((ni, _)) = best {
            self.kbd_focus_tile = Some(ni);
            self.mark_dirty();
        }
    }

    fn activate_focused_tile(&mut self, idx: usize) {
        let Some(tile) = self.config.tiles.get(idx).cloned() else {
            return;
        };
        match tile.tile_type.as_str() {
            "connectivity" => self.open_network(),
            "media" => self.handle_board_action(HitAction::MediaKey(0xB3)),
            "volume" => self.open_mixer(),
            "brightness" => self.open_displays(),
            "system" => self.handle_board_action(HitAction::SystemOpenTaskMgr),
            "pomodoro" => self.pomo_toggle(),
            "clipboard" => self.handle_board_action(HitAction::ClipboardClear),
            "clock" | "calendar" | "battery" => {}
            _ => self.handle_board_action(HitAction::TileButton(idx)),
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
        let alt = unsafe { (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0 };
        let shift = unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
        let shortcut_ctrl = ctrl && !alt; // Avoid treating AltGr as Ctrl on European keyboards.

        let hwnd = self.hwnd;
        let mut mark = false;
        let mut caret_on = None;
        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Editor(ref mut ed) = sheet.kind {
                if ed.is_custom && vk == VK_TAB.0 as u32 {
                    let next = match ed.focused_field {
                        None => Some(0),
                        Some(f) => Some(if shift { (f + 3) % 4 } else { (f + 1) % 4 }),
                    };
                    ed.focus_field(next);
                    caret_on = Some(next.is_some());
                    mark = true;
                } else if let Some(tb) = ed.active_box_mut() {
                    if tb.on_keydown(hwnd, vk, shortcut_ctrl, shift) {
                        mark = true;
                    }
                }
            }
            if let Some(on) = caret_on {
                self.sync_caret_timer(on);
            }
            if mark {
                self.mark_dirty();
            }
            return;
        }

        // Board & Mixer keyboard shortcuts (when no sheet is open)
        if shortcut_ctrl && vk == b'E' as u32 && !self.mixer_open {
            self.set_editing(!self.editing);
            return;
        }
        if shortcut_ctrl && vk == b'Z' as u32 && self.editing {
            self.undo_edit();
            return;
        }
        if self.editing || self.mixer_open {
            return;
        }
        if vk == VK_SPACE.0 as u32 {
            self.handle_board_action(HitAction::MediaKey(0xB3));
            return;
        }
        if !shortcut_ctrl && !alt && vk == b'M' as u32 {
            Audio::toggle_mute(0);
            self.refresh_sync_tiles();
            return;
        }
        // Arrow key navigation + Shift+Up/Down slider adjustment
        if shift && (vk == VK_UP.0 as u32 || vk == VK_DOWN.0 as u32) {
            if let Some(fi) = self.kbd_focus_tile {
                let step = if vk == VK_UP.0 as u32 { 0.05 } else { -0.05 };
                if let Some(tile) = self.config.tiles.get(fi) {
                    if tile.tile_type == "volume" {
                        if let Some(v) = self.vol_level {
                            let next = (if self.vol_muted { 0.0 } else { v } + step).clamp(0.0, 1.0);
                            Audio::set_volume(next);
                            self.vol_level = Some(next);
                            if next > 0.0 {
                                self.vol_muted = false;
                            }
                            self.slider_hud = Some((Instant::now(), false, fi, (next * 100.0).round() as i32));
                            self.mark_dirty();
                            return;
                        }
                    } else if tile.tile_type == "brightness" && self.brightness_available {
                        self.brightness_touched = true;
                        self.brightness_level = (self.brightness_level + step).clamp(0.0, 1.0);
                        Brightness::set(self.monitor_point.0, self.monitor_point.1, self.brightness_level);
                        self.slider_hud = Some((Instant::now(), false, fi, (self.brightness_level * 100.0).round() as i32));
                        self.mark_dirty();
                        return;
                    }
                }
            }
        }
        match vk {
            x if x == VK_LEFT.0 as u32 => self.move_kbd_focus(-1, 0),
            x if x == VK_RIGHT.0 as u32 => self.move_kbd_focus(1, 0),
            x if x == VK_UP.0 as u32 => self.move_kbd_focus(0, -1),
            x if x == VK_DOWN.0 as u32 => self.move_kbd_focus(0, 1),
            x if x == VK_RETURN.0 as u32 => {
                if let Some(fi) = self.kbd_focus_tile {
                    self.activate_focused_tile(fi);
                }
            }
            x if (b'1' as u32..=b'9' as u32).contains(&x) && !shortcut_ctrl && !alt => {
                let n = (x - b'1' as u32) as usize;
                let buttons: Vec<usize> = self
                    .config
                    .tiles
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        Catalog::find(&t.tile_type).map(|d| d.is_button()).unwrap_or(false)
                            || t.tile_type == "pomodoro"
                            || t.tile_type == "clipboard"
                    })
                    .map(|(i, _)| i)
                    .collect();
                if let Some(&idx) = buttons.get(n) {
                    self.kbd_focus_tile = Some(idx);
                    self.activate_focused_tile(idx);
                }
            }
            _ => {}
        }
    }

    fn on_char(&mut self, ch: char) {
        let mut mark = false;
        if let Some(ref mut sheet) = self.sheet {
            if let SheetKind::Editor(ref mut ed) = sheet.kind {
                if let Some(tb) = ed.active_box_mut() {
                    tb.on_char(ch);
                    mark = true;
                }
            }
        }
        if mark {
            self.mark_dirty();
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

            self.visible = true;
            self.opening_epoch += 1;
            self.refresh_sync_tiles();
            self.poll_async_tiles(true);
            self.rebuild();

            match sheet_name {
                "gallery" => self.open_gallery(),
                "mixer" => self.open_mixer(),
                "bluetooth" => self.open_bluetooth(),
                "displays" => self.open_displays(),
                "audioinput" => self.open_audio_input(),
                "network" => self.open_network(),
                "newtiles" => {
                    self.editing = false;
                    // Showcase 4x2 system stats, 2x2 pomodoro, 2x2 clipboard
                    if let Some(st) = self.config.tiles.iter_mut().find(|t| t.tile_type == "system") {
                        st.w = 4;
                    }
                    let mut pomo = TileConfig::new("pomodoro", 0, 5, 2, 2);
                    let mut clip = TileConfig::new("clipboard", 2, 5, 2, 2);
                    self.config.tiles.retain(|t| t.row < 5);
                    if Layout::find_free(&self.config.tiles, &mut pomo) {
                        self.config.tiles.push(pomo);
                    }
                    if Layout::find_free(&self.config.tiles, &mut clip) {
                        self.config.tiles.push(clip);
                    }
                    self.config.sanitise();
                    self.rebuild();
                }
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

            let _ = self.draw_ui_onto_dc(1.0, 1.0, false);
            self.visible = false;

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

    fn run_deferred_dialog(cell: &RefCell<OverlayInner>, hwnd: HWND) {
        let dlg = {
            let Ok(mut this) = cell.try_borrow_mut() else {
                return;
            };
            let Some(d) = this.pending_dialog.take() else {
                return;
            };
            this.busy = true;
            d
        };

        // Run native modal file dialog with RefCell borrow completely released!
        match dlg {
            PendingDialog::ImportLayout => {
                let picked = open_file_dialog(hwnd, &[("Control Centre layout", "*.json")], true);
                if let Ok(mut this) = cell.try_borrow_mut() {
                    this.busy = false;
                    if let Some(path) = picked {
                        match LayoutFile::read(&path) {
                            Ok(tiles) => {
                                let details = make_import_confirm_details(&tiles);
                                this.open_confirm(
                                    "Import this layout?",
                                    details,
                                    "Import",
                                    "#0A84FF",
                                    480.0,
                                    ConfirmAction::ImportLayout(tiles),
                                );
                            }
                            Err(e) => this.open_message("Couldn't import", &e.to_string()),
                        }
                    }
                }
            }
            PendingDialog::ExportLayout => {
                let picked = save_file_dialog(
                    hwnd,
                    &[("Control Centre layout", "*.json")],
                    "Control Centre layout.json",
                );
                if let Ok(mut this) = cell.try_borrow_mut() {
                    this.busy = false;
                    if let Some(path) = picked {
                        match LayoutFile::write(&path, &this.config.tiles) {
                            Ok(()) => {
                                let has_custom =
                                    this.config.tiles.iter().any(|t| t.tile_type == "custom");
                                let msg = if has_custom {
                                    "The file includes what your own buttons open. Check there is nothing private in them before you share it."
                                } else {
                                    "Use Import on another PC to load it."
                                };
                                this.open_message("Layout exported", msg);
                            }
                            Err(e) => this.open_message("Couldn't export", &e.to_string()),
                        }
                    }
                }
            }
            PendingDialog::EditorBrowse => {
                let picked = open_file_dialog(
                    hwnd,
                    &[
                        ("Apps and shortcuts", "*.exe;*.lnk;*.url;*.bat;*.ps1;*.cmd"),
                        ("All files", "*.*"),
                    ],
                    false,
                );
                if let Ok(mut this) = cell.try_borrow_mut() {
                    this.busy = false;
                    let mut updated = false;
                    if let (Some(path), Some(ref mut sheet)) = (picked, &mut this.sheet) {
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
                            updated = true;
                        }
                    }
                    if updated {
                        this.mark_dirty();
                    }
                }
            }
            PendingDialog::EditorBrowseIcon => {
                let picked = open_file_dialog(
                    hwnd,
                    &[
                        ("Images & Icons", "*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.webp;*.exe;*.lnk"),
                        ("All files", "*.*"),
                    ],
                    false,
                );
                if let Ok(mut this) = cell.try_borrow_mut() {
                    this.busy = false;
                    let mut updated = false;
                    if let (Some(path), Some(ref mut sheet)) = (picked, &mut this.sheet) {
                        if let SheetKind::Editor(ref mut ed) = sheet.kind {
                            ed.icon_path = Some(path.to_string_lossy().to_string());
                            updated = true;
                        }
                    }
                    if updated {
                        this.mark_dirty();
                    }
                }
            }
        }
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<OverlayInner>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        if msg == WM_APP_DIALOG {
            Self::run_deferred_dialog(&*ptr, hwnd);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
            return LRESULT(0);
        }
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONUP {
            // Ensure keyboard focus (Escape, typing in Editor, shortcuts) always routes here.
            // Done before borrowing RefCell so nested WM_ACTIVATE / WM_SETFOCUS never collide.
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
        let Ok(mut this) = (*ptr).try_borrow_mut() else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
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
                } else if wparam.0 == TIMER_CARET {
                    if this.visible {
                        this.mark_dirty();
                    }
                } else if wparam.0 == TIMER_IDLE_TRIM {
                    let _ = KillTimer(hwnd, TIMER_IDLE_TRIM);
                    if !this.visible {
                        trim_process_memory();
                    }
                } else if wparam.0 == TIMER_POMODORO {
                    this.tick_pomodoro();
                }
                LRESULT(0)
            }
            WM_APP_BG => {
                this.drain_bg_events();
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let pt = this.dip_from_lparam(lparam);
                this.on_mouse_move(pt);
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
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let pt = this.dip_from_lparam(lparam);
                this.on_lbutton_up(pt);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let pt = this.dip_from_lparam(lparam);
                this.on_rbutton_up(pt);
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                let pt = this.dip_from_lparam(lparam);
                this.on_mbutton_up(pt);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                this.on_capture_changed();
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
                LRESULT(0)
            }
            WM_KEYDOWN => {
                this.on_keydown(wparam.0 as u32);
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    this.on_char(ch);
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                if this.visible {
                    let b = monitor_bounds_at_point(this.monitor_point);
                    this.reconfigure_display(b, None);
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if this.visible {
                    let new_dpi = (wparam.0 & 0xFFFF) as u32 as f32;
                    let suggested = lparam.0 as *const RECT;
                    let b = if !suggested.is_null() {
                        *suggested
                    } else {
                        monitor_bounds_at_point(this.monitor_point)
                    };
                    this.reconfigure_display(b, if new_dpi > 0.0 { Some(new_dpi) } else { None });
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
                drop(this);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                // Alt+F4 must not destroy the overlay window: hide it instead.
                this.dismiss();
                LRESULT(0)
            }
            _ => {
                drop(this);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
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

pub fn monitor_bounds_at_point(point: (i32, i32)) -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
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

pub fn monitor_bounds_at_cursor() -> RECT {
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        monitor_bounds_at_point((pt.x, pt.y))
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
    let byte_len = (w as usize) * (h as usize) * 4;
    let mut pixels = vec![0u8; byte_len];
    unsafe {
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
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
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let ok = if let Ok(hbmp) =
            CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            let old = SelectObject(mem_dc, hbmp);
            let blt_ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, b.left, b.top, SRCCOPY).is_ok();
            SelectObject(mem_dc, old);
            if blt_ok && !bits.is_null() {
                std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), byte_len);
            }
            let _ = DeleteObject(hbmp);
            blt_ok && !bits.is_null()
        } else {
            false
        };
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if ok {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_and_editor_sheets_can_be_closed_all_ways() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            );
        }
        let ov = Overlay::new(Config::default_layout());
        let mut st = ov.inner.borrow_mut();
        st.dpi = 96.0;
        st.screen_w = 1920.0;
        st.screen_h = 1080.0;
        st.visible = true;
        st.editing = true;

        // Create an offscreen D2D target so ActiveSheet::draw populates card_rect & hits.
        let (dev, _ctx) = st.ensure_still_device().expect("D3D11 device");
        if st.d2d.is_none() {
            st.d2d = Some(D2dRenderer::new(&dev).expect("D2dRenderer"));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 1920,
            Height: 1080,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            dev.CreateTexture2D(&desc, None, Some(&mut tex)).unwrap();
        }
        let tex = tex.unwrap();
        let surf: IDXGISurface = tex.cast().unwrap();
        let _target = st.d2d.as_ref().unwrap().bind_surface(&surf, 96.0).unwrap();

        let draw_once = |st: &mut OverlayInner| {
            let _ = st.draw_ui_onto_dc(1.0, 1.0, false);
        };

        // 1. Gallery: close via pinned X button
        st.open_gallery();
        draw_once(&mut st);
        let close_pt = {
            let s = st.sheet.as_ref().unwrap();
            let h = s
                .hits
                .iter()
                .rev()
                .find(|h| h.action == SheetClickAction::Close)
                .expect("Gallery should have pinned X close hit");
            ((h.rect.left + h.rect.right) * 0.5, (h.rect.top + h.rect.bottom) * 0.5)
        };
        st.on_lbutton_down(close_pt);
        st.on_lbutton_up(close_pt);
        assert!(st.sheet.is_none(), "Gallery should close when clicking X");

        // 2. Gallery: close via left-click outside
        st.open_gallery();
        draw_once(&mut st);
        st.on_lbutton_down((20.0, 20.0));
        st.on_lbutton_up((20.0, 20.0));
        assert!(st.sheet.is_none(), "Gallery should close on left-click outside");

        // 3. Gallery: close via right-click outside
        st.open_gallery();
        draw_once(&mut st);
        st.on_rbutton_up((20.0, 20.0));
        assert!(st.sheet.is_none(), "Gallery should close on right-click outside");

        // 4. Gallery: close via Escape
        st.open_gallery();
        draw_once(&mut st);
        st.on_keydown(VK_ESCAPE.0 as u32);
        assert!(st.sheet.is_none(), "Gallery should close on Escape");

        // 5. Editor: has both X and Cancel buttons plus visible Save button, and closes cleanly
        let custom_idx = st
            .config
            .tiles
            .iter()
            .position(|t| t.tile_type == "custom")
            .expect("default layout has custom button");
        st.open_tile_options(custom_idx);
        draw_once(&mut st);
        let (close_count, cancel_pt, has_save) = {
            let s = st.sheet.as_ref().unwrap();
            let closes: Vec<_> = s
                .hits
                .iter()
                .filter(|h| h.action == SheetClickAction::Close)
                .collect();
            let has_save = s.hits.iter().any(|h| h.action == SheetClickAction::EditorSave);
            let first = closes[0];
            (
                closes.len(),
                ((first.rect.left + first.rect.right) * 0.5, (first.rect.top + first.rect.bottom) * 0.5),
                has_save,
            )
        };
        assert!(close_count >= 2, "Editor should have both Cancel and X close buttons");
        assert!(has_save, "Editor Save button should be visible without scrolling at 1080p");
        st.on_lbutton_down(cancel_pt);
        st.on_lbutton_up(cancel_pt);
        assert!(st.sheet.is_none(), "Editor should close when clicking Cancel");
    }
}
