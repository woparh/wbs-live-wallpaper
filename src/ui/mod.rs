//! Окно настроек WBS Live Wallpaper (eframe/egui 0.38).
//!
//! Безрамочное окно в стиле WBS: заголовок с перетаскиванием, сайдбар
//! «Обои / Настройки / О программе», стеклянные карточки, тёмная/светлая тема
//! и 7 акцентов WBS Kit. Закрытие окна (крестик, Alt+F4, Esc) скрывает его в трей.

mod theme;
mod widgets;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, Frame, Layout, Margin, Rect, Sense, Stroke,
    StrokeKind, TextureHandle, TextureOptions, UiBuilder, ViewportCommand,
};

use crate::config::{Accent, Config, FitMode, ThemeMode, APP_DISPLAY_NAME, APP_VERSION};
use crate::dialog;
use crate::render::RenderCommand;
use crate::shell::{self, ShellShared};
use crate::state::EngineStatus;
use crate::update::{self, Availability, UpdatePhase};
use theme::Palette;
use widgets::{ButtonKind, Icon};

const TITLEBAR_H: f32 = 56.0;
const SIDEBAR_LEFT: f32 = 14.0;
const SIDEBAR_W: f32 = 76.0;
const SIDEBAR_GAP: f32 = 16.0;
const CONTENT_RIGHT: f32 = 20.0;
const CONTENT_BOTTOM: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Wallpaper,
    Settings,
    About,
}

impl Page {
    const ALL: [Page; 3] = [Page::Wallpaper, Page::Settings, Page::About];

    fn label(self) -> &'static str {
        match self {
            Page::Wallpaper => "Обои",
            Page::Settings => "Настройки",
            Page::About => "О программе",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Page::Wallpaper => Icon::Wallpaper,
            Page::Settings => Icon::Settings,
            Page::About => Icon::Info,
        }
    }
}

/// Снимок состояния, который UI берёт под мьютексом на один кадр.
struct Snapshot {
    config: Config,
    status: EngineStatus,
    info: Option<crate::render::mf::VideoInfo>,
    file_size: u64,
    manual_pause: bool,
    overlay_pause: bool,
    attached: bool,
    error: Option<String>,
    preview_seq: u64,
    new_preview: Option<crate::state::PreviewImage>,
}

struct UiStatus {
    label: &'static str,
    color: Color32,
}

#[derive(Default)]
struct Actions {
    set_page: Option<Page>,
    pick_video: bool,
    toggle_pause: bool,
    set_fit: Option<FitMode>,
    toggle_autostart: bool,
    set_start_minimized: Option<bool>,
    set_pause_fullscreen: Option<bool>,
    set_theme: Option<ThemeMode>,
    set_accent: Option<Accent>,
    set_wbsglass: Option<crate::config::WbsGlass>,
    set_check_updates: Option<bool>,
    check_update: bool,
    fetch_update: bool,
    install_update: bool,
    exit: bool,
    hide: bool,
    open_url: Option<String>,
    open_logs: bool,
    open_config: bool,
}

pub struct SettingsApp {
    shared: Arc<ShellShared>,
    page: Page,
    preview: Option<(u64, TextureHandle)>,
    loaded_preview_seq: u64,
    logo: Option<TextureHandle>,
    icon_tex: Option<TextureHandle>,
    applied_theme: Option<(ThemeMode, Accent, crate::config::WbsGlass)>,
    visible: bool,
    exiting: bool,
    /// Мелкое уведомление внизу (например, «Автозапуск включён»).
    toast: Option<(String, Instant)>,
    /// Последний известный внутренний размер окна — сохраняется при выходе.
    last_size: Option<[f32; 2]>,
    /// Флаг для основного потока: приложение завершено по команде из UI.
    done: Arc<Mutex<bool>>,
    /// Состояние автообновления (заполняется фоновыми потоками).
    update_slot: update::UpdateSlot,
}

