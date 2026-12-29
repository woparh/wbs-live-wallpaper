# WBS Live Wallpaper 2.0.2

**Живая анимация под иконками рабочего стола в RustyFiles 1.3.5.** В 2.0.1 обои были видны под иконками, но на экране оставался один застывший кадр: оболочка RustyFiles рисует рабочий стол (обои Windows и иконки) своим непрозрачным окном `DesktopCover` и отдаёт его живым обоям, только когда видит в `WorkerW` окно-потомок на весь экран. Теперь наша программа встраивается в `WorkerW` оболочки, как классические обои: RustyFiles сам делает свой рабочий стол прозрачным, иконки остаются поверх нашего видео. Вывод кадров идёт через DirectComposition.

## Что исправлено

- **Видимость в RustyFiles**: `find_shell_progman()` находит видимый `Progman` оболочки, `find_worker_w()` создаёт/находит её дочерний `WorkerW`, окно-хост встраивается в него (`SetParent`). RustyFiles (1.3.5, `rf-wallhost`) видит потомка не меньше половины монитора и переключает `DesktopCover` в see-through. Классический `WorkerW` (`explorer.exe`) работает как раньше; плавающий режим под окном иконок остался запасным, если `Progman`/`WorkerW` нет.
- **Автовключение настройки RustyFiles**: при старте программа сама ставит `desktop_live_wallpaper = true` («Работать с живыми обоями») в `%APPDATA%\rustyfiles\settings.toml`, если RustyFiles установлен и настройка выключена. Перезапускать оболочку и переключать что-либо вручную не нужно: RustyFiles перечитывает файл на лету, создаёт `Progman`/`WorkerW`, а окно-хост само переезжает в него из плавающего режима (в течение нескольких секунд).
- **DirectComposition**: композиционный swap chain (`IDXGIFactory2::CreateSwapChainForComposition`, `FLIP_DISCARD`, `DXGI_ALPHA_MODE_PREMULTIPLIED`) выводится визуалом DirectComposition (`DCompositionCreateDevice` → `CreateTargetForHwnd` → `IDCompositionVisual::SetContent` / `SetRoot` / `Commit`); устройство — `D3D11CreateDevice` + `IDXGIDevice` → `IDXGIFactory2`. После `Present` RenderTargetView пересоздаётся на новый backbuffer, при `ResizeBuffers` — `Commit`.
- **Окно-хост** — обычное дочернее окно `WorkerW` (`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`); без `WS_EX_NOREDIRECTIONBITMAP`.
- **Лог**: `Direct3D 11 инициализирован (DirectComposition)`.

## Что осталось как было

- Движок: Media Foundation → Direct3D 11, аппаратное декодирование и CPU-фолбэк, бесшовная петля, фото через WIC, 4 раскладки, скорость и лимит FPS, эффекты кадра, автопаузы, восстановление после потери устройства.
- Интерфейс Tauri 2 + WebView2, темы и акценты WBS Kit, WBSGlass, библиотека, плейлисты, настройки, горячие клавиши, экспорт/импорт.
- Права администратора не нужны (`asInvoker`), автозапуск — `HKCU\...\Run` (`"<exe>" --minimized`), установщик per-user, дельта-обновления.

## Обновление

- **С 2.0.1** — дельта-патч `WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff` (148 812 байт): «О программе» → «Проверить обновления» → «Установить и перезапустить».
- **С 1.0.0 и 2.0.0** — установщик `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe` (патч привязан к точному exe 2.0.1).
- Портативная копия — новый архив `WBS-Live-Wallpaper-2.0.2-x64-portable.zip`.

## Файлы релиза

| Файл | Размер | SHA-256 |
|-|-|-|
| `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe` | 1 581 078 байт | `056d9ccc82d4b92e498eb5f94104032cb45fd9a7cb5206c911cd26ab2d9ec34c` |
| `WBS-Live-Wallpaper-2.0.2-x64-portable.zip` | 1 801 129 байт | `24b98b79bb03a40308b3ae885e343dc48a34b4ca12a078784f53d3346752fc1d` |
| `WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff` | 148 812 байт | `8a805c7768139041260ada2ffec3ba3b541db7ec0daf44234a6bb327373fc1a4` |

Тихая установка: `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe /S`. Портативная версия: распакуйте и запустите `wbs-live-wallpaper.exe`.
