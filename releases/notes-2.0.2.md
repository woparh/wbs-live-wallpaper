# WBS Live Wallpaper 2.0.2

**Исправление: анимация снова идёт на рабочем столе с оболочкой RustyFiles.** В 2.0.1 обои были видны под иконками, но показывали один застывший кадр: окно-хост рендерило новые кадры, а DWM не выводил их, пока хост находился под прозрачным полноэкранным окном иконок оболочки (`GPUI::Window` с `WS_EX_NOREDIRECTIONBITMAP`). Теперь окно-хост выводится через DirectComposition — композиционный swap chain идёт прямо в дерево композиции DWM и не отбрасывается окклюзией прозрачного слоя.

## Что исправлено

- **Застывшая анимация в RustyFiles**: swap chain создаётся через `IDXGIFactory2::CreateSwapChainForComposition` (`FLIP_DISCARD`, `DXGI_ALPHA_MODE_PREMULTIPLIED`), а в окно-хост выводится визуалом DirectComposition (`DCompositionCreateDevice` → `CreateTargetForHwnd` → `IDCompositionVisual::SetContent` / `SetRoot` / `Commit`). Present обновляет визуал в DWM независимо от перекрывающего прозрачного окна иконок оболочки.
- **Окно-хост** остаётся top-level окном под окном иконок (плавающий режим 2.0.1): иконки, клики и порядок окон не меняются; классический `WorkerW` (`explorer.exe`) идёт тем же композиционным путём.
- **Пересоздание после Present**: в flip-модели RenderTargetView пересоздаётся на новый backbuffer; при `ResizeBuffers` изменения визуала фиксируются `Commit`.
- **Лог**: `Direct3D 11 инициализирован (DirectComposition)`.

## Что осталось как было

- Движок: Media Foundation → Direct3D 11, аппаратное декодирование и CPU-фолбэк, бесшовная петля, фото через WIC, 4 раскладки, скорость и лимит FPS, эффекты кадра, автопаузы, восстановление после потери устройства.
- Интерфейс Tauri 2 + WebView2, темы и акценты WBS Kit, WBSGlass, библиотека, плейлисты, настройки, горячие клавиши, экспорт/импорт.
- Права администратора не нужны (`asInvoker`), автозапуск — `HKCU\...\Run` (`"<exe>" --minimized`), установщик per-user, дельта-обновления.

## Обновление

- **С 2.0.1** — дельта-патч `WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff` (122 686 байт): «О программе» → «Проверить обновления» → «Установить и перезапустить».
- **С 1.0.0 и 2.0.0** — установщик `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe` (патч привязан к точному exe 2.0.1).
- Портативная копия — новый архив `WBS-Live-Wallpaper-2.0.2-x64-portable.zip`.

## Файлы релиза

| Файл | Размер | SHA-256 |
|-|-|-|
| `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe` | 1 579 531 байт | `ed123b943a62d25468c20cea0cfde6713d284b73a37aa94df948cb2125ff2133` |
| `WBS-Live-Wallpaper-2.0.2-x64-portable.zip` | 1 799 334 байт | `d4cba2c2d1d6e9112ac5c325944e57d1c6482aeaa318ffe1c0c104b06ee55ad5` |
| `WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff` | 122 686 байт | `b85e2ec90c9bffa2c90f264a41a211b137f8dda8c30f518ccd187cd5036aa133` |

Тихая установка: `WBS-Live-Wallpaper-Setup-2.0.2-x64.exe /S`. Портативная версия: распакуйте и запустите `wbs-live-wallpaper.exe`.
