//! Плейлисты как в RustyWallpaper: именованный список обоев, интервал смены
//! в секундах на элемент (dwell), перемешивание и цикл.
//!
//! Модель и правила взяты из референса (`litewall/core/src/playlist.rs`,
//! `src/ui/pages_playlists.rs`, `runtime/src/controller.rs`):
//! - `seconds == 0` — смена только вручную (Next/Previous);
//! - `seconds` в диапазоне 10..=86400 — через столько секунд после показа
//!   элемента открывается следующий;
//! - `shuffle` — порядок элементов перемешивается один раз при запуске/сбросе
//!   курсора; `loop` — по окончании списка курсор возвращается к началу;
//! - видео внутри элемента зацикливается, пока таймер не сменит элемент.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::Config;

pub const MAX_PLAYLISTS: usize = 16;
pub const MAX_ITEMS: usize = 64;
pub const MIN_AUTO_SECS: u32 = 10;
pub const MAX_AUTO_SECS: u32 = 86_400;
/// Интервал по умолчанию для нового плейлиста и для миграции старого режима
/// «по окончании ролика» (в RustyWallpaper новый плейлист стартует с 30 с).
pub const DEFAULT_SECS: u32 = 30;

/// Один плейлист в `playlists.json` — та же схема, что у RustyWallpaper:
/// `{ id, name, items, seconds, shuffle, loop }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub items: Vec<String>,
    /// Секунды на элемент: 0 — вручную, иначе 10..=86400.
    #[serde(default)]
    pub seconds: u32,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default = "default_loop", rename = "loop")]
    pub looped: bool,
}

fn default_loop() -> bool {
    true
}

impl Default for Playlist {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            items: Vec::new(),
            seconds: DEFAULT_SECS,
            shuffle: false,
            looped: true,
        }
    }
}

impl Playlist {
    /// Привести поля к допустимым значениям (как `Playlist::parse` в референсе).
    /// Возвращает `false`, если без идентификатора/имени плейлист невалиден.
    pub fn normalize(&mut self) -> bool {
        self.id = self.id.trim().to_string();
        self.name = self.name.trim().to_string();
        if self.id.is_empty() || self.id.len() > 64 || self.name.is_empty() || self.name.len() > 128
        {
            return false;
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut items = Vec::new();
        for item in &self.items {
            let path = item.trim();
            if path.is_empty() || path.len() > 4096 || path.contains('\0') {
                continue;
            }
            let key = path.to_lowercase();
            if seen.insert(key) {
                items.push(path.to_string());
            }
            if items.len() == MAX_ITEMS {
                break;
            }
        }
        self.items = items;
        if self.seconds != 0 {
            self.seconds = self.seconds.clamp(MIN_AUTO_SECS, MAX_AUTO_SECS);
        }
        true
    }

    /// Активный ли плейлист для показа (есть что показывать).
    pub fn is_playable(&self) -> bool {
        !self.items.is_empty()
    }
}

/// `%APPDATA%\WBS Live Wallpaper\playlists.json` — рядом с `config.json`.
pub fn playlists_path() -> PathBuf {
    crate::config::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("playlists.json")
}

pub fn load_playlists() -> Vec<Playlist> {
    load_playlists_from(&playlists_path())
}

/// Читает файл терпимо: битые записи пропускаются, дубли id отбрасываются.
pub fn load_playlists_from(path: &Path) -> Vec<Playlist> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let text = text.trim_start_matches('\u{feff}');
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(array) = value.as_array() else {
        return Vec::new();
    };
    let mut out: Vec<Playlist> = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for item in array {
        let Ok(mut pl) = serde_json::from_value::<Playlist>(item.clone()) else {
            continue;
        };
        if !pl.normalize() || !ids.insert(pl.id.clone()) {
            continue;
        }
        out.push(pl);
        if out.len() == MAX_PLAYLISTS {
            break;
        }
    }
    out
}

pub fn save_playlists(lists: &[Playlist]) -> io::Result<()> {
    save_playlists_to(&playlists_path(), lists)
}

