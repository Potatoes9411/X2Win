//! Keyboard and mouse controls in the style of GTA V on PC, shared by the
//! engines' stand-in gamepad, their F1 menus and the X2Win launcher (which
//! includes this file as it is). One file holds the bindings for every engine:
//! `%LOCALAPPDATA%\x2win\controls.txt` (`VICTORY_CONTROLS` names another),
//! a line per action, `attack = MOUSE1, NUMPAD0`. Lines left out keep the
//! default; `action =` with nothing after it leaves the action unbound.
//!
//! Driving uses other keys than walking, as in GTA V (W is the gas pedal, the
//! right trigger, in a car but forward on the left stick on foot). The game
//! cannot tell us when the player is in a car, so the enter / exit key flips
//! between the two sets, and the "driving keys" key (F4) flips them back
//! when that went wrong (the F1 menus show which set is on).
//!
//! Plain `std` only, so the launcher can build it too.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

// GameInput gamepad buttons (the same bits in gameinput.rs).
pub const MENU: u32 = 0x1;
pub const VIEW: u32 = 0x2;
pub const A: u32 = 0x4;
pub const B: u32 = 0x8;
pub const X: u32 = 0x10;
pub const Y: u32 = 0x20;
pub const UP: u32 = 0x40;
pub const DOWN: u32 = 0x80;
pub const LEFT: u32 = 0x100;
pub const RIGHT: u32 = 0x200;
pub const LB: u32 = 0x400;
pub const RB: u32 = 0x800;
pub const L3: u32 = 0x1000;
pub const R3: u32 = 0x2000;

/// When an action counts: always, on foot, or with the driving keys on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Both,
    Foot,
    Car,
}

/// What an action does to the stand-in gamepad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    Button(u32),
    LeftTrigger,
    RightTrigger,
    /// Left stick, x and y (up positive).
    Left(f32, f32),
    Right(f32, f32),
    /// Flips between the walking and the driving keys.
    Driving,
}

pub struct Action {
    /// Its name in controls.txt.
    pub name: &'static str,
    /// Shown in the menus (capitals and spaces: the in-game font has them).
    pub label: &'static str,
    pub mode: Mode,
    pub out: Out,
    pub keys: &'static [u8],
}

const fn act(name: &'static str, label: &'static str, mode: Mode, out: Out, keys: &'static [u8]) -> Action {
    Action { name, label, mode, out, keys }
}

// Virtual keys used by the defaults.
const LMB: u8 = 0x01;
const RMB: u8 = 0x02;
const MMB: u8 = 0x04;
const TAB: u8 = 0x09;
const ENTER: u8 = 0x0D;
const ESC: u8 = 0x1B;
const SPACE: u8 = 0x20;
const ARROW_LEFT: u8 = 0x25;
const ARROW_UP: u8 = 0x26;
const ARROW_RIGHT: u8 = 0x27;
const ARROW_DOWN: u8 = 0x28;
const LSHIFT: u8 = 0xA0;
const LCTRL: u8 = 0xA2;
const LALT: u8 = 0xA4;
const BACKSPACE: u8 = 0x08;
const F4: u8 = 0x73;

use Mode::{Both, Car, Foot};
use Out::{Button, Driving, Left, LeftTrigger, Right, RightTrigger};

