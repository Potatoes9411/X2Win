//! The F1 menu: the keyboard and mouse controls (`crate::controls`), drawn
//! in the F3 box's place. Its keys are read by a thread of its own every
//! 10 ms (a frame can take 200 ms, and a tap would be missed); while it is
//! open the game gets no keys. What the keys do is `controls::Picker`'s.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{BASE_H, BASE_W, BG, BORDER, Canvas, GREEN, LABEL, MUTED, ORANGE, WHITE, YELLOW};
use crate::controls::{self, ACTIONS, MENU_OPEN, Picker, Row};

const ACCENT: [u8; 3] = [255, 72, 150];
const ROW_SEL: [u8; 3] = [44, 30, 46];
const HEADER_BG: [u8; 3] = [28, 22, 34];
const TEXT: [u8; 3] = [210, 214, 224];
const KEY: [u8; 3] = [150, 200, 255];

/// Rows shown at once.
const VISIBLE: usize = 12;
const ROW_H: u32 = 19;
const LIST_Y: u32 = 62;
const KEYS_X: u32 = 318;

fn paint(p: &Picker) -> Canvas {
    let mut c = Canvas::new(BASE_W, BASE_H, BG);
    c.border(0, 0, BASE_W, BASE_H, BORDER);
    c.rect(0, 0, BASE_W, 46, HEADER_BG);
    c.rect(0, 0, 4, 46, ACCENT);
    c.text(16, 9, 3, WHITE, "CONTROLS");
    c.text(16, 34, 1, MUTED, "KEYBOARD AND MOUSE, GTA V STYLE. SAVED FOR EVERY ENGINE.");
    let tag = "F1 CLOSES";
    c.text(BASE_W - 14 - tag.len() as u32 * 12, 14, 2, ACCENT, tag);
    c.rect(0, 46, BASE_W, 1, BORDER);

    for (n, &row) in p.rows.iter().enumerate().skip(p.top).take(VISIBLE) {
        let y = LIST_Y + (n - p.top) as u32 * ROW_H;
        let picked = n == p.at;
        if picked {
            c.rect(8, y - 3, BASE_W - 26, ROW_H - 1, ROW_SEL);
            c.rect(8, y - 3, 3, ROW_H - 1, ACCENT);
        }
        let label = if picked { WHITE } else { TEXT };
        match row {
            Row::Driving => {
                c.text(18, y, 2, label, "DRIVING KEYS");
                let on = controls::driving();
                c.text(KEYS_X, y, 2, if on { GREEN } else { MUTED }, if on { "ON" } else { "OFF (ON FOOT)" });
            }
            Row::Section(title) => {
                c.text(18, y + 2, 1, LABEL, title);
                let x = 18 + title.len() as u32 * 6 + 8;
                c.rect(x, y + 5, BASE_W - 30 - x, 1, BORDER);
            }
            Row::Action(i) => {
                c.text(18, y, 2, label, ACTIONS[i].label);
                let (keys, colour) = if picked && p.waiting {
                    ("PRESS A KEY...".to_owned(), YELLOW)
                } else {
                    let k = p.controls.shown(i);
                    let colour = if k == "-" { MUTED } else if picked { ACCENT } else { KEY };
                    (k, colour)
                };
                c.text(KEYS_X, y, 2, colour, &super::trunc(&keys, 16));
            }
            Row::Reset => {
                let text = if p.reset_asked { "ENTER AGAIN TO RESET ALL" } else { "RESET ALL TO GTA V KEYS" };
                c.text(18, y, 2, if p.reset_asked { ORANGE } else { label }, text);
            }
        }
    }

    // Scroll bar.
    let n = p.rows.len() as u32;
    let track = VISIBLE as u32 * ROW_H;
    let thumb = (track * VISIBLE as u32 / n).max(12);
    let pos = (track - thumb) * p.top as u32 / (n - VISIBLE as u32).max(1);
    c.rect(BASE_W - 12, LIST_Y - 3, 3, track, [34, 38, 46]);
    c.rect(BASE_W - 12, LIST_Y - 3 + pos.min(track - thumb), 3, thumb, ACCENT);

    c.rect(0, BASE_H - 50, BASE_W, 1, BORDER);
    let help = if p.waiting {
        "PRESS THE NEW KEY OR MOUSE BUTTON. ESC GIVES UP."
    } else {
        "UP/DOWN PICK  ENTER CHANGE  DEL CLEAR  ESC CLOSE"
    };
    c.text(16, BASE_H - 40, 1, MUTED, help);
    c.text(16, BASE_H - 26, 1, MUTED, "F4 OR ENTER/EXIT SWITCHES THE WALKING AND DRIVING KEYS.");
    if !p.note.is_empty() {
        let colour = if p.note == "SAVED" { GREEN } else { ORANGE };
        c.text(BASE_W - 16 - p.note.len() as u32 * 6, BASE_H - 40, 1, colour, &p.note);
    }
    c
}

fn state() -> &'static Mutex<Picker> {
    static PICKER: OnceLock<Mutex<Picker>> = OnceLock::new();
    PICKER.get_or_init(|| Mutex::new(Picker::new(VISIBLE)))
}

static CHANGED: AtomicBool = AtomicBool::new(true);

/// Whether the menu is shown.
pub(super) fn open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed)
}

/// Something on it changed since the last call.
pub(super) fn take_changed() -> bool {
    CHANGED.swap(false, Ordering::Relaxed)
}

pub(super) fn paint_now() -> Canvas {
    paint(&state().lock().unwrap_or_else(|e| e.into_inner()))
}

fn ours_in_front() -> bool {
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Starts the thread that reads the menu's keys (once).
pub(super) fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let _ = std::thread::Builder::new().name("controls menu".into()).spawn(|| {
            let mut was = [false; 256];
            let mut driving = controls::driving();
            loop {
                std::thread::sleep(Duration::from_millis(10));
                let front = ours_in_front();
                let mut now = [false; 256];
                if front {
                    for vk in 1..=0xFE_u8 {
                        // SAFETY: a plain query.
                        now[vk as usize] = unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
                    }
                }
                let pressed: Vec<u8> = (1..=0xFE_u8).filter(|&vk| now[vk as usize] && !was[vk as usize]).collect();
                was = now;
                if controls::driving() != driving {
                    driving = controls::driving();
                    CHANGED.store(true, Ordering::Relaxed);
                }
                if pressed.is_empty() {
                    continue;
                }
                let mut p = state().lock().unwrap_or_else(|e| e.into_inner());
                if !open() {
                    if pressed.contains(&0x70) {
                        p.controls = controls::Controls::load();
                        p.note.clear();
                        MENU_OPEN.store(true, Ordering::Relaxed);
                        CHANGED.store(true, Ordering::Relaxed);
                    }
                    continue;
                }
                for vk in pressed {
                    CHANGED.store(true, Ordering::Relaxed);
                    if p.key(vk) {
                        p.waiting = false;
                        MENU_OPEN.store(false, Ordering::Relaxed);
                        break;
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_paints_every_row_and_the_font_has_every_letter() {
        let none = super::super::glyph(0x01);
        let mut p = Picker { controls: controls::Controls::default(), ..Picker::new(VISIBLE) };
        for _ in 0..p.rows.len() {
            let _ = paint(&p);
            p.step(1);
        }
        for (i, a) in ACTIONS.iter().enumerate() {
            for b in a.label.bytes().chain(p.controls.shown(i).bytes()) {
                assert!(b == b' ' || super::super::glyph(b) != none, "{} {:?}", a.label, b as char);
            }
        }
    }
}
