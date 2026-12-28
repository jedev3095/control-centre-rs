use crate::bluetooth::{BluetoothDevices, BluetoothItem};
use crate::config::{Catalog, Config, LayoutFile, TileConfig};
use crate::d2d::{
    color_with_alpha, parse_color, shared_icons, D2dRenderer, W_NORMAL, W_SEMIBOLD,
};
use crate::ui_widgets::{draw_slim_scrollbar, TextBoxState};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use windows::core::GUID;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};

pub const PALETTE: &[Option<&str>] = &[
    None,
    Some("#FF453A"),
    Some("#FF9F0A"),
    Some("#FFD60A"),
    Some("#30D158"),
    Some("#64D2FF"),
    Some("#0A84FF"),
    Some("#5E5CE6"),
    Some("#BF5AF2"),
    Some("#FF2D55"),
];

pub const GLYPHS: &[&str] = &[
    "\u{E710}", "\u{E774}", "\u{E8B7}", "\u{E7FC}", "\u{E8D6}", "\u{E714}", "\u{E715}", "\u{E8BD}", "\u{E943}", "\u{E734}",
    "\u{EB51}", "\u{E80F}", "\u{E77B}", "\u{E716}", "\u{E719}", "\u{E7BF}", "\u{E8A5}", "\u{E91B}", "\u{E756}", "\u{E753}",
    "\u{E7BE}", "\u{E82D}", "\u{E8F1}", "\u{E713}", "\u{E721}", "\u{E722}", "\u{E720}", "\u{E767}", "\u{E768}", "\u{E8B2}",
    "\u{E93C}", "\u{E7F4}", "\u{E7F8}", "\u{E7F6}", "\u{E95B}", "\u{E717}", "\u{E8EA}", "\u{E787}", "\u{E823}", "\u{E916}",
    "\u{EA8F}", "\u{E72E}", "\u{E785}", "\u{E8D7}", "\u{E74D}", "\u{E896}", "\u{E898}", "\u{E71B}", "\u{E8A7}", "\u{E70F}",
    "\u{E790}", "\u{E771}", "\u{E8B9}", "\u{E90F}", "\u{EC7A}", "\u{E9D9}", "\u{EDA2}", "\u{E950}", "\u{E772}", "\u{E88E}",
    "\u{E701}", "\u{E702}", "\u{E709}", "\u{E804}", "\u{E806}", "\u{E7C1}", "\u{E707}", "\u{E816}", "\u{E945}", "\u{EA80}",
    "\u{E7E8}", "\u{E72C}", "\u{E946}", "\u{E897}", "\u{E7BA}", "\u{E73E}", "\u{E909}", "\u{E8C1}", "\u{E8D2}", "\u{E8EF}",
    "\u{E9F9}", "\u{E9D2}", "\u{EB05}", "\u{E825}", "\u{E8EC}", "\u{E7B8}", "\u{E9E9}", "\u{EC32}", "\u{E706}", "\u{E708}",
    "\u{E890}", "\u{E8C6}", "\u{E77F}", "\u{E749}", "\u{E74E}", "\u{E8F4}", "\u{E8FD}", "\u{E71D}", "\u{E7C5}", "\u{E762}",
];

pub const PAGES: &[(&str, &str, &str, &str)] = &[
    ("Mouse", "ms-settings:mousetouchpad", "", "\u{E962}"),
    ("Pointer options", "control.exe", "main.cpl,,2", "\u{E962}"),
    ("Sound", "ms-settings:sound", "", "\u{E767}"),
    ("Display", "ms-settings:display", "", "\u{E7F4}"),
    ("Bluetooth", "ms-settings:bluetooth", "", "\u{E702}"),
    ("Wi-Fi", "ms-settings:network-wifi", "", "\u{E701}"),
    ("Network", "ms-settings:network", "", "\u{E774}"),
    ("Keyboard", "ms-settings:typing", "", "\u{E765}"),
    ("Installed apps", "ms-settings:appsfeatures", "", "\u{E71D}"),
    ("Default apps", "ms-settings:defaultapps", "", "\u{E71D}"),
    ("Startup apps", "ms-settings:startupapps", "", "\u{E7E8}"),
    ("Storage", "ms-settings:storagesense", "", "\u{EDA2}"),
    ("Power", "ms-settings:powersleep", "", "\u{E945}"),
    ("Personalise", "ms-settings:personalization", "", "\u{E771}"),
    ("Windows Update", "ms-settings:windowsupdate", "", "\u{E777}"),
    ("Notifications", "ms-settings:notifications", "", "\u{EA8F}"),
    ("Game Mode", "ms-settings:gaming-gamemode", "", "\u{E7FC}"),
    ("About this PC", "ms-settings:about", "", "\u{E946}"),
    ("Device Manager", "devmgmt.msc", "", "\u{E772}"),
    ("Downloads", "shell:Downloads", "", "\u{E896}"),
    ("Steam library", "steam://open/games", "", "\u{E8F1}"),
];