/// GTA V's PC keys, each on the Xbox button GTA V has that action on.
pub const ACTIONS: &[Action] = &[
    act("move_forward", "MOVE FORWARD", Foot, Left(0.0, 1.0), b"W"),
    act("move_back", "MOVE BACK", Foot, Left(0.0, -1.0), b"S"),
    act("move_left", "MOVE LEFT", Foot, Left(-1.0, 0.0), b"A"),
    act("move_right", "MOVE RIGHT", Foot, Left(1.0, 0.0), b"D"),
    act("sprint", "SPRINT", Foot, Button(A), &[LSHIFT]),
    act("jump", "JUMP / CLIMB", Foot, Button(X), &[SPACE]),
    act("attack", "ATTACK / SHOOT", Foot, RightTrigger, &[LMB]),
    act("aim", "AIM", Foot, LeftTrigger, &[RMB]),
    act("reload", "RELOAD / MELEE", Foot, Button(B), b"R"),
    act("cover", "TAKE COVER", Foot, Button(RB), b"Q"),
    act("weapon_wheel", "WEAPON WHEEL", Foot, Button(LB), &[TAB]),
    act("stealth", "CROUCH / STEALTH", Foot, Button(L3), &[LCTRL]),
    act("interact", "INTERACT / TALK", Foot, Button(RIGHT), b"E"),
    act("throw", "THROW / D-PAD LEFT", Foot, Button(LEFT), b"G"),
    act("accelerate", "ACCELERATE", Car, RightTrigger, b"W"),
    act("brake", "BRAKE / REVERSE", Car, LeftTrigger, b"S"),
    act("steer_left", "STEER LEFT", Car, Left(-1.0, 0.0), b"A"),
    act("steer_right", "STEER RIGHT", Car, Left(1.0, 0.0), b"D"),
    act("lean_forward", "LEAN FORWARD", Car, Left(0.0, 1.0), &[LCTRL]),
    act("lean_back", "LEAN BACK", Car, Left(0.0, -1.0), &[LSHIFT]),
    act("handbrake", "HANDBRAKE", Car, Button(RB), &[SPACE]),
    act("horn", "HORN", Car, Button(L3), b"E"),
    act("headlights", "HEADLIGHTS", Car, Button(RIGHT), b"H"),
    act("radio", "RADIO", Car, Button(LEFT), b"Q"),
    act("drive_by", "AIM FROM THE CAR", Car, Button(LB), &[RMB, TAB]),
    act("car_attack", "SHOOT FROM THE CAR", Car, Button(A), &[LMB]),
    act("enter_exit", "ENTER / EXIT VEHICLE", Both, Button(Y), b"F"),
    act("driving_keys", "DRIVING KEYS ON / OFF", Both, Driving, &[F4]),
    act("look_behind", "LOOK BEHIND", Both, Button(R3), &[b'C', MMB]),
    act("camera", "CHANGE CAMERA", Both, Button(VIEW), b"V"),
    act("phone", "PHONE", Both, Button(UP), &[ARROW_UP]),
    act("minimap", "MAP ZOOM / CHARACTERS", Both, Button(DOWN), &[ARROW_DOWN, b'Z', LALT]),
    act("dpad_left", "D-PAD LEFT", Both, Button(LEFT), &[ARROW_LEFT]),
    act("dpad_right", "D-PAD RIGHT", Both, Button(RIGHT), &[ARROW_RIGHT]),
    act("pause", "PAUSE / MAP", Both, Button(MENU), &[ESC, b'P']),
    act("menu_ok", "MENU: OK", Both, Button(A), &[ENTER]),
    act("menu_back", "MENU: BACK", Both, Button(B), &[BACKSPACE]),
    act("look_up", "LOOK UP (KEYS)", Both, Right(0.0, 1.0), b"I"),
    act("look_down", "LOOK DOWN (KEYS)", Both, Right(0.0, -1.0), b"K"),
    act("look_left", "LOOK LEFT (KEYS)", Both, Right(-1.0, 0.0), b"J"),
    act("look_right", "LOOK RIGHT (KEYS)", Both, Right(1.0, 0.0), b"L"),
];

/// Key names as controls.txt and the menus spell them.
const NAMES: &[(u8, &str)] = &[
    (0x01, "MOUSE1"),
    (0x02, "MOUSE2"),
    (0x04, "MOUSE3"),
    (0x05, "MOUSE4"),
    (0x06, "MOUSE5"),
    (0x08, "BACKSPACE"),
    (0x09, "TAB"),
    (0x0D, "ENTER"),
    (0x13, "PAUSEKEY"),
    (0x14, "CAPSLOCK"),
    (0x1B, "ESC"),
    (0x20, "SPACE"),
    (0x21, "PAGEUP"),
    (0x22, "PAGEDOWN"),
    (0x23, "END"),
    (0x24, "HOME"),
    (0x25, "LEFT"),
    (0x26, "UP"),
    (0x27, "RIGHT"),
    (0x28, "DOWN"),
    (0x2D, "INSERT"),
    (0x2E, "DELETE"),
    (0x6A, "NUMPAD*"),
    (0x6B, "NUMPAD+"),
    (0x6D, "NUMPAD-"),
    (0x6E, "NUMPAD."),
    (0x6F, "NUMPAD/"),
    (0xA0, "LSHIFT"),
    (0xA1, "RSHIFT"),
    (0xA2, "LCTRL"),
    (0xA3, "RCTRL"),
    (0xA4, "LALT"),
    (0xA5, "RALT"),
    (0xBA, ";"),
    (0xBB, "="),
    (0xBC, ","),
    (0xBD, "-"),
    (0xBE, "."),
    (0xBF, "/"),
    (0xC0, "`"),
    (0xDB, "["),
    (0xDC, "\\"),
    (0xDD, "]"),
    (0xDE, "'"),
];

