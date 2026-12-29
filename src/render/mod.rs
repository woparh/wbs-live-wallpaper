//! Ядро живых обоев: Media Foundation, Direct3D 11, WIC-фото и окно-хост на рабочем столе
//! (дочернее окно `WorkerW` или плавающий слой под окном иконок оболочки).
//!
//! Поток рендера полностью владеет окном-хостом, swap chain и декодером.
//! UI и оболочка общаются с ним командами `RenderCommand`.
//! Настройки (фит, скорость, FPS-лимит, фильтры, плейлист, автопаузы) читаются
//! из общего `AppState` на каждом шаге, поэтому применяются без перезапуска.

pub mod d3d;
pub mod host;
pub mod image;
pub mod math;
pub mod mf;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_B8G8R8X8_UNORM,
};

use crate::config::{media_kind, Effects, FitMode, MediaKind};
use crate::library;
use crate::playlist::{self, Playlist, PlaylistCursor, Rng};
use crate::state::{AppState, EngineStatus, PreviewImage};

use d3d::D3DRenderer;
use host::WallpaperHost;
use mf::{Frame, FrameData, GpuContext, VideoInfo, VideoReader};

pub enum RenderCommand {
    /// Показать одиночный файл (снимает активный плейлист).
    SetVideo(PathBuf),
    /// Запустить плейлист по id (`Some`) или остановить ротацию (`None`).
    SetPlaylist(Option<String>),
    /// Пересчитать активный плейлист после правки в окне (как перечитывание
    /// `playlists.json` в `execute_rotation` референса).
    ReloadPlaylist,
    SetManualPause(bool),
    /// Перерисовать текущий кадр (сменились фит или фильтры) — работает и на паузе.
    Refresh,
    /// Следующий/предыдущий элемент плейлиста; без плейлиста — листание библиотеки.
    Next,
    Previous,
    /// Принудительно перепривязать окно к текущему WorkerW, снять ручную паузу
    /// и показать обои прямо сейчас («Применить принудительно»).
    ForceApply,
    Quit,
}

pub struct RenderShared {
    pub state: Arc<Mutex<AppState>>,
    pub repaint: Arc<dyn Fn() + Send + Sync>,
}

impl RenderShared {
    fn log_state(&self, f: impl FnOnce(&mut AppState)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
        (self.repaint)();
    }
}

/// Запустить поток рендера обоев.
pub fn spawn(
    state: Arc<Mutex<AppState>>,
    rx: Receiver<RenderCommand>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) -> JoinHandle<()> {
    std::thread::Builder::new()
        .name("wbs-render".into())
        .spawn(move || {
            let shared = RenderShared { state, repaint };
            if let Err(e) = render_thread(&shared, &rx) {
                crate::log::error(&format!("render thread: {e}"));
                shared.log_state(|s| s.set_error(e));
            }
        })
        .expect("не удалось запустить поток рендера")
}

/// Что вернуло открытие файла обоев.
enum Opened {
    Video {
        reader: VideoReader,
        first: Frame,
        preview: PreviewImage,
        info: VideoInfo,
        size: u64,
    },
    Image {
        frame: Frame,
        preview: PreviewImage,
        size: u64,
    },
}

/// Открыть обои любого поддерживаемого типа: видео через Media Foundation,
/// фото через WIC (первый кадр GIF — статичное изображение).
fn open_media(
    path: &Path,
    gpu: Option<&GpuContext>,
    renderer: Option<&D3DRenderer>,
) -> Result<Opened, String> {
    match media_kind(path) {
        MediaKind::Image => {
            let (w, h, buf) = image::decode_image(path)?;
            let preview = make_preview_cpu(&buf, w, h);
            let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            Ok(Opened::Image {
                frame: Frame {
                    data: FrameData::Cpu(buf),
                    width: w,
                    height: h,
                },
                preview,
                size,
            })
        }
        MediaKind::Video => {
            let (reader, first, preview, info, size) = open_video(path, gpu, renderer)?;
            Ok(Opened::Video {
                reader,
                first,
                preview,
                info,
                size,
            })
        }
    }
}

/// Текущий активный источник рендера и его таймеры.
struct Active {
    reader: Option<VideoReader>,
    /// Первый кадр нового видео (или кадр, ожидающий показа).
    pending: Option<Frame>,
    /// Предзагруженный следующий проход петли (только для одиночного видео).
    next_reader: Option<(VideoReader, Frame)>,
    /// Статичный кадр фото.
    image: Option<Frame>,
    path: Option<PathBuf>,
    loop_started: Instant,
    item_started: Instant,
    next_due: Instant,
    frames_seen: u64,
    /// В текстуру рендерера уже загружен хотя бы один кадр.
    has_frame: bool,
    frame_size: (u32, u32),
}

impl Active {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            reader: None,
            pending: None,
            next_reader: None,
            image: None,
            path: None,
            loop_started: now,
            item_started: now,
            next_due: now,
            frames_seen: 0,
            has_frame: false,
            frame_size: (0, 0),
        }
    }

    fn clear(&mut self) {
        self.reader = None;
        self.pending = None;
        self.next_reader = None;
        self.image = None;
        self.has_frame = false;
        self.frames_seen = 0;
    }

    fn has_media(&self) -> bool {
        self.reader.is_some() || self.image.is_some()
    }

    /// Сделать открытый файл текущим: сбросить таймеры и обновить состояние UI.
    fn activate(&mut self, shared: &RenderShared, path: PathBuf, opened: Opened) {
        self.activate_impl(shared, path, opened, false);
    }

    /// Перезапуск того же файла на конце ролика (EOS): таймер элемента
    /// (`item_started`) не сбрасывается, иначе короткий ролик без предзагрузки
    /// никогда не доживал бы до смены по dwell-таймеру; превью и недавние
    /// тоже не обновляются повторно.
    fn reactivate_same(&mut self, shared: &RenderShared, path: PathBuf, opened: Opened) {
        self.activate_impl(shared, path, opened, true);
    }

    fn activate_impl(
        &mut self,
        shared: &RenderShared,
        path: PathBuf,
        opened: Opened,
        keep_item_timer: bool,
    ) {
        let now = Instant::now();
        self.next_reader = None;
        self.loop_started = now;
        if !keep_item_timer {
            self.item_started = now;
        }
        self.next_due = now;
        self.frames_seen = 0;
        self.has_frame = false;
        let cur = path.clone();
        match opened {
            Opened::Video {
                reader,
                first,
                preview,
                info,
                size,
            } => {
                if !keep_item_timer {
                    crate::log::info(&format!(
                        "видео открыто: {} ({})",
                        path.display(),
                        if reader.is_gpu() { "GPU" } else { "CPU" }
                    ));
                }
                self.frame_size = (info.width, info.height);
                self.reader = Some(reader);
                self.pending = Some(first);
                self.image = None;
                self.path = Some(path);
                shared.log_state(|s| {
                    s.info = Some(info);
                    if !keep_item_timer {
                        s.preview = Some(preview);
                        s.preview_seq += 1;
                    }
                    s.file_size = size;
                    s.current = Some(cur.clone());
                    s.error = None;
                    s.status = if s.manual_pause || s.overlay_pause {
                        EngineStatus::Paused
                    } else {
                        EngineStatus::Playing
                    };
                });
            }
            Opened::Image {
                frame,
                preview,
                size,
            } => {
                if !keep_item_timer {
                    crate::log::info(&format!("фото открыто: {}", path.display()));
                }
                let (w, h) = (frame.width, frame.height);
                self.frame_size = (w, h);
                self.image = Some(frame);
                self.reader = None;
                self.pending = None;
                self.path = Some(path);
                let info = VideoInfo {
                    width: w,
                    height: h,
                    fps: 0.0,
                    duration_s: 0.0,
                };
                shared.log_state(|s| {
                    s.info = Some(info);
                    if !keep_item_timer {
                        s.preview = Some(preview);
                        s.preview_seq += 1;
                    }
                    s.file_size = size;
                    s.current = Some(cur.clone());
                    s.error = None;
                    s.status = if s.manual_pause || s.overlay_pause {
                        EngineStatus::Paused
                    } else {
                        EngineStatus::Playing
                    };
                });
            }
        }
    }
}

