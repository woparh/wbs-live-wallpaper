//! Декодирование фото-обоев (JPG, PNG, BMP, GIF, WebP, TIFF) через Windows
//! Imaging Component (WIC) в BGRA — тот же формат, что отдаёт Media Foundation
//! для видео, поэтому шейдер и фильтры работают одинаково.
//!
//! Для GIF берётся первый кадр: полноценная покадровая анимация GIF в этой
//! версии не поддерживается (честно указано в подсказке интерфейса).

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// Декодировать изображение в BGRA (top-down, строки по `width * 4` байт).
pub fn decode_image(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    if !path.is_file() {
        return Err(format!("Файл не найден: {}", path.display()));
    }
    // COM (MTA) уже инициализирован потоком рендера в ensure_media_foundation().
    crate::render::mf::ensure_media_foundation()?;
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC: фабрика недоступна: {e}"))?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .map_err(|e| format!("WIC: не удалось открыть изображение: {e}"))?;
        let frame = decoder
            .GetFrame(0)
            .map_err(|e| format!("WIC: нет первого кадра: {e}"))?;
        let converter = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC: конвертер: {e}"))?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC: конвертация в BGRA: {e}"))?;
        let mut width = 0u32;
        let mut height = 0u32;
        converter
            .GetSize(&mut width, &mut height)
            .map_err(|e| format!("WIC: размер: {e}"))?;
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err(format!("WIC: неподходящий размер {width}×{height}"));
        }
        let stride = width
            .checked_mul(4)
            .ok_or("WIC: переполнение ширины строки")?;
        let len = stride
            .checked_mul(height)
            .ok_or("WIC: переполнение размера кадра")?;
        let mut buf = vec![0u8; len as usize];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .map_err(|e| format!("WIC: чтение пикселей: {e}"))?;
        Ok((width, height, buf))
    }
}