impl SettingsApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        shared: Arc<ShellShared>,
        ctx_holder: Arc<OnceLock<egui::Context>>,
        visible: bool,
        done: Arc<Mutex<bool>>,
    ) -> Self {
        let _ = ctx_holder.set(cc.egui_ctx.clone());
        theme::install_fonts(&cc.egui_ctx);
        let logo = load_png_texture(
            &cc.egui_ctx,
            "wbs-logo",
            include_bytes!("../../assets/logo-mark.png"),
        );
        let icon_tex = load_png_texture(
            &cc.egui_ctx,
            "wbs-app-icon",
            include_bytes!("../../assets/icon.png"),
        );
        let update_slot = update::new_slot(std::env::current_exe().unwrap_or_default());
        let mut app = Self {
            shared,
            page: Page::Wallpaper,
            preview: None,
            loaded_preview_seq: 0,
            logo,
            icon_tex,
            applied_theme: None,
            visible,
            exiting: false,
            toast: None,
            last_size: None,
            done,
            update_slot,
        };
        app.last_size = app
            .shared
            .state
            .lock()
            .ok()
            .and_then(|s| s.config.window_size);
        let auto_check = match app.shared.state.lock() {
            Ok(mut s) => {
                s.window_visible = visible;
                s.config.check_updates
            }
            Err(_) => true,
        };
        let ctx = cc.egui_ctx.clone();
        app.sync_theme(&ctx);
        // Тихая проверка обновлений при запуске (один запрос манифеста; установка — по кнопке).
        if auto_check {
            update::spawn_check(app.update_slot.clone(), ctx);
        }
        app
    }

    fn sync_theme(&mut self, ctx: &egui::Context) {
        let key = self
            .shared
            .state
            .lock()
            .map(|s| (s.config.theme, s.config.accent, s.config.wbsglass))
            .unwrap_or((
                ThemeMode::Dark,
                Accent::Amethyst,
                crate::config::WbsGlass::default(),
            ));
        if self.applied_theme == Some(key) {
            return;
        }
        let pref = match key.0 {
            ThemeMode::Dark => egui::ThemePreference::Dark,
            ThemeMode::Light => egui::ThemePreference::Light,
            ThemeMode::Auto => egui::ThemePreference::System,
        };
        ctx.set_theme(pref);
        let dark = ctx.theme() == egui::Theme::Dark;
        let pal = Palette::new(dark, key.1).with_glass(&key.2);
        theme::apply(ctx, &pal);
        self.applied_theme = Some(key);
    }

    fn palette(&self, ctx: &egui::Context) -> Palette {
        let (accent, glass) = self
            .shared
            .state
            .lock()
            .map(|s| (s.config.accent, s.config.wbsglass))
            .unwrap_or((Accent::Amethyst, crate::config::WbsGlass::default()));
        Palette::new(ctx.theme() == egui::Theme::Dark, accent).with_glass(&glass)
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        if self.visible {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            return;
        }
        self.visible = true;
        if let Ok(mut s) = self.shared.state.lock() {
            s.window_visible = true;
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn hide_window(&mut self, ctx: &egui::Context) {
        if !self.visible {
            return;
        }
        self.visible = false;
        if let Ok(mut s) = self.shared.state.lock() {
            s.window_visible = false;
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }

    fn request_exit(&mut self, ctx: &egui::Context) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        crate::log::info("выход из приложения");
        // Запомнить размер окна, если пользователь его менял.
        if let Some(sz) = self.last_size {
            let to_save = if let Ok(mut s) = self.shared.state.lock() {
                if s.config.window_size != Some(sz) {
                    s.config.window_size = Some(sz);
                    Some(s.config.clone())
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(cfg) = to_save {
                if let Err(e) = cfg.save_default() {
                    crate::log::error(&format!("config save: {e}"));
                }
            }
        }
        let _ = self.shared.render_tx.send(RenderCommand::Quit);
        shell::shutdown(&self.shared);
        if let Ok(mut done) = self.done.lock() {
            *done = true;
        }
        ctx.send_viewport_cmd(ViewportCommand::Close);
        ctx.request_repaint();
    }

    fn notify(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        ctx.request_repaint_after(Duration::from_secs(3));
    }

    /// Сохранить конфиг и показать ошибку, если не вышло.
    fn save_config(&mut self, ctx: &egui::Context, cfg: &Config) {
        if let Err(e) = cfg.save_default() {
            crate::log::error(&format!("config save: {e}"));
            if let Ok(mut s) = self.shared.state.lock() {
                s.error = Some(format!("Не удалось сохранить настройки: {e}"));
            }
            ctx.request_repaint();
        }
    }

    /// Выбрать видео: сохранить в конфиг и отправить в поток рендера.
    fn apply_video(&mut self, ctx: &egui::Context, path: &Path) {
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if !abs.is_file() {
            if let Ok(mut s) = self.shared.state.lock() {
                s.error = Some(format!("Файл не найден: {}", abs.display()));
            }
            ctx.request_repaint();
            return;
        }
        crate::log::info(&format!("выбрано видео: {}", abs.display()));
        let cfg = if let Ok(mut s) = self.shared.state.lock() {
            s.config.video = Some(abs.to_string_lossy().into_owned());
            s.error = None;
            s.config.clone()
        } else {
            return;
        };
        self.save_config(ctx, &cfg);
        let _ = self.shared.render_tx.send(RenderCommand::SetVideo(abs));
        ctx.request_repaint();
    }

    fn pick_video(&mut self, ctx: &egui::Context) {
        // Окно должно быть видимо, чтобы диалог был поверх него.
        self.show_window(ctx);
        let owner = dialog::settings_window();
        if let Some(path) = dialog::pick_video(owner) {
            self.apply_video(ctx, &path);
        }
    }

    /// Обработка команд оболочки/второго экземпляра. Вызывается и при скрытом окне.
    pub fn handle_inbox(&mut self, ctx: &egui::Context) {
        if !self.exiting && ctx.input(|i| i.viewport().close_requested()) {
            // Закрытие окна = скрыться в трей, программа продолжает работать.
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_window(ctx);
        }
        if self.exiting {
            return;
        }
        let inbox = self
            .shared
            .inbox
            .lock()
            .map(|mut i| std::mem::take(&mut *i))
            .unwrap_or_default();
        if inbox.exit {
            self.request_exit(ctx);
            return;
        }
        if inbox.show {
            self.show_window(ctx);
        }
        if inbox.pick_video {
            self.pick_video(ctx);
        }
        if let Some(path) = inbox.set_video {
            self.apply_video(ctx, &path);
        }
        // Esc скрывает окно в трей (только когда оно видимо).
        if self.visible && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.hide_window(ctx);
        }
        self.sync_theme(ctx);
    }

    fn status_of(&self, snap: &Snapshot, pal: &Palette) -> UiStatus {
        match &snap.status {
            EngineStatus::Error(_) => UiStatus {
                label: "Ошибка",
                color: pal.err,
            },
            EngineStatus::Idle => UiStatus {
                label: "Видео не выбрано",
                color: pal.muted,
            },
            EngineStatus::Paused => UiStatus {
                label: if snap.overlay_pause {
                    "Пауза · полный экран"
                } else {
                    "Пауза"
                },
                color: pal.warn,
            },
            EngineStatus::Playing => {
                if snap.info.is_some() && snap.attached {
                    UiStatus {
                        label: "Обои активны",
                        color: pal.ok,
                    }
                } else if snap.info.is_some() {
                    UiStatus {
                        label: "Подключение…",
                        color: pal.warn,
                    }
                } else {
                    UiStatus {
                        label: "Запуск…",
                        color: pal.muted,
                    }
                }
            }
        }
    }

    fn take_snapshot(&mut self) -> Snapshot {
        let s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let new_preview = if s.preview_seq != self.loaded_preview_seq {
            Some(s.preview.clone()).flatten()
        } else {
            None
        };
        Snapshot {
            config: s.config.clone(),
            status: s.status.clone(),
            info: s.info,
            file_size: s.file_size,
            manual_pause: s.manual_pause,
            overlay_pause: s.overlay_pause,
            attached: s.attached,
            error: s.error.clone(),
            preview_seq: s.preview_seq,
            new_preview,
        }
    }

    fn update_preview_texture(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        if let Some(img) = &snap.new_preview {
            if img.width > 0
                && img.height > 0
                && img.rgba.len() == (img.width * img.height * 4) as usize
            {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width as usize, img.height as usize],
                    &img.rgba,
                );
                let tex = ctx.load_texture("wbs-preview", color, TextureOptions::LINEAR);
                self.preview = Some((snap.preview_seq, tex));
            }
            self.loaded_preview_seq = snap.preview_seq;
        }
    }
}

