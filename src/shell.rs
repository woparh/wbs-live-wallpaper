//! Оболочка: скрытое окно сообщений, иконка в трее, контекстное меню,
//! приём команд от второго экземпляра (`WM_COPYDATA`).

use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::autostart;
use crate::icon;
use crate::render::RenderCommand;
use crate::single::SHELL_WINDOW_CLASS;
use crate::state::{AppState, UiInbox, Wake};

const WM_TRAY: u32 = WM_APP + 1;
/// Перерегистрировать глобальные горячие клавиши (wParam = 1 — включить, 0 — снять).
const WM_HOTKEYS: u32 = WM_APP + 2;
const ID_OPEN: u32 = 1;
const ID_PAUSE: u32 = 2;
const ID_PICK: u32 = 3;
const ID_AUTOSTART: u32 = 4;
const ID_EXIT: u32 = 5;
const ID_NEXT: u32 = 6;
const ID_PREV: u32 = 7;
const ID_FORCE: u32 = 8;
/// Идентификаторы глобальных горячих клавиш (WM_HOTKEY).
const HK_PAUSE: i32 = 1;
const HK_NEXT: i32 = 2;
const HK_PREV: i32 = 3;

pub struct ShellShared {
    pub state: Arc<Mutex<AppState>>,
    pub inbox: Arc<Mutex<UiInbox>>,
    pub render_tx: Sender<RenderCommand>,
    /// Будильник UI (Tauri-событие `state-changed`), заполняется в `setup`.
    pub wake: Arc<OnceLock<Wake>>,
    pub hwnd: OnceLock<isize>,
}

static SHELL: OnceLock<Arc<ShellShared>> = OnceLock::new();

fn notify_ui(shared: &ShellShared) {
    if let Some(wake) = shared.wake.get() {
        wake();
    }
}

fn with_inbox(shared: &ShellShared, f: impl FnOnce(&mut UiInbox)) {
    if let Ok(mut inbox) = shared.inbox.lock() {
        f(&mut inbox);
    }
    // Показ/скрытие окна и выход выполняет watcher в main по этому же inbox.
    notify_ui(shared);
}

/// Найти главное окно приложения в своём процессе (владелец системных диалогов).
/// Скрытое окно оболочки для трея/горячих клавиш носит то же имя, но исключается
/// по классу.
pub fn find_main_window() -> Option<isize> {
    struct Search {
        pid: u32,
        found: Option<isize>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut Search);
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != st.pid {
            return BOOL(1);
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut cls);
        // Окно оболочки (трей, горячие клавиши) — не оно.
        if n > 0 {
            let cls = String::from_utf16_lossy(&cls[..n as usize]);
            if cls == String::from_utf16_lossy(SHELL_WINDOW_CLASS.as_wide()) {
                return BOOL(1);
            }
        }
        let mut title = [0u16; 128];
        let m = GetWindowTextW(hwnd, &mut title);
        if m > 0
            && String::from_utf16_lossy(&title[..m as usize]) == crate::config::APP_DISPLAY_NAME
        {
            st.found = Some(hwnd.0 as isize);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut st = Search {
        pid: std::process::id(),
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut st as *mut _ as isize));
    }
    st.found
}

/// Запустить поток оболочки (трей). Должен вызываться один раз.
pub fn spawn(shared: Arc<ShellShared>) -> std::io::Result<std::thread::JoinHandle<()>> {
    let _ = SHELL.set(shared.clone());
    std::thread::Builder::new()
        .name("wbs-shell".into())
        .spawn(move || {
            if let Err(e) = shell_thread(&shared) {
                crate::log::error(&format!("shell: {e}"));
            }
        })
}

/// Зарегистрировать или снять глобальные горячие клавиши у окна оболочки.
/// Возвращает (Ctrl+Alt+P, Ctrl+Alt+N, Ctrl+Alt+B).
unsafe fn sync_hotkeys(hwnd: HWND, enabled: bool) -> (bool, bool, bool) {
    if enabled {
        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        let ok_pause = RegisterHotKey(Some(hwnd), HK_PAUSE, mods, b'P' as u32).is_ok();
        let ok_next = RegisterHotKey(Some(hwnd), HK_NEXT, mods, b'N' as u32).is_ok();
        let ok_prev = RegisterHotKey(Some(hwnd), HK_PREV, mods, b'B' as u32).is_ok();
        (ok_pause, ok_next, ok_prev)
    } else {
        // Выключенные клавиши не должны оставаться перехваченными системой.
        let _ = UnregisterHotKey(Some(hwnd), HK_PAUSE);
        let _ = UnregisterHotKey(Some(hwnd), HK_NEXT);
        let _ = UnregisterHotKey(Some(hwnd), HK_PREV);
        (false, false, false)
    }
}

/// Применить настройку «Горячие клавиши» на лету (из окна настроек).
pub fn apply_hotkeys(enabled: bool) {
    let Some(shared) = SHELL.get() else { return };
    let Some(h) = shared.hwnd.get() else { return };
    unsafe {
        let _ = PostMessageW(
            Some(HWND(*h as *mut c_void)),
            WM_HOTKEYS,
            WPARAM(enabled as usize),
            LPARAM(0),
        );
    }
}

