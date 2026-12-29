//! Окно-хост обоев: встраивание в `WorkerW` за иконки рабочего стола,
//! размер основного монитора, переподхват после перезапуска оболочки и
//! определение полноэкранного окна на переднем плане.
//!
//! RustyFiles 1.3.5 (замена оболочки, `rf-wallhost`) держит собственный
//! `Progman` (с `SHELLDLL_DefView`/`SysListView32`) и по `0x052C` создаёт
//! дочерний `WorkerW`. Пока в нём нет видимого окна живых обоев, оболочка
//! рисует рабочий стол своим непрозрачным DesktopCover (обои Windows +
//! иконки). Как только потомком `WorkerW` становится наш хост на весь экран
//! (≥ половины монитора), RustyFiles сам делает DesktopCover прозрачным
//! (see-through для живых обоев) — при включённой настройке
//! `desktop_live_wallpaper` («Работать с живыми обоями»). Поэтому основной
//! путь — классическое встраивание в `WorkerW`; плавающий режим верхнего
//! уровня под окном иконок остался запасным для оболочек без `Progman`.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const HOST_CLASS: PCWSTR = w!("WBSLiveWallpaperRenderHost");

/// WM_WTSSESSION_CHANGE и коды WTS: блокировка/разблокировка сеанса Windows.
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;

/// Сеанс Windows заблокирован (Win+L, экран блокировки) — по уведомлениям WTS.
static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);

/// Заблокирован ли текущий сеанс Windows.
pub fn session_locked() -> bool {
    SESSION_LOCKED.load(Ordering::Relaxed)
}

/// Работает ли ПК от батареи (ноутбук без питания от сети). На стационарных
/// ПК с источником питания всегда `false`.
pub fn on_battery() -> bool {
    unsafe {
        let mut st = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        if windows::Win32::System::Power::GetSystemPowerStatus(&mut st).is_err() {
            return false;
        }
        // ACLineStatus: 0 — от батареи, 1 — от сети, 255 — неизвестно.
        st.ACLineStatus == 0
    }
}

/// Запущен ли удалённый сеанс (RDP).
pub fn remote_session() -> bool {
    unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
}

/// Выкачать очередь сообщений потока, которому принадлежит окно обоев.
///
/// Поток рендера владеет окном-хостом, но занят своим циклом, поэтому без явного
/// насоса сообщений окно считается «не отвечающим» (`IsHungAppWindow`): любой
/// внешний `SendMessage` (оболочка, DWM, диспетчер задач, утилиты) блокирует
/// поток рендера на секунды — видео дёргается, а DWM может пометить окно
/// призрачным, и на месте обоев остаётся чёрный экран. Поэтому сообщения
/// разбираются на каждом шаге ожидания в цикле рендера.
pub fn pump_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Ждать до `deadline`, сразу обрабатывая сообщения окна. Вместо `sleep` на весь
/// интервал кадра — `MsgWaitForMultipleObjects`: просыпаемся и на новое сообщение,
/// и по таймеру.
pub fn wait_until(deadline: Instant) {
    loop {
        pump_messages();
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let left_ms = (deadline - now).as_millis().min(50) as u32;
        unsafe {
            let _ = MsgWaitForMultipleObjects(None, false, left_ms.max(1), QS_ALLINPUT);
        }
    }
}

/// Короткая пауза с обработкой сообщений окна.
pub fn wait_ms(ms: u64) {
    wait_until(Instant::now() + std::time::Duration::from_millis(ms));
}