#[derive(Clone)]
pub enum ConfirmAction {
    Restart,
    Shutdown,
    ImportLayout(Vec<TileConfig>),
}

#[derive(Clone)]
pub struct TileEditorState {
    pub tile_index: usize,
    pub is_custom: bool,
    pub title: String,
    pub label: TextBoxState,
    pub target: TextBoxState,
    pub args: TextBoxState,
    pub focused_field: Option<usize>, // 0=label, 1=target, 2=args
    pub color: Option<String>,
    pub glyph: Option<String>,
    pub pages_open: bool,
    pub icons: Vec<String>,
    pub showing_all_icons: bool,
    pub icon_scroll: f32,
    pub icon_content_h: f32,
    pub icon_viewport: D2D_RECT_F,
}

impl TileEditorState {
    pub fn new(tile_index: usize, tile: &TileConfig) -> Self {
        let is_custom = tile.tile_type == "custom";
        let title = if is_custom {
            "Edit button".to_string()
        } else {
            Catalog::find(&tile.tile_type)
                .map(|d| d.name.to_string())
                .unwrap_or_else(|| "Edit".to_string())
        };
        let (icon_set, _) = shared_icons();
        let mut seen = HashSet::new();
        let mut icons = Vec::new();
        for g in GLYPHS
            .iter()
            .copied()
            .chain(PAGES.iter().map(|p| p.3))
        {
            if let Some(ch) = g.chars().next() {
                if (icon_set.is_empty() || icon_set.contains(&(ch as u32))) && seen.insert(g.to_string()) {
                    icons.push(g.to_string());
                }
            }
        }
        if let Some(ref g) = tile.glyph {
            if !g.is_empty() && !icons.contains(g) {
                icons.insert(0, g.clone());
            }
        }
        Self {
            tile_index,
            is_custom,
            title,
            label: TextBoxState::new(tile.label.as_deref().unwrap_or("")),
            target: TextBoxState::new(tile.target.as_deref().unwrap_or("")),
            args: TextBoxState::new(tile.args.as_deref().unwrap_or("")),
            focused_field: None,
            color: tile.color.clone(),
            glyph: tile.glyph.clone(),
            pages_open: false,
            icons,
            showing_all_icons: false,
            icon_scroll: 0.0,
            icon_content_h: 0.0,
            icon_viewport: D2D_RECT_F::default(),
        }
    }

    pub fn focus_field(&mut self, field: Option<usize>) {
        self.focused_field = field;
        self.label.focused = field == Some(0);
        self.target.focused = field == Some(1);
        self.args.focused = field == Some(2);
    }

    pub fn active_box_mut(&mut self) -> Option<&mut TextBoxState> {
        match self.focused_field {
            Some(0) => Some(&mut self.label),
            Some(1) => Some(&mut self.target),
            Some(2) => Some(&mut self.args),
            _ => None,
        }
    }

    pub fn show_all_icons(&mut self) {
        if self.showing_all_icons {
            return;
        }
        self.showing_all_icons = true;
        let existing: HashSet<String> = self.icons.iter().cloned().collect();
        let (_, all) = shared_icons();
        for g in all {
            if !existing.contains(&g) {
                self.icons.push(g);
            }
        }
    }
}

#[derive(Clone)]
pub struct BluetoothSheetState {
    pub loaded: bool,
    pub has_bt_radio: bool,
    pub bt_on: bool,
    pub devices: Vec<BluetoothItem>,
    pub failed: HashSet<GUID>,
    pub last_poll: Instant,
    pub polling: bool,
}

impl Default for BluetoothSheetState {
    fn default() -> Self {
        Self {
            loaded: false,
            has_bt_radio: false,
            bt_on: false,
            devices: Vec::new(),
            failed: HashSet::new(),
            last_poll: Instant::now() - Duration::from_secs(10),
            polling: false,
        }
    }
}

pub enum SheetKind {
    Gallery,
    Editor(TileEditorState),
    Confirm {
        question: String,
        details: Vec<(String, bool)>, // (text, is_bold_label)
        action_label: String,
        action_color: String,
        width: f32,
        action: ConfirmAction,
    },
    Message {
        title: String,
        text: String,
    },
    NoRoom,
    Bluetooth(BluetoothSheetState),
}