impl eframe::App for SettingsApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_inbox(ctx);
        // Запоминаем внутренний размер окна, чтобы восстановить его при следующем запуске.
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let sz = [rect.width().round(), rect.height().round()];
            let changed = match self.last_size {
                None => true,
                Some(prev) => (prev[0] - sz[0]).abs() >= 1.0 || (prev[1] - sz[1]).abs() >= 1.0,
            };
            if changed && sz[0] >= 640.0 && sz[1] >= 420.0 {
                self.last_size = Some(sz);
            }
        }
        // Тост живёт 2.6 с.
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_millis(2600) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        // Снег WBSGlass анимируется только пока окно видно и в фокусе (как freeze в Kit).
        if self.visible && ctx.input(|i| i.viewport().focused.unwrap_or(false)) {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        // Если окно скрыто, а превью обновилось — подгрузим текстуру заранее.
        if !self.visible {
            let seq = self.shared.state.lock().map(|s| s.preview_seq).unwrap_or(0);
            if seq != self.loaded_preview_seq {
                let snap = self.take_snapshot();
                self.update_preview_texture(ctx, &snap);
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.exiting {
            return;
        }
        let ctx = ui.ctx().clone();
        self.sync_theme(&ctx);
        let snap = self.take_snapshot();
        self.update_preview_texture(&ctx, &snap);
        let pal = self.palette(&ctx);
        let status = self.status_of(&snap, &pal);

        // Drag & drop файлов в окно.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        let pending_video: Option<PathBuf> = dropped.into_iter().next();

        let mut act = Actions::default();

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::same(0)),
            )
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let now = ctx.input(|i| i.time) as f32;
                widgets::paint_background(ui.painter(), rect, &pal, now);

                // ── Заголовок ──
                if self.titlebar(ui, rect, &pal, &status) {
                    act.hide = true;
                }

                // ── Тело: сайдбар + контент ──
                let body_top = rect.top() + TITLEBAR_H;
                let sidebar = Rect::from_min_max(
                    pos2(rect.left() + SIDEBAR_LEFT, body_top),
                    pos2(
                        rect.left() + SIDEBAR_LEFT + SIDEBAR_W,
                        rect.bottom() - CONTENT_BOTTOM,
                    ),
                );
                self.sidebar(ui, sidebar, &pal, &status, &mut act);

                let content = Rect::from_min_max(
                    pos2(sidebar.right() + SIDEBAR_GAP, body_top + 4.0),
                    pos2(rect.right() - CONTENT_RIGHT, rect.bottom() - CONTENT_BOTTOM),
                );
                let page = self.page;
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(content)
                        .layout(Layout::top_down(Align::Min)),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .show(ui, |ui| {
                                ui.set_width((content.width() - 8.0).max(200.0));
                                match page {
                                    Page::Wallpaper => {
                                        self.page_wallpaper(ui, &pal, &snap, &mut act)
                                    }
                                    Page::Settings => self.page_settings(ui, &pal, &snap, &mut act),
                                    Page::About => self.page_about(ui, &pal, &snap, &mut act),
                                }
                                ui.add_space(4.0);
                            });
                    },
                );

                // Оверлей перетаскивания файла.
                if hovering_files {
                    let r = rect.shrink(10.0);
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        18,
                        theme::alpha(pal.accent_b, if pal.dark { 120 } else { 96 }),
                    );
                    p.rect_stroke(r, 18, Stroke::new(2.0, pal.accent_a), StrokeKind::Inside);
                    widgets::draw_icon(
                        p,
                        pos2(r.center().x, r.center().y - 26.0),
                        40.0,
                        Icon::DragDrop,
                        pal.text,
                        2.6,
                    );
                    p.text(
                        pos2(r.center().x, r.center().y + 22.0),
                        Align2::CENTER_CENTER,
                        "Отпустите файл — видео станет живыми обоями",
                        widgets::font(17.0),
                        pal.text,
                    );
                }

                // Тост внизу по центру.
                if let Some((msg, at)) = &self.toast {
                    let alpha_t =
                        (1.0 - (at.elapsed().as_secs_f32() - 2.1).max(0.0) / 0.5).clamp(0.0, 1.0);
                    let a = (alpha_t * 255.0) as u8;
                    let g = ui.painter().layout_no_wrap(
                        msg.clone(),
                        widgets::font(12.5),
                        Color32::WHITE,
                    );
                    let w = g.size().x + 30.0;
                    let r = Rect::from_center_size(
                        pos2(rect.center().x, rect.bottom() - 30.0),
                        vec2(w, 32.0),
                    );
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        16,
                        theme::alpha(
                            theme::mix(pal.glass_strong, Color32::from_rgb(10, 14, 30), 0.35),
                            a,
                        ),
                    );
                    p.rect_stroke(
                        r,
                        16,
                        Stroke::new(1.0, theme::alpha(pal.accent_b, (a as f32 * 0.55) as u8)),
                        StrokeKind::Inside,
                    );
                    p.galley_with_override_text_color(
                        r.center() - g.size() * 0.5,
                        g,
                        Color32::from_rgba_unmultiplied(255, 255, 255, a),
                    );
                }
            });

        // Применяем собранные действия после отрисовки.
        self.apply_actions(&ctx, &snap, act);
        if let Some(path) = pending_video {
            self.apply_video(&ctx, &path);
        }
    }
}