/// Активный плейлист в потоке рендера: копия из `playlists.json` + курсор
/// (порядок с учётом shuffle), как `Rotation` в `controller.rs` референса.
struct Rotation {
    playlist: Playlist,
    cursor: PlaylistCursor,
    rng: Rng,
}

/// Открыть файл и сделать его текущим; при ошибке записать её в лог и
/// состояние (текущий источник при этом не трогаем).
fn open_media_into(
    shared: &RenderShared,
    renderer: &Option<D3DRenderer>,
    gpu: &Option<GpuContext>,
    active: &mut Active,
    path: &Path,
) -> bool {
    match open_media(path, gpu.as_ref(), renderer.as_ref()) {
        Ok(opened) => {
            active.activate(shared, path.to_path_buf(), opened);
            library::record_recent(path);
            true
        }
        Err(e) => {
            crate::log::error(&format!("обои {}: {e}", path.display()));
            shared.log_state(|s| s.set_error(e));
            false
        }
    }
}

/// Перезапустить тот же файл на EOS (предзагрузки не было): таймер элемента
/// сохраняется, недавние и превью не обновляются.
fn reopen_same_into(
    shared: &RenderShared,
    renderer: &Option<D3DRenderer>,
    gpu: &Option<GpuContext>,
    active: &mut Active,
    path: &Path,
) -> bool {
    match open_media(path, gpu.as_ref(), renderer.as_ref()) {
        Ok(opened) => {
            active.reactivate_same(shared, path.to_path_buf(), opened);
            true
        }
        Err(e) => {
            crate::log::error(&format!("обои {}: {e}", path.display()));
            shared.log_state(|s| s.set_error(e));
            false
        }
    }
}

/// Запомнить активный плейлист и индекс текущего элемента в конфиге
/// (как `assignment.playlist` / `assignment.playlist_index` в референсе).
fn mark_playlist_state(shared: &RenderShared, id: Option<&str>, index: usize) {
    let to_save = shared.state.lock().ok().map(|mut s| {
        s.config.active_playlist = id.map(|v| v.to_string());
        s.config.playlist_index = index;
        s.config.clone()
    });
    if let Some(cfg) = to_save {
        if let Err(e) = cfg.save_default() {
            crate::log::warn(&format!("config save: {e}"));
        }
    }
    (shared.repaint)();
}

/// Запомнить одиночные обои (`video`), сняв активный плейлист.
fn mark_single_state(shared: &RenderShared, path: &Path) {
    let to_save = shared.state.lock().ok().map(|mut s| {
        s.config.video = Some(path.to_string_lossy().into_owned());
        s.config.active_playlist = None;
        s.config.playlist_index = 0;
        s.config.clone()
    });
    if let Some(cfg) = to_save {
        if let Err(e) = cfg.save_default() {
            crate::log::warn(&format!("config save: {e}"));
        }
    }
    (shared.repaint)();
}

/// Запомнить фактический интервал вращения для UI (`None` — плейлист не
/// вращается). Вызывается при старте/смене/остановке вращения и при снятии.
fn set_rotation_seconds(shared: &RenderShared, secs: Option<u32>) {
    if let Ok(mut s) = shared.state.lock() {
        if s.rotation_seconds != secs {
            s.rotation_seconds = secs;
            (shared.repaint)();
        }
    }
}

/// Запустить плейлист `id` с элемента `start` (как `--playlist` в референсе:
/// выбирается элемент start, курсор сбрасывается, при shuffle порядок
/// перемешивается). Битый стартовый файл пропускается вперёд по курсору.
/// `None` — плейлист не найден, пуст или ни один элемент не открылся.
fn rotation_begin(
    shared: &RenderShared,
    renderer: &Option<D3DRenderer>,
    gpu: &Option<GpuContext>,
    active: &mut Active,
    id: &str,
    start: usize,
) -> Option<Rotation> {
    let lists = playlist::load_playlists();
    let pl = playlist::find(&lists, id)?.clone();
    if pl.items.is_empty() {
        return None;
    }
    let start = start.min(pl.items.len() - 1);
    let mut rng = Rng::from_entropy();
    let mut cursor = PlaylistCursor::default();
    cursor.reset(&pl, start, &mut rng);
    let mut rot = Rotation {
        playlist: pl,
        cursor,
        rng,
    };
    let path = PathBuf::from(&rot.playlist.items[start]);
    if open_media_into(shared, renderer, gpu, active, &path) {
        mark_playlist_state(shared, Some(&rot.playlist.id), start);
        set_rotation_seconds(shared, Some(rot.playlist.seconds));
        crate::log::info(&format!(
            "плейлист запущен: «{}» ({} эл., интервал {}, перемешивание {}, цикл {})",
            rot.playlist.name,
            rot.playlist.items.len(),
            playlist::interval_label(rot.playlist.seconds),
            if rot.playlist.shuffle {
                "вкл"
            } else {
                "выкл"
            },
            if rot.playlist.looped {
                "вкл"
            } else {
                "выкл"
            },
        ));
        return Some(rot);
    }
    // Стартовый файл не открылся — идём вперёд по курсору (не больше круга).
    let len = rot.playlist.items.len();
    for _ in 0..len.saturating_sub(1) {
        let Some(idx) = rot.cursor.move_(&rot.playlist, 1) else {
            break;
        };
        let path = PathBuf::from(&rot.playlist.items[idx]);
        if open_media_into(shared, renderer, gpu, active, &path) {
            mark_playlist_state(shared, Some(&rot.playlist.id), idx);
            set_rotation_seconds(shared, Some(rot.playlist.seconds));
            crate::log::info(&format!(
                "плейлист запущен: «{}» (стартовый файл пропущен, открыт элемент {})",
                rot.playlist.name,
                idx + 1
            ));
            return Some(rot);
        }
    }
    crate::log::warn(&format!(
        "плейлист «{}»: ни один элемент не открылся",
        rot.playlist.name
    ));
    None
}