#[derive(Clone, PartialEq, Eq)]
pub enum SheetClickAction {
    Close,
    ConfirmYes,
    GalleryAdd(&'static str),
    EditorBrowse,
    EditorTogglePages,
    EditorPickPage(usize),
    EditorPickIcon(String),
    EditorShowAllIcons,
    EditorPickColor(Option<String>),
    EditorSave,
    EditorFocusField(usize),
    BluetoothToggle(BluetoothItem),
    BluetoothSettings,
}

pub struct SheetHit {
    pub rect: D2D_RECT_F,
    pub action: SheetClickAction,
    pub tooltip: Option<String>,
}

pub struct ActiveSheet {
    pub kind: SheetKind,
    pub ready_at: Instant,
    pub scroll_y: f32,
    pub content_h: f32,
    pub card_rect: D2D_RECT_F,
    pub viewport_rect: D2D_RECT_F,
    pub hits: Vec<SheetHit>,
    pub mouse_down_action: Option<SheetClickAction>,
    pub mouse_down_outside: bool,
    pub scrollbar_thumb: Option<D2D_RECT_F>,
    pub icon_scrollbar_thumb: Option<D2D_RECT_F>,
}

impl ActiveSheet {
    pub fn new(kind: SheetKind, delay_ms: u64) -> Self {
        Self {
            kind,
            ready_at: Instant::now() + Duration::from_millis(delay_ms),
            scroll_y: 0.0,
            content_h: 0.0,
            card_rect: D2D_RECT_F::default(),
            viewport_rect: D2D_RECT_F::default(),
            hits: Vec::new(),
            mouse_down_action: None,
            mouse_down_outside: false,
            scrollbar_thumb: None,
            icon_scrollbar_thumb: None,
        }
    }

    pub fn is_ready(&self) -> bool {
        Instant::now() >= self.ready_at
    }

    pub fn width(&self) -> f32 {
        match &self.kind {
            SheetKind::Gallery => 600.0,
            SheetKind::Editor(_) => 460.0,
            SheetKind::Confirm { width, .. } => *width,
            SheetKind::Message { .. } => 420.0,
            SheetKind::NoRoom => 380.0,
            SheetKind::Bluetooth(_) => 440.0,
        }
    }

    pub fn title(&self) -> &str {
        match &self.kind {
            SheetKind::Gallery => "Add a control",
            SheetKind::Editor(e) => &e.title,
            SheetKind::Confirm { question, .. } => question,
            SheetKind::Message { title, .. } => title,
            SheetKind::NoRoom => "No room left",
            SheetKind::Bluetooth(_) => "Bluetooth",
        }
    }

    pub fn draw(
        &mut self,
        d2d: &mut D2dRenderer,
        config: &Config,
        screen_w: f32,
        screen_h: f32,
        mouse: (f32, f32),
        alpha: f32,
    ) {
        self.hits.clear();
        self.scrollbar_thumb = None;
        self.icon_scrollbar_thumb = None;

        // Fullscreen shade
        let full = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: screen_w,
            bottom: screen_h,
        };
        if let Some(shade) = d2d.solid(color_with_alpha(parse_color(Some("#88000000"), "#000000"), alpha)) {
            unsafe {
                d2d.dc.FillRectangle(&full, &shade);
            }
        }

        let card_w = self.width();
        let pad = 26.0;
        let inner_w = card_w - pad * 2.0 - 10.0; // leave room for slim scrollbar
        let max_card_h = screen_h * 0.8;

        // First compute total content height so card shrinks to fit (up to max_card_h).
        let est_h = self.measure_content(d2d, config, inner_w);
        self.content_h = est_h;
        let card_h = (est_h + pad * 2.0).min(max_card_h).max(120.0);
        let card_left = (screen_w - card_w) * 0.5;
        let card_top = (screen_h - card_h) * 0.5;
        self.card_rect = D2D_RECT_F {
            left: card_left,
            top: card_top,
            right: card_left + card_w,
            bottom: card_top + card_h,
        };
        self.viewport_rect = D2D_RECT_F {
            left: card_left + pad,
            top: card_top + pad,
            right: card_left + card_w - pad,
            bottom: card_top + card_h - pad,
        };
        let view_h = self.viewport_rect.bottom - self.viewport_rect.top;
        let max_scroll = (self.content_h - view_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);

        // Card background + rim
        d2d.fill_rounded_rect(
            self.card_rect,
            30.0,
            color_with_alpha(parse_color(Some("#F22C2C2E"), "#2C2C2E"), alpha),
        );
        d2d.draw_rounded_border(self.card_rect, 30.0, 1.2, None, alpha);

