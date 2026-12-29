//! Автообновления WBS Live Wallpaper.
//!
//! Схема та же, что у WBS Kit (см. docs/UPDATES.md):
//!  1. Манифест `updates/wallpaper.json` в ветке `main` GitHub-репозитория.
//!  2. Для точного совпадения версии `patch.minFrom == текущая` скачивается
//!     только бинарный дельта-патч (qbsdiff/bsdiff) одного exe, проверяется
//!     SHA-256, патч применяется к текущему exe → новый exe в папке update.
//!  3. Установка: новый exe запускается с `--apply-update <pid> <target>`,
//!     ждёт выхода старого процесса, подменяет exe и перезапускает программу.
//!     Для остальных версий предлагается установщик.
//!
//! Сеть — только WinHTTP (без сторонних зависимостей), запросы идут в фоновом
//! потоке и только по явной команде/однократной проверке при запуске.

use std::ffi::c_void;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

use crate::config::{APP_DISPLAY_NAME, APP_VERSION};

/// Манифест обновлений в ветке main (GitHub Releases — источник файлов).
pub const MANIFEST_URL: &str =
    "https://raw.githubusercontent.com/woparh/wbs-live-wallpaper/main/updates/wallpaper.json";

/// Предел размера манифеста и патча (защита от переполнения памяти).
const MAX_MANIFEST: usize = 512 * 1024;
const MAX_PATCH: usize = 128 * 1024 * 1024;

/// `WINHTTP_QUERY_FLAG_NUMBER` — вернуть числовой заголовок (u32), а не строку.
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

// ───────────────────────── Манифест ─────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
    /// Версия, с которой патч точно применим (должна совпадать с текущей).
    pub min_from: String,
    /// Формат патча; поддерживается `qbsdiff` (по умолчанию).
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub schema: u32,
    pub app: String,
    pub version: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub patch: Option<Patch>,
    #[serde(default)]
    pub setup: Option<Asset>,
    #[serde(default)]
    pub portable: Option<Asset>,
}

/// Что можно сделать по этому манифесту для текущей версии.
#[derive(Debug, Clone, PartialEq)]
pub enum Availability {
    /// Патч точно от текущей версии — предлагаем дельта-обновление.
    Patch(Patch),
    /// Патч не от этой версии — предлагаем установщик.
    Setup(Asset),
    /// Новая версия есть, но подходящего файла в манифесте нет.
    NoAsset,
}

impl Manifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != 1 {
            return Err(format!("Неизвестная схема манифеста: {}", self.schema));
        }
        if self.app != APP_DISPLAY_NAME {
            return Err(format!("Манифест от другого приложения: {}", self.app));
        }
        if parse_version(&self.version).is_none() {
            return Err(format!("Некорректная версия в манифесте: {}", self.version));
        }
        Ok(())
    }

    /// Применима ли новая версия и каким способом.
    pub fn availability(&self, current: &str) -> Result<Availability, String> {
        self.validate()?;
        if !version_is_newer(&self.version, current) {
            return Err("Установлена актуальная версия".into());
        }
        if let Some(p) = &self.patch {
            let format_ok = p
                .format
                .as_deref()
                .map(|f| f.eq_ignore_ascii_case("qbsdiff"))
                .unwrap_or(true);
            let sha_ok = p.sha256.len() == 64 && p.sha256.chars().all(|c| c.is_ascii_hexdigit());
            if format_ok && sha_ok && p.min_from == current && !p.url.is_empty() {
                return Ok(Availability::Patch(p.clone()));
            }
        }
        if let Some(s) = &self.setup {
            if !s.url.is_empty() {
                return Ok(Availability::Setup(s.clone()));
            }
        }
        Ok(Availability::NoAsset)
    }
}

/// Разобрать «1.2.3» в числа; суффиксы после `-` игнорируются.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut it = core.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next().unwrap_or("0").parse().ok()?;
    let c = it.next().unwrap_or("0").parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

/// `candidate` новее `current`?
pub fn version_is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("Манифест повреждён: {e}"))?;
    m.validate()?;
    Ok(m)
}