/// The name of virtual key `vk`, `None` for keys that cannot be bound.
pub fn key_name(vk: u8) -> Option<String> {
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' => Some((vk as char).to_string()),
        0x60..=0x69 => Some(format!("NUMPAD{}", vk - 0x60)),
        0x70..=0x7B => Some(format!("F{}", vk - 0x6F)),
        _ => NAMES.iter().find(|(k, _)| *k == vk).map(|(_, n)| (*n).to_owned()),
    }
}

/// The virtual key named `name` (any case).
pub fn key_code(name: &str) -> Option<u8> {
    let up = name.trim().to_ascii_uppercase();
    if let [c] = up.as_bytes()
        && c.is_ascii_alphanumeric()
    {
        return Some(*c);
    }
    if let Some(n) = up.strip_prefix("NUMPAD").and_then(|d| d.parse::<u8>().ok()).filter(|n| *n <= 9) {
        return Some(0x60 + n);
    }
    if let Some(n) = up.strip_prefix('F').and_then(|d| d.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some(0x6F + n);
    }
    NAMES.iter().find(|(_, n)| *n == up).map(|(k, _)| *k)
}

/// Keys that can be bound, for menus that wait for one: every key that has a name.
pub fn bindable(vk: u8) -> bool {
    key_name(vk).is_some()
}

/// Keys the engines keep for themselves (F1 menu, F2 / ` mouse look, F3 stats).
pub fn reserved(vk: u8) -> bool {
    matches!(vk, 0x70..=0x72 | 0xC0)
}

/// The bindings: for each action of [`ACTIONS`], its keys.
#[derive(Clone, Debug, PartialEq)]
pub struct Controls {
    pub keys: Vec<Vec<u8>>,
}

impl Default for Controls {
    fn default() -> Controls {
        Controls { keys: ACTIONS.iter().map(|a| a.keys.to_vec()).collect() }
    }
}

impl Controls {
    /// controls.txt's text over the defaults; unknown lines and keys are skipped.
    pub fn parse(text: &str) -> Controls {
        let mut c = Controls::default();
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.starts_with('#') {
                continue;
            }
            let Some((name, keys)) = line.split_once('=') else { continue };
            let Some(i) = ACTIONS.iter().position(|a| a.name == name.trim()) else { continue };
            c.keys[i] = keys.split(',').filter_map(key_code).fold(Vec::new(), |mut all, k| {
                if !all.contains(&k) {
                    all.push(k);
                }
                all
            });
        }
        c
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from(
            "# X2Win controls, for every engine. One line per action: name = KEY, KEY\n\
             # Keys: A-Z, 0-9, F1-F12, MOUSE1-MOUSE5, SPACE, LSHIFT, LCTRL, LALT, TAB, ENTER, ...\n\
             # Change them in the launcher (Settings > Controls) or in the game's F1 menu.\n",
        );
        for (a, keys) in ACTIONS.iter().zip(&self.keys) {
            let names: Vec<String> = keys.iter().filter_map(|&k| key_name(k)).collect();
            s.push_str(&format!("{} = {}\n", a.name, names.join(", ")));
        }
        s
    }

    /// The keys of action `i` as the menus show them.
    pub fn shown(&self, i: usize) -> String {
        let names: Vec<String> = self.keys[i].iter().filter_map(|&k| key_name(k)).collect();
        if names.is_empty() { "-".to_owned() } else { names.join(" / ") }
    }

    /// Binds `vk` as action `i`'s only key.
    pub fn bind(&mut self, i: usize, vk: u8) {
        self.keys[i] = vec![vk];
    }

    /// Other actions of the same set (walking or driving) on key `vk`.
    pub fn clashes(&self, i: usize, vk: u8) -> Vec<usize> {
        let mode = ACTIONS[i].mode;
        (0..ACTIONS.len())
            .filter(|&j| j != i && self.keys[j].contains(&vk))
            .filter(|&j| mode == Both || ACTIONS[j].mode == Both || ACTIONS[j].mode == mode)
            .collect()
    }

    pub fn load() -> Controls {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Controls::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = path().ok_or_else(|| std::io::Error::other("no LOCALAPPDATA"))?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(p, self.to_text())
    }
}