        // Clip to viewport
        unsafe {
            d2d.dc.PushAxisAlignedClip(
                &self.viewport_rect,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let x0 = self.viewport_rect.left;
        let mut y = self.viewport_rect.top - self.scroll_y;
        let white = color_with_alpha(parse_color(Some("#FFFFFF"), "#FFFFFF"), alpha);
        let dim = color_with_alpha(parse_color(Some("#99FFFFFF"), "#FFFFFF"), alpha);
        let glass = color_with_alpha(parse_color(Some("#2BFFFFFF"), "#FFFFFF"), alpha);
        let glass_hover = color_with_alpha(parse_color(Some("#44FFFFFF"), "#FFFFFF"), alpha);

        // Title
        d2d.draw_text(
            self.title(),
            false,
            20.0,
            W_SEMIBOLD,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            false,
            true,
            D2D_RECT_F {
                left: x0,
                top: y,
                right: x0 + inner_w,
                bottom: y + 30.0,
            },
            white,
        );
        y += 42.0;

        let in_view = |r: D2D_RECT_F| r.bottom >= self.viewport_rect.top && r.top <= self.viewport_rect.bottom;
        let hovered = |r: D2D_RECT_F| {
            mouse.0 >= r.left && mouse.0 <= r.right && mouse.1 >= r.top && mouse.1 <= r.bottom
                && mouse.1 >= self.viewport_rect.top && mouse.1 <= self.viewport_rect.bottom
        };

        let mut new_hits: Vec<SheetHit> = Vec::new();
        let mut icon_sb_thumb = None;

        match &mut self.kind {
            SheetKind::Gallery => {
                let item_w = 108.0f32;
                let cols = ((inner_w / item_w).floor() as usize).max(1);
                let mut idx = 0usize;
                for def in Catalog::ALL {
                    if def.tile_type != "custom"
                        && config.tiles.iter().any(|t| t.tile_type == def.tile_type)
                    {
                        continue;
                    }
                    let col = idx % cols;
                    let row = idx / cols;
                    let ix = x0 + col as f32 * item_w;
                    let iy = y + row as f32 * 102.0;
                    let cx = ix + (item_w - 62.0) * 0.5;
                    let circle = D2D_RECT_F {
                        left: cx,
                        top: iy,
                        right: cx + 62.0,
                        bottom: iy + 62.0,
                    };
                    if in_view(D2D_RECT_F { left: ix, top: iy, right: ix + item_w, bottom: iy + 90.0 }) {
                        let bg = if def.tile_type == "custom" {
                            color_with_alpha(parse_color(Some("#0A84FF"), "#0A84FF"), alpha)
                        } else if hovered(circle) {
                            glass_hover
                        } else {
                            glass
                        };
                        d2d.fill_rounded_rect(circle, 31.0, bg);
                        d2d.draw_rounded_border(circle, 31.0, 1.0, None, alpha);
                        d2d.draw_icon(def.glyph, 24.0, circle, white);
                        let label = if def.tile_type == "custom" {
                            "App / website"
                        } else {
                            def.name
                        };
                        d2d.draw_text(
                            label,
                            false,
                            12.0,
                            W_SEMIBOLD,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                            false,
                            true,
                            D2D_RECT_F {
                                left: ix,
                                top: iy + 68.0,
                                right: ix + item_w,
                                bottom: iy + 88.0,
                            },
                            white,
                        );
                        new_hits.push(SheetHit {
                            rect: circle,
                            action: SheetClickAction::GalleryAdd(def.tile_type),
                            tooltip: None,
                        });
                    }
                    idx += 1;
                }
            }
            SheetKind::NoRoom => {
                d2d.draw_text(
                    "Remove or shrink a tile first.",
                    false,
                    14.0,
                    W_SEMIBOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                    true,
                    false,
                    D2D_RECT_F {
                        left: x0,
                        top: y,
                        right: x0 + inner_w,
                        bottom: y + 40.0,
                    },
                    dim,
                );
            }
            SheetKind::Message { text, .. } => {
                let (_, th) = d2d.measure_text(text, false, 14.0, W_NORMAL, inner_w, true);
                d2d.draw_text(
                    text,
                    false,
                    14.0,
                    W_NORMAL,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                    true,
                    false,
                    D2D_RECT_F {
                        left: x0,
                        top: y,
                        right: x0 + inner_w,
                        bottom: y + th + 4.0,
                    },
                    dim,
                );
                y += th + 26.0;
                let ok_rect = D2D_RECT_F {
                    left: x0 + inner_w - 130.0,
                    top: y,
                    right: x0 + inner_w,
                    bottom: y + 40.0,
                };
                draw_pill(d2d, ok_rect, "OK", if hovered(ok_rect) { glass_hover } else { glass }, white, alpha);
                new_hits.push(SheetHit {
                    rect: ok_rect,
                    action: SheetClickAction::Close,
                    tooltip: None,
                });
            }
            SheetKind::Confirm {
                details,
                action_label,
                action_color,
                ..
            } => {
                for (text, is_label) in details.iter() {
                    let (size, weight, col, gap) = if *is_label {
                        (13.0, W_SEMIBOLD, white, 2.0)
                    } else {
                        (14.0, W_NORMAL, dim, 12.0)
                    };
                    let (_, th) = d2d.measure_text(text, false, size, weight, inner_w, true);
                    d2d.draw_text(
                        text,
                        false,
                        size,
                        weight,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                        true,
                        false,
                        D2D_RECT_F {
                            left: x0,
                            top: y,
                            right: x0 + inner_w,
                            bottom: y + th + 4.0,
                        },
                        col,
                    );
                    y += th + gap;
                }
                y += 10.0;
                let yes_rect = D2D_RECT_F {
                    left: x0 + inner_w - 140.0,
                    top: y,
                    right: x0 + inner_w,
                    bottom: y + 40.0,
                };
                let cancel_rect = D2D_RECT_F {
                    left: yes_rect.left - 150.0,
                    top: y,
                    right: yes_rect.left - 10.0,
                    bottom: y + 40.0,
                };
                draw_pill(
                    d2d,
                    cancel_rect,
                    "Cancel",
                    if hovered(cancel_rect) { glass_hover } else { glass },
                    white,
                    alpha,
                );
                let ac = color_with_alpha(parse_color(Some(action_color), "#FF453A"), alpha);
                draw_pill(d2d, yes_rect, action_label, ac, white, alpha);
                new_hits.push(SheetHit {
                    rect: cancel_rect,
                    action: SheetClickAction::Close,
                    tooltip: None,
                });
                new_hits.push(SheetHit {
                    rect: yes_rect,
                    action: SheetClickAction::ConfirmYes,
                    tooltip: None,
                });
            }
            SheetKind::Bluetooth(bt) => {
                let changing = BluetoothDevices::changing_snapshot();
                if !bt.loaded {
                    d2d.draw_text(
                        "Looking for devices\u{2026}",
                        false,
                        14.0,
                        W_NORMAL,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                        true,
                        false,
                        D2D_RECT_F {
                            left: x0,
                            top: y,
                            right: x0 + inner_w,
                            bottom: y + 28.0,
                        },
                        dim,
                    );
                    y += 34.0;
                } else if bt.devices.is_empty() {
                    let msg = if !bt.has_bt_radio {
                        "This PC has no Bluetooth."
                    } else if !bt.bt_on {
                        "Bluetooth is off."
                    } else {
                        "No devices are paired yet."
                    };
                    d2d.draw_text(
                        msg,
                        false,
                        14.0,
                        W_NORMAL,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                        true,
                        false,
                        D2D_RECT_F {
                            left: x0,
                            top: y,
                            right: x0 + inner_w,
                            bottom: y + 28.0,
                        },
                        dim,
                    );
                    y += 34.0;
                } else {
                    for d in &bt.devices {
                        let busy_now = changing.get(&d.container).copied();
                        let status = if let Some(connecting) = busy_now {
                            if connecting {
                                "Connecting\u{2026}"
                            } else {
                                "Disconnecting\u{2026}"
                            }
                        } else if bt.failed.contains(&d.container) {
                            if d.connected {
                                "Couldn't disconnect"
                            } else {
                                "Couldn't connect. Is it switched on?"
                            }
                        } else if d.connected {
                            "Connected"
                        } else if d.can_connect {
                            "Not connected"
                        } else {
                            "Not connected. Connects by itself when switched on."
                        };

                        let has_btn = d.can_connect && busy_now.is_none();
                        let text_w = if has_btn { inner_w - 120.0 } else { inner_w };
                        d2d.draw_text(
                            &d.name,
                            false,
                            14.0,
                            W_SEMIBOLD,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                            false,
                            true,
                            D2D_RECT_F {
                                left: x0,
                                top: y + 6.0,
                                right: x0 + text_w,
                                bottom: y + 26.0,
                            },
                            white,
                        );
                        d2d.draw_text(
                            status,
                            false,
                            12.0,
                            W_NORMAL,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                            false,
                            true,
                            D2D_RECT_F {
                                left: x0,
                                top: y + 26.0,
                                right: x0 + text_w,
                                bottom: y + 46.0,
                            },
                            dim,
                        );
                        if has_btn {
                            let btn_r = D2D_RECT_F {
                                left: x0 + inner_w - 110.0,
                                top: y + 9.0,
                                right: x0 + inner_w,
                                bottom: y + 43.0,
                            };
                            let bg = if !d.connected {
                                color_with_alpha(parse_color(Some("#0A84FF"), "#0A84FF"), alpha)
                            } else if hovered(btn_r) {
                                glass_hover
                            } else {
                                glass
                            };
                            draw_pill(
                                d2d,
                                btn_r,
                                if d.connected { "Disconnect" } else { "Connect" },
                                bg,
                                white,
                                alpha,
                            );
                            new_hits.push(SheetHit {
                                rect: btn_r,
                                action: SheetClickAction::BluetoothToggle(d.clone()),
                                tooltip: None,
                            });
                        }
                        y += 52.0;
                    }
                }
                y += 10.0;
                let set_r = D2D_RECT_F {
                    left: x0 + inner_w - 190.0,
                    top: y,
                    right: x0 + inner_w,
                    bottom: y + 40.0,
                };
                draw_pill(
                    d2d,
                    set_r,
                    "Bluetooth settings",
                    if hovered(set_r) { glass_hover } else { glass },
                    white,
                    alpha,
                );
                new_hits.push(SheetHit {
                    rect: set_r,
                    action: SheetClickAction::BluetoothSettings,
                    tooltip: None,
                });
            }
            SheetKind::Editor(ed) => {
                if ed.is_custom {
                    // Name field
                    draw_field_label(d2d, "Name", x0, y, inner_w, dim);
                    y += 18.0;
                    let r_label = D2D_RECT_F { left: x0, top: y, right: x0 + inner_w, bottom: y + 32.0 };
                    ed.label.draw(d2d, r_label, alpha);
                    new_hits.push(SheetHit {
                        rect: r_label,
                        action: SheetClickAction::EditorFocusField(0),
                        tooltip: None,
                    });
                    y += 44.0;

                    // Target field
                    draw_field_label(d2d, "Opens (app, file, folder or web address)", x0, y, inner_w, dim);
                    y += 18.0;
                    let r_target = D2D_RECT_F { left: x0, top: y, right: x0 + inner_w, bottom: y + 32.0 };
                    ed.target.draw(d2d, r_target, alpha);
                    new_hits.push(SheetHit {
                        rect: r_target,
                        action: SheetClickAction::EditorFocusField(1),
                        tooltip: None,
                    });
                    y += 40.0;

                    // Browse & Windows page buttons
                    let r_browse = D2D_RECT_F { left: x0, top: y, right: x0 + 130.0, bottom: y + 34.0 };
                    let r_pages = D2D_RECT_F { left: x0 + 138.0, top: y, right: x0 + 298.0, bottom: y + 34.0 };
                    draw_pill(d2d, r_browse, "Browse\u{2026}", if hovered(r_browse) { glass_hover } else { glass }, white, alpha);
                    draw_pill(d2d, r_pages, "Windows page\u{2026}", if hovered(r_pages) { glass_hover } else { glass }, white, alpha);
                    new_hits.push(SheetHit { rect: r_browse, action: SheetClickAction::EditorBrowse, tooltip: None });
                    new_hits.push(SheetHit { rect: r_pages, action: SheetClickAction::EditorTogglePages, tooltip: None });
                    y += 46.0;

                    // Optional expanded Windows pages chips
                    if ed.pages_open {
                        let mut cx = x0;
                        let mut cy = y;
                        for (pi, page) in PAGES.iter().enumerate() {
                            let (tw, _) = d2d.measure_text(page.0, false, 12.0, W_SEMIBOLD, 300.0, false);
                            let cw = (tw + 24.0).max(40.0);
                            if cx + cw > x0 + inner_w && cx > x0 {
                                cx = x0;
                                cy += 37.0;
                            }
                            let chip = D2D_RECT_F { left: cx, top: cy, right: cx + cw, bottom: cy + 30.0 };
                            draw_pill_sized(d2d, chip, page.0, 12.0, if hovered(chip) { glass_hover } else { glass }, white, alpha);
                            new_hits.push(SheetHit { rect: chip, action: SheetClickAction::EditorPickPage(pi), tooltip: None });
                            cx += cw + 7.0;
                        }
                        y = cy + 40.0;
                    }

                    // Arguments field
                    draw_field_label(d2d, "Arguments (optional)", x0, y, inner_w, dim);
                    y += 18.0;
                    let r_args = D2D_RECT_F { left: x0, top: y, right: x0 + inner_w, bottom: y + 32.0 };
                    ed.args.draw(d2d, r_args, alpha);
                    new_hits.push(SheetHit {
                        rect: r_args,
                        action: SheetClickAction::EditorFocusField(2),
                        tooltip: None,
                    });
                    y += 44.0;

                    // Icon picker (scrollable box up to 170px)
                    draw_field_label(d2d, "Icon", x0, y, inner_w, dim);
                    y += 20.0;
                    let cell_step = 41.0; // 34 + 7
                    let cols = ((inner_w - 10.0) / cell_step).floor().max(1.0) as usize;
                    let rows = (ed.icons.len() + cols - 1) / cols;
                    ed.icon_content_h = rows as f32 * cell_step;
                    let box_h = ed.icon_content_h.min(170.0).max(41.0);
                    let icon_vp = D2D_RECT_F {
                        left: x0,
                        top: y,
                        right: x0 + inner_w,
                        bottom: y + box_h,
                    };
                    ed.icon_viewport = icon_vp;
                    let max_is = (ed.icon_content_h - box_h).max(0.0);
                    ed.icon_scroll = ed.icon_scroll.clamp(0.0, max_is);

                    unsafe {
                        d2d.dc.PushAxisAlignedClip(
                            &icon_vp,
                            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                    }
                    let first_row = (ed.icon_scroll / cell_step).floor().max(0.0) as usize;
                    let last_row = (((ed.icon_scroll + box_h) / cell_step).ceil() as usize).min(rows);
                    for r in first_row..last_row {
                        for c in 0..cols {
                            let i = r * cols + c;
                            if i >= ed.icons.len() {
                                break;
                            }
                            let g = &ed.icons[i];
                            let ix = icon_vp.left + c as f32 * cell_step;
                            let iy = icon_vp.top + r as f32 * cell_step - ed.icon_scroll;
                            let sw = D2D_RECT_F { left: ix, top: iy, right: ix + 34.0, bottom: iy + 34.0 };
                            let selected = ed.glyph.as_deref() == Some(g.as_str());
                            let bg = if hovered(sw) { glass_hover } else { glass };
                            d2d.fill_rounded_rect(sw, 17.0, bg);
                            if selected {
                                d2d.draw_rounded_border(sw, 17.0, 2.5, Some(white), alpha);
                            } else {
                                d2d.draw_rounded_border(sw, 17.0, 1.0, None, alpha);
                            }
                            d2d.draw_icon(g, 15.0, sw, white);
                            if let Some(clipped) = intersect_rect(sw, icon_vp) {
                                new_hits.push(SheetHit {
                                    rect: clipped,
                                    action: SheetClickAction::EditorPickIcon(g.clone()),
                                    tooltip: None,
                                });
                            }
                        }
                    }
                    unsafe {
                        d2d.dc.PopAxisAlignedClip();
                    }
                    let icon_sb_hover = mouse.0 >= icon_vp.right - 12.0
                        && mouse.0 <= icon_vp.right + 4.0
                        && mouse.1 >= icon_vp.top
                        && mouse.1 <= icon_vp.bottom;
                    icon_sb_thumb = draw_slim_scrollbar(
                        d2d,
                        icon_vp,
                        ed.icon_scroll,
                        ed.icon_content_h,
                        icon_sb_hover,
                        false,
                        alpha,
                    );
                    y += box_h + 10.0;

                    if !ed.showing_all_icons {
                        let r_all = D2D_RECT_F { left: x0, top: y, right: x0 + 150.0, bottom: y + 34.0 };
                        draw_pill_sized(
                            d2d,
                            r_all,
                            "Show all icons",
                            13.0,
                            if hovered(r_all) { glass_hover } else { glass },
                            white,
                            alpha,
                        );
                        new_hits.push(SheetHit {
                            rect: r_all,
                            action: SheetClickAction::EditorShowAllIcons,
                            tooltip: None,
                        });
                        y += 46.0;
                    }
                }

                // Colour palette
                draw_field_label(d2d, "Colour", x0, y, inner_w, dim);
                y += 22.0;
                let mut cx = x0;
                for &col_opt in PALETTE {
                    let sw = D2D_RECT_F { left: cx, top: y, right: cx + 30.0, bottom: y + 30.0 };
                    let selected = ed.color.as_deref() == col_opt;
                    let bg = match col_opt {
                        Some(hex) => color_with_alpha(parse_color(Some(hex), hex), alpha),
                        None => glass,
                    };
                    d2d.fill_rounded_rect(sw, 15.0, bg);
                    if selected {
                        d2d.draw_rounded_border(sw, 15.0, 2.5, Some(white), alpha);
                    } else {
                        d2d.draw_rounded_border(sw, 15.0, 1.0, None, alpha);
                    }
                    if col_opt.is_none() {
                        d2d.draw_text(
                            "A",
                            false,
                            12.0,
                            W_SEMIBOLD,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                            false,
                            false,
                            sw,
                            white,
                        );
                    }
                    new_hits.push(SheetHit {
                        rect: sw,
                        action: SheetClickAction::EditorPickColor(col_opt.map(str::to_string)),
                        tooltip: if col_opt.is_none() {
                            Some("Default".to_string())
                        } else {
                            None
                        },
                    });
                    cx += 37.0;
                }
                y += 46.0;

                // Save button
                let r_save = D2D_RECT_F {
                    left: x0 + inner_w - 130.0,
                    top: y,
                    right: x0 + inner_w,
                    bottom: y + 40.0,
                };
                draw_pill(
                    d2d,
                    r_save,
                    "Save",
                    color_with_alpha(parse_color(Some("#0A84FF"), "#0A84FF"), alpha),
                    white,
                    alpha,
                );
                new_hits.push(SheetHit {
                    rect: r_save,
                    action: SheetClickAction::EditorSave,
                    tooltip: None,
                });
            }
        }

        unsafe {
            d2d.dc.PopAxisAlignedClip();
        }

        // Main sheet slim scrollbar
        let sb_hover = mouse.0 >= self.viewport_rect.right - 12.0
            && mouse.0 <= self.viewport_rect.right + 4.0
            && mouse.1 >= self.viewport_rect.top
            && mouse.1 <= self.viewport_rect.bottom;
        self.scrollbar_thumb = draw_slim_scrollbar(
            d2d,
            self.viewport_rect,
            self.scroll_y,
            self.content_h,
            sb_hover,
            false,
            alpha,
        );
        self.icon_scrollbar_thumb = icon_sb_thumb;
        // Intersect all hit rects with the visible viewport so scrolled-out items cannot be clicked in card padding.
        let vp = self.viewport_rect;
        self.hits = new_hits
            .into_iter()
            .filter_map(|mut h| {
                h.rect = intersect_rect(h.rect, vp)?;
                Some(h)
            })
            .collect();
    }

    fn measure_content(&self, d2d: &D2dRenderer, config: &Config, inner_w: f32) -> f32 {
        let mut h = 42.0f32; // heading
        match &self.kind {
            SheetKind::Gallery => {
                let count = Catalog::ALL
                    .iter()
                    .filter(|d| {
                        d.tile_type == "custom"
                            || !config.tiles.iter().any(|t| t.tile_type == d.tile_type)
                    })
                    .count();
                let cols = ((inner_w / 108.0).floor() as usize).max(1);
                let rows = (count + cols - 1) / cols;
                h += rows as f32 * 102.0;
            }
            SheetKind::NoRoom => {
                h += 30.0;
            }
            SheetKind::Message { text, .. } => {
                let (_, th) = d2d.measure_text(text, false, 14.0, W_NORMAL, inner_w, true);
                h += th + 26.0 + 40.0;
            }
            SheetKind::Confirm { details, .. } => {
                for (text, is_label) in details {
                    let (size, weight, gap) = if *is_label {
                        (13.0, W_SEMIBOLD, 2.0)
                    } else {
                        (14.0, W_NORMAL, 12.0)
                    };
                    let (_, th) = d2d.measure_text(text, false, size, weight, inner_w, true);
                    h += th + gap;
                }
                h += 10.0 + 40.0;
            }
            SheetKind::Bluetooth(bt) => {
                if !bt.loaded || bt.devices.is_empty() {
                    h += 34.0;
                } else {
                    h += bt.devices.len() as f32 * 52.0;
                }
                h += 10.0 + 40.0;
            }
            SheetKind::Editor(ed) => {
                if ed.is_custom {
                    h += 18.0 + 44.0; // Name
                    h += 18.0 + 40.0; // Target
                    h += 46.0; // Browse/Pages
                    if ed.pages_open {
                        let mut cx = 0.0f32;
                        let mut rows = 1usize;
                        for page in PAGES {
                            let (tw, _) = d2d.measure_text(page.0, false, 12.0, W_SEMIBOLD, 300.0, false);
                            let cw = (tw + 24.0).max(40.0);
                            if cx + cw > inner_w && cx > 0.0 {
                                cx = 0.0;
                                rows += 1;
                            }
                            cx += cw + 7.0;
                        }
                        h += (rows - 1) as f32 * 37.0 + 40.0;
                    }
                    h += 18.0 + 44.0; // Args
                    let cols = ((inner_w - 10.0) / 41.0).floor().max(1.0) as usize;
                    let rows = (ed.icons.len() + cols - 1) / cols;
                    let box_h = (rows as f32 * 41.0).min(170.0).max(41.0);
                    h += 20.0 + box_h + 10.0;
                    if !ed.showing_all_icons {
                        h += 46.0;
                    }
                }
                h += 22.0 + 46.0 + 40.0; // Colour + Save
            }
        }
        h
    }
}

fn intersect_rect(a: D2D_RECT_F, b: D2D_RECT_F) -> Option<D2D_RECT_F> {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    if right > left && bottom > top {
        Some(D2D_RECT_F { left, top, right, bottom })
    } else {
        None
    }
}

fn draw_field_label(
    d2d: &D2dRenderer,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) {
    d2d.draw_text(
        text,
        false,
        12.0,
        W_SEMIBOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        false,
        true,
        D2D_RECT_F {
            left: x + 2.0,
            top: y,
            right: x + w,
            bottom: y + 18.0,
        },
        color,
    );
}

fn draw_pill(
    d2d: &D2dRenderer,
    rect: D2D_RECT_F,
    text: &str,
    bg: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    fg: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    alpha: f32,
) {
    draw_pill_sized(d2d, rect, text, 14.0, bg, fg, alpha);
}

fn draw_pill_sized(
    d2d: &D2dRenderer,
    rect: D2D_RECT_F,
    text: &str,
    size: f32,
    bg: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    fg: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    alpha: f32,
) {
    let r = (rect.right - rect.left).min(rect.bottom - rect.top) * 0.5;
    d2d.fill_rounded_rect(rect, r, bg);
    d2d.draw_rounded_border(rect, r, 1.0, None, alpha);
    d2d.draw_text(
        text,
        false,
        size,
        W_SEMIBOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
        true,
        rect,
        fg,
    );
}

pub fn make_import_confirm_details(tiles: &[TileConfig]) -> Vec<(String, bool)> {
    let mut details = Vec::new();
    details.push((
        "It replaces the layout you have now, which is kept in the settings folder as layout-backup.json.".to_string(),
        false,
    ));
    let buttons: Vec<&TileConfig> = tiles
        .iter()
        .filter(|t| {
            t.tile_type == "custom"
                && t.target
                    .as_deref()
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false)
        })
        .collect();
    if !buttons.is_empty() {
        details.push((
            "Its buttons open these when clicked. Only import them if you trust where the file came from.".to_string(),
            false,
        ));
        for b in buttons {
            details.push((LayoutFile::plain(b.label.as_deref()), true));
            let combined = format!(
                "{} {}",
                b.target.as_deref().unwrap_or(""),
                b.args.as_deref().unwrap_or("")
            );
            details.push((LayoutFile::plain(Some(combined.trim())), false));
        }
    }
    details
}
