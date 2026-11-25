# ztrx profile: a CPU profile of the opening cutscene with samply.
#
# Starts the diagnostics build like scripts\bench.ps1 does, waits for the
# first frame with 500 draws or more, waits -Settle seconds more, then
# records -Seconds of every thread with samply (needs an elevated shell on
# Windows) and ends the run. Open the profile with: samply load <file>
#
#   powershell -ExecutionPolicy Bypass -File scripts\profile.ps1 -Game "<exe>" -Label base
param(
    [Parameter(Mandatory = $true)][string]$Game,
    [Parameter(Mandatory = $true)][string]$Label,
    [string]$Env = "",
    [int]$Seconds = 20,
    [int]$Settle = 30,
    [int]$StartTimeout = 300,
    [string]$Cache = "$env:LOCALAPPDATA\ztrx\cache",
    [string]$Data = "$env:LOCALAPPDATA\ztrx\data",
    [string]$Out = "$env:LOCALAPPDATA\ztrx\profile",
    [string]$Exe = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $Exe) { $Exe = Join-Path $root "..\target\diag\victory.exe" }
if (-not (Test-Path $Exe)) { throw "no diagnostics build at $Exe" }

# A run left over from before (a killed script) would share the card.
Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$dir = Join-Path $Out "$stamp-$Label"
New-Item -ItemType Directory -Force $dir, $Cache, $Data | Out-Null
$log = Join-Path $dir "victory.log"

Get-ChildItem Env: | Where-Object Name -like "VICTORY_*" | ForEach-Object { Remove-Item "Env:$($_.Name)" }
$env:VICTORY_CACHE_DIR = $Cache
$env:VICTORY_DATA_DIR = $Data
$env:VICTORY_KEYS = "20:Enter,24:Enter,28:Enter"
foreach ($pair in ($Env -split ";" | Where-Object { $_ -match "=" })) {
    $name, $value = $pair -split "=", 2
    Set-Item "Env:$($name.Trim())" $value.Trim()
}

$process = Start-Process -FilePath $Exe -ArgumentList "run", "`"$Game`"", "--execute" `
    -RedirectStandardError $log -RedirectStandardOutput (Join-Path $dir "stdout.txt") -PassThru -WindowStyle Normal

$reached = $false
$waited = 0
while (-not $reached -and -not $process.HasExited -and $waited -lt $StartTimeout) {
    Start-Sleep 5
    $waited += 5
    $reached = [bool](Select-String -Path $log -Pattern ', (\d{3,}) draws/frame' -ErrorAction SilentlyContinue |
        Where-Object { [int]$_.Matches[0].Groups[1].Value -ge 500 } | Select-Object -First 1)
}
if (-not $reached) {
    if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force }
    Write-Host "no frame with 500 draws within $StartTimeout s; log: $log"
    exit 1
}
Write-Host "cutscene reached after $waited s; settling $Settle s, then recording $Seconds s"
Start-Sleep $Settle
# The tools write progress to stderr: not an error, and the run must end.
$ErrorActionPreference = "Continue"
$profile = Join-Path $dir "profile.json.gz"
# Recorded with the Windows Performance Recorder (samply's own recording
# needs xperf, which is not part of Windows); samply reads the trace.
$etl = Join-Path $dir "trace.etl"
& wpr -start CPU -filemode 2>&1 | Out-File (Join-Path $dir "wpr.txt")
Start-Sleep $Seconds
& wpr -stop $etl 2>&1 | Out-File -Append (Join-Path $dir "wpr.txt")
$victoryPid = $process.Id
if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force; Start-Sleep 2 }
& samply import $etl -s --unstable-presymbolicate -o $profile 2>&1 | Out-File (Join-Path $dir "samply.txt")
Write-Host "victory pid: $victoryPid"
Write-Host "profile: $profile"
