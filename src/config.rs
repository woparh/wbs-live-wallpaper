//! Настройки WBS Live Wallpaper и пути пользовательских данных.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "WBS Live Wallpaper";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_DISPLAY_NAME: &str = "WBS Live Wallpaper";

/// Как вписывать видео/фото в экран.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FitMode {
    /// Заполнить экран, обрезая лишнее по краям (по умолчанию).
    Cover,
    /// Вписать целиком, с чёрными полями.
    Contain,
    /// Растянуть на весь экран (пропорции могут исказиться).
    Stretch,
    /// По центру в натуральную величину, без масштабирования.
    Center,
}

impl FitMode {
    /// Список режимов для интерфейса в порядке показа.
    pub const ALL: [FitMode; 4] = [
        FitMode::Cover,
        FitMode::Contain,
        FitMode::Stretch,
        FitMode::Center,
    ];

    /// Идентификатор для интерфейса (совпадает с serde kebab-case).
    pub fn id(self) -> &'static str {
        match self {
            FitMode::Cover => "cover",
            FitMode::Contain => "contain",
            FitMode::Stretch => "stretch",
            FitMode::Center => "center",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FitMode::Cover => "Заполнить",
            FitMode::Contain => "Вписать",
            FitMode::Stretch => "Растянуть",
            FitMode::Center => "По центру",
        }
    }
}

/// Ступени скорости воспроизведения — единый список для интерфейса и конфига.
pub const SPEED_STEPS: [f32; 5] = [0.5, 0.75, 1.0, 1.25, 1.5];

/// Визуальные фильтры кадра (как в RustyWallpaper: яркость, контраст,
/// насыщенность, оттенок, резкость). Хранятся в «человеческих» единицах.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    /// Яркость: −100…100 (0 — без изменений).
    pub brightness: i16,
    /// Контраст: −100…100 (0 — без изменений).
    pub contrast: i16,
    /// Насыщенность: −100…100 (0 — без изменений, −100 — ч/б).
    pub saturation: i16,
    /// Поворот оттенка: −180…180 градусов.
    pub hue: i16,
    /// Резкость (контурная резкость): 0…100.
    pub sharpness: i16,
}

impl Effects {
    #[allow(dead_code)]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn normalized(self) -> Self {
        Self {
            brightness: self.brightness.clamp(-100, 100),
            contrast: self.contrast.clamp(-100, 100),
            saturation: self.saturation.clamp(-100, 100),
            hue: self.hue.clamp(-180, 180),
            sharpness: self.sharpness.clamp(0, 100),
        }
    }

    /// Параметры для шейдера: `gFx = (яркость, контраст, насыщенность, оттенок-рад)`,
    /// `gFx2 = (резкость, 0, 0, 0)`.
    pub fn shader_params(self) -> ([f32; 4], [f32; 4]) {
        let e = self.normalized();
        let fx = [
            e.brightness as f32 / 100.0,
            1.0 + e.contrast as f32 / 100.0,
            1.0 + e.saturation as f32 / 100.0,
            e.hue as f32 * std::f32::consts::PI / 180.0,
        ];
        let fx2 = [e.sharpness as f32 / 100.0 * 1.5, 0.0, 0.0, 0.0];
        (fx, fx2)
    }
}

/// Тема оформления окна.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    Dark,
    Light,
    Auto,
}

/// Акцентные палитры WBS Kit (default — amethyst).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    Amethyst,
    Ice,
    Coral,
    Amber,
    Pistachio,
    Fuchsia,
    Steel,
}

impl Accent {
    pub const ALL: [Accent; 7] = [
        Accent::Amethyst,
        Accent::Ice,
        Accent::Coral,
        Accent::Amber,
        Accent::Pistachio,
        Accent::Fuchsia,
        Accent::Steel,
    ];

