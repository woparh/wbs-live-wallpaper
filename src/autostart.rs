//! Автозапуск при входе в Windows.
//!
//! Программа работает с обычными правами пользователя (`asInvoker`, без UAC),
//! поэтому автозапуск — запись в `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`:
//! `"<текущий exe>" --minimized`. Ключ пользовательский, права администратора не
//! нужны; при входе в Windows обои запускаются свёрнутыми в трей.

use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "WBS Live Wallpaper";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Команда автозапуска для указанного exe.
pub fn run_command_for(exe: &Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

/// Есть ли запись автозапуска в реестре.
fn registry_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let key = wide(RUN_KEY);
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let name = wide(VALUE_NAME);
        let mut size: u32 = 0;
        let rc = RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut size),
        );
        let _ = RegCloseKey(hkey);
        rc == ERROR_SUCCESS && size > 2
    }
}

fn set_command(cmd: &str) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let key = wide(RUN_KEY);
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW(Run): {rc:?}"));
        }
        let name = wide(VALUE_NAME);
        let data = wide(cmd);
        let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
        let rc = RegSetValueExW(hkey, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if rc != ERROR_SUCCESS {
            return Err(format!("RegSetValueExW(Run): {rc:?}"));
        }
    }
    Ok(())
}

fn delete_run_value() -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let key = wide(RUN_KEY);
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if rc != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW(Run): {rc:?}"));
        }
        let name = wide(VALUE_NAME);
        let rc = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
        let _ = RegCloseKey(hkey);
        // ERROR_FILE_NOT_FOUND (2) — записи и так нет.
        if rc != ERROR_SUCCESS && rc.0 != 2 {
            return Err(format!("RegDeleteValueW(Run): {rc:?}"));
        }
    }
    Ok(())
}

// ───────────────────────── Публичный API ─────────────────────────

/// Включён ли автозапуск (запись `HKCU\...\Run`).
pub fn is_enabled() -> bool {
    registry_enabled()
}

/// Включить автозапуск для текущего exe: запись в `HKCU\...\Run` (`--minimized`).
pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    set_command(&run_command_for(&exe))
}

/// Выключить автозапуск (отсутствие записи — не ошибка).
pub fn disable() -> Result<(), String> {
    delete_run_value()
}

/// Привести автозапуск в соответствие с настройкой.
pub fn sync(enabled: bool) -> Result<(), String> {
    if enabled {
        enable()
    } else {
        disable()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_quotes_path_with_spaces_and_adds_minimized() {
        let cmd = run_command_for(Path::new(
            r"C:\Users\awopa\AppData\Local\Programs\WBS Live Wallpaper.exe",
        ));
        assert_eq!(
            cmd,
            r#""C:\Users\awopa\AppData\Local\Programs\WBS Live Wallpaper.exe" --minimized"#
        );
    }

    #[test]
    fn wide_is_nul_terminated() {
        let w = wide("WBS");
        assert_eq!(w, vec![0x57, 0x42, 0x53, 0]);
    }

    #[test]
    fn is_enabled_does_not_panic() {
        let _ = is_enabled();
    }
}
