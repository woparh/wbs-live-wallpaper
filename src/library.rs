//! Библиотека обоев как в RustyWallpaper: папка
//! `%LOCALAPPDATA%\WBS Live Wallpaper\library` с копиями видео и фото,
//! индекс `library.json` (путь, размер, дата, избранное), недавние
//! (`recent.json`) и листание Next/Previous по библиотеке.
//!
//! Импорт копирует выбранные файлы в библиотеку (оригиналы не трогаются),
//! как `import_paths` в референсе.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::config::{media_kind, MediaKind};

pub const MAX_RECENT: usize = 64;
const VIDEO_EXTS: [&str; 7] = ["mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm"];
const IMAGE_EXTS: [&str; 8] = ["jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff"];

/// Поддерживается ли файл как обои (видео или фото).
pub fn is_supported(path: &Path) -> bool {
    let Some(ext) = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
    else {
        return false;
    };
    VIDEO_EXTS.contains(&ext.as_str()) || IMAGE_EXTS.contains(&ext.as_str())
}

pub fn kind_str(path: &Path) -> &'static str {
    match media_kind(path) {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
    }
}

/// `%LOCALAPPDATA%\WBS Live Wallpaper\library`
pub fn library_dir() -> PathBuf {
    crate::config::log_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("library")
}

fn index_path() -> PathBuf {
    library_dir().join("library.json")
}

fn recent_path() -> PathBuf {
    library_dir().join("recent.json")
}

/// Один элемент библиотеки (`library.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryItem {
    pub path: String,
    #[serde(default)]
    pub bytes: u64,
    /// Время изменения файла, секунды Unix.
    #[serde(default)]
    pub modified: u64,
    /// `video` или `image`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub favorite: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct LibraryIndex {
    #[serde(default)]
    items: Vec<LibraryItem>,
}

impl LibraryItem {
    pub fn path_buf(&self) -> PathBuf {
        PathBuf::from(&self.path)
    }

    pub fn name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }

    #[allow(dead_code)] // классификация файлов библиотеки для будущих потребителей; интерфейс смотрит поле kind
    pub fn is_image(&self) -> bool {
        self.kind == "image" || media_kind(Path::new(&self.path)) == MediaKind::Image
    }
}

/// Один и тот же путь (абсолютная форма, без учёта регистра Windows).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        std::path::absolute(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .to_lowercase()
    };
    norm(a) == norm(b)
}

/// Компоненты абсолютного пути в нижнем регистре (Windows: без учёта регистра).
fn components_lower(p: &Path) -> Vec<String> {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    abs.components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

/// Лежит ли `path` внутри `dir` (строго глубже). Сравнение по компонентам,
/// а не по строковому префиксу: `library2\a.mp4` и `library-copy\a.mp4`
/// не считаются файлами библиотеки. `direct_only` — только непосредственный
/// элемент папки (без подпапок).
fn within_dir(dir: &Path, path: &Path, direct_only: bool) -> bool {
    let d = components_lower(dir);
    let p = components_lower(path);
    if d.is_empty() || p.len() <= d.len() || p[..d.len()] != d[..] {
        return false;
    }
    !direct_only || p.len() == d.len() + 1
}

/// Файл лежит в папке библиотеки (или в её подпапке).
pub fn in_library(path: &Path) -> bool {
    within_dir(&library_dir(), path, false)
}

/// Файл — непосредственный элемент папки библиотеки (его можно удалять).
pub fn is_library_file(path: &Path) -> bool {
    within_dir(&library_dir(), path, true)
}

fn file_modified_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_index() -> Vec<LibraryItem> {
    fs::read_to_string(index_path())
        .ok()
        .and_then(|text| {
            serde_json::from_str::<LibraryIndex>(text.trim_start_matches('\u{feff}')).ok()
        })
        .map(|i| i.items)
        .unwrap_or_default()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let data = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn write_index(items: &[LibraryItem]) -> io::Result<()> {
    write_json_atomic(
        &index_path(),
        &LibraryIndex {
            items: items.to_vec(),
        },
    )
}

/// Пересканировать папку библиотеки и синхронизировать `library.json`.
/// Избранное сохраняется по пути; исчезнувшие файлы из индекса убираются.
pub fn scan_library() -> Vec<LibraryItem> {
    let dir = library_dir();
    let _ = fs::create_dir_all(&dir);
    let mut favorites: Vec<String> = read_index()
        .into_iter()
        .filter(|i| i.favorite)
        .map(|i| i.path.to_lowercase())
        .collect();
    favorites.sort();
    favorites.dedup();

    let mut items: Vec<LibraryItem> = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_supported(&path) {
                continue;
            }
            let abs = std::path::absolute(&path).unwrap_or(path);
            let text = abs.to_string_lossy().into_owned();
            let bytes = fs::metadata(&abs).map(|m| m.len()).unwrap_or(0);
            items.push(LibraryItem {
                favorite: favorites.iter().any(|f| *f == text.to_lowercase()),
                path: text,
                bytes,
                modified: file_modified_secs(&abs),
                kind: kind_str(&abs).to_string(),
            });
        }
    }
    items.sort_by_key(|i| i.name().to_lowercase());

    // Запись только при изменении содержимого — не дёргаем диск зря.
    let old = read_index();
    if old != items {
        if let Err(e) = write_index(&items) {
            crate::log::warn(&format!("library.json: {e}"));
        }
    }
    items
}

