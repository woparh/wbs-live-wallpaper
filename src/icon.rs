//! Встроенная иконка приложения: HICON для трея из мультиразмерного ICO.

use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, HICON, LR_DEFAULTCOLOR};

/// Иконка трея из мультиразмерного `assets/icon.ico` (предпочитаем 48×48).
pub fn tray_icon() -> Option<HICON> {
    let bytes = include_bytes!("../assets/icon.ico");
    if bytes.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut entries: Vec<(u32, usize, usize)> = Vec::new();
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > bytes.len() {
            break;
        }
        let w = if bytes[off] == 0 {
            256
        } else {
            bytes[off] as u32
        };
        let size = u32::from_le_bytes(bytes[off + 8..off + 12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(bytes[off + 12..off + 16].try_into().ok()?) as usize;
        if offset + size <= bytes.len() {
            entries.push((w, offset, size));
        }
    }
    // Приоритет размеров: 48, 32, 64, 256, остальные.
    let pick = [48u32, 32, 64, 256]
        .iter()
        .find_map(|want| entries.iter().find(|e| e.0 == *want))
        .or_else(|| entries.last())?;
    let slice = &bytes[pick.1..pick.1 + pick.2];
    unsafe {
        CreateIconFromResourceEx(
            slice,
            true,
            0x0003_0000,
            pick.0 as i32,
            pick.0 as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}
