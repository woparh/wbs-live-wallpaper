#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;

mod cli;
mod config;
mod dialog;
mod icon;
mod log;
mod render;
mod shell;
mod single;
mod state;
mod ui;
mod update;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use config::{Config, APP_DISPLAY_NAME, APP_VERSION};
use render::RenderCommand;
use shell::ShellShared;
use state::{AppState, UiInbox};
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};

const HELP_TEXT: &str =
    "WBS Live Wallpaper — живые видео-обои для Windows от WopBlockStudio (WBS).\n\n\
Использование:\n  \
wbs-live-wallpaper.exe [--video <путь>] [--minimized] [--exit] [--version] [--help]\n\n\
  \
--video <путь>   поставить указанное видео обоями (MP4, MOV, WMV, AVI, MKV, WebM)\n  \
--minimized      запуститься свёрнутым в трей\n  \
--exit           закрыть уже запущенный экземпляр\n  \
--version        показать версию\n  \
--help           эта справка\n\n\
Обновления: кнопка «Проверить обновления» в окне (О программе) или\n\
файл updates/wallpaper.json в репозитории GitHub.\n\n\
Настройки: %APPDATA%\\WBS Live Wallpaper\\config.json\n\
Лог:       %LOCALAPPDATA%\\WBS Live Wallpaper\\wbs-live-wallpaper.log";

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
        let cmd = if let Some(v) = &cli.video {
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

    // Видео из командной строки.
    if let Some(v) = &cli.video {
        let abs = std::path::absolute(v).unwrap_or_else(|_| v.clone());
        if abs.is_file() {
            cfg.video = Some(abs.to_string_lossy().into_owned());
            log::info(&format!("видео из аргументов: {}", abs.display()));
        } else {
            log::warn(&format!(
                "видео из аргументов не найдено: {}",
                abs.display()
            ));
        }
    }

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
    if !config_existed || cli.video.is_some() {
        if let Err(e) = cfg.save_default() {
            log::warn(&format!("сохранение конфига: {e}"));
        }
    }

    let start_visible = !(cli.minimized || cfg.start_minimized);
    let state = Arc::new(Mutex::new(AppState::new(cfg.clone())));
    let (render_tx, render_rx) = std::sync::mpsc::channel::<RenderCommand>();
    let inbox = Arc::new(Mutex::new(UiInbox::default()));
    let ctx_holder: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());

    let shared = Arc::new(ShellShared {
        state: state.clone(),
        inbox: inbox.clone(),
        render_tx: render_tx.clone(),
        ctx: ctx_holder.clone(),
        hwnd: OnceLock::new(),
    });

    // Поток рендера обоев (D3D11 + Media Foundation + WorkerW).
    let repaint_ctx = ctx_holder.clone();
    let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Some(ctx) = repaint_ctx.get() {
            ctx.request_repaint();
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

    // Окно настроек eframe/egui.
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_DISPLAY_NAME)
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(true)
        .with_taskbar(true)
        .with_inner_size(cfg.window_size.unwrap_or([1040.0, 700.0]))
        .with_min_inner_size([900.0, 600.0])
        .with_visible(start_visible);
    if let Some(ic) = icon::window_icon() {
        viewport = viewport.with_icon(Arc::new(ic));
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    let done = Arc::new(Mutex::new(false));
    let shared_app = shared.clone();
    let holder_app = ctx_holder.clone();
    let done_app = done.clone();
    let res = eframe::run_native(
        APP_DISPLAY_NAME,
        options,
        Box::new(move |cc| {
            let app = ui::SettingsApp::new(cc, shared_app, holder_app, start_visible, done_app);
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = res {
        log::error(&format!("eframe: {e}"));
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