/// Darner's controls (its `bindings.ini`, `DARNER_MNK`), by its names: each
/// binds keys to a controller input, not to an action, so its file has one
/// set of keys; it gets the walking keys (Darner has no driving set).
const DARNER: &[(&str, Out)] = &[
    ("MoveUp", Left(0.0, 1.0)),
    ("MoveDown", Left(0.0, -1.0)),
    ("MoveLeft", Left(-1.0, 0.0)),
    ("MoveRight", Left(1.0, 0.0)),
    ("LT", LeftTrigger),
    ("RT", RightTrigger),
    ("A", Button(A)),
    ("B", Button(B)),
    ("X", Button(X)),
    ("Y", Button(Y)),
    ("LB", Button(LB)),
    ("RB", Button(RB)),
    ("LS", Button(L3)),
    ("RS", Button(R3)),
    ("Menu", Button(MENU)),
    ("View", Button(VIEW)),
    ("DpadUp", Button(UP)),
    ("DpadDown", Button(DOWN)),
    ("DpadLeft", Button(LEFT)),
    ("DpadRight", Button(RIGHT)),
];

/// A key as Darner's bindings.ini names it: a letter or digit, one of its
/// names, else the virtual key's number (which it also takes).
fn darner_key(vk: u8) -> String {
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' => (vk as char).to_string(),
        0x01 => "Mouse1".to_owned(),
        0x02 => "Mouse2".to_owned(),
        0x04 => "Mouse3".to_owned(),
        0x05 => "Mouse4".to_owned(),
        0x06 => "Mouse5".to_owned(),
        0x08 => "Backspace".to_owned(),
        0x09 => "Tab".to_owned(),
        0x0D => "Enter".to_owned(),
        0x1B => "Esc".to_owned(),
        0x20 => "Space".to_owned(),
        0x25 => "Left".to_owned(),
        0x26 => "Up".to_owned(),
        0x27 => "Right".to_owned(),
        0x28 => "Down".to_owned(),
        // Its names for either side's key, as its own menu shows them.
        0xA0 | 0xA1 => "Shift".to_owned(),
        0xA2 | 0xA3 => "Ctrl".to_owned(),
        0xA4 | 0xA5 => "Alt".to_owned(),
        _ => format!("0x{vk:02X}"),
    }
}

/// Darner's bindings.ini: `DARNER_HOME`, else `%LOCALAPPDATA%\darner`.
pub fn darner_path() -> Option<PathBuf> {
    let home = std::env::var_os("DARNER_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("darner")))?;
    Some(home.join("bindings.ini"))
}

impl Controls {
    /// The walking and always-on keys as Darner's bindings.ini, with `sensitivity`
    /// (its mouse look's). A control with no key is left out: Darner refuses a file
    /// with an empty binding.
    pub fn darner_text(&self, sensitivity: &str) -> String {
        let mut s = String::from(
            "# Written by the X2Win launcher (Controls); Darner's F1 MOUSE AND KEYBOARD changes it too.\n\
             # Multiple keys for one button are separated by commas. Mouse1 = left, Mouse2 = right.\n",
        );
        s.push_str(&format!("Sensitivity = {sensitivity}\n"));
        for (name, out) in DARNER {
            let mut keys: Vec<String> = Vec::new();
            for (a, k) in ACTIONS.iter().zip(&self.keys) {
                if a.mode != Car && a.out == *out {
                    for name in k.iter().map(|&vk| darner_key(vk)) {
                        if !keys.contains(&name) {
                            keys.push(name);
                        }
                    }
                }
            }
            if !keys.is_empty() {
                s.push_str(&format!("{name} = {}\n", keys.join(", ")));
            }
        }
        s
    }

    /// Writes Darner's bindings.ini, keeping its mouse sensitivity.
    pub fn save_darner(&self) -> std::io::Result<PathBuf> {
        let p = darner_path().ok_or_else(|| std::io::Error::other("no LOCALAPPDATA"))?;
        let sensitivity = std::fs::read_to_string(&p)
            .ok()
            .and_then(|t| {
                t.lines()
                    .filter_map(|l| l.split('#').next()?.split_once('='))
                    .find(|(k, _)| k.trim().eq_ignore_ascii_case("Sensitivity"))
                    .map(|(_, v)| v.trim().to_owned())
            })
            .filter(|v| v.parse::<f32>().is_ok_and(|s| s.is_finite() && s > 0.0))
            .unwrap_or_else(|| "0.135".to_owned());
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&p, self.darner_text(&sensitivity))?;
        Ok(p)
    }
}