impl SettingsApp {
    fn apply_actions(&mut self, ctx: &egui::Context, snap: &Snapshot, act: Actions) {
        if let Some(p) = act.set_page {
            self.page = p;
        }
        if act.hide {
            self.hide_window(ctx);
        }
        if act.pick_video {
            self.pick_video(ctx);
        }
        if act.toggle_pause {
            let new_pause = !snap.manual_pause;
            if let Ok(mut s) = self.shared.state.lock() {
                s.manual_pause = new_pause;
                if new_pause {
                    s.status = EngineStatus::Paused;
                } else if !s.overlay_pause {
                    s.status = if s.info.is_some() {
                        EngineStatus::Playing
                    } else {
                        EngineStatus::Idle
                    };
                }
            }
            let _ = self
                .shared
                .render_tx
                .send(RenderCommand::SetManualPause(new_pause));
            ctx.request_repaint();
        }
        if let Some(fit) = act.set_fit {
            if fit != snap.config.fit {
                let mut cfg = snap.config.clone();
                cfg.fit = fit;
                if let Ok(mut s) = self.shared.state.lock() {
                    s.config.fit = fit;
                }
                self.save_config(ctx, &cfg);
                let _ = self.shared.render_tx.send(RenderCommand::SetFit);
            }
        }
        if act.toggle_autostart {
            shell::set_autostart(&self.shared, !snap.config.autostart);
            let ok = self
                .shared
                .state
                .lock()
                .map(|s| s.config.autostart)
                .unwrap_or(false);
            self.notify(
                ctx,
                if ok {
                    "Автозапуск включён"
                } else {
                    "Автозапуск выключен"
                },
            );
        }
        let mut cfg = snap.config.clone();
        let mut changed = false;
        if let Some(v) = act.set_start_minimized {
            cfg.start_minimized = v;
            changed = true;
        }
        if let Some(v) = act.set_pause_fullscreen {
            cfg.pause_on_fullscreen = v;
            changed = true;
        }
        if let Some(v) = act.set_theme {
            cfg.theme = v;
            changed = true;
        }
        if let Some(v) = act.set_accent {
            cfg.accent = v;
            changed = true;
        }
        if let Some(v) = act.set_wbsglass {
            cfg.wbsglass = v;
            changed = true;
        }
        if let Some(v) = act.set_check_updates {
            cfg.check_updates = v;
            changed = true;
        }
        if changed {
            if let Ok(mut s) = self.shared.state.lock() {
                s.config.theme = cfg.theme;
                s.config.accent = cfg.accent;
                s.config.start_minimized = cfg.start_minimized;
                s.config.pause_on_fullscreen = cfg.pause_on_fullscreen;
                s.config.wbsglass = cfg.wbsglass;
                s.config.check_updates = cfg.check_updates;
            }
            self.save_config(ctx, &cfg);
            self.sync_theme(ctx);
            ctx.request_repaint();
        }
        if let Some(url) = act.open_url {
            if let Err(e) = dialog::open_url(&url) {
                crate::log::error(&format!("open_url {url}: {e}"));
                self.notify(ctx, "Не удалось открыть ссылку");
            }
        }
        if act.open_logs {
            if let Some(dir) = crate::config::log_dir() {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = dialog::open_folder(&dir) {
                    crate::log::error(&format!("open logs: {e}"));
                }
            }
        }
        if act.check_update {
            update::spawn_check(self.update_slot.clone(), ctx.clone());
        }
        if act.fetch_update {
            update::spawn_fetch(self.update_slot.clone(), ctx.clone());
        }
        if act.install_update {
            let show_after = self.visible;
            if update::start_install(&self.update_slot, ctx, show_after) {
                self.request_exit(ctx);
            }
        }
        if act.open_config {
            if let Some(dir) = crate::config::config_dir() {
                let _ = std::fs::create_dir_all(&dir);
                if let Err(e) = dialog::open_folder(&dir) {
                    crate::log::error(&format!("open config dir: {e}"));
                }
            }
        }
        if act.exit {
            self.request_exit(ctx);
        }
    }

    // ───────────────────────── Заголовок ─────────────────────────

