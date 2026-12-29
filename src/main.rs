#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;

mod cli;
mod commands;
mod config;
mod dialog;
mod icon;
mod library;
mod log;
mod playlist;
mod render;
mod shell;
mod single;
mod state;
mod update;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use commands::AppCtx;
use config::{Config, APP_DISPLAY_NAME, APP_VERSION};
use render::RenderCommand;
use shell::ShellShared;
use state::{AppState, UiInbox, Wake};
use tauri::{Emitter, Manager};
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};

const HELP_TEXT: &str =
    "WBS Live Wallpaper — живые видео и фото обои для Windows от WopBlockStudio (WBS).\n\n\
Использование:\n  \
wbs-live-wallpaper.exe [--video <путь>] [--playlist <id>] [--next|--previous] [--force] [--show] [--minimized] [--exit] [--version] [--help]\n\n\
  \
--video <путь>    добавить видео/фото в библиотеку и поставить обоями (MP4, MOV, WMV, AVI, MKV, WebM, JPG, PNG, GIF, WebP, BMP, TIFF)\n  \
--playlist <id>   запустить плейлист из playlists.json по id\n  \
--next            следующие обои (по плейлисту или библиотеке)\n  \
--previous        предыдущие обои\n  \
--force           принудительно перепривязать обои к рабочему столу и показать их\n  \
--show            показать окно уже запущенного экземпляра\n  \
--minimized       запуститься свёрнутым в трей\n  \
--exit            закрыть уже запущенный экземпляр\n  \
--version         показать версию\n  \
--help            эта справка\n\n\
Обновления: кнопка «Проверить обновления» в окне (О программе) или\n\
файл updates/wallpaper.json в репозитории GitHub.\n\n\
Настройки:  %APPDATA%\\WBS Live Wallpaper\\config.json\n\
Плейлисты:  %APPDATA%\\WBS Live Wallpaper\\playlists.json\n\
Библиотека: %LOCALAPPDATA%\\WBS Live Wallpaper\\library\n\
Лог:        %LOCALAPPDATA%\\WBS Live Wallpaper\\wbs-live-wallpaper.log";