/// Индекс текущего элемента в обновлённом плейлисте: по фактически
/// показанному файлу `shown`; если его из списка удалили — ближайшая позиция
/// по его прежнему индексу в `old` (не дальше конца нового списка).
fn reload_index(old: &Playlist, new: &Playlist, shown: Option<&Path>) -> usize {
    shown
        .and_then(|p| {
            new.items
                .iter()
                .position(|s| library::same_path(Path::new(s), p))
        })
        .unwrap_or_else(|| {
            let old_idx = shown
                .and_then(|p| {
                    old.items
                        .iter()
                        .position(|s| library::same_path(Path::new(s), p))
                })
                .unwrap_or(0);
            old_idx.min(new.items.len().saturating_sub(1))
        })
}

/// Шаг по плейлисту в направлении `direction` (+1 вперёд, -1 назад) с
/// пропуском битых элементов. При успехе обновляет конфиг (`active_playlist`,
/// `playlist_index`). `None` — конец списка без цикла или ничего не открылось.
fn rotation_step(
    shared: &RenderShared,
    renderer: &Option<D3DRenderer>,
    gpu: &Option<GpuContext>,
    active: &mut Active,
    rot: &mut Rotation,
    direction: i32,
) -> Option<usize> {
    let len = rot.playlist.items.len();
    if len == 0 {
        return None;
    }
    for _ in 0..len {
        let idx = rot.cursor.move_(&rot.playlist, direction)?;
        let path = PathBuf::from(&rot.playlist.items[idx]);
        if open_media_into(shared, renderer, gpu, active, &path) {
            mark_playlist_state(shared, Some(&rot.playlist.id), idx);
            return Some(idx);
        }
    }
    None
}

/// Листание библиотеки вперёд/назад, когда плейлист не активен (как
/// `cycle_library_items` в референсе).
fn library_step(
    shared: &RenderShared,
    renderer: &Option<D3DRenderer>,
    gpu: &Option<GpuContext>,
    active: &mut Active,
    direction: i32,
) -> Option<PathBuf> {
    let cur = active
        .path
        .clone()
        .or_else(|| shared.state.lock().ok().and_then(|s| s.current.clone()))?;
    let next = library::cycle_library(&cur, direction)?;
    if open_media_into(shared, renderer, gpu, active, &next) {
        mark_single_state(shared, &next);
        crate::log::info(&format!(
            "библиотека ({}): {}",
            if direction > 0 {
                "вперёд"
            } else {
                "назад"
            },
            next.display()
        ));
        Some(next)
    } else {
        None
    }
}

/// Нарисовать уже загруженную в текстуру кадров картинку с текущими настройками.
fn draw_current(
    r: &mut D3DRenderer,
    fit: FitMode,
    effects: Effects,
    frame_size: (u32, u32),
) -> Result<(), String> {
    let (rw, rh) = r.size();
    let screen_aspect = rw as f32 / rh.max(1) as f32;
    let (tw, th) = frame_size;
    let tex_aspect = tw as f32 / th.max(1) as f32;
    let uv = match fit {
        FitMode::Cover => math::cover_uv(tex_aspect, screen_aspect),
        FitMode::Contain => math::contain_uv(tex_aspect, screen_aspect),
        FitMode::Stretch => math::stretch_uv(),
        FitMode::Center => math::center_uv(tw, th, rw, rh),
    };
    let (fx, fx2) = effects.shader_params();
    let texel = (1.0 / tw.max(1) as f32, 1.0 / th.max(1) as f32);
    r.render(uv, (fx, fx2), texel)
}

/// Устройство Direct3D потеряно (сон, сброс драйвера, TDR): старые MF-читатели
/// и рендерер держат ресурсы мёртвого устройства. Пересоздаём всё с нуля и
/// заново открываем текущий файл.
fn recover_device(
    shared: &RenderShared,
    host: &mut WallpaperHost,
    renderer: &mut Option<D3DRenderer>,
    gpu: &mut Option<GpuContext>,
    active: &mut Active,
    reason: &str,
) {
    crate::log::warn(&format!("Direct3D: {reason} — пересоздаём рендерер"));
    let path = active.path.clone();
    active.clear();
    *renderer = None;
    *gpu = None;
    host::wait_ms(300);
    match D3DRenderer::new(host.hwnd, host.width, host.height) {
        Ok(nr) => {
            crate::log::info("Direct3D 11 пересоздан");
            if let Ok(g) = GpuContext::new(nr.device()) {
                *gpu = Some(g);
                crate::log::info("Media Foundation: GPU-декодирование (DXGI device manager)");
            }
            *renderer = Some(nr);
            if let Some(path) = path {
                open_media_into(shared, renderer, gpu, active, &path);
            }
        }
        Err(e) => {
            crate::log::error(&format!("D3D11 пересоздание: {e}"));
            shared.log_state(|s| s.set_error(format!("Direct3D 11: {e}")));
            host::wait_ms(800);
        }
    }
}