/// controls.txt: `VICTORY_CONTROLS`, else `%LOCALAPPDATA%\x2win\controls.txt`.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VICTORY_CONTROLS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("x2win").join("controls.txt"))
}

/// The bindings in effect, read again when controls.txt changes (looked at
/// twice a second), so a change in the launcher or the F1 menu counts at once.
pub fn current() -> Arc<Controls> {
    struct Cache {
        controls: Arc<Controls>,
        stamp: Option<SystemTime>,
        looked: Option<Instant>,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(Cache { controls: Arc::new(Controls::load()), stamp: stamp(), looked: None }));
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.looked.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
        c.looked = Some(Instant::now());
        let now = stamp();
        if now != c.stamp {
            c.stamp = now;
            c.controls = Arc::new(Controls::load());
        }
    }
    c.controls.clone()
}

fn stamp() -> Option<SystemTime> {
    path().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok())
}

/// The stand-in gamepad's reading from the keys and mouse buttons held.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
}

/// Walking or driving keys, and the flip keys' last state (to flip once a press).
#[derive(Debug, Default)]
pub struct Keys {
    pub driving: bool,
    held: Vec<usize>,
}

static DRIVING: AtomicBool = AtomicBool::new(false);

/// An F1 menu has the keyboard: the stand-in gamepad and the title get no keys.
pub static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether the driving keys are on (for the menus).
pub fn driving() -> bool {
    DRIVING.load(Ordering::Relaxed)
}

/// Sets the driving keys on or off (the F1 menus' switch).
pub fn set_driving(on: bool) {
    DRIVING.store(on, Ordering::Relaxed);
}

impl Keys {
    /// One reading. `down(vk)`: whether key or mouse button `vk` is held.
    pub fn read(&mut self, controls: &Controls, down: impl Fn(u8) -> bool) -> Pad {
        self.driving = driving();
        // Flip on the press of enter / exit or of the driving keys' key.
        let pressed: Vec<usize> = (0..ACTIONS.len())
            .filter(|&i| matches!(ACTIONS[i].name, "enter_exit" | "driving_keys"))
            .filter(|&i| controls.keys[i].iter().any(|&k| down(k)))
            .collect();
        if pressed.iter().any(|i| !self.held.contains(i)) {
            self.driving = !self.driving;
            set_driving(self.driving);
        }
        self.held = pressed;

        let mut pad = Pad::default();
        let (mut lx, mut ly, mut rx, mut ry) = (0.0, 0.0, 0.0, 0.0);
        for (a, keys) in ACTIONS.iter().zip(&controls.keys) {
            let counts = match a.mode {
                Both => true,
                Foot => !self.driving,
                Car => self.driving,
            };
            if !counts || !keys.iter().any(|&k| down(k)) {
                continue;
            }
            match a.out {
                Button(b) => pad.buttons |= b,
                LeftTrigger => pad.left_trigger = 1.0,
                RightTrigger => pad.right_trigger = 1.0,
                Left(x, y) => (lx, ly) = (lx + x, ly + y),
                Right(x, y) => (rx, ry) = (rx + x, ry + y),
                Driving => {}
            }
        }
        let clamp = |v: f32| v.clamp(-1.0, 1.0);
        (pad.left_x, pad.left_y, pad.right_x, pad.right_y) = (clamp(lx), clamp(ly), clamp(rx), clamp(ry));
        pad
    }
}

/// A line of the F1 menus' list of controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Driving,
    Section(&'static str),
    Action(usize),
    Reset,
}

