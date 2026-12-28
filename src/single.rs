//! Один экземпляр приложения и передача команд запущенному экземпляру.

use std::ffi::c_void;
use std::time::Duration;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageW, WM_COPYDATA};

pub const SHELL_WINDOW_CLASS: PCWSTR = w!("WBSLiveWallpaperShell");
pub const MUTEX_NAME: &str = "Local\\WBS-Live-Wallpaper-SingleInstance";

/// Держит именованный мьютекс, пока жив процесс.
pub struct SingleInstance {
    handle: HANDLE,
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

/// `None` означает, что приложение уже запущено в этой сессии.
pub fn acquire() -> Option<SingleInstance> {
    let name: Vec<u16> = MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            None
        } else {
            Some(SingleInstance { handle })
        }
    }
}

/// Отправить команду уже запущенному экземпляру (с ожиданием появления окна).
pub fn send_command(cmd: &str) -> bool {
    for _ in 0..60 {
        match unsafe { FindWindowW(SHELL_WINDOW_CLASS, PCWSTR::null()) } {
            Ok(hwnd) => {
                send_copy_data(hwnd, cmd);
                return true;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(75)),
        }
    }
    false
}

fn send_copy_data(hwnd: HWND, cmd: &str) {
    let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    let cds = COPYDATASTRUCT {
        dwData: 1,
        cbData: (data.len() * 2) as u32,
        lpData: data.as_ptr() as *mut c_void,
    };
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_COPYDATA,
            Some(WPARAM(0)),
            Some(LPARAM(&cds as *const _ as isize)),
        );
    }
}
