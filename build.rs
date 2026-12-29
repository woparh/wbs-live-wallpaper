//! Сборка exe для Windows через `tauri-build`: ресурсы, иконка, версия и манифест.
//! Манифест `assets/app.manifest` — `asInvoker` (PerMonitorV2, longPathAware,
//! Common-Controls v6): программа запускается с обычными правами пользователя,
//! без запроса UAC. Манифест встраивается всегда (в release и debug), чтобы
//! поведение exe не отличалось от релиза.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=capabilities/default.json");

    #[cfg(target_os = "windows")]
    {
        let windows =
            tauri_build::WindowsAttributes::new().app_manifest(include_str!("assets/app.manifest"));
        let attrs = tauri_build::Attributes::new().windows_attributes(windows);
        if let Err(e) = tauri_build::try_build(attrs) {
            panic!("tauri-build: {e}");
        }
    }
    #[cfg(not(target_os = "windows"))]
    tauri_build::build();
}