/// Свободное имя в папке библиотеки: `name.ext`, `name (2).ext`, `name (3).ext`…
pub fn unique_dest(dir: &Path, file_name: &str) -> PathBuf {
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_string());
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let candidate = |n: u32| {
        let name = if n <= 1 {
            if ext.is_empty() {
                stem.clone()
            } else {
                format!("{stem}.{ext}")
            }
        } else if ext.is_empty() {
            format!("{stem} ({n})")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        dir.join(name)
    };
    let mut n = 1u32;
    loop {
        let p = candidate(n);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Результат импорта файлов в библиотеку.
#[derive(Debug, Default)]
pub struct ImportReport {
    /// Итоговые пути в библиотеке (для применения/добавления в плейлист).
    pub paths: Vec<PathBuf>,
    /// Сколько файлов уже лежали в библиотеке (не копировались).
    pub existing: usize,
    /// Неподдерживаемые/отсутствующие файлы.
    pub skipped: usize,
}

/// Импортировать файлы в библиотеку копированием (как `import_paths` в
/// референсе). Внутри одной пачки дубликаты не копируются дважды.
pub fn import_files(paths: &[PathBuf]) -> ImportReport {
    let dir = library_dir();
    let _ = fs::create_dir_all(&dir);
    let mut report = ImportReport::default();
    for raw in paths {
        let abs = std::path::absolute(raw).unwrap_or_else(|_| raw.clone());
        if !abs.is_file() || !is_supported(&abs) {
            report.skipped += 1;
            continue;
        }
        if in_library(&abs) {
            report.existing += 1;
            if !report.paths.iter().any(|p| same_path(p, &abs)) {
                report.paths.push(abs);
            }
            continue;
        }
        if report.paths.iter().any(|p| same_path(p, &abs)) {
            continue;
        }
        let Some(name) = abs.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            report.skipped += 1;
            continue;
        };
        let dest = unique_dest(&dir, &name);
        match fs::copy(&abs, &dest) {
            Ok(_) => {
                report
                    .paths
                    .push(std::path::absolute(&dest).unwrap_or(dest));
            }
            Err(e) => {
                crate::log::error(&format!(
                    "библиотека: не удалось скопировать {}: {e}",
                    abs.display()
                ));
                report.skipped += 1;
            }
        }
    }
    if report.paths.iter().any(|p| in_library(p)) {
        scan_library();
    }
    report
}

/// Импортировать один файл в библиотеку; вернуть путь внутри библиотеки.
/// Если файл уже в библиотеке — вернуть его как есть.
pub fn import_file(path: &Path) -> Result<PathBuf, String> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if !abs.is_file() {
        return Err(format!("Файл не найден: {}", abs.display()));
    }
    if !is_supported(&abs) {
        return Err(format!(
            "Формат не поддерживается: {}",
            abs.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
    }
    if in_library(&abs) {
        scan_library();
        return Ok(abs);
    }
    let dir = library_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("Папка библиотеки: {e}"))?;
    let name = abs
        .file_name()
        .ok_or_else(|| "Нет имени файла".to_string())?
        .to_string_lossy()
        .into_owned();
    let dest = unique_dest(&dir, &name);
    fs::copy(&abs, &dest).map_err(|e| format!("Копирование в библиотеку: {e}"))?;
    scan_library();
    Ok(std::path::absolute(&dest).unwrap_or(dest))
}

/// Переключить «избранное» у пути; вернуть новое состояние.
pub fn toggle_favorite(path: &Path) -> bool {
    let mut items = scan_library();
    let mut new_state = false;
    for item in &mut items {
        if same_path(&item.path_buf(), path) {
            item.favorite = !item.favorite;
            new_state = item.favorite;
        }
    }
    if let Err(e) = write_index(&items) {
        crate::log::warn(&format!("library.json: {e}"));
    }
    // Убрать путь из recent, если снят? Не нужно: избранное и недавние независимы.
    new_state
}

/// Удалить обои из библиотеки (файл в папке библиотеки + запись в индексе).
pub fn remove_item(path: &Path) -> Result<(), String> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if !is_library_file(&abs) {
        return Err("Файл не в библиотеке — оригинал не трогаем".into());
    }
    if abs.exists() {
        fs::remove_file(&abs).map_err(|e| format!("Удаление файла: {e}"))?;
    }
    let items: Vec<LibraryItem> = scan_library()
        .into_iter()
        .filter(|i| !same_path(&i.path_buf(), &abs))
        .collect();
    if let Err(e) = write_index(&items) {
        crate::log::warn(&format!("library.json: {e}"));
    }
    // Убрать из recent.
    let recent: Vec<String> = recent_paths()
        .into_iter()
        .filter(|p| !same_path(p, &abs))
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let _ = write_json_atomic(&recent_path(), &recent);
    Ok(())
}