/// RustyFiles 1.3.5 отдаёт рабочий стол живым обоям (делает свой DesktopCover
/// прозрачным), только когда включена его настройка `desktop_live_wallpaper`
/// («Работать с живыми обоями»). Наша программа сама включает её в
/// `%APPDATA%\rustyfiles\settings.toml`, если RustyFiles установлен, а
/// настройка выключена: пользователю не нужно ничего переключать вручную.
/// RustyFiles перечитывает `settings.toml` на лету (без перезапуска оболочки)
/// и создаёт `Progman`/`WorkerW`; наш хост, стоявший в плавающем режиме под
/// окном иконок, при следующей проверке переезжает в `WorkerW`
/// (`ensure_attached`), и оболочка становится прозрачной.
pub fn enable_rustyfiles_live_wallpaper() {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return;
    };
    let path = std::path::PathBuf::from(appdata)
        .join("rustyfiles")
        .join("settings.toml");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    // Активная часть настроек — до журнала недавних изменений `settings_recent`:
    // там `desktop_live_wallpaper = true` может лежать как старая запись.
    let head_end = text.find("settings_recent").unwrap_or(text.len());
    let (head, tail) = text.split_at(head_end);
    let needle = "desktop_live_wallpaper = false";
    if !head.lines().any(|l| l.trim_start().starts_with(needle)) {
        return;
    }
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    for line in head.split_inclusive('\n') {
        if line.trim_start().starts_with(needle) {
            out.push_str(&line.replacen(needle, "desktop_live_wallpaper = true", 1));
            changed = true;
        } else {
            out.push_str(line);
        }
    }
    out.push_str(tail);
    if changed && std::fs::write(&path, out).is_ok() {
        crate::log::info(
            "RustyFiles: включена поддержка живых обоев (desktop_live_wallpaper = true)",
        );
    }
}

fn class_name_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn find_worker_after_defview() -> Option<HWND> {
    struct Search {
        found: Option<HWND>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam.0 as *mut Search);
        if class_name_of(hwnd) == "WorkerW" {
            // Классическая схема: WorkerW с SHELLDLL_DefView (иконками),
            // а фоном служит следующий за ним WorkerW.
            if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
                if let Ok(next) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), PCWSTR::null()) {
                    state.found = Some(next);
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }
    let mut state = Search { found: None };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut state as *mut _ as isize));
    }
    state.found
}

/// PID процесса оболочки (владельца `Shell_TrayWnd`). Панель задач может быть
/// скрыта Dock-ом, но окно `Shell_TrayWnd` у оболочки существует.
fn shell_process_id() -> Option<u32> {
    unsafe {
        let tray = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok()?;
        let mut pid = 0u32;
        GetWindowThreadProcessId(tray, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Видимый `Progman` процесса оболочки. `FindWindowW("Progman")` не подходит:
/// рядом может быть скрытый `Progman` ShellAppRuntime, а у RustyFiles 1.3.5
/// wallhost создаёт свой видимый `Progman` (pid оболочки) с `SHELLDLL_DefView`,
/// `SysListView32` и `WorkerW`-потомком. Чужой/скрытый `Progman` не трогаем.
fn find_shell_progman() -> Option<HWND> {
    struct Search {
        shell_pid: Option<u32>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut Search);
        if class_name_of(hwnd) != "Progman" || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if let Some(shell) = st.shell_pid {
            if pid != shell {
                return BOOL(1);
            }
        }
        st.found = Some(hwnd);
        BOOL(0)
    }
    let mut st = Search {
        shell_pid: shell_process_id(),
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut st as *mut _ as isize));
    }
    st.found
}

/// Дочерний `WorkerW` внутри `Progman` — схема Windows 11 24H2+ и RustyFiles
/// 1.3.5 (`rf-wallhost`): создаётся по `0x052C`, в него встраиваются живые
/// обои, и оболочка делает свой DesktopCover прозрачным (see-through).
fn find_child_worker_w(progman: HWND) -> Option<HWND> {
    unsafe {
        let w = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()).ok()?;
        (!w.0.is_null()).then_some(w)
    }
}

/// Найти WorkerW, в который нужно встроить окно обоев. `None`, если у
/// оболочки нет видимого `Progman` (тогда сработает плавающий режим под
/// окном иконок).
pub fn find_worker_w() -> Option<HWND> {
    unsafe {
        let progman = find_shell_progman()?;
        // Просим оболочку создать WorkerW (WM_SPAWN_WORKER, 0x052C). На разных
        // сборках Windows и оболочках работают разные параметры — пробуем оба.
        // Для RustyFiles 1.3.5 это штатный сигнал wallhost: он создаёт
        // WorkerW-потомка и затем видит в нём окно живых обоев.
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1500,
            None,
        );
        if let Some(w) = find_child_worker_w(progman) {
            return Some(w);
        }
        if let Some(w) = find_worker_after_defview() {
            return Some(w);
        }
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            1500,
            None,
        );
        if let Some(w) = find_child_worker_w(progman) {
            return Some(w);
        }
        if let Some(w) = find_worker_after_defview() {
            return Some(w);
        }
        // Классический Progman со SHELLDLL_DefView, но без отдельного WorkerW:
        // фоном служит сам Progman.
        if FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
            return Some(progman);
        }
        None
    }
}

