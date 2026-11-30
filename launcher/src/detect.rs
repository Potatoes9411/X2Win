//! What scripts\detect.ps1 finds on this PC and recommends (one source of
//! truth for the launcher and play.ps1).

use std::collections::BTreeMap;
use std::os::windows::process::CommandExt;
use std::process::Command;

pub const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Default, Debug)]
pub struct Detected {
    pub gpu: String,
    pub vendor: String,
    pub vram_gb: String,
    pub ram_gb: String,
    pub cards: Vec<String>,
    /// `Console` and `VICTORY_*` values the automatic mode uses.
    pub auto: BTreeMap<String, String>,
}

impl Detected {
    pub fn run() -> Detected {
        let script = crate::settings::root().join("scripts").join("detect.ps1");
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .creation_flags(NO_WINDOW)
            .output();
        let mut d = Detected::default();
        let Ok(out) = out else { return d };
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let Some((k, v)) = line.trim().split_once('=') else { continue };
            match k {
                "GPU" => d.gpu = v.to_owned(),
                "VENDOR" => d.vendor = v.to_owned(),
                "VRAM_GB" => d.vram_gb = v.to_owned(),
                "RAM_GB" => d.ram_gb = v.to_owned(),
                "CARD" => d.cards.push(v.to_owned()),
                "CORES" => {}
                _ => {
                    d.auto.insert(k.to_owned(), v.to_owned());
                }
            }
        }
        d
    }

    pub fn auto(&self, key: &str) -> &str {
        self.auto.get(key).map(String::as_str).unwrap_or("")
    }

    pub fn summary(&self) -> String {
        if self.gpu.is_empty() {
            return "Detecting your PC...".to_owned();
        }
        format!("{} ({} GB)   |   {} GB RAM", self.gpu, self.vram_gb, self.ram_gb)
    }

    pub fn recommendation(&self) -> String {
        if self.gpu.is_empty() {
            return "Detecting your PC...".to_owned();
        }
        let tuning = match self.vendor.as_str() {
            "nvidia" => "NVIDIA tuning",
            "amd" => "AMD tuning",
            _ => "Standard tuning",
        };
        let profile = if self.auto("Console") == "series-s" {
            "Series S profile (1080p, less memory)"
        } else {
            "Series X profile (sharper)"
        };
        let ports: Vec<String> = self
            .auto
            .keys()
            .filter_map(|k| k.strip_prefix("VICTORY_PORT_"))
            .map(str::to_lowercase)
            .collect();
        let quality = match self.auto("Quality") {
            "performance" => "Performance graphics (fewer draws)",
            "balanced" => "Balanced graphics",
            _ => "Full graphics",
        };
        format!("{tuning}, {profile}, {quality}, renderer patches: {}", ports.join(", "))
    }
}
