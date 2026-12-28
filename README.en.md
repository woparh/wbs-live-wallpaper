# WBS Live Wallpaper

[Русский](README.md) · **English**

**Live video wallpapers behind your desktop icons — lightweight, no Lively, no extra setup.** Native Rust + Direct3D 11 + Media Foundation, with an interface in the WBS Kit / WBSGlass style.

A [WopBlockStudio](https://wopblockstudio.ru) (WBS) product · version **1.0.0** · Windows 10/11 x64

[![Release](https://img.shields.io/badge/release-1.0.0-7c5cff?style=for-the-badge&logo=windows)](https://github.com/woparh/wbs-live-wallpaper/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Direct3D%2011%20%C2%B7%20Media%20Foundation-22d3ee?style=for-the-badge&logo=rust)](#how-it-works)
[![License](https://img.shields.io/badge/license-free%20for%20everyone-ffb020?style=for-the-badge)](#license)

> [!IMPORTANT]
> The app runs locally: video paths, settings, logs and updates stay on your disk. It only goes online to check for updates (one manifest request to GitHub, can be turned off in settings) and to download a patch/installer when you click the button.

---

## Screenshots

| | |
|-|-|
| **Live wallpapers** — preview, video metadata and controls | **Settings** — startup, behaviour, theme, accent, WBSGlass |
| ![Wallpaper](docs/screens/01-wallpaper.png) | ![Settings](docs/screens/02-settings.png) |
| **About** — version, updates, links | **Light theme** — a milky WBSGlass adaptation |
| ![About](docs/screens/03-about.png) | ![Light theme](docs/screens/04-light-wallpaper.png) |

---

## Features

### Live video behind desktop icons

- Video plays **behind your desktop icons** — a host window is embedded into the `WorkerW` layer, so the desktop and its icons stay fully usable. No Lively, no wallpaper hacks.
- Supports **MP4, MOV, WMV, AVI, MKV, WebM** via Media Foundation (Windows system codecs).
- **Fit modes**: Fill the screen (cover, default) or Fit (contain with black bars).
- **Auto-pause in fullscreen apps**: games and fullscreen video pause the wallpaper and resume it when you exit.
- **Manual pause/resume** from the Live Wallpapers page or the tray menu; the screen keeps the last frame.
- **Seamless loop**: the next pass is pre-opened before the video ends, so playback restarts with no black flash and no seeking.

### Lightweight

- **Hardware decoding** through the DXGI device manager for Media Foundation: DXVA decoder and GPU-side NV12 → RGB32 conversion. On a test machine (i5-12400, RTX 3050 / Intel UHD 730) a 1920×1080 24 fps clip takes **about 1–2 % of one core in the tray and ~8 % with the window open**, with ~300 MB of memory (the software path took ~80 % of a core).
- If the GPU path is unavailable (driver, codec), the app automatically falls back to the CPU path.
- One D3D11 frame texture, GPU-to-GPU copies (`CopySubresourceRegion`), no frame readbacks in the main loop.

### WBSGlass interface

- **WBS Kit style window**: borderless transparent window, glass panels with a refracting rim, soft shadows, accent tint, highlights and falling snow.
- **Dark, light and auto themes** (follow system), independent from the accent.
- **7 WBS accents**: Amethyst (default), Ice, Coral, Amber, Pistachio, Fuchsia, Steel.
- **Narrow 76 px sidebar** as in WBS Kit: logo tile, three section tiles with lucide icons, hover tooltips, a status dot at the bottom.
- **ANS-Regular font**, bold headings and buttons (faux-bold), gradient buttons.
- **WBSGlass controls**: enable, Tint, Edge refraction, Surface fill, Reset.
- Default window **1040×700** (minimum 900×600), size is remembered.

### Tray, autostart, single instance

- **Tray icon** with a menu: show window, pause/resume wallpapers, autostart, exit.
- The titlebar close button **hides the window to the tray** while wallpapers keep playing; “Exit” in the tray or on the About page stops the app and restores the standard wallpaper.
- **Autostart at Windows sign-in** (HKCU `Run`, started minimized to tray), a toggle in settings and in the tray menu. Enabled on the first run of an installed copy. A portable (non-installed) copy does not touch the registry unless you enable autostart explicitly.
- **Single instance**: launching the app again shows the running window.

### Updates

- **Startup check** — one request for the `updates/wallpaper.json` manifest (WBS Kit schema) on GitHub; toggle on the About page.
- **Delta updates**: when a patch is built from the exact installed version (`patch.minFrom`), only a small bsdiff patch (`qbsdiff`) is downloaded, verified by SHA-256, applied to the exe and swapped in after the process exits. Otherwise the installer is offered.
- Downloading and installing happen **only when you click the button**; only the quiet version check runs in the background.
- Details and release instructions: [docs/UPDATES.md](docs/UPDATES.md) (Russian).

### Installer

- **NSIS 3 (Unicode, MUI2)**, Russian and English, WBS-styled banner and header.
- **Per-user install** to `%LOCALAPPDATA%\Programs\WBS Live Wallpaper`, no administrator rights needed.
- Start menu and desktop shortcuts (desktop optional), “Installed apps” entry (`HKCU`), silent install `/S` and silent uninstall `Uninstall.exe /S`.
- Before updating files the installer **gracefully closes a running instance** (`--exit`), so no reboot is required.
- **Uninstaller** removes the program, shortcuts and the autostart entry (only if it points to the install folder). **Settings, downloaded updates and videos stay in your profile.**

---

## Installation

Download `WBS-Live-Wallpaper-Setup-1.0.0-x64.exe` from [Releases](https://github.com/woparh/wbs-live-wallpaper/releases/latest) and run it — no administrator rights required.

Silent install:

```powershell
WBS-Live-Wallpaper-Setup-1.0.0-x64.exe /S
```

Portable build: `WBS-Live-Wallpaper-1.0.0-x64-portable.zip` — unzip and run `wbs-live-wallpaper.exe`. Patch updates target the installed copy in `%LOCALAPPDATA%\Programs\WBS Live Wallpaper`; update a portable copy with a new archive.

### Requirements

- Windows 10/11 x64 (developed and tested on Windows 11 Pro build 26300).
- Direct3D 11 and Media Foundation (included in Windows).
- A video file decodable by Windows system codecs (H.264/HEVC etc.).

### Where data is stored

| Data | Path |
|-|-|
| Settings | `%APPDATA%\WBS Live Wallpaper\config.json` |
| Log | `%LOCALAPPDATA%\WBS Live Wallpaper\wbs-live-wallpaper.log` |
| Downloaded updates | `%LOCALAPPDATA%\WBS Live Wallpaper\update\` |
| Program and uninstaller | `%LOCALAPPDATA%\Programs\WBS Live Wallpaper\` |

---

## How it works

```
video file
   │
   ▼
Media Foundation SourceReader (DXGI device manager)
   ├─ DXVA H.264/HEVC decoder ──► NV12 GPU texture
   ├─ Video Processor MFT (GPU) ─► RGB32 GPU texture (B8G8R8X8)
   └─ CPU fallback: RGB32 in system memory
   │
   ▼
D3D11: CopySubresourceRegion into the video texture → fullscreen triangle (cover/contain)
   │
   ▼
swap chain of the host window in WorkerW (behind desktop icons)
```

- **`src/render/`** — render thread: `mf.rs` (Media Foundation, GPU/CPU paths), `d3d.rs` (D3D11, shader, textures, preview), `host.rs` (host window, WorkerW embedding, fullscreen auto-pause), `mod.rs` (loop, FPS pacing, seamless loop, commands).
- **`src/ui/`** — settings window on `eframe`/`egui` 0.38 (wgpu): `theme.rs` (WBS palettes, `WbsGlass`, ANS font), `widgets.rs` (glass, gradients, buttons, sliders, lucide icons), `mod.rs` (pages, state, updates).
- **`src/update.rs`** — WinHTTP, manifest, SHA-256, `qbsdiff`, exe swap helper.
- **`src/shell.rs`** — tray, menu, `WM_COPYDATA` commands; **`src/single.rs`** — single instance; **`src/autostart.rs`** — HKCU `Run`; **`src/config.rs`** — config; **`src/cli.rs`** — command line.

### Command line

```
wbs-live-wallpaper.exe [--video <file>] [--minimized] [--exit] [--version] [--help]
```

| Argument | Action |
|-|-|
| `--video <file>` | Start with the given video (a bare file argument is also accepted). |
| `--minimized` / `-m` | Start in the tray without showing the window. |
| `--exit` | Close the running instance (restores the standard wallpaper). |
| `--version`, `--help` | Version / help. |
| `--apply-update <pid> <exe> [--show]` | Internal update helper mode. |

---

## Building from source

Requires Rust (tested with 1.100.1, MSVC 2022) and NSIS 3 for the installer. Dependencies are in the local Cargo cache; builds run `--offline`.

```powershell
cargo fmt
cargo clippy --offline --all-targets -- -D warnings
cargo test --offline
cargo build --release --offline
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-installer.ps1
```

- `build.rs` (via `tauri-winres`) embeds the `assets/icon.ico` icon, version info from `Cargo.toml` and the `assets/app.manifest` manifest (PerMonitorV2, asInvoker, longPathAware).
- `tools\build-installer.ps1` builds `dist\WBS-Live-Wallpaper-Setup-<version>-x64.exe` from `installer\setup.nsi` (bitmaps `installer\banner.bmp` and `installer\header.bmp`).
- `cargo run --release --offline --bin wbs-patch -- <old.exe> <new.exe> <patch>` — delta patch generator with a built-in round-trip check.

## Repository layout

```
assets/            icon, logo, ANS-Regular font, lucide icons (PNG), manifest
docs/              UPDATES.md, screens/ (screenshots)
installer/         setup.nsi, banner.bmp, header.bmp (and PNG previews)
releases/          release notes
src/               Rust sources (render, ui, updates, tray, config, wbs-patch)
tools/             build-installer.ps1
updates/           wallpaper.json — update manifest (main branch)
build.rs           exe resources (icon, version, manifest)
Cargo.toml         dependencies and release profile (opt-level "s", LTO, strip)
CHANGELOG.md       version history
LICENSE.txt        license agreement
```

## License

Free for personal and commercial use on any number of computers. Terms: [LICENSE.txt](LICENSE.txt).

© 2026 WopBlockStudio (WBS). All rights reserved.
