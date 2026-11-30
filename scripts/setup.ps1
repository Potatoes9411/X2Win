# X2Win setup: everything from a fresh download to a launcher on the desktop.
# Run it again any time to update (it pulls the newest code first).
#
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1 [-GameDir <folder of your game>] [-NoUpdate]
#
# 1. checks this PC (64-bit Windows, a CPU with AVX2, Git, Rust, the MSVC build tools)
#    and offers to install what is missing with winget;
# 2. asks for the folder of YOUR copy of the game and writes victory.toml;
# 3. pulls the newest code (unless -NoUpdate), builds the emulator; on a PC
#    with an NVIDIA card it also downloads and builds VIctory-NVIDIA (asked
#    first) into engines\victory-nvidia, which the launcher plays with there;
# 4. translates every shader ahead of time (a few minutes, once per update);
# 5. builds X2Win Launcher.exe and Play GTA VI.exe with the game's icon
#    (made from your own files), puts the launcher on the desktop and both
#    programs in the Start menu.
# Nothing of the game is downloaded or uploaded: you supply it.
param([string]$GameDir, [switch]$NoUpdate)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root
function Step($text) { Write-Host ""; Write-Host "== $text" -ForegroundColor Magenta }
function Ok($text) { Write-Host "   $text" -ForegroundColor Green }
function Warn($text) { Write-Host "   $text" -ForegroundColor Yellow }
function Ask($text) { (Read-Host "   $text [Y/n]") -notmatch '^[nN]' }
function Refresh-Path {
    $env:Path = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User') + ";$env:USERPROFILE\.cargo\bin"
}

Write-Host ""
Write-Host "  X2WIN SETUP  -  GTA VI (Xbox Series version) on PC" -ForegroundColor Magenta
Write-Host "  You need your own copy of the game. Not affiliated with Rockstar Games." -ForegroundColor DarkGray

Step "Checking this PC"
if (-not [Environment]::Is64BitOperatingSystem) { throw "64-bit Windows is needed." }
Add-Type -Namespace X2Win -Name Cpu -MemberDefinition '[DllImport("kernel32.dll")] public static extern bool IsProcessorFeaturePresent(uint f);'
if (-not [X2Win.Cpu]::IsProcessorFeaturePresent(40)) { throw "This CPU has no AVX2, which the emulator needs." }
Ok "64-bit Windows, CPU with AVX2"
. (Join-Path $PSScriptRoot 'detect.ps1')
$pc = Get-PcInfo
Ok "$($pc.Gpu.Name) ($($pc.Gpu.VramGB) GB), $($pc.RamGB) GB of RAM"
if ($pc.RamGB -lt 30) { Warn "Under 32 GB of RAM: expect it to be slow (the game uses 20 GB or more). Close other programs while playing." }
if ($pc.Gpu.VramGB -lt 8) { Warn "Under 8 GB of graphics memory: expect it to be slow." }

