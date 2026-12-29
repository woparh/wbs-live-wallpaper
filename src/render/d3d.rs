//! Direct3D 11: swap chain на окно-хост, текстура кадров BGRA, полноэкранный
//! треугольник с cover/contain-раскладкой.

use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_FORMAT_B8G8R8X8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGIOutput, IDXGISwapChain, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

use super::mf::{Frame, FrameData};
use crate::state::PreviewImage;

const SHADER_SRC: &str = r#"
// gScale: множители UV (раскладка кадра на экране).
// gFx:    x — яркость (−1..1), y — контраст (0..2), z — насыщенность (0..2), w — оттенок (радианы).
// gFx2:   x — резкость (0..1.5), y/z — размер одного текселя кадра по UV, w — резерв.
cbuffer Params : register(b0) {
    float2 gScale;
    float2 gPad;
    float4 gFx;
    float4 gFx2;
};
struct VSOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VSOut VSMain(uint id : SV_VertexID) {
    VSOut o;
    float2 p = float2(float((id << 1) & 2u), float(id & 2u));
    o.uv = p;
    o.pos = float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
    return o;
}
Texture2D gTex : register(t0);
SamplerState gSmp : register(s0);
float3 Grade(float3 c) {
    c += gFx.x;
    c = (c - 0.5) * gFx.y + 0.5;
    float l = dot(c, float3(0.2126, 0.7152, 0.0722));
    c = lerp(float3(l, l, l), c, gFx.z);
    float cs = cos(gFx.w), sn = sin(gFx.w);
    float3x3 m = float3x3(
        0.213 + cs * 0.787 - sn * 0.213, 0.715 - cs * 0.715 - sn * 0.715, 0.072 - cs * 0.072 + sn * 0.928,
        0.213 - cs * 0.213 + sn * 0.143, 0.715 + cs * 0.285 + sn * 0.140, 0.072 - cs * 0.072 - sn * 0.283,
        0.213 - cs * 0.213 - sn * 0.787, 0.715 - cs * 0.715 + sn * 0.715, 0.072 + cs * 0.928 + sn * 0.072);
    return mul(m, c);
}
float4 PSMain(VSOut i) : SV_Target {
    float2 uv = (i.uv - 0.5) * gScale + 0.5;
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) return float4(0.0, 0.0, 0.0, 1.0);
    float3 c = gTex.Sample(gSmp, uv).rgb;
    if (gFx2.x > 0.001) {
        float2 t = float2(gFx2.y, gFx2.z);
        float3 l = gTex.Sample(gSmp, uv - float2(t.x, 0.0)).rgb;
        float3 r = gTex.Sample(gSmp, uv + float2(t.x, 0.0)).rgb;
        float3 u = gTex.Sample(gSmp, uv - float2(0.0, t.y)).rgb;
        float3 d = gTex.Sample(gSmp, uv + float2(0.0, t.y)).rgb;
        float3 blur = (l + r + u + d) * 0.25;
        c = c + (c - blur) * gFx2.x;
    }
    c = saturate(Grade(c));
    return float4(c, 1.0);
}
"#;

struct VideoTexture {
    texture: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
    format: DXGI_FORMAT,
}

/// DirectComposition-дерево окна: swap chain выводится визуалом DWM, а не
/// BitBlt/redirection-поверхностью окна. Нужно, чтобы обновления кадров
/// доходили до экрана, когда окно-хост находится под прозрачным слоем
/// оболочки (RustyFiles/GPUI): обычную поверхность окна под ним DWM
/// перестаёт перекомпоновывать (окклюзия), и картинка застывает.
#[allow(dead_code)]
struct Composition {
    device: IDCompositionDevice,
    target: IDCompositionTarget,
    visual: IDCompositionVisual,
}

pub struct D3DRenderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap: IDXGISwapChain,
    composition: Option<Composition>,
    rtv: Option<ID3D11RenderTargetView>,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    cbuf: ID3D11Buffer,
    video: Option<VideoTexture>,
    width: u32,
    height: u32,
}