fn primary_monitor_size() -> (u32, u32) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let w = (mi.rcMonitor.right - mi.rcMonitor.left).max(1) as u32;
            let h = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1) as u32;
            (w, h)
        } else {
            (1920, 1080)
        }
    }
}

/// `WS_EX_NOREDIRECTIONBITMAP`: у окна нет поверхности перенаправления DWM.
/// Дочерние окна внутри такого окна (и его потомков) на экран не выводятся.
const WS_EX_NOREDIRECTIONBITMAP_BIT: u32 = 0x0020_0000;

/// Окно верхнего уровня (без родителя). `GetParent` в windows-rs возвращает
/// `Err` для NULL, поэтому отсутствие родителя — это `Err` или `Ok(NULL)`.
fn is_top_level(hwnd: HWND) -> bool {
    match unsafe { GetParent(hwnd) } {
        Ok(p) => p.0.is_null(),
        Err(_) => true,
    }
}

/// Блокирует ли расширенный стиль окна вывод его дочерних окон на экран.
fn ex_style_blocks_children(ex_style: isize) -> bool {
    (ex_style as u32) & WS_EX_NOREDIRECTIONBITMAP_BIT != 0
}

/// Слой рабочего стола оболочки без `Progman`/`WorkerW`: видимое полноэкранное
/// окно процесса оболочки с `WS_EX_NOREDIRECTIONBITMAP` (RustyFiles: окно
/// `GPUI::Window` 1920×1079 с иконками поверх прозрачного фона). Нужен, когда
/// классического `Progman`/`WorkerW` у оболочки нет вовсе.
fn find_shell_overlay() -> Option<HWND> {
    struct Search {
        shell_pid: u32,
        my_pid: u32,
        min_w: i32,
        min_h: i32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let st = &mut *(lparam.0 as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != st.shell_pid || pid == st.my_pid {
            return BOOL(1);
        }
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        if !ex_style_blocks_children(GetWindowLongPtrW(hwnd, GWL_EXSTYLE)) {
            return BOOL(1);
        }
        let cls = class_name_of(hwnd);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return BOOL(1);
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return BOOL(1);
        }
        if r.right - r.left < st.min_w || r.bottom - r.top < st.min_h {
            return BOOL(1);
        }
        // EnumWindows идёт сверху вниз: запоминаем последний (самый нижний)
        // полноэкранный NRB-слой оболочки — под ним уже только рабочий стол.
        st.found = Some(hwnd);
        BOOL(1)
    }
    let shell_pid = shell_process_id()?;
    if shell_pid == std::process::id() {
        return None;
    }
    let (sw, sh) = primary_monitor_size();
    let mut st = Search {
        shell_pid,
        my_pid: std::process::id(),
        min_w: (sw as f64 * 0.9) as i32,
        min_h: (sh as f64 * 0.9) as i32,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut st as *mut _ as isize));
    }
    st.found
}

/// Окно-хост обоев и его режим привязки к рабочему столу.
pub struct WallpaperHost {
    pub hwnd: HWND,
    workerw: Option<HWND>,
    overlay: Option<HWND>,
    pub width: u32,
    pub height: u32,
    visible: bool,
}

