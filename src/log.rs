//! Простой файловый лог: `%LOCALAPPDATA%\WBS Live Wallpaper\wbs-live-wallpaper.log`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn init() {
    let path = crate::config::log_dir().map(|d| d.join("wbs-live-wallpaper.log"));
    let _ = LOG_PATH.set(prepare(path));
}

fn prepare(path: Option<PathBuf>) -> Option<PathBuf> {
    let path = path?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).ok()?;
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 1_000_000 {
            let _ = fs::rename(&path, path.with_extension("log.old"));
        }
    }
    Some(path)
}

fn timestamp() -> String {
    #[cfg(windows)]
    {
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        )
    }
    #[cfg(not(windows))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("{secs}")
    }
}

pub fn line(level: &str, msg: &str) {
    if let Some(Some(path)) = LOG_PATH.get() {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "[{}] {level} {msg}", timestamp());
        }
    }
    #[cfg(debug_assertions)]
    eprintln!("[{level}] {msg}");
}

pub fn info(msg: &str) {
    line("INFO", msg);
}

pub fn warn(msg: &str) {
    line("WARN", msg);
}

pub fn error(msg: &str) {
    line("ERROR", msg);
}

#[allow(dead_code)]
pub fn path() -> Option<&'static Path> {
    LOG_PATH.get().and_then(|p| p.as_deref())
}