pub fn save_playlists_to(path: &Path, lists: &[Playlist]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut clean: Vec<Playlist> = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for pl in lists {
        let mut pl = pl.clone();
        if !pl.normalize() || !ids.insert(pl.id.clone()) {
            continue;
        }
        clean.push(pl);
        if clean.len() == MAX_PLAYLISTS {
            break;
        }
    }
    let data = serde_json::to_string_pretty(&clean).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Новый плейлист с уникальными id и именем «Плейлист N».
pub fn new_playlist(existing: &[Playlist], seconds: u32) -> Playlist {
    let mut n = existing.len() + 1;
    loop {
        let id = format!("pl-{n}");
        let name = format!("Плейлист {n}");
        let taken = existing
            .iter()
            .any(|p| p.id.eq_ignore_ascii_case(&id) || p.name == name);
        if !taken {
            return Playlist {
                id,
                name,
                items: Vec::new(),
                seconds: if seconds == 0 {
                    0
                } else {
                    seconds.clamp(MIN_AUTO_SECS, MAX_AUTO_SECS)
                },
                shuffle: false,
                looped: true,
            };
        }
        n += 1;
    }
}

/// Найти плейлист по id (без учёта регистра не нужно: id генерируем сами).
pub fn find<'a>(lists: &'a [Playlist], id: &str) -> Option<&'a Playlist> {
    lists.iter().find(|p| p.id == id)
}

/// Одноразовая миграция старого конфига (`playlist` + `playlist_interval_min`)
/// в `playlists.json` + `active_playlist`. Возвращает `true`, если конфиг изменён.
///
/// Старый режим «По окончании ролика» (`interval_min == 0`) в референсе
/// отсутствует: там видео зацикливается, а элементы меняются по таймеру dwell.
/// Поэтому такой плейлист получает интервал по умолчанию 30 с, чтобы обои
/// действительно сменялись, а не стояли на фото навсегда.
pub fn migrate_legacy_playlist(cfg: &mut Config) -> bool {
    if cfg.active_playlist.is_some() {
        return false;
    }
    let legacy: Vec<String> = cfg
        .legacy_playlist_paths()
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if legacy.is_empty() {
        return false;
    }
    let mut lists = load_playlists();
    if lists.len() >= MAX_PLAYLISTS {
        // Предел 16 плейлистов: новый при сохранении обрезался бы, а
        // active_playlist указывал бы на несуществующий id. Не мигрируем.
        crate::log::warn(&format!(
            "миграция плейлиста: уже {MAX_PLAYLISTS} плейлистов — старый плоский список не перенесён"
        ));
        return false;
    }
    let mut pl = new_playlist(
        &lists,
        if cfg.playlist_interval_min > 0 {
            cfg.playlist_interval_min.saturating_mul(60)
        } else {
            DEFAULT_SECS
        },
    );
    pl.items = legacy;
    pl.normalize();
    let id = pl.id.clone();
    let name = pl.name.clone();
    lists.push(pl);
    match save_playlists(&lists) {
        Ok(()) => {
            cfg.active_playlist = Some(id);
            cfg.playlist_index = 0;
            cfg.playlist.clear();
            cfg.playlist_interval_min = 0;
            crate::log::info(&format!(
                "миграция плейлиста: старый список перенесён в «{name}»"
            ));
            true
        }
        Err(e) => {
            crate::log::error(&format!("миграция плейлиста: {e}"));
            false
        }
    }
}

/// Детерминированный генератор как в референсе (xorshift64).
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn from_entropy() -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|v| v.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::new(now ^ (std::process::id() as u64).wrapping_mul(0x2545_F491_4F6C_DD1D))
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn shuffle<T>(&mut self, values: &mut [T]) {
        if values.len() < 2 {
            return;
        }
        for index in (1..values.len()).rev() {
            let swap = (self.next_u64() % (index as u64 + 1)) as usize;
            values.swap(index, swap);
        }
    }
}

/// Курсор плейлиста: порядок обхода (с учётом shuffle) и текущая позиция.
#[derive(Debug, Clone, Default)]
pub struct PlaylistCursor {
    order: Vec<usize>,
    position: usize,
}

impl PlaylistCursor {
    /// Сбросить курсор на элемент `selected` (индекс в `items`).
    pub fn reset(&mut self, playlist: &Playlist, selected: usize, rng: &mut Rng) {
        self.order.clear();
        self.order.extend(0..playlist.items.len());
        if playlist.shuffle {
            rng.shuffle(&mut self.order);
        }
        self.position = self
            .order
            .iter()
            .position(|index| *index == selected)
            .unwrap_or(0);
    }