// ───────────────────────── HTTP (WinHTTP) ─────────────────────────

#[derive(Debug, PartialEq)]
struct UrlParts {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| "URL без схемы".to_string())?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        other => return Err(format!("Схема не поддерживается: {other}")),
    };
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| format!("Порт: {p}"))?),
        None => (hostport, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err("URL без хоста".into());
    }
    Ok(UrlParts {
        secure,
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

struct WinHandle(*mut c_void);

impl Drop for WinHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

/// GET-запрос: тело по частям передаётся в `handler`; возвращает число байт.
fn http_get(
    url: &str,
    max_bytes: usize,
    handler: &mut dyn FnMut(&[u8]) -> Result<(), String>,
) -> Result<u64, String> {
    let u = parse_url(url)?;
    let host_w: Vec<u16> = u.host.encode_utf16().chain(std::iter::once(0)).collect();
    let path_w: Vec<u16> = u.path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let session = WinHttpOpen(
            w!("WBS Live Wallpaper/1.0"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen: не удалось открыть сессию".into());
        }
        let session = WinHandle(session);
        let _ = WinHttpSetTimeouts(session.0, 4000, 4000, 8000, 12000);
        let conn = WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), u.port, 0);
        if conn.is_null() {
            return Err(format!("WinHttpConnect: {}", u.host));
        }
        let conn = WinHandle(conn);
        let mut flags = WINHTTP_FLAG_REFRESH;
        if u.secure {
            flags |= WINHTTP_FLAG_SECURE;
        }
        let req = WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if req.is_null() {
            return Err("WinHttpOpenRequest: не удалось создать запрос".into());
        }
        let req = WinHandle(req);
        WinHttpSendRequest(req.0, None, None, 0, 0, 0)
            .map_err(|e| format!("WinHttpSendRequest: {e}"))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse: {e}"))?;
        let mut status: u32 = 0;
        let mut slen = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut slen,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("HTTP status: {e}"))?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut total: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read: u32 = 0;
            WinHttpReadData(
                req.0,
                buf.as_mut_ptr() as *mut c_void,
                buf.len() as u32,
                &mut read,
            )
            .map_err(|e| format!("WinHttpReadData: {e}"))?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > max_bytes as u64 {
                return Err(format!("Ответ больше допустимых {max_bytes} байт"));
            }
            handler(&buf[..read as usize])?;
        }
        Ok(total)
    }
}

pub fn http_get_string(url: &str, max_bytes: usize) -> Result<String, String> {
    let mut out = Vec::new();
    http_get(url, max_bytes, &mut |chunk| {
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    String::from_utf8(out).map_err(|_| "Ответ не в UTF-8".to_string())
}

/// Скачать файл и вернуть (размер, sha256 hex). При ошибке файл удаляется.
pub fn download_to_file(
    url: &str,
    dest: &Path,
    max_bytes: usize,
    progress: &mut dyn FnMut(u64),
) -> Result<(u64, String), String> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Папка загрузки: {e}"))?;
    }
    let file = fs::File::create(dest).map_err(|e| format!("Файл загрузки: {e}"))?;
    let mut writer = std::io::BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let res = http_get(url, max_bytes, &mut |chunk| {
        writer
            .write_all(chunk)
            .map_err(|e| format!("Запись: {e}"))?;
        hasher.update(chunk);
        downloaded += chunk.len() as u64;
        progress(downloaded);
        Ok(())
    });
    match res {
        Ok(_) => {
            writer.flush().map_err(|e| format!("Запись: {e}"))?;
            Ok((downloaded, to_hex(&hasher.finalize())))
        }
        Err(e) => {
            drop(writer);
            let _ = fs::remove_file(dest);
            Err(e)
        }
    }
}

#[cfg(test)]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    to_hex(&h.finalize())
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

// ───────────────────────── Патч и установка ─────────────────────────

