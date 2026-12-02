//! Starting the game with the engine for this PC: X2Win's own through
//! scripts\play.ps1, or Darner through its play-nvidia.ps1.

use crate::detect::{Detected, NO_WINDOW};
use crate::engine::{self, Engine, NvidiaStart};
use crate::settings::{Settings, data_dir, root};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};

pub fn logs() -> std::path::PathBuf {
    root().join("logs")
}

/// What was detected, kept in launcher.ini (Play GTA VI.exe has no time to
/// detect at every start): detected now if it is not there yet.
fn remember_pc(settings: &mut Settings) {
    if !settings.get("Vendor").is_empty() {
        return;
    }
    let d = Detected::run();
    settings.set("Vendor", d.vendor.as_str());
    settings.set("AutoConsole", d.auto("Console"));
}

/// Room the game wants before it starts, in GB: memory Windows can still
/// promise (RAM plus page file) and RAM that is free now. When the PC ran out
/// of either, the game crashed by writing to an empty address (Dec 2 logs).
const NEED_COMMIT_GB: f64 = 40.0;
const NEED_RAM_GB: f64 = 12.0;

/// Free (RAM, RAM plus page file) in GB.
fn free_memory() -> Option<(f64, f64)> {
    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatusEx {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
    }
    let mut m = MemoryStatusEx { length: std::mem::size_of::<MemoryStatusEx>() as u32, ..Default::default() };
    // SAFETY: a MEMORYSTATUSEX with its length set, alive across the call.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    Some((m.avail_phys as f64 / GB, m.avail_page_file as f64 / GB))
}

/// A warning to show before starting when the PC is short of memory.
pub fn memory_warning() -> Option<String> {
    let (ram, commit) = free_memory()?;
    memory_message(ram, commit)
}

fn memory_message(ram: f64, commit: f64) -> Option<String> {
    if ram >= NEED_RAM_GB && commit >= NEED_COMMIT_GB {
        return None;
    }
    Some(format!(
        "Your PC is low on memory ({ram:.0} GB of RAM free, {commit:.0} GB in all with the page file; the game wants about \
         {NEED_RAM_GB:.0} and {NEED_COMMIT_GB:.0}). It may crash. Close other programs or restart the PC first."
    ))
}

/// Starts the game; the child is the PowerShell that waits for it.
/// Returns it and the engine that plays.
pub fn start(settings: &mut Settings) -> Result<(Child, Engine), String> {
    let exe = settings.game_exe().ok_or(
        "Your game's game_scarlett_master.exe was not found. Choose it in Settings, or run Setup.",
    )?;
    remember_pc(settings);
    let (engine, _) = engine::resolve(settings);
    let build = if settings.get("Build").is_empty() { "diag".to_owned() } else { settings.get("Build").to_owned() };
    if engine == Engine::X2Win {
        let victory = root().join("target").join(&build).join("victory.exe");
        if !victory.is_file() {
            return Err(format!("The emulator is not built yet (target\\{build}\\victory.exe). Run Setup first."));
        }
    }
    settings.set("GameExe", exe.to_string_lossy());
    let stamp = timestamp();
    // The saves are copied aside before the other engine first plays them.
    let last = settings.get("LastEngine").to_owned();
    if !last.is_empty() && last != engine.key() {
        engine::back_up_saves(&stamp, engine).map_err(|e| format!("Could not copy your saves aside before changing engine: {e}"))?;
    }
    settings.set("LastEngine", engine.key());
    settings.save().map_err(|e| format!("Could not save launcher.ini: {e}"))?;
    std::fs::create_dir_all(logs()).ok();
    let log = logs().join(format!("{stamp}.log"));
    let child = match engine {
        Engine::X2Win => Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(root().join("scripts").join("play.ps1"))
            .arg("-SettingsFile")
            .arg(crate::settings::ini())
            .arg("-Log")
            .arg(&log)
            .current_dir(root())
            .creation_flags(NO_WINDOW)
            .spawn(),
        Engine::Nvidia => {
            let victory = engine::nvidia_exe(&build).ok_or("Darner is not built: run Setup & Update.")?;
            // The build that is there (release is used when diag is missing, and the other way round).
            let build = victory.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or(build);
            let command = engine::nvidia_command(&nvidia_start(settings, &exe, &build, &log));
            Command::new("powershell.exe")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command"])
                .arg(command)
                .current_dir(engine::nvidia_dir())
                .creation_flags(NO_WINDOW)
                .spawn()
        }
    };
    child.map(|c| (c, engine)).map_err(|e| format!("Could not start PowerShell: {e}"))
}

/// The launcher's settings as Darner's options. Its F1 menu's own saved
/// choices (darner-settings.txt) still win over these. Mouse and keyboard are
/// on (DARNER_MNK), with the keys the launcher's Controls page writes to its bindings.ini.
fn nvidia_start<'a>(s: &'a Settings, game: &'a std::path::Path, build: &'a str, log: &'a std::path::Path) -> NvidiaStart<'a> {
    let custom = s.custom();
    let console = if custom && !s.get("Console").is_empty() && s.get("Console") != "auto" { s.get("Console") } else { s.get("AutoConsole") };
    let mut more: Vec<(&'static str, String)> = vec![("DARNER_DATA_DIR", data_dir().to_string_lossy().to_string()), ("DARNER_MNK", "1".to_owned())];
    // The card: the one chosen in Settings, else the NVIDIA one.
    let card = s.get("VICTORY_D3D12_ADAPTER");
    if !card.is_empty() {
        more.push(("DARNER_ADAPTER", card.to_owned()));
    } else if s.get("Vendor") == "nvidia" {
        more.push(("DARNER_ADAPTER", "NVIDIA".to_owned()));
    }
    if custom && !s.get("VICTORY_AMBIENT").is_empty() {
        more.push(("DARNER_AMBIENT", s.get("VICTORY_AMBIENT").to_owned()));
    }
    let dlss = match s.get("NvDlss") {
        d @ ("dlaa" | "quality" | "balanced" | "performance") => d,
        _ => "off",
    };
    NvidiaStart {
        script: engine::nvidia_dir().join("scripts").join("play-foxhound.ps1"),
        game,
        build,
        series_s: console == "series-s",
        dlss,
        frame_gen: s.get("NvFrameGen").parse::<u32>().ok().filter(|n| (2..=6).contains(n)).unwrap_or(0),
        fps: if !s.get("VICTORY_FRAME_INTERVAL_MS").is_empty() { 60 } else { 30 },
        more,
        log,
    }
}

/// yyyyMMdd-HHmmss in local time, from the system clock (no extra crate).
fn timestamp() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        _dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        _ms: u16,
    }
    unsafe extern "system" {
        fn GetLocalTime(t: *mut SystemTime);
    }
    let mut t = SystemTime::default();
    // SAFETY: a plain out-structure of the documented layout.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_only_when_short_of_memory() {
        assert!(memory_message(16.0, 50.0).is_none());
        let low_commit = memory_message(16.0, 36.0).expect("Dec 2 crash state");
        assert!(low_commit.contains("16 GB of RAM free, 36 GB in all"), "{low_commit}");
        assert!(memory_message(5.0, 50.0).is_some());
    }

    #[test]
    fn reads_this_pc() {
        let (ram, commit) = free_memory().expect("GlobalMemoryStatusEx");
        assert!(ram > 0.0 && commit >= ram, "{ram} {commit}");
    }
}
