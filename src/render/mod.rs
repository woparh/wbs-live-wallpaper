//! Ядро живых обоев: Media Foundation, Direct3D 11 и окно-хост в WorkerW.
//!
//! Поток рендера полностью владеет окном-хостом, swap chain и декодером.
//! UI и оболочка общаются с ним командами `RenderCommand`.

pub mod d3d;
pub mod host;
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

use crate::config::FitMode;
use crate::state::{AppState, EngineStatus, PreviewImage};

use d3d::D3DRenderer;
use host::WallpaperHost;
use mf::{Frame, FrameData, GpuContext, VideoInfo, VideoReader};

pub enum RenderCommand {
    SetVideo(PathBuf),
    SetManualPause(bool),
    SetFit,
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

fn render_thread(shared: &RenderShared, rx: &Receiver<RenderCommand>) -> Result<(), String> {
    if let Err(e) = mf::ensure_media_foundation() {
        crate::log::error(&format!("Media Foundation: {e}"));
        return Err(e);
    }

    let mut host = WallpaperHost::create().map_err(|e| format!("Окно обоев: {e}"))?;
    crate::log::info(&format!(
        "host создан: {}x{}, WorkerW={:?}",
        host.width,
        host.height,
        host.workerw_handle()
    ));

    let mut renderer: Option<D3DRenderer> = None;
    // DXGI device manager для аппаратного декодирования Media Foundation.
    let mut gpu: Option<GpuContext> = None;
    let mut reader: Option<VideoReader> = None;
    let mut pending: Option<Frame> = None;
    let mut current_path: Option<PathBuf> = None;
    // Предзагруженный reader для следующего прохода петли (открывается до EOS).
    let mut next_reader: Option<(VideoReader, Frame)> = None;
    let mut loop_started = Instant::now();
    let mut next_due = Instant::now();
    let mut last_worker_check = Instant::now() - Duration::from_secs(10);
    let mut last_fs_check = Instant::now() - Duration::from_secs(10);
    let mut overlay_pause = false;
    let mut attached = false;
    let mut dumped = false;

    // D3D11-устройство нужно и для рендера, и для GPU-декодирования MF, поэтому
    // создаём его до открытия первого видео.
    match D3DRenderer::new(host.hwnd, host.width, host.height) {
        Ok(r) => {
            renderer = Some(r);
            crate::log::info("Direct3D 11 инициализирован");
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
            std::thread::sleep(Duration::from_millis(800));
        }
    }

    // Начальное видео из конфига.
    let initial = shared.state.lock().ok().and_then(|s| s.video_path());
    if let Some(path) = initial {
        match open_video(&path, gpu.as_ref(), renderer.as_ref()) {
            Ok((vr, first, preview, info, size)) => {
                crate::log::info(&format!(
                    "видео открыто: {} ({})",
                    path.display(),
                    if vr.is_gpu() { "GPU" } else { "CPU" }
                ));
                reader = Some(vr);
                pending = Some(first);
                current_path = Some(path);
                loop_started = Instant::now();
                shared.log_state(|s| {
                    s.info = Some(info);
                    s.preview = Some(preview);
                    s.preview_seq += 1;
                    s.file_size = size;
                    s.error = None;
                    s.status = EngineStatus::Playing;
                });
                host.show();
            }
            Err(e) => {
                crate::log::error(&format!("видео {}: {e}", path.display()));
                shared.log_state(|s| s.set_error(e));
            }
        }
    }

    loop {
        // Команды из UI и оболочки.
        let mut quit = false;
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                RenderCommand::Quit => quit = true,
                RenderCommand::SetManualPause(p) => {
                    if let Ok(mut s) = shared.state.lock() {
                        s.manual_pause = p;
                        if s.info.is_none() {
                            s.status = EngineStatus::Idle;
                        } else if p || s.overlay_pause {
                            s.status = EngineStatus::Paused;
                        } else {
                            s.status = EngineStatus::Playing;
                        }
                    }
                    next_due = Instant::now();
                    (shared.repaint)();
                }
                RenderCommand::SetFit => {
                    next_due = Instant::now();
                }
                RenderCommand::SetVideo(path) => {
                    match open_video(&path, gpu.as_ref(), renderer.as_ref()) {
                        Ok((vr, first, preview, info, size)) => {
                            crate::log::info(&format!(
                                "видео открыто: {} ({})",
                                path.display(),
                                if vr.is_gpu() { "GPU" } else { "CPU" }
                            ));
                            reader = Some(vr);
                            pending = Some(first);
                            current_path = Some(path);
                            next_reader = None;
                            loop_started = Instant::now();
                            next_due = Instant::now();
                            host.show();
                            shared.log_state(|s| {
                                s.info = Some(info);
                                s.preview = Some(preview);
                                s.preview_seq += 1;
                                s.file_size = size;
                                s.error = None;
                                s.overlay_pause = false;
                                s.status = if s.manual_pause {
                                    EngineStatus::Paused
                                } else {
                                    EngineStatus::Playing
                                };
                            });
                        }
                        Err(e) => {
                            crate::log::error(&format!("видео {}: {e}", path.display()));
                            // Старое видео продолжает работать, если оно было.
                            shared.log_state(|s| {
                                s.error = Some(e);
                                if s.info.is_none() {
                                    s.status =
                                        EngineStatus::Error(s.error.clone().unwrap_or_default());
                                }
                            });
                        }
                    }
                }
            }
        }
        if quit {
            break;
        }