pub fn rows() -> Vec<Row> {
    let mut rows = vec![Row::Driving];
    for (mode, title) in [(Foot, "ON FOOT"), (Car, "DRIVING"), (Both, "ALWAYS")] {
        rows.push(Row::Section(title));
        rows.extend((0..ACTIONS.len()).filter(|&i| ACTIONS[i].mode == mode).map(Row::Action));
    }
    rows.push(Row::Reset);
    rows
}

/// The F1 menus' list of controls, without the drawing: Up / Down (Page Up /
/// Down) pick, Enter changes (the next key pressed is the action's key; Esc
/// gives up), Delete leaves the action without a key, Esc or F1 closes.
/// Every change is saved at once.
pub struct Picker {
    pub controls: Controls,
    pub rows: Vec<Row>,
    pub at: usize,
    /// The first row shown.
    pub top: usize,
    pub visible: usize,
    pub waiting: bool,
    pub reset_asked: bool,
    pub note: String,
}

impl Picker {
    pub fn new(visible: usize) -> Picker {
        Picker {
            controls: Controls::load(),
            rows: rows(),
            at: 0,
            top: 0,
            visible,
            waiting: false,
            reset_asked: false,
            note: String::new(),
        }
    }

    pub fn step(&mut self, by: isize) {
        let n = self.rows.len() as isize;
        let mut i = self.at as isize;
        loop {
            i = (i + by).rem_euclid(n);
            if !matches!(self.rows[i as usize], Row::Section(_)) {
                break;
            }
        }
        self.at = i as usize;
        self.reset_asked = false;
        self.note.clear();
        // The section title above the first action of a section stays in sight.
        if self.at <= self.top {
            self.top = self.at.saturating_sub(1);
        } else if self.at >= self.top + self.visible {
            self.top = self.at + 1 - self.visible;
        }
    }

    fn save(&mut self) {
        self.note = match self.controls.save() {
            Ok(()) => "SAVED".to_owned(),
            Err(_) => "COULD NOT SAVE CONTROLS.TXT".to_owned(),
        };
    }