impl WallpaperHost {
    pub fn create() -> Result<Self, String> {
        let (sw, sh) = primary_monitor_size();
        let module =
            unsafe { GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))? };
        let instance = HINSTANCE(module.0);
        unsafe extern "system" fn host_proc(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
        ) -> LRESULT {
            match msg {
                // Рисует только D3D11: фон кистью не стираем, иначе мелькает чёрным.
                WM_ERASEBKGND => LRESULT(1),
                // Обоями управляет владелец процесса, а не случайный WM_CLOSE.
                WM_CLOSE => LRESULT(0),
                // Блокировка/разблокировка сеанса — для автопаузы.
                WM_WTSSESSION_CHANGE => {
                    match wp.0 {
                        WTS_SESSION_LOCK => SESSION_LOCKED.store(true, Ordering::Relaxed),
                        WTS_SESSION_UNLOCK => SESSION_LOCKED.store(false, Ordering::Relaxed),
                        _ => {}
                    }
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
            }
        }
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(host_proc),
            hInstance: instance,
            hCursor: cursor,
            lpszClassName: HOST_CLASS,
            ..Default::default()
        };
        unsafe {
            // 0 означает либо ошибку, либо что класс уже зарегистрирован — оба случая
            // приемлемы для одного процесса.
            RegisterClassExW(&wc);
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                HOST_CLASS,
                w!("WBS Live Wallpaper"),
                WS_POPUP,
                0,
                0,
                sw as i32,
                sh as i32,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|e| format!("CreateWindowExW: {e}"))?
        };
        // Подписка на смену состояния сеанса (блокировка/разблокировка).
        // Окно создаётся в потоке рендера, у которого есть насос сообщений.
        unsafe {
            let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(
                hwnd,
                windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION,
            );
            SESSION_LOCKED.store(false, Ordering::Relaxed);
        }
        let mut host = Self {
            hwnd,
            workerw: None,
            overlay: None,
            width: sw,
            height: sh,
            visible: false,
        };
        host.attach();
        Ok(host)
    }

    pub fn workerw_handle(&self) -> Option<HWND> {
        self.workerw
    }

    /// Окно рабочего стола оболочки, под которым стоит хост (плавающий режим).
    pub fn overlay_handle(&self) -> Option<HWND> {
        self.overlay
    }

    /// Привязано ли окно к рабочему столу (классический `WorkerW` или
    /// плавающий режим под окном иконок).
    pub fn is_attached(&self) -> bool {
        self.workerw.is_some() || self.overlay.is_some()
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Показать окно обоев (если оно уже привязано к рабочему столу).
    pub fn show(&mut self) {
        self.visible = true;
        if !self.is_attached() {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNA);
        }
        if let Some(overlay) = self.overlay {
            self.place_under_overlay(overlay);
        }
    }

    /// Скрыть окно обоев: на рабочем столе остаются обычные обои.
    pub fn hide(&mut self) {
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Поставить окно верхнего уровня в Z-порядке сразу под окном рабочего стола
    /// (между ними допустимы только невидимые окна вроде IME).
    fn place_under_overlay(&self, overlay: HWND) {
        unsafe {
            let mut below = GetWindow(overlay, GW_HWNDNEXT).unwrap_or_default();
            for _ in 0..256 {
                if below.0.is_null() {
                    break;
                }
                if below == self.hwnd {
                    return; // уже стоим сразу под слоем иконок
                }
                if IsWindowVisible(below).as_bool() {
                    break; // между нами видимое окно — переставляем
                }
                below = GetWindow(below, GW_HWNDNEXT).unwrap_or_default();
            }
            let mut flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            if self.visible {
                flags |= SWP_SHOWWINDOW;
            }
            let _ = SetWindowPos(self.hwnd, Some(overlay), 0, 0, 0, 0, flags);
        }
    }

    /// Плавающий режим: окно верхнего уровня под прозрачным окном рабочего стола
    /// оболочки (RustyFiles и подобные). Возвращает `false`, если окно не удалось
    /// отцепить от `WorkerW` или поставить под слой иконок.
    fn attach_floating(&mut self, overlay: HWND) -> bool {
        unsafe {
            // Сначала отцепляем стиль дочернего окна, затем родителя — так
            // делает и Windows при смене типа окна; обратный порядок может
            // оставить окно в неконсистентном состоянии.
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            let new_style =
                (style & !(WS_CHILD.0 as usize as isize)) | (WS_POPUP.0 as usize as isize);
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, new_style);
            let _ = SetParent(self.hwnd, None);
            if !is_top_level(self.hwnd) {
                crate::log::warn("attach_floating: окно не top-level после SetParent(NULL)");
                return false;
            }
            let mut flags = SWP_NOACTIVATE | SWP_FRAMECHANGED;
            if self.visible {
                flags |= SWP_SHOWWINDOW;
            }
            let res = SetWindowPos(
                self.hwnd,
                Some(overlay),
                0,
                0,
                self.width as i32,
                self.height as i32,
                flags,
            );
            if let Err(e) = &res {
                crate::log::warn(&format!("attach_floating: SetWindowPos: {e}"));
            }
            let ok = res.is_ok();
            if ok {
                self.workerw = None;
                self.overlay = Some(overlay);
            }
            ok
        }
    }

    /// Встроить окно в `WorkerW` (дочерним окном). Так делают все обои:
    /// RustyFiles 1.3.5 (`rf-wallhost`) ищет видимого потомка `WorkerW`/`Progman`
    /// площадью не меньше половины монитора и только тогда делает свой
    /// DesktopCover прозрачным (see-through для живых обоев).
    fn attach_worker(&mut self, worker: HWND) -> bool {
        unsafe {
            if SetParent(self.hwnd, Some(worker)).is_err() {
                return false;
            }
            let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            let new_style =
                (style & !(WS_POPUP.0 as usize as isize)) | (WS_CHILD.0 as usize as isize);
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, new_style);
            let mut flags = SWP_NOACTIVATE | SWP_FRAMECHANGED;
            if self.visible {
                flags |= SWP_SHOWWINDOW;
            }
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                self.width as i32,
                self.height as i32,
                flags,
            );
            if self.visible {
                let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            }
            true
        }
    }

    /// Привязать окно к рабочему столу: встроиться в `WorkerW` оболочки
    /// (Explorer или RustyFiles 1.3.5 wallhost); если `Progman`/`WorkerW` нет —
    /// плавающий режим верхнего уровня под окном иконок оболочки.
    /// Возвращает `false`, если подходящего слоя рабочего стола нет.
    pub fn attach(&mut self) -> bool {
        if let Some(worker) = find_worker_w() {
            if self.attach_worker(worker) {
                self.workerw = Some(worker);
                self.overlay = None;
                return true;
            }
        }
        // Классической схемы нет (оболочка без Progman/WorkerW): ищем
        // прозрачный NRB-слой рабочего стола оболочки напрямую.
        if let Some(overlay) = find_shell_overlay() {
            self.workerw = None;
            self.overlay = None;
            return self.attach_floating(overlay);
        }
        self.workerw = None;
        self.overlay = None;
        false
    }

    /// Проверить, что привязка жива; при необходимости переподхватить.
    pub fn ensure_attached(&mut self) -> bool {
        if let Some(overlay) = self.overlay {
            let still = unsafe {
                IsWindow(Some(overlay)).as_bool()
                    && IsWindowVisible(overlay).as_bool()
                    && !IsIconic(overlay).as_bool()
                    && is_top_level(self.hwnd)
            };
            if still {
                // Оболочка могла включить поддержку живых обоев уже после нашего
                // старта: настройку `desktop_live_wallpaper` выставляет наша
                // программа, а RustyFiles перечитывает `settings.toml` на лету и
                // создаёт `Progman`/`WorkerW`. Переезжаем в `WorkerW`, чтобы
                // оболочка сделала свой DesktopCover прозрачным.
                if let Some(worker) = find_worker_w() {
                    if self.attach_worker(worker) {
                        self.workerw = Some(worker);
                        self.overlay = None;
                        crate::log::info(&format!(
                            "рабочий стол: переезд из overlay={overlay:?} в WorkerW={worker:?}"
                        ));
                        return true;
                    }
                }
                self.place_under_overlay(overlay);
                return true;
            }
            self.overlay = None;
            self.workerw = None;
            return self.attach();
        }
        let still = match self.workerw {
            Some(w) => unsafe {
                IsWindow(Some(w)).as_bool()
                    && IsWindowVisible(w).as_bool()
                    && GetParent(self.hwnd).ok() == Some(w)
            },
            None => false,
        };
        if still {
            true
        } else {
            self.attach()
        }
    }

    /// Принудительно перепривязать окно к рабочему столу и показать его (даже
    /// если привязка не менялась). Возвращает `false`, если подходящего слоя
    /// рабочего стола нет.
    pub fn force_attach(&mut self) -> bool {
        self.workerw = None;
        self.overlay = None;
        let ok = self.attach();
        if ok {
            self.visible = true;
            if let Some(overlay) = self.overlay {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(overlay),
                        0,
                        0,
                        self.width as i32,
                        self.height as i32,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(self.hwnd, SW_SHOWNA);
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        Some(HWND_BOTTOM),
                        0,
                        0,
                        self.width as i32,
                        self.height as i32,
                        SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                    );
                    let _ = ShowWindow(self.hwnd, SW_SHOWNA);
                }
            }
        }
        ok
    }

    /// При смене разрешения основного монитора вернуть новый размер и обновить окно.
    pub fn sync_monitor_size(&mut self) -> Option<(u32, u32)> {
        let (w, h) = primary_monitor_size();
        if w == self.width && h == self.height {
            return None;
        }
        self.width = w;
        self.height = h;
        if self.is_attached() && self.visible {
            unsafe {
                let after = self.overlay.unwrap_or(HWND_BOTTOM);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(after),
                    0,
                    0,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        Some((w, h))
    }
}

/// Если на переднем плане полноэкранное приложение (не оболочка и не наши обои),
/// вернуть его окно. Используется для автоматической паузы. `overlay` — окно
/// рабочего стола оболочки в плавающем режиме (само по себе оно не приложение).
pub fn foreground_fullscreen(host: HWND, overlay: Option<HWND>) -> Option<HWND> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == host || overlay == Some(fg) {
            return None;
        }
        let class = class_name_of(fg);
        if matches!(
            class.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | "ApplicationManager_DesktopShellWindow"
                | "MultitaskingViewFrame"
                | "ForegroundStaging"
        ) {
            return None;
        }
        if !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return None;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return None;
        }
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        if is_fullscreen_rect(IsZoomed(fg).as_bool(), style, wr, mi.rcMonitor) {
            Some(fg)
        } else {
            None
        }
    }
}

