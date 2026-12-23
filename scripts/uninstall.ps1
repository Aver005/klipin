# Останавливает Клипин и убирает из автозапуска. Клипы, настройки и журнал остаются.
$ErrorActionPreference = 'Stop'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Klipin'
$target = Join-Path $folder 'klipin.exe'
if (-not (Test-Path $target)) { Write-Host 'Клипин не установлен.'; return }
& $target stop
Start-Process $target -ArgumentList 'autostart', 'off' -Wait
Start-Sleep 2
Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $folder -Recurse
Write-Host 'Клипин удалён. Клипы и настройки на месте.'