/// `%LOCALAPPDATA%\WBS Live Wallpaper\update` — патчи и подготовленный exe.
pub fn update_dir() -> Result<PathBuf, String> {
    let base =
        crate::config::log_dir().ok_or_else(|| "Не задана папка LOCALAPPDATA".to_string())?;
    let dir = base.join("update");
    fs::create_dir_all(&dir).map_err(|e| format!("Папка обновлений: {e}"))?;
    Ok(dir)
}

/// Применить bsdiff-патч к текущему exe и сохранить новый exe в папку обновлений.
pub fn stage_patch(
    current_exe: &Path,
    patch_bytes: &[u8],
    version: &str,
) -> Result<PathBuf, String> {
    let old = fs::read(current_exe).map_err(|e| format!("Чтение текущего exe: {e}"))?;
    let parser = qbsdiff::Bspatch::new(patch_bytes).map_err(|e| format!("Патч повреждён: {e}"))?;
    let hint = parser.hint_target_size() as usize;
    if hint == 0 || hint > 256 * 1024 * 1024 {
        return Err("Патч указывает недопустимый размер результата".into());
    }
    let mut new_exe = Vec::with_capacity(hint);
    qbsdiff::Bspatch::new(patch_bytes)
        .map_err(|e| format!("Патч повреждён: {e}"))?
        .apply(&old, &mut new_exe)
        .map_err(|e| format!("Не удалось применить патч: {e}"))?;
    if new_exe.len() < 64 * 1024 || !new_exe.starts_with(b"MZ") {
        return Err("Результат патча не похож на исполняемый файл".into());
    }
    let dir = update_dir()?;
    let staged = dir.join(format!("wbs-live-wallpaper-{version}.exe"));
    fs::write(&staged, &new_exe).map_err(|e| format!("Сохранение нового exe: {e}"))?;
    Ok(staged)
}

/// Запустить скачанный exe как помощник установки: он дождётся выхода текущего
/// процесса, заменит целевой exe и запустит его.
pub fn spawn_apply_helper(
    staged: &Path,
    target_exe: &Path,
    wait_pid: u32,
    show_after: bool,
) -> Result<(), String> {
    let mut cmd = std::process::Command::new(staged);
    cmd.arg("--apply-update")
        .arg(wait_pid.to_string())
        .arg(target_exe);
    if show_after {
        cmd.arg("--show");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP — помощник не зависит от родителя.
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Запуск установки: {e}"))
}

fn wait_for_pid_exit(pid: u32, timeout: Duration) -> Result<(), String> {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };
    unsafe {
        let handle = match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => h,
            // Процесс уже завершился.
            Err(_) => return Ok(()),
        };
        let res = WaitForSingleObject(handle, timeout.as_millis() as u32);
        let _ = CloseHandle(handle);
        if res == WAIT_OBJECT_0 {
            Ok(())
        } else {
            Err("Старый процесс не завершился вовремя".into())
        }
    }
}

/// Помощник `--apply-update <pid> <target_exe> [--show]`: выполняется новым exe.
pub fn run_apply_helper(wait_pid: u32, target_exe: &Path, show: bool) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    crate::log::info(&format!(
        "apply-update: ждём PID {wait_pid}, заменяем {} на {}",
        target_exe.display(),
        me.display()
    ));
    wait_for_pid_exit(wait_pid, Duration::from_secs(45))?;
    // Даём Windows отпустить файл после завершения процесса.
    std::thread::sleep(Duration::from_millis(350));
    let backup = target_exe.with_file_name(format!(
        "{}.old",
        target_exe
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "wbs-live-wallpaper.exe".into())
    ));
    let _ = fs::remove_file(&backup);
    fs::rename(target_exe, &backup).map_err(|e| format!("Переименование старого exe: {e}"))?;
    if let Err(e) = fs::copy(&me, target_exe) {
        // Откат: вернуть прежний exe на место.
        let _ = fs::remove_file(target_exe);
        let _ = fs::rename(&backup, target_exe);
        return Err(format!("Копирование нового exe: {e}"));
    }
    let _ = fs::remove_file(&backup);
    let mut cmd = std::process::Command::new(target_exe);
    if !show {
        cmd.arg("--minimized");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    cmd.spawn()
        .map_err(|e| format!("Запуск новой версии: {e}"))?;
    crate::log::info("apply-update: новая версия установлена и запущена");
    Ok(())
}