    /// Идентификатор для интерфейса (совпадает с serde kebab-case и `body[data-accent]`).
    pub fn id(self) -> &'static str {
        match self {
            Accent::Amethyst => "amethyst",
            Accent::Ice => "ice",
            Accent::Coral => "coral",
            Accent::Amber => "amber",
            Accent::Pistachio => "pistachio",
            Accent::Fuchsia => "fuchsia",
            Accent::Steel => "steel",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Accent::Amethyst => "Аметист",
            Accent::Ice => "Лёд",
            Accent::Coral => "Коралл",
            Accent::Amber => "Янтарь",
            Accent::Pistachio => "Фисташка",
            Accent::Fuchsia => "Фуксия",
            Accent::Steel => "Сталь",
        }
    }

    /// Тройка цветов акцента (start, mid, end) из WBS-DESIGN.md.
    pub fn colors(self) -> ([u8; 3], [u8; 3], [u8; 3]) {
        match self {
            Accent::Amethyst => ([0xc4, 0xa9, 0xff], [0x8b, 0x5c, 0xf6], [0x22, 0xd3, 0xee]),
            Accent::Ice => ([0xa5, 0xf3, 0xfc], [0x22, 0xd3, 0xee], [0x3b, 0x82, 0xf6]),
            Accent::Coral => ([0xff, 0xb3, 0xa3], [0xff, 0x6b, 0x5b], [0xe2, 0x3e, 0x56]),
            Accent::Amber => ([0xff, 0xe0, 0x8a], [0xf5, 0x9e, 0x0b], [0xe0, 0x57, 0x0b]),
            Accent::Pistachio => ([0xc6, 0xef, 0xa8], [0x8f, 0xcf, 0x6a], [0x35, 0xb5, 0x8b]),
            Accent::Fuchsia => ([0xf0, 0xab, 0xfc], [0xd9, 0x46, 0xef], [0xa8, 0x55, 0xf7]),
            Accent::Steel => ([0xb8, 0xc4, 0xd4], [0x64, 0x74, 0x8b], [0x33, 0x41, 0x55]),
        }
    }
}

/// Параметры стекла WBSGlass — тот же рецепт, что в WBS Kit (значения 0–100).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WbsGlass {
    /// Полупрозрачное окно и стеклянные панели с кромкой-преломлением.
    pub on: bool,
    /// Оттенок палитры на стекле (радиальный тинт и затемнение).
    pub tint: u8,
    /// Толщина и яркость преломляющей кромки (0.8 + refract × 0.055 px).
    pub refract: u8,
    /// Заливка поверхности панелей: 0 — почти прозрачная, 100 — плотная.
    pub surface: u8,
}

impl Default for WbsGlass {
    fn default() -> Self {
        Self {
            on: true,
            tint: 50,
            refract: 67,
            surface: 62,
        }
    }
}

#[allow(dead_code)] // эталонные формулы WBSGlass: в Tauri-интерфейсе стекло считает CSS, тесты сверяют числа
impl WbsGlass {
    /// Плотность панели (доля непрозрачности), как в wbsglass.css:
    /// surface 0 → 0.25/0.24, 62 → 0.597/0.624, 100 → 0.81/0.86.
    pub fn surface_alpha_top(&self) -> f32 {
        (self.surface.min(100) as f32 * 0.0056 + 0.25).clamp(0.2, 0.88)
    }

    pub fn surface_alpha_bottom(&self) -> f32 {
        (self.surface.min(100) as f32 * 0.0062 + 0.24).clamp(0.2, 0.9)
    }

    /// Тинт 50 → 0.07 (радиальный) и 0.07/0.045 (линейный тёмный).
    pub fn tint_radial(&self) -> f32 {
        self.tint.min(100) as f32 * 0.0014
    }

    pub fn tint_dark_top(&self) -> f32 {
        self.tint.min(100) as f32 * 0.0014
    }

    pub fn tint_dark_bottom(&self) -> f32 {
        self.tint.min(100) as f32 * 0.0009
    }

    /// Толщина кромки: 0.8 + refract × 0.055 px (67 → ~4.5 px).
    pub fn ring_px(&self) -> f32 {
        0.8 + self.refract.min(100) as f32 * 0.055
    }
}

