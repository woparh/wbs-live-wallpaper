//! Общее состояние приложения, доступное UI, оболочке и потоку рендера.

use std::path::PathBuf;
use std::sync::Arc;

use crate::config::Config;
use crate::render::mf::VideoInfo;

/// Будильник интерфейса: оболочка и поток обновлений дёргают его, чтобы окно
/// перечитало состояние (в Tauri — событие `state-changed`).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq)]
pub enum EngineStatus {
    /// Видео не выбрано или движок ещё не запустился.
    Idle,
    Playing,
    Paused,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct PreviewImage {
    pub width: u32,
    pub height: u32,
    /// RGBA8, top-down.
    pub rgba: Vec<u8>,
}

pub struct AppState {
    pub config: Config,
    pub status: EngineStatus,
    pub info: Option<VideoInfo>,
    pub preview: Option<PreviewImage>,
    /// Увеличивается при каждом новом превью — UI понимает, когда обновить текстуру.
    pub preview_seq: u64,
    pub file_size: u64,
    /// Файл, который сейчас реально показан (обновляется потоком рендера,
    /// включая переключения плейлиста).
    pub current: Option<PathBuf>,
    pub manual_pause: bool,
    /// Причина автопаузы: «полный экран», «сеанс заблокирован», «удалённый сеанс»,
    /// «работа от батареи» или пустая строка.
    pub overlay_reason: String,
    pub overlay_pause: bool,
    /// Фактический интервал автосмены активного плейлиста в секундах:
    /// `None` — плейлист не вращается, `Some(0)` — вручную или автосмена
    /// остановлена в конце списка без цикла (`rotation.playlist.seconds`).
    pub rotation_seconds: Option<u32>,
    pub attached: bool,
    pub error: Option<String>,
    pub window_visible: bool,
}

/// Команды оболочки/других экземпляров для потока UI (egui).
#[derive(Debug, Default)]
pub struct UiInbox {
    pub show: bool,
    pub pick_video: bool,
    pub set_video: Option<PathBuf>,
    pub exit: bool,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            status: EngineStatus::Idle,
            info: None,
            preview: None,
            preview_seq: 0,
            file_size: 0,
            current: None,
            manual_pause: false,
            overlay_reason: String::new(),
            overlay_pause: false,
            rotation_seconds: None,
            attached: false,
            error: None,
            window_visible: true,
        }
    }

    pub fn video_path(&self) -> Option<PathBuf> {
        self.config.video_path()
    }

    pub fn set_error(&mut self, msg: String) {
        self.error = Some(msg.clone());
        self.status = EngineStatus::Error(msg);
    }
}
