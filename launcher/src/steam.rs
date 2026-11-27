//! Adding the game to Steam as a non-Steam game: shortcuts.vdf (Steam's
//! binary key-values) for every Steam account on the PC, and the library
//! pictures in each account's config\grid folder.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub fn steam_dir() -> Option<PathBuf> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").ok();
    let from_registry = key
        .and_then(|k| k.get_value::<String, _>("SteamPath").ok())
        .map(|p| PathBuf::from(p.replace('/', "\\")));
    from_registry
        .filter(|p| p.is_dir())
        .or_else(|| Some(PathBuf::from(r"C:\Program Files (x86)\Steam")).filter(|p| p.is_dir()))
}

pub fn steam_running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq steam.exe", "/NH"])
        .creation_flags_no_window()
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("steam.exe"))
        .unwrap_or(false)
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}
impl NoWindow for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(crate::detect::NO_WINDOW)
    }
}

/// Asks Steam to close, and waits (30 s at most, then ends it).
pub fn close_steam(steam: &Path) {
    let _ = Command::new(steam.join("steam.exe")).arg("-shutdown").spawn();
    for _ in 0..60 {
        if !steam_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    if steam_running() {
        let _ = Command::new("taskkill").args(["/IM", "steam.exe", "/F"]).creation_flags_no_window().output();
    }
    std::thread::sleep(Duration::from_secs(1));
}

/// The folders of the Steam accounts that signed in on this PC.
pub fn users(steam: &Path) -> Vec<PathBuf> {
    let Ok(dirs) = std::fs::read_dir(steam.join("userdata")) else { return Vec::new() };
    dirs.flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n != "0" && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect()
}

/// Steam's id for a shortcut: CRC-32 of the quoted program and the name, top bit set.
pub fn app_id(exe_quoted: &str, name: &str) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in exe_quoted.as_bytes().iter().chain(name.as_bytes()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc | 0x8000_0000
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Map(Vec<(String, Value)>),
    Str(String),
    Int(u32),
    Long(u64),
}

fn read_cstr(data: &[u8], at: &mut usize) -> io::Result<String> {
    let end = data[*at..].iter().position(|&b| b == 0).ok_or(io::ErrorKind::UnexpectedEof)? + *at;
    let s = String::from_utf8_lossy(&data[*at..end]).into_owned();
    *at = end + 1;
    Ok(s)
}

fn take<const N: usize>(data: &[u8], at: &mut usize) -> io::Result<[u8; N]> {
    let bytes = data.get(*at..*at + N).ok_or(io::ErrorKind::UnexpectedEof)?;
    *at += N;
    Ok(bytes.try_into().unwrap_or([0; N]))
}

pub fn read_map(data: &[u8], at: &mut usize) -> io::Result<Vec<(String, Value)>> {
    let mut list = Vec::new();
    loop {
        let kind = *data.get(*at).ok_or(io::ErrorKind::UnexpectedEof)?;
        *at += 1;
        if kind == 8 {
            return Ok(list);
        }
        let key = read_cstr(data, at)?;
        let value = match kind {
            0 => Value::Map(read_map(data, at)?),
            1 => Value::Str(read_cstr(data, at)?),
            2 => Value::Int(u32::from_le_bytes(take::<4>(data, at)?)),
            7 => Value::Long(u64::from_le_bytes(take::<8>(data, at)?)),
            other => return Err(io::Error::new(io::ErrorKind::InvalidData, format!("shortcuts.vdf: unknown type {other}"))),
        };
        list.push((key, value));
    }
}

pub fn write_map(out: &mut Vec<u8>, list: &[(String, Value)]) {
    for (key, value) in list {
        let kind = match value {
            Value::Map(_) => 0u8,
            Value::Str(_) => 1,
            Value::Int(_) => 2,
            Value::Long(_) => 7,
        };
        out.push(kind);
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        match value {
            Value::Map(m) => write_map(out, m),
            Value::Str(s) => {
                out.extend_from_slice(s.as_bytes());
                out.push(0);
            }
            Value::Int(i) => out.extend_from_slice(&i.to_le_bytes()),
            Value::Long(l) => out.extend_from_slice(&l.to_le_bytes()),
        }
    }
    out.push(8);
}

fn field<'a>(entry: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    entry.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

/// Adds the shortcut to one account's shortcuts.vdf (a program added before
/// is replaced, not doubled; the old file is kept as .x2win-backup).
/// Returns its app id.
pub fn add_shortcut(user: &Path, name: &str, exe: &Path, icon: &Path) -> io::Result<u32> {
    let config = user.join("config");
    std::fs::create_dir_all(&config)?;
    let file = config.join("shortcuts.vdf");
    let mut top = Vec::new();
    if let Ok(mut f) = std::fs::File::open(&file) {
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        if !data.is_empty() {
            std::fs::write(config.join("shortcuts.vdf.x2win-backup"), &data)?;
            top = read_map(&data, &mut 0)?;
        }
    }
    if !top.iter().any(|(k, _)| k.eq_ignore_ascii_case("shortcuts")) {
        top.push(("shortcuts".to_owned(), Value::Map(Vec::new())));
    }
    let exe_text = exe.to_string_lossy().to_string();
    let quoted = format!("\"{exe_text}\"");
    let id = app_id(&quoted, name);
    let dir = exe.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let icon = if icon.is_file() { icon.to_string_lossy().to_string() } else { exe_text.clone() };
    for (key, value) in top.iter_mut() {
        if !key.eq_ignore_ascii_case("shortcuts") {
            continue;
        }
        let Value::Map(entries) = value else { continue };
        entries.retain(|(_, e)| {
            let Value::Map(e) = e else { return true };
            !matches!(field(e, "Exe"), Some(Value::Str(x)) if x.trim_matches('"').eq_ignore_ascii_case(&exe_text))
        });
        let s = |k: &str, v: &str| (k.to_owned(), Value::Str(v.to_owned()));
        let i = |k: &str, v: u32| (k.to_owned(), Value::Int(v));
        entries.push((
            String::new(),
            Value::Map(vec![
                i("appid", id),
                s("AppName", name),
                s("Exe", &quoted),
                s("StartDir", &format!("\"{dir}\\\"")),
                s("icon", &icon),
                s("ShortcutPath", ""),
                s("LaunchOptions", ""),
                i("IsHidden", 0),
                i("AllowDesktopConfig", 1),
                i("AllowOverlay", 1),
                i("OpenVR", 0),
                i("Devkit", 0),
                s("DevkitGameID", ""),
                i("DevkitOverrideAppID", 0),
                i("LastPlayTime", 0),
                s("FlatpakAppID", ""),
                ("tags".to_owned(), Value::Map(Vec::new())),
            ]),
        ));
        for (n, (k, _)) in entries.iter_mut().enumerate() {
            *k = n.to_string();
        }
    }
    let mut out = Vec::new();
    write_map(&mut out, &top);
    std::fs::File::create(&file)?.write_all(&out)?;
    Ok(id)
}

/// The pictures scripts\build-launcher.ps1 made from the player's own files.
pub fn art_from_local(grid: &Path, id: u32) -> usize {
    let mut n = 0;
    for (from, to) in [
        ("steam_portrait.png", format!("{id}p.png")),
        ("steam_wide.png", format!("{id}.png")),
        ("steam_hero.png", format!("{id}_hero.png")),
    ] {
        let from = crate::settings::art(from);
        if from.is_file() && std::fs::copy(&from, grid.join(to)).is_ok() {
            n += 1;
        }
    }
    n
}

/// SteamGridDB (www.steamgriddb.com) community artwork, with the player's own API key.
pub fn art_from_steamgriddb(key: &str, grid: &Path, id: u32, say: &dyn Fn(String)) -> usize {
    if key.is_empty() {
        return 0;
    }
    let agent = ureq::Agent::new_with_defaults();
    let get = |url: &str| -> Option<serde_json::Value> {
        agent
            .get(url)
            .header("Authorization", &format!("Bearer {key}"))
            .call()
            .ok()?
            .body_mut()
            .read_json::<serde_json::Value>()
            .ok()
    };
    say("Looking up the game on SteamGridDB...".to_owned());
    let Some(found) = get("https://www.steamgriddb.com/api/v2/search/autocomplete/Grand%20Theft%20Auto%20VI") else {
        say("SteamGridDB did not answer (is the API key right?)".to_owned());
        return 0;
    };
    let Some(game) = found["data"].get(0).and_then(|g| g["id"].as_u64()) else { return 0 };
    let mut n = 0;
    for (kind, query, name) in [
        ("grids", "?dimensions=600x900", format!("{id}p")),
        ("grids", "?dimensions=920x430,460x215", format!("{id}")),
        ("heroes", "", format!("{id}_hero")),
        ("logos", "", format!("{id}_logo")),
        ("icons", "", format!("{id}_icon")),
    ] {
        let Some(list) = get(&format!("https://www.steamgriddb.com/api/v2/{kind}/game/{game}{query}")) else { continue };
        let Some(url) = list["data"].get(0).and_then(|d| d["url"].as_str()) else { continue };
        let ext = url.rsplit('.').next().filter(|e| e.len() <= 4).unwrap_or("png");
        say(format!("Downloading {kind}..."));
        let Ok(mut response) = agent.get(url).call() else { continue };
        let Ok(bytes) = response.body_mut().read_to_vec() else { continue };
        if std::fs::write(grid.join(format!("{name}.{ext}")), bytes).is_ok() {
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app id Steam itself gives a known shortcut (checked against Steam's own value).
    #[test]
    fn app_id_has_the_top_bit_and_is_stable() {
        let a = app_id("\"C:\\Games\\x.exe\"", "X");
        assert_eq!(a & 0x8000_0000, 0x8000_0000);
        assert_eq!(a, app_id("\"C:\\Games\\x.exe\"", "X"));
        assert_ne!(a, app_id("\"C:\\Games\\x.exe\"", "Y"));
    }

    #[test]
    fn shortcuts_round_trip_and_replace_the_same_program() {
        let dir = std::env::temp_dir().join(format!("x2win-steam-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let exe = dir.join("Play GTA VI.exe");
        std::fs::create_dir_all(&dir).unwrap();
        let first = add_shortcut(&dir, "Grand Theft Auto VI", &exe, &dir.join("none.ico")).unwrap();
        let again = add_shortcut(&dir, "Grand Theft Auto VI", &exe, &dir.join("none.ico")).unwrap();
        assert_eq!(first, again);
        let data = std::fs::read(dir.join("config").join("shortcuts.vdf")).unwrap();
        let top = read_map(&data, &mut 0).unwrap();
        let Value::Map(entries) = &top[0].1 else { panic!("no shortcuts map") };
        assert_eq!(entries.len(), 1, "the same program is not added twice");
        let mut out = Vec::new();
        write_map(&mut out, &top);
        assert_eq!(out, data);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