/// Записать путь в начало списка недавних (без дублей, не больше 64).
pub fn record_recent(path: &Path) {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut list = recent_paths();
    list.retain(|p| !same_path(p, &abs));
    list.insert(0, abs);
    list.truncate(MAX_RECENT);
    let text: Vec<String> = list
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if let Err(e) = write_json_atomic(&recent_path(), &text) {
        crate::log::warn(&format!("recent.json: {e}"));
    }
}

/// Недавние обои (новые первыми), только существующие файлы.
pub fn recent_paths() -> Vec<PathBuf> {
    fs::read_to_string(recent_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect()
}

/// Листание по кругу по списку (как `cycle_library_items` в референсе):
/// вперёд (`direction > 0`) или назад. `None`, если элементов меньше двух.
pub fn cycle_entries(entries: &[PathBuf], current: &Path, direction: i32) -> Option<PathBuf> {
    if entries.len() <= 1 {
        return None;
    }
    if let Some(pos) = entries.iter().position(|p| same_path(p, current)) {
        let len = entries.len() as isize;
        let step = if direction < 0 { -1 } else { 1 };
        let next = (pos as isize + step).rem_euclid(len) as usize;
        return Some(entries[next].clone());
    }
    if direction < 0 {
        entries.last().cloned()
    } else {
        entries.first().cloned()
    }
}

/// Следующие/предыдущие обои по библиотеке (порядок по имени).
pub fn cycle_library(current: &Path, direction: i32) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = scan_library().iter().map(|i| i.path_buf()).collect();
    cycle_entries(&entries, current, direction)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_extensions() {
        assert!(is_supported(Path::new(r"D:\a.mp4")));
        assert!(is_supported(Path::new(r"D:\a.JPG")));
        assert!(is_supported(Path::new(r"D:\a.webp")));
        assert!(is_supported(Path::new(r"D:\a.tif")));
        assert!(is_supported(Path::new(r"D:\a.TIFF")));
        assert!(!is_supported(Path::new(r"D:\a.txt")));
        assert!(!is_supported(Path::new(r"D:\a")));
        assert_eq!(kind_str(Path::new("x.png")), "image");
        assert_eq!(kind_str(Path::new("x.mp4")), "video");
    }

    #[test]
    fn library_boundary_is_checked_by_components() {
        let root = std::env::temp_dir().join(format!("wbs-lw-lib-root-{}", std::process::id()));
        let lib = root.join("library");
        let inside = lib.join("a.mp4");
        let nested = lib.join("sub").join("b.jpg");
        let sibling_num = root.join("library2").join("a.mp4");
        let sibling_dash = root.join("library-copy").join("a.mp4");
        assert!(within_dir(&lib, &inside, false));
        assert!(within_dir(&lib, &nested, false));
        assert!(!within_dir(&lib, &sibling_num, false));
        assert!(!within_dir(&lib, &sibling_dash, false));
        assert!(!within_dir(&lib, &lib, false));
        // Удалять можно только непосредственные файлы папки библиотеки.
        assert!(within_dir(&lib, &inside, true));
        assert!(!within_dir(&lib, &nested, true));
        assert!(!within_dir(&lib, &sibling_num, true));
        // Регистр Windows не важен.
        let upper = root.join("LIBRARY").join("A.MP4");
        assert!(within_dir(&lib, &upper, true));
    }

    #[test]
    fn unique_dest_adds_counter() {
        let dir = std::env::temp_dir().join(format!("wbs-lw-lib-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first = unique_dest(&dir, "roll.mp4");
        assert_eq!(first.file_name().unwrap(), "roll.mp4");
        fs::write(&first, b"x").unwrap();
        let second = unique_dest(&dir, "roll.mp4");
        assert_eq!(second.file_name().unwrap(), "roll (2).mp4");
        fs::write(&second, b"x").unwrap();
        let third = unique_dest(&dir, "roll.mp4");
        assert_eq!(third.file_name().unwrap(), "roll (3).mp4");
        let noext = unique_dest(&dir, "clip");
        assert_eq!(noext.file_name().unwrap(), "clip");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cycle_wraps_forward_and_backward() {
        let e: Vec<PathBuf> = ["a.mp4", "b.jpg", "c.mp4"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(
            cycle_entries(&e, Path::new("a.mp4"), 1),
            Some(PathBuf::from("b.jpg"))
        );
        assert_eq!(
            cycle_entries(&e, Path::new("c.mp4"), 1),
            Some(PathBuf::from("a.mp4"))
        );
        assert_eq!(
            cycle_entries(&e, Path::new("a.mp4"), -1),
            Some(PathBuf::from("c.mp4"))
        );
        // Текущего нет в списке — первый вперёд, последний назад.
        assert_eq!(
            cycle_entries(&e, Path::new("zzz.mp4"), 1),
            Some(PathBuf::from("a.mp4"))
        );
        assert_eq!(
            cycle_entries(&e, Path::new("zzz.mp4"), -1),
            Some(PathBuf::from("c.mp4"))
        );
        assert_eq!(cycle_entries(&e[..1], Path::new("a.mp4"), 1), None);
        assert_eq!(cycle_entries(&[], Path::new("a.mp4"), 1), None);
    }
}
