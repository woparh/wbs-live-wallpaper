//! Генератор дельта-патча обновления WBS Live Wallpaper (qbsdiff/bsdiff).
//!
//! Использование:
//!   wbs-patch <старый.exe> <новый.exe> <патч.qbsdiff>
//!
//! После генерации патч проверяется: применяется к старому exe через `Bspatch`
//! и сравнивается с новым exe побайтово. Готовый патч загружается в GitHub
//! Release, а в `updates/wallpaper.json` прописываются url/size/sha256 и
//! `minFrom` (версия старого exe). Подробнее — docs/UPDATES.md.

use std::fs;
use std::path::Path;
use std::process::ExitCode;

use sha2::{Digest, Sha256};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("Использование: wbs-patch <старый.exe> <новый.exe> <патч.qbsdiff>");
        return ExitCode::from(2);
    }
    match run(
        Path::new(&args[0]),
        Path::new(&args[1]),
        Path::new(&args[2]),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Ошибка: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(old_path: &Path, new_path: &Path, out_path: &Path) -> Result<(), String> {
    let old = fs::read(old_path).map_err(|e| format!("старый exe {}: {e}", old_path.display()))?;
    let new = fs::read(new_path).map_err(|e| format!("новый exe {}: {e}", new_path.display()))?;
    if old == new {
        return Err("файлы идентичны — патч не нужен".into());
    }

    // Патч пишем в память, затем проверяем применение и только после этого сохраняем.
    let mut patch = Vec::new();
    qbsdiff::Bsdiff::new(&old, &new)
        .compare(&mut patch)
        .map_err(|e| format!("qbsdiff compare: {e}"))?;

    let mut restored = Vec::with_capacity(new.len());
    qbsdiff::Bspatch::new(&patch)
        .map_err(|e| format!("qbsdiff patch header: {e}"))?
        .apply(&old, &mut restored)
        .map_err(|e| format!("qbsdiff apply: {e}"))?;
    if restored != new {
        return Err("проверка патча не прошла: результат не совпал с новым exe".into());
    }

    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("папка {}: {e}", parent.display()))?;
    }
    fs::write(out_path, &patch).map_err(|e| format!("запись {}: {e}", out_path.display()))?;

    let sha_new = hex(&Sha256::digest(&new));
    let sha_patch = hex(&Sha256::digest(&patch));
    println!("патч: {}", out_path.display());
    println!("размер патча: {} байт", patch.len());
    println!("sha256 патча: {sha_patch}");
    println!("sha256 нового exe: {sha_new}");
    println!("проверка применения: OK (восстановленный exe совпал побайтово)");
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