    /// Возвращает `true`, если нажат крестик (скрыть в трей).
    fn titlebar(&self, ui: &mut egui::Ui, rect: Rect, pal: &Palette, status: &UiStatus) -> bool {
        let top = rect.top();
        let cy = top + TITLEBAR_H * 0.5;
        let painter = ui.painter().clone();
        let mut hide_clicked = false;

        // Кнопки справа: [×] [—].
        let close_rect = Rect::from_min_size(
            pos2(rect.right() - 16.0 - 36.0, cy - 15.0),
            vec2(36.0, 30.0),
        );
        let min_rect = Rect::from_min_size(
            pos2(close_rect.left() - 4.0 - 36.0, cy - 15.0),
            vec2(36.0, 30.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(close_rect), |ui| {
            if widgets::titlebar_button(ui, pal, Icon::Close, true, "Скрыть в трей").clicked()
            {
                hide_clicked = true;
            }
        });
        ui.scope_builder(UiBuilder::new().max_rect(min_rect), |ui| {
            if widgets::titlebar_button(ui, pal, Icon::Minimize, false, "Свернуть").clicked()
            {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        });

        // Статус-пилюля левее кнопок.
        let pill_g = painter.layout_no_wrap(status.label.to_owned(), widgets::font(12.0), pal.text);
        let pill_w = pill_g.size().x + 30.0;
        let pill_rect = Rect::from_center_size(
            pos2(min_rect.left() - 10.0 - pill_w * 0.5, cy),
            vec2(pill_w, 26.0),
        );
        widgets::paint_status_pill(&painter, pal, pill_rect, status.label, status.color, true);

        // Иконка приложения и название.
        let icon_rect =
            Rect::from_center_size(pos2(rect.left() + 16.0 + 14.0, cy), vec2(28.0, 28.0));
        if let Some(tex) = &self.icon_tex {
            painter.image(
                tex.id(),
                icon_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            widgets::draw_icon(
                &painter,
                icon_rect.center(),
                24.0,
                Icon::Wallpaper,
                pal.accent_ink,
                2.0,
            );
        }
        let tx = icon_rect.right() + 10.0;
        let g1 = painter.layout_no_wrap(APP_DISPLAY_NAME.to_owned(), widgets::font(15.0), pal.text);
        let g2 = painter.layout_no_wrap(
            "WopBlockStudio · продукт WBS".to_owned(),
            widgets::font(11.0),
            pal.dim,
        );
        widgets::galley_bold(
            &painter,
            pos2(tx, cy - g1.size().y - 1.0),
            g1.clone(),
            pal.text,
            0.4,
        );
        painter.galley_with_override_text_color(pos2(tx, cy + 1.0), g2, pal.dim);

        // Бейдж версии рядом с названием.
        let gv = painter.layout_no_wrap(
            format!("v{APP_VERSION}"),
            widgets::font(10.5),
            pal.accent_ink,
        );
        let vr = Rect::from_min_size(
            pos2(tx + g1.size().x + 8.0, cy - g1.size().y - 1.0),
            vec2(gv.size().x + 12.0, 17.0),
        );
        painter.rect_filled(vr, 8, pal.accent_soft);
        painter.rect_stroke(
            vr,
            8,
            Stroke::new(1.0, theme::alpha(pal.accent_b, 110)),
            StrokeKind::Inside,
        );
        painter.galley_with_override_text_color(vr.center() - gv.size() * 0.5, gv, pal.accent_ink);

        // Тонкая градиентная линия под заголовком (`.titlebar::after` из WBS Kit).
        let ly = top + TITLEBAR_H - 0.5;
        let mut line = egui::Mesh::default();
        let wcol = |a: u8| Color32::from_rgba_unmultiplied(255, 255, 255, a);
        let xs = [
            rect.left() + 16.0,
            rect.left() + rect.width() * 0.18,
            rect.left() + rect.width() * 0.52,
            rect.left() + rect.width() * 0.82,
            rect.right() - 16.0,
        ];
        let cols = [
            wcol(0),
            wcol(34),
            theme::alpha(pal.accent_c, 78),
            wcol(34),
            wcol(0),
        ];
        for (x, c) in xs.iter().zip(cols) {
            line.colored_vertex(pos2(*x, ly), c);
            line.colored_vertex(pos2(*x, ly + 1.0), c);
        }
        for i in 0..4u32 {
            let a = i * 2;
            line.add_triangle(a, a + 1, a + 2);
            line.add_triangle(a + 1, a + 3, a + 2);
        }
        painter.add(egui::Shape::mesh(line));

        // Зона перетаскивания окна.
        let drag_rect = Rect::from_min_max(
            pos2(rect.left() + 16.0, top + 6.0),
            pos2(pill_rect.left() - 10.0, top + TITLEBAR_H - 6.0),
        );
        let resp = ui
            .interact(
                drag_rect,
                ui.scope_id().with("titlebar-drag"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Grab);
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        hide_clicked
    }

    // ───────────────────────── Сайдбар ─────────────────────────

    fn sidebar(
        &self,
        ui: &mut egui::Ui,
        rect: Rect,
        pal: &Palette,
        status: &UiStatus,
        act: &mut Actions,
    ) {
        let painter = ui.painter().clone();
        // Стеклянная панель WBSGlass: тень, подложка, тинт, внутреннее свечение и кромка-преломление.
        painter.add(egui::Shape::Vec(widgets::glass_shapes(rect, 20, pal)));

        // Узкий сайдбар как в WBS Kit: логотип-плитка сверху, ниже — иконки-плитки
        // разделов (подписи в подсказках при наведении), внизу — точка состояния.
        let logo_rect =
            Rect::from_center_size(pos2(rect.center().x, rect.top() + 38.0), vec2(44.0, 44.0));
        if let Some(tex) = &self.logo {
            painter.image(
                tex.id(),
                logo_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            widgets::gradient_round_rect(
                &painter,
                logo_rect,
                13,
                pal.accent_a,
                pal.accent_b,
                pal.accent_c,
            );
            painter.text(
                logo_rect.center(),
                Align2::CENTER_CENTER,
                "W",
                widgets::font(22.0),
                Color32::WHITE,
            );
        }

        let mut y = rect.top() + 84.0;
        for page in Page::ALL {
            let item = Rect::from_center_size(pos2(rect.center().x, y + 23.0), vec2(46.0, 46.0));
            let id = ui.scope_id().with(("nav", page.label()));
            let resp = ui
                .interact(item, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(page.label());
            let selected = self.page == page;
            let t = ui
                .ctx()
                .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
            if selected {
                // Активная плитка — яркий градиент accent → accent2, как в сайдбаре Kit.
                painter.add(
                    egui::epaint::RectShape::filled(
                        item.translate(vec2(0.0, 5.0)).shrink(3.0),
                        13,
                        theme::alpha(pal.accent_b, if pal.dark { 90 } else { 60 }),
                    )
                    .with_blur_width(16.0),
                );
                widgets::gradient_round_rect(
                    &painter,
                    item,
                    13,
                    pal.accent_b,
                    theme::mix(pal.accent_b, pal.accent_c, 0.5),
                    pal.accent_c,
                );
                painter.rect_stroke(
                    item,
                    13,
                    Stroke::new(1.0, theme::alpha(Color32::WHITE, 70)),
                    StrokeKind::Inside,
                );
            } else if t > 0.0 {
                painter.rect_filled(
                    item,
                    13,
                    theme::alpha(
                        pal.btn_ghost_hover,
                        (pal.btn_ghost_hover.a() as f32 * t) as u8,
                    ),
                );
            }
            if resp.has_focus() {
                painter.rect_stroke(
                    item.expand(3.0),
                    16,
                    Stroke::new(2.0, theme::alpha(pal.accent_b, 190)),
                    StrokeKind::Outside,
                );
            }
            let ic = if selected {
                Color32::WHITE
            } else {
                theme::mix(pal.muted, pal.text, t)
            };
            widgets::draw_icon(&painter, item.center(), 21.0, page.icon(), ic, 1.9);
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, selected, page.label())
            });
            if resp.clicked() && !selected {
                act.set_page = Some(page);
            }
            y += 54.0;
        }

        // Точка состояния внизу сайдбара (подсказка — что происходит с обоями).
        let dot = pos2(rect.center().x, rect.bottom() - 28.0);
        if pal.dark {
            painter.circle_filled(dot, 10.0, theme::alpha(status.color, 38));
        }
        painter.circle_filled(dot, 4.5, status.color);
    }

    // ───────────────────────── Страница «Обои» ─────────────────────────

    fn page_wallpaper(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        snap: &Snapshot,
        act: &mut Actions,
    ) {
        ui.add_space(2.0);
        widgets::text_bold(ui, "Живые обои", 27.0, pal.text);
        ui.add_space(1.0);
        widgets::text(
            ui,
            "Видео за иконками рабочего стола — лёгкое, без Lively и лишних настроек.",
            13.0,
            pal.muted,
        );
        ui.add_space(10.0);

        let preview_ok = self
            .preview
            .as_ref()
            .map(|(seq, _)| *seq == snap.preview_seq)
            .unwrap_or(false);
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            let full_w = ui.available_width();

            // Превью по соотношению ролика, высота подобрана под окно 1040×700 без прокрутки.
            let aspect = snap
                .info
                .map(|i| i.aspect())
                .unwrap_or(16.0 / 9.0)
                .clamp(1.0, 3.2);
            let max_h = 286.0;
            let mut pw = full_w;
            let mut ph = pw / aspect;
            if ph > max_h {
                ph = max_h;
                pw = ph * aspect;
            }
            let (slot, _) = ui.allocate_exact_size(vec2(full_w, ph), Sense::hover());
            let img_rect = Rect::from_center_size(slot.center(), vec2(pw, ph));
            let painter = ui.painter().clone();
            painter.rect_filled(img_rect, 14, pal.preview_bg);
            let mut drawn = false;
            if preview_ok {
                if let Some((_, tex)) = &self.preview {
                    ui.put(
                        img_rect,
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            tex.id(),
                            vec2(pw, ph),
                        ))
                        .corner_radius(14),
                    );
                    drawn = true;
                }
            }
            if !drawn {
                let c = img_rect.center();
                widgets::draw_icon(
                    &painter,
                    pos2(c.x, c.y - 28.0),
                    46.0,
                    Icon::Wallpaper,
                    pal.dim,
                    2.2,
                );
                painter.text(
                    pos2(c.x, c.y + 16.0),
                    Align2::CENTER_CENTER,
                    "Видео ещё не выбрано",
                    widgets::font(15.0),
                    pal.muted,
                );
                painter.text(
                    pos2(c.x, c.y + 38.0),
                    Align2::CENTER_CENTER,
                    "Нажмите «Выбрать видео» или перетащите MP4 в окно",
                    widgets::font(12.0),
                    pal.dim,
                );
            }
            painter.rect_stroke(
                img_rect,
                14,
                Stroke::new(1.0, pal.border_strong),
                StrokeKind::Inside,
            );

            ui.add_space(12.0);

            // Имя файла.
            let name = snap
                .config
                .video
                .as_deref()
                .and_then(|v| Path::new(v).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Видео не выбрано".to_string());
            widgets::text(ui, name, 16.0, pal.text);
            ui.add_space(6.0);

            // Метаданные чипами.
            if let Some(info) = snap.info {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    widgets::chip(ui, pal, &format!("{} × {}", info.width, info.height));
                    widgets::chip(ui, pal, &format_fps(info.fps));
                    widgets::chip(ui, pal, &format_duration(info.duration_s));
                    if snap.file_size > 0 {
                        widgets::chip(ui, pal, &format_size(snap.file_size));
                    }
                    if let Some(ext) = snap
                        .config
                        .video
                        .as_deref()
                        .and_then(|v| Path::new(v).extension())
                        .map(|e| e.to_string_lossy().to_uppercase())
                    {
                        widgets::chip(ui, pal, &ext);
                    }
                });
                ui.add_space(12.0);
            } else {
                ui.add_space(8.0);
            }

            // Кнопки.
            ui.horizontal(|ui| {
                if widgets::button_with_icon(
                    ui,
                    pal,
                    "Выбрать видео…",
                    Icon::Folder,
                    ButtonKind::Primary,
                    true,
                )
                .clicked()
                {
                    act.pick_video = true;
                }
                ui.add_space(2.0);
                let (lbl, ic) = if snap.manual_pause {
                    ("Продолжить", Icon::Play)
                } else {
                    ("Пауза", Icon::Pause)
                };
                if widgets::button_with_icon(
                    ui,
                    pal,
                    lbl,
                    ic,
                    ButtonKind::Secondary,
                    snap.info.is_some(),
                )
                .clicked()
                {
                    act.toggle_pause = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(fit) = widgets::segmented(
                        ui,
                        pal,
                        &[
                            (FitMode::Cover, "Заполнить экран"),
                            (FitMode::Contain, "Вписать"),
                        ],
                        snap.config.fit,
                        false,
                        true,
                    ) {
                        act.set_fit = Some(fit);
                    }
                });
            });