fn compile(src: &[u8], entry: &[u8], target: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let mut blob: Option<ID3DBlob> = None;
        let mut errors: Option<ID3DBlob> = None;
        let result = D3DCompile(
            src.as_ptr() as *const core::ffi::c_void,
            src.len(),
            None,
            None,
            None,
            PCSTR(entry.as_ptr()),
            PCSTR(target.as_ptr()),
            0,
            0,
            &mut blob,
            Some(&mut errors),
        );
        if let Err(e) = result {
            let detail = errors
                .as_ref()
                .map(|b| {
                    let p = b.GetBufferPointer() as *const u8;
                    let n = b.GetBufferSize();
                    String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned()
                })
                .unwrap_or_default();
            return Err(format!("D3DCompile: {e} {detail}"));
        }
        let blob = blob.ok_or("D3DCompile: пустой результат")?;
        let ptr = blob.GetBufferPointer() as *const u8;
        let len = blob.GetBufferSize();
        Ok(std::slice::from_raw_parts(ptr, len).to_vec())
    }
}

impl D3DRenderer {
    pub fn new(hwnd: HWND, width: u32, height: u32) -> Result<Self, String> {
        let width = width.max(1);
        let height = height.max(1);
        let features = [D3D_FEATURE_LEVEL_11_0];
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        let mut level = D3D_FEATURE_LEVEL::default();

        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                // BGRA — для swap chain и текстур; VIDEO_SUPPORT — для DXVA и
                // GPU-конвертации кадров силами Media Foundation.
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&features),
                D3D11_SDK_VERSION,
                Some(&mut device),
                Some(&mut level),
                Some(&mut context),
            )
            .map_err(|e| format!("D3D11CreateDevice: {e}"))?;
        }
        let device = device.ok_or("D3D11: устройство не создано")?;
        let context = context.ok_or("D3D11: контекст не создан")?;

        // Композиционная flip-модель: swap chain создаётся не для HWND, а для
        // DirectComposition-визуала окна. Обычная (BitBlt или HWND-flip) swap
        // chain под прозрачным слоем оболочки (RustyFiles: окно иконок GPUI с
        // WS_EX_NOREDIRECTIONBITMAP на весь экран) считается DWM окклюдированной:
        // окно рендерит новые кадры, а на рабочем столе остаётся застывший.
        // Present в composition swap chain идёт прямо в дерево композиции DWM
        // и такой окклюзией не отбрасывается.
        let (swap, composition) = unsafe {
            let dxgi_device: IDXGIDevice =
                device.cast().map_err(|e| format!("IDXGIDevice: {e}"))?;
            let adapter = dxgi_device
                .GetAdapter()
                .map_err(|e| format!("IDXGIDevice::GetAdapter: {e}"))?;
            let factory: IDXGIFactory2 = adapter
                .GetParent()
                .map_err(|e| format!("IDXGIAdapter::GetParent: {e}"))?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap: IDXGISwapChain = factory
                .CreateSwapChainForComposition(&device, &desc, None::<&IDXGIOutput>)
                .map_err(|e| format!("CreateSwapChainForComposition: {e}"))?
                .into();
            let composition_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)
                .map_err(|e| format!("DCompositionCreateDevice: {e}"))?;
            let target = composition_device
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| format!("CreateTargetForHwnd: {e}"))?;
            let visual = composition_device
                .CreateVisual()
                .map_err(|e| format!("CreateVisual: {e}"))?;
            visual
                .SetContent(&swap)
                .map_err(|e| format!("IDCompositionVisual::SetContent: {e}"))?;
            target
                .SetRoot(&visual)
                .map_err(|e| format!("IDCompositionTarget::SetRoot: {e}"))?;
            composition_device
                .Commit()
                .map_err(|e| format!("IDCompositionDevice::Commit: {e}"))?;
            (
                swap,
                Composition {
                    device: composition_device,
                    target,
                    visual,
                },
            )
        };

        let vs_code = compile(SHADER_SRC.as_bytes(), b"VSMain\0", b"vs_4_0\0")?;
        let ps_code = compile(SHADER_SRC.as_bytes(), b"PSMain\0", b"ps_4_0\0")?;

        unsafe {
            let mut vs: Option<ID3D11VertexShader> = None;
            device
                .CreateVertexShader(&vs_code, None, Some(&mut vs))
                .map_err(|e| format!("CreateVertexShader: {e}"))?;
            let mut ps: Option<ID3D11PixelShader> = None;
            device
                .CreatePixelShader(&ps_code, None, Some(&mut ps))
                .map_err(|e| format!("CreatePixelShader: {e}"))?;

            let sampler_desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                BorderColor: [0.0; 4],
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
            };
            let mut sampler: Option<ID3D11SamplerState> = None;
            device
                .CreateSamplerState(&sampler_desc, Some(&mut sampler))
                .map_err(|e| format!("CreateSamplerState: {e}"))?;

            let cb_desc = D3D11_BUFFER_DESC {
                // float2 gScale + float2 gPad + float4 gFx + float4 gFx2 = 48 байт.
                ByteWidth: 48,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuf: Option<ID3D11Buffer> = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cbuf))
                .map_err(|e| format!("CreateBuffer: {e}"))?;

            let mut renderer = Self {
                device: device.clone(),
                context: context.clone(),
                swap,
                composition: Some(composition),
                rtv: None,
                vs: vs.ok_or("CreateVertexShader: пустой шейдер")?,
                ps: ps.ok_or("CreatePixelShader: пустой шейдер")?,
                sampler: sampler.ok_or("CreateSamplerState: пустой сэмплер")?,
                cbuf: cbuf.ok_or("CreateBuffer: пустой буфер")?,
                video: None,
                width,
                height,
            };
            renderer.create_rtv()?;
            Ok(renderer)
        }
    }

    fn create_rtv(&mut self) -> Result<(), String> {
        unsafe {
            let backbuffer: ID3D11Texture2D = self
                .swap
                .GetBuffer(0)
                .map_err(|e| format!("GetBuffer: {e}"))?;
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            self.device
                .CreateRenderTargetView(&backbuffer, None, Some(&mut rtv))
                .map_err(|e| format!("CreateRenderTargetView: {e}"))?;
            self.rtv = Some(rtv.ok_or("CreateRenderTargetView: пустой результат")?);
        }
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return Ok(());
        }
        unsafe {
            self.rtv = None;
            self.swap
                .ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )
                .map_err(|e| format!("ResizeBuffers: {e}"))?;
            if let Some(composition) = &self.composition {
                // В composition-режиме размеры визуала берутся из нового swap chain.
                composition
                    .device
                    .Commit()
                    .map_err(|e| format!("IDCompositionDevice::Commit: {e}"))?;
            }
            self.width = width;
            self.height = height;
            self.create_rtv()?;
        }
        Ok(())
    }

    fn ensure_video_texture(
        &mut self,
        width: u32,
        height: u32,
        format: DXGI_FORMAT,
    ) -> Result<(), String> {
        if let Some(v) = &self.video {
            if v.width == width && v.height == height && v.format == format {
                return Ok(());
            }
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            // DEFAULT: кадр попадает в текстуру на GPU (CopySubresourceRegion из
            // DXGI-текстуры MF) без Map/чтения из видеопамяти процессором.
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut texture: Option<ID3D11Texture2D> = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))
                .map_err(|e| format!("CreateTexture2D: {e}"))?;
            let texture = texture.ok_or("CreateTexture2D: пустой результат")?;
            let mut srv: Option<ID3D11ShaderResourceView> = None;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut srv))
                .map_err(|e| format!("CreateShaderResourceView: {e}"))?;
            self.video = Some(VideoTexture {
                texture,
                srv: srv.ok_or("CreateShaderResourceView: пустой результат")?,
                width,
                height,
                format,
            });
        }
        Ok(())
    }

    /// Загрузить кадр в текстуру видео: GPU-кадр копируется на видеокарте,
    /// CPU-кадр (фолбэк) — из системной памяти.
    pub fn upload_frame(&mut self, frame: &Frame) -> Result<(), String> {
        // GPU-кадр копируется только в текстуру того же формата (обычно B8G8R8X8_UNORM),
        // CPU-кадр приходит в BGRA (B8G8R8A8_UNORM).
        let format = frame.gpu_format().unwrap_or(DXGI_FORMAT_B8G8R8A8_UNORM);
        self.ensure_video_texture(frame.width, frame.height, format)?;
        let video = self.video.as_ref().ok_or("Видео-текстура не создана")?;
        unsafe {
            match &frame.data {
                FrameData::Gpu {
                    texture,
                    subresource,
                } => {
                    let region = D3D11_BOX {
                        left: 0,
                        top: 0,
                        front: 0,
                        right: frame.width,
                        bottom: frame.height,
                        back: 1,
                    };
                    self.context.CopySubresourceRegion(
                        &video.texture,
                        0,
                        0,
                        0,
                        0,
                        texture,
                        *subresource,
                        Some(&region),
                    );
                }
                FrameData::Cpu(data) => {
                    let row_bytes = frame.width as usize * 4;
                    if data.len() < row_bytes * frame.height as usize {
                        return Err("Кадр меньше ожидаемого размера".into());
                    }
                    self.context.UpdateSubresource(
                        &video.texture,
                        0,
                        None,
                        data.as_ptr() as *const core::ffi::c_void,
                        row_bytes as u32,
                        0,
                    );
                }
            }
        }
        Ok(())
    }

    pub fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// Причина потери устройства Direct3D11 (DEVICE_REMOVED / RESET / HUNG).
    /// После сна, сброса драйвера или TDR Present возвращает ошибку, и без
    /// пересоздания рендерера окно обоев навсегда остаётся чёрным.
    pub fn lost_reason(&self) -> Option<String> {
        unsafe {
            self.device
                .GetDeviceRemovedReason()
                .err()
                .map(|e| e.to_string())
        }
    }

    /// Уменьшенное превью из GPU-текстуры кадра (BGRA → RGBA, шаг 2 для HD).
    pub fn preview_from_texture(
        &self,
        texture: &ID3D11Texture2D,
        subresource: u32,
        width: u32,
        height: u32,
    ) -> Result<PreviewImage, String> {
        if width == 0 || height == 0 {
            return Err("Кадр нулевого размера".into());
        }
        // Staging-текстура должна быть того же формата, что и GPU-кадр MF
        // (обычно B8G8R8X8_UNORM; CPU-путь даёт B8G8R8A8_UNORM).
        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut src_desc) };
        let format = match src_desc.Format {
            DXGI_FORMAT_B8G8R8A8_UNORM | DXGI_FORMAT_B8G8R8X8_UNORM => src_desc.Format,
            other => return Err(format!("Превью: неожиданный формат GPU-кадра {other:?}")),
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        unsafe {
            let mut staging: Option<ID3D11Texture2D> = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| format!("CreateTexture2D(preview): {e}"))?;
            let staging = staging.ok_or("staging texture (preview)")?;
            let region = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: width,
                bottom: height,
                back: 1,
            };
            self.context.CopySubresourceRegion(
                &staging,
                0,
                0,
                0,
                0,
                texture,
                subresource,
                Some(&region),
            );
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map(preview): {e}"))?;
            let step: usize = if width >= 1280 { 2 } else { 1 };
            let w = (width as usize / step).max(1);
            let h = (height as usize / step).max(1);
            let fw = width as usize;
            let row_bytes = fw * 4;
            let base = mapped.pData as *const u8;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for y in 0..h {
                let sy = (y * step).min(height as usize - 1);
                let row =
                    std::slice::from_raw_parts(base.add(sy * mapped.RowPitch as usize), row_bytes);
                for x in 0..w {
                    let sx = (x * step).min(fw - 1);
                    let i = sx * 4;
                    rgba.extend_from_slice(&[row[i + 2], row[i + 1], row[i], 255]);
                }
            }
            self.context.Unmap(&staging, 0);
            Ok(PreviewImage {
                width: w as u32,
                height: h as u32,
                rgba,
            })
        }
    }

    /// Нарисовать текущий кадр с множителями UV и фильтрами (`fx`, `fx2` из
    /// `Effects::shader_params`) и показать на экране. `texel` — размер текстуры кадра.
    pub fn render(
        &mut self,
        uv_scale: (f32, f32),
        fx: ([f32; 4], [f32; 4]),
        texel: (f32, f32),
    ) -> Result<(), String> {
        let rtv = self.rtv.as_ref().ok_or("Render target не создан")?.clone();
        let mut params: [f32; 12] = [0.0; 12];
        params[0] = uv_scale.0;
        params[1] = uv_scale.1;
        params[4..8].copy_from_slice(&fx.0);
        params[8..12].copy_from_slice(&fx.1);
        // Размер текселя нужен только для резкости (fx2.y, fx2.z).
        params[9] = texel.0;
        params[10] = texel.1;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: self.width as f32,
            Height: self.height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            self.context.UpdateSubresource(
                &self.cbuf,
                0,
                None,
                params.as_ptr() as *const core::ffi::c_void,
                0,
                0,
            );
            self.context
                .ClearRenderTargetView(&rtv, &[0.0, 0.0, 0.0, 1.0]);
            self.context.OMSetRenderTargets(Some(&[Some(rtv)]), None);
            self.context.RSSetViewports(Some(&[viewport]));
            self.context
                .IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            self.context
                .VSSetConstantBuffers(0, Some(&[Some(self.cbuf.clone())]));
            self.context
                .PSSetConstantBuffers(0, Some(&[Some(self.cbuf.clone())]));
            if let Some(video) = &self.video {
                self.context
                    .PSSetShaderResources(0, Some(&[Some(video.srv.clone())]));
            }
            self.context
                .PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            self.context.Draw(3, 0);
            let present = self.swap.Present(1, DXGI_PRESENT(0));
            if present.is_err() {
                return Err(match self.lost_reason() {
                    Some(r) => format!("устройство Direct3D потеряно: {r}"),
                    None => format!("Present: {present:?}"),
                });
            }
        }
        // В flip-модели после Present буферы меняются ролями: RenderTargetView
        // нужно заново привязать к новому backbuffer (буфер 0).
        self.rtv = None;
        self.create_rtv()?;
        Ok(())
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Отладочная проверка: сохранить текущий backbuffer swap chain в PNG.
    pub fn save_backbuffer(&self, path: &std::path::Path) -> Result<(), String> {
        unsafe {
            let back: ID3D11Texture2D = self
                .swap
                .GetBuffer(0)
                .map_err(|e| format!("GetBuffer: {e}"))?;
            let desc = D3D11_TEXTURE2D_DESC {
                Width: self.width,
                Height: self.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| format!("CreateTexture2D(staging): {e}"))?;
            let staging = staging.ok_or("staging texture")?;
            self.context.CopyResource(&staging, &back);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Map(staging): {e}"))?;
            let w = self.width as usize;
            let h = self.height as usize;
            let mut rgba = vec![0u8; w * h * 4];
            let base = mapped.pData as *const u8;
            for y in 0..h {
                let row = std::slice::from_raw_parts(base.add(y * mapped.RowPitch as usize), w * 4);
                for x in 0..w {
                    let i = x * 4;
                    let o = (y * w + x) * 4;
                    rgba[o] = row[i + 2];
                    rgba[o + 1] = row[i + 1];
                    rgba[o + 2] = row[i];
                    rgba[o + 3] = 255;
                }
            }
            self.context.Unmap(&staging, 0);
            let file = std::fs::File::create(path).map_err(|e| format!("create png: {e}"))?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
            writer
                .write_image_data(&rgba)
                .map_err(|e| format!("png data: {e}"))?;
        }
        Ok(())
    }
}
