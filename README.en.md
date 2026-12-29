# WBS Live Wallpaper

[Русский](README.md) · **English**

**Live video and photo wallpapers behind your desktop icons — lightweight, in the WBS style, no Lively.** The wallpaper engine is native Rust (Direct3D 11 + Media Foundation, a wallpaper layer behind desktop icons on classic Windows and the RustyFiles shell); the interface is Tauri 2 + WebView2 built on the real WBS Kit and WBSGlass stylesheets.

A [WopBlockStudio](https://wopblockstudio.ru) (WBS) product · version **2.0.2** · Windows 10/11 x64

[![Release](https://img.shields.io/badge/release-2.0.2-7c5cff?style=for-the-badge&logo=windows)](https://github.com/woparh/wbs-live-wallpaper/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Direct3D%2011%20%C2%B7%20Media%20Foundation-22d3ee?style=for-the-badge&logo=rust)](#how-it-works)
[![License](https://img.shields.io/badge/license-free%20for%20everyone-ffb020?style=for-the-badge)](#license)

> [!IMPORTANT]
> The app runs locally: video paths, settings, logs and updates stay on your disk. It only goes online to check for updates (one manifest request to GitHub, can be turned off in settings) and to download a patch/installer when you click the button.

---

## Screenshots

| | |
|-|-|
| **Wallpapers** — library, preview, metadata and controls | **Playlists** — dwell in seconds, shuffle, loop, Prev/Next |
| ![Wallpapers](docs/screens/01-wallpaper.png) | ![Playlists](docs/screens/02-playlist.png) |
| **Settings** — startup, auto-pause, theme, accent, WBSGlass | **About** — version, updates, links |
| ![Settings](docs/screens/03-settings.png) | ![About](docs/screens/04-about.png) |
| **Light theme** — a milky WBSGlass adaptation | **Light playlists** — a contrast title and accents |
| ![Light theme](docs/screens/05-light-wallpaper.png) | ![Light playlists](docs/screens/06-light-playlist.png) |
| **Compact 900×620 window** — library and inspector side by side | **Light settings** — theme, palette and WBSGlass |
| ![Compact 900×620 window](docs/screens/08-compact-900x620.png) | ![Light settings](docs/screens/07-light-settings.png) |
| **Light About** — badge, updates and links | **Dark About** — the same screen for comparison |
| ![Light About](docs/screens/09-light-about.png) | ![Dark About](docs/screens/04-about.png) |

---

## Features

### Live video and photos behind desktop icons

- Video and photos play **behind your desktop icons** — the host window sits right behind the icons — embedded into the `WorkerW` layer on classic Windows, and into the shell's own `WorkerW` on RustyFiles, where the shell turns its desktop transparent for live wallpapers while icons stay on top of the video. The RustyFiles setting this needs ("Work with live wallpapers") is enabled by the app itself on startup and the shell picks it up on the fly — no restart and nothing to flip by hand. So the desktop and its icons stay fully usable. No Lively, no wallpaper hacks.
- **Video**: MP4, MOV, WMV, AVI, MKV, WebM via Media Foundation (Windows system codecs). **Photos**: JPG, PNG, BMP, GIF (first frame), WebP, TIFF via WIC (Windows Imaging Component).
- **Wallpaper library**: importing copies files into `%LOCALAPPDATA%\WBS Live Wallpaper\library`; search, sort (name, size, date), filters (All / Favorites / Recent), list and grid views, a favourite star, recently shown files, removing a file from the library with confirmation.
- **Playlists** (as in RustyWallpaper): up to 16 playlists of 64 items; **dwell in seconds** (10 s … 24 h, or manual — `0`); **shuffle** (the order is shuffled once per pass) and **loop** (after the last item comes the first; without loop auto-rotation stops at the last item). Manual **Prev / Next** from buttons, hotkeys and the tray.
- **Video always loops** inside its item: switching happens only on the dwell timer or manually; a video ending never switches the wallpaper. The loop is seamless — the next pass is pre-opened before the video ends.
- **4 fit modes**: Fill (cover, default), Fit (contain with black bars), Stretch (stretch) and Center (1:1 pixels).
- **Speed and frame rate**: 0.5×, 0.75×, 1×, 1.25×, 1.5×; FPS limit — as in the video, 24, 30 or 60.
- **Frame effects** in a GPU pixel shader: brightness, contrast, saturation, hue and sharpness, with a Reset button.
- **Auto-pause**: fullscreen apps (games and fullscreen video), running on battery, session locked (Win+L), remote session (RDP) — each can be turned off separately. A maximized window is not treated as a fullscreen app.
- **Manual pause/resume** from the Wallpapers page, the tray menu or **Ctrl+Alt+P**; the screen keeps the last frame.
- **Hotkeys**: Ctrl+Alt+P — pause/resume, Ctrl+Alt+N — next, Ctrl+Alt+B — previous (work in any app, can be disabled in settings).
- **Export and import settings** as a JSON file: settings, playlists, favourites.

### Lightweight

- **Hardware decoding** through the DXGI device manager for Media Foundation: DXVA decoder and GPU-side NV12 → RGB32 conversion. On a test machine (i5-12400, RTX 3050 / Intel UHD 730) a 1920×1080 24 fps clip takes **about 1–2 % of one core in the tray and ~8 % with the window open**, with ~300 MB of memory (the software path took ~80 % of a core).
- If the GPU path is unavailable (driver, codec), the app automatically falls back to the CPU path.
- One D3D11 frame texture, GPU-to-GPU copies (`CopySubresourceRegion`), no frame readbacks in the main loop.

### WBSGlass interface

- **Tauri 2.13.1 + WebView2 UI**: vanilla HTML/CSS/JS, no React or bundler; the `ui/` files are embedded into the exe. Borderless transparent window with its own titlebar and floating dock.
- **The actual WBS Kit 1.5.11 stylesheets**: `theme.css`, `wbsglass.css`, `hub.css` and `ANS-Regular.otf` — the same variables, glass, buttons, fields and spacing as in Kit.
- **Dark, light and auto themes** (follow system), independent from the accent; the light theme follows the light WBS screens (`ui/light.css`).
- **7 WBS accents**: Amethyst (default), Ice, Coral, Amber, Pistachio, Fuchsia, Steel.
- **Assembly logo**: WBS mark built from segments with a sweeping sheen — the same mark and animation classes as in Kit.
- **Floating dock**: logo tile and four sections — Wallpapers, Playlists, Settings, About.
- **Wallpapers page**: library on the left, inspector on the right — preview with an active-playlist badge, metadata, Apply / Pause, Prev / Next / ★ / delete, Playback and Correction tabs.
- **Playlists page**: playlist list, name, dwell, Shuffle and Loop, item list with removal, “Add selected”, New / Save / Clear / Delete and a Rotation summary showing the actual dwell.
- **Kit-style dropdowns** (`.dd`): open in both themes, the active option is white on the accent gradient.
- **WBSGlass controls** right in the app: enable, Tint, Edge refraction, Surface fill, Reset. In the light theme the glass is almost opaque (milky): a transparent WebView2 window does not blur the desktop, so this keeps the background readable.
- **Drag and drop** files into the window to add them to the library; toasts report applying, export/import and updates.
- Default window **1120×740** (minimum 900×620), size is remembered.

### Tray, autostart, single instance

- **Tray icon** with a menu: open window, pause/resume, previous/next wallpaper, add wallpaper, autostart, exit.
- The titlebar close button **hides the window to the tray** while wallpapers keep playing; “Exit” in the tray or on the About page stops the app and restores the standard wallpaper.
- **Autostart at Windows sign-in** (HKCU `Run`, started minimized to tray), a toggle in settings and in the tray menu. Enabled on the first run of an installed copy. A portable (non-installed) copy does not touch the registry unless you enable autostart explicitly.
- **Single instance**: launching the app again shows the running window, even if it was hidden to the tray or minimized; `--show` does the same.

### Updates

- **Startup check** — one request for the `updates/wallpaper.json` manifest (WBS Kit schema) on GitHub; toggle on the About page.
- **Delta updates**: when a patch is built from the exact installed version (`patch.minFrom`), only a small bsdiff patch (`qbsdiff`) is downloaded, verified by SHA-256, applied to the exe and swapped in after the process exits. Otherwise the installer is offered.
- Downloading and installing happen **only when you click the button**; only the quiet version check runs in the background.
- Details and release instructions: [docs/UPDATES.md](docs/UPDATES.md) (Russian).

### Installer

- **NSIS 3 (Unicode, MUI2)**, Russian and English, WBS-styled banner and header.
- **Per-user install** to `%LOCALAPPDATA%\Programs\WBS Live Wallpaper`; the installer needs no administrator rights. **The app itself also runs as a standard user** (`asInvoker` manifest): there is no UAC prompt on first launch or on autostart — the wallpaper host window attaches to the desktop layer without elevation. Autostart is a user-level `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` entry (`"<exe>" --minimized`).
- Start menu and desktop shortcuts (desktop optional), “Installed apps” entry (`HKCU`), silent install `/S` and silent uninstall `Uninstall.exe /S`.
- Before updating files the installer **gracefully closes a running instance** (`--exit`), so no reboot is required.
- **Uninstaller** removes the program, shortcuts and the autostart entry (only if it points to the install folder). **Settings, downloaded updates and videos stay in your profile.**

---

## Installation

Download `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe` from [Releases](https://github.com/woparh/wbs-live-wallpaper/releases/latest) and run it — neither the installer nor the app needs administrator rights, and there is no UAC prompt.

Silent install:

```powershell
WBS-Live-Wallpaper-Setup-2.0.2-x64.exe /S
```

An installed 2.0.1 updates itself: click “Check for updates” on the About page — the delta patch `WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff` (~120 KB) is downloaded and applied to the exe. From older versions (1.0.0, 2.0.0) the app offers the 2.0.2 installer.

Portable build: `WBS-Live-Wallpaper-2.0.2-x64-portable.zip` — unzip and run `wbs-live-wallpaper.exe`. Patch updates target the installed copy in `%LOCALAPPDATA%\Programs\WBS Live Wallpaper`; update a portable copy with a new archive.

### Requirements

- Windows 10/11 x64 (developed and tested on Windows 11 Pro build 26300).
- Direct3D 11 and Media Foundation (included in Windows).
- **WebView2 Runtime** for the interface (already present on Windows 11 and up-to-date Windows 10).
- No administrator rights required: the app runs as a standard user (`asInvoker` manifest).
- A video file decodable by Windows system codecs (H.264/HEVC etc.) or a photo (JPG, PNG, BMP, GIF, WebP, TIFF).

### Where data is stored

| Data | Path |
|-|-|
| Settings | `%APPDATA%\WBS Live Wallpaper\config.json` |
| Playlists | `%APPDATA%\WBS Live Wallpaper\playlists.json` |
| Wallpaper library, favourites, recent | `%LOCALAPPDATA%\WBS Live Wallpaper\library\` (`library.json`, `recent.json`) |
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
D3D11: CopySubresourceRegion into the frame texture → fullscreen triangle (4 fit modes, effects)
   │
   ▼
swap chain of the host window on the desktop (behind icons)
```

- **`src/render/`** — render thread: `mf.rs` (Media Foundation, GPU/CPU paths), `image.rs` (photos via WIC), `math.rs` (cover/contain/stretch/center fit), `d3d.rs` (D3D11, shader with effects, textures, preview), `host.rs` (host window: the shell's `WorkerW` — `explorer.exe` or RustyFiles — automatic enabling of RustyFiles live-wallpaper support, a fallback layer under the shell's icon overlay, message pump, auto-pause), `mod.rs` (loop, dwell rotation, speed and FPS, photos, seamless loop, commands, device-lost recovery).
- **`src/playlist.rs`**, **`src/library.rs`** — playlist model, JSON and migration; `PlaylistCursor` with shuffle once per pass; library, import, favourites, recent, library cursor.
- **`ui/`** — Tauri 2 (WebView2) interface: `index.html`, `app.css` / `pages.css` / `light.css` (light theme and contrast fixes), `vendor/theme.css`, `vendor/wbsglass.css`, `vendor/hub.css` (from WBS Kit 1.5.11), `assets/ANS-Regular.otf`, `app.js` (state, commands, `.dd` dropdowns, toasts, drag and drop), `settings.js`, `playlist.js`, `about.js`, `icons.js` (inline SVG, including the assembly logo). Embedded into the exe at build time (`frontendDist: "ui"`).
- **`src/main.rs`** — Tauri app startup, window, tray, `wbs-ui-inbox` command queue (show window, apply video, pick file, exit), saving the window size; **`src/commands.rs`** — `invoke` commands for the UI (state snapshot, preview, wallpapers, library, playlists, settings, updates, window); **`capabilities/default.json`** — WebView2 permissions.
- **`src/update.rs`** — WinHTTP, manifest, SHA-256, `qbsdiff`, exe swap helper.
- **`src/shell.rs`** — tray, menu, hotkeys, `WM_COPYDATA` commands; **`src/single.rs`** — single instance; **`src/autostart.rs`** — HKCU `Run` (no Task Scheduler); **`src/config.rs`** — config; **`src/cli.rs`** — command line; **`src/dialog.rs`** — system file dialogs; **`src/state.rs`** — shared state.

### Command line

```
wbs-live-wallpaper.exe [--video <file>] [--playlist <id>] [--next|--previous] [--show] [--minimized] [--exit] [--version] [--help]
```

| Argument | Action |
|-|-|
| `--video <file>` | Add a video or photo to the library and set it as the wallpaper (a bare file argument is also accepted). |
| `--playlist <id>` | Start the playlist from `playlists.json` by id. |
| `--next` / `--previous` (`--prev`) | Next / previous wallpaper: within the active playlist, or around the library when no playlist is active. |
| `--show` | Show the window of the running instance (from the tray, after minimizing or hiding). |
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

- `build.rs` (via `tauri-build`, `try_build` + `WindowsAttributes::app_manifest`) always embeds resources, the `assets/icon.ico` icon, version info from `Cargo.toml` and the `assets/app.manifest` manifest — `asInvoker` (no UAC), PerMonitorV2, longPathAware and the `Microsoft.Windows.Common-Controls 6.0.0.0` dependency (required by the `comctl32.dll` v6 imports; without it the exe fails to start with `0xC0000139`).
- `tauri.conf.json` — window (1120×740, minimum 900×620, borderless, transparent, `visible: false`), `frontendDist: "ui"`, `withGlobalTauri: true`, CSP.
- `tools\build-installer.ps1` builds `dist\WBS-Live-Wallpaper-Setup-<version>-x64.exe` from `installer\setup.nsi` (bitmaps `installer\banner.bmp` and `installer\header.bmp`).
- `cargo run --release --offline --bin wbs-patch -- <old.exe> <new.exe> <patch>` (or `target\debug\wbs-patch.exe`) — delta patch generator with a built-in round-trip check: the tool runs without administrator rights in both release and debug builds and verifies that the exe reconstructed from the patch matches the new one byte for byte.

## Repository layout

```
assets/            icon (ico/png/svg), manifest
capabilities/      Tauri 2 permissions (default.json)
docs/              UPDATES.md, screens/ (screenshots)
installer/         setup.nsi, banner.bmp, header.bmp (and PNG previews)
releases/          release notes
src/               Rust sources (render, engine, shell, updates, tray, config, commands, wbs-patch)
ui/                Tauri interface: index.html, CSS/JS, WBS Kit vendor styles, ANS font
tools/             build-installer.ps1
updates/           wallpaper.json — update manifest (main branch)
build.rs           exe resources (icon, version, asInvoker manifest)
tauri.conf.json    window, frontendDist, CSP
Cargo.toml         dependencies and release profile (opt-level "s", LTO, strip)
CHANGELOG.md       version history
LICENSE.txt        license agreement
```

## License

Free for personal and commercial use on any number of computers. Terms: [LICENSE.txt](LICENSE.txt).

© 2026 WopBlockStudio (WBS). All rights reserved.