            if snap.overlay_pause {
                ui.add_space(8.0);
                widgets::text(
                    ui,
                    "Обои на паузе: открыто полноэкранное приложение.",
                    12.0,
                    pal.warn,
                );
            }
        });

        if let Some(err) = &snap.error {
            ui.add_space(10.0);
            widgets::notice(ui, pal, Icon::Info, pal.err, "Не получилось", err);
        }

        ui.add_space(10.0);
        widgets::card_soft(pal, pal.glass_low)
            .inner_margin(Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    widgets::draw_icon(ui.painter(), r.center(), 18.0, Icon::DragDrop, pal.accent_ink, 1.8);
                    widgets::text(
                        ui,
                        "Перетащите видео (MP4, MOV, WMV, AVI, MKV, WebM) в окно — оно станет обоями.",
                        12.0,
                        pal.muted,
                    );
                });
            });
    }

    // ───────────────────────── Страница «Настройки» ─────────────────────────

    fn page_settings(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        snap: &Snapshot,
        act: &mut Actions,
    ) {
        ui.add_space(2.0);
        widgets::text_bold(ui, "Настройки", 27.0, pal.text);
        ui.add_space(1.0);
        widgets::text(
            ui,
            "Запуск, поведение и оформление WBS Live Wallpaper.",
            13.0,
            pal.muted,
        );
        ui.add_space(10.0);

        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_label(ui, pal, "ЗАПУСК И ТРЕЙ");
            widgets::setting_row(
                ui,
                pal,
                "Автозапуск при входе в Windows",
                "Стартовать вместе с системой и сразу уходить в трей",
                |ui, _| {
                    if widgets::toggle(ui, pal, snap.config.autostart, true)
                        .on_hover_text("Запись в HKCU\\...\\Run")
                        .clicked()
                    {
                        act.toggle_autostart = true;
                    }
                },
            );
            widgets::divider(ui, pal);
            widgets::setting_row(
                ui,
                pal,
                "Запускать свёрнутым в трей",
                "При старте окно не показывать — только иконка в трее",
                |ui, _| {
                    if widgets::toggle(ui, pal, snap.config.start_minimized, true).clicked() {
                        act.set_start_minimized = Some(!snap.config.start_minimized);
                    }
                },
            );
        });

        ui.add_space(10.0);
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_label(ui, pal, "ПОВЕДЕНИЕ");
            widgets::setting_row(
                ui,
                pal,
                "Пауза в полноэкранных приложениях",
                "Не тратить ресурсы в играх и полноэкранном видео",
                |ui, _| {
                    if widgets::toggle(ui, pal, snap.config.pause_on_fullscreen, true).clicked() {
                        act.set_pause_fullscreen = Some(!snap.config.pause_on_fullscreen);
                    }
                },
            );
        });

        ui.add_space(10.0);
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            widgets::section_label(ui, pal, "ОФОРМЛЕНИЕ");
            widgets::setting_row(
                ui,
                pal,
                "Тема окна",
                "Тёмная, светлая или как в системе",
                |ui, _| {
                    if let Some(t) = widgets::segmented(
                        ui,
                        pal,
                        &[
                            (ThemeMode::Dark, "Тёмная"),
                            (ThemeMode::Light, "Светлая"),
                            (ThemeMode::Auto, "Авто"),
                        ],
                        snap.config.theme,
                        false,
                        true,
                    ) {
                        act.set_theme = Some(t);
                    }
                },
            );
            widgets::divider(ui, pal);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    widgets::text(ui, "Акцент", 14.0, pal.text);
                    ui.add_space(1.0);
                    widgets::text(
                        ui,
                        "Цветовой акцент интерфейса из палитры WBS Kit",
                        12.0,
                        pal.muted,
                    );
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                ui.add_space(4.0);
                for accent in Accent::ALL {
                    if widgets::swatch(ui, pal, accent, snap.config.accent == accent).clicked() {
                        act.set_accent = Some(accent);
                    }
                }
            });
        });

        // ── WBSGlass: параметры стекла (рецепт wbsglass.css из WBS Kit) ──
        ui.add_space(10.0);
        let g = snap.config.wbsglass;
        let mut changed: Option<crate::config::WbsGlass> = None;
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                widgets::section_label(ui, pal, "WBSGLASS");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let dirty = g != crate::config::WbsGlass::default();
                    if widgets::button_with_icon(
                        ui,
                        pal,
                        "Сбросить",
                        Icon::RotateCcw,
                        ButtonKind::Ghost,
                        dirty,
                    )
                    .clicked()
                    {
                        changed = Some(crate::config::WbsGlass::default());
                    }
                });
            });
            widgets::setting_row(
                ui,
                pal,
                "Стекло WBSGlass",
                "Прозрачное окно: виден рабочий стол, панели с преломляющей кромкой",
                |ui, _| {
                    if widgets::toggle(ui, pal, g.on, true).clicked() {
                        changed = Some(crate::config::WbsGlass { on: !g.on, ..g });
                    }
                },
            );
            widgets::divider(ui, pal);
            if let Some(v) = widgets::slider_row(
                ui,
                pal,
                "Оттенок",
                "Насколько тон палитры окрашивает стекло",
                g.tint,
                g.on,
                "Оттенок",
            ) {
                changed = Some(crate::config::WbsGlass { tint: v, ..g });
            }
            if let Some(v) = widgets::slider_row(
                ui,
                pal,
                "Преломление на краях",
                "Толщина и яркость светящейся кромки",
                g.refract,
                g.on,
                "Преломление на краях",
            ) {
                changed = Some(crate::config::WbsGlass { refract: v, ..g });
            }
            if let Some(v) = widgets::slider_row(
                ui,
                pal,
                "Заливка поверхности",
                "Плотность стеклянных панелей: левее — прозрачнее",
                g.surface,
                g.on,
                "Заливка поверхности",
            ) {
                changed = Some(crate::config::WbsGlass { surface: v, ..g });
            }
        });
        if let Some(v) = changed {
            act.set_wbsglass = Some(v);
        }
    }

    // ───────────────────────── Страница «О программе» ─────────────────────────

    fn page_about(&mut self, ui: &mut egui::Ui, pal: &Palette, snap: &Snapshot, act: &mut Actions) {
        ui.add_space(2.0);
        widgets::text_bold(ui, "О программе", 27.0, pal.text);
        ui.add_space(10.0);

        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(76.0, 76.0), Sense::hover());
                if let Some(tex) = &self.icon_tex {
                    ui.put(
                        r,
                        egui::Image::from_texture(egui::load::SizedTexture::new(
                            tex.id(),
                            vec2(76.0, 76.0),
                        ))
                        .corner_radius(18),
                    );
                }
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    widgets::text(ui, APP_DISPLAY_NAME, 21.0, pal.text);
                    ui.add_space(1.0);
                    widgets::text(
                        ui,
                        format!("Версия {APP_VERSION} · Windows x64 · Rust + Direct3D 11"),
                        12.5,
                        pal.muted,
                    );
                    ui.add_space(7.0);
                    widgets::tag(ui, pal, "Продукт WopBlockStudio (WBS)");
                });
            });
            ui.add_space(8.0);
            widgets::text(
                ui,
                "Лёгкие живые видео-обои: ролик играет за иконками рабочего стола, ставится на паузу в полноэкранных приложениях и обновляется только небольшими патчами.",
                13.0,
                pal.muted,
            );
        });

        // ── Обновления: манифест → дельта-патч (qbsdiff) → SHA-256 → подмена exe ──
        ui.add_space(10.0);
        let upd = update::snapshot(&self.update_slot);
        let mut want_check = false;
        let mut want_fetch = false;
        let mut want_install = false;
        let mut want_url: Option<String> = None;
        let mut want_auto: Option<bool> = None;
        let busy = matches!(
            upd.phase,
            UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Installing
        );
        let ready = matches!(upd.phase, UpdatePhase::Ready { .. });
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                widgets::section_label(ui, pal, "ОБНОВЛЕНИЯ");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button_with_icon(
                        ui,
                        pal,
                        "Проверить обновления",
                        Icon::Refresh,
                        ButtonKind::Secondary,
                        !busy && !ready,
                    )
                    .clicked()
                    {
                        want_check = true;
                    }
                });
            });
            match &upd.phase {
                UpdatePhase::Idle => {
                    widgets::text(ui, "Проверка ещё не выполнялась.", 12.5, pal.muted);
                }
                UpdatePhase::Checking => {
                    widgets::text(ui, "Проверяем GitHub…", 12.5, pal.muted);
                }
                UpdatePhase::UpToDate => {
                    widgets::text(
                        ui,
                        format!("Установлена последняя версия {APP_VERSION}."),
                        12.5,
                        pal.muted,
                    );
                }
                UpdatePhase::Available => {
                    if let Some(m) = &upd.manifest {
                        widgets::text(
                            ui,
                            format!("Доступна версия {} (у вас {APP_VERSION}).", m.version),
                            13.0,
                            pal.text,
                        );
                        let note = m
                            .notes
                            .lines()
                            .filter(|l| !l.trim().is_empty())
                            .take(3)
                            .collect::<Vec<_>>()
                            .join("\n");
                        if !note.is_empty() {
                            widgets::text(ui, note, 12.0, pal.muted);
                        }
                        ui.add_space(4.0);
                        match m.availability(APP_VERSION) {
                            Ok(Availability::Patch(p)) => {
                                let kb = p.size / 1024;
                                if widgets::button_with_icon(
                                    ui,
                                    pal,
                                    &format!("Обновить до {} · патч {kb} КБ", m.version),
                                    Icon::Refresh,
                                    ButtonKind::Primary,
                                    true,
                                )
                                .clicked()
                                {
                                    want_fetch = true;
                                }
                                widgets::text(
                                    ui,
                                    "Скачивается только дельта-патч (изменившиеся байты exe), затем проверка SHA-256 и установка.",
                                    11.5,
                                    pal.dim,
                                );
                            }
                            Ok(Availability::Setup(a)) => {
                                if widgets::button_with_icon(
                                    ui,
                                    pal,
                                    "Скачать установщик",
                                    Icon::External,
                                    ButtonKind::Primary,
                                    true,
                                )
                                .clicked()
                                {
                                    want_url = Some(a.url);
                                }
                                widgets::text(
                                    ui,
                                    "Патч доступен только с предыдущей версии — установщик обновит поверх, настройки сохранятся.",
                                    11.5,
                                    pal.dim,
                                );
                            }
                            _ => {
                                widgets::text(
                                    ui,
                                    "Файл обновления ещё не опубликован в релизе.",
                                    12.0,
                                    pal.dim,
                                );
                            }
                        }
                    }
                }
                UpdatePhase::Downloading { done, total } => {
                    let t = (*total).max(1) as f32;
                    let frac = (*done as f32 / t).clamp(0.0, 1.0);
                    widgets::text(
                        ui,
                        format!("Скачиваем патч… {} КБ из {} КБ", done / 1024, total / 1024),
                        12.5,
                        pal.muted,
                    );
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
                    let track = if pal.dark {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
                    } else {
                        Color32::from_rgba_unmultiplied(20, 28, 60, 30)
                    };
                    ui.painter().rect_filled(r, 4, track);
                    let fill =
                        Rect::from_min_size(r.min, vec2((r.width() * frac).max(0.0), r.height()));
                    ui.painter().rect_filled(fill, 4, pal.accent_b);
                }
                UpdatePhase::Ready { version, .. } => {
                    widgets::text(
                        ui,
                        format!("Патч {version} скачан, SHA-256 совпал, новый exe готов."),
                        13.0,
                        pal.text,
                    );
                    ui.add_space(4.0);
                    if widgets::button_with_icon(
                        ui,
                        pal,
                        "Установить и перезапустить",
                        Icon::Refresh,
                        ButtonKind::Primary,
                        true,
                    )
                    .clicked()
                    {
                        want_install = true;
                    }
                    widgets::text(
                        ui,
                        "Программа закроется, exe заменится и запустится заново. Настройки и видео сохранятся.",
                        11.5,
                        pal.dim,
                    );
                }
                UpdatePhase::Installing => {
                    widgets::text(
                        ui,
                        "Устанавливаем обновление… программа перезапустится.",
                        12.5,
                        pal.muted,
                    );
                }
                UpdatePhase::Error(e) => {
                    if e.contains("404") {
                        widgets::text(
                            ui,
                            "Репозиторий обновлений ещё не опубликован (HTTP 404).",
                            12.0,
                            pal.warn,
                        );
                        widgets::text(
                            ui,
                            "Проверка заработает после публикации первого релиза на GitHub.",
                            11.5,
                            pal.dim,
                        );
                    } else {
                        widgets::text(ui, format!("Не удалось: {e}"), 12.0, pal.warn);
                        widgets::text(
                            ui,
                            "Проверьте подключение к интернету и повторите.",
                            11.5,
                            pal.dim,
                        );
                    }
                }
            }
            widgets::divider(ui, pal);
            widgets::setting_row(
                ui,
                pal,
                "Проверять обновления при запуске",
                "Один запрос манифеста на GitHub; скачивание и установка — только по кнопке",
                |ui, _| {
                    if widgets::toggle(ui, pal, snap.config.check_updates, true).clicked() {
                        want_auto = Some(!snap.config.check_updates);
                    }
                },
            );
        });
        if want_check {
            act.check_update = true;
        }
        if want_fetch {
            act.fetch_update = true;
        }
        if want_install {
            act.install_update = true;
        }
        if let Some(u) = want_url {
            act.open_url = Some(u);
        }
        if let Some(v) = want_auto {
            act.set_check_updates = Some(v);
        }

        ui.add_space(10.0);
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            widgets::section_label(ui, pal, "ССЫЛКИ И ПАПКИ");
            if widgets::link_row(
                ui,
                pal,
                Icon::External,
                "Сайт WopBlockStudio",
                "wopblockstudio.ru",
            )
            .clicked()
            {
                act.open_url = Some("https://wopblockstudio.ru".into());
            }
            if widgets::link_row(
                ui,
                pal,
                Icon::External,
                "Telegram-канал автора",
                "@woparh_official",
            )
            .clicked()
            {
                act.open_url = Some("https://t.me/woparh_official".into());
            }
            if widgets::link_row(
                ui,
                pal,
                Icon::External,
                "Чат WopBlockStudio",
                "@wopblockstudio_chat",
            )
            .clicked()
            {
                act.open_url = Some("https://t.me/wopblockstudio_chat".into());
            }
            ui.add_space(2.0);
            if widgets::link_row(
                ui,
                pal,
                Icon::Folder,
                "Папка с логами",
                "wbs-live-wallpaper.log",
            )
            .clicked()
            {
                act.open_logs = true;
            }
            if widgets::link_row(ui, pal, Icon::Folder, "Папка с настройками", "config.json")
                .clicked()
            {
                act.open_config = true;
            }
        });

        ui.add_space(10.0);
        widgets::glass_panel(ui, pal, 20, 14, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if widgets::button_with_icon(
                    ui,
                    pal,
                    "Выход из программы",
                    Icon::Power,
                    ButtonKind::Danger,
                    true,
                )
                .clicked()
                {
                    act.exit = true;
                }
                ui.add_space(4.0);
                widgets::text(
                    ui,
                    "Обои вернутся к стандартным, настройки и автозапуск сохранятся.",
                    12.0,
                    pal.muted,
                );
            });
        });
    }
}