    /// The press of key `vk`; true: close the list.
    pub fn key(&mut self, vk: u8) -> bool {
        const ESC: u8 = 0x1B;
        // Generic Shift / Ctrl / Alt come with their left or right key.
        if matches!(vk, 0x10..=0x12) {
            return false;
        }
        if self.waiting {
            if vk == ESC {
                self.waiting = false;
                self.note = "NOT CHANGED".to_owned();
            } else if bindable(vk) && !reserved(vk)
                && let Row::Action(i) = self.rows[self.at]
            {
                self.waiting = false;
                self.controls.bind(i, vk);
                let clashes = self.controls.clashes(i, vk);
                self.save();
                if let Some(&j) = clashes.first() {
                    self.note = format!("ALSO ON {}", ACTIONS[j].label);
                }
            }
            return false;
        }
        match vk {
            0x70 | ESC => return true,
            0x26 => self.step(-1),
            0x28 => self.step(1),
            0x21 => (0..self.visible).for_each(|_| self.step(-1)),
            0x22 => (0..self.visible).for_each(|_| self.step(1)),
            0x0D | 0x20 => match self.rows[self.at] {
                Row::Driving => set_driving(!driving()),
                Row::Action(_) => {
                    self.waiting = true;
                    self.note.clear();
                }
                Row::Reset if self.reset_asked => {
                    self.controls = Controls::default();
                    self.reset_asked = false;
                    self.save();
                }
                Row::Reset => self.reset_asked = true,
                Row::Section(_) => {}
            },
            0x2E => {
                if let Row::Action(i) = self.rows[self.at] {
                    self.controls.keys[i].clear();
                    self.save();
                }
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picker_skips_titles_scrolls_and_closes() {
        let mut p = Picker { controls: Controls::default(), ..Picker::new(12) };
        assert_eq!(p.rows[p.at], Row::Driving);
        p.key(0x28);
        assert_eq!(p.rows[p.at], Row::Action(0), "the section title is skipped");
        for _ in 0..30 {
            p.key(0x28);
            assert!(p.at >= p.top && p.at < p.top + p.visible);
        }
        for _ in 0..7 {
            p.key(0x26);
            assert!(p.at >= p.top && p.at < p.top + p.visible);
        }
        p.key(0x0D);
        assert!(p.waiting);
        p.key(0x71);
        assert!(p.waiting, "F2 is kept for mouse look");
        p.key(0x1B);
        assert!(!p.waiting && p.note == "NOT CHANGED");
        assert!(p.key(0x1B), "Esc closes");
    }

    fn held(keys: &'static [u8]) -> impl Fn(u8) -> bool {
        move |k| keys.contains(&k)
    }

    #[test]
    fn every_key_name_reads_back() {
        for vk in 1..=0xFE_u8 {
            if let Some(name) = key_name(vk) {
                assert_eq!(key_code(&name), Some(vk), "{name}");
            }
        }
        assert_eq!(key_code("mouse1"), Some(0x01));
        assert_eq!(key_code("f4"), Some(0x73));
    }

    #[test]
    fn the_text_reads_back_and_unknown_lines_are_skipped() {
        let mut c = Controls::default();
        c.bind(0, 0x26);
        c.keys[5].clear();
        assert_eq!(Controls::parse(&c.to_text()), c);
        let edited = Controls::parse("nonsense\nfoo = W\nsprint = rshift, nope, RSHIFT\n");
        assert_eq!(edited.keys[4], vec![0xA1]);
        assert_eq!(edited.keys[0], b"W".to_vec());
    }

    #[test]
    fn w_walks_on_foot_and_is_the_gas_pedal_in_a_car() {
        set_driving(false);
        let c = Controls::default();
        let mut k = Keys::default();
        let p = k.read(&c, held(b"W"));
        assert_eq!((p.left_y, p.right_trigger), (1.0, 0.0));
        // F: into the car (and Y pressed for the game).
        assert_eq!(k.read(&c, held(b"F")).buttons, Y);
        assert!(driving());
        let p = k.read(&c, held(b"FW"));
        assert_eq!((p.left_y, p.right_trigger), (0.0, 1.0), "held F does not flip again");
        assert_eq!(k.read(&c, held(&[0x01, 0x20])).buttons, A | RB, "shoot from the car, handbrake");
        k.read(&c, held(b""));
        k.read(&c, held(&[0x73]));
        assert!(!driving(), "F4 puts the walking keys back");
        assert_eq!(k.read(&c, held(&[0x01])).right_trigger, 1.0);
    }

    #[test]
    fn clashes_are_within_the_same_set() {
        let c = Controls::default();
        let at = |name: &str| ACTIONS.iter().position(|a| a.name == name).unwrap();
        assert!(c.clashes(at("sprint"), 0xA0).is_empty(), "LSHIFT: sprint on foot, lean back in a car");
        assert_eq!(c.clashes(at("jump"), b'V'), vec![at("camera")]);
    }

    #[test]
    fn darner_gets_the_walking_keys_by_its_own_names() {
        let mut c = Controls::default();
        let t = c.darner_text("0.2");
        assert!(t.contains("Sensitivity = 0.2\n"), "{t}");
        assert!(t.contains("MoveUp = W\n"), "{t}");
        assert!(t.contains("RT = Mouse1\n"), "{t}");
        assert!(t.contains("A = Shift, Enter\n"), "sprint and menu OK: {t}");
        assert!(t.contains("LS = Ctrl\n"), "{t}");
        assert!(t.contains("Y = F\n"), "{t}");
        assert!(t.contains("DpadRight = E, Right\n"), "{t}");
        assert!(!t.contains("0x73"), "F4 (driving keys) has no place in Darner: {t}");
        // An action without keys is left out, never written empty.
        let i = ACTIONS.iter().position(|a| a.name == "jump").unwrap();
        c.keys[i].clear();
        let t = c.darner_text("0.2");
        assert!(!t.lines().any(|l| l.starts_with("X ")), "{t}");
        assert!(t.lines().all(|l| l.starts_with('#') || !l.trim_end().ends_with('=')), "{t}");
    }

    #[test]
    fn labels_fit_the_menus() {
        for a in ACTIONS {
            assert!(a.label.len() <= 24, "{}", a.label);
            assert!(a.label.bytes().all(|b| b.is_ascii_uppercase() || b" /-().:".contains(&b)), "{}", a.label);
        }
    }
}