fn message_box(text: &str, caption: &str) {
    let t: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let c: Vec<u16> = caption.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(t.as_ptr()),
            PCWSTR(c.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn main() {
    let cli = cli::parse_args(std::env::args().skip(1));
    if cli.version {
        message_box(
            &format!("{APP_DISPLAY_NAME} {APP_VERSION}\nWopBlockStudio (WBS)"),
            APP_DISPLAY_NAME,
        );
        return;
    }
    if cli.help {
        message_box(HELP_TEXT, APP_DISPLAY_NAME);
        return;
    }

    log::init();
    log::info(&format!("=== {APP_DISPLAY_NAME} {APP_VERSION} ==="));
    log::info(&format!(
        "аргументы: {:?}; exe: {}",
        std::env::args().skip(1).collect::<Vec<_>>(),
        std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    ));

    // Помощник установки обновления: запущен новым exe, работает до и без
    // single-instance (старый экземпляр ещё жив и держит мьютекс).
    if let Some(a) = &cli.apply_update {
        if let Err(e) = update::run_apply_helper(a.pid, &a.target, a.show) {
            log::error(&format!("apply-update: {e}"));
        }
        return;
    }

    // Один экземпляр: второй передаёт команду первому и выходит.
    if let Some(instance) = single::acquire() {
        run_primary(cli, instance);
    } else if cli.exit {
        if !single::send_command("exit") {
            log::warn("--exit: запущенный экземпляр не ответил");
            return;
        }
        // Ждём, пока первый экземпляр освободит мьютекс (до 12 с).
        for _ in 0..120 {
            if let Some(inst) = single::acquire() {
                drop(inst);
                log::info("--exit: первый экземпляр завершился");
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    } else {
        let cmd = if cli.exit {
            "exit".to_string()
        } else if cli.next {
            "next".to_string()
        } else if cli.previous {
            "previous".to_string()
        } else if cli.force {
            "force".to_string()
        } else if let Some(id) = &cli.playlist {
            format!("playlist:{id}")
        } else if let Some(v) = &cli.video {
            let abs = std::path::absolute(v).unwrap_or_else(|_| v.clone());
            format!("video:{}", abs.display())
        } else {
            "open".to_string()
        };
        if single::send_command(&cmd) {
            log::info(&format!("команда передана запущенному экземпляру: {cmd}"));
        } else {
            log::warn("не удалось передать команду запущенному экземпляру");
        }
    }
}

/// Установленная копия лежит в `%LOCALAPPDATA%\Programs\WBS Live Wallpaper`.
fn is_installed_copy() -> bool {
    let Some(exe) = std::env::current_exe().ok() else {
        return false;
    };
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let target = PathBuf::from(local)
        .join("Programs")
        .join(config::APP_DIR_NAME);
    exe.starts_with(&target)
}

fn run_primary(cli: cli::Cli, _instance: single::SingleInstance) {
    if cli.exit {
        // Первый экземпляр ещё не запущен — закрывать нечего.
        return;
    }

    let config_existed = config::config_path().is_file();
    let mut cfg = Config::load_default();
    let installed = is_installed_copy();

    // Первый запуск установленной копии: включаем автозапуск по умолчанию.
    if !config_existed && installed {
        cfg.autostart = true;
        match autostart::enable() {
            Ok(()) => {
                log::info("автозапуск включён по умолчанию (первый запуск установленной копии)")
            }
            Err(e) => {
                log::warn(&format!("автозапуск при первом запуске: {e}"));
                cfg.autostart = false;
            }
        }
    }

    // Миграция старого плоского плейлиста (`playlist` + интервал в минутах)
    // в `playlists.json` с dwell-секундами, как в RustyWallpaper.
    let mut config_changed = playlist::migrate_legacy_playlist(&mut cfg);

    // Проверить, что активный плейлист ещё существует.
    if let Some(id) = cfg.active_playlist.clone() {
        let lists = playlist::load_playlists();
        if playlist::find(&lists, &id).is_none() {
            log::warn(&format!(
                "активный плейлист «{id}» не найден — одиночный файл"
            ));
            cfg.active_playlist = None;
            cfg.playlist_index = 0;
            config_changed = true;
        }
    }

    // Видео из командной строки: импортируем в библиотеку и ставим обоями.
    if let Some(v) = &cli.video {
        let abs = std::path::absolute(v).unwrap_or_else(|_| v.clone());
        if abs.is_file() {
            let lib_path = match library::import_file(&abs) {
                Ok(p) => p,
                Err(e) => {
                    log::warn(&format!("библиотека: {e} — используем исходный путь"));
                    abs
                }
            };
            cfg.video = Some(lib_path.to_string_lossy().into_owned());
            cfg.active_playlist = None;
            cfg.playlist_index = 0;
            log::info(&format!("обои из аргументов: {}", lib_path.display()));
        } else {
            log::warn(&format!(
                "видео из аргументов не найдено: {}",
                abs.display()
            ));
        }
    }

    // Плейлист из командной строки: запускаем при старте (render сам
    // поднимет его из config.active_playlist).
    if let Some(id) = &cli.playlist {
        let lists = playlist::load_playlists();
        if playlist::find(&lists, id).is_some_and(|p| p.is_playable()) {
            cfg.active_playlist = Some(id.clone());
            cfg.playlist_index = 0;
            log::info(&format!("плейлист из аргументов: {id}"));
        } else {
            log::warn(&format!("плейлист из аргументов не найден или пуст: {id}"));
        }
    }

    // Текущие обои при первом запуске новой версии: копируем в библиотеку,
    // чтобы они были видны на странице «Обои» (как импорт в референсе).
    if let Some(v) = cfg.video_path() {
        if v.is_file() && library::is_supported(&v) && !library::in_library(&v) {
            match library::import_file(&v) {
                Ok(lib_path) => {
                    log::info(&format!(
                        "обои добавлены в библиотеку: {}",
                        lib_path.display()
                    ));
                    cfg.video = Some(lib_path.to_string_lossy().into_owned());
                    config_changed = true;
                }
                Err(e) => log::warn(&format!("библиотека: {e}")),
            }
        }
    }
    // Синхронизировать индекс библиотеки при старте.
    let library_count = library::scan_library().len();
    log::info(&format!("библиотека: файлов {library_count}"));

    // Синхронизация автозапуска:
    //  - установленная копия следует настройке (включая путь к exe после переустановки);
    //  - dev/portable-запуск не трогает реестр, если автозапуск не включён явно.
    if installed {
        if let Err(e) = autostart::sync(cfg.autostart) {
            log::warn(&format!("автозапуск: {e}"));
        }
    } else if cfg.autostart && !autostart::is_enabled() {
        if let Err(e) = autostart::enable() {
            log::warn(&format!("автозапуск: {e}"));
        }
    }
    if !config_existed || cli.video.is_some() || config_changed {
        if let Err(e) = cfg.save_default() {
            log::warn(&format!("сохранение конфига: {e}"));
        }
    }

    let start_visible = cli.show || !(cli.minimized || cfg.start_minimized);
    let state = Arc::new(Mutex::new(AppState::new(cfg.clone())));
    if let Ok(mut s) = state.lock() {
        s.window_visible = start_visible;
    }
    let (render_tx, render_rx) = std::sync::mpsc::channel::<RenderCommand>();
    let inbox = Arc::new(Mutex::new(UiInbox::default()));
    let wake_holder: Arc<OnceLock<Wake>> = Arc::new(OnceLock::new());

    let shared = Arc::new(ShellShared {
        state: state.clone(),
        inbox: inbox.clone(),
        render_tx: render_tx.clone(),
        wake: wake_holder.clone(),
        hwnd: OnceLock::new(),
    });

    // Поток рендера обоев (D3D11 + Media Foundation + WorkerW).
    let repaint_holder = wake_holder.clone();
    let repaint: Wake = Arc::new(move || {
        if let Some(wake) = repaint_holder.get() {
            wake();
        }
    });
    let render_handle = render::spawn(state.clone(), render_rx, repaint);

    // Поток оболочки: трей, меню, WM_COPYDATA.
    let shell_handle = match shell::spawn(shared.clone()) {
        Ok(h) => Some(h),
        Err(e) => {
            log::error(&format!("поток оболочки: {e}"));
            None
        }
    };

    // Интерфейс — Tauri 2 + WebView2 (HTML/CSS/JS в папке ui).
    let update_slot = update::new_slot(std::env::current_exe().unwrap_or_default());
    let app_ctx = AppCtx {
        shared: shared.clone(),
        update: update_slot.clone(),
    };

    let shared_setup = shared.clone();
    let wake_setup = wake_holder.clone();
    let update_setup = update_slot.clone();
    let watcher_shared = shared.clone();

    let builder = tauri::Builder::default()
        .manage(app_ctx)
        .invoke_handler(tauri::generate_handler![
            commands::snapshot,
            commands::get_preview,
            commands::force_apply,
            commands::toggle_pause,
            commands::prev_media,
            commands::next_media,
            commands::pick_video_dialog,
            commands::import_dialog,
            commands::import_paths,
            commands::apply_video,
            commands::library_list,
            commands::toggle_favorite,
            commands::delete_library_item,
            commands::set_config,
            commands::export_settings,
            commands::import_settings,
            commands::playlists_list,
            commands::playlist_new,
            commands::playlist_save,
            commands::playlist_delete,
            commands::playlist_play,
            commands::check_update,
            commands::fetch_update,
            commands::install_update,
            commands::open_url,
            commands::open_logs,
            commands::open_config,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_is_maximized,
            commands::window_hide,
            commands::exit_app,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            // Будильник UI: любое изменение состояния → событие state-changed в WebView2.
            let handle_wake = handle.clone();
            let _ = wake_setup.set(Arc::new(move || {
                let _ = handle_wake.emit("state-changed", ());
            }));

            if let Some(win) = app.get_webview_window("main") {
                let ws = shared_setup
                    .state
                    .lock()
                    .ok()
                    .and_then(|s| s.config.window_size);
                if let Some([w, h]) = ws {
                    let w = w.clamp(900.0, 6000.0) as f64;
                    let h = h.clamp(620.0, 4000.0) as f64;
                    let _ = win.set_size(tauri::LogicalSize::new(w, h));
                    let _ = win.center();
                }
                if start_visible {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }

            // Тихая проверка обновлений при запуске (один запрос манифеста; установка — по кнопке).
            let auto_check = shared_setup
                .state
                .lock()
                .map(|s| s.config.check_updates)
                .unwrap_or(true);
            if auto_check {
                if let Some(wake) = wake_setup.get() {
                    update::spawn_check(update_setup.clone(), wake.clone());
                }
            }

            // Watcher inbox: показ окна из трея и второго экземпляра, выход.
            let handle_w = handle.clone();
            let shared_w = watcher_shared.clone();
            let _ = std::thread::Builder::new()
                .name("wbs-ui-inbox".into())
                .spawn(move || loop {
                    let inbox = match shared_w.inbox.lock() {
                        Ok(mut i) => std::mem::take(&mut *i),
                        Err(_) => break,
                    };
                    if inbox.exit {
                        save_window_size(&handle_w);
                        crate::log::info("приложение завершается по команде выхода");
                        handle_w.exit(0);
                        break;
                    }
                    if inbox.show || inbox.pick_video || inbox.set_video.is_some() {
                        let h = handle_w.clone();
                        let _ = handle_w.run_on_main_thread(move || {
                            if let Some(win) = h.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.unminimize();
                                let _ = win.set_focus();
                            }
                        });
                        if let Ok(mut s) = shared_w.state.lock() {
                            s.window_visible = true;
                        }
                        if let Some(wake) = shared_w.wake.get() {
                            wake();
                        }
                    }
                    if let Some(path) = inbox.set_video {
                        if let Err(e) = commands::apply_video_inner(&shared_w, &path) {
                            crate::log::warn(&format!("обои из второго экземпляра: {e}"));
                        }
                    }
                    if inbox.pick_video {
                        let _ = handle_w.emit("pick-video", ());
                    }
                    std::thread::sleep(Duration::from_millis(80));
                });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Закрытие окна = скрыться в трей, программа продолжает работать.
                api.prevent_close();
                let _ = window.hide();
                if let Some(ctx) = window.try_state::<AppCtx>() {
                    if let Ok(mut s) = ctx.shared.state.lock() {
                        s.window_visible = false;
                    }
                }
                crate::log::info("скрытие в трей: закрытие окна");
            }
        });

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            app.run(|app_handle, event| {
                if let tauri::RunEvent::Exit = event {
                    save_window_size(app_handle);
                }
            });
        }
        Err(e) => {
            log::error(&format!("Tauri: {e}"));
        }
    }

    // Окно закрылось: гарантированно останавливаем рендер и трей.
    let _ = render_tx.send(RenderCommand::Quit);
    shell::shutdown(&shared);
    let _ = render_handle.join();
    if let Some(h) = shell_handle {
        let _ = h.join();
    }
    log::info("приложение завершено");
}

/// Сохранить логический размер окна перед выходом (восстановится при следующем запуске).
fn save_window_size(handle: &tauri::AppHandle) {
    let Some(win) = handle.get_webview_window("main") else {
        return;
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let Ok(sz) = win.inner_size() else {
        return;
    };
    let w = (sz.width as f64 / scale).round() as f32;
    let h = (sz.height as f64 / scale).round() as f32;
    if w < 640.0 || h < 420.0 {
        return;
    }
    let cfg = if let Some(ctx) = handle.try_state::<AppCtx>() {
        if let Ok(mut s) = ctx.shared.state.lock() {
            if s.config.window_size != Some([w, h]) {
                s.config.window_size = Some([w, h]);
                Some(s.config.clone())
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    if let Some(cfg) = cfg {
        if let Err(e) = cfg.save_default() {
            log::error(&format!("config save: {e}"));
        }
    }
}
