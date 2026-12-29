//! Декодирование видео через Media Foundation SourceReader.
//!
//! Основной путь — GPU: SourceReader получает D3D11 device manager, аппаратно
//! декодирует H.264/HEVC (DXVA) и конвертирует NV12 → RGB32 силами Video
//! Processor MFT на видеокарте. Кадр приходит как DXGI-текстура и копируется
//! в нашу текстуру уже на GPU — без программной конвертации и копий через RAM.
//!
//! Если GPU-путь недоступен (драйвер, кодек, окружение), используется прежний
//! CPU-путь: SourceReader отдаёт RGB32 в системной памяти, кадр копируется в Vec.
//! Звук отключён на уровне выбора потоков: включён только первый видео-поток.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11Multithread, ID3D11Texture2D, D3D11_TEXTURE2D_DESC,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToUInt64};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// Однократный запуск Media Foundation в потоке рендера (MTA).
pub fn ensure_media_foundation() -> Result<(), String> {
    static RESULT: OnceLock<Result<(), String>> = OnceLock::new();
    RESULT
        .get_or_init(|| unsafe {
            // RPC_E_CHANGED_MODE не мешает работе: COM уже инициализирован в другом режиме.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(|e| format!("MFStartup: {e}"))
        })
        .clone()
}

/// DXGI device manager для Media Foundation: общий для всех читателей видео.
#[derive(Clone)]
pub struct GpuContext {
    manager: IMFDXGIDeviceManager,
}

impl GpuContext {
    pub fn new(device: &ID3D11Device) -> Result<Self, String> {
        unsafe {
            // MF обращается к устройству из своих потоков: включаем защиту D3D11 multithread.
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }
            let mut token: u32 = 0;
            let mut manager: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)
                .map_err(|e| format!("MFCreateDXGIDeviceManager: {e}"))?;
            let manager = manager.ok_or("MFCreateDXGIDeviceManager: пустой результат")?;
            manager
                .ResetDevice(device, token)
                .map_err(|e| format!("IMFDXGIDeviceManager::ResetDevice: {e}"))?;
            Ok(Self { manager })
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
}

impl VideoInfo {
    #[allow(dead_code)] // соотношение сторон кадра: используется тестами и пригодится рендеру
    pub fn aspect(&self) -> f32 {
        if self.height == 0 {
            16.0 / 9.0
        } else {
            self.width as f32 / self.height as f32
        }
    }
}

/// Откуда взять пиксели кадра.
pub enum FrameData {
    /// Текстура на GPU (обычно RGB32/BGRA от MF Video Processor): копируется
    /// в текстуру рендера через `CopySubresourceRegion`.
    Gpu {
        texture: ID3D11Texture2D,
        subresource: u32,
    },
    /// Кадр в BGRA (top-down, строки плотно упакованы) в системной памяти.
    Cpu(Vec<u8>),
}

/// Кадр видео.
pub struct Frame {
    pub data: FrameData,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// Формат DXGI-текстуры для GPU-кадра (None для CPU-кадра).
    pub fn gpu_format(&self) -> Option<DXGI_FORMAT> {
        match &self.data {
            FrameData::Gpu { texture, .. } => {
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                unsafe { texture.GetDesc(&mut desc) };
                Some(desc.Format)
            }
            FrameData::Cpu(_) => None,
        }
    }
}

pub struct VideoReader {
    reader: IMFSourceReader,
    info: VideoInfo,
    stride: i32,
    gpu: bool,
}

impl VideoReader {
    /// Открыть видео. Если передан `gpu`, сначала пробуется GPU-путь (DXVA +
    /// GPU-конвертация), при неудаче — CPU-путь.
    pub fn open(path: &Path, gpu: Option<&GpuContext>) -> Result<Self, String> {
        ensure_media_foundation()?;
        if let Some(g) = gpu {
            match Self::open_inner(path, Some(g)) {
                Ok(vr) => return Ok(vr),
                Err(e) => crate::log::warn(&format!(
                    "MF GPU-путь недоступен ({e}), используется CPU-путь"
                )),
            }
        }
        Self::open_inner(path, None)
    }