/// Конфиг приложения. Все поля имеют значения по умолчанию, поэтому старые
/// и частично заполненные файлы продолжают работать после обновлений.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Путь к текущему файлу обоев: видео (MP4, MOV, WMV, AVI, MKV, WebM) или фото (JPG, PNG, BMP, GIF, WebP).
    pub video: Option<String>,
    pub fit: FitMode,
    /// Скорость воспроизведения: ступени 0.5–1.5× (см. [`SPEED_STEPS`]).
    pub speed: f32,
    /// Предел частоты кадров: 0 — как в ролике, иначе 24/30/60/120.
    pub fps_limit: u32,
    /// Визуальные фильтры кадра.
    pub effects: Effects,
    /// Id активного плейлиста из `playlists.json` (как `assignment.playlist`
    /// в RustyWallpaper). `None` — играет одиночный файл `video`.
    pub active_playlist: Option<String>,
    /// Индекс текущего элемента активного плейлиста (сохраняется между
    /// запусками, как `assignment.playlist_index` в референсе).
    pub playlist_index: usize,
    /// Устаревшее поле старых конфигов (<= 1.0.x): плоский список путей.
    /// При запуске мигрируется в `playlists.json` (`playlist::migrate_legacy_playlist`).
    pub playlist: Vec<String>,
    /// Устаревшее: интервал в минутах старого плейлиста. 0 — «по окончании ролика».
    pub playlist_interval_min: u32,
    pub autostart: bool,
    pub start_minimized: bool,
    pub pause_on_fullscreen: bool,
    /// Пауза при работе ноутбука от батареи.
    pub pause_on_battery: bool,
    /// Пауза, пока сеанс Windows заблокирован.
    pub pause_on_lock: bool,
    /// Пауза в удалённом сеансе (RDP).
    pub pause_on_remote: bool,
    /// Глобальные горячие клавиши: Ctrl+Alt+P (пауза), Ctrl+Alt+N (следующие обои).
    pub hotkeys: bool,
    pub theme: ThemeMode,
    pub accent: Accent,
    /// Стекло WBSGlass: прозрачное окно, тёмная вуаль, панели с преломляющей кромкой.
    pub wbsglass: WbsGlass,
    /// Тихо проверять обновления при запуске (один запрос манифеста; установка — по кнопке).
    pub check_updates: bool,
    /// Последний размер окна настроек [width, height].
    pub window_size: Option<[f32; 2]>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            video: None,
            fit: FitMode::Cover,
            speed: 1.0,
            fps_limit: 0,
            effects: Effects::default(),
            active_playlist: None,
            playlist_index: 0,
            playlist: Vec::new(),
            playlist_interval_min: 0,
            autostart: false,
            start_minimized: false,
            pause_on_fullscreen: true,
            pause_on_battery: false,
            pause_on_lock: false,
            pause_on_remote: false,
            hotkeys: true,
            theme: ThemeMode::Dark,
            accent: Accent::Amethyst,
            wbsglass: WbsGlass::default(),
            check_updates: true,
            // None — размер по умолчанию из tauri.conf.json (1120×740).
            window_size: None,
        }
    }
}

impl Config {
    /// Разобрать JSON конфига (терпимо к BOM в начале файла — его добавляют
    /// Блокнот и PowerShell).
    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str::<Config>(text.trim_start_matches('\u{feff}'))
    }

    /// Загрузить конфиг; при отсутствии или повреждении файла вернуть значения по умолчанию.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| Config::from_json(&text).ok())
            .unwrap_or_default()
    }

    pub fn load_default() -> Self {
        Config::load(&config_path())
    }

    /// Атомарно сохранить конфиг (через временный файл).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let data = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn save_default(&self) -> std::io::Result<()> {
        self.save(&config_path())
    }

    pub fn video_path(&self) -> Option<PathBuf> {
        self.video
            .as_ref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
    }

    /// Скорость, приведённая к ближайшей ступени интерфейса (0.5–1.5×).
    /// Защищает от мусора в конфиге и гарантирует, что подсветка в UI
    /// совпадает с реальной скоростью воспроизведения.
    pub fn speed_clamped(&self) -> f32 {
        if !self.speed.is_finite() {
            return 1.0;
        }
        SPEED_STEPS
            .iter()
            .copied()
            .min_by(|a, b| (a - self.speed).abs().total_cmp(&(b - self.speed).abs()))
            .unwrap_or(1.0)
    }

    /// Устаревший список путей старого конфига (без пустых строк).
    pub fn legacy_playlist_paths(&self) -> Vec<PathBuf> {
        self.playlist
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    }
}