        if renderer.is_none() {
            match D3DRenderer::new(host.hwnd, host.width, host.height) {
                Ok(r) => {
                    renderer = Some(r);
                    crate::log::info("Direct3D 11 инициализирован");
                    if let Some(r) = renderer.as_ref() {
                        if let Ok(g) = GpuContext::new(r.device()) {
                            gpu = Some(g);
                        }
                    }
                }
                Err(e) => {
                    crate::log::error(&format!("D3D11: {e}"));
                    shared.log_state(|s| s.set_error(format!("Direct3D 11: {e}")));
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }

        // Переподхват WorkerW и смена разрешения — не чаще раза в 2 секунды.
        if last_worker_check.elapsed() >= Duration::from_secs(2) {
            last_worker_check = Instant::now();
            let now_attached = host.ensure_attached();
            if now_attached != attached {
                attached = now_attached;
                crate::log::info(&format!("WorkerW: attached={attached}"));
                shared.log_state(|s| s.attached = attached);
            }
            if let Some((w, h)) = host.sync_monitor_size() {
                if let Some(r) = renderer.as_mut() {
                    if let Err(e) = r.resize(w, h) {
                        crate::log::warn(&format!("resize: {e}"));
                    }
                }
            }
            let has_video = reader.is_some();
            if has_video && attached {
                host.show();
            } else {
                host.hide();
            }
        }

        // Автопауза в полноэкранных приложениях — не чаще раза в 700 мс.
        if last_fs_check.elapsed() >= Duration::from_millis(700) {
            last_fs_check = Instant::now();
            let enabled = shared
                .state
                .lock()
                .map(|s| s.config.pause_on_fullscreen)
                .unwrap_or(true);
            let want = enabled && host::foreground_fullscreen(host.hwnd).is_some();
            if want != overlay_pause {
                overlay_pause = want;
                crate::log::info(&format!("fullscreen pause: {overlay_pause}"));
                shared.log_state(|s| {
                    s.overlay_pause = overlay_pause;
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
                    next_due = Instant::now();
                }
            }
        }

        let manual_pause = shared.state.lock().map(|s| s.manual_pause).unwrap_or(false);
        if manual_pause || overlay_pause || reader.is_none() {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }

        let Some(vr) = reader.as_mut() else { continue };

        // Предзагрузка следующего прохода петли: за 1,4 с до конца ролика открываем
        // второй reader и читаем его первый кадр. На EOS переключаемся мгновенно,
        // без перемотки (SetCurrentPosition падает в mfreadwrite.dll этой сборки Windows).
        if next_reader.is_none() {
            let duration_s = vr.info().duration_s;
            let lead = Duration::from_millis(1400);
            if duration_s > 1.5
                && loop_started.elapsed().saturating_add(lead)
                    >= Duration::from_secs_f64(duration_s)
            {
                if let Some(path) = current_path.clone() {
                    match open_video(&path, gpu.as_ref(), renderer.as_ref()) {
                        Ok((nr, first, _, _, _)) => {
                            crate::log::info("петля: следующий проход предзагружен");
                            next_reader = Some((nr, first));
                        }
                        Err(e) => crate::log::warn(&format!("предзагрузка петли: {e}")),
                    }
                }
            }
        }

        // Тайминг по FPS ролика.
        let fps = vr.info().fps.max(1.0);
        let frame_time = Duration::from_secs_f64(1.0 / fps);
        let frame = if let Some(f) = pending.take() {
            next_due = Instant::now() + frame_time;
            f
        } else {
            let now = Instant::now();
            if next_due > now {
                std::thread::sleep(next_due - now);
            }
            match vr.read_frame() {
                Ok(Some(f)) => {
                    next_due += frame_time;
                    let now2 = Instant::now();
                    if next_due + frame_time < now2 {
                        // Сильно отстали (например, после паузы) — не догоняем пачкой.
                        next_due = now2;
                    }
                    f
                }
                Ok(None) => {
                    // Конец файла — переключаемся на следующий проход петли.
                    if let Some((nr, first)) = next_reader.take() {
                        reader = Some(nr);
                        pending = Some(first);
                        loop_started = Instant::now();
                        next_due = Instant::now();
                        continue;
                    }
                    // Фолбэк (не успели предзагрузить): синхронно открываем видео заново.
                    let Some(path) = current_path.clone() else {
                        reader = None;
                        continue;
                    };
                    crate::log::info("EOS: синхронное переоткрытие видео");
                    match open_video(&path, gpu.as_ref(), renderer.as_ref()) {
                        Ok((nr, first, preview, info, size)) => {
                            reader = Some(nr);
                            pending = Some(first);
                            loop_started = Instant::now();
                            next_due = Instant::now();
                            shared.log_state(|s| {
                                s.info = Some(info);
                                s.preview = Some(preview);
                                s.preview_seq += 1;
                                s.file_size = size;
                                if !s.manual_pause && !s.overlay_pause {
                                    s.status = EngineStatus::Playing;
                                }
                            });
                            continue;
                        }
                        Err(e) => {
                            crate::log::error(&format!("переоткрытие видео: {e}"));
                            shared.log_state(|s| {
                                s.set_error(format!("Не удалось перезапустить видео: {e}"))
                            });
                            reader = None;
                            host.hide();
                            continue;
                        }
                    }
                }
                Err(e) => {
                    crate::log::error(&format!("кадр: {e}"));
                    shared.log_state(|s| s.set_error(format!("Ошибка декодирования видео: {e}")));
                    reader = None;
                    host.hide();
                    continue;
                }
            }
        };

        if let Some(r) = renderer.as_mut() {
            if let Err(e) = r.upload_frame(&frame) {
                crate::log::error(&format!("upload_frame: {e}"));
                shared.log_state(|s| s.set_error(format!("Загрузка кадра: {e}")));
                continue;
            }
            let fit = shared
                .state
                .lock()
                .map(|s| s.config.fit)
                .unwrap_or(FitMode::Cover);
            let (rw, rh) = r.size();
            let screen_aspect = rw as f32 / rh.max(1) as f32;
            let tex_aspect = frame.width as f32 / frame.height.max(1) as f32;
            let uv = match fit {
                FitMode::Cover => math::cover_uv(tex_aspect, screen_aspect),
                FitMode::Contain => math::contain_uv(tex_aspect, screen_aspect),
            };
            if let Err(e) = r.render(uv) {
                crate::log::warn(&format!("render: {e}"));
            }
            if !dumped {
                if let Ok(dump) = std::env::var("WBS_DEV_DUMP") {
                    match r.save_backbuffer(Path::new(&dump)) {
                        Ok(()) => crate::log::info(&format!("backbuffer сохранён: {dump}")),
                        Err(e) => crate::log::error(&format!("backbuffer: {e}")),
                    }
                    dumped = true;
                }
            }
        }
    }

    crate::log::info("поток рендера остановлен");
    unsafe {
        // Закрываем окно-хост: рабочий стол возвращается к обычным обоям.
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(host.hwnd);
    }
    Ok(())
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
