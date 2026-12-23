# Останавливает Клипин и убирает из автозапуска. Клипы, настройки и журнал остаются.
$ErrorActionPreference = 'Stop'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Klipin'
$target = Join-Path $folder 'klipin.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ((Get-Item $run).GetValue('Klipin')) { Remove-ItemProperty $run -Name Klipin }
if (-not (Test-Path $target)) { Write-Host 'Программы на месте нет, автозапуск убран.'; return }
& $target stop
Start-Sleep 2
Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
Remove-Item $folder -Recurse
Write-Host 'Клипин удалён. Клипы и настройки на месте.'
