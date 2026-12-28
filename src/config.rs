//! Настройки WBS Live Wallpaper и пути пользовательских данных.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "WBS Live Wallpaper";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_DISPLAY_NAME: &str = "WBS Live Wallpaper";

/// Как вписывать видео в экран.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FitMode {
    /// Заполнить экран, обрезая лишнее по краям (по умолчанию).
    Cover,
    /// Вписать целиком, с чёрными полями.
    Contain,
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
    /// Путь к MP4-файлу с обоями.
    pub video: Option<String>,
    pub fit: FitMode,
    pub autostart: bool,
    pub start_minimized: bool,
    pub pause_on_fullscreen: bool,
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
            autostart: false,
            start_minimized: false,
            pause_on_fullscreen: true,
            theme: ThemeMode::Dark,
            accent: Accent::Amethyst,
            wbsglass: WbsGlass::default(),
            check_updates: true,
            window_size: Some([1040.0, 700.0]),
        }
    }
}

impl Config {
    /// Загрузить конфиг; при отсутствии или повреждении файла вернуть значения по умолчанию.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Config>(&text).ok())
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
    fn roundtrip_through_file() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join("config.json");
        let cfg = Config {
            video: Some(r"C:\Users\awopa\Videos\обои с пробелами.mp4".into()),
            fit: FitMode::Contain,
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