// ───────────────────────── Состояние для UI ─────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading { done: u64, total: u64 },
    Ready { version: String, staged: String },
    Installing,
    Error(String),
}

#[derive(Debug, Clone)]
pub struct UpdateState {
    pub phase: UpdatePhase,
    pub manifest: Option<Manifest>,
    pub current_exe: PathBuf,
}

pub type UpdateSlot = Arc<Mutex<UpdateState>>;

pub fn new_slot(current_exe: PathBuf) -> UpdateSlot {
    Arc::new(Mutex::new(UpdateState {
        phase: UpdatePhase::Idle,
        manifest: None,
        current_exe,
    }))
}

pub fn snapshot(slot: &UpdateSlot) -> UpdateState {
    slot.lock().map(|s| s.clone()).unwrap_or(UpdateState {
        phase: UpdatePhase::Error("Состояние обновлений недоступно".into()),
        manifest: None,
        current_exe: PathBuf::new(),
    })
}

fn set_phase(slot: &UpdateSlot, wake: &crate::state::Wake, phase: UpdatePhase) {
    if let Ok(mut s) = slot.lock() {
        s.phase = phase;
    }
    wake();
}

/// Проверить манифест (синхронно). `Ok(None)` — установлена последняя версия.
pub fn check_now(url: &str, current: &str) -> Result<Option<Manifest>, String> {
    let text = http_get_string(url, MAX_MANIFEST)?;
    let m = parse_manifest(&text)?;
    if version_is_newer(&m.version, current) {
        Ok(Some(m))
    } else {
        Ok(None)
    }
}

/// Фоновая проверка обновлений. Повторный вызов во время загрузки игнорируется.
pub fn spawn_check(slot: UpdateSlot, wake: crate::state::Wake) {
    {
        let Ok(mut s) = slot.lock() else { return };
        if !matches!(
            s.phase,
            UpdatePhase::Idle
                | UpdatePhase::UpToDate
                | UpdatePhase::Available
                | UpdatePhase::Error(_)
        ) {
            return;
        }
        s.phase = UpdatePhase::Checking;
        s.manifest = None;
    }
    wake();
    std::thread::Builder::new()
        .name("wbs-update-check".into())
        .spawn(move || {
            match check_now(MANIFEST_URL, APP_VERSION) {
                Ok(Some(m)) => {
                    crate::log::info(&format!("обновление доступно: {}", m.version));
                    if let Ok(mut s) = slot.lock() {
                        s.manifest = Some(m);
                        s.phase = UpdatePhase::Available;
                    }
                }
                Ok(None) => {
                    if let Ok(mut s) = slot.lock() {
                        s.manifest = None;
                        s.phase = UpdatePhase::UpToDate;
                    }
                }
                Err(e) => {
                    crate::log::warn(&format!("проверка обновлений: {e}"));
                    set_phase(&slot, &wake, UpdatePhase::Error(e));
                }
            }
            wake();
        })
        .ok();
}

