use crate::config::Config;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;
use std::rc::Rc;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_SWEEP_DIRECTION_CLOCKWISE,
};
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection, IDWriteFontFace,
    IDWriteInMemoryFontFileLoader, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

static INTER_REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
static INTER_MEDIUM: &[u8] = include_bytes!("../fonts/Inter-Medium.ttf");
static INTER_SEMIBOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
static INTER_BOLD: &[u8] = include_bytes!("../fonts/Inter-Bold.ttf");
static INTER_DISPLAY_REGULAR: &[u8] = include_bytes!("../fonts/InterDisplay-Regular.ttf");
static INTER_DISPLAY_MEDIUM: &[u8] = include_bytes!("../fonts/InterDisplay-Medium.ttf");

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Parses `#RRGGBB` or `#AARRGGBB` into `D2D1_COLOR_F`.
pub fn parse_color(hex: Option<&str>, fallback: &str) -> D2D1_COLOR_F {
    fn try_hex(s: &str) -> Option<D2D1_COLOR_F> {
        let s = s.trim().strip_prefix('#')?;
        if !s.is_ascii() {
            return None;
        }
        match s.len() {
            6 => {
                let r = u8::from_str_radix(&s[0..2], 16).ok()?;
                let g = u8::from_str_radix(&s[2..4], 16).ok()?;
                let b = u8::from_str_radix(&s[4..6], 16).ok()?;
                Some(D2D1_COLOR_F {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: 1.0,
                })
            }
            8 => {
                let a = u8::from_str_radix(&s[0..2], 16).ok()?;
                let r = u8::from_str_radix(&s[2..4], 16).ok()?;
                let g = u8::from_str_radix(&s[4..6], 16).ok()?;
                let b = u8::from_str_radix(&s[6..8], 16).ok()?;
                Some(D2D1_COLOR_F {
                    r: r as f32 / 255.0,
                    g: g as f32 / 255.0,
                    b: b as f32 / 255.0,
                    a: a as f32 / 255.0,
                })
            }
            _ => None,
        }
    }
    hex.and_then(try_hex)
        .or_else(|| try_hex(fallback))
        .unwrap_or(D2D1_COLOR_F {
            r: 10.0 / 255.0,
            g: 132.0 / 255.0,
            b: 1.0,
            a: 1.0,
        })
}

pub fn color_with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a *= a;
    c
}

/// UI layout constants matching `Ui` in `Tiles.cs`.
pub mod ui_const {
    pub const CELL: f32 = 84.0;
    pub const GAP: f32 = 16.0;
    pub const WIDGET_RADIUS: f32 = 44.0;
    pub const BEVEL: f32 = 20.0;

    pub fn size(cells: i32) -> f32 {
        cells as f32 * CELL + (cells - 1).max(0) as f32 * GAP
    }

    pub fn corner(w: i32, h: i32) -> f32 {
        if w >= 2 && h >= 2 {
            WIDGET_RADIUS
        } else {
            size(w).min(size(h)) / 2.0
        }
    }
}

pub struct FontResources {
    pub dwrite: IDWriteFactory5,
    pub text_collection: Option<IDWriteFontCollection>,
    pub display_collection: Option<IDWriteFontCollection>,
    pub text_family: String,
    pub display_family: String,
    pub icon_face: Option<IDWriteFontFace>,
    pub icon_set: HashSet<u32>,
    pub icon_all: Vec<String>,
    format_cache: RefCell<HashMap<(bool, u32, i32, i32, i32, bool, bool), IDWriteTextFormat>>,
    mem_loader: Option<IDWriteInMemoryFontFileLoader>,
}

impl Drop for FontResources {
    fn drop(&mut self) {
        // Drop font collections and cached text formats before unregistering loader.
        self.format_cache.borrow_mut().clear();
        self.text_collection = None;
        self.display_collection = None;
        if let Some(loader) = self.mem_loader.take() {
            unsafe {
                let _ = self.dwrite.UnregisterFontFileLoader(&loader);
            }
        }
    }
}

thread_local! {
    static SHARED_FONTS: RefCell<Option<Rc<FontResources>>> = const { RefCell::new(None) };
}