fn render_thread(shared: &RenderShared, rx: &Receiver<RenderCommand>) -> Result<(), String> {
    if let Err(e) = mf::ensure_media_foundation() {
        crate::log::error(&format!("Media Foundation: {e}"));
        return Err(e);
    }

    host::enable_rustyfiles_live_wallpaper();
    let mut host = WallpaperHost::create().map_err(|e| format!("Окно обоев: {e}"))?;
    crate::log::info(&format!(
        "host создан: {}x{}, WorkerW={:?}, overlay={:?}, attached={}",
        host.width,
        host.height,
        host.workerw_handle(),
        host.overlay_handle(),
        host.is_attached()
    ));

    let mut renderer: Option<D3DRenderer> = None;
    // DXGI device manager для аппаратного декодирования Media Foundation.
    let mut gpu: Option<GpuContext> = None;
    let mut active = Active::new();
    let mut attached = host.is_attached();
    shared.log_state(|s| s.attached = attached);
    let mut overlay_pause = false;
    let mut overlay_reason: &'static str = "";
    let mut last_worker_check = Instant::now() - Duration::from_secs(10);
    let mut last_auto_check = Instant::now() - Duration::from_secs(10);
    let mut dumped = false;
    let mut last_params: (FitMode, Effects) = (FitMode::Cover, Effects::default());
    let mut last_photo_present = Instant::now() - Duration::from_secs(10);

    // D3D11-устройство нужно и для рендера, и для GPU-декодирования MF, поэтому
    // создаём его до открытия первого файла.
    match D3DRenderer::new(host.hwnd, host.width, host.height) {
        Ok(r) => {
            renderer = Some(r);
            crate::log::info("Direct3D 11 инициализирован (DirectComposition)");
            if let Some(r) = renderer.as_ref() {
                match GpuContext::new(r.device()) {
                    Ok(g) => {
                        gpu = Some(g);
                        crate::log::info(
                            "Media Foundation: GPU-декодирование (DXGI device manager)",
                        );
                    }
                    Err(e) => crate::log::warn(&format!(
                        "Media Foundation: GPU-путь недоступен ({e}) — CPU-декодирование"
                    )),
                }
            }
        }
        Err(e) => {
            crate::log::error(&format!("D3D11: {e}"));
            shared.log_state(|s| s.set_error(format!("Direct3D 11: {e}")));
            host::wait_ms(800);
        }
    }

    // Активный плейлист (если выбран) или одиночный файл из конфига.
    let mut rotation: Option<Rotation> = None;
    let startup = shared
        .state
        .lock()
        .ok()
        .map(|s| {
            (
                s.config.active_playlist.clone(),
                s.config.playlist_index,
                s.video_path(),
            )
        })
        .unwrap_or((None, 0, None));
    let mut started = false;
    if let Some(id) = startup.0.as_deref() {
        if let Some(rot) = rotation_begin(shared, &renderer, &gpu, &mut active, id, startup.1) {
            rotation = Some(rot);
            started = active.has_media();
            if started {
                host.show();
            }
        }
    }
    if !started {
        // Активный плейлист не открылся (пуст или все файлы битые) — снимаем
        // его в конфиге, чтобы UI не показывал плейлист активным, а Next/Previous
        // листали библиотеку, как и фактически происходит.
        if startup.0.is_some() {
            mark_playlist_state(shared, None, 0);
        }
        if let Some(path) = startup
            .2
            .or_else(|| shared.state.lock().ok().and_then(|s| s.video_path()))
        {
            if open_media_into(shared, &renderer, &gpu, &mut active, &path) {
                host.show();
            }
        }
    }
    set_rotation_seconds(shared, rotation.as_ref().map(|r| r.playlist.seconds));

    // Команды, забранные из канала во время ожидания кадра: обрабатываются
    // в начале следующей итерации, чтобы не потерять их.
    let mut pending_cmds: Vec<RenderCommand> = Vec::new();
    // Когда началась текущая пауза (ручная или автопауза): на её длительность
    // сдвигаются таймеры плейлиста и предзагрузки петли.
    let mut paused_since: Option<Instant> = None;

    loop {
        // ── Команды из UI и оболочки ──
        let mut quit = false;
        let mut repaint = false;
        let mut next_item = false;
        let mut prev_item = false;
        let mut force_apply = false;
        let mut cmds = std::mem::take(&mut pending_cmds);
        cmds.extend(rx.try_iter());
        for cmd in cmds {
            match cmd {
                RenderCommand::Quit => quit = true,
                RenderCommand::SetManualPause(p) => {
                    if let Ok(mut s) = shared.state.lock() {
                        s.manual_pause = p;
                        s.status = if s.info.is_none() {
                            EngineStatus::Idle
                        } else if p || s.overlay_pause {
                            EngineStatus::Paused
                        } else {
                            EngineStatus::Playing
                        };
                    }
                    active.next_due = Instant::now();
                    (shared.repaint)();
                    repaint = true;
                }
                RenderCommand::Refresh => repaint = true,
                RenderCommand::Next => next_item = true,
                RenderCommand::Previous => prev_item = true,
                RenderCommand::ForceApply => force_apply = true,
                RenderCommand::SetVideo(path) => {
                    // Явный выбор обоев снимает активный плейлист (как assign
                    // с пустым playlist в референсе).
                    rotation = None;
                    set_rotation_seconds(shared, None);
                    if open_media_into(shared, &renderer, &gpu, &mut active, &path) {
                        mark_single_state(shared, &path);
                        host.show();
                        repaint = true;
                    }
                }
                RenderCommand::SetPlaylist(id) => match id {
                    Some(id) => {
                        if let Some(rot) =
                            rotation_begin(shared, &renderer, &gpu, &mut active, &id, 0)
                        {
                            rotation = Some(rot);
                            host.show();
                            repaint = true;
                        } else {
                            shared.log_state(|s| {
                                s.error =
                                    Some("Плейлист пуст, не найден или файлы недоступны".into())
                            });
                        }
                    }
                    None => {
                        rotation = None;
                        set_rotation_seconds(shared, None);
                        mark_playlist_state(shared, None, 0);
                        repaint = true;
                    }
                },
                RenderCommand::ReloadPlaylist => {
                    if let Some(rot) = rotation.as_mut() {
                        let lists = playlist::load_playlists();
                        match playlist::find(&lists, &rot.playlist.id).cloned() {
                            Some(pl) if pl.is_playable() => {
                                if pl != rot.playlist {
                                    let needs_reset = pl.items != rot.playlist.items
                                        || pl.shuffle != rot.playlist.shuffle;
                                    let old = std::mem::replace(&mut rot.playlist, pl);
                                    if needs_reset {
                                        // Текущий элемент — по фактически показанному
                                        // файлу (`active.path`), а не по устаревшему
                                        // playlist_index: элементы могли удалить/вставить.
                                        let cur = reload_index(
                                            &old,
                                            &rot.playlist,
                                            active.path.as_deref(),
                                        );
                                        rot.cursor.reset(&rot.playlist, cur, &mut rot.rng);
                                        mark_playlist_state(shared, Some(&rot.playlist.id), cur);
                                    }
                                    set_rotation_seconds(shared, Some(rot.playlist.seconds));
                                    crate::log::info(&format!(
                                        "плейлист обновлён: «{}»",
                                        rot.playlist.name
                                    ));
                                }
                            }
                            _ => {
                                crate::log::info(
                                    "активный плейлист удалён или очищен — показываем одиночный файл",
                                );
                                rotation = None;
                                set_rotation_seconds(shared, None);
                                mark_playlist_state(shared, None, 0);
                            }
                        }
                    }
                }
            }
        }
        if quit {
            break;
        }

        // ── Принудительное применение: перепривязать окно к актуальному
        // рабочему столу (WorkerW explorer.exe или плавающий режим под окном
        // иконок оболочки вроде RustyFiles), снять ручную паузу и показать
        // обои прямо сейчас, не дожидаясь двухсекундной проверки ──
        if force_apply {
            let now_attached = host.force_attach();
            attached = now_attached;
            {
                if let Ok(mut s) = shared.state.lock() {
                    if s.manual_pause {
                        s.manual_pause = false;
                        if s.info.is_some() {
                            s.status = if s.overlay_pause {
                                EngineStatus::Paused
                            } else {
                                EngineStatus::Playing
                            };
                        }
                    }
                    s.attached = attached;
                }
            }
            if attached && (active.has_media() || active.has_frame) {
                host.show();
            }
            last_worker_check = Instant::now();
            active.next_due = Instant::now();
            crate::log::info(&format!(
                "принудительное применение обоев: WorkerW={:?}, overlay={:?}, attached={attached}, manual_pause=false",
                host.workerw_handle(),
                host.overlay_handle()
            ));
            if !attached {
                shared.log_state(|s| {
                    s.error = Some(
                        "Не найден слой рабочего стола оболочки — фон нельзя показать; попробуйте перезапустить оболочку или применить ещё раз".into(),
                    );
                });
            }
            (shared.repaint)();
            repaint = true;
        }

        // ── Рендерер ──
        if renderer.is_none() {
            match D3DRenderer::new(host.hwnd, host.width, host.height) {
                Ok(r) => {
                    renderer = Some(r);
                    crate::log::info("Direct3D 11 инициализирован (DirectComposition)");
                    if let Some(r) = renderer.as_ref() {
                        if let Ok(g) = GpuContext::new(r.device()) {
                            gpu = Some(g);
                        }
                    }
                    repaint = true;
                    // Если прошлая попытка пересоздания не удалась и медиа было
                    // сброшено, открываем сохранённый путь заново (или следующий
                    // элемент плейлиста, если файл стал недоступен).
                    if !active.has_media() {
                        if let Some(path) = active.path.clone() {
                            let mut ok =
                                open_media_into(shared, &renderer, &gpu, &mut active, &path);
                            if !ok {
                                if let Some(rot) = rotation.as_mut() {
                                    ok =
                                        rotation_step(shared, &renderer, &gpu, &mut active, rot, 1)
                                            .is_some();
                                }
                            }
                            if ok || active.has_media() {
                                host.show();
                                repaint = true;
                            }
                        }
                    }
                }
                Err(e) => {
                    crate::log::error(&format!("D3D11: {e}"));
                    shared.log_state(|s| s.set_error(format!("Direct3D 11: {e}")));
                    host::wait_ms(1000);
                    continue;
                }
            }
        }

        // ── Привязка к рабочему столу и размер монитора — не чаще раза в 2 секунды ──
        if last_worker_check.elapsed() >= Duration::from_secs(2) {
            last_worker_check = Instant::now();
            let now_attached = host.ensure_attached();
            if now_attached != attached {
                attached = now_attached;
                repaint = true;
                crate::log::info(&format!(
                    "рабочий стол: attached={attached}, WorkerW={:?}, overlay={:?}",
                    host.workerw_handle(),
                    host.overlay_handle()
                ));
                shared.log_state(|s| s.attached = attached);
            }
            if let Some((w, h)) = host.sync_monitor_size() {
                if let Some(r) = renderer.as_mut() {
                    if let Err(e) = r.resize(w, h) {
                        crate::log::warn(&format!("resize: {e}"));
                    }
                }
                repaint = true;
            }
            // Последний кадр (has_frame) держим на экране, даже если файл больше
            // не читается: не прячем хост и не показываем пустой рабочий стол.
            if (active.has_media() || active.has_frame) && attached {
                if !host.is_visible() {
                    repaint = true;
                }
                host.show();
            } else {
                host.hide();
            }
        }

        // ── Автопаузы — не чаще раза в 700 мс ──
        if last_auto_check.elapsed() >= Duration::from_millis(700) {
            last_auto_check = Instant::now();
            let (fs_on, lock_on, remote_on, batt_on) = shared
                .state
                .lock()
                .map(|s| {
                    let c = &s.config;
                    (
                        c.pause_on_fullscreen,
                        c.pause_on_lock,
                        c.pause_on_remote,
                        c.pause_on_battery,
                    )
                })
                .unwrap_or((true, false, false, false));
            let reason: Option<&'static str> = if fs_on
                && host::foreground_fullscreen(host.hwnd, host.overlay_handle()).is_some()
            {
                Some("полный экран")
            } else if lock_on && host::session_locked() {
                Some("сеанс заблокирован")
            } else if remote_on && host::remote_session() {
                Some("удалённый сеанс")
            } else if batt_on && host::on_battery() {
                Some("работа от батареи")
            } else {
                None
            };
            let want = reason.is_some();
            let why = reason.unwrap_or("");
            if want != overlay_pause || why != overlay_reason {
                overlay_pause = want;
                overlay_reason = why;
                crate::log::info(&format!(
                    "автопауза: {}",
                    if overlay_pause { why } else { "выкл" }
                ));
                shared.log_state(|s| {
                    s.overlay_pause = overlay_pause;
                    s.overlay_reason = why.to_string();
                    if s.manual_pause || s.info.is_none() {
                        return;
                    }
                    s.status = if overlay_pause {
                        EngineStatus::Paused
                    } else {
                        EngineStatus::Playing
                    };
                });
                if !overlay_pause {
                    active.next_due = Instant::now();
                    repaint = true;
                }
            }
        }

        // ── Текущие настройки (copy-значения, читаются дёшево) ──
        let (manual_pause, fit, effects, speed, fps_limit) = shared
            .state
            .lock()
            .map(|s| {
                let c = &s.config;
                (
                    s.manual_pause,
                    c.fit,
                    c.effects.normalized(),
                    c.speed_clamped(),
                    c.fps_limit,
                )
            })
            .unwrap_or((false, FitMode::Cover, Effects::default(), 1.0, 0));
        let params = (fit, effects);

        // Пауза «замораживает» таймеры плейлиста и предзагрузки петли: после
        // снятия паузы отсчёт продолжается с того же места, а не с нуля.
        // Если новый файл открыли во время паузы, его таймер стартует с момента
        // снятия паузы (сдвигаем только на время после открытия).
        let paused = manual_pause || overlay_pause;
        if paused {
            if paused_since.is_none() {
                paused_since = Some(Instant::now());
            }
        } else if let Some(since) = paused_since.take() {
            let now = Instant::now();
            let base_item = active.item_started.max(since);
            active.item_started += now.saturating_duration_since(base_item);
            let base_loop = active.loop_started.max(since);
            active.loop_started += now.saturating_duration_since(base_loop);
            active.next_due = now;
        }

        // ── Плейлист: dwell-таймер (секунды на элемент) и ручное листание ──
        // Как в RustyWallpaper: видео внутри элемента зацикливается, а элемент
        // меняется через `playlist.seconds` секунд после показа (0 — вручную)
        // либо по Next/Previous. По концу списка без цикла автосмена встаёт.
        let timer_due = !paused
            && active.path.is_some()
            && rotation
                .as_ref()
                .map(|r| {
                    r.playlist.seconds > 0
                        && active.item_started.elapsed()
                            >= Duration::from_secs(r.playlist.seconds as u64)
                })
                .unwrap_or(false);
        if next_item || prev_item || timer_due {
            let direction = if prev_item { -1 } else { 1 };
            let manual = next_item || prev_item;
            let mut switched = false;
            if let Some(rot) = rotation.as_mut() {
                if let Some(idx) =
                    rotation_step(shared, &renderer, &gpu, &mut active, rot, direction)
                {
                    crate::log::info(&format!(
                        "плейлист ({}): {} [{}/{}]",
                        if manual {
                            if direction > 0 {
                                "вперёд"
                            } else {
                                "назад"
                            }
                        } else {
                            "по таймеру"
                        },
                        rot.playlist
                            .items
                            .get(idx)
                            .map(|s| Path::new(s).display().to_string())
                            .unwrap_or_default(),
                        idx + 1,
                        rot.playlist.items.len()
                    ));
                    host.show();
                    repaint = true;
                    switched = true;
                } else if !manual && rot.playlist.seconds != 0 {
                    // Таймер дошёл до конца списка при выключенном цикле (или
                    // все файлы недоступны): автосмена останавливается, как
                    // `rotation.playlist.seconds = 0` в референсе. Ручной
                    // Previous в начале / Next при одном элементе (loop=false)
                    // ничего не меняет — автосмена продолжает работать.
                    rot.playlist.seconds = 0;
                    set_rotation_seconds(shared, Some(0));
                    crate::log::info(
                        "плейлист: автосмена остановлена (конец списка или файлы недоступны)",
                    );
                }
            } else if manual {
                if let Some(path) = library_step(shared, &renderer, &gpu, &mut active, direction) {
                    crate::log::info(&format!("обои из библиотеки: {}", path.display()));
                    host.show();
                    repaint = true;
                    switched = true;
                }
            }
            if timer_due && !switched {
                // Не крутимся каждую итерацию: следующая попытка — через интервал.
                active.item_started = Instant::now();
            }
        }

        // ── Фото: статичный кадр, фильтры и фит применяются сразу ──
        if active.image.is_some() {
            let mut lost: Option<String> = None;
            let frame_size = active.frame_size;
            if let Some(r) = renderer.as_mut() {
                if !active.has_frame {
                    if let Some(frame) = active.image.as_ref() {
                        if let Err(e) = r.upload_frame(frame) {
                            lost = r.lost_reason().or(Some(e));
                        } else {
                            active.has_frame = true;
                            repaint = true;
                        }
                    }
                }
                if lost.is_none() && active.has_frame {
                    let want_draw = if manual_pause || overlay_pause {
                        repaint || params != last_params
                    } else {
                        repaint
                            || params != last_params
                            || last_photo_present.elapsed() >= Duration::from_millis(1000)
                    };
                    if want_draw {
                        if let Err(e) = draw_current(r, fit, effects, frame_size) {
                            lost = r.lost_reason().or(Some(e));
                        } else {
                            last_photo_present = Instant::now();
                        }
                    }
                }
                if let Some(reason) = lost {
                    recover_device(
                        shared,
                        &mut host,
                        &mut renderer,
                        &mut gpu,
                        &mut active,
                        &reason,
                    );
                    continue;
                }
            }
            last_params = params;
            dump_backbuffer(&renderer, &mut dumped);
            host::wait_ms(8);
            continue;
        }

        // ── Пауза или нет источника: держим кадр, но отзываемся на смену настроек ──
        if manual_pause || overlay_pause || !active.has_media() {
            // После запуска или ручного переключения на паузе показываем первый
            // кадр нового файла, чтобы на экране было именно выбранное медиа.
            if let Some(frame) = active.pending.take() {
                if let Some(r) = renderer.as_mut() {
                    let mut lost = None;
                    if let Err(e) = r.upload_frame(&frame) {
                        lost = r.lost_reason().or(Some(e));
                    } else {
                        active.has_frame = true;
                        active.frame_size = (frame.width, frame.height);
                    }
                    if lost.is_none() {
                        if let Err(e) = draw_current(r, fit, effects, active.frame_size) {
                            lost = r.lost_reason().or(Some(e));
                        }
                    }
                    if let Some(reason) = lost {
                        recover_device(
                            shared,
                            &mut host,
                            &mut renderer,
                            &mut gpu,
                            &mut active,
                            &reason,
                        );
                        continue;
                    }
                }
            }
            if active.has_frame && (repaint || params != last_params) {
                let mut lost = None;
                if let Some(r) = renderer.as_mut() {
                    if let Err(e) = draw_current(r, fit, effects, active.frame_size) {
                        lost = r.lost_reason().or(Some(e));
                    }
                }
                if let Some(reason) = lost {
                    recover_device(
                        shared,
                        &mut host,
                        &mut renderer,
                        &mut gpu,
                        &mut active,
                        &reason,
                    );
                }
            }
            last_params = params;
            host::wait_ms(10);
            continue;
        }

        // Тайминг по FPS ролика и скорости воспроизведения.
        let fps = active
            .reader
            .as_ref()
            .map(|v| v.info().fps)
            .unwrap_or(24.0)
            .max(1.0);
        let speed_f = speed as f64;

        // ── Предзагрузка следующего прохода петли ──
        // Видео зацикливается всегда (и в плейлисте тоже — как в RustyWallpaper):
        // элемент меняет только dwell-таймер или Next/Previous. В «стенных»
        // секундах: при скорости 1.5× ролик заканчивается раньше, поэтому и
        // предзагрузка должна начаться раньше (duration / speed).
        if active.next_reader.is_none() {
            let duration_s = active
                .reader
                .as_ref()
                .map(|v| v.info().duration_s)
                .unwrap_or(0.0);
            let playback_s = duration_s / speed_f;
            let lead = Duration::from_millis(1400);
            if duration_s > 1.5
                && active.loop_started.elapsed().saturating_add(lead)
                    >= Duration::from_secs_f64(playback_s)
            {
                if let Some(path) = active.path.clone() {
                    match open_media(&path, gpu.as_ref(), renderer.as_ref()) {
                        Ok(Opened::Video {
                            reader: nr, first, ..
                        }) => {
                            crate::log::info("петля: следующий проход предзагружен");
                            active.next_reader = Some((nr, first));
                        }
                        Ok(Opened::Image { .. }) => {}
                        Err(e) => crate::log::warn(&format!("предзагрузка петли: {e}")),
                    }
                }
            }
        }

        let frame_time = Duration::from_secs_f64(1.0 / (fps * speed_f));
        // FPS-лимит: показываем каждый N-й кадр, сохраняя скорость ролика.
        let display_step: u64 = if fps_limit > 0 {
            (((fps * speed_f) / fps_limit as f64).ceil() as u64).max(1)
        } else {
            1
        };

        let from_pending = active.pending.is_some();
        let read_result: Result<Option<Frame>, String> = if let Some(f) = active.pending.take() {
            active.next_due = Instant::now() + frame_time;
            Ok(Some(f))
        } else {
            // Ждём момент следующего кадра, но просыпаемся на паузу и команды
            // (при 0.25× и 24 к/с кадр бывает раз в ~167 мс — Quit/Next/SetVideo
            // не должны ждать его окончания).
            let mut paused_during_wait = false;
            while Instant::now() < active.next_due {
                let left = active.next_due.saturating_duration_since(Instant::now());
                host::wait_until(Instant::now() + left.min(Duration::from_millis(8)));
                let mp = shared.state.lock().map(|s| s.manual_pause).unwrap_or(false);
                if mp || overlay_pause {
                    paused_during_wait = true;
                    break;
                }
                if let Ok(cmd) = rx.try_recv() {
                    pending_cmds.push(cmd);
                    break;
                }
            }
            if paused_during_wait || !pending_cmds.is_empty() {
                continue;
            }
            match active.reader.as_mut() {
                Some(vr) => vr.read_frame(),
                None => Ok(None),
            }
        };

        let frame = match read_result {
            Ok(Some(f)) if !from_pending => {
                active.next_due += frame_time;
                let now2 = Instant::now();
                if active.next_due + frame_time < now2 {
                    // Сильно отстали (например, после паузы) — не догоняем пачкой.
                    active.next_due = now2;
                }
                f
            }
            Ok(Some(f)) => f,
            Ok(None) => {
                // Конец файла: бесшовно переходим на предзагруженный проход
                // петли. Смены элемента здесь нет — ею занимаются таймер и
                // Next/Previous (как в RustyWallpaper).
                if let Some((nr, first)) = active.next_reader.take() {
                    active.reader = Some(nr);
                    active.pending = Some(first);
                    active.loop_started = Instant::now();
                    active.next_due = Instant::now();
                    active.frames_seen = 0;
                    continue;
                }
                let Some(path) = active.path.clone() else {
                    active.clear();
                    continue;
                };
                // Предзагрузки не было (короткий ролик или ошибка) — открываем
                // тот же файл заново, чтобы петля не остановилась. Таймер
                // элемента при этом продолжает идти (не сбрасывается).
                crate::log::info(&format!("EOS: перезапускаем {}", path.display()));
                if reopen_same_into(shared, &renderer, &gpu, &mut active, &path) {
                    continue;
                }
                active.reader = None;
                active.pending = None;
                active.next_reader = None;
                continue;
            }
            Err(e) => {
                crate::log::error(&format!("кадр: {e}"));
                shared.log_state(|s| s.set_error(format!("Ошибка декодирования видео: {e}")));
                active.clear();
                host.hide();
                continue;
            }
        };

        // FPS-лимит: лишние кадры пропускаем, не замедляя воспроизведение.
        let show = from_pending || active.frames_seen.is_multiple_of(display_step);
        active.frames_seen = active.frames_seen.wrapping_add(1);
        if !show {
            continue;
        }

        if let Some(r) = renderer.as_mut() {
            let mut lost: Option<String> = None;
            if let Err(e) = r.upload_frame(&frame) {
                lost = r.lost_reason().or(Some(e));
            }
            if lost.is_none() {
                active.has_frame = true;
                active.frame_size = (frame.width, frame.height);
                if let Err(e) = draw_current(r, fit, effects, active.frame_size) {
                    lost = r.lost_reason();
                    if lost.is_none() {
                        crate::log::warn(&format!("render: {e}"));
                    }
                }
            }
            if let Some(reason) = lost {
                drop(frame);
                recover_device(
                    shared,
                    &mut host,
                    &mut renderer,
                    &mut gpu,
                    &mut active,
                    &reason,
                );
                continue;
            }
        }
        last_params = params;
        dump_backbuffer(&renderer, &mut dumped);
    }

    crate::log::info("поток рендера остановлен");
    unsafe {
        // Закрываем окно-хост: рабочий стол возвращается к обычным обоям.
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
    }
    Ok(())
}

