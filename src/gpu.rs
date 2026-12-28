use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{E_ACCESSDENIED, HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
    ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader, D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE,
    D3D11_BLEND_OP_ADD, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_COMPARISON_NEVER,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_SAMPLER_DESC,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_TEXTURE_ADDRESS_CLAMP, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, D3D11_VIEWPORT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice3, IDXGIFactory1, IDXGIOutput1,
    IDXGIOutputDuplication, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::Graphics::Gdi::HMONITOR;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassShape {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub bevel: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureOutcome {
    Unchanged,
    Fresh,
    NeedsReconfigure,
}

const VS_FULL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/full.vs.dxbc"));
const PS_DOWNSAMPLE4X: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/downsample4x.ps.dxbc"));
const PS_BLUR: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/blur.ps.dxbc"));
const PS_BACKGROUND: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/background.ps.dxbc"));
const PS_GLASS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass.ps.dxbc"));
const PS_BLIT_UI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/blit_ui.ps.dxbc"));
const PS_DIFF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/diff.ps.dxbc"));
const PS_BLANK_CHECK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/blank_check.ps.dxbc"));

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct ShaderData {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    screen_width: f32,
    screen_height: f32,
    mip: f32,
    amount: f32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct BlurKernelData {
    offsets: [f32; 16],
    weights: [f32; 16],
}

fn build_paired_gaussian(sigma: f32) -> (BlurKernelData, u32) {
    let reach = (sigma * 2.5).ceil().clamp(1.0, 28.0) as usize;
    let inv2s2 = -0.5 / (sigma * sigma).max(1e-4);
    let mut raw = vec![0.0f32; reach + 1];
    let mut total = 0.0f32;
    for (i, w) in raw.iter_mut().enumerate() {
        let g = (inv2s2 * (i as f32) * (i as f32)).exp();
        *w = g;
        total += if i == 0 { g } else { 2.0 * g };
    }
    for w in &mut raw {
        *w /= total;
    }

    let mut data = BlurKernelData::default();
    data.offsets[0] = 0.0;
    data.weights[0] = raw[0];
    let mut taps = 1usize;
    let mut i = 1usize;
    while i <= reach && taps < 16 {
        if i + 1 <= reach {
            let w1 = raw[i];
            let w2 = raw[i + 1];
            let w = w1 + w2;
            data.offsets[taps] = if w > 0.0 {
                (i as f32 * w1 + (i + 1) as f32 * w2) / w
            } else {
                i as f32
            };
            data.weights[taps] = w;
            i += 2;
        } else {
            data.offsets[taps] = i as f32;
            data.weights[taps] = raw[i];
            i += 1;
        }
        taps += 1;
    }
    (data, taps as u32)
}

struct GpuSurfaces {
    screen: ID3D11Texture2D,
    screen_view: ID3D11ShaderResourceView,
    _small: [ID3D11Texture2D; 3],
    small_view: [ID3D11ShaderResourceView; 3],
    small_target: [ID3D11RenderTargetView; 3],
    diff_tex: ID3D11Texture2D,
    diff_rtv: ID3D11RenderTargetView,
    diff_staging: ID3D11Texture2D,
}

pub struct GpuBackdrop {
    pub monitor: HMONITOR,
    pub width: u32,
    pub height: u32,
    pub _adapter_luid: LUID,
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    vertex: ID3D11VertexShader,
    downsample: ID3D11PixelShader,
    blur: ID3D11PixelShader,
    background: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    blit_ui: ID3D11PixelShader,
    diff: ID3D11PixelShader,
    blank_check: ID3D11PixelShader,
    constants: ID3D11Buffer,
    sharp_kernel_cb: ID3D11Buffer,
    soft_kernel_cb: ID3D11Buffer,
    sharp_taps: u32,
    soft_taps: u32,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    surfaces: Option<GpuSurfaces>,
    small_width: u32,
    small_height: u32,
    duplication: Option<IDXGIOutputDuplication>,
    pub captured: bool,
    unproven: bool,
    retry_at: Option<Instant>,
    suppressed_since_refresh: u32,
    pass_width: u32,
    pass_height: u32,
}

impl GpuBackdrop {
    pub fn new(monitor: HMONITOR, blur_strength: f64) -> Result<Self, String> {
        unsafe {
            let factory: IDXGIFactory1 =
                CreateDXGIFactory1().map_err(|e| format!("CreateDXGIFactory1: {e}"))?;
            let mut found_output: Option<IDXGIOutput1> = None;
            let mut found_adapter: Option<IDXGIAdapter1> = None;
            let mut width = 0u32;
            let mut height = 0u32;

            let mut a = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(a) {
                let mut o = 0u32;
                while let Ok(out) = adapter.EnumOutputs(o) {
                    if let Ok(desc) = out.GetDesc() {
                        if desc.Monitor == monitor
                            && (desc.Rotation == DXGI_MODE_ROTATION_IDENTITY
                                || desc.Rotation == DXGI_MODE_ROTATION_UNSPECIFIED)
                        {
                            if let Ok(o1) = out.cast::<IDXGIOutput1>() {
                                width = (desc.DesktopCoordinates.right - desc.DesktopCoordinates.left)
                                    .max(1) as u32;
                                height = (desc.DesktopCoordinates.bottom - desc.DesktopCoordinates.top)
                                    .max(1) as u32;
                                found_output = Some(o1);
                                found_adapter = Some(adapter.clone());
                                break;
                            }
                        }
                    }
                    o += 1;
                }
                if found_output.is_some() {
                    break;
                }
                a += 1;
            }

            let output = found_output
                .ok_or_else(|| "No unrotated graphics output for this monitor.".to_string())?;
            let adapter = found_adapter.unwrap();
            let adapter_luid = adapter
                .GetDesc1()
                .map(|d| d.AdapterLuid)
                .unwrap_or_default();

            let levels = [
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
            let device = device.unwrap();
            let context = context.unwrap();

            let mut vertex = None;
            device
                .CreateVertexShader(VS_FULL, None, Some(&mut vertex))
                .map_err(|e| format!("CreateVertexShader: {e}"))?;
            let mut downsample = None;
            device
                .CreatePixelShader(PS_DOWNSAMPLE4X, None, Some(&mut downsample))
                .map_err(|e| format!("CreatePixelShader downsample: {e}"))?;
            let mut blur = None;
            device
                .CreatePixelShader(PS_BLUR, None, Some(&mut blur))
                .map_err(|e| format!("CreatePixelShader blur: {e}"))?;
            let mut background = None;
            device
                .CreatePixelShader(PS_BACKGROUND, None, Some(&mut background))
                .map_err(|e| format!("CreatePixelShader bg: {e}"))?;
            let mut glass = None;
            device
                .CreatePixelShader(PS_GLASS, None, Some(&mut glass))
                .map_err(|e| format!("CreatePixelShader glass: {e}"))?;
            let mut blit_ui = None;
            device
                .CreatePixelShader(PS_BLIT_UI, None, Some(&mut blit_ui))
                .map_err(|e| format!("CreatePixelShader blit_ui: {e}"))?;
            let mut diff = None;
            device
                .CreatePixelShader(PS_DIFF, None, Some(&mut diff))
                .map_err(|e| format!("CreatePixelShader diff: {e}"))?;
            let mut blank_check = None;
            device
                .CreatePixelShader(PS_BLANK_CHECK, None, Some(&mut blank_check))
                .map_err(|e| format!("CreatePixelShader blank_check: {e}"))?;

            let cb_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<ShaderData>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut constants = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut constants))
                .map_err(|e| format!("CreateBuffer: {e}"))?;

            let k_desc = D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<BlurKernelData>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let mut sharp_kernel_cb = None;
            device
                .CreateBuffer(&k_desc, None, Some(&mut sharp_kernel_cb))
                .map_err(|e| format!("CreateBuffer sharp_k: {e}"))?;
            let mut soft_kernel_cb = None;
            device
                .CreateBuffer(&k_desc, None, Some(&mut soft_kernel_cb))
                .map_err(|e| format!("CreateBuffer soft_k: {e}"))?;

            let samp_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            device
                .CreateSamplerState(&samp_desc, Some(&mut sampler))
                .map_err(|e| format!("CreateSamplerState: {e}"))?;

            let mut blend_desc = D3D11_BLEND_DESC::default();
            blend_desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            device
                .CreateBlendState(&blend_desc, Some(&mut blend))
                .map_err(|e| format!("CreateBlendState: {e}"))?;

            let small_width = (width / 4).max(1);
            let small_height = (height / 4).max(1);

            let mut this = Self {
                monitor,
                width,
                height,
                _adapter_luid: adapter_luid,
                device,
                context,
                output,
                vertex: vertex.unwrap(),
                downsample: downsample.unwrap(),
                blur: blur.unwrap(),
                background: background.unwrap(),
                glass: glass.unwrap(),
                blit_ui: blit_ui.unwrap(),
                diff: diff.unwrap(),
                blank_check: blank_check.unwrap(),
                constants: constants.unwrap(),
                sharp_kernel_cb: sharp_kernel_cb.unwrap(),
                soft_kernel_cb: soft_kernel_cb.unwrap(),
                sharp_taps: 1,
                soft_taps: 1,
                sampler: sampler.unwrap(),
                blend: blend.unwrap(),
                surfaces: None,
                small_width,
                small_height,
                duplication: None,
                captured: false,
                unproven: true,
                retry_at: None,
                suppressed_since_refresh: 0,
                pass_width: width,
                pass_height: height,
            };
            this.set_blur_strength(blur_strength);
            Ok(this)
        }
    }

    /// Allocates the full-res screen & blur surfaces (called on open).
    pub fn ensure_surfaces(&mut self) -> Result<(), String> {
        if self.surfaces.is_some() {
            return Ok(());
        }
        unsafe {
            let screen = make_texture(
                &self.device,
                self.width,
                self.height,
                1,
                D3D11_BIND_SHADER_RESOURCE.0 as u32,
                0,
            )?;
            let mut screen_view = None;
            self.device
                .CreateShaderResourceView(&screen, None, Some(&mut screen_view))
                .map_err(|e| format!("CreateSRV screen: {e}"))?;

            let s0 = make_texture(
                &self.device,
                self.small_width,
                self.small_height,
                1,
                (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                0,
            )?;
            let s1 = make_texture(
                &self.device,
                self.small_width,
                self.small_height,
                1,
                (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                0,
            )?;
            let s2 = make_texture(
                &self.device,
                self.small_width,
                self.small_height,
                1,
                (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32,
                0,
            )?;

            let make_views = |t: &ID3D11Texture2D| -> Result<
                (ID3D11ShaderResourceView, ID3D11RenderTargetView),
                String,
            > {
                let mut srv = None;
                let mut rtv = None;
                self.device
                    .CreateShaderResourceView(t, None, Some(&mut srv))
                    .map_err(|e| format!("CreateSRV: {e}"))?;
                self.device
                    .CreateRenderTargetView(t, None, Some(&mut rtv))
                    .map_err(|e| format!("CreateRTV: {e}"))?;
                Ok((srv.unwrap(), rtv.unwrap()))
            };
            let (sv0, st0) = make_views(&s0)?;
            let (sv1, st1) = make_views(&s1)?;
            let (sv2, st2) = make_views(&s2)?;

            let diff_tex = make_texture(
                &self.device,
                32,
                18,
                1,
                D3D11_BIND_RENDER_TARGET.0 as u32,
                0,
            )?;
            let mut diff_rtv = None;
            self.device
                .CreateRenderTargetView(&diff_tex, None, Some(&mut diff_rtv))
                .map_err(|e| format!("CreateRTV diff: {e}"))?;
            let diff_staging_desc = D3D11_TEXTURE2D_DESC {
                Width: 32,
                Height: 18,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut diff_staging = None;
            self.device
                .CreateTexture2D(&diff_staging_desc, None, Some(&mut diff_staging))
                .map_err(|e| format!("CreateTexture2D diff_staging: {e}"))?;

            self.surfaces = Some(GpuSurfaces {
                screen,
                screen_view: screen_view.unwrap(),
                _small: [s0, s1, s2],
                small_view: [sv0, sv1, sv2],
                small_target: [st0, st1, st2],
                diff_tex,
                diff_rtv: diff_rtv.unwrap(),
                diff_staging: diff_staging.unwrap(),
            });
            Ok(())
        }
    }

    /// Frees the large screen & blur textures while keeping the D3D11 device + shaders warm.
    pub fn release_surfaces(&mut self) {
        self.stop();
        self.captured = false;
        self.surfaces = None;
        unsafe {
            self.context.ClearState();
            self.context.Flush();
            if let Ok(dxgi3) = self.device.cast::<IDXGIDevice3>() {
                dxgi3.Trim();
            }
        }
    }

    pub fn output_clone(&self) -> IDXGIOutput1 {
        self.output.clone()
    }

    /// Blits the cached UI texture (`ui_srv`, located at `crop_x, crop_y, crop_w, crop_h` in pixels).
    pub fn blit_ui(
        &mut self,
        target_view: &ID3D11RenderTargetView,
        ui_srv: &ID3D11ShaderResourceView,
        crop_x: f32,
        crop_y: f32,
        crop_w: f32,
        crop_h: f32,
        opacity: f32,
    ) {
        self.prepare(&self.blit_ui.clone(), self.width, self.height);
        unsafe {
            self.context
                .OMSetBlendState(&self.blend, None, u32::MAX);
            let vp = D3D11_VIEWPORT {
                TopLeftX: crop_x,
                TopLeftY: crop_y,
                Width: crop_w,
                Height: crop_h,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[vp]));
        }
        self.pass(
            ui_srv,
            target_view,
            ShaderData {
                x: crop_x,
                y: crop_y,
                width: crop_w,
                height: crop_h,
                amount: opacity,
                ..Default::default()
            },
        );
        unsafe {
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
        }
    }

    pub fn set_blur_strength(&mut self, blur_strength: f64) {
        let (sharp_k, sharp_taps) = build_paired_gaussian((1.75 * blur_strength) as f32);
        let (soft_k, soft_taps) = build_paired_gaussian((3.0 * blur_strength) as f32);
        self.sharp_taps = sharp_taps;
        self.soft_taps = soft_taps;
        unsafe {
            self.context.UpdateSubresource(
                &self.sharp_kernel_cb,
                0,
                None,
                &sharp_k as *const BlurKernelData as _,
                0,
                0,
            );
            self.context.UpdateSubresource(
                &self.soft_kernel_cb,
                0,
                None,
                &soft_k as *const BlurKernelData as _,
                0,
                0,
            );
        }
        if self.captured {
            self.soften();
        }
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.stop();
        unsafe {
            let dup = self
                .output
                .DuplicateOutput(&self.device)
                .map_err(|e| format!("DuplicateOutput: {e}"))?;
            self.duplication = Some(dup);
            self.unproven = true;
            self.suppressed_since_refresh = 0;
            Ok(())
        }
    }

    pub fn stop(&mut self) {
        self.duplication = None;
    }

    /// Takes the newest screen image if available. Never waits.
    pub fn capture(&mut self, verify_changed: bool) -> Result<CaptureOutcome, String> {
        if self.duplication.is_none() && !self.reconnect()? {
            return Ok(CaptureOutcome::Unchanged);
        }
        let dup = self.duplication.as_ref().unwrap().clone();
        unsafe {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            let res = dup.AcquireNextFrame(0, &mut info, &mut resource);
            if let Err(e) = res {
                if e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                    return Ok(CaptureOutcome::Unchanged);
                }
                if e.code() == DXGI_ERROR_ACCESS_LOST {
                    self.stop();
                    return Ok(CaptureOutcome::Unchanged);
                }
                return Err(format!("AcquireNextFrame: {e}"));
            }
            let result = (|| -> Result<CaptureOutcome, String> {
                if self.captured
                    && (info.LastPresentTime == 0
                        || (info.AccumulatedFrames == 0 && info.TotalMetadataBufferSize == 0))
                {
                    return Ok(CaptureOutcome::Unchanged);
                }
                let Some(res_obj) = resource else {
                    return Ok(CaptureOutcome::Unchanged);
                };
                let texture: ID3D11Texture2D =
                    res_obj.cast().map_err(|e| format!("cast tex: {e}"))?;

                // Validate incoming desktop texture dimensions & format to avoid OOB copies/reads on mode change.
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);
                if desc.Width != self.width
                    || desc.Height != self.height
                    || desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM
                {
                    return Ok(CaptureOutcome::NeedsReconfigure);
                }

                if self.unproven {
                    if self.is_blank_gpu(&texture) {
                        return Ok(CaptureOutcome::Unchanged);
                    }
                    self.unproven = false;
                }

                // Periodically accept a frame even if sparse diff missed a tiny cursor/icon change.
                if verify_changed && self.captured && self.suppressed_since_refresh < 30 {
                    if !self.frame_changed(&texture) {
                        self.suppressed_since_refresh += 1;
                        return Ok(CaptureOutcome::Unchanged);
                    }
                }
                self.suppressed_since_refresh = 0;

                let Some(ref s) = self.surfaces else {
                    return Ok(CaptureOutcome::Unchanged);
                };
                self.context
                    .CopySubresourceRegion(&s.screen, 0, 0, 0, 0, &texture, 0, None);
                self.soften();
                self.captured = true;
                Ok(CaptureOutcome::Fresh)
            })();
            let _ = dup.ReleaseFrame();
            result
        }
    }

    /// Tiny 32x18 GPU reduction pass (2.3 KB readback instead of 14.1 MB full-screen staging copy).
    fn is_blank_gpu(&mut self, picture: &ID3D11Texture2D) -> bool {
        let (diff_rtv, diff_tex, diff_staging) = match &self.surfaces {
            Some(s) => (
                s.diff_rtv.clone(),
                s.diff_tex.clone(),
                s.diff_staging.clone(),
            ),
            None => return false,
        };
        unsafe {
            let mut srv = None;
            if self
                .device
                .CreateShaderResourceView(picture, None, Some(&mut srv))
                .is_err()
            {
                return false;
            }
            let srv = srv.unwrap();
            self.prepare(&self.blank_check.clone(), 32, 18);
            self.pass(&srv, &diff_rtv, ShaderData::default());
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);

            self.context.CopyResource(&diff_staging, &diff_tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&diff_staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .is_err()
            {
                return false;
            }
            let mut blank = true;
            let base = map.pData as *const u8;
            let pitch = map.RowPitch as usize;
            'outer: for y in 0..18usize {
                let row = std::slice::from_raw_parts(base.add(y * pitch), 32 * 4);
                for px in row.chunks_exact(4) {
                    if px[0] != 0 {
                        blank = false;
                        break 'outer;
                    }
                }
            }
            self.context.Unmap(&diff_staging, 0);
            blank
        }
    }

    fn frame_changed(&mut self, new_tex: &ID3D11Texture2D) -> bool {
        let (screen_view, diff_rtv, diff_tex, diff_staging) = match &self.surfaces {
            Some(s) => (
                s.screen_view.clone(),
                s.diff_rtv.clone(),
                s.diff_tex.clone(),
                s.diff_staging.clone(),
            ),
            None => return true,
        };
        unsafe {
            let mut new_srv = None;
            if self
                .device
                .CreateShaderResourceView(new_tex, None, Some(&mut new_srv))
                .is_err()
            {
                return true;
            }
            let new_srv = new_srv.unwrap();
            self.prepare(&self.diff.clone(), 32, 18);
            self.context
                .PSSetShaderResources(1, Some(&[Some(screen_view)]));
            self.pass(&new_srv, &diff_rtv, ShaderData::default());
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.PSSetShaderResources(1, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);

            self.context.CopyResource(&diff_staging, &diff_tex);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&diff_staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .is_err()
            {
                return true;
            }
            let mut changed = false;
            let base = map.pData as *const u8;
            let pitch = map.RowPitch as usize;
            'outer: for y in 0..18usize {
                let row = std::slice::from_raw_parts(base.add(y * pitch), 32 * 4);
                for px in row.chunks_exact(4) {
                    if px[0] > 1 {
                        changed = true;
                        break 'outer;
                    }
                }
            }
            self.context.Unmap(&diff_staging, 0);
            changed
        }
    }

    /// Reads back the last captured desktop image from GPU (used for clean still-mode fallback).
    pub fn readback_screen(&self) -> Option<Vec<u8>> {
        if !self.captured {
            return None;
        }
        let s = self.surfaces.as_ref()?;
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            s.screen.GetDesc(&mut desc);
            desc.MipLevels = 1;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .ok()?;
            let staging = staging?;
            self.context
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, &s.screen, 0, None);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .ok()?;
            let mut out = vec![0u8; (self.width * self.height * 4) as usize];
            let src = map.pData as *const u8;
            let row = (self.width * 4) as usize;
            for y in 0..self.height as usize {
                let sl = std::slice::from_raw_parts(src.add(y * map.RowPitch as usize), row);
                out[y * row..(y + 1) * row].copy_from_slice(sl);
            }
            self.context.Unmap(&staging, 0);
            Some(out)
        }
    }

    fn reconnect(&mut self) -> Result<bool, String> {
        if let Some(at) = self.retry_at {
            if Instant::now() < at {
                return Ok(false);
            }
        }
        self.retry_at = Some(Instant::now() + Duration::from_millis(500));
        unsafe {
            match self.output.DuplicateOutput(&self.device) {
                Ok(dup) => {
                    self.duplication = Some(dup);
                    self.unproven = true;
                    Ok(true)
                }
                Err(e) if e.code() == E_ACCESSDENIED || e.code() == DXGI_ERROR_ACCESS_LOST => {
                    Ok(false)
                }
                Err(e) => Err(format!("DuplicateOutput reconnect: {e}")),
            }
        }
    }

    fn soften(&mut self) {
        let Some(ref s) = self.surfaces else {
            return;
        };
        let screen_view = s.screen_view.clone();
        let sv0 = s.small_view[0].clone();
        let sv2 = s.small_view[2].clone();
        let st0 = s.small_target[0].clone();
        let st1 = s.small_target[1].clone();
        let st2 = s.small_target[2].clone();

        let sw = self.small_width;
        let sh = self.small_height;
        self.prepare(&self.downsample.clone(), sw, sh);
        self.pass(
            &screen_view,
            &st0,
            ShaderData {
                a: 1.0 / self.width as f32,
                b: 1.0 / self.height as f32,
                ..Default::default()
            },
        );

        self.prepare(&self.blur.clone(), sw, sh);
        unsafe {
            self.context
                .PSSetConstantBuffers(1, Some(&[Some(self.sharp_kernel_cb.clone())]));
        }
        self.pass(
            &sv0,
            &st2,
            ShaderData {
                a: 1.0 / sw as f32,
                c: self.sharp_taps as f32,
                ..Default::default()
            },
        );
        self.pass(
            &sv2,
            &st0,
            ShaderData {
                b: 1.0 / sh as f32,
                c: self.sharp_taps as f32,
                ..Default::default()
            },
        );
        unsafe {
            self.context
                .PSSetConstantBuffers(1, Some(&[Some(self.soft_kernel_cb.clone())]));
        }
        self.pass(
            &sv0,
            &st2,
            ShaderData {
                a: 1.0 / sw as f32,
                c: self.soft_taps as f32,
                ..Default::default()
            },
        );
        self.pass(
            &sv2,
            &st1,
            ShaderData {
                b: 1.0 / sh as f32,
                c: self.soft_taps as f32,
                ..Default::default()
            },
        );
    }

    fn prepare(&mut self, shader: &ID3D11PixelShader, width: u32, height: u32) {
        unsafe {
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vertex, None);
            self.context.PSSetShader(shader, None);
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            self.context.OMSetBlendState(None, None, u32::MAX);
            let vp = D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            self.context.RSSetViewports(Some(&[vp]));
            self.pass_width = width;
            self.pass_height = height;
        }
    }

    fn pass(
        &self,
        from: &ID3D11ShaderResourceView,
        to: &ID3D11RenderTargetView,
        mut data: ShaderData,
    ) {
        data.screen_width = self.pass_width as f32;
        data.screen_height = self.pass_height as f32;
        unsafe {
            self.context.UpdateSubresource(
                &self.constants,
                0,
                None,
                &data as *const ShaderData as _,
                0,
                0,
            );
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context
                .OMSetRenderTargets(Some(&[Some(to.clone())]), None);
            self.context
                .PSSetShaderResources(0, Some(&[Some(from.clone())]));
            self.context.Draw(3, 0);
        }
    }

    /// Uploads a BGRA CPU screenshot into `screen` and softens it so frame 0 is ready immediately.
    pub fn show(&mut self, bgra: &[u8], stride: u32) -> Result<(), String> {
        self.ensure_surfaces()?;
        if let Some(ref s) = self.surfaces {
            unsafe {
                self.context
                    .UpdateSubresource(&s.screen, 0, None, bgra.as_ptr() as _, stride, 0);
            }
        }
        self.soften();
        self.captured = true;
        Ok(())
    }

    /// Composes the blurred background + optional dim tint + all liquid-glass shapes onto `target_view`.
    pub fn compose_to(
        &mut self,
        target_view: &ID3D11RenderTargetView,
        shapes: &[GlassShape],
        density: f32,
        amount: f32,
        dim_alpha: f32,
    ) {
        if !self.captured {
            return;
        }
        let Some(ref s) = self.surfaces else {
            return;
        };
        let screen_view = s.screen_view.clone();
        let sv0 = s.small_view[0].clone();
        let sv1 = s.small_view[1].clone();

        let w = self.width;
        let h = self.height;
        self.prepare(&self.background.clone(), w, h);
        unsafe {
            self.context
                .PSSetShaderResources(1, Some(&[Some(screen_view)]));
        }
        self.pass(
            &sv1,
            target_view,
            ShaderData {
                d: dim_alpha,
                amount,
                ..Default::default()
            },
        );
        unsafe {
            self.context.PSSetShaderResources(1, Some(&[None]));
            self.context.PSSetShader(&self.glass, None);
            self.context
                .OMSetBlendState(&self.blend, None, u32::MAX);
        }
        for shape in shapes {
            let vp = D3D11_VIEWPORT {
                TopLeftX: shape.x - 1.0,
                TopLeftY: shape.y - 1.0,
                Width: shape.width + 2.0,
                Height: shape.height + 2.0,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            };
            unsafe {
                self.context.RSSetViewports(Some(&[vp]));
            }
            self.pass(
                &sv0,
                target_view,
                ShaderData {
                    x: shape.x,
                    y: shape.y,
                    width: shape.width,
                    height: shape.height,
                    a: shape.radius,
                    b: shape.bevel,
                    c: density,
                    amount,
                    ..Default::default()
                },
            );
        }
        unsafe {
            self.context.PSSetShaderResources(0, Some(&[None]));
            self.context.OMSetRenderTargets(None, None);
        }
    }

    /// Renders a wallpaper + glass shapes offscreen and returns BGRA pixels (`--gputest`).
    pub fn preview(
        &mut self,
        wallpaper_bgra: &[u8],
        shapes: &[GlassShape],
        density: f32,
    ) -> Result<Vec<u8>, String> {
        self.show(wallpaper_bgra, self.width * 4)?;
        unsafe {
            let target = make_texture(
                &self.device,
                self.width,
                self.height,
                1,
                (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                0,
            )?;
            let mut rtv = None;
            self.device
                .CreateRenderTargetView(&target, None, Some(&mut rtv))
                .map_err(|e| format!("CreateRTV preview: {e}"))?;
            let rtv = rtv.unwrap();
            self.compose_to(&rtv, shapes, density, 1.0, 0.0);

            let mut desc = D3D11_TEXTURE2D_DESC::default();
            target.GetDesc(&mut desc);
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| format!("CreateTexture2D staging: {e}"))?;
            let staging = staging.unwrap();
            self.context.CopyResource(&staging, &target);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .map_err(|e| format!("Map: {e}"))?;
            let mut out = vec![0u8; (self.width * self.height * 4) as usize];
            let src = map.pData as *const u8;
            let row_bytes = (self.width * 4) as usize;
            for y in 0..self.height as usize {
                let s = std::slice::from_raw_parts(src.add(y * map.RowPitch as usize), row_bytes);
                out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(s);
            }
            self.context.Unmap(&staging, 0);
            Ok(out)
        }
    }

    /// Average HSL lightness of what was captured, matching C# `Color.GetBrightness()`.
    pub fn captured_brightness(&self) -> f64 {
        let Some(ref s) = self.surfaces else {
            return -1.0;
        };
        unsafe {
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            s.screen.GetDesc(&mut desc);
            desc.MipLevels = 1;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            if self
                .device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .is_err()
            {
                return -1.0;
            }
            let staging = staging.unwrap();
            self.context
                .CopySubresourceRegion(&staging, 0, 0, 0, 0, &s.screen, 0, None);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))
                .is_err()
            {
                return -1.0;
            }
            let base = map.pData as *const u8;
            let pitch = map.RowPitch as usize;
            let mut sum = 0.0;
            let mut n = 0usize;
            for y in (0..self.height as usize).step_by(16) {
                for x in (0..self.width as usize).step_by(16) {
                    let p = base.add(y * pitch + x * 4);
                    let b = *p as f64 / 255.0;
                    let g = *p.add(1) as f64 / 255.0;
                    let r = *p.add(2) as f64 / 255.0;
                    let max = r.max(g).max(b);
                    let min = r.min(g).min(b);
                    sum += (max + min) * 0.5;
                    n += 1;
                }
            }
            self.context.Unmap(&staging, 0);
            if n > 0 {
                sum / n as f64
            } else {
                -1.0
            }
        }
    }
}

fn make_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
    mips: u32,
    bind: u32,
    misc: u32,
) -> Result<ID3D11Texture2D, String> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: mips,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind,
        CPUAccessFlags: 0,
        MiscFlags: misc,
    };
    unsafe {
        let mut tex = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut tex))
            .map_err(|e| format!("CreateTexture2D: {e}"))?;
        Ok(tex.unwrap())
    }
}