Refresh-Path
$winget = Get-Command winget -ErrorAction SilentlyContinue
function Need($command, $name, $id) {
    if (Get-Command $command -ErrorAction SilentlyContinue) { Ok "$name found"; return }
    Warn "$name is missing."
    if (-not $winget) { throw "Install $name, then run setup again." }
    if (-not (Ask "Install $name now with winget?")) { throw "$name is needed." }
    winget install --id $id -e --accept-package-agreements --accept-source-agreements
    Refresh-Path
    if (-not (Get-Command $command -ErrorAction SilentlyContinue)) { throw "$name was installed but is not found yet: open a new window and run setup again." }
}
Need git 'Git' 'Git.Git'
Need rustup 'Rust (rustup)' 'Rustlang.Rustup'
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$msvc = (Test-Path $vswhere) -and (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if ($msvc) { Ok "MSVC build tools found" } else {
    Warn "The MSVC build tools (C++ for Windows) are missing."
    if (-not $winget -or -not (Ask "Install the Visual Studio 2022 Build Tools with C++ now (a few GB)?")) { throw "The MSVC build tools are needed." }
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements `
        --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
}

Step "Your copy of the game"
$toml = Join-Path $root 'victory.toml'
if (-not $GameDir -and (Test-Path $toml)) {
    $line = Get-Content $toml | Where-Object { $_ -match "^\s*game_dir\s*=\s*['""](.+)['""]" } | Select-Object -First 1
    if ($line -match "^\s*game_dir\s*=\s*['""](.+)['""]") { $GameDir = $Matches[1] }
}
while (-not $GameDir -or -not (Test-Path (Join-Path $GameDir 'game_scarlett_master.exe'))) {
    if ($GameDir) { Warn "No game_scarlett_master.exe in $GameDir" }
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.FolderBrowserDialog
    $dialog.Description = 'Choose the folder of YOUR copy of the game (the one with game_scarlett_master.exe)'
    if ($dialog.ShowDialog() -ne 'OK') { throw "No game folder chosen." }
    $GameDir = $dialog.SelectedPath
}
$GameDir = (Resolve-Path $GameDir).Path
if ($GameDir.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { throw "Keep the game outside this folder ($root): the tools refuse it inside." }
Ok "Game: $GameDir"
$data = Join-Path $env:LOCALAPPDATA 'x2win'
if (-not (Test-Path $toml)) {
    @"
# Written by scripts\setup.ps1. Every path must be outside this repository.
[paths]
game_dir = '$GameDir'
cache_dir = '$data\cache'
data_dir = '$data\data'
test_titles = []
"@ | ForEach-Object { [IO.File]::WriteAllText($toml, $_, (New-Object Text.UTF8Encoding $false)) }
    Ok "victory.toml written (cache and saves in $data)"
} else {
    $lines = (Get-Content $toml) -replace "^\s*game_dir\s*=.*", "game_dir = '$GameDir'"
    # Without a byte-order mark: the emulator's TOML reader takes plain UTF-8.
    [IO.File]::WriteAllLines($toml, [string[]]$lines, (New-Object Text.UTF8Encoding $false))
    Ok "victory.toml kept (game_dir updated)"
}

if (-not $NoUpdate -and (Test-Path (Join-Path $root '.git'))) {
    Step "Getting the newest version"
    git pull --ff-only
    if ($LASTEXITCODE -ne 0) { Warn "Could not update (local changes?); building what is here." }
}

Step "Building the emulator (the first time takes 5-15 minutes)"
cargo build --locked --profile diag -p victory --features diagnostics
if ($LASTEXITCODE -ne 0) { throw "The build failed: see the messages above." }
Ok "Built target\diag\victory.exe"

$nvidiaEngineCommit = '63b902fe1720a5188ee79d94a88c8de0470f6349'   # the VIctory-NVIDIA version X2Win was tested with
# Where its source comes from: the original first, then X2Win's copy in case the original is taken down.
$nvidiaEngineSources = @('https://github.com/trustno1-coder/VIctory-NVIDIA', 'https://github.com/X2Win-scarlett/VIctory-NVIDIA')
if ($pc.Gpu.Vendor -eq 'nvidia') {
    Step "The NVIDIA engine (VIctory-NVIDIA: the launcher plays with it on NVIDIA cards)"
    $engine = Join-Path $root 'engines\victory-nvidia'
    # A deleted GitHub repo asks for a sign-in instead of saying it is gone: never ask, just fail and try the next.
    $env:GIT_TERMINAL_PROMPT = '0'
    $noLogin = @('-c', 'credential.helper=', '-c', 'credential.interactive=never')
    if (-not (Test-Path (Join-Path $engine '.git'))) {
        if (Ask "Download VIctory-NVIDIA's source (open source, GPL-3.0) and build it (5-15 minutes)?") {
            foreach ($src in $nvidiaEngineSources) {
                git @noLogin clone $src $engine
                if ($LASTEXITCODE -eq 0) { break }
                if (Test-Path $engine) { Remove-Item -Recurse -Force $engine }
                Warn "Could not download it from $src; trying the next place."
            }
            if (-not (Test-Path (Join-Path $engine '.git'))) { Warn "Could not download it anywhere: the launcher plays with X2Win's own." }
        }
    }
    if (Test-Path (Join-Path $engine '.git')) {
        if ((git -C $engine rev-parse HEAD) -ne $nvidiaEngineCommit) {
            # the tested version, from whichever place still has it
            foreach ($src in @('origin') + $nvidiaEngineSources) {
                git @noLogin -C $engine fetch --quiet $src $nvidiaEngineCommit 2>$null
                if ($LASTEXITCODE -eq 0) { break }
            }
            git -C $engine checkout --quiet $nvidiaEngineCommit
            if ($LASTEXITCODE -ne 0) { Warn "Could not switch it to the tested version; building what is there." }
        }
        Push-Location $engine
        try { cargo build --locked --profile diag -p victory --features diagnostics } finally { Pop-Location }
        if ($LASTEXITCODE -eq 0) { Ok "Built engines\victory-nvidia: the launcher plays with it here (Settings > Engine changes that)" }
        else { Warn "VIctory-NVIDIA did not build: the launcher plays with X2Win's own." }
    }
}

Step "Translating every shader ahead of time (a few minutes)"
& (Join-Path $root 'target\diag\victory.exe') shaders $GameDir
if ($LASTEXITCODE -ne 0) { Warn "Some shaders did not translate; the game makes them as it goes." }

Step "Building the launcher"
& (Join-Path $PSScriptRoot 'build-launcher.ps1') -GameDir $GameDir
# Shortcuts made by the launcher itself, with its app id (Windows needs it to
# pin the programs to the taskbar). The older "GTA VI (X2Win)" ones go.
foreach ($place in [Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs')) {
    Remove-Item (Join-Path $place 'GTA VI (X2Win).lnk') -ErrorAction SilentlyContinue
}
$p = Start-Process -FilePath (Join-Path $root 'X2Win Launcher.exe') -ArgumentList '--make-shortcuts' -Wait -PassThru
if ($p.ExitCode -eq 0) { Ok "'X2Win Launcher' on the desktop; 'Grand Theft Auto VI' and 'X2Win Launcher' in the Start menu" }
else { Warn "The shortcuts were not made (code $($p.ExitCode)): start 'X2Win Launcher.exe' from this folder." }

Write-Host ""
Write-Host "  All set. Start 'X2Win Launcher' from the desktop." -ForegroundColor Green
Write-Host "  In the launcher: Settings (automatic or custom), Add to Steam, Pin & Shortcuts, Setup & Update." -ForegroundColor Green
Write-Host "  The first time in the game stutters while your graphics driver builds its pipelines." -ForegroundColor DarkGray
