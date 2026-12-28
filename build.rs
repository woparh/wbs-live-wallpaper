//! Ресурсы exe для Windows: иконка, версия файла/продукта, манифест
//! (PerMonitorV2, asInvoker, longPathAware). Собирается через `tauri-winres`.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let major = parts.next().unwrap_or(0) & 0xffff;
    let minor = parts.next().unwrap_or(0) & 0xffff;
    let patch = parts.next().unwrap_or(0) & 0xffff;
    let build = parts.next().unwrap_or(0) & 0xffff;
    let version_u64 = (major << 48) | (minor << 32) | (patch << 16) | build;

    let mut res = tauri_winres::WindowsResource::new();
    res.set_language(0x0409)
        .set_icon("assets/icon.ico")
        .set_manifest_file("assets/app.manifest")
        .set("ProductName", "WBS Live Wallpaper")
        .set(
            "FileDescription",
            "WBS Live Wallpaper — живые видео-обои для Windows",
        )
        .set("CompanyName", "WopBlockStudio")
        .set("LegalCopyright", "© WopBlockStudio (WBS)")
        .set("OriginalFilename", "wbs-live-wallpaper.exe")
        .set("InternalName", "wbs-live-wallpaper")
        .set("ProductVersion", &version)
        .set("FileVersion", &version)
        .set_version_info(tauri_winres::VersionInfo::FILEVERSION, version_u64)
        .set_version_info(tauri_winres::VersionInfo::PRODUCTVERSION, version_u64)
        .set_version_info(tauri_winres::VersionInfo::FILEOS, 0x0004_0004) // VOS_NT_WINDOWS32
        .set_version_info(tauri_winres::VersionInfo::FILETYPE, 0x0000_0001); // VFT_APP

    if let Err(e) = res.compile() {
        panic!("Не удалось собрать ресурсы exe (rc.exe): {e}");
    }
}
