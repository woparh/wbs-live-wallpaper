//! Окно-хост обоев: встраивание в `WorkerW` за иконки рабочего стола,
//! размер основного монитора, переподхват после перезапуска Explorer и
//! определение полноэкранного окна на переднем плане.

use std::mem::size_of;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const HOST_CLASS: PCWSTR = w!("WBSLiveWallpaperRenderHost");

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
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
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
        let m = mi.rcMonitor;
        let covers = wr.left <= m.left + 2
            && wr.top <= m.top + 2
            && wr.right >= m.right - 2
            && wr.bottom >= m.bottom - 2;
        if covers {
            Some(fg)
        } else {
            None
        }
    }
}
