# The game's own graphics quality, for weaker PCs: draw distance.
#
#   full         the title's own level of detail
#   balanced     VICTORY_LOD_SCALE=0.75
#   performance  VICTORY_LOD_SCALE=0.5: the closest detail distance
#
# The console build does not take these from its settings file: it fills the
# settings it applies from its own preset (lodScale 1.0, whatever
# <data_dir>\<title id>\storage\settings\settings.xml says), so writing lower
# values there changed nothing. VICTORY_LOD_SCALE patches the one load that
# hands lodScale to the renderer (crates\victory-loader\src\lod.rs). Grass
# (grassLod), shadows and reflections have no switch yet: where the title
# reads them was not found.
#
# Earlier versions of this script wrote lower values into settings.xml and
# kept the title's own in settings.xml.x2win-full; Set-GameQuality puts those
# back (the backup stays).
#
# Dot-source it and call Get-GameQualityEnv / Set-GameQuality, or run it:
#   scripts\quality.ps1 -Level performance     (prints the switches)
param([ValidateSet('full', 'balanced', 'performance')][string]$Level)

$QualityEnv = [ordered]@{
    full        = [ordered]@{}
    balanced    = [ordered]@{ VICTORY_LOD_SCALE = '0.75' }
    performance = [ordered]@{ VICTORY_LOD_SCALE = '0.5' }
}

# The VICTORY_* switches of a level (none for full or an unknown level).
function Get-GameQualityEnv([string]$Quality) {
    $s = @{}
    if ($Quality -and $QualityEnv.Contains($Quality)) {
        foreach ($k in $QualityEnv[$Quality].Keys) { $s[$k] = $QualityEnv[$Quality][$k] }
    }
    $s
}

# The data folder: VICTORY_DATA_DIR, else victory.toml's data_dir, else the default.
function Get-VictoryDataDir([string]$Root) {
    if ($env:VICTORY_DATA_DIR) { return $env:VICTORY_DATA_DIR }
    $toml = if ($env:VICTORY_CONFIG) { $env:VICTORY_CONFIG } else { Join-Path $Root 'victory.toml' }
    if (Test-Path $toml) {
        foreach ($line in Get-Content $toml) {
            if ($line -match "^\s*data_dir\s*=\s*['""](.+)['""]") { return $Matches[1] }
        }
    }
    Join-Path $env:LOCALAPPDATA 'victory\data'
}

# Sets one <name value="..." /> line; returns the text unchanged if it is absent.
function Set-SettingValue([string]$Text, [string]$Name, [string]$Value) {
    $pattern = '(<' + [regex]::Escape($Name) + '\s+value=")[^"]*(")'
    [regex]::Replace($Text, $pattern, { param($m) $m.Groups[1].Value + $Value + $m.Groups[2].Value })
}

function Get-SettingValue([string]$Text, [string]$Name) {
    $m = [regex]::Match($Text, '<' + [regex]::Escape($Name) + '\s+value="([^"]*)"')
    if ($m.Success) { $m.Groups[1].Value } else { $null }
}

# The advancedGraphics values earlier versions of this script changed.
$WrittenBefore = 'lodScale', 'grassLod', 'decorationResolutionShift', 'shadowParticleShadows', 'rtDynamicShadows',
    'shadowLongShadows', 'waterReflectionSSR', 'waterReflectionResX', 'waterReflectionResY', 'ssroSampleCount', 'motionBlur'

# Puts the title's own values back into every settings.xml that earlier
# versions changed (those with a settings.xml.x2win-full beside them). The
# level itself goes through Get-GameQualityEnv; $Quality is only said.
function Set-GameQuality([string]$Quality, [string]$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path) {
    $data = Get-VictoryDataDir $Root
    if (-not (Test-Path $data)) { return }
    $files = Get-ChildItem -Path $data -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'storage\settings\settings.xml' } |
        Where-Object { (Test-Path $_) -and (Test-Path "$_.x2win-full") }
    foreach ($file in $files) {
        $text = [IO.File]::ReadAllText($file)
        $original = [IO.File]::ReadAllText("$file.x2win-full")
        $put = $text
        foreach ($k in $WrittenBefore) {
            $v = Get-SettingValue $original $k
            if ($null -ne $v) { $put = Set-SettingValue $put $k $v }
        }
        if ($put -ne $text) {
            [IO.File]::WriteAllText($file, $put, (New-Object System.Text.UTF8Encoding $false))
            Write-Host "Game settings: the title's own values put back ($file)"
        }
    }
    if ($Quality) {
        $envs = Get-GameQualityEnv $Quality
        $said = if ($envs.Count) { ($envs.Keys | ForEach-Object { "$_=$($envs[$_])" }) -join ' ' } else { "the title's own" }
        Write-Host "Game quality: $Quality ($said)"
    }
}

if ($Level) {
    $envs = Get-GameQualityEnv $Level
    foreach ($k in $envs.Keys) { "$k=$($envs[$k])" }
}