/// Настоящий полноэкранный режим: окно без рамки и заголовка, не развёрнутое
/// (maximized), покрывает весь монитор.
///
/// Развёрнутое окно тоже покрывает экран (у Chrome `rect=-8,-8,1928,1032`),
/// но панель задач и рамка на месте — это не fullscreen, и обои не должны
/// вставать на паузу. Окно с заголовком, растянутое вручную, — тоже.
fn is_fullscreen_rect(zoomed: bool, style: u32, wr: RECT, m: RECT) -> bool {
    if zoomed {
        return false;
    }
    if style & (WS_CAPTION.0 | WS_THICKFRAME.0) == (WS_CAPTION.0 | WS_THICKFRAME.0) {
        return false;
    }
    wr.left <= m.left + 2
        && wr.top <= m.top + 2
        && wr.right >= m.right - 2
        && wr.bottom >= m.bottom - 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: r,
            bottom: b,
        }
    }

    #[test]
    fn noredirection_bit_blocks_child_visibility() {
        // Реальный Progman оболочки RustyFiles: WS_EX_NOREDIRECTIONBITMAP стоит,
        // дочерний WorkerW/хост через него на экран не выводится.
        assert!(ex_style_blocks_children(0x0820_0080u32 as isize));
        // Классический Progman/WorkerW explorer.exe — бита нет.
        assert!(!ex_style_blocks_children(0x0800_0080u32 as isize));
        assert!(!ex_style_blocks_children(0));
    }

    #[test]
    fn maximized_window_is_not_fullscreen() {
        // Реальный WBS Browser: развёрнут, rect выходит за монитор на 8 px.
        let m = rect(0, 0, 1920, 1032);
        let wr = rect(-8, -8, 1928, 1032);
        let framed = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_VISIBLE.0;
        assert!(!is_fullscreen_rect(true, framed, wr, m));
        // Даже без стиля: maximized — не полный экран.
        assert!(!is_fullscreen_rect(true, 0, wr, m));
    }

    #[test]
    fn borderless_popup_covering_monitor_is_fullscreen() {
        // Реальный стиль тестовой безрамочной формы 1920x1080: 0x16010000.
        let style = 0x1601_0000u32;
        assert_eq!(style & (WS_CAPTION.0 | WS_THICKFRAME.0), 0);
        assert!(is_fullscreen_rect(
            false,
            style,
            rect(0, 0, 1920, 1080),
            rect(0, 0, 1920, 1080)
        ));
        // Допуск ±2 px на округление.
        assert!(is_fullscreen_rect(
            false,
            style,
            rect(-2, -1, 1922, 1081),
            rect(0, 0, 1920, 1080)
        ));
    }

    #[test]
    fn windowed_and_manually_stretched_framed_are_not_fullscreen() {
        let m = rect(0, 0, 1920, 1080);
        let style = 0x1601_0000u32;
        // Обычное окно.
        assert!(!is_fullscreen_rect(
            false,
            style,
            rect(100, 100, 900, 700),
            m
        ));
        // Растянутое вручную окно с заголовком и рамкой.
        let framed = WS_CAPTION.0 | WS_THICKFRAME.0;
        assert!(!is_fullscreen_rect(
            false,
            framed,
            rect(0, 0, 1920, 1080),
            m
        ));
    }
}