/// Отладочный дамп backbuffer по `WBS_DEV_DUMP` (один раз за запуск).
fn dump_backbuffer(renderer: &Option<D3DRenderer>, dumped: &mut bool) {
    if *dumped {
        return;
    }
    if let Ok(dump) = std::env::var("WBS_DEV_DUMP") {
        if let Some(r) = renderer.as_ref() {
            match r.save_backbuffer(Path::new(&dump)) {
                Ok(()) => crate::log::info(&format!("backbuffer сохранён: {dump}")),
                Err(e) => crate::log::error(&format!("backbuffer: {e}")),
            }
        }
        *dumped = true;
    }
}

fn open_video(
    path: &Path,
    gpu: Option<&GpuContext>,
    renderer: Option<&D3DRenderer>,
) -> Result<(VideoReader, Frame, PreviewImage, VideoInfo, u64), String> {
    if !path.is_file() {
        return Err(format!("Файл не найден: {}", path.display()));
    }
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut last_err = String::new();
    // Сначала GPU-путь (если device manager доступен), затем CPU-фолбэк.
    let mut attempts: Vec<bool> = Vec::with_capacity(2);
    if gpu.is_some() {
        attempts.push(true);
    }
    attempts.push(false);
    for use_gpu in attempts {
        let ctx = if use_gpu { gpu } else { None };
        match open_video_with(path, ctx, renderer) {
            Ok((vr, first, preview, info)) => return Ok((vr, first, preview, info, size)),
            Err(e) => {
                if use_gpu {
                    crate::log::warn(&format!(
                        "видео {}: GPU-путь не сработал ({e}), пробуем CPU",
                        path.display()
                    ));
                }
                last_err = e;
            }
        }
    }
    Err(last_err)
}