    fn open_inner(path: &Path, gpu: Option<&GpuContext>) -> Result<Self, String> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4).map_err(|e| format!("MFCreateAttributes: {e}"))?;
            let attrs = attrs.ok_or("MFCreateAttributes: пустой результат")?;
            if let Some(g) = gpu {
                // GPU-путь: аппаратные MFT (DXVA-декодер) + Video Processor MFT
                // (конвертация NV12 → RGB32 на видеокарте). Базовый
                // ENABLE_VIDEO_PROCESSING здесь не включаем: с advanced-режимом
                // он несовместим (SetCurrentMediaType возвращает E_INVALIDARG).
                attrs
                    .SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)
                    .map_err(|e| format!("hardware transforms: {e}"))?;
                attrs
                    .SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)
                    .map_err(|e| format!("advanced video processing: {e}"))?;
                attrs
                    .SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &g.manager)
                    .map_err(|e| format!("D3D manager: {e}"))?;
            } else {
                // CPU-путь: конвертация кадров в RGB32 силами Media Foundation.
                let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
            }

            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs)
                .map_err(|e| format!("Не удалось открыть видео: {e}"))?;

            // Только первый видео-поток; аудио и остальные дорожки отключены.
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(|e| format!("SetStreamSelection(all): {e}"))?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, true)
                .map_err(|e| format!("SetStreamSelection(video): {e}"))?;

            let media_type = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
            media_type
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .map_err(|e| format!("MF_MT_MAJOR_TYPE: {e}"))?;
            media_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .map_err(|e| format!("MF_MT_SUBTYPE: {e}"))?;
            reader
                .SetCurrentMediaType(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    None,
                    &media_type,
                )
                .map_err(|e| format!("Не удалось включить декодирование видео: {e}"))?;

            let mut vr = Self {
                reader,
                info: VideoInfo {
                    width: 0,
                    height: 0,
                    fps: 24.0,
                    duration_s: 0.0,
                },
                stride: 0,
                gpu: gpu.is_some(),
            };
            vr.refresh_media_type()?;

            if let Ok(mut pv) = vr
                .reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            {
                if let Ok(v) = PropVariantToUInt64(&pv) {
                    vr.info.duration_s = v as f64 / 1e7;
                }
                let _ = PropVariantClear(&mut pv);
            }
            Ok(vr)
        }
    }

    pub fn info(&self) -> VideoInfo {
        self.info
    }

    /// true, если читатель открыт в GPU-режиме (D3D manager).
    pub fn is_gpu(&self) -> bool {
        self.gpu
    }

    fn refresh_media_type(&mut self) -> Result<(), String> {
        unsafe {
            let mt = self
                .reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .map_err(|e| format!("GetCurrentMediaType: {e}"))?;
            let size = mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let width = (size >> 32) as u32;
            let height = (size & 0xffff_ffff) as u32;
            if width == 0 || height == 0 {
                return Err("Видео без размера кадра".into());
            }
            let rate = mt.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            let num = (rate >> 32) as u32;
            let den = (rate & 0xffff_ffff) as u32;
            let fps = if num > 0 && den > 0 {
                num as f64 / den as f64
            } else {
                24.0
            };
            let raw_stride = mt
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .map(|v| v as i32)
                .unwrap_or(0);
            self.info.width = width;
            self.info.height = height;
            self.info.fps = fps.clamp(1.0, 240.0);
            self.stride = if raw_stride == 0 {
                (width * 4) as i32
            } else {
                raw_stride
            };
            Ok(())
        }
    }

    /// Следующий кадр; `Ok(None)` означает конец файла.
    pub fn read_frame(&mut self) -> Result<Option<Frame>, String> {
        unsafe {
            loop {
                let mut flags: u32 = 0;
                let mut sample: Option<IMFSample> = None;
                self.reader
                    .ReadSample(
                        MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .map_err(|e| format!("ReadSample: {e}"))?;

                if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    return Ok(None);
                }
                if flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                    self.refresh_media_type()?;
                }
                let Some(sample) = sample else { continue };

                // GPU-кадр: DXGI-текстура от Media Foundation.
                if let Ok(buffer) = sample.GetBufferByIndex(0) {
                    if let Ok(dxgi) = buffer.cast::<IMFDXGIBuffer>() {
                        let subresource = dxgi.GetSubresourceIndex().unwrap_or(0);
                        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
                        if dxgi.GetResource(&ID3D11Texture2D::IID, &mut ptr).is_ok()
                            && !ptr.is_null()
                        {
                            let texture = ID3D11Texture2D::from_raw(ptr);
                            return Ok(Some(Frame {
                                data: FrameData::Gpu {
                                    texture,
                                    subresource,
                                },
                                width: self.info.width,
                                height: self.info.height,
                            }));
                        }
                    }

                    // CPU-кадр: копия из системной памяти.
                    let buffer = sample
                        .ConvertToContiguousBuffer()
                        .map_err(|e| format!("ConvertToContiguousBuffer: {e}"))?;
                    let len = buffer
                        .GetCurrentLength()
                        .map_err(|e| format!("GetCurrentLength: {e}"))?
                        as usize;
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    buffer
                        .Lock(&mut ptr, None, None)
                        .map_err(|e| format!("Lock: {e}"))?;
                    let copied = self.copy_out(ptr, len);
                    let _ = buffer.Unlock();
                    return copied.map(Some);
                }
                return Err("буфер кадра недоступен".into());
            }
        }
    }

    fn copy_out(&self, ptr: *mut u8, len: usize) -> Result<Frame, String> {
        let w = self.info.width as usize;
        let h = self.info.height as usize;
        let row = w * 4;
        let abs_stride = self.stride.unsigned_abs() as usize;
        let needed = abs_stride
            .saturating_mul(h.saturating_sub(1))
            .saturating_add(row);
        if ptr.is_null() || w == 0 || h == 0 || abs_stride < row || len < needed {
            return Err(format!(
                "Буфер кадра меньше ожидаемого: len={len}, stride={}, {w}x{h}",
                self.stride
            ));
        }
        let src = unsafe { std::slice::from_raw_parts(ptr, len) };
        let mut data = vec![0u8; row * h];
        for y in 0..h {
            let sy = if self.stride < 0 { h - 1 - y } else { y };
            let s = sy * abs_stride;
            data[y * row..(y + 1) * row].copy_from_slice(&src[s..s + row]);
        }
        Ok(Frame {
            data: FrameData::Cpu(data),
            width: w as u32,
            height: h as u32,
        })
    }

    // NOTE: перемотка через IMFSourceReader::SetCurrentPosition намеренно не используется:
    // на Windows 11 build 26300 (mfreadwrite.dll 10.0.26100.10068) после EOS она падает
    // с ACCESS_VIOLATION внутри mfreadwrite.dll (0xC0000005, offset 0x58e41), в том числе
    // с Flush и без DXVA. Поэтому петля в render/mod.rs делает предзагрузку второго
    // VideoReader перед концом ролика и мгновенно переключается на EOS.
}