impl FontResources {
    pub fn shared() -> Result<Rc<FontResources>, String> {
        SHARED_FONTS.with(|slot| {
            if let Some(ref rc) = *slot.borrow() {
                return Ok(rc.clone());
            }
            let created = Rc::new(Self::new()?);
            *slot.borrow_mut() = Some(created.clone());
            Ok(created)
        })
    }

    pub fn new() -> Result<Self, String> {
        unsafe {
            let dwrite: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?;

            let mut sys_coll: Option<IDWriteFontCollection> = None;
            let _ = IDWriteFactory::GetSystemFontCollection(&dwrite, &mut sys_coll, false);

            let own_fonts = Config::folder().join("fonts");
            let has_own_sf_text = own_fonts.join("SF-Pro-Text-Regular.otf").exists();
            let has_own_sf_display = own_fonts.join("SF-Pro-Display-Regular.otf").exists();

            let has_sys_sf_text = !has_own_sf_text
                && sys_coll.as_ref().is_some_and(|sc| {
                    let mut idx = 0u32;
                    let mut exists = false.into();
                    let sf = to_wide("SF Pro Text");
                    sc.FindFamilyName(PCWSTR(sf.as_ptr()), &mut idx, &mut exists).is_ok()
                        && exists.as_bool()
                });
            let has_sys_sf_display = !has_own_sf_display
                && sys_coll.as_ref().is_some_and(|sc| {
                    let mut idx = 0u32;
                    let mut exists = false.into();
                    let sf = to_wide("SF Pro Display");
                    sc.FindFamilyName(PCWSTR(sf.as_ptr()), &mut idx, &mut exists).is_ok()
                        && exists.as_bool()
                });

            let mut mem_loader: Option<IDWriteInMemoryFontFileLoader> = None;
            let mut custom_coll: Option<IDWriteFontCollection> = None;

            let need_inter = !(has_own_sf_text || has_sys_sf_text)
                || !(has_own_sf_display || has_sys_sf_display);

            if has_own_sf_text || has_own_sf_display || need_inter {
                if let Ok(builder) = dwrite.CreateFontSetBuilder() {
                    if has_own_sf_text || has_own_sf_display {
                        if let Ok(entries) = std::fs::read_dir(&own_fonts) {
                            for entry in entries.flatten() {
                                let path = entry.path();
                                let ext = path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("")
                                    .to_lowercase();
                                if ext == "otf" || ext == "ttf" {
                                    let w = to_wide(&path.to_string_lossy());
                                    if let Ok(ff) =
                                        dwrite.CreateFontFileReference(PCWSTR(w.as_ptr()), None)
                                    {
                                        let _ = builder.AddFontFile(&ff);
                                    }
                                }
                            }
                        }
                    }

                    if need_inter {
                        if let Ok(loader) = dwrite.CreateInMemoryFontFileLoader() {
                            let _ = dwrite.RegisterFontFileLoader(&loader);
                            for bytes in [
                                INTER_REGULAR,
                                INTER_MEDIUM,
                                INTER_SEMIBOLD,
                                INTER_BOLD,
                                INTER_DISPLAY_REGULAR,
                                INTER_DISPLAY_MEDIUM,
                            ] {
                                if let Ok(ff) = loader.CreateInMemoryFontFileReference(
                                    &dwrite,
                                    bytes.as_ptr() as _,
                                    bytes.len() as u32,
                                    None,
                                ) {
                                    let _ = builder.AddFontFile(&ff);
                                }
                            }
                            mem_loader = Some(loader);
                        }
                    }

                    if let Ok(font_set) = builder.CreateFontSet() {
                        if let Ok(coll1) = dwrite.CreateFontCollectionFromFontSet(&font_set) {
                            custom_coll = coll1.cast::<IDWriteFontCollection>().ok();
                        }
                    }
                }
            }

            let (text_family, text_collection) = if has_own_sf_text {
                ("SF Pro Text".to_string(), custom_coll.clone())
            } else if has_sys_sf_text {
                ("SF Pro Text".to_string(), None)
            } else {
                ("Inter".to_string(), custom_coll.clone())
            };

            let (display_family, display_collection) = if has_own_sf_display {
                ("SF Pro Display".to_string(), custom_coll.clone())
            } else if has_sys_sf_display {
                ("SF Pro Display".to_string(), None)
            } else {
                ("Inter Display".to_string(), custom_coll)
            };

            // Locate Segoe Fluent Icons or fallback Segoe MDL2 Assets for icon outline rendering.
            let mut icon_face: Option<IDWriteFontFace> = None;
            if let Some(ref sc) = sys_coll {
                for fam_name in ["Segoe Fluent Icons", "Segoe MDL2 Assets"] {
                    let mut idx = 0u32;
                    let mut exists = false.into();
                    let w = to_wide(fam_name);
                    if sc.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok()
                        && exists.as_bool()
                    {
                        if let Ok(family) = sc.GetFontFamily(idx) {
                            if let Ok(font) = family.GetFirstMatchingFont(
                                DWRITE_FONT_WEIGHT_NORMAL,
                                DWRITE_FONT_STRETCH_NORMAL,
                                DWRITE_FONT_STYLE_NORMAL,
                            ) {
                                if let Ok(face) = font.CreateFontFace() {
                                    icon_face = Some(face);
                                    break;
                                }
                            }
                        }
                    }
                }
            }

            let mut icon_set = HashSet::new();
            let mut icon_all = Vec::new();
            if let Some(ref face) = icon_face {
                let codes: Vec<u32> = (0xE000u32..=0xF8FFu32).collect();
                let mut indices = vec![0u16; codes.len()];
                if face
                    .GetGlyphIndices(codes.as_ptr(), codes.len() as u32, indices.as_mut_ptr())
                    .is_ok()
                {
                    for (code, glyph_idx) in codes.into_iter().zip(indices.into_iter()) {
                        if glyph_idx != 0 {
                            icon_set.insert(code);
                            if let Some(ch) = char::from_u32(code) {
                                icon_all.push(ch.to_string());
                            }
                        }
                    }
                }
            }

            Ok(Self {
                dwrite,
                text_collection,
                display_collection,
                text_family,
                display_family,
                icon_face,
                icon_set,
                icon_all,
                format_cache: RefCell::new(HashMap::new()),
                mem_loader,
            })
        }
    }

