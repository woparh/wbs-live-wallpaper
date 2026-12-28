# Собирает установщик WBS Live Wallpaper: installer\setup.nsi -> dist\WBS-Live-Wallpaper-Setup-<ver>-x64.exe
# Требуется: релизный exe (cargo build --release --offline), NSIS 3 (makensis.exe), installer\banner.bmp, installer\header.bmp, LICENSE.txt.
param(
    [string]$Version = "",
    [string]$SourceExe = "",
    [string]$NsisPath = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Version) {
    $versionLine = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if (-not $versionLine) { throw "Cargo.toml: version not found" }
    $Version = $versionLine.Matches[0].Groups[1].Value
}
if (-not $SourceExe) { $SourceExe = Join-Path $root "target\release\wbs-live-wallpaper.exe" }
if (-not (Test-Path $SourceExe)) { throw "Release exe not found: $SourceExe (run cargo build --release --offline first)" }
$license = Join-Path $root "LICENSE.txt"
if (-not (Test-Path $license)) { throw "LICENSE.txt not found" }

if (-not $NsisPath) {
    $cmd = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if ($cmd) { $NsisPath = $cmd.Source }
}
if (-not $NsisPath) {
    $cache = Join-Path $env:LOCALAPPDATA "electron-builder\Cache"
    $found = Get-ChildItem $cache -Recurse -Filter makensis.exe -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
    if ($found) { $NsisPath = $found.FullName }
}
if (-not $NsisPath -or -not (Test-Path $NsisPath)) { throw "makensis.exe not found (install NSIS 3 or pass -NsisPath)" }

$outDir = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$installerDir = Join-Path $root "installer"
foreach ($asset in @("setup.nsi", "banner.bmp", "header.bmp")) {
    if (-not (Test-Path (Join-Path $installerDir $asset))) { throw "Missing installer\$asset" }
}

Push-Location $installerDir
try {
    & $NsisPath /INPUTCHARSET UTF8 "/DVERSION=$Version" "/DSOURCE_EXE=$SourceExe" "/DLICENSE_FILE=$license" "setup.nsi"
    if ($LASTEXITCODE -ne 0) { throw "makensis failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$setup = Join-Path $outDir "WBS-Live-Wallpaper-Setup-$Version-x64.exe"
if (-not (Test-Path $setup)) { throw "Installer not produced: $setup" }
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$size = (Get-Item $setup).Length
Write-Output "OK $setup"
Write-Output "size=$size sha256=$hash"