    /// Шаг вперёд (`direction > 0`) или назад. `None` — конец списка при
    /// выключенном цикле.
    pub fn move_(&mut self, playlist: &Playlist, direction: i32) -> Option<usize> {
        if self.order.is_empty() || direction == 0 {
            return None;
        }
        let max_len = self.order.len().min(playlist.items.len());
        if max_len == 0 {
            return None;
        }
        if self.position >= max_len {
            self.position = 0;
        }
        if direction > 0 {
            if self.position + 1 < max_len {
                self.position += 1;
            } else if playlist.looped {
                self.position = 0;
            } else {
                return None;
            }
        } else if self.position > 0 {
            self.position -= 1;
        } else if playlist.looped {
            self.position = max_len - 1;
        } else {
            return None;
        }
        self.order.get(self.position).copied()
    }

    /// Текущий индекс элемента в порядке воспроизведения (часть API курсора).
    #[cfg(test)]
    pub fn current(&self) -> Option<usize> {
        self.order.get(self.position).copied()
    }
}

/// Петля переключения интервалов в поле интервала: как в референсе, клик
/// по полю меняет значение по кругу. 0 — «Вручную».
pub const INTERVAL_STEPS: [u32; 7] = [0, 10, 30, 60, 300, 900, 3600];

#[allow(dead_code)] // шаг перебора интервалов для горячих клавиш/будущих сценариев
pub fn next_interval(current: u32) -> u32 {
    let pos = INTERVAL_STEPS.iter().position(|v| *v == current);
    match pos {
        Some(i) => INTERVAL_STEPS[(i + 1) % INTERVAL_STEPS.len()],
        // Произвольное значение из файла — переходим к ближайшему стандартному.
        None => INTERVAL_STEPS
            .iter()
            .copied()
            .min_by_key(|v| v.abs_diff(current))
            .map(|v| {
                let i = INTERVAL_STEPS.iter().position(|x| *x == v).unwrap_or(0);
                INTERVAL_STEPS[(i + 1) % INTERVAL_STEPS.len()]
            })
            .unwrap_or(DEFAULT_SECS),
    }
}

