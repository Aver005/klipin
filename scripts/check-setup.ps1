# Проверка установщика: тихо ставит во временную папку, обновляет поверх, удаляет.
# Прежнюю установку и автозапуск откладывает и возвращает, настройки берёт отдельные.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$setup = Get-ChildItem "$root\target\release\bundle\nsis\*-setup.exe" | Sort-Object LastWriteTime | Select-Object -Last 1
$base = Join-Path $env:TEMP 'klipin-setup-check'
$target = "$base\app"
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$unKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Klipin'
$old = "$env:LOCALAPPDATA\Programs\Klipin"
# Здесь установщик помнит папку прошлой установки.
$memory = 'HKCU:\Software\Curly Aver\Klipin'
$menu = [Environment]::GetFolderPath('Programs')
$desktop = [Environment]::GetFolderPath('Desktop')
$failed = 0

function Assert($ok, $text) {
  if ($ok) { Write-Host "  ok    $text" } else { Write-Host "  СБОЙ  $text"; $script:failed++ }
}
function Get-Run { (Get-Item $runKey).GetValue('Klipin') }
function Invoke-Setup($file, $arguments) {
  $process = Start-Process $file -ArgumentList $arguments -PassThru
  if (-not $process.WaitForExit(60000)) { $process.Kill($true); throw 'установщик завис' }
  $process.ExitCode
}

if (-not $setup) { throw 'Нет установщика: bun run build' }
if (Get-Process klipin -ErrorAction SilentlyContinue) { throw 'Клипин работает, сначала останови его.' }
if (Test-Path $unKey) { throw 'Клипин уже стоит из установщика, проверка его испортит.' }

$savedRun = Get-Run
$hadOld = Test-Path $old
if (Test-Path $base) { Remove-Item $base -Recurse }
[void](New-Item -ItemType Directory -Force "$base\home\clips")
@{ folder = "$base\home\clips"; notices = $false; soundVolume = 0; saveKey = 'F24'; markKey = 'F23'; cs2Kills = $false } |
  ConvertTo-Json | Set-Content "$base\home\settings.json"
if ($hadOld) { Rename-Item $old 'Klipin.отложен' }
if (Test-Path "$menu\Клипин.lnk") { Copy-Item "$menu\Клипин.lnk" $base }
$env:KLIPIN_HOME = "$base\home"

try {
  Write-Host "Установка: $($setup.Name), $([math]::Round($setup.Length / 1MB, 1)) МБ"
  # /D обязан идти последним и без кавычек: так устроен NSIS.
  Assert ((Invoke-Setup $setup.FullName "/S /D=$target") -eq 0) 'установщик закончил без ошибки'
  Start-Sleep 4
  Assert ((Test-Path "$target\klipin.exe") -and (Test-Path "$target\klipin-window.exe")) 'обе программы на месте'
  Assert ((Get-Run) -eq "`"$target\klipin.exe`" --autostart") 'автозапуск включён и смотрит в новую папку'
  $running = Get-Process klipin -ErrorAction SilentlyContinue
  Assert (@($running).Count -eq 2 -and $running[0].Path -like "$target*") 'запись пошла сразу после установки'
  Assert (Test-Path "$menu\Klipin.lnk") 'ярлык в «Пуске»'
  Assert ((Get-ItemProperty $unKey).DisplayName -eq 'Klipin') 'есть в списке программ Windows'

  Write-Host 'Обновление поверх работающей, автозапуск выключен владельцем'
  & "$target\klipin.exe" autostart off
  Start-Sleep 1
  $before = (Get-Process klipin | Select-Object -First 1).Id
  Assert ((Invoke-Setup $setup.FullName "/S /D=$target") -eq 0) 'обновилась на ходу'
  Start-Sleep 4
  $after = Get-Process klipin -ErrorAction SilentlyContinue
  Assert (@($after).Count -eq 2 -and $after.Id -notcontains $before) 'работает новая копия'
  Assert (-not (Get-Run)) 'выбор владельца про автозапуск не тронут'

  Write-Host 'Запуск от Windows'
  & "$target\klipin.exe" stop --wait
  Start-Sleep 2
  Start-Process "$target\klipin.exe" -ArgumentList '--autostart'
  Start-Sleep 3
  Assert (Test-Path "$base\home\last-autostart") "запомнил, что его запустила Windows: $(Get-Content "$base\home\last-autostart" -ErrorAction SilentlyContinue)"

  Write-Host 'Удаление'
  & "$target\klipin.exe" autostart on
  Start-Sleep 1
  # _?= заставляет NSIS удалять на месте и дождаться конца.
  Assert ((Invoke-Setup "$target\uninstall.exe" "/S _?=$target") -eq 0) 'удалилась без ошибки'
  Start-Sleep 2
  Assert (-not (Get-Process klipin -ErrorAction SilentlyContinue)) 'запись остановлена'
  Assert (-not (Test-Path "$target\klipin.exe") -and -not (Test-Path "$target\klipin-window.exe")) 'программ нет'
  Assert (-not (Get-Run) -and -not (Test-Path "$menu\Klipin.lnk") -and -not (Test-Path "$desktop\Klipin.lnk")) 'автозапуска и ярлыков нет'
  Assert (Test-Path "$base\home\settings.json") 'настройки остались'
  Get-Content "$base\home\klipin.log" | Select-String 'беда|упал|не ' | ForEach-Object { "        $_" }
} finally {
  Get-Process klipin, klipin-window -ErrorAction SilentlyContinue | Where-Object Path -like "$base*" | Stop-Process -Force
  Remove-Item Env:KLIPIN_HOME -ErrorAction SilentlyContinue
  if (Test-Path $memory) { Remove-Item $memory -Recurse }
  if ($hadOld -and -not (Test-Path $old)) { Rename-Item "$env:LOCALAPPDATA\Programs\Klipin.отложен" 'Klipin' }
  if (Test-Path "$base\Клипин.lnk") { Copy-Item "$base\Клипин.lnk" $menu }
  if ($savedRun) { Set-ItemProperty $runKey -Name Klipin -Value $savedRun } elseif (Get-Run) { Remove-ItemProperty $runKey -Name Klipin }
}
if ($failed) { Write-Host "Сбоев: $failed. Файлы остались в $base"; exit 1 }
Remove-Item $base -Recurse
Write-Host 'Всё в порядке'