/// Скачать дельта-патч, проверить SHA-256 и подготовить новый exe.
pub fn spawn_fetch(slot: UpdateSlot, wake: crate::state::Wake) {
    let (manifest, exe) = {
        let Ok(mut s) = slot.lock() else { return };
        if !matches!(s.phase, UpdatePhase::Available) {
            return;
        }
        let Some(m) = s.manifest.clone() else {
            s.phase = UpdatePhase::Error("Нет данных о доступной версии".into());
            return;
        };
        s.phase = UpdatePhase::Downloading {
            done: 0,
            total: m.patch.as_ref().map(|p| p.size).unwrap_or(0),
        };
        (m, s.current_exe.clone())
    };
    wake();
    let slot_for_thread = slot.clone();
    let slot_for_err = slot.clone();
    let wake_for_thread = wake.clone();
    let res = std::thread::Builder::new()
        .name("wbs-update-fetch".into())
        .spawn(move || {
            let progress_wake = wake_for_thread.clone();
            let result = (|| -> Result<PathBuf, String> {
                let patch = match manifest.availability(APP_VERSION) {
                    Ok(Availability::Patch(p)) => p,
                    Ok(_) => return Err("Для этой версии доступен только установщик".into()),
                    Err(e) => return Err(e),
                };
                let dir = update_dir()?;
                let patch_path = dir.join(format!("patch-{}.qbsdiff", manifest.version));
                let total = patch.size;
                let (size, sha) =
                    download_to_file(&patch.url, &patch_path, MAX_PATCH, &mut |done| {
                        if let Ok(mut s) = slot.lock() {
                            s.phase = UpdatePhase::Downloading { done, total };
                        }
                        progress_wake();
                    })?;
                if !patch.sha256.eq_ignore_ascii_case(&sha) {
                    let _ = fs::remove_file(&patch_path);
                    return Err("Контрольная сумма патча не совпала".into());
                }
                if total != 0 && size != total {
                    let _ = fs::remove_file(&patch_path);
                    return Err(format!("Размер патча не совпал: {size} вместо {total}"));
                }
                let bytes = fs::read(&patch_path).map_err(|e| format!("Чтение патча: {e}"))?;
                let staged = stage_patch(&exe, &bytes, &manifest.version)?;
                let _ = fs::remove_file(&patch_path);
                Ok(staged)
            })();
            match result {
                Ok(staged) => {
                    crate::log::info(&format!("обновление подготовлено: {}", staged.display()));
                    if let Ok(mut s) = slot_for_thread.lock() {
                        s.phase = UpdatePhase::Ready {
                            version: manifest.version.clone(),
                            staged: staged.to_string_lossy().into_owned(),
                        };
                    }
                }
                Err(e) => {
                    crate::log::warn(&format!("подготовка обновления: {e}"));
                    set_phase(&slot_for_thread, &wake_for_thread, UpdatePhase::Error(e));
                }
            }
            wake_for_thread();
        });
    if let Err(e) = res {
        if let Ok(mut s) = slot_for_err.lock() {
            s.phase = UpdatePhase::Error(format!("Поток загрузки: {e}"));
        }
    }
}