/// Подпись интервала для интерфейса: «Вручную», «30 сек», «1 мин», «1 ч».
pub fn interval_label(seconds: u32) -> String {
    match seconds {
        0 => "Вручную".to_string(),
        10 => "10 секунд".to_string(),
        30 => "30 секунд".to_string(),
        60 => "1 минута".to_string(),
        300 => "5 минут".to_string(),
        900 => "15 минут".to_string(),
        3600 => "1 час".to_string(),
        s if s % 3600 == 0 => format!("{} ч", s / 3600),
        s if s % 60 == 0 => format!("{} мин", s / 60),
        s => format!("{s} сек"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(items: &[&str], seconds: u32, shuffle: bool, looped: bool) -> Playlist {
        Playlist {
            id: "pl-1".into(),
            name: "Тест".into(),
            items: items.iter().map(|s| s.to_string()).collect(),
            seconds,
            shuffle,
            looped,
        }
    }

    #[test]
    fn normalize_clamps_seconds_and_drops_duplicates() {
        let mut p = pl(
            &[r"D:\a.mp4", r"d:\A.MP4", " ", r"D:\b.jpg"],
            3,
            false,
            true,
        );
        assert!(p.normalize());
        assert_eq!(p.items, vec![r"D:\a.mp4", r"D:\b.jpg"]);
        assert_eq!(p.seconds, MIN_AUTO_SECS);
        let mut manual = pl(&["x"], 0, false, true);
        assert!(manual.normalize());
        assert_eq!(manual.seconds, 0);
        let mut huge = pl(&["x"], 999_999, false, true);
        assert!(huge.normalize());
        assert_eq!(huge.seconds, MAX_AUTO_SECS);
        let mut nameless = pl(&["x"], 30, false, true);
        nameless.name.clear();
        assert!(!nameless.normalize());
    }

    #[test]
    fn json_schema_matches_reference() {
        let p = pl(&[r"D:\a.mp4", r"D:\b.jpg"], 45, true, false);
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["id"], "pl-1");
        assert_eq!(v["name"], "Тест");
        assert_eq!(v["seconds"], 45);
        assert_eq!(v["shuffle"], true);
        assert_eq!(v["loop"], false);
        assert!(v.get("looped").is_none());
        let back: Playlist = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);
        // Отсутствующий loop по умолчанию true (как в референсе).
        let min: Playlist = serde_json::from_str(r#"{"id":"a","name":"A","items":[]}"#).unwrap();
        assert!(min.looped);
        assert_eq!(min.seconds, 0);
    }

    #[test]
    fn load_skips_broken_and_duplicate_ids() {
        let dir = std::env::temp_dir().join(format!("wbs-lw-pl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("playlists.json");
        fs::write(
            &path,
            r#"[{"id":"a","name":"A","items":["x","y"],"seconds":30},
                {"id":"a","name":"Dup","items":[]},
                {"name":"NoId","items":[]},
                {"id":"b","name":"B","items":["z"],"seconds":0,"shuffle":true,"loop":false}]"#,
        )
        .unwrap();
        let lists = load_playlists_from(&path);
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].items, vec!["x", "y"]);
        assert_eq!(lists[1].id, "b");
        assert!(!lists[1].looped);
        assert!(lists[1].shuffle);
        // Запись и чтение round-trip.
        save_playlists_to(&path, &lists).unwrap();
        assert_eq!(load_playlists_from(&path), lists);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_walks_sequentially_and_loops() {
        let mut rng = Rng::new(1);
        let p = pl(&["a", "b", "c"], 30, false, true);
        let mut c = PlaylistCursor::default();
        c.reset(&p, 0, &mut rng);
        assert_eq!(c.current(), Some(0));
        assert_eq!(c.move_(&p, 1), Some(1));
        assert_eq!(c.move_(&p, 1), Some(2));
        assert_eq!(c.move_(&p, 1), Some(0));
        assert_eq!(c.move_(&p, -1), Some(2));
        assert_eq!(c.move_(&p, -1), Some(1));
    }

    #[test]
    fn cursor_stops_at_ends_without_loop() {
        let mut rng = Rng::new(1);
        let p = pl(&["a", "b", "c"], 30, false, false);
        let mut c = PlaylistCursor::default();
        c.reset(&p, 1, &mut rng);
        assert_eq!(c.move_(&p, 1), Some(2));
        assert_eq!(c.move_(&p, 1), None);
        // Назад с конца работает, но не дальше начала.
        c.reset(&p, 0, &mut rng);
        assert_eq!(c.move_(&p, -1), None);
        assert_eq!(c.move_(&p, 1), Some(1));
    }

    #[test]
    fn shuffle_visits_every_item_once_per_round() {
        let mut rng = Rng::new(42);
        let p = pl(&["a", "b", "c", "d", "e", "f"], 30, true, true);
        let mut c = PlaylistCursor::default();
        c.reset(&p, 0, &mut rng);
        // Первый элемент — выбранный (как в референсе: select item 0, reset at 0).
        assert_eq!(c.current(), Some(0));
        let mut seen = vec![0usize];
        for _ in 0..5 {
            seen.push(c.move_(&p, 1).unwrap());
        }
        seen.sort_unstable();
        assert_eq!(seen, vec![0, 1, 2, 3, 4, 5]);
        // Следующий шаг замыкает круг на первый элемент этого перемешивания.
        let first_again = c.move_(&p, 1).unwrap();
        c.reset(&p, 0, &mut Rng::new(42));
        assert_eq!(first_again, c.current().unwrap());
    }

    #[test]
    fn new_playlist_avoids_taken_ids_and_names() {
        let existing = vec![pl(&[], 30, false, true)];
        let p = new_playlist(&existing, 0);
        assert_eq!(p.id, "pl-2");
        assert_eq!(p.name, "Плейлист 2");
        assert_eq!(p.seconds, 0);
    }

    #[test]
    fn interval_steps_cycle_like_reference() {
        assert_eq!(next_interval(0), 10);
        assert_eq!(next_interval(10), 30);
        assert_eq!(next_interval(30), 60);
        assert_eq!(next_interval(3600), 0);
        assert_eq!(next_interval(45), 60);
        assert_eq!(interval_label(0), "Вручную");
        assert_eq!(interval_label(30), "30 секунд");
        assert_eq!(interval_label(300), "5 минут");
    }
}