/// Поддерживаемые типы обоев по расширению файла.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Video,
    Image,
}

pub fn media_kind(path: &Path) -> MediaKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "bmp" | "gif" | "webp" | "tif" | "tiff" => MediaKind::Image,
        _ => MediaKind::Video,
    }
}

/// `%APPDATA%\WBS Live Wallpaper`
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(APP_DIR_NAME))
}

/// `%APPDATA%\WBS Live Wallpaper\config.json`
pub fn config_path() -> PathBuf {
    config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("config.json")
}

/// `%LOCALAPPDATA%\WBS Live Wallpaper` — логи.
pub fn log_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(APP_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wbs-lw-test-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_are_sane() {
        let c = Config::default();
        assert_eq!(c.fit, FitMode::Cover);
        assert_eq!(c.theme, ThemeMode::Dark);
        assert_eq!(c.accent, Accent::Amethyst);
        assert!(c.pause_on_fullscreen);
        assert!(!c.autostart);
        assert!(!c.start_minimized);
        assert!(c.video.is_none());
    }

    #[test]
    fn new_defaults_keep_old_behaviour() {
        let c = Config::default();
        assert_eq!(c.speed, 1.0);
        assert_eq!(c.fps_limit, 0);
        assert!(c.effects.is_default());
        assert!(c.active_playlist.is_none());
        assert_eq!(c.playlist_index, 0);
        assert!(c.playlist.is_empty());
        assert_eq!(c.playlist_interval_min, 0);
        assert!(!c.pause_on_battery && !c.pause_on_lock && !c.pause_on_remote);
        assert!(c.hotkeys);
        assert_eq!(c.speed_clamped(), 1.0);
        let bad = Config {
            speed: f32::NAN,
            ..Config::default()
        };
        assert_eq!(bad.speed_clamped(), 1.0);
        let fast = Config {
            speed: 99.0,
            ..Config::default()
        };
        assert_eq!(fast.speed_clamped(), 1.5);
        // Значения вне сетки интерфейса округляются к ближайшей ступени.
        let near = Config {
            speed: 0.7,
            ..Config::default()
        };
        assert_eq!(near.speed_clamped(), 0.75);
        let slow = Config {
            speed: -3.0,
            ..Config::default()
        };
        assert_eq!(slow.speed_clamped(), 0.5);
        for step in SPEED_STEPS {
            let c = Config {
                speed: step,
                ..Config::default()
            };
            assert_eq!(c.speed_clamped(), step);
        }
    }

    #[test]
    fn fit_modes_roundtrip_kebab_case() {
        for (fit, json) in [
            (FitMode::Cover, "\"cover\""),
            (FitMode::Contain, "\"contain\""),
            (FitMode::Stretch, "\"stretch\""),
            (FitMode::Center, "\"center\""),
        ] {
            let s = serde_json::to_string(&fit).unwrap();
            assert_eq!(s, json);
            let back: FitMode = serde_json::from_str(json).unwrap();
            assert_eq!(back, fit);
        }
        assert_eq!(FitMode::Cover.label(), "Заполнить");
        assert_eq!(FitMode::Center.label(), "По центру");
    }

    #[test]
    fn effects_shader_params() {
        let (fx, fx2) = Effects::default().shader_params();
        assert_eq!(fx, [0.0, 1.0, 1.0, 0.0]);
        assert_eq!(fx2, [0.0, 0.0, 0.0, 0.0]);
        let e = Effects {
            brightness: 50,
            contrast: -50,
            saturation: 100,
            hue: 90,
            sharpness: 100,
        };
        let (fx, fx2) = e.shader_params();
        assert!((fx[0] - 0.5).abs() < 1e-6);
        assert!((fx[1] - 0.5).abs() < 1e-6);
        assert!((fx[2] - 2.0).abs() < 1e-6);
        assert!((fx[3] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((fx2[0] - 1.5).abs() < 1e-6);
        // Мусорные значения обрезаются.
        let wild = Effects {
            brightness: 999,
            contrast: -999,
            saturation: 999,
            hue: 999,
            sharpness: 999,
        }
        .shader_params();
        assert_eq!(wild.0[0], 1.0);
        assert_eq!(wild.0[1], 0.0);
        assert_eq!(wild.0[2], 2.0);
        assert!((wild.0[3] - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!(wild.1[0], 1.5);
    }

    #[test]
    fn media_kind_by_extension() {
        assert_eq!(media_kind(Path::new(r"D:\a\b.MP4")), MediaKind::Video);
        assert_eq!(media_kind(Path::new(r"D:\a\photo.JPG")), MediaKind::Image);
        assert_eq!(media_kind(Path::new(r"D:\a\pic.webp")), MediaKind::Image);
        assert_eq!(media_kind(Path::new(r"D:\a\anim.gif")), MediaKind::Image);
        assert_eq!(media_kind(Path::new("noext")), MediaKind::Video);
    }

    #[test]
    fn playlist_paths_filters_blank() {
        let c = Config {
            playlist: vec!["  ".into(), r"D:\a.mp4".into(), r" D:\b.jpg ".into()],
            ..Config::default()
        };
        let p = c.legacy_playlist_paths();
        assert_eq!(
            p,
            vec![PathBuf::from(r"D:\a.mp4"), PathBuf::from(r"D:\b.jpg")]
        );
    }

    #[test]
    fn roundtrip_through_file() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join("config.json");
        let cfg = Config {
            video: Some(r"C:\Users\awopa\Videos\обои с пробелами.mp4".into()),
            fit: FitMode::Contain,
            speed: 1.25,
            fps_limit: 30,
            effects: Effects {
                brightness: 12,
                contrast: -8,
                saturation: 20,
                hue: -45,
                sharpness: 30,
            },
            active_playlist: Some("pl-1".into()),
            playlist_index: 2,
            playlist: vec![r"D:\roll.mp4".into(), r"D:\photo.jpg".into()],
            playlist_interval_min: 15,
            pause_on_battery: true,
            pause_on_lock: true,
            pause_on_remote: true,
            hotkeys: false,
            autostart: true,
            start_minimized: true,
            pause_on_fullscreen: false,
            theme: ThemeMode::Light,
            accent: Accent::Ice,
            wbsglass: WbsGlass {
                on: true,
                tint: 30,
                refract: 80,
                surface: 45,
            },
            check_updates: false,
            window_size: Some([1280.0, 800.0]),
        };
        cfg.save(&path).unwrap();
        let loaded = Config::load(&path);
        assert_eq!(cfg, loaded);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_json_keeps_defaults() {
        let dir = temp_dir("partial");
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{"fit":"contain","accent":"coral","video":"D:\\roll.mp4"}"#,
        )
        .unwrap();
        let c = Config::load(&path);
        assert_eq!(c.fit, FitMode::Contain);
        assert_eq!(c.accent, Accent::Coral);
        assert_eq!(c.video.as_deref(), Some(r"D:\roll.mp4"));
        assert_eq!(c.theme, ThemeMode::Dark);
        assert!(c.pause_on_fullscreen);
        assert!(c.wbsglass.on);
        assert_eq!(c.wbsglass.surface, 62);
        assert!(c.check_updates);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf8_bom_json_loads() {
        let dir = temp_dir("bom");
        let path = dir.join("config.json");
        let text = "\u{feff}{\"fit\":\"center\",\"speed\":0.5,\"effects\":{\"contrast\":25}}";
        fs::write(&path, text).unwrap();
        let c = Config::load(&path);
        assert_eq!(c.fit, FitMode::Center);
        assert_eq!(c.speed, 0.5);
        assert_eq!(c.effects.contrast, 25);
        assert!(c.pause_on_fullscreen);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_json_falls_back_to_defaults() {
        let dir = temp_dir("broken");
        let path = dir.join("config.json");
        fs::write(&path, "{ this is not json").unwrap();
        assert_eq!(Config::load(&path), Config::default());
        assert_eq!(Config::load(&dir.join("missing.json")), Config::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_video_is_none() {
        let mut c = Config {
            video: Some("   ".into()),
            ..Config::default()
        };
        assert!(c.video_path().is_none());
        c.video = Some("D:\\a.mp4".into());
        assert_eq!(c.video_path().unwrap(), PathBuf::from(r"D:\a.mp4"));
    }
}
