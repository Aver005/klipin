# Сколько FPS запись отнимает у CS2: пять прогонов карты замера, запись включается сама.
# Порядок «без, с, с, без» гасит нагрев и разгон кэша; первый прогон не считается.
param(
  [string]$ConsoleLog,
  [string[]]$Audio = @('default_output', 'default_input'),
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
function Read-NewText($path, $offsets) {
  if (-not (Test-Path $path)) { return '' }
  $stream = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite, Delete')
  try {
    if ($offsets[$path] -gt $stream.Length) { $offsets[$path] = 0L }
    [void]$stream.Seek($offsets[$path], 'Begin')
    $text = [IO.StreamReader]::new($stream).ReadToEnd()
    $lastLine = $text.LastIndexOf("`n") + 1
    $text = $text.Substring(0, $lastLine)
    $offsets[$path] += [Text.Encoding]::UTF8.GetByteCount($text)
    return $text
  } finally { $stream.Dispose() }
}

function Start-Recorder($log) {
  $sources = $Audio | ForEach-Object { '-a', $_ }
  $options = @('-w', 'screen', '-f', '60', '-k', 'hevc', '-r', '300', '-v', 'yes', '-capture', 'nvfbc') + $sources
  $process = Start-Process $klipin -ArgumentList $options -WindowStyle Hidden -PassThru -RedirectStandardError $log
  [void]$process.Handle
  Start-Sleep 2
  if ($process.HasExited) { throw "Запись не запустилась: $(Get-Content $log -Raw)" }
  $process
}

function Stop-Recorder($process) {
  if (-not $process -or $process.HasExited) { return }
  & $klipin stop
  if (-not $process.WaitForExit(5000)) { $process.Kill() }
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
      $recorder = Start-Recorder (Join-Path $out 'recorder.log')
      [Console]::Beep(660, 150); [Console]::Beep(880, 200)
    } elseif (-not $run.Record -and $recorder) {
      Stop-Recorder $recorder; $recorder = $null
      [Console]::Beep(440, 300)
    }
    Write-Host "`n[$($i + 1) из $($runs.Count)] $($run.Name). Запусти карту CS2 FPS BENCHMARK и дождись конца."
    $deadline = (Get-Date).AddMinutes($TimeoutMinutes)
    $result = $null
    while (-not $result) {
      if ((Get-Date) -gt $deadline) { throw 'Долго нет результата, замер остановлен.' }
      if ($recorder -and $recorder.HasExited) { throw 'Запись остановилась посреди замера, смотри recorder.log.' }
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
} finally { Stop-Recorder $recorder }

Write-Host "`nИтог:"
foreach ($field in 'Avg', 'P1') {
  $off = Get-Mean $rows 'без записи' $field; $on = Get-Mean $rows 'с записью' $field
  $title = if ($field -eq 'Avg') { 'средний FPS' } else { 'худшие моменты' }
  Write-Host ("  {0}: без записи {1:N1}, с записью {2:N1}, разница {3:N1}%" -f $title, $off, $on, (($on - $off) / $off * 100))
}
Write-Host "Готово, CS2 можно закрывать. Цифры лежат в $out"
