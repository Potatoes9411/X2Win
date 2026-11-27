//! Starting the game: scripts\play.ps1 with the saved settings and a log.

use crate::detect::NO_WINDOW;
use crate::settings::{Settings, root};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};

pub fn logs() -> std::path::PathBuf {
    root().join("logs")
}

/// Starts the game; the child is the PowerShell that waits for it.
pub fn start(settings: &mut Settings) -> Result<Child, String> {
    let exe = settings.game_exe().ok_or(
        "Your game's game_scarlett_master.exe was not found. Choose it in Settings, or run Setup.",
    )?;
    let build = if settings.get("Build").is_empty() { "diag" } else { settings.get("Build") };
    let victory = root().join("target").join(build).join("victory.exe");
    if !victory.is_file() {
        return Err(format!("The emulator is not built yet (target\\{build}\\victory.exe). Run Setup first."));
    }
    settings.set("GameExe", exe.to_string_lossy());
    settings.save().map_err(|e| format!("Could not save launcher.ini: {e}"))?;
    std::fs::create_dir_all(logs()).ok();
    let stamp = timestamp();
    let log = logs().join(format!("{stamp}.log"));
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(root().join("scripts").join("play.ps1"))
        .arg("-SettingsFile")
        .arg(crate::settings::ini())
        .arg("-Log")
        .arg(&log)
        .current_dir(root())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not start PowerShell: {e}"))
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
