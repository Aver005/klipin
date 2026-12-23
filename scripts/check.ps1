# Живая проверка программы в отдельной папке: клавиша, клип, дорожки, сторож, запасной захват.
# Настоящие настройки и клипы не трогает. Нужны ffmpeg и ffplay, вместо Discord звучит ffplay.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$base = Join-Path $env:TEMP 'klipin-check'
$failed = 0

if (Get-Process klipin -ErrorAction SilentlyContinue) { throw 'Клипин уже работает, сначала останови его: klipin stop' }

Add-Type -Namespace Klipin -Name Keys -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, System.UIntPtr extra);
'@

function Assert($ok, $text) {
  if ($ok) { Write-Host "  ok    $text" } else { Write-Host "  СБОЙ  $text"; $script:failed++ }
}

# F24 нет на клавиатуре, поэтому нажатие никому не помешает.
function Send-SaveKey {
  $key = 0x87; $scan = 0x76
  [Klipin.Keys]::keybd_event($key, $scan, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 60
  [Klipin.Keys]::keybd_event($key, $scan, 2, [UIntPtr]::Zero)
}

function Start-Klipin($name, $options) {
  $folder = Join-Path $base $name
  if (Test-Path $folder) { Remove-Item $folder -Recurse }
  [void](New-Item -ItemType Directory -Force "$folder\clips")
  $settings = @{ folder = "$folder\clips"; clipSeconds = 8; memorySeconds = 20; saveKey = 'F24'; voiceApp = 'ffplay.exe'; desktopFps = 60 }
  foreach ($key in $options.Keys) { $settings[$key] = $options[$key] }
  $settings | ConvertTo-Json | Set-Content "$folder\settings.json"
  $env:KLIPIN_HOME = $folder
  $process = Start-Process (Join-Path $root 'target\release\klipin.exe') -PassThru
  [void]$process.Handle
  [pscustomobject]@{ Folder = $folder; Process = $process }
}

function Stop-Klipin($run) {
  & (Join-Path $root 'target\release\klipin.exe') stop
  if (-not $run.Process.WaitForExit(5000)) { $run.Process.Kill($true) }
}

function Get-RecordId { (Get-CimInstance Win32_Process -Filter "Name='klipin.exe'" | Where-Object CommandLine -match 'record').ProcessId }
function Get-Clips($run) { @(Get-ChildItem "$($run.Folder)\clips" -Recurse -Filter *.mp4) }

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
} finally {
  Remove-Item Env:KLIPIN_HOME -ErrorAction SilentlyContinue
  if ($tone -and -not $tone.HasExited) { $tone.Kill() }
  Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
}
if ($failed) { Write-Host "Сбоев: $failed. Файлы остались в $base"; exit 1 }
Remove-Item $base -Recurse
Write-Host 'Всё в порядке'