    #[allow(dead_code)]
    pub fn icon_exists(&self, glyph: &str) -> bool {
        glyph
            .chars()
            .next()
            .map(|c| self.icon_set.contains(&(c as u32)))
            .unwrap_or(false)
    }

    pub fn text_format(
        &self,
        display: bool,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        h_align: DWRITE_TEXT_ALIGNMENT,
        v_align: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
        ellipsis: bool,
    ) -> Option<IDWriteTextFormat> {
        let key = (
            display,
            (size * 10.0).round() as u32,
            weight.0,
            h_align.0,
            v_align.0,
            wrap,
            ellipsis,
        );
        if let Some(cached) = self.format_cache.borrow().get(&key) {
            return Some(cached.clone());
        }
        let (fam, coll) = if display {
            (&self.display_family, self.display_collection.as_ref())
        } else {
            (&self.text_family, self.text_collection.as_ref())
        };
        let fam_w = to_wide(fam);
        let locale = to_wide("en-us");
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(fam_w.as_ptr()),
                    coll,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?;
            let _ = fmt.SetTextAlignment(h_align);
            let _ = fmt.SetParagraphAlignment(v_align);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if ellipsis {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&fmt) {
                    let _ = fmt.SetTrimming(&trim, &sign);
                }
            }
            self.format_cache.borrow_mut().insert(key, fmt.clone());
            Some(fmt)
        }
    }

    pub fn make_layout(
        &self,
        text: &str,
        fmt: &IDWriteTextFormat,
        max_w: f32,
        max_h: f32,
    ) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dwrite
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
                .ok()
        }
    }
}

pub struct D2dRenderer {
    pub factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub owner_device_id: usize,
    pub dc: ID2D1DeviceContext,
    pub fonts: Rc<FontResources>,
    pub round_stroke: ID2D1StrokeStyle,
    pub cap_round_stroke: ID2D1StrokeStyle,
    pub wic: IWICImagingFactory,
    solid_brush: Option<ID2D1SolidColorBrush>,
    glyph_cache: HashMap<(u32, u32), (ID2D1PathGeometry, D2D_RECT_F)>,
}