fn open_video_with(
    path: &Path,
    gpu: Option<&GpuContext>,
    renderer: Option<&D3DRenderer>,
) -> Result<(VideoReader, Frame, PreviewImage, VideoInfo), String> {
    let mut vr = VideoReader::open(path, gpu)?;
    let info = vr.info();
    let first = match vr.read_frame()? {
        Some(f) => f,
        None => return Err("В видео нет кадров".into()),
    };
    // GPU-кадр должен быть RGB32 (BGRA/BGRX): шейдер рендера читает каналы .rgb
    // в порядке B,G,R. MF с DXGI device manager обычно отдаёт B8G8R8X8_UNORM.
    if let Some(fmt) = first.gpu_format() {
        if fmt != DXGI_FORMAT_B8G8R8A8_UNORM && fmt != DXGI_FORMAT_B8G8R8X8_UNORM {
            return Err(format!(
                "MF выдал GPU-кадр в формате {fmt:?}, ожидался B8G8R8A8/B8G8R8X8_UNORM"
            ));
        }
    }
    let preview = make_preview(&first, renderer)?;
    Ok((vr, first, preview, info))
}

/// Уменьшенное превью кадра для окна настроек.
fn make_preview(frame: &Frame, renderer: Option<&D3DRenderer>) -> Result<PreviewImage, String> {
    match &frame.data {
        FrameData::Gpu {
            texture,
            subresource,
        } => {
            let r = renderer.ok_or("нет D3D11-рендерера для GPU-превью")?;
            r.preview_from_texture(texture, *subresource, frame.width, frame.height)
        }
        FrameData::Cpu(data) => Ok(make_preview_cpu(data, frame.width, frame.height)),
    }
}

