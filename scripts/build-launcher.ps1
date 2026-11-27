# Builds the two launcher programs in the repository's folder:
#   X2Win Launcher.exe   the menu (play, settings, add to Steam, setup and update)
#   Play GTA VI.exe      starts the game directly with the saved settings
# Their icon, the menu's background and the Steam artwork are made from the
# pictures in YOUR copy of the game (xbs_splash.png): nothing of the game is
# in the repository, and launcher\art is git-ignored.
# The launcher is written in Rust (launcher\, egui); Setup installs Rust.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-launcher.ps1 [-GameDir <folder of your game>]
param([string]$GameDir)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

# The game's folder: given, or victory.toml's game_dir.
if (-not $GameDir) {
    $toml = Join-Path $root 'victory.toml'
    if (Test-Path $toml) {
        $line = Get-Content $toml | Where-Object { $_ -match "^\s*game_dir\s*=\s*['""](.+)['""]" } | Select-Object -First 1
        if ($line -match "^\s*game_dir\s*=\s*['""](.+)['""]") { $GameDir = $Matches[1] }
    }
}
if (-not $GameDir -or -not (Test-Path (Join-Path $GameDir 'xbs_splash.png'))) {
    throw "Your game's folder (with xbs_splash.png) was not found. Pass -GameDir or set game_dir in victory.toml."
}

$art = Join-Path $root 'launcher\art'
New-Item -ItemType Directory -Force $art | Out-Null
Add-Type -AssemblyName System.Drawing
$splash = [System.Drawing.Image]::FromFile((Join-Path $GameDir 'xbs_splash.png'))

# Draws the part $from of the splash into a new picture of $w x $h.
function Save-Crop([int]$w, [int]$h, [System.Drawing.Rectangle]$from, [string]$file) {
    $bmp = New-Object System.Drawing.Bitmap $w, $h
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.DrawImage($splash, (New-Object System.Drawing.Rectangle 0, 0, $w, $h), $from, [System.Drawing.GraphicsUnit]::Pixel)
    $g.Dispose()
    if ($file) { $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose(); return }
    $bmp
}
function New-Rect($x, $y, $w, $h) { New-Object System.Drawing.Rectangle $x, $y, $w, $h }

# The splash is 1920x1080 with the VI logo in the middle (about 590-1250 by 260-920).
$sx = $splash.Width / 1920.0; $sy = $splash.Height / 1080.0
function Get-SplashRect($x, $y, $w, $h) { New-Rect ([int]($x * $sx)) ([int]($y * $sy)) ([int]($w * $sx)) ([int]($h * $sy)) }
$splash.Save((Join-Path $art 'background.png'), [System.Drawing.Imaging.ImageFormat]::Png)
Save-Crop 600 900 (Get-SplashRect 560 0 720 1080) (Join-Path $art 'steam_portrait.png')
Save-Crop 920 430 (Get-SplashRect 0 91 1920 897) (Join-Path $art 'steam_wide.png')
Save-Crop 1920 620 (Get-SplashRect 0 230 1920 620) (Join-Path $art 'steam_hero.png')
Save-Crop 256 256 (Get-SplashRect 588 262 664 664) (Join-Path $art 'icon_256.png')
$logo = Join-Path $GameDir 'xbs_logo_480.png'
if (Test-Path $logo) { Copy-Item $logo (Join-Path $art 'logo.png') -Force }

# The icon: the VI logo at six sizes, each a PNG inside one .ico file.
$sizes = 256, 128, 64, 48, 32, 16
$pngs = foreach ($size in $sizes) {
    $bmp = Save-Crop $size $size (Get-SplashRect 588 262 664 664) $null
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}
$splash.Dispose()
$ico = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $ico
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $d = if ($sizes[$i] -ge 256) { 0 } else { $sizes[$i] }
    $w.Write([byte]$d); $w.Write([byte]$d); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $art 'icon.ico'), $ico.ToArray())

# The two programs: one Rust program, copied under two names. Named
# "Play GTA VI.exe", it starts the game straight away with no menu.
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) { $cargo = Get-Command (Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe') -ErrorAction SilentlyContinue }
if (-not $cargo) { throw 'Rust (cargo) was not found: run scripts\setup.ps1 first.' }
$crate = Join-Path $root 'launcher'
Get-Process 'X2Win Launcher', 'Play GTA VI' -ErrorAction SilentlyContinue | Stop-Process -Force
Push-Location $crate
try {
    & $cargo.Source build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Building the launcher failed.' }
} finally { Pop-Location }
$exe = Join-Path $crate 'target\release\x2win-launcher.exe'
foreach ($name in 'X2Win Launcher.exe', 'Play GTA VI.exe') {
    $out = Join-Path $root $name
    Copy-Item $exe $out -Force
    Write-Host "Built $out"
}
