# Сколько FPS запись отнимает у CS2: пять прогонов карты замера, запись включается сама.
# Порядок «без, с, с, без» гасит нагрев и разгон кэша; первый прогон не считается.
param(
  [string]$ConsoleLog,
  [switch]$NoLaunch,
  [int]$TimeoutMinutes = 40
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$klipin = Join-Path $root 'target\release\klipin.exe'
$runs = @(
  @{ Name = 'прогрев'; Record = $false; Counts = $false }
  @{ Name = 'без записи'; Record = $false; Counts = $true }
  @{ Name = 'с записью'; Record = $true; Counts = $true }
  @{ Name = 'с записью'; Record = $true; Counts = $true }
  @{ Name = 'без записи'; Record = $false; Counts = $true }
)
$recorder = $null

function Get-ConsoleLogs {
  if ($ConsoleLog) { return @($ConsoleLog) }
  $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam').SteamPath
  Select-String -Path "$steam\steamapps\libraryfolders.vdf" -Pattern '"path"\s+"(.+)"' |
    ForEach-Object { $_.Matches[0].Groups[1].Value -replace '\\\\', '\' } |
    ForEach-Object { "$_\steamapps\common\Counter-Strike Global Offensive\game\csgo" } |
    Where-Object { Test-Path $_ } | ForEach-Object { "$_\console.log" }
}

# CS2 держит файл открытым, поэтому читаем с общим доступом и с места, где остановились.
# Место считаем в байтах: лог не весь в UTF-8, и счёт по буквам сбивается.
function Read-NewText($path, $offsets) {
  if (-not (Test-Path $path)) { return '' }
  $stream = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite, Delete')
  try {
    if ($offsets[$path] -gt $stream.Length) { $offsets[$path] = 0L }
    [void]$stream.Seek($offsets[$path], 'Begin')
    $memory = [IO.MemoryStream]::new()
    $stream.CopyTo($memory)
    $bytes = $memory.ToArray()
    $length = [Array]::LastIndexOf($bytes, [byte]10) + 1
    $offsets[$path] += $length
    return [Text.Encoding]::UTF8.GetString($bytes, 0, $length)
  } finally { $stream.Dispose() }
}

# Своя папка настроек: замер не трогает клипы и настройки владельца.
function Start-Recorder {
  $env:KLIPIN_HOME = $out
  $process = Start-Process $klipin -PassThru
  [void]$process.Handle
  Start-Sleep 3
  $record = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($process.Id)"
  if (-not $record) { throw "Запись не запустилась, смотри $out\klipin.log" }
  Get-Process -Id $record.ProcessId
}

function Stop-Recorder {
  if (-not (Get-Process klipin -ErrorAction SilentlyContinue)) { return }
  & $klipin stop
  Start-Sleep 2
  Get-Process klipin -ErrorAction SilentlyContinue | Stop-Process -Force
}

function Get-Mean($rows, $name, $field) {
  ($rows | Where-Object { $_.Counts -and $_.Run -eq $name } | Measure-Object $field -Average).Average
}

if (-not (Test-Path $klipin)) { throw 'Нет сборки: cargo build --release' }
if (Get-Process nvsphelper64 -ErrorAction SilentlyContinue) {
  throw 'Работает Instant Replay от NVIDIA. Выключи его в NVIDIA App и запусти замер ещё раз.'
}
if (-not $NoLaunch -and (Get-Process cs2 -ErrorAction SilentlyContinue)) {
  throw 'CS2 уже запущена. Закрой её: замер запустит игру сам.'
}

# Установленный Клипин на время замера останавливаем и потом возвращаем.
$installed = (Get-Process klipin -ErrorAction SilentlyContinue | Select-Object -First 1).Path
if ($installed) { Stop-Recorder }

$logs = @(Get-ConsoleLogs)
$offsets = @{}
foreach ($log in $logs) { $offsets[$log] = if (Test-Path $log) { (Get-Item $log).Length } else { 0L } }
$out = Join-Path $root "probe\$(Get-Date -Format 'yyyy-MM-dd_HH-mm-ss')"
[void](New-Item -ItemType Directory -Force $out)
if (-not $NoLaunch) {
  $steamExe = (Get-ItemProperty 'HKCU:\Software\Valve\Steam').SteamExe
  Start-Process $steamExe -ArgumentList '-applaunch', '730', '-condebug'
}

$rows = @()
try {
  for ($i = 0; $i -lt $runs.Count; $i++) {
    $run = $runs[$i]
    if ($run.Record -and -not $recorder) {
      $recorder = Start-Recorder
      [Console]::Beep(660, 150); [Console]::Beep(880, 200)
    } elseif (-not $run.Record -and $recorder) {
      Stop-Recorder; $recorder = $null
      [Console]::Beep(440, 300)
    }
    Write-Host "`n[$($i + 1) из $($runs.Count)] $($run.Name). Запусти карту CS2 FPS BENCHMARK и дождись конца."
    $deadline = (Get-Date).AddMinutes($TimeoutMinutes)
    $result = $null
    while (-not $result) {
      if ((Get-Date) -gt $deadline) { throw 'Долго нет результата, замер остановлен.' }
      if ($recorder -and $recorder.HasExited) { throw 'Запись остановилась посреди замера, смотри klipin.log.' }
      Start-Sleep 1
      foreach ($log in $logs) {
        $found = [regex]::Matches((Read-NewText $log $offsets), 'FPS:\s*Avg=([\d.]+),\s*P1=([\d.]+)')
        if ($found.Count) { $result = $found[$found.Count - 1] }
      }
    }
    $number = { param($text) [double]::Parse($text, [Globalization.CultureInfo]::InvariantCulture) }
    $row = [pscustomobject]@{
      Run = $run.Name; Counts = $run.Counts
      Avg = & $number $result.Groups[1].Value; P1 = & $number $result.Groups[2].Value
      RecorderCpuSeconds = if ($recorder) { $recorder.Refresh(); [math]::Round($recorder.TotalProcessorTime.TotalSeconds, 1) }
      RecorderMB = if ($recorder) { [int]($recorder.WorkingSet64 / 1MB) }
    }
    $rows += $row
    $rows | Export-Csv (Join-Path $out 'fps.csv') -Encoding utf8
    Write-Host "    средний FPS $($row.Avg), в худшие моменты $($row.P1)"
    [Console]::Beep(990, 120)
  }
} finally {
  Stop-Recorder
  Remove-Item Env:KLIPIN_HOME -ErrorAction SilentlyContinue
  if ($installed) { Start-Process $installed }
}

Write-Host "`nИтог:"
foreach ($field in 'Avg', 'P1') {
  $off = Get-Mean $rows 'без записи' $field; $on = Get-Mean $rows 'с записью' $field
  $title = if ($field -eq 'Avg') { 'средний FPS' } else { 'худшие моменты' }
  Write-Host ("  {0}: без записи {1:N1}, с записью {2:N1}, разница {3:N1}%" -f $title, $off, $on, (($on - $off) / $off * 100))
}
Write-Host "Готово, CS2 можно закрывать. Цифры лежат в $out"
