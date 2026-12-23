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
$oldHome = "$env:LOCALAPPDATA\Klipin"
$newHome = "$env:APPDATA\ru.kiviuly.klipin"
$approved = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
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
$savedApproved = (Get-Item $approved).GetValue('Klipin')
$hadOld = Test-Path $old
if (Test-Path $base) { Remove-Item $base -Recurse }
[void](New-Item -ItemType Directory -Force "$base\home\clips")
$quiet = @{ folder = "$base\home\clips"; notices = $false; soundVolume = 0; saveKey = 'F24'; markKey = 'F23'; cs2Kills = $false } | ConvertTo-Json
$quiet | Set-Content "$base\home\settings.json"
# Как после удаления: настройки остались, но ставят заново.
Set-Content "$base\home\removed" ''
if ($hadOld) { Rename-Item $old 'Klipin.отложен' }
# Настоящие настройки откладываем: последняя часть проверки занимает их место.
foreach ($path in $oldHome, $newHome) { if (Test-Path $path) { Rename-Item $path "$(Split-Path $path -Leaf).отложен" } }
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

  Write-Host 'Запрет в Диспетчере задач'
  & "$target\klipin.exe" autostart on
  Start-Sleep 1
  Set-ItemProperty $approved -Name Klipin -Type Binary -Value ([byte[]](3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))
  Assert ((Invoke-Setup $setup.FullName "/S /D=$target") -eq 0) 'обновилась'
  Start-Sleep 3
  Assert ((Get-Item $approved).GetValue('Klipin')[0] -eq 3) 'запрет владельца пережил обновление'
  & "$target\klipin.exe" autostart on
  Start-Sleep 1
  Assert ($null -eq (Get-Item $approved).GetValue('Klipin')) 'тумблер снимает запрет'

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

  Write-Host 'Переезд с первой версии: папка по умолчанию, там же старые настройки'
  Remove-Item Env:KLIPIN_HOME
  if (Test-Path $memory) { Remove-Item $memory -Recurse }
  [void](New-Item -ItemType Directory -Force $oldHome)
  $quiet | Set-Content "$oldHome\settings.json"
  Assert ((Invoke-Setup $setup.FullName '/S') -eq 0) 'установщик закончил без ошибки'
  Start-Sleep 4
  Assert ((Test-Path "$oldHome\klipin.exe") -and (Test-Path "$oldHome\klipin-window.exe")) 'обе программы на месте'
  Assert ((Test-Path "$newHome\settings.json") -and -not (Test-Path "$oldHome\settings.json")) 'настройки переехали'
  Assert ((Get-Content "$newHome\settings.json" -Raw) -match 'F24') 'и остались теми же'
  Assert (@(Get-Process klipin -ErrorAction SilentlyContinue).Count -eq 2) 'запись идёт'
  Assert (-not (Get-Run)) 'выключенный автозапуск остался выключенным'
  Assert ((Invoke-Setup "$oldHome\uninstall.exe" "/S _?=$oldHome") -eq 0) 'удалилась без ошибки'
} finally {
  Get-Process klipin, klipin-window -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$base*" -or $_.Path -like "$oldHome*" } | Stop-Process -Force
  Remove-Item Env:KLIPIN_HOME -ErrorAction SilentlyContinue
  if (Test-Path $memory) { Remove-Item $memory -Recurse }
  foreach ($path in $oldHome, $newHome) {
    if (Test-Path "$path.отложен") {
      if (Test-Path $path) { Remove-Item $path -Recurse }
      Rename-Item "$path.отложен" (Split-Path $path -Leaf)
    } elseif (Test-Path "$path\*") {
      Remove-Item $path -Recurse
    }
  }
  Remove-ItemProperty $approved -Name Klipin -ErrorAction SilentlyContinue
  if ($savedApproved) { Set-ItemProperty $approved -Name Klipin -Type Binary -Value $savedApproved }
  if ($hadOld -and -not (Test-Path $old)) { Rename-Item "$env:LOCALAPPDATA\Programs\Klipin.отложен" 'Klipin' }
  if (Test-Path "$base\Клипин.lnk") { Copy-Item "$base\Клипин.lnk" $menu }
  if ($savedRun) { Set-ItemProperty $runKey -Name Klipin -Value $savedRun } elseif (Get-Run) { Remove-ItemProperty $runKey -Name Klipin }
}
if ($failed) { Write-Host "Сбоев: $failed. Файлы остались в $base"; exit 1 }
Remove-Item $base -Recurse
Write-Host 'Всё в порядке'
