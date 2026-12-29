//! Команды Tauri для интерфейса (WebView2): снимок состояния, библиотека,
//! плейлисты, настройки, обновления и управление окном.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::config::{Accent, Config, Effects, FitMode, APP_VERSION};
use crate::render::RenderCommand;
use crate::shell::ShellShared;
use crate::state::{EngineStatus, Wake};
use crate::update::{Availability, UpdatePhase, UpdateSlot};
use crate::{dialog, library, playlist, shell, update};

/// Общее состояние бэкенда, доступное командам через `State<AppCtx>`.
pub struct AppCtx {
    pub shared: Arc<ShellShared>,
    pub update: UpdateSlot,
}

impl AppCtx {
    pub fn wake(&self) -> Wake {
        self.shared
            .wake
            .get()
            .cloned()
            .unwrap_or_else(|| Arc::new(|| {}))
    }
}

// ───────────────────────── Снимок состояния ─────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct VideoInfoOut {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_s: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateOut {
    /// idle | checking | uptodate | available | downloading | ready | installing | error
    pub phase: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: String,
    pub date: String,
    pub kind: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}

/// Акцентная палитра для страницы «Настройки».
#[derive(Debug, Clone, Serialize)]
pub struct AccentOut {
    pub id: String,
    pub label: String,
    /// Тройка hex-цветов градиента (start, mid, end).
    pub colors: [String; 3],
}

