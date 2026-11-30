# What this PC has, and the settings that suit it. Dot-sourced by play.ps1
# and the launcher:  . scripts\detect.ps1; $pc = Get-PcInfo; $s = Get-AutoSettings $pc
#
# The profiles come from measurements in Belobug/VIctory-Belobug-AMD:
# - AMD (RX 7900 XTX, 64 GB): all five renderer ports on (README, about 22 fps).
# - NVIDIA (RTX 3080 10 GB, 32 GB; issue #346: 3-5 fps to 20-30 fps):
#   buffers not waited for resident, small buffers on the card, the pipeline
#   wait shortened, PORT_CBV and PORT_DESCRIPTORS left off (no hits on
#   NVIDIA's 1,000,000-view heap; 427,634 missed views).
#   PIPELINE_WAIT_MS is 150, not #346's 15: at 15 a cold pipeline cache
#   leaves cutscenes black with sound (comment by Miquella135 there).
# - Under 48 GB of RAM: the Series S profile and pressure on free RAM.

function Get-PcInfo {
    $gpus = @()
    $class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    foreach ($key in Get-ChildItem $class -ErrorAction SilentlyContinue) {
        $p = Get-ItemProperty $key.PSPath -ErrorAction SilentlyContinue
        if (-not $p.DriverDesc) { continue }
        $vram = 0
        $q = $p.'HardwareInformation.qwMemorySize'
        if ($q) { $vram = [uint64]$q }
        elseif ($p.'HardwareInformation.MemorySize') {
            $m = $p.'HardwareInformation.MemorySize'
            $vram = if ($m -is [byte[]]) { [uint64][BitConverter]::ToUInt32($m, 0) } else { [uint64]$m }
        }
        $name = [string]$p.DriverDesc
        $vendor = if ($name -match 'NVIDIA|GeForce|RTX|GTX') { 'nvidia' }
                  elseif ($name -match 'AMD|Radeon') { 'amd' }
                  elseif ($name -match 'Intel|Arc') { 'intel' } else { 'other' }
        $gpus += [pscustomobject]@{ Name = $name; Vendor = $vendor; VramGB = [math]::Round($vram / 1GB, 1) }
    }
    # The card with the most memory is the one the game should use (laptops
    # have a small integrated one beside it).
    $gpu = $gpus | Sort-Object VramGB -Descending | Select-Object -First 1
    Add-Type -AssemblyName Microsoft.VisualBasic
    $ram = (New-Object Microsoft.VisualBasic.Devices.ComputerInfo).TotalPhysicalMemory
    [pscustomobject]@{
        Gpu = $gpu
        Gpus = $gpus
        RamGB = [math]::Round($ram / 1GB, 1)
        Cores = [Environment]::ProcessorCount
    }
}

# Settings for $pc: a hashtable of VICTORY_* values plus 'Console' and 'Quality'
# (the game's own graphics level, scripts\quality.ps1).
function Get-AutoSettings($pc) {
    $s = @{}
    $vendor = if ($pc.Gpu) { $pc.Gpu.Vendor } else { 'other' }
    $vram = if ($pc.Gpu) { $pc.Gpu.VramGB } else { 0 }
    # The renderer ports that help everywhere.
    $s.VICTORY_PORT_CONSTANTS = '1'; $s.VICTORY_PORT_GUARD = '1'; $s.VICTORY_PORT_JOURNAL = '1'
    if ($vendor -eq 'nvidia') {
        $s.VICTORY_D3D12_ADAPTER = 'NVIDIA'
        $s.VICTORY_WAIT_RESIDENT = 'textures'
        $s.VICTORY_RESIDENCY = '1'
        $s.VICTORY_KEEP_FREED = '0'
        $s.VICTORY_CARD_BUFFERS_MIN_KB = '64'
        # About a fifth of the card for buffers kept there (2560 MB on 12 GB).
        $s.VICTORY_CARD_BUFFERS_MB = [string][math]::Max(1024, [math]::Min(4096, [int]($vram * 1024 / 5 / 256) * 256))
        $s.VICTORY_PIPELINE_WAIT_MS = '150'
        $s.VICTORY_PIPELINE_WORKERS = [string][math]::Max(2, [math]::Min(6, [int]($pc.Cores / 4)))
        $s.VICTORY_EARLY_TEXTURES_MS = '50'
        $s.VICTORY_TEXTURE_LOOK_MS = '500'
        $s.VICTORY_TEXTURE_STAGE_MB = '192'
        $s.VICTORY_BAKE_TEXTURES_MS = '4000'
        $s.VICTORY_AMBIENT = '0.95'
    } else {
        if ($vendor -eq 'amd') { $s.VICTORY_D3D12_ADAPTER = 'AMD' }
        $s.VICTORY_PORT_CBV = '1'; $s.VICTORY_PORT_DESCRIPTORS = '1'
    }
    if ($pc.RamGB -lt 48) {
        $s.Console = 'series-s'
        $s.VICTORY_PRESSURE_PHYSICAL = '1'
        $s.VICTORY_TEXTURE_KEEP_PERCENT = '75'
    } else {
        $s.Console = 'series-x'
    }
    # The game's detail distance (scripts\quality.ps1: VICTORY_LOD_SCALE=0.5 at
    # performance): fewer draws where a full city frame is too much, NVIDIA
    # cards and PCs under 48 GB. In run 20261126-235733 the frame time
    # followed the draws (4,500 a frame: 120 ms; 10,000: 225 ms).
    $s.Quality = if ($vendor -eq 'nvidia' -or $pc.RamGB -lt 48) { 'performance' } else { 'full' }
    $s
}

# Run directly (not dot-sourced): what was found and the settings, as
# key=value lines for the launcher.
if ($MyInvocation.InvocationName -ne '.') {
    $pc = Get-PcInfo
    "GPU=$($pc.Gpu.Name)"
    "VENDOR=$($pc.Gpu.Vendor)"
    "VRAM_GB=$($pc.Gpu.VramGB)"
    "RAM_GB=$($pc.RamGB)"
    "CORES=$($pc.Cores)"
    foreach ($g in $pc.Gpus) { "CARD=$($g.Name)" }
    $auto = Get-AutoSettings $pc
    foreach ($k in ($auto.Keys | Sort-Object)) { "$k=$($auto[$k])" }
}
