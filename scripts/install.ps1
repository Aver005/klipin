# Ставит Клипин для текущего пользователя: программа, окно, ярлык, автозапуск и старт.
$ErrorActionPreference = 'Stop'
$build = Join-Path (Split-Path $PSScriptRoot) 'target\release'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Klipin'
$home_ = Join-Path $env:LOCALAPPDATA 'Klipin'
$files = 'klipin.exe', 'klipin-window.exe'
foreach ($file in $files) { if (-not (Test-Path "$build\$file")) { throw "Нет сборки ${file}: bun run build" } }

$update = Test-Path "$folder\klipin.exe"
if (Get-Process klipin -ErrorAction SilentlyContinue) {
  & "$build\klipin.exe" stop
  # Клипин может дописывать последний клип, не торопим его.
  Get-Process klipin -ErrorAction SilentlyContinue | Wait-Process -Timeout 25 -ErrorAction SilentlyContinue
}
Get-Process klipin, klipin-window -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 5
[void](New-Item -ItemType Directory -Force $folder)
foreach ($file in $files) { Copy-Item "$build\$file" $folder -Force }

$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Programs'))\Клипин.lnk")
$shortcut.TargetPath = "$folder\klipin.exe"
$shortcut.IconLocation = "$folder\klipin-window.exe"
$shortcut.Save()
# При обновлении выбор владельца не трогаем: вдруг автозапуск он выключил сам.
if (-not $update) { Start-Process "$folder\klipin.exe" -ArgumentList 'autostart', 'on' -Wait }
Start-Process "$folder\klipin.exe"
Start-Sleep 3
Start-Process "$folder\klipin-window.exe"

Write-Host "Клипин работает: значок возле часов, настройки открыты.`n"
Get-Content "$home_\klipin.log" -Tail 3 -Encoding utf8
if (Get-Process cs2 -ErrorAction SilentlyContinue) { Write-Host "`nCS2 запущена. Убийства она начнёт присылать после перезапуска." }
if (Get-Process nvsphelper64 -ErrorAction SilentlyContinue) {
  Write-Host "`nВключён Instant Replay от NVIDIA. Выключи его в NVIDIA App, иначе они мешают друг другу."
}
