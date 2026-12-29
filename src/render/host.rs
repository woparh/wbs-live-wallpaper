//! Окно-хост обоев: встраивание в `WorkerW` за иконки рабочего стола,
//! размер основного монитора, переподхват после перезапуска Explorer и
//! определение полноэкранного окна на переднем плане.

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

/// Найти WorkerW, в который нужно встроить окно обоев.
pub fn find_worker_w() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        // Просим Explorer создать WorkerW. На разных сборках Windows работают
        // разные варианты параметров — пробуем оба.
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_NORMAL,
            1500,
            None,
        );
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
        if let Some(w) = find_worker_after_defview() {
            return Some(w);
        }
        // Новые сборки Windows 11 (24H2+/25H2): SHELLDLL_DefView и фоновый
        // WorkerW — дочерние окна Progman, а не отдельные окна верхнего уровня.
        if FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
            if let Ok(inner) = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()) {
                return Some(inner);
            }
            // Если отдельного WorkerW внутри Progman нет — фоном служит сам Progman.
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

/// Окно-хост обоев и его текущий родитель WorkerW.
pub struct WallpaperHost {
    pub hwnd: HWND,
    workerw: Option<HWND>,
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

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Показать окно обоев (только если оно уже встроено в WorkerW).
    pub fn show(&mut self) {
        self.visible = true;
        if self.workerw.is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNA);
            }
        }
    }

    /// Скрыть окно обоев: на рабочем столе остаются обычные обои.
    pub fn hide(&mut self) {
        self.visible = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    /// Встроить окно в найденный WorkerW. Возвращает `false`, если WorkerW не найден.
    pub fn attach(&mut self) -> bool {
        let Some(worker) = find_worker_w() else {
            self.workerw = None;
            return false;
        };
        let ok = unsafe {
            if SetParent(self.hwnd, Some(worker)).is_err() {
                false
            } else {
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
        };
        if ok {
            self.workerw = Some(worker);
        }
        ok
    }

    /// Проверить, что окно всё ещё внутри живого WorkerW; при необходимости переподхватить.
    pub fn ensure_attached(&mut self) -> bool {
        let still = match self.workerw {
            Some(w) => unsafe {
                IsWindow(Some(w)).as_bool() && GetParent(self.hwnd).ok() == Some(w)
            },
            None => false,
        };
        if still {
            true
        } else {
            self.attach()
        }
    }

    /// Принудительно перепривязать окно к актуальному WorkerW и показать его
    /// (даже если родитель не менялся). Возвращает `false`, если WorkerW
    /// текущей оболочки не найден.
    pub fn force_attach(&mut self) -> bool {
        self.workerw = None;
        let ok = self.attach();
        if ok {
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
        if self.workerw.is_some() && self.visible {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_BOTTOM),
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
/// вернуть его окно. Используется для автоматической паузы.
pub fn foreground_fullscreen(host: HWND) -> Option<HWND> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == host {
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