impl D2dRenderer {
    pub fn device_identity(d3d_device: &ID3D11Device) -> usize {
        d3d_device
            .cast::<windows::core::IUnknown>()
            .map(|u| u.as_raw() as usize)
            .unwrap_or(d3d_device.as_raw() as usize)
    }

    pub fn new(d3d_device: &ID3D11Device) -> Result<Self, String> {
        unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory: {e}"))?;
            let dxgi_device: IDXGIDevice = d3d_device
                .cast()
                .map_err(|e| format!("cast IDXGIDevice: {e}"))?;
            let d2d_device = factory
                .CreateDevice(&dxgi_device)
                .map_err(|e| format!("CreateDevice: {e}"))?;
            let dc = d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("CreateDeviceContext: {e}"))?;

            // Match C# Icon.cs: LineJoin = Round, default flat caps for crisp icon outlines.
            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES1 {
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let round_stroke: ID2D1StrokeStyle = factory
                .CreateStrokeStyle(&stroke_props, None)
                .map_err(|e| format!("CreateStrokeStyle: {e}"))?
                .into();

            let cap_stroke_props = D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let cap_round_stroke: ID2D1StrokeStyle = factory
                .CreateStrokeStyle(&cap_stroke_props, None)
                .map_err(|e| format!("CreateStrokeStyle cap: {e}"))?
                .into();

            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WICImagingFactory: {e}"))?;

            let fonts = FontResources::shared()?;
            let solid_brush = dc
                .CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)
                .ok();

