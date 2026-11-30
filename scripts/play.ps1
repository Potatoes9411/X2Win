# Starts the title with the settings this fork is played with (README.md, "How to run it").
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Fsr4K        PC FidelityFX at 3840x2160 (quality, balanced or performance): FSR 4.1.2 where AMD's SDK offers it for the card, FSR 3.1 otherwise
# -Console      auto (the default: series-s under 48 GB of RAM), series-x (sharper) or series-s (1080p, less memory)
# -Quality      the game's detail distance (scripts\quality.ps1): auto (the default: performance on NVIDIA or
#               under 48 GB of RAM, else full), full, balanced (VICTORY_LOD_SCALE=0.75) or performance
#               (VICTORY_LOD_SCALE=0.5: closer detail distance, fewer draws a frame)
# -Tuning       auto (the default): settings for this PC's card and RAM (scripts\detect.ps1); none: the fork's own
# -Build        target\diag (the default, the build all measurements are of) or target\release
#               Light DRED is requested by default for diag and requires --features diagnostics.
# -More         other settings: -More @{VICTORY_PANEL='1'}
# -SettingsFile the launcher's settings (launcher.ini: GameExe=, Console=, Tuning=, RayTracing=1, Safe=1,
#               Fsr4K=, Build=, Quality=, and VICTORY_*= lines); parameters given here win over it
# -Log          the run's log to this file instead of the window
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
param(
    [string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [ValidateSet('quality', 'balanced', 'performance')][string]$Fsr4K,
    [ValidateSet('auto', 'series-x', 'series-s')][string]$Console = 'auto',
    [ValidateSet('auto', 'full', 'balanced', 'performance')][string]$Quality = 'auto',
    [ValidateSet('auto', 'none')][string]$Tuning = 'auto',
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{},
    [string]$SettingsFile,
    [string]$Log
)
if ($SettingsFile -and (Test-Path $SettingsFile)) {
    $file = @{}
    foreach ($line in Get-Content $SettingsFile) {
        if ($line -match '^\s*([A-Za-z0-9_]+)\s*=\s*(.*?)\s*$') { $file[$Matches[1]] = $Matches[2] }
    }
    if (-not $Exe -and $file.GameExe) { $Exe = $file.GameExe }
    if (-not $PSBoundParameters.ContainsKey('Console') -and $file.Console) { $Console = $file.Console }
    if (-not $PSBoundParameters.ContainsKey('Quality') -and $file.Quality) { $Quality = $file.Quality }
    if (-not $PSBoundParameters.ContainsKey('Tuning') -and $file.Tuning) { $Tuning = $file.Tuning }
    if (-not $PSBoundParameters.ContainsKey('Build') -and $file.Build) { $Build = $file.Build }
    if (-not $Fsr4K -and $file.Fsr4K -and $file.Fsr4K -ne 'off') { $Fsr4K = $file.Fsr4K }
    if ($file.RayTracing -eq '1') { $RayTracing = $true }
    if ($file.Safe -eq '1') { $Safe = $true }
    foreach ($k in $file.Keys) { if ($k -like 'VICTORY_*' -and -not $More.ContainsKey($k)) { $More[$k] = $file[$k] } }
}
if (-not $Exe) { Write-Host "No game: give -Exe or a settings file with GameExe=."; exit 1 }
$settings = @{
    VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_RELAY = '2'; VICTORY_WIDE_BACK = '1'; VICTORY_CARD_REHASH_RUNS = '1'
    VICTORY_JOIN_COPIES = '1'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_RELAY_COPY = '1'; VICTORY_CARD_STEPS = '2'
    VICTORY_INDIRECT_BATCH = '2'; VICTORY_MAP_THREADS = '1'; VICTORY_TITLE_PRIORITIES = '0'; VICTORY_CARD_AWAKE = '1'
    VICTORY_SHOW_AFTER = '1'; VICTORY_AMBIENT = '0.8'
}
if ($Build -eq 'diag') { $settings.VICTORY_D3D12_DRED = 'light' }
if ($Safe) {
    $settings.VICTORY_UNDER_WIDE = '0'; $settings.VICTORY_LAND_ECHO = '0'
} else {
    $settings.VICTORY_THIN = '1'; $settings.VICTORY_JOIN_PARTS = '8'; $settings.VICTORY_UPLOAD_AHEAD = '1'
}
if ($RayTracing) { $settings.VICTORY_BVH_BUILDER = '1' }
if ($Fsr4K) { $settings.VICTORY_FSR_4K = $Fsr4K.ToLowerInvariant() }
. (Join-Path $PSScriptRoot 'detect.ps1')
$pc = Get-PcInfo
$auto = Get-AutoSettings $pc
if ($Console -eq 'auto') { $Console = $auto.Console }
if ($Quality -eq 'auto') { $Quality = $auto.Quality }
if ($Tuning -eq 'auto') {
    foreach ($k in $auto.Keys) { if ($k -like 'VICTORY_*') { $settings[$k] = $auto[$k] } }
    Write-Host "This PC: $($pc.Gpu.Name) ($($pc.Gpu.VramGB) GB), $($pc.RamGB) GB of RAM: $($pc.Gpu.Vendor) settings, $Console"
}
# The game's detail distance: switches of the level (-More and launcher.ini's VICTORY_* lines win).
. (Join-Path $PSScriptRoot 'quality.ps1')
$qualityEnv = Get-GameQualityEnv $Quality
foreach ($k in $qualityEnv.Keys) { $settings[$k] = $qualityEnv[$k] }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }
# The emulator refuses FSR 4K outside Series X mode: drop it rather than not start.
if ($settings.VICTORY_FSR_4K -and $Console -ne 'series-x') {
    Write-Host "FSR 4K needs the Series X profile ($Console chosen): starting without FSR."
    $settings.Remove('VICTORY_FSR_4K')
}

$victory = Join-Path $PSScriptRoot "..\target\$Build\victory.exe"
if (-not (Test-Path $victory)) { Write-Host "No $victory. Build it first (README.md)."; exit 1 }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; exit 1 }
# (Other settings left over in this window go; where your files are stays.)
$paths = 'VICTORY_CONFIG', 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR', 'VICTORY_FIDELITYFX_DIR'
$inherited = @(Get-ChildItem Env:VICTORY_* | Where-Object { $_.Name -notin $paths })
foreach ($entry in $inherited) { Remove-Item "Env:$($entry.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$discarded = $inherited | Where-Object {
    $_.Name -notin $More.Keys -and -not $_.Value.Equals([Environment]::GetEnvironmentVariable($_.Name))
} | Sort-Object Name
if ($discarded) {
    Write-Host "Discarded inherited values for $($discarded.Name -join ', '). Use -More to pass them explicitly."
}
$Exe = (Resolve-Path $Exe).Path
# Settings files earlier versions lowered get the title's own values back
# (the console build ignored them); the level went in as switches above.
Set-GameQuality $Quality
Push-Location (Join-Path $PSScriptRoot '..')   # victory.toml is looked for here
try {
    if ($Log) {
        $p = Start-Process -FilePath $victory -ArgumentList 'run', "`"$Exe`"", '--execute', '--console', $Console `
            -RedirectStandardError $Log -RedirectStandardOutput "$Log.out" -NoNewWindow -PassThru -Wait
        exit $p.ExitCode
    }
    & $victory run $Exe --execute --console $Console
} finally { Pop-Location }
