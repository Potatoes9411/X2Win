# ztrx benchmark: a repeatable run of the opening cutscene.
#
# Starts the diagnostics build, presses Enter on the start screen (scripted,
# VICTORY_KEYS), waits for the first frame with 500 draws or more (the
# cutscene's first 3D frame), measures until -Frames more frames were
# presented (the same span of the cutscene every run, so a faster build is
# not judged on later, heavier scenes) or -Seconds passed, then ends the run
# and summarizes the frame-time lines of the log. Saves the log, a few
# frames (VICTORY_CAPTURE) and one row in results-frames.csv (results.csv
# holds the older runs of a fixed -Seconds).
#
# Compare runs of the same -Frames only, and run each setting more than once:
# the title's own timing varies from run to run.
#
#   powershell -ExecutionPolicy Bypass -File scripts\bench.ps1 -Game "<exe>" -Label base
#   powershell -ExecutionPolicy Bypass -File scripts\bench.ps1 -Game "<exe>" -Label relay -Env "VICTORY_RELAY=2"
param(
    [Parameter(Mandatory = $true)][string]$Game,
    [Parameter(Mandatory = $true)][string]$Label,
    [string]$Env = "",
    [int]$Frames = 100,
    [int]$Seconds = 600,
    [int]$StartTimeout = 300,
    [string]$Cache = "$env:LOCALAPPDATA\ztrx\cache",
    [string]$Data = "$env:LOCALAPPDATA\ztrx\data",
    [string]$Out = "$env:LOCALAPPDATA\ztrx\bench",
    [string]$Exe = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $Exe) { $Exe = Join-Path $root "..\target\diag\victory.exe" }
if (-not (Test-Path $Exe)) { throw "no diagnostics build at $Exe (cargo build --profile diag -p victory --features diagnostics)" }

# A run left over from before (a killed script) would share the card.
Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$dir = Join-Path $Out "$stamp-$Label"
New-Item -ItemType Directory -Force $dir, $Cache, $Data | Out-Null
$log = Join-Path $dir "victory.log"

# Settings of earlier runs must not leak into this one.
Get-ChildItem Env: | Where-Object Name -like "VICTORY_*" | ForEach-Object { Remove-Item "Env:$($_.Name)" }
$env:VICTORY_CACHE_DIR = $Cache
$env:VICTORY_DATA_DIR = $Data
$env:VICTORY_KEYS = "20:Enter,24:Enter,28:Enter"
$env:NO_COLOR = "1"
# Frames whose number is a power of two only: VICTORY_CAPTURE_WORLD saves
# every 8th frame and waits for the card for each, which slows the run.
$env:VICTORY_CAPTURE = $dir
foreach ($pair in ($Env -split ";" | Where-Object { $_ -match "=" })) {
    $name, $value = $pair -split "=", 2
    Set-Item "Env:$($name.Trim())" $value.Trim()
}

$process = Start-Process -FilePath $Exe -ArgumentList "run", "`"$Game`"", "--execute" `
    -RedirectStandardError $log -RedirectStandardOutput (Join-Path $dir "stdout.txt") -PassThru -WindowStyle Normal

# One frame-time line a second:
# "<time>Z  INFO victory_gpu::host: 0.5 fps, 1878.7 ms/frame (1169.7 preparing: copies 279.4 ms 174.3 MB,
#  textures 493.4 ms 38.9 MB; 362.9 on the GPU; 664.7 copying back 70.3 MB), 2894 draws/frame, dropped 760 ..."
$pattern = '^(\S+)Z\s+INFO victory_gpu::host: ([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) preparing: copies ([\d.]+) ms [\d.]+ MB, textures ([\d.]+) ms [\d.]+ MB; ([\d.]+) on the GPU; ([\d.]+) copying back [^)]*\), (\d+) draws/frame, dropped (\d+)'
function Read-Frames {
    if (-not (Test-Path $log)) { return @() }
    $lines = Get-Content $log -ErrorAction SilentlyContinue
    foreach ($line in $lines) {
        # Colour codes, if the log was written with them.
        $line = $line -replace '\x1b\[[0-9;]*m', ''
        if ($line -match $pattern) {
            [pscustomobject]@{
                Time = [datetime]::Parse($Matches[1]); Fps = [double]$Matches[2]; Ms = [double]$Matches[3]
                Preparing = [double]$Matches[4]; Copies = [double]$Matches[5]; Textures = [double]$Matches[6]
                Gpu = [double]$Matches[7]; Back = [double]$Matches[8]; Draws = [int]$Matches[9]; Dropped = [int]$Matches[10]
            }
        }
    }
}

$anchor = $null
$waited = 0
while (-not $anchor -and -not $process.HasExited -and $waited -lt $StartTimeout) {
    Start-Sleep 5
    $waited += 5
    $anchor = Read-Frames | Where-Object Draws -ge 500 | Select-Object -First 1
}
# Frames presented since the anchor: each line's rate over the time since
# the line before it (one line a second, so this is the count of the lines'
# frames, rounded).
function Count-Frames($window) {
    $n = 0.0
    $last = $anchor.Time
    foreach ($f in $window | Select-Object -Skip 1) {
        $n += $f.Fps * ($f.Time - $last).TotalSeconds
        $last = $f.Time
    }
    [pscustomobject]@{ Frames = $n; Last = $last }
}
if ($anchor) {
    Write-Host "cutscene reached after $waited s; measuring $Frames frames (at most $Seconds s)"
    $until = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $until -and -not $process.HasExited) {
        Start-Sleep 2
        $got = Count-Frames @(Read-Frames | Where-Object { $_.Time -ge $anchor.Time })
        if ($got.Frames -ge $Frames) { break }
    }
}
$crashed = $process.HasExited
if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force; Start-Sleep 2 }

if (-not $anchor) {
    Write-Host "no frame with 500 draws within $StartTimeout s (exited: $crashed); log: $log"
    exit 1
}
# The lines up to the one that reached -Frames.
$window = @()
$counted = 0.0
$last = $anchor.Time
foreach ($f in @(Read-Frames | Where-Object { $_.Time -ge $anchor.Time })) {
    if ($window.Count -gt 0) {
        if ($counted -ge $Frames) { break }
        $counted += $f.Fps * ($f.Time - $last).TotalSeconds
        $last = $f.Time
    }
    $window += $f
}
$span = ($last - $anchor.Time).TotalSeconds
$short = $counted -lt $Frames
$mean = { param($p) [math]::Round(($window | Measure-Object $p -Average).Average, 1) }
$sorted = $window.Ms | Sort-Object
$row = [pscustomobject]@{
    Run = (Split-Path -Leaf $dir); Label = $Label; Env = $Env; Seconds = [math]::Round($span)
    Frames = [math]::Round($counted); Fps = if ($span) { [math]::Round($counted / $span, 2) } else { 0 }
    MedianMs = $sorted[[int]($sorted.Count / 2)]
    Preparing = & $mean Preparing; Copies = & $mean Copies; Textures = & $mean Textures
    Gpu = & $mean Gpu; Back = & $mean Back; Draws = & $mean Draws; Dropped = & $mean Dropped
    EndedEarly = $crashed; Short = $short
}
$row | Format-List
$row | Export-Csv (Join-Path $Out "results-frames.csv") -Append -NoTypeInformation
Write-Host "log, frames and results: $dir"