/// Уменьшенный кадр BGRA → RGBA из системной памяти.
fn make_preview_cpu(data: &[u8], fw: u32, fh: u32) -> PreviewImage {
    let step: usize = if fw >= 1280 { 2 } else { 1 };
    let w = (fw as usize / step).max(1);
    let h = (fh as usize / step).max(1);
    let fw = fw as usize;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let sy = (y * step).min(fh as usize - 1);
        for x in 0..w {
            let sx = (x * step).min(fw - 1);
            let i = (sy * fw + sx) * 4;
            rgba.extend_from_slice(&[data[i + 2], data[i + 1], data[i], 255]);
        }
    }
    PreviewImage {
        width: w as u32,
        height: h as u32,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    /// Логика ротации/курсора проверяется в `playlist.rs`; здесь — что
    /// настройки по умолчанию не включают плейлист и одиночные обои играют
    /// по кругу без активной ротации.
    #[test]
    fn default_config_has_no_active_playlist() {
        let c = crate::config::Config::default();
        assert!(c.active_playlist.is_none());
        assert_eq!(c.playlist_index, 0);
        assert!(c.legacy_playlist_paths().is_empty());
    }

    #[test]
    fn reload_index_follows_shown_file_not_stale_position() {
        use super::*;
        let mk = |items: &[&str]| Playlist {
            id: "pl".into(),
            name: "P".into(),
            items: items.iter().map(|s| s.to_string()).collect(),
            seconds: 30,
            shuffle: false,
            looped: true,
        };
        let old = mk(&["a.jpg", "b.jpg", "c.jpg"]);
        // Удалили элемент перед показанным b: в новом списке b стал первым.
        let new = mk(&["b.jpg", "c.jpg"]);
        assert_eq!(reload_index(&old, &new, Some(Path::new("b.jpg"))), 0);
        // Показанный файл удалён — остаёмся на его прежней позиции (c).
        let cut = mk(&["a.jpg", "c.jpg"]);
        assert_eq!(reload_index(&old, &cut, Some(Path::new("b.jpg"))), 1);
        // Вставили элемент перед показанным c — индекс сдвинулся.
        let ins = mk(&["a.jpg", "b.jpg", "x.jpg", "c.jpg"]);
        assert_eq!(reload_index(&old, &ins, Some(Path::new("c.jpg"))), 3);
        // Файл неизвестен/не открыт — начало списка.
        assert_eq!(reload_index(&old, &new, None), 0);
        // Один элемент — всегда 0.
        let one = mk(&["z.jpg"]);
        assert_eq!(reload_index(&old, &one, Some(Path::new("b.jpg"))), 0);
    }

    /// EOS-перезапуск короткого ролика (без предзагрузки петли) не должен
    /// сбрасывать таймер элемента и повторно публиковать превью: иначе
    /// dwell-таймер плейлиста никогда не истекал бы.
    #[test]
    fn eos_restart_keeps_item_timer_and_does_not_republish_preview() {
        use super::*;
        let state = Arc::new(Mutex::new(AppState::new(crate::config::Config::default())));
        let shared = RenderShared {
            state: state.clone(),
            repaint: Arc::new(|| {}),
        };
        let opened = || Opened::Image {
            frame: Frame {
                data: FrameData::Cpu(vec![0; 4]),
                width: 1,
                height: 1,
            },
            preview: PreviewImage {
                width: 1,
                height: 1,
                rgba: vec![0; 4],
            },
            size: 4,
        };
        let mut active = Active::new();
        // Обычное открытие: таймер элемента сбрасывается, превью публикуется.
        active.activate(&shared, PathBuf::from("a.jpg"), opened());
        let seq1 = state.lock().unwrap().preview_seq;
        assert_eq!(seq1, 1);
        assert!(active.item_started.elapsed() < Duration::from_secs(1));
        // EOS-перезапуск того же файла через 5 секунд показа: таймер элемента
        // продолжает идти, превью и счётчик не меняются.
        active.item_started = Instant::now() - Duration::from_secs(5);
        let saved = active.item_started;
        active.reactivate_same(&shared, PathBuf::from("a.jpg"), opened());
        assert_eq!(
            active.item_started, saved,
            "item_started не должен сбрасываться на EOS"
        );
        assert!(active.item_started.elapsed() >= Duration::from_secs(5));
        let s = state.lock().unwrap();
        assert_eq!(
            s.preview_seq, seq1,
            "превью не должно публиковаться повторно"
        );
        assert_eq!(s.current.as_deref(), Some(Path::new("a.jpg")));
        // Петля при этом начинается заново.
        assert!(active.loop_started.elapsed() < Duration::from_secs(1));
    }
}