/// Попросить оболочку завершиться (окно сообщений закроется, трей исчезнет).
pub fn shutdown(shared: &ShellShared) {
    if let Some(h) = shared.hwnd.get() {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(*h as *mut c_void)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

unsafe extern "system" fn shell_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            if let Some(shared) = SHELL.get() {
                let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
                if cds.dwData == 1 && !cds.lpData.is_null() && cds.cbData >= 2 {
                    let len = cds.cbData as usize / 2;
                    let slice =
                        unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, len) };
                    let text = String::from_utf16_lossy(slice)
                        .trim_end_matches('\0')
                        .to_string();
                    handle_remote(shared, &text);
                }
            }
            LRESULT(0)
        }
        WM_TRAY => {
            if let Some(shared) = SHELL.get() {
                let event = (lp.0 & 0xFFFF) as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => with_inbox(shared, |i| i.show = true),
                    WM_RBUTTONUP => {
                        let id = show_menu(shared, hwnd);
                        if id != 0 {
                            handle_menu(shared, id);
                        }
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_HOTKEYS => {
            let enabled = wp.0 != 0;
            let (ok_pause, ok_next, ok_prev) = sync_hotkeys(hwnd, enabled);
            if enabled {
                crate::log::info(&format!(
                    "горячие клавиши: Ctrl+Alt+P={ok_pause}, Ctrl+Alt+N={ok_next}, Ctrl+Alt+B={ok_prev}"
                ));
            } else {
                crate::log::info("горячие клавиши сняты (выключены в настройках)");
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if let Some(shared) = SHELL.get() {
                // На случай гонки с переключением настройки: при выключенных
                // клавишах WM_HOTKEY не должен ничего делать.
                let enabled = shared
                    .state
                    .lock()
                    .map(|s| s.config.hotkeys)
                    .unwrap_or(true);
                if enabled {
                    match wp.0 as i32 {
                        HK_PAUSE => toggle_pause(shared),
                        HK_NEXT => next_media(shared),
                        HK_PREV => prev_media(shared),
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn handle_remote(shared: &Arc<ShellShared>, cmd: &str) {
    crate::log::info(&format!("команда от второго экземпляра: {cmd}"));
    if cmd == "open" {
        with_inbox(shared, |i| i.show = true);
    } else if cmd == "exit" {
        with_inbox(shared, |i| i.exit = true);
    } else if let Some(path) = cmd.strip_prefix("video:") {
        with_inbox(shared, |i| {
            i.set_video = Some(PathBuf::from(path));
            i.show = true;
        });
    } else if let Some(path) = cmd.strip_prefix("video-silent:") {
        with_inbox(shared, |i| i.set_video = Some(PathBuf::from(path)));
    } else if cmd == "next" {
        let _ = shared.render_tx.send(RenderCommand::Next);
        crate::log::info("следующие обои (второй экземпляр)");
        notify_ui(shared);
    } else if cmd == "previous" {
        let _ = shared.render_tx.send(RenderCommand::Previous);
        crate::log::info("предыдущие обои (второй экземпляр)");
        notify_ui(shared);
    } else if cmd == "force" {
        force_apply(shared);
        crate::log::info("принудительное применение обоев (второй экземпляр)");
    } else if let Some(id) = cmd.strip_prefix("playlist:") {
        let id = id.trim();
        if !id.is_empty() {
            let _ = shared
                .render_tx
                .send(RenderCommand::SetPlaylist(Some(id.to_string())));
            crate::log::info(&format!("запуск плейлиста {id} (второй экземпляр)"));
            notify_ui(shared);
        }
    }
}

fn shell_thread(shared: &Arc<ShellShared>) -> Result<(), String> {
    unsafe {
        let module = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let instance = HINSTANCE(module.0);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(shell_proc),
            hInstance: instance,
            lpszClassName: SHELL_WINDOW_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            SHELL_WINDOW_CLASS,
            w!("WBS Live Wallpaper"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .map_err(|e| format!("CreateWindowExW(shell): {e}"))?;
        let _ = shared.hwnd.set(hwnd.0 as isize);

        let hicon = icon::tray_icon()
            .or_else(|| LoadIconW(None, IDI_APPLICATION).ok())
            .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        let tip: Vec<u16> = "WBS Live Wallpaper".encode_utf16().collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            crate::log::warn("Shell_NotifyIconW(NIM_ADD) не сработал");
        }
        crate::log::info("трей создан");

        // Глобальные горячие клавиши: Ctrl+Alt+P — пауза/продолжить,
        // Ctrl+Alt+N — следующие обои (плейлист или библиотека),
        // Ctrl+Alt+B — предыдущие. Выключены в настройках — не регистрируем
        // вовсе, чтобы не занимать комбинации у других приложений.
        let hotkeys_on = shared
            .state
            .lock()
            .map(|s| s.config.hotkeys)
            .unwrap_or(true);
        if hotkeys_on {
            let (ok_pause, ok_next, ok_prev) = sync_hotkeys(hwnd, true);
            crate::log::info(&format!(
                "горячие клавиши: Ctrl+Alt+P={ok_pause}, Ctrl+Alt+N={ok_next}, Ctrl+Alt+B={ok_prev}"
            ));
        } else {
            crate::log::info("горячие клавиши: выключены в настройках");
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        crate::log::info("поток оболочки остановлен");
        Ok(())
    }
}

fn show_menu(shared: &Arc<ShellShared>, hwnd: HWND) -> u32 {
    let (paused, autostart) = shared
        .state
        .lock()
        .map(|s| (s.manual_pause, s.config.autostart))
        .unwrap_or((false, false));
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_OPEN as usize,
            w!("Открыть WBS Live Wallpaper"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING | if paused { MF_CHECKED } else { MF_UNCHECKED },
            ID_PAUSE as usize,
            if paused {
                w!("Продолжить обои")
            } else {
                w!("Пауза")
            },
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_PREV as usize,
            w!("Предыдущие обои\tCtrl+Alt+B"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_NEXT as usize,
            w!("Следующие обои\tCtrl+Alt+N"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_FORCE as usize,
            w!("Применить принудительно"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            ID_PICK as usize,
            w!("Добавить видео или фото…"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED },
            ID_AUTOSTART as usize,
            w!("Автозапуск при входе"),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, ID_EXIT as usize, w!("Выход"));
        let mut pt = windows::Win32::Foundation::POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let res = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        res.0 as u32
    }
}

fn handle_menu(shared: &Arc<ShellShared>, id: u32) {
    match id {
        ID_OPEN => with_inbox(shared, |i| i.show = true),
        ID_PICK => with_inbox(shared, |i| {
            i.show = true;
            i.pick_video = true;
        }),
        ID_PAUSE => toggle_pause(shared),
        ID_NEXT => next_media(shared),
        ID_PREV => prev_media(shared),
        ID_FORCE => force_apply(shared),
        ID_AUTOSTART => toggle_autostart(shared),
        ID_EXIT => with_inbox(shared, |i| i.exit = true),
        _ => {}
    }
}

/// Пауза/продолжить обои (трей, горячая клавиша Ctrl+Alt+P).
pub fn toggle_pause(shared: &Arc<ShellShared>) {
    let new_pause = !shared.state.lock().map(|s| s.manual_pause).unwrap_or(false);
    if let Ok(mut s) = shared.state.lock() {
        s.manual_pause = new_pause;
        if s.info.is_some() {
            s.status = if new_pause || s.overlay_pause {
                crate::state::EngineStatus::Paused
            } else {
                crate::state::EngineStatus::Playing
            };
        }
    }
    let _ = shared
        .render_tx
        .send(RenderCommand::SetManualPause(new_pause));
    notify_ui(shared);
}

/// Следующие обои (трей, горячая клавиша Ctrl+Alt+N).
pub fn next_media(shared: &Arc<ShellShared>) {
    let _ = shared.render_tx.send(RenderCommand::Next);
    crate::log::info("следующие обои (трей/горячая клавиша)");
    notify_ui(shared);
}

/// Предыдущие обои (трей, горячая клавиша Ctrl+Alt+B).
pub fn prev_media(shared: &Arc<ShellShared>) {
    let _ = shared.render_tx.send(RenderCommand::Previous);
    crate::log::info("предыдущие обои (трей/горячая клавиша)");
    notify_ui(shared);
}

/// Принудительно перепривязать обои к текущему рабочему столу и показать их
/// (пункт трея, кнопка в настройках, аргумент `--force`, второй экземпляр).
pub fn force_apply(shared: &Arc<ShellShared>) {
    let _ = shared.render_tx.send(RenderCommand::ForceApply);
    crate::log::info("принудительное применение обоев (запрошено)");
    notify_ui(shared);
}

/// Переключить автозапуск (реестр + конфиг).
pub fn toggle_autostart(shared: &ShellShared) {
    let new_val = !shared
        .state
        .lock()
        .map(|s| s.config.autostart)
        .unwrap_or(false);
    set_autostart(shared, new_val);
}

/// Установить автозапуск (реестр + конфиг + лог).
pub fn set_autostart(shared: &ShellShared, enabled: bool) {
    match autostart::sync(enabled) {
        Ok(()) => {
            if let Ok(mut s) = shared.state.lock() {
                s.config.autostart = enabled;
                if let Err(e) = s.config.save_default() {
                    crate::log::error(&format!("config save: {e}"));
                }
            }
            crate::log::info(&format!("autostart={enabled}"));
        }
        Err(e) => {
            crate::log::error(&format!("autostart: {e}"));
            if let Ok(mut s) = shared.state.lock() {
                s.error = Some(format!("Автозапуск: {e}"));
            }
        }
    }
    notify_ui(shared);
}