/// Режим раскладки обоев на экране.
#[derive(Debug, Clone, Serialize)]
pub struct FitOptionOut {
    pub id: String,
    pub label: String,
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn accents_out() -> Vec<AccentOut> {
    Accent::ALL
        .iter()
        .map(|&a| {
            let (c1, c2, c3) = a.colors();
            AccentOut {
                id: a.id().to_string(),
                label: a.label().to_string(),
                colors: [hex(c1), hex(c2), hex(c3)],
            }
        })
        .collect()
}

fn fit_options_out() -> Vec<FitOptionOut> {
    FitMode::ALL
        .iter()
        .map(|&f| FitOptionOut {
            id: f.id().to_string(),
            label: f.label().to_string(),
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub config: Config,
    /// idle | playing | paused | error
    pub status: String,
    pub status_label: String,
    /// ok | warn | err | muted
    pub status_tone: String,
    pub info: Option<VideoInfoOut>,
    pub file_size: u64,
    pub current: Option<String>,
    pub current_name: Option<String>,
    pub manual_pause: bool,
    pub overlay_pause: bool,
    pub overlay_reason: String,
    pub attached: bool,
    pub error: Option<String>,
    pub preview_seq: u64,
    pub rotation_seconds: Option<u32>,
    pub active_playlist_name: Option<String>,
    pub update: UpdateOut,
    pub version: String,
    pub window_visible: bool,
    /// Справочники для интерфейса: палитры, раскладки, ступени скорости и интервалы плейлиста.
    pub accents: Vec<AccentOut>,
    pub fit_options: Vec<FitOptionOut>,
    pub speed_steps: Vec<f32>,
    pub interval_steps: Vec<u32>,
}

fn update_out(slot: &UpdateSlot) -> UpdateOut {
    let st = update::snapshot(slot);
    let (phase, done, total, ready_version, error) = match &st.phase {
        UpdatePhase::Idle => ("idle", 0, 0, None, None),
        UpdatePhase::Checking => ("checking", 0, 0, None, None),
        UpdatePhase::UpToDate => ("uptodate", 0, 0, None, None),
        UpdatePhase::Available => ("available", 0, 0, None, None),
        UpdatePhase::Downloading { done, total } => ("downloading", *done, *total, None, None),
        UpdatePhase::Ready { version, .. } => ("ready", 0, 0, Some(version.clone()), None),
        UpdatePhase::Installing => ("installing", 0, 0, None, None),
        UpdatePhase::Error(e) => ("error", 0, 0, None, Some(e.clone())),
    };
    let (latest_version, notes, date, kind) = match &st.manifest {
        Some(m) => {
            let kind = match m.availability(APP_VERSION) {
                Ok(Availability::Patch(_)) => "patch",
                Ok(Availability::Setup(_)) => "setup",
                Ok(Availability::NoAsset) | Err(_) => "none",
            };
            (
                Some(m.version.clone()),
                m.notes.clone(),
                m.date.clone(),
                kind.to_string(),
            )
        }
        None => (
            ready_version,
            String::new(),
            String::new(),
            "none".to_string(),
        ),
    };
    UpdateOut {
        phase: phase.to_string(),
        current_version: APP_VERSION.to_string(),
        latest_version,
        notes,
        date,
        kind,
        done,
        total,
        error,
    }
}

#[tauri::command]
pub fn snapshot(state: State<'_, AppCtx>) -> Snapshot {
    let s = state.shared.state.lock().unwrap_or_else(|e| e.into_inner());
    let (status, status_label, status_tone) = match &s.status {
        EngineStatus::Error(_) => ("error", "Ошибка".to_string(), "err"),
        EngineStatus::Idle => ("idle", "Обои не выбраны".to_string(), "muted"),
        EngineStatus::Paused => {
            let label = if s.overlay_pause {
                if s.overlay_reason.is_empty() {
                    "Пауза · автопауза".to_string()
                } else {
                    format!("Пауза · {}", s.overlay_reason)
                }
            } else {
                "Пауза".to_string()
            };
            ("paused", label, "warn")
        }
        EngineStatus::Playing => {
            if s.info.is_some() && s.attached {
                ("playing", "Обои активны".to_string(), "ok")
            } else if s.info.is_some() {
                ("connecting", "Подключение…".to_string(), "warn")
            } else {
                ("starting", "Запуск…".to_string(), "muted")
            }
        }
    };
    let current_name = s.current.as_ref().and_then(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| Some(p.to_string_lossy().into_owned()))
    });
    let active_playlist_name = s.config.active_playlist.as_ref().and_then(|id| {
        playlist::load_playlists()
            .into_iter()
            .find(|p| &p.id == id)
            .map(|p| p.name)
    });
    let mut out = Snapshot {
        config: s.config.clone(),
        status: status.to_string(),
        status_label,
        status_tone: status_tone.to_string(),
        info: s.info.map(|i| VideoInfoOut {
            width: i.width,
            height: i.height,
            fps: i.fps,
            duration_s: i.duration_s,
        }),
        file_size: s.file_size,
        current: s.current.as_ref().map(|p| p.to_string_lossy().into_owned()),
        current_name,
        manual_pause: s.manual_pause,
        overlay_pause: s.overlay_pause,
        overlay_reason: s.overlay_reason.clone(),
        attached: s.attached,
        error: s.error.clone(),
        preview_seq: s.preview_seq,
        rotation_seconds: s.rotation_seconds,
        active_playlist_name,
        update: UpdateOut {
            phase: "idle".into(),
            current_version: APP_VERSION.into(),
            latest_version: None,
            notes: String::new(),
            date: String::new(),
            kind: "none".into(),
            done: 0,
            total: 0,
            error: None,
        },
        version: APP_VERSION.to_string(),
        window_visible: s.window_visible,
        accents: accents_out(),
        fit_options: fit_options_out(),
        speed_steps: crate::config::SPEED_STEPS.to_vec(),
        interval_steps: playlist::INTERVAL_STEPS.to_vec(),
    };
    drop(s);
    // Снимок обновлений берём отдельно, чтобы не смешивать локи.
    out.update = update_out(&state.update);
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewOut {
    pub seq: u64,
    pub url: String,
}

/// Текущее превью кадра (PNG data URL). Кодируем только при смене `preview_seq`.
#[tauri::command]
pub fn get_preview(state: State<'_, AppCtx>) -> Result<Option<PreviewOut>, String> {
    let (seq, img) = {
        let s = state
            .shared
            .state
            .lock()
            .map_err(|_| "Состояние недоступно".to_string())?;
        (s.preview_seq, s.preview.clone())
    };
    let Some(img) = img else {
        return Ok(None);
    };
    if img.width == 0
        || img.height == 0
        || img.rgba.len() != (img.width as usize * img.height as usize * 4)
    {
        return Ok(None);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&img.rgba)
            .map_err(|e| e.to_string())?;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&out);
    Ok(Some(PreviewOut {
        seq,
        url: format!("data:image/png;base64,{b64}"),
    }))
}

// ───────────────────────── Управление обоями ─────────────────────────

#[tauri::command]
pub fn force_apply(state: State<'_, AppCtx>) {
    shell::force_apply(&state.shared);
}

#[tauri::command]
pub fn toggle_pause(state: State<'_, AppCtx>) {
    shell::toggle_pause(&state.shared);
}

#[tauri::command]
pub fn prev_media(state: State<'_, AppCtx>) {
    shell::prev_media(&state.shared);
}

#[tauri::command]
pub fn next_media(state: State<'_, AppCtx>) {
    shell::next_media(&state.shared);
}

/// Импортировать файл в библиотеку, поставить обоями и сохранить конфиг.
/// Возвращает путь файла в библиотеке.
pub fn apply_video_inner(shared: &Arc<ShellShared>, path: &Path) -> Result<String, String> {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if !abs.is_file() {
        let msg = format!("Файл не найден: {}", abs.display());
        if let Ok(mut s) = shared.state.lock() {
            s.error = Some(msg.clone());
        }
        return Err(msg);
    }
    let lib_path = match library::import_file(&abs) {
        Ok(p) => p,
        Err(e) => {
            if let Ok(mut s) = shared.state.lock() {
                s.error = Some(e.clone());
            }
            return Err(e);
        }
    };
    let lib_str = lib_path.to_string_lossy().into_owned();
    crate::log::info(&format!("выбраны обои: {}", lib_path.display()));
    let cfg = match shared.state.lock() {
        Ok(mut s) => {
            s.config.video = Some(lib_str.clone());
            s.config.active_playlist = None;
            s.config.playlist_index = 0;
            s.error = None;
            Some(s.config.clone())
        }
        Err(_) => None,
    };
    if let Some(cfg) = cfg {
        if let Err(e) = cfg.save_default() {
            crate::log::error(&format!("config save: {e}"));
            if let Ok(mut s) = shared.state.lock() {
                s.error = Some(format!("Не удалось сохранить настройки: {e}"));
            }
        }
    }
    let _ = shared.render_tx.send(RenderCommand::SetVideo(lib_path));
    Ok(lib_str)
}

/// Диалог «Выбрать обои» (одиночный файл) и сразу применить.
#[tauri::command]
pub async fn pick_video_dialog(app: AppHandle) -> Result<Option<String>, String> {
    let owner = dialog::settings_window();
    let Some(path) = dialog::pick_video(owner) else {
        return Ok(None);
    };
    let ctx = app.state::<AppCtx>();
    let lib = apply_video_inner(&ctx.shared, &path)?;
    Ok(Some(lib))
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportOut {
    pub paths: Vec<String>,
    pub existing: usize,
    pub skipped: usize,
}

impl From<library::ImportReport> for ImportOut {
    fn from(r: library::ImportReport) -> Self {
        Self {
            paths: r
                .paths
                .into_iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            existing: r.existing,
            skipped: r.skipped,
        }
    }
}

/// «Добавить…»: мультивыбор видео и фото → импорт в библиотеку без запуска.
#[tauri::command]
pub async fn import_dialog() -> Result<Option<ImportOut>, String> {
    let owner = dialog::settings_window();
    let files = dialog::pick_playlist(owner);
    if files.is_empty() {
        return Ok(None);
    }
    Ok(Some(library::import_files(&files).into()))
}

/// Импорт файлов, перетащенных в окно (drag & drop Tauri).
#[tauri::command]
pub async fn import_paths(paths: Vec<String>) -> Result<ImportOut, String> {
    let buf: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    Ok(library::import_files(&buf).into())
}

/// Применить файл из библиотеки (или путь с диска) как текущие обои.
#[tauri::command]
pub fn apply_video(state: State<'_, AppCtx>, path: String) -> Result<String, String> {
    apply_video_inner(&state.shared, Path::new(&path))
}

// ───────────────────────── Библиотека ─────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct LibraryOut {
    pub items: Vec<library::LibraryItem>,
    pub recent: Vec<String>,
}

#[tauri::command]
pub fn library_list() -> LibraryOut {
    LibraryOut {
        items: library::scan_library(),
        recent: library::recent_paths()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    }
}

#[tauri::command]
pub fn toggle_favorite(path: String) -> Result<bool, String> {
    if !library::in_library(Path::new(&path)) {
        return Err("Файл не из библиотеки".into());
    }
    Ok(library::toggle_favorite(Path::new(&path)))
}

#[tauri::command]
pub fn delete_library_item(state: State<'_, AppCtx>, path: String) -> Result<(), String> {
    library::remove_item(Path::new(&path))?;
    let shared = &state.shared;
    let is_current = shared
        .state
        .lock()
        .map(|s| {
            s.config
                .video_path()
                .is_some_and(|v| library::same_path(&v, Path::new(&path)))
        })
        .unwrap_or(false);
    if is_current {
        let cfg = if let Ok(mut s) = shared.state.lock() {
            s.config.video = None;
            Some(s.config.clone())
        } else {
            None
        };
        if let Some(cfg) = cfg {
            if let Err(e) = cfg.save_default() {
                crate::log::error(&format!("config save: {e}"));
            }
        }
    }
    Ok(())
}

// ───────────────────────── Настройки ─────────────────────────

#[tauri::command]
pub fn set_config(
    state: State<'_, AppCtx>,
    key: String,
    value: serde_json::Value,
) -> Result<Config, String> {
    let shared = &state.shared;
    let mut refresh = false;
    let mut hotkeys: Option<bool> = None;
    let cfg = {
        let mut s = shared
            .state
            .lock()
            .map_err(|_| "Состояние недоступно".to_string())?;
        let cfg = &mut s.config;
        match key.as_str() {
            "fit" => {
                cfg.fit = serde_json::from_value(value).map_err(|e| e.to_string())?;
                refresh = true;
            }
            "effects" => {
                cfg.effects = serde_json::from_value::<Effects>(value)
                    .map_err(|e| e.to_string())?
                    .normalized();
                refresh = true;
            }
            "speed" => {
                let v: f64 = serde_json::from_value(value).map_err(|e| e.to_string())?;
                if v.is_finite() {
                    cfg.speed = (v as f32).clamp(0.25, 3.0);
                }
            }
            "fps_limit" => {
                cfg.fps_limit = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "pause_on_fullscreen" => {
                cfg.pause_on_fullscreen =
                    serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "pause_on_battery" => {
                cfg.pause_on_battery = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "pause_on_lock" => {
                cfg.pause_on_lock = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "pause_on_remote" => {
                cfg.pause_on_remote = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "hotkeys" => {
                let v: bool = serde_json::from_value(value).map_err(|e| e.to_string())?;
                cfg.hotkeys = v;
                hotkeys = Some(v);
            }
            "autostart" => {
                let v: bool = serde_json::from_value(value).map_err(|e| e.to_string())?;
                // Системную запись автозапуска трогаем только при изменении настройки.
                if v != cfg.autostart {
                    crate::autostart::sync(v).map_err(|e| format!("Автозапуск: {e}"))?;
                }
                cfg.autostart = v;
            }
            "start_minimized" => {
                cfg.start_minimized = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "check_updates" => {
                cfg.check_updates = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "theme" => {
                cfg.theme = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "accent" => {
                cfg.accent = serde_json::from_value(value).map_err(|e| e.to_string())?;
            }
            "wbsglass" => {
                let mut g: crate::config::WbsGlass =
                    serde_json::from_value(value).map_err(|e| e.to_string())?;
                g.tint = g.tint.min(100);
                g.refract = g.refract.min(100);
                g.surface = g.surface.min(100);
                cfg.wbsglass = g;
            }
            other => return Err(format!("Неизвестная настройка: {other}")),
        }
        cfg.clone()
    };
    if let Err(e) = cfg.save_default() {
        crate::log::error(&format!("config save: {e}"));
        if let Ok(mut s) = shared.state.lock() {
            s.error = Some(format!("Не удалось сохранить настройки: {e}"));
        }
    }
    if refresh {
        let _ = shared.render_tx.send(RenderCommand::Refresh);
    }
    if let Some(v) = hotkeys {
        shell::apply_hotkeys(v);
    }
    Ok(cfg)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Backup {
    #[serde(default)]
    config: Option<Config>,
    #[serde(default)]
    playlists: Vec<playlist::Playlist>,
    #[serde(default)]
    favorites: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ExportOut {
    pub path: String,
}

/// Экспорт настроек, плейлистов и избранного в JSON (диалог сохранения).
#[tauri::command]
pub async fn export_settings(app: AppHandle) -> Result<Option<ExportOut>, String> {
    let owner = dialog::settings_window();
    let Some(path) = dialog::pick_settings_save(owner) else {
        return Ok(None);
    };
    let ctx = app.state::<AppCtx>();
    let config = ctx
        .shared
        .state
        .lock()
        .map_err(|_| "Состояние недоступно".to_string())?
        .config
        .clone();
    let playlists = playlist::load_playlists();
    let favorites: Vec<String> = library::scan_library()
        .into_iter()
        .filter(|i| i.favorite)
        .map(|i| i.path)
        .collect();
    let backup = Backup {
        config: Some(config),
        playlists,
        favorites,
    };
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Экспорт не удался: {e}"))?;
    Ok(Some(ExportOut {
        path: path.to_string_lossy().into_owned(),
    }))
}

#[derive(Debug, Serialize)]
pub struct ImportSettingsOut {
    pub config: Config,
    pub playlists_imported: usize,
}

/// Импорт настроек из JSON (диалог открытия). Применяет конфиг, плейлисты,
/// избранное и перезапускает активные обои.
#[tauri::command]
pub async fn import_settings(app: AppHandle) -> Result<Option<ImportSettingsOut>, String> {
    let owner = dialog::settings_window();
    let Some(path) = dialog::pick_settings_open(owner) else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Импорт не удался: {e}"))?;
    let text = text.trim_start_matches('\u{feff}');
    let backup = match serde_json::from_str::<Backup>(text) {
        Ok(b) if b.config.is_some() => b,
        _ => Config::from_json(text)
            .map(|cfg| Backup {
                config: Some(cfg),
                ..Backup::default()
            })
            .map_err(|e| format!("Импорт не удался: {e}"))?,
    };
    let Some(mut cfg) = backup.config else {
        return Err("Импорт не удался: в файле нет настроек".into());
    };
    cfg.speed = cfg.speed_clamped();
    cfg.effects = cfg.effects.normalized();
    let ctx = app.state::<AppCtx>();
    let shared = &ctx.shared;
    let prev_autostart = shared
        .state
        .lock()
        .map(|s| s.config.autostart)
        .unwrap_or(false);
    let mut playlists_imported = 0;
    if !backup.playlists.is_empty() {
        match playlist::save_playlists(&backup.playlists) {
            Ok(()) => playlists_imported = backup.playlists.len(),
            Err(e) => crate::log::warn(&format!("импорт плейлистов: {e}")),
        }
    }
    if let Ok(mut st) = shared.state.lock() {
        st.config = cfg.clone();
        st.error = None;
    }
    if let Err(e) = cfg.save_default() {
        crate::log::error(&format!("config save: {e}"));
    }
    shell::apply_hotkeys(cfg.hotkeys);
    // Автозапуск синхронизируем только если импортируемая настройка отличается
    // от текущей: импорт того же значения не должен трогать системную запись.
    let mut autostart_err: Option<String> = None;
    if cfg.autostart != prev_autostart {
        if let Err(e) = crate::autostart::sync(cfg.autostart) {
            autostart_err = Some(format!("Автозапуск: {e}"));
        }
    }
    // Избранное из резервной копии (по совпадению путей).
    let lib = library::scan_library();
    for fav in &backup.favorites {
        if let Some(item) = lib
            .iter()
            .find(|i| library::same_path(Path::new(&i.path), Path::new(fav)))
        {
            if !item.favorite {
                library::toggle_favorite(Path::new(&item.path));
            }
        }
    }
    // Запуск: активный плейлист или одиночный файл.
    let lists = playlist::load_playlists();
    let active_pl = cfg
        .active_playlist
        .clone()
        .filter(|id| playlist::find(&lists, id).is_some());
    if let Some(id) = active_pl {
        let _ = shared.render_tx.send(RenderCommand::SetPlaylist(Some(id)));
    } else if let Some(v) = cfg.video_path() {
        let _ = shared.render_tx.send(RenderCommand::SetVideo(v));
    }
    ctx.wake();
    if let Some(e) = autostart_err {
        crate::log::warn(&e);
    }
    Ok(Some(ImportSettingsOut {
        config: cfg,
        playlists_imported,
    }))
}

// ───────────────────────── Плейлисты ─────────────────────────

#[tauri::command]
pub fn playlists_list() -> Vec<playlist::Playlist> {
    playlist::load_playlists()
}

#[tauri::command]
pub fn playlist_new(state: State<'_, AppCtx>) -> Result<playlist::Playlist, String> {
    let lists = playlist::load_playlists();
    if lists.len() >= playlist::MAX_PLAYLISTS {
        return Err(format!(
            "Достигнут предел: {} плейлистов",
            playlist::MAX_PLAYLISTS
        ));
    }
    let mut pl = playlist::new_playlist(&lists, playlist::DEFAULT_SECS);
    pl.normalize();
    let mut next = lists;
    next.push(pl.clone());
    playlist::save_playlists(&next).map_err(|e| format!("Не удалось сохранить плейлисты: {e}"))?;
    let _ = state.shared.render_tx.send(RenderCommand::ReloadPlaylist);
    Ok(pl)
}

#[tauri::command]
pub fn playlist_save(
    state: State<'_, AppCtx>,
    mut pl: playlist::Playlist,
) -> Result<Vec<playlist::Playlist>, String> {
    let name_trim = pl.name.trim().to_string();
    pl.name = if name_trim.is_empty() {
        "Плейлист".to_string()
    } else {
        name_trim.chars().take(48).collect()
    };
    pl.normalize();
    if pl.id.trim().is_empty() {
        return Err("У плейлиста нет идентификатора".into());
    }
    let mut lists = playlist::load_playlists();
    if let Some(slot) = lists.iter_mut().find(|p| p.id == pl.id) {
        *slot = pl;
    } else if lists.len() < playlist::MAX_PLAYLISTS {
        lists.push(pl);
    } else {
        return Err(format!(
            "Достигнут предел: {} плейлистов",
            playlist::MAX_PLAYLISTS
        ));
    }
    playlist::save_playlists(&lists).map_err(|e| format!("Не удалось сохранить плейлисты: {e}"))?;
    let _ = state.shared.render_tx.send(RenderCommand::ReloadPlaylist);
    Ok(lists)
}

#[tauri::command]
pub fn playlist_delete(
    state: State<'_, AppCtx>,
    id: String,
) -> Result<Vec<playlist::Playlist>, String> {
    let mut lists = playlist::load_playlists();
    lists.retain(|p| p.id != id);
    playlist::save_playlists(&lists).map_err(|e| format!("Не удалось сохранить плейлисты: {e}"))?;
    let _ = state.shared.render_tx.send(RenderCommand::ReloadPlaylist);
    Ok(lists)
}

#[tauri::command]
pub fn playlist_play(state: State<'_, AppCtx>, id: String) -> Result<(), String> {
    let lists = playlist::load_playlists();
    let Some(pl) = playlist::find(&lists, &id) else {
        return Err("Плейлист не найден".into());
    };
    if !pl.is_playable() {
        return Err("Плейлист пуст — добавьте обои из библиотеки".into());
    }
    let _ = state
        .shared
        .render_tx
        .send(RenderCommand::SetPlaylist(Some(id)));
    Ok(())
}

// ───────────────────────── Обновления и ссылки ─────────────────────────

#[tauri::command]
pub fn check_update(state: State<'_, AppCtx>) {
    let wake = state.wake();
    update::spawn_check(state.update.clone(), wake);
}

#[tauri::command]
pub fn fetch_update(state: State<'_, AppCtx>) {
    let wake = state.wake();
    update::spawn_fetch(state.update.clone(), wake);
}

/// Запустить подготовленный помощник обновления. `true` — приложение сейчас
/// завершится (watcher сохранит размер окна и вызовет `app.exit`).
#[tauri::command]
pub fn install_update(state: State<'_, AppCtx>) -> bool {
    let wake = state.wake();
    if update::start_install(&state.update, &wake, true) {
        if let Ok(mut i) = state.shared.inbox.lock() {
            i.exit = true;
        }
        wake();
        true
    } else {
        false
    }
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Ссылка отклонена".into());
    }
    dialog::open_url(&url)
}

#[tauri::command]
pub fn open_logs() -> Result<(), String> {
    let dir = crate::config::log_dir().ok_or_else(|| "Папка логов недоступна".to_string())?;
    let _ = std::fs::create_dir_all(&dir);
    dialog::open_folder(&dir)
}

#[tauri::command]
pub fn open_config() -> Result<(), String> {
    let dir = crate::config::config_dir().ok_or_else(|| "Папка настроек недоступна".to_string())?;
    let _ = std::fs::create_dir_all(&dir);
    dialog::open_folder(&dir)
}

// ───────────────────────── Окно ─────────────────────────

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Окно не найдено".to_string())?;
    win.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn window_toggle_maximize(app: AppHandle) -> Result<bool, String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Окно не найдено".to_string())?;
    let max = win.is_maximized().map_err(|e| e.to_string())?;
    if max {
        win.unmaximize().map_err(|e| e.to_string())?;
    } else {
        win.maximize().map_err(|e| e.to_string())?;
    }
    Ok(!max)
}

#[tauri::command]
pub fn window_is_maximized(app: AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_maximized().ok())
        .unwrap_or(false)
}

#[tauri::command]
pub fn window_hide(app: AppHandle, state: State<'_, AppCtx>) -> Result<(), String> {
    let win = app
        .get_webview_window("main")
        .ok_or_else(|| "Окно не найдено".to_string())?;
    win.hide().map_err(|e| e.to_string())?;
    if let Ok(mut s) = state.shared.state.lock() {
        s.window_visible = false;
    }
    crate::log::info("скрытие в трей: кнопка заголовка");
    Ok(())
}

#[tauri::command]
pub fn exit_app(state: State<'_, AppCtx>) -> Result<(), String> {
    crate::log::info("выход из приложения");
    if let Ok(mut i) = state.shared.inbox.lock() {
        i.exit = true;
    }
    state.wake();
    Ok(())
}
