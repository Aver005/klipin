# Живая проверка программы в отдельной папке: клавиши, метки, дорожки, сторож, запасной захват.
# Настоящие настройки и клипы не трогает. Нужны ffmpeg и ffplay, вместо Discord звучит ffplay.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$klipin = Join-Path $root 'target\release\klipin.exe'
$base = Join-Path $env:TEMP 'klipin-check'
$failed = 0

if (Get-Process klipin -ErrorAction SilentlyContinue) { throw 'Клипин уже работает, сначала останови его: klipin stop' }

Add-Type -Namespace Klipin -Name Keys -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, System.UIntPtr extra);
'@

function Assert($ok, $text) {
  if ($ok) { Write-Host "  ok    $text" } else { Write-Host "  СБОЙ  $text"; $script:failed++ }
}

# F22, F23 и F24 нет на клавиатуре, поэтому нажатие никому не помешает.
function Send-SaveKey { Send-Key 0x87 0x76 }
function Send-MarkKey { Send-Key 0x86 0x6E }
function Send-Key($key, $scan) {
  [Klipin.Keys]::keybd_event($key, $scan, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 60
  [Klipin.Keys]::keybd_event($key, $scan, 2, [UIntPtr]::Zero)
}

function Start-Klipin($name, $options) {
  $folder = Join-Path $base $name
  if (Test-Path $folder) { Remove-Item $folder -Recurse }
  [void](New-Item -ItemType Directory -Force "$folder\clips")
  $settings = @{ folder = "$folder\clips"; clipSeconds = 8; memorySeconds = 20; saveKey = 'F24'; markKey = 'F23'; cs2Kills = $false; longestClipSeconds = 10; leadSeconds = 2; voiceApp = 'ffplay.exe'; desktopFps = 60; notices = $false; soundVolume = 0 }
  foreach ($key in $options.Keys) { $settings[$key] = $options[$key] }
  $settings | ConvertTo-Json | Set-Content "$folder\settings.json"
  $env:KLIPIN_HOME = $folder
  $process = Start-Process $klipin -PassThru
  [void]$process.Handle
  [pscustomobject]@{ Folder = $folder; Process = $process }
}

function Stop-Klipin($run) {
  & $klipin stop
  if (-not $run.Process.WaitForExit(5000)) { $run.Process.Kill($true) }
}

# Меняет настройки так же, как окно: файл и сигнал.
function Set-Options($run, $options) {
  $path = "$($run.Folder)\settings.json"
  $settings = Get-Content $path -Raw | ConvertFrom-Json -AsHashtable
  foreach ($key in $options.Keys) { $settings[$key] = $options[$key] }
  $settings | ConvertTo-Json | Set-Content $path
  & $klipin reload
}

function Get-RecordId { (Get-CimInstance Win32_Process -Filter "Name='klipin.exe'" | Where-Object CommandLine -match 'record').ProcessId }
function Get-Clips($run) { @(Get-ChildItem "$($run.Folder)\clips" -Recurse -Filter *.mp4 | Where-Object FullName -notmatch 'Черновики') }
function Get-Drafts($run) { @(Get-ChildItem "$($run.Folder)\clips\Черновики" -Recurse -Filter *.mp4 -ErrorAction SilentlyContinue) }
function Get-Length($file) { [double](ffprobe -v error -show_entries format=duration -of csv=p=0 $file) }

# Так сообщения шлёт сама CS2.
function Send-Kill($token, $kills, $round) {
  $body = @{
    auth = @{ token = $token }; provider = @{ steamid = '1' }; map = @{ name = 'de_dust2'; mode = 'competitive' }
    player = @{ steamid = '1'; state = @{ round_kills = $round }; match_stats = @{ kills = $kills } }
  } | ConvertTo-Json -Depth 5
  [void](Invoke-WebRequest 'http://127.0.0.1:47815' -Method Post -Body $body -TimeoutSec 3)
}

# Насколько тон громче соседних частот: так музыка на компе не путает проверку.
# Начало клипа пропускаем: новую программу Клипин замечает за 3 секунды.
function Get-TonePeak($file, $track) {
  $levels = 3000, 2850, 3150 | ForEach-Object {
    $out = ffmpeg -hide_banner -nostats -ss 4 -t 3 -i $file -map "0:a:$track" -af "bandpass=f=${_}:width_type=h:w=20,volumedetect" -f null NUL 2>&1
    [double]([regex]::Match(($out -join ' '), 'max_volume: (-?[\d.]+)').Groups[1].Value)
  }
  $levels[0] - [math]::Max($levels[1], $levels[2])
}

function Test-Clip($file) {
  $video = ffprobe -v error -select_streams v -show_entries stream=codec_name,has_b_frames -of csv=p=0 $file
  Assert ($video -like 'hevc,2*') "HEVC с B-кадрами ($video)"
  $errors = ffmpeg -v error -i $file -f null NUL 2>&1
  Assert (-not $errors) "играет без ошибок $errors"
  $times = ffprobe -v error -select_streams v -show_entries packet=pts_time -of csv=p=0 $file | ForEach-Object { [double]($_ -replace ',', '') } | Sort-Object
  $gaps = 0
  for ($i = 1; $i -lt $times.Count; $i++) { $gaps += [math]::Max(0, [math]::Round(($times[$i] - $times[$i - 1]) * 60) - 1) }
  Assert ($gaps -le $times.Count * 0.02) "кадров $($times.Count), пропущено $gaps"
  $channels = (ffprobe -v error -select_streams a -show_entries stream=channels -of csv=p=0 $file) -join ' '
  Assert ($channels -eq '2 1 2') "дорожки: игра, микрофон, разговоры ($channels)"
}

try {
  Write-Host 'Драйвер, клавиша и сторож'
  $run = Start-Klipin 'driver' @{}
  Start-Sleep 2
  $tone = Start-Process ffplay -ArgumentList '-nodisp', '-autoexit', '-loglevel', 'quiet', '-volume', '5', '-f', 'lavfi', '-i', 'sine=frequency=3000:duration=12' -WindowStyle Hidden -PassThru
  Start-Sleep 9
  Send-SaveKey
  Start-Sleep 3
  $clips = Get-Clips $run
  Assert ($clips.Count -eq 1) 'по клавише появился один клип'
  if ($clips) {
    Test-Clip $clips[0].FullName
    $voice = Get-TonePeak $clips[0].FullName 2; $game = Get-TonePeak $clips[0].FullName 0
    Assert ($voice -gt 10 -and $game -lt 6) "голос только на своей дорожке (выделяется на $voice дБ, в игре на $game дБ)"
  }
  $before = Get-RecordId
  Stop-Process -Id $before -Force
  Start-Sleep 4
  $after = Get-RecordId
  Assert ($after -and $after -ne $before) 'упавшая запись поднялась сама'
  Stop-Klipin $run
  Assert (-not (Get-Process klipin -ErrorAction SilentlyContinue)) 'остановился целиком'
  Get-Content "$($run.Folder)\klipin.log" | ForEach-Object { "        $_" }

  Write-Host 'Запасной захват Windows'
  $run = Start-Klipin 'windows' @{ driverCapture = $false }
  Start-Sleep 7
  Send-SaveKey
  Start-Sleep 2
  $clips = Get-Clips $run
  Assert ($clips.Count -eq 1) 'клип появился'
  if ($clips) { Test-Clip $clips[0].FullName }
  Send-SaveKey
  Start-Sleep -Milliseconds 100
  Stop-Klipin $run
  Assert ((Get-Clips $run).Count -eq 2) 'остановка сразу после клавиши не съела клип'
  Get-Content "$($run.Folder)\klipin.log" | ForEach-Object { "        $_" }
  Write-Host 'Настройки на ходу и пауза'
  $run = Start-Klipin 'settings' @{}
  Start-Sleep 5
  $record = Get-RecordId
  Set-Options $run @{ folder = "$($run.Folder)\clips\новая"; splitByGame = $false; nameTemplate = 'клип {дата}'; saveKey = 'F22' }
  Start-Sleep 1
  Send-Key 0x85 0x6D
  Start-Sleep 4
  Send-Key 0x85 0x6D
  Start-Sleep 2
  Send-Key 0x85 0x6D
  Send-Key 0x85 0x6D
  Start-Sleep 2
  $made = Get-ChildItem "$($run.Folder)\clips\новая" -Filter *.mp4 | Sort-Object LastWriteTime
  $names = $made.Name -join ', '
  Assert ($names -match '^клип [\d.]+\.mp4, клип [\d.]+ \(2\)\.mp4') "новые папка, имя и клавиша без перезапуска ($names)"
  # Обычная длина 8 секунд, между нажатиями прошло 4, до двух добавляет опорный кадр.
  $second = Get-Length $made[1].FullName
  Assert ($second -gt 3 -and $second -lt 6.8) "второй клип начался там, где кончился первый: $second с"
  Assert ($made.Count -eq 3) 'два нажатия подряд дали один клип, а не пустышку'
  Assert ((Get-RecordId) -eq $record) 'запись при этом не прервалась'
  Set-Options $run @{ quality = 27 }
  Start-Sleep 3
  $restarted = Get-RecordId
  Assert ($restarted -and $restarted -ne $record) 'новое качество начало запись заново'
  & $klipin pause
  Start-Sleep 3
  Assert (-not (Get-RecordId) -and -not $run.Process.HasExited) 'на паузе запись стоит, сторож жив'
  & $klipin resume
  Start-Sleep 3
  Assert ([bool](Get-RecordId)) 'после паузы запись идёт'
  & $klipin pause
  & $klipin resume
  Start-Sleep 5
  Assert ([bool](Get-RecordId) -and -not $run.Process.HasExited) 'быстрые пауза и продолжение не закрыли программу'
  & $klipin pause
  Start-Sleep 2
  Stop-Klipin $run
  Assert (-not (Get-Process klipin -ErrorAction SilentlyContinue)) 'остановился и с паузы'
  Get-Content "$($run.Folder)\klipin.log" | ForEach-Object { "        $_" }

  Write-Host 'Метки и убийства'
  $run = Start-Klipin 'marks' @{ clipSeconds = 5; longestClipSeconds = 12; memorySeconds = 22; cs2Kills = $true }
  Start-Sleep 4
  $token = Get-Content "$($run.Folder)\cs2-token"
  Send-Kill $token 0 0
  Send-MarkKey
  $marked = Get-Date
  Start-Sleep 14
  $spool = @(Get-ChildItem "$($run.Folder)\clips" -Force -Filter .klipin-*.tmp)
  Start-Sleep 13
  $spool += @(Get-ChildItem "$($run.Folder)\clips" -Force -Filter .klipin-*.tmp)
  Assert ($spool.Count -ge 1) 'старое за меткой ушло на диск'
  $expected = ((Get-Date) - $marked).TotalSeconds + 2
  Send-SaveKey
  Start-Sleep 3
  $clips = Get-Clips $run
  $length = if ($clips) { Get-Length $clips[0].FullName }
  Assert ([math]::Abs($length - $expected) -lt 3) "клип начинается до метки: $length с, ждали около $([math]::Round($expected))"
  if ($clips) { Test-Clip $clips[0].FullName }
  1..4 | ForEach-Object { Send-Kill $token $_ $_; Start-Sleep -Milliseconds 1500 }
  Send-SaveKey
  Start-Sleep 2
  $second = Get-Clips $run | Sort-Object LastWriteTime | Select-Object -Last 1
  $length = Get-Length $second.FullName
  Assert ($length -gt 7 -and $length -lt 14.5) "убийства раздвинули обычный клип с 5 до $length с"
  1..4 | ForEach-Object { Send-Kill $token (4 + $_) $_; Start-Sleep -Milliseconds 300 }
  Stop-Klipin $run
  Assert ((Get-Drafts $run).Count -eq 1) 'четыре убийства без сохранения попали в черновики'
  Assert (-not (Get-ChildItem "$($run.Folder)\clips" -Force -Filter .klipin-*.tmp)) 'временный файл исчез'
  Get-Content "$($run.Folder)\klipin.log" | ForEach-Object { "        $_" }
} finally {
  # Проверка кладёт в CS2 файл со своим ключом. Установленный Клипин при запуске положит свой.
  Start-Process $klipin -ArgumentList 'cs2', 'off' -Wait
  Remove-Item Env:KLIPIN_HOME -ErrorAction SilentlyContinue
  if ($tone -and -not $tone.HasExited) { $tone.Kill() }
  Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
}
if ($failed) { Write-Host "Сбоев: $failed. Файлы остались в $base"; exit 1 }
Remove-Item $base -Recurse
Write-Host 'Всё в порядке'
