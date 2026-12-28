//! Автозапуск при входе в Windows: HKCU\Software\Microsoft\Windows\CurrentVersion\Run.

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
pub fn is_enabled() -> bool {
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

/// Включить автозапуск для текущего exe (`"<exe>" --minimized`).
pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    set_command(&run_command_for(&exe))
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

/// Выключить автозапуск (отсутствие записи — не ошибка).
pub fn disable() -> Result<(), String> {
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

/// Привести запись в реестре в соответствие с настройкой.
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
