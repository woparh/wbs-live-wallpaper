//! Системные диалоги: выбор видеофайла и открытие ссылок в браузере.

use std::path::PathBuf;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Найти окно настроек eframe (владелец диалога). Только своё главное окно:
/// скрытое окно оболочки для трея/горячих клавиш носит то же имя, но
/// владельцем диалога быть не должно.
pub fn settings_window() -> Option<HWND> {
    crate::shell::find_main_window().map(|h| HWND(h as *mut std::ffi::c_void))
}

const MEDIA_FILTER: &str = "Видео и фото (*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff)\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff\0Видео (*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm)\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0Фото и GIF (*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff)\0*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.tif;*.tiff\0Все файлы (*.*)\0*.*\0\0";

#[derive(Clone, Copy)]
enum PickMode {
    Single,
    Multi,
}

/// Диалог открытия видео/фото. `multi` — можно выбрать несколько файлов
/// (для плейлиста); путь каждого файла возвращается отдельно.
fn pick_media(owner: Option<HWND>, mode: PickMode) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 65536];
    // Фильтр: пары «описание\0маска\0», завершается двумя нулями.
    let filter: Vec<u16> = MEDIA_FILTER.encode_utf16().collect();
    let title: Vec<u16> = "Выберите обои: видео или фото\0".encode_utf16().collect();
    let mut flags =
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    if matches!(mode, PickMode::Multi) {
        flags |= OFN_ALLOWMULTISELECT;
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: flags,
        ..Default::default()
    };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return Vec::new();
    }
    // Одиночный выбор: «путь\0». Мультивыбор: «каталог\0файл1\0файл2\0\0».
    let mut parts: Vec<String> = Vec::new();
    let mut start = 0usize;
    for i in 0..buf.len() {
        if buf[i] == 0 {
            if i == start {
                break;
            }
            parts.push(String::from_utf16_lossy(&buf[start..i]));
            start = i + 1;
        }
    }
    if parts.is_empty() {
        return Vec::new();
    }
    if parts.len() == 1 {
        return vec![PathBuf::from(&parts[0])];
    }
    let dir = PathBuf::from(&parts[0]);
    parts[1..].iter().map(|name| dir.join(name)).collect()
}

/// Показать стандартный диалог открытия файла. Возвращает выбранный путь.
pub fn pick_video(owner: Option<HWND>) -> Option<PathBuf> {
    pick_media(owner, PickMode::Single).into_iter().next()
}

/// Диалог открытия одного или нескольких файлов для плейлиста.
pub fn pick_playlist(owner: Option<HWND>) -> Vec<PathBuf> {
    pick_media(owner, PickMode::Multi)
}

/// Диалог сохранения настроек в JSON.
pub fn pick_settings_save(owner: Option<HWND>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let def: Vec<u16> = "wbs-live-wallpaper-settings.json\0"
        .encode_utf16()
        .collect();
    buf[..def.len()].copy_from_slice(&def);
    let filter: Vec<u16> =
        "Настройки WBS Live Wallpaper (*.json)\0*.json\0Все файлы (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title: Vec<u16> = "Экспорт настроек\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        nFilterIndex: 1,
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    let ok = unsafe { GetSaveFileNameW(&mut ofn) }.as_bool();
    if !ok {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    let mut path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if path.extension().is_none() {
        path.set_extension("json");
    }
    Some(path)
}

/// Диалог открытия файла настроек (JSON).
pub fn pick_settings_open(owner: Option<HWND>) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let filter: Vec<u16> =
        "Настройки WBS Live Wallpaper (*.json)\0*.json\0Все файлы (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title: Vec<u16> = "Импорт настроек\0".encode_utf16().collect();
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
