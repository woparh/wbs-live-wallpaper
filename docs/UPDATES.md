# Обновления WBS Live Wallpaper

Схема та же, что у WBS Kit: приложение читает манифест из ветки `main`
репозитория `woparh/wbs-live-wallpaper`, а файлы обновлений лежат в GitHub
Releases. Никаких сторонних серверов и фоновых служб.

```
https://raw.githubusercontent.com/woparh/wbs-live-wallpaper/main/updates/wallpaper.json
```

## Как это работает у пользователя

1. При запуске программа один раз запрашивает манифест (около 1 КБ), если в
   настройках включён тумблер «Проверять обновления при запуске». Запрос идёт
   через WinHTTP в фоновом потоке и не мешает запуску.
2. Если в манифесте версия новее установленной:
   - совпадает `patch.minFrom` с текущей версией → предлагается **дельта-патч**
     (скачается только он, а не весь установщик);
   - иначе предлагается установщик (`setup`).
3. Скачивание и установка происходят **только по нажатию кнопки** «Скачать
   обновление» / «Обновить» на странице «О программе».
4. Патч проверяется по SHA-256, применяется к текущему exe через `qbsdiff`
   (bsdiff), результат сохраняется в
   `%LOCALAPPDATA%\WBS Live Wallpaper\update\wbs-live-wallpaper-<версия>.exe`.
5. Установка: скачанный exe запускается как помощник
   `--apply-update <pid> <путь к текущему exe> [--show]`, ждёт выхода старого
   процесса, подменяет exe (старый переименовывается в `.old` и удаляется),
   запускает новую версию. Настройки и видео пользователя не трогаются.

Кнопка «Проверить обновления» на странице «О программе» делает ту же проверку
вручную. Статусы в интерфейсе: проверка, «Установлена актуальная версия»,
доступно обновление (патч или установщик), загрузка с прогрессом, готово к
установке, ошибка. HTTP 404 означает, что репозиторий/манифест ещё не
опубликованы.

## Манифест `updates/wallpaper.json`

```json
{
  "schema": 1,
  "app": "WBS Live Wallpaper",
  "version": "2.0.2",
  "date": "2026-12-29",
  "notes": "Короткое описание изменений для пользователя.",
  "patch": {
    "url": "https://github.com/woparh/wbs-live-wallpaper/releases/download/v2.0.2/WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff",
    "size": 122686,
    "sha256": "b85e2ec90c9bffa2c90f264a41a211b137f8dda8c30f518ccd187cd5036aa133",
    "minFrom": "2.0.1",
    "format": "qbsdiff"
  },
  "setup": {
    "url": "https://github.com/woparh/wbs-live-wallpaper/releases/download/v2.0.2/WBS-Live-Wallpaper-Setup-2.0.2-x64.exe",
    "size": 1579531,
    "sha256": "ed123b943a62d25468c20cea0cfde6713d284b73a37aa94df948cb2125ff2133"
  },
  "portable": {
    "url": "https://github.com/woparh/wbs-live-wallpaper/releases/download/v2.0.2/WBS-Live-Wallpaper-2.0.2-x64-portable.zip",
    "size": 1799334,
    "sha256": "d4cba2c2d1d6e9112ac5c325944e57d1c6482aeaa318ffe1c0c104b06ee55ad5"
  }
}
```

> Это пример структуры с фактическими значениями релиза 2.0.2; актуальные размеры и SHA-256 всегда берите из `updates/wallpaper.json`.

Поля:

| Поле | Назначение |
|-|-|
| `schema` | Всегда `1`. Другая схема отклоняется. |
| `app` | Должно быть `WBS Live Wallpaper` — защита от чужого манифеста. |
| `version` | Версия в формате `X.Y.Z`; обновление предлагается только если она новее установленной. |
| `date`, `notes` | Дата и текст изменений (показываются на странице «О программе»). |
| `patch` | Дельта-патч одного exe (`qbsdiff`/bsdiff). `minFrom` — версия, с которой патч точно применим; при несовпадении патч игнорируется и предлагается `setup`. |
| `setup` | Установщик NSIS (`WBS-Live-Wallpaper-Setup-<версия>-x64.exe`). |
| `portable` | Портативный архив (для скачивания с GitHub, приложением не используется). |

Пределы в приложении: манифест до 512 КБ, патч до 128 МБ. Если в манифесте
нет подходящего файла, обновление не предлагается.

## Как выпустить новую версию

1. Поднять версию в `Cargo.toml`, `tauri.conf.json`, `installer\setup.nsi`
   (значение по умолчанию) и `build-installer.ps1` берёт версию из `Cargo.toml`;
   обновить `CHANGELOG.md` и `releases/notes-<версия>.md`.
2. Собрать релиз и установщик:
   ```powershell
   cargo fmt
   cargo clippy --offline --all-targets -- -D warnings
   cargo test --offline
   cargo build --release --offline
   powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-installer.ps1
   ```
   Манифест `assets/app.manifest` (`asInvoker`, без UAC, PerMonitorV2,
   longPathAware, зависимость `Microsoft.Windows.Common-Controls 6.0.0.0`)
   встраивается всегда — и в release, и в debug, и в тестовые бинарники
   (`tauri-build::try_build` + `WindowsAttributes`).
3. Сгенерировать дельта-патч от предыдущего релизного exe. `wbs-patch.exe`
   работает без прав администратора в любой сборке (release или debug):
   ```powershell
   target\debug\wbs-patch.exe `
     dist\prev\wbs-live-wallpaper.exe `
     target\release\wbs-live-wallpaper.exe `
     dist\WBS-Live-Wallpaper-Update-2.0.2-from-2.0.1.qbsdiff
   ```
   Утилита сама применяет патч к старому exe и сверяет результат с новым
   («восстановленный exe совпал побайтово»). Старый exe (эталон для
   `minFrom` предыдущего релиза) нужно сохранять в `dist\prev\` после каждого релиза; в git
   он не хранится (артефакт).
4. Собрать portable zip (`wbs-live-wallpaper.exe` + `LICENSE.txt`), посчитать
   SHA-256 всех файлов (`Get-FileHash -Algorithm SHA256`).
5. Создать GitHub Release `v2.0.2` (без черновика не публиковать, пока не
   готовы все файлы) и загрузить: патч, установщик, portable zip,
   `SHA256SUMS.txt`.
6. Обновить `updates/wallpaper.json` (версия, дата, notes, url/size/sha256
   патча, setup, portable), закоммитить и запушить в `main`.
7. Проверить: установленная предыдущая версия должна увидеть обновление,
   скачать патч, применить его и перезапуститься уже с новой версией; на
   чистой машине — установиться новым установщиком.

Патч привязан к точному байтовому содержимому exe: при обновлении с версии
ниже `minFrom` приложение предложит установщик.
