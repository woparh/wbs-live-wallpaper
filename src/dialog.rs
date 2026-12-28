//! Системные диалоги: выбор видеофайла и открытие ссылок в браузере.

use std::path::PathBuf;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_SHOWNORMAL};

/// Найти окно настроек eframe по заголовку (владелец диалога).
pub fn settings_window() -> Option<HWND> {
    unsafe { FindWindowW(None, w!("WBS Live Wallpaper")).ok() }
}

/// Показать стандартный диалог открытия файла. Возвращает выбранный путь.
pub fn pick_video(owner: Option<HWND>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    // Фильтр: пары «описание\0маска\0», завершается двумя нулями.
    let filter: Vec<u16> = "Видео (*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm)\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0Все файлы (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Выберите видео для живых обоев\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

/// Открыть URL в браузере по умолчанию.
pub fn open_url(url: &str) -> Result<(), String> {
    let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW: код {}", res.0 as isize))
    }
}

/// Открыть папку с данными приложения (`%APPDATA%\WBS Live Wallpaper` или лог-папку).
pub fn open_folder(path: &std::path::Path) -> Result<(), String> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("explore"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW: код {}", res.0 as isize))
    }
}

use std::os::windows::ffi::OsStrExt;