            Ok(Self {
                factory,
                d2d_device,
                owner_device_id: Self::device_identity(d3d_device),
                dc,
                fonts,
                round_stroke,
                cap_round_stroke,
                wic,
                solid_brush,
                glyph_cache: HashMap::new(),
            })
        }
    }

    pub fn clear_caches(&mut self) {
        self.glyph_cache.clear();
        unsafe {
            self.d2d_device.ClearResources(0);
        }
    }

    pub fn bind_surface(&self, surface: &IDXGISurface, dpi: f32) -> Result<ID2D1Bitmap1, String> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bmp = self
                .dc
                .CreateBitmapFromDxgiSurface(surface, Some(&props))
                .map_err(|e| format!("CreateBitmapFromDxgiSurface: {e}"))?;
            self.dc.SetTarget(&bmp);
            self.dc.SetDpi(dpi, dpi);
            Ok(bmp)
        }
    }

    pub fn solid(&self, c: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
        if let Some(ref b) = self.solid_brush {
            unsafe {
                b.SetColor(&c);
            }
            return Some(b.clone());
        }
        unsafe { self.dc.CreateSolidColorBrush(&c, None).ok() }
    }

    /// Top-left to bottom-right glass rim gradient (`#66FFFFFF -> #0DFFFFFF @ 0.45 -> #38FFFFFF`).
    pub fn edge_brush(&self, rect: D2D_RECT_F, alpha: f32) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_with_alpha(parse_color(Some("#66FFFFFF"), "#FFFFFF"), alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.45,
                    color: color_with_alpha(parse_color(Some("#0DFFFFFF"), "#FFFFFF"), alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_with_alpha(parse_color(Some("#38FFFFFF"), "#FFFFFF"), alpha),
                },
            ];
            let coll = ID2D1RenderTarget::CreateGradientStopCollection(
                &self.dc,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
            .ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                endPoint: D2D_POINT_2F {
                    x: rect.right,
                    y: rect.bottom,
                },
            };
            self.dc.CreateLinearGradientBrush(&props, None, &coll).ok()
        }
    }

    pub fn fill_rounded_rect(&self, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        if color.a <= 0.001 {
            return;
        }
        if let Some(brush) = self.solid(color) {
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.dc.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub fn draw_rounded_border(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        thickness: f32,
        color: Option<D2D1_COLOR_F>,
        alpha: f32,
    ) {
        let inset = thickness * 0.5;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left + inset,
                top: rect.top + inset,
                right: rect.right - inset,
                bottom: rect.bottom - inset,
            },
            radiusX: (radius - inset).max(0.0),
            radiusY: (radius - inset).max(0.0),
        };
        unsafe {
            match color {
                Some(c) => {
                    if let Some(b) = self.solid(color_with_alpha(c, alpha)) {
                        self.dc.DrawRoundedRectangle(&rr, &b, thickness, None);
                    }
                }
                None => {
                    if let Some(b) = self.edge_brush(rect, alpha) {
                        self.dc.DrawRoundedRectangle(&rr, &b, thickness, None);
                    }
                }
            }
        }
    }

    /// Draws an icon glyph centered in `rect` with stroke thickening (`0.062 * font_size`),
    /// matching `Icon.cs` exactly (or ASCII short words like `"HDR"` in SemiBold text font).
    pub fn draw_icon(&mut self, text: &str, font_size: f32, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        if text.is_empty() || color.a <= 0.001 {
            return;
        }
        let first = text.chars().next().unwrap();
        if (first as u32) < 0x80 {
            // Short word like "HDR" set in text font SemiBold.
            self.draw_text(
                text,
                false,
                font_size,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER,
                windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
                false,
                rect,
                color,
            );
            return;
        }
        let Some(ref face) = self.fonts.icon_face else {
            return;
        };
        let key = (first as u32, (font_size * 10.0).round() as u32);
        if !self.glyph_cache.contains_key(&key) {
            unsafe {
                let code = first as u32;
                let mut glyph_idx = 0u16;
                if face.GetGlyphIndices(&code, 1, &mut glyph_idx).is_ok() && glyph_idx != 0 {
                    if let Ok(path) = self.factory.CreatePathGeometry() {
                        if let Ok(sink) = path.Open() {
                            let _ = face.GetGlyphRunOutline(
                                font_size,
                                &glyph_idx,
                                None,
                                None,
                                1,
                                false,
                                false,
                                &sink,
                            );
                            let _ = sink.Close();
                            if let Ok(bounds) = path.GetBounds(None) {
                                self.glyph_cache.insert(key, (path.into(), bounds));
                            }
                        }
                    }
                }
            }
        }
        let Some((path, bounds)) = self.glyph_cache.get(&key) else {
            return;
        };
        let Some(brush) = self.solid(color) else {
            return;
        };
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let gx = (bounds.left + bounds.right) * 0.5;
        let gy = (bounds.top + bounds.bottom) * 0.5;
        unsafe {
            let mut prev = windows::Foundation::Numerics::Matrix3x2::default();
            self.dc.GetTransform(&mut prev);
            let translate = windows::Foundation::Numerics::Matrix3x2::translation(cx - gx, cy - gy);
            self.dc.SetTransform(&(translate * prev));
            self.dc.FillGeometry(path, &brush, None);
            self.dc
                .DrawGeometry(path, &brush, font_size * 0.062, &self.round_stroke);
            self.dc.SetTransform(&prev);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        text: &str,
        display: bool,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        h_align: DWRITE_TEXT_ALIGNMENT,
        v_align: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
        ellipsis: bool,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        if text.is_empty() || color.a <= 0.001 {
            return;
        }
        let Some(fmt) = self
            .fonts
            .text_format(display, size, weight, h_align, v_align, wrap, ellipsis)
        else {
            return;
        };
        let Some(brush) = self.solid(color) else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.dc.DrawText(
                &wide,
                &fmt,
                &rect,
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// Draws genuinely blurred privacy-masked text (similar to CSS `filter: blur(...)` for sensitive info).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_blurred_text(
        &self,
        text: &str,
        display: bool,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        h_align: DWRITE_TEXT_ALIGNMENT,
        v_align: DWRITE_PARAGRAPH_ALIGNMENT,
        rect: D2D_RECT_F,
        color: D2D1_COLOR_F,
    ) {
        if text.is_empty() || color.a <= 0.001 {
            return;
        }
        // Subtle frosted capsule behind blurred text so it looks deliberate and sleek.
        let (tw, th) = self.measure_text(text, display, size, weight, (rect.right - rect.left).max(16.0), false);
        let pill_w = tw.min(rect.right - rect.left).max(36.0) + 12.0;
        let pill_h = th.max(size + 4.0) + 4.0;
        let px = match h_align {
            x if x == windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER => {
                (rect.left + rect.right - pill_w) * 0.5
            }
            x if x == windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_TRAILING => {
                (rect.right - pill_w).max(rect.left)
            }
            _ => rect.left - 4.0,
        };
        let py = (rect.top + rect.bottom - pill_h) * 0.5;
        let pill = D2D_RECT_F {
            left: px.max(rect.left - 6.0),
            top: py,
            right: (px + pill_w).min(rect.right + 6.0),
            bottom: py + pill_h,
        };
        self.fill_rounded_rect(
            pill,
            pill_h * 0.5,
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.09 * color.a,
            },
        );

        // Multi-ring Gaussian-weighted blur offsets over a masked bullet/block pattern
        // so the real characters cannot be reconstructed while preserving natural text silhouette.
        let masked: String = text
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { '\u{25CF}' })
            .collect();
        let taps: &[(f32, f32, f32)] = &[
            (-4.5, -2.5, 0.08),
            (4.5, -2.5, 0.08),
            (-4.5, 2.5, 0.08),
            (4.5, 2.5, 0.08),
            (-3.0, 0.0, 0.14),
            (3.0, 0.0, 0.14),
            (0.0, -3.0, 0.14),
            (0.0, 3.0, 0.14),
            (-1.5, -1.5, 0.18),
            (1.5, -1.5, 0.18),
            (-1.5, 1.5, 0.18),
            (1.5, 1.5, 0.18),
        ];
        for &(dx, dy, w) in taps {
            let shifted = D2D_RECT_F {
                left: rect.left + dx,
                top: rect.top + dy,
                right: rect.right + dx,
                bottom: rect.bottom + dy,
            };
            self.draw_text(
                &masked,
                display,
                size,
                weight,
                h_align,
                v_align,
                false,
                true,
                shifted,
                color_with_alpha(color, w),
            );
        }
    }

    /// Draws a circular progress arc (0.0..=1.0 clockwise starting from 12 o'clock).
    pub fn draw_progress_ring(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        fraction: f32,
        track_color: D2D1_COLOR_F,
        fill_color: D2D1_COLOR_F,
    ) {
        let f = fraction.clamp(0.0, 1.0);
        unsafe {
            if let Some(tb) = self.solid(track_color) {
                let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                self.dc.DrawEllipse(&ell, &tb, thickness, None);
            }
            if f <= 0.002 {
                return;
            }
            let Some(fb) = self.solid(fill_color) else {
                return;
            };
            if f >= 0.998 {
                let ell = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                self.dc.DrawEllipse(&ell, &fb, thickness, None);
                return;
            }
            let start_ang = -std::f32::consts::FRAC_PI_2;
            let end_ang = start_ang + f * std::f32::consts::TAU;
            let p0 = D2D_POINT_2F {
                x: cx + radius * start_ang.cos(),
                y: cy + radius * start_ang.sin(),
            };
            let p1 = D2D_POINT_2F {
                x: cx + radius * end_ang.cos(),
                y: cy + radius * end_ang.sin(),
            };
            if let Ok(path) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = path.Open() {
                    sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: p1,
                        size: D2D_SIZE_F {
                            width: radius,
                            height: radius,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if f > 0.5 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    if sink.Close().is_ok() {
                        self.dc
                            .DrawGeometry(&path, &fb, thickness, &self.cap_round_stroke);
                    }
                }
            }
        }
    }

    pub fn load_image_file(&self, path: &str) -> Option<ID2D1Bitmap> {
        let lower = path.to_lowercase();
        if lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".bmp")
            || lower.ends_with(".webp")
            || lower.ends_with(".ico")
        {
            if let Ok(bytes) = std::fs::read(path) {
                if let Some(bmp) = self.decode_image_bytes(&bytes) {
                    return Some(bmp);
                }
            }
        }
        self.extract_app_icon(path)
    }

    pub fn measure_text(
        &self,
        text: &str,
        display: bool,
        size: f32,
        weight: DWRITE_FONT_WEIGHT,
        max_w: f32,
        wrap: bool,
    ) -> (f32, f32) {
        let Some(fmt) = self.fonts.text_format(
            display,
            size,
            weight,
            windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
            windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            wrap,
            false,
        ) else {
            return (0.0, size);
        };
        let Some(layout) = self.fonts.make_layout(text, &fmt, max_w, 10000.0) else {
            return (0.0, size);
        };
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                (m.widthIncludingTrailingWhitespace, m.height)
            } else {
                (0.0, size)
            }
        }
    }

    pub fn create_bitmap_bgra(&self, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                ..Default::default()
            };
            self.dc
                .CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(bgra.as_ptr() as _),
                    w * 4,
                    &props,
                )
                .ok()
                .map(Into::into)
        }
    }

    pub fn decode_image_bytes(&self, bytes: &[u8]) -> Option<ID2D1Bitmap> {
        unsafe {
            let stream = self.wic.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let decoder = self
                .wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 {
                return None;
            }

            // Downscale large cover art to max 128 px on the long edge (matching C# DecodePixelWidth = 128).
            let src: IWICBitmapSource = if w > 128 || h > 128 {
                let scale = 128.0 / w.max(h) as f64;
                let nw = ((w as f64 * scale).round() as u32).max(1);
                let nh = ((h as f64 * scale).round() as u32).max(1);
                let scaler = self.wic.CreateBitmapScaler().ok()?;
                scaler
                    .Initialize(&frame, nw, nh, WICBitmapInterpolationModeFant)
                    .ok()?;
                w = nw;
                h = nh;
                scaler.into()
            } else {
                frame.into()
            };

            let converter = self.wic.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &src,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            converter.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
            self.create_bitmap_bgra(w, h, &pixels)
        }
    }

    pub fn extract_app_icon(&self, path: &str) -> Option<ID2D1Bitmap> {
        unsafe {
            let wide = to_wide(path);
            let mut shfi = SHFILEINFOW::default();
            let ok = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                Default::default(),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if ok == 0 || shfi.hIcon.is_invalid() {
                return None;
            }
            let hicon = shfi.hIcon;
            let bmp = (|| -> Option<ID2D1Bitmap> {
                let wic_bmp = self.wic.CreateBitmapFromHICON(hicon).ok()?;
                let converter = self.wic.CreateFormatConverter().ok()?;
                converter
                    .Initialize(
                        &wic_bmp,
                        &GUID_WICPixelFormat32bppPBGRA,
                        WICBitmapDitherTypeNone,
                        None,
                        0.0,
                        WICBitmapPaletteTypeCustom,
                    )
                    .ok()?;
                let (mut w, mut h) = (0u32, 0u32);
                converter.GetSize(&mut w, &mut h).ok()?;
                if w == 0 || h == 0 {
                    return None;
                }
                let mut pixels = vec![0u8; (w * h * 4) as usize];
                converter.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
                self.create_bitmap_bgra(w, h, &pixels)
            })();
            let _ = DestroyIcon(hicon);
            bmp
        }
    }

    pub fn push_rounded_clip(&self, rect: D2D_RECT_F, radius: f32) -> Option<windows::Win32::Graphics::Direct2D::ID2D1RoundedRectangleGeometry> {
        unsafe {
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            let geom = self.factory.CreateRoundedRectangleGeometry(&rr).ok()?;
            let params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                contentBounds: rect,
                geometricMask: std::mem::ManuallyDrop::new(Some(geom.cast().ok()?)),
                maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
            };
            self.dc.PushLayer(&params, None);
            // ManuallyDrop leak prevention: drop geometricMask ref after PushLayer copies it
            std::mem::ManuallyDrop::into_inner(params.geometricMask);
            Some(geom)
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.dc.PopLayer();
        }
    }
}

/// Saves raw BGRA pixels (straight or premultiplied opaque) to a PNG file.
pub fn save_bgra_png(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("create png: {e}"))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| format!("png header: {e}"))?;
    let mut rgba = vec![0u8; bgra.len()];
    for (dst, src) in rgba.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    writer
        .write_image_data(&rgba)
        .map_err(|e| format!("png write: {e}"))
}

// Helper global font weight constants
pub const W_NORMAL: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_NORMAL;
pub const W_MEDIUM: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_MEDIUM;
pub const W_SEMIBOLD: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_SEMI_BOLD;
pub const W_BOLD: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_BOLD;

pub fn shared_icons() -> (HashSet<u32>, Vec<String>) {
    FontResources::shared()
        .map(|f| (f.icon_set.clone(), f.icon_all.clone()))
        .unwrap_or_default()
}