/// Запустить подготовленный exe-помощник. Возвращает `true`, если приложению
/// нужно завершиться для установки.
pub fn start_install(slot: &UpdateSlot, wake: &crate::state::Wake, show_after: bool) -> bool {
    let Ok(mut s) = slot.lock() else { return false };
    if let UpdatePhase::Ready { staged, .. } = &s.phase {
        let staged = PathBuf::from(staged);
        let res = spawn_apply_helper(&staged, &s.current_exe, std::process::id(), show_after);
        match res {
            Ok(()) => {
                s.phase = UpdatePhase::Installing;
                crate::log::info("запущен помощник установки обновления");
                wake();
                return true;
            }
            Err(e) => {
                s.phase = UpdatePhase::Error(e);
                wake();
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn manifest_json(version: &str, min_from: &str) -> String {
        format!(
            r#"{{
                "schema": 1,
                "app": "WBS Live Wallpaper",
                "version": "{version}",
                "date": "2026-12-29",
                "notes": "Тестовая версия",
                "patch": {{ "url": "https://github.com/woparh/wbs-live-wallpaper/releases/download/v{version}/WBS-Live-Wallpaper-Update-{version}-from-{min_from}.qbsdiff", "size": 1234, "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "minFrom": "{min_from}" }},
                "setup": {{ "url": "https://github.com/woparh/wbs-live-wallpaper/releases/download/v{version}/WBS-Live-Wallpaper-Setup-{version}-x64.exe", "size": 0, "sha256": "" }}
            }}"#
        )
    }

    #[test]
    fn version_parsing_and_compare() {
        assert_eq!(parse_version("1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_version("v1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(parse_version("abc"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(version_is_newer("1.0.1", "1.0.0"));
        assert!(version_is_newer("1.10.0", "1.9.9"));
        assert!(version_is_newer("2.0.0", "1.99.99"));
        assert!(!version_is_newer("1.0.0", "1.0.0"));
        assert!(!version_is_newer("0.9.9", "1.0.0"));
        assert!(!version_is_newer("bad", "1.0.0"));
    }

    #[test]
    fn manifest_parsing_and_availability() {
        let m = parse_manifest(&manifest_json("1.0.1", "1.0.0")).unwrap();
        assert_eq!(m.version, "1.0.1");
        assert_eq!(m.patch.as_ref().unwrap().min_from, "1.0.0");
        assert!(matches!(
            m.availability("1.0.0"),
            Ok(Availability::Patch(_))
        ));
        // Патч от другой версии не применяем: предлагаем установщик.
        let other = manifest_json("1.0.2", "1.0.1");
        let m2 = parse_manifest(&other).unwrap();
        assert_eq!(
            m2.availability("1.0.0"),
            Ok(Availability::Setup(m2.setup.clone().unwrap()))
        );
        // Текущая версия новее манифеста.
        assert!(m.availability("1.0.1").is_err());
    }

    #[test]
    fn manifest_validation_rejects_other_app_and_schema() {
        let bad_app = manifest_json("1.0.1", "1.0.0").replace("WBS Live Wallpaper", "WBS Kit");
        assert!(parse_manifest(&bad_app).is_err());
        let bad_schema = manifest_json("1.0.1", "1.0.0").replace("\"schema\": 1", "\"schema\": 2");
        assert!(parse_manifest(&bad_schema).is_err());
        assert!(parse_manifest("not json").is_err());
    }

    #[test]
    fn patch_roundtrip_with_qbsdiff_and_sha() {
        // Два «бинарника»: общая база и изменённая версия.
        let mut old = vec![0u8; 300_000];
        let mut x: u32 = 0x1234_5678;
        for b in old.iter_mut() {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (x >> 24) as u8;
        }
        let mut new = old.clone();
        new[1000..1400].copy_from_slice(&[0xAB; 400]);
        new.extend_from_slice(b"WBS Live Wallpaper 1.0.1 new payload");
        let mut patch = Vec::new();
        qbsdiff::Bsdiff::new(&old, &new)
            .compare(&mut patch)
            .unwrap();
        // Дельта-патч заметно меньше файла.
        assert!(patch.len() < 20_000, "патч {} байт", patch.len());
        let parser = qbsdiff::Bspatch::new(&patch).unwrap();
        assert_eq!(parser.hint_target_size(), new.len() as u64);
        let mut out = Vec::new();
        qbsdiff::Bspatch::new(&patch)
            .unwrap()
            .apply(&old, &mut out)
            .unwrap();
        assert_eq!(out, new);
        assert_eq!(sha256_hex(&new), sha256_hex(&out));
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn parse_url_parts() {
        assert_eq!(
            parse_url("https://raw.githubusercontent.com/woparh/wbs-live-wallpaper/main/updates/wallpaper.json").unwrap(),
            UrlParts {
                secure: true,
                host: "raw.githubusercontent.com".into(),
                port: 443,
                path: "/woparh/wbs-live-wallpaper/main/updates/wallpaper.json".into()
            }
        );
        assert_eq!(
            parse_url("http://127.0.0.1:8080/a").unwrap(),
            UrlParts {
                secure: false,
                host: "127.0.0.1".into(),
                port: 8080,
                path: "/a".into()
            }
        );
        assert_eq!(parse_url("https://example.com").unwrap().path, "/");
        assert!(parse_url("ftp://example.com").is_err());
        assert!(parse_url("https:///x").is_err());
    }

    /// Локальный HTTP-сервер: один ответ и завершение.
    fn serve_once(body: String) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes());
                let _ = sock.flush();
            }
        });
        (
            format!("http://127.0.0.1:{}/manifest.json", addr.port()),
            handle,
        )
    }

    #[test]
    fn winhttp_fetches_local_manifest_and_detects_update() {
        let body = manifest_json("9.9.9", APP_VERSION);
        let (url, handle) = serve_once(body.clone());
        let got = http_get_string(&url, MAX_MANIFEST).unwrap();
        assert_eq!(got, body);
        handle.join().unwrap();
        let (url2, handle2) = serve_once(manifest_json("9.9.9", APP_VERSION));
        let found = check_now(&url2, APP_VERSION).unwrap().unwrap();
        assert_eq!(found.version, "9.9.9");
        handle2.join().unwrap();
    }

    #[test]
    fn winhttp_download_returns_sha_and_same_version_is_up_to_date() {
        let body = manifest_json("9.9.9", APP_VERSION);
        let (url, handle) = serve_once(body.clone());
        let dir = std::env::temp_dir().join(format!("wbs-lw-upd-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("manifest.json");
        let mut steps = 0;
        let (size, sha) = download_to_file(&url, &dest, MAX_MANIFEST, &mut |_| steps += 1).unwrap();
        handle.join().unwrap();
        assert_eq!(size as usize, body.len());
        assert_eq!(sha, sha256_hex(body.as_bytes()));
        assert!(steps >= 1);
        assert_eq!(fs::read_to_string(&dest).unwrap(), body);
        let _ = fs::remove_dir_all(&dir);

        let (url2, handle2) = serve_once(manifest_json(APP_VERSION, "0.0.1"));
        assert!(check_now(&url2, APP_VERSION).unwrap().is_none());
        handle2.join().unwrap();
    }

    #[test]
    fn http_404_is_reported() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut sock, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf);
                let _ = sock.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let err = http_get_string(
            &format!("http://127.0.0.1:{port}/missing.json"),
            MAX_MANIFEST,
        )
        .unwrap_err();
        handle.join().unwrap();
        assert!(err.contains("404"), "err = {err}");
    }

    #[test]
    fn shipping_manifest_is_valid() {
        fn assert_hex64(s: &str, what: &str) {
            assert!(
                s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "{what}: SHA-256 должен быть 64 hex-символа в нижнем регистре, получено {s:?}"
            );
        }
        let m: Manifest = serde_json::from_str(include_str!("../updates/wallpaper.json"))
            .expect("updates/wallpaper.json должен парситься");
        m.validate().expect("манифест должен проходить проверку");
        assert_eq!(m.version, APP_VERSION);
        // Для текущей версии манифест должен говорить «актуальная версия».
        assert!(m.availability(APP_VERSION).is_err());
        let release = format!(
            "https://github.com/woparh/wbs-live-wallpaper/releases/download/v{APP_VERSION}/"
        );
        let setup = m.setup.as_ref().expect("в манифесте есть установщик");
        assert!(setup.url.starts_with(&release), "{}", setup.url);
        assert!(setup.size > 0);
        assert_hex64(&setup.sha256, "setup");
        let portable = m.portable.as_ref().expect("в манифесте есть portable");
        assert!(portable.url.starts_with(&release), "{}", portable.url);
        assert!(portable.size > 0);
        assert_hex64(&portable.sha256, "portable");
        // С 1.0.1 манифест несёт дельта-патч от предыдущей версии. Не привязываемся
        // к конкретному номеру `minFrom`, чтобы тест не ломался на следующем релизе.
        if let Some(patch) = m.patch.as_ref() {
            assert!(patch.url.starts_with(&release), "{}", patch.url);
            assert!(patch.url.ends_with(".qbsdiff"), "{}", patch.url);
            assert!(patch.size > 0);
            assert_hex64(&patch.sha256, "patch");
            assert_ne!(patch.min_from, APP_VERSION);
            assert!(
                parse_version(&patch.min_from).is_some(),
                "{}",
                patch.min_from
            );
            assert!(matches!(
                m.availability(&patch.min_from)
                    .expect("патч доступен с версии minFrom"),
                Availability::Patch(_)
            ));
        } else {
            assert_eq!(
                APP_VERSION, "1.0.0",
                "начиная с 1.0.1 в манифесте обязан быть дельта-патч"
            );
        }
    }
}
