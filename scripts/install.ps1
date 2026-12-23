# Ставит Клипин для текущего пользователя: копия программы, автозапуск и старт.
$ErrorActionPreference = 'Stop'
$source = Join-Path (Split-Path $PSScriptRoot) 'target\release\klipin.exe'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Klipin'
$target = Join-Path $folder 'klipin.exe'
if (-not (Test-Path $source)) { throw 'Нет сборки: cargo build --release' }

if (Get-Process klipin -ErrorAction SilentlyContinue) {
  & $source stop
  Start-Sleep 2
  Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
}
[void](New-Item -ItemType Directory -Force $folder)
Copy-Item $source $target -Force
Start-Process $target -ArgumentList 'autostart', 'on' -Wait
Start-Process $target
Start-Sleep 3

$log = Join-Path $env:LOCALAPPDATA 'Klipin\klipin.log'
Write-Host "Клипин работает и будет запускаться вместе с компом.`n"
Get-Content $log -Tail 3 -Encoding utf8
$settings = Get-Content (Join-Path $env:LOCALAPPDATA 'Klipin\settings.json') -Raw -Encoding utf8 | ConvertFrom-Json
Write-Host "`nКлипы: $($settings.folder)`nСохранить: $($settings.saveKey), метка: $($settings.markKey)"
if (Get-Process cs2 -ErrorAction SilentlyContinue) { Write-Host "`nCS2 запущена. Убийства она начнёт присылать после перезапуска." }
if (Get-Process nvsphelper64 -ErrorAction SilentlyContinue) {
  Write-Host "`nВключён Instant Replay от NVIDIA. Выключи его в NVIDIA App, иначе они мешают друг другу."
}
