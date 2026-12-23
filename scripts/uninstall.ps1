# Останавливает Клипин, убирает его из автозапуска и из настроек CS2. Клипы, настройки и журнал остаются.
$ErrorActionPreference = 'Stop'
$folder = Join-Path $env:LOCALAPPDATA 'Programs\Klipin'
$target = Join-Path $folder 'klipin.exe'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
if ((Get-Item $run).GetValue('Klipin')) { Remove-ItemProperty $run -Name Klipin }
if (-not (Test-Path $target)) { Write-Host 'Программы на месте нет, автозапуск убран.'; return }
& $target stop
Start-Process $target -ArgumentList 'cs2', 'off' -Wait
Get-Process klipin -ErrorAction SilentlyContinue | Wait-Process -Timeout 25 -ErrorAction SilentlyContinue
Get-Process klipin, klipin-window -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 5
Remove-Item "$([Environment]::GetFolderPath('Programs'))\Клипин.lnk" -ErrorAction SilentlyContinue
Remove-Item $folder -Recurse
Write-Host 'Клипин удалён. Клипы и настройки на месте.'