// ───────────────────────── Вспомогательные функции ─────────────────────────

fn load_png_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<TextureHandle> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    let img = egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &rgba,
    );
    Some(ctx.load_texture(name, img, TextureOptions::LINEAR))
}

fn format_duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn format_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} ГБ", b / 1e9).replace('.', ",")
    } else if b >= 1e6 {
        let v = b / 1e6;
        if v >= 100.0 {
            format!("{v:.0} МБ")
        } else {
            format!("{v:.1} МБ").replace('.', ",")
        }
    } else if b >= 1e3 {
        format!("{:.0} КБ", b / 1e3)
    } else {
        format!("{bytes} Б")
    }
}

fn format_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.05 {
        format!("{:.0} кадр/с", fps)
    } else {
        format!("{fps:.1} кадр/с").replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_duration() {
        assert_eq!(format_duration(0.0), "00:00");
        assert_eq!(format_duration(6.04), "00:06");
        assert_eq!(format_duration(61.6), "01:02");
        assert_eq!(format_duration(3725.0), "1:02:05");
    }

    #[test]
    fn formats_size() {
        assert_eq!(format_size(7_830_000), "7,8 МБ");
        assert_eq!(format_size(512), "512 Б");
        assert_eq!(format_size(2_400_000_000), "2,4 ГБ");
        assert_eq!(format_size(15_000), "15 КБ");
    }

    #[test]
    fn formats_fps() {
        assert_eq!(format_fps(24.0), "24 кадр/с");
        assert_eq!(format_fps(23.976), "24 кадр/с");
        assert_eq!(format_fps(29.5), "29,5 кадр/с");
    }
}
