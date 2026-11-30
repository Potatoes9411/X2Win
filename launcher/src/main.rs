//! X2Win launcher: a GTA VI themed menu (play, settings, add to Steam,
//! setup and update, logs) for the X2Win emulator.
//!
//! The same program, named "Play GTA VI.exe" (or started with --direct),
//! starts the game straight away with the saved settings and no menu.

#![windows_subsystem = "windows"]

mod detect;
mod engine;
mod game;
mod pin;
mod settings;
mod steam;
mod ui;

fn direct_mode() -> bool {
    let name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .unwrap_or_default();
    name.starts_with("play") || std::env::args().any(|a| a == "--direct")
}

fn message_box(text: &str, title: &str) {
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let (t, c) = (wide(text), wide(title));
    // SAFETY: two NUL-terminated UTF-16 strings that live across the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10) };
}

fn main() {
    pin::set_process_app_id();
    if std::env::args().any(|a| a == "--pin-taskbar") {
        std::process::exit(pin::taskbar_child());
    }
    if std::env::args().any(|a| a == "--make-shortcuts") {
        // Setup: both programs in the Start menu, the launcher on the Desktop.
        pin::start_shortcuts();
        if let Ok(desktop) = pin::desktop_dir() {
            let _ = pin::shortcut(pin::Which::Launcher, &desktop);
        }
        return;
    }
    if direct_mode() {
        let mut s = settings::Settings::load();
        match game::start(&mut s) {
            Ok((mut child, _)) => {
                let _ = child.wait();
            }
            Err(e) => message_box(&e, "Play GTA VI"),
        }
        return;
    }
    let icon = std::fs::read(settings::art("icon_256.png"))
        .ok()
        .and_then(|b| eframe::icon_data::from_png_bytes(&b).ok());
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("X2Win Launcher")
        .with_inner_size([1180.0, 720.0])
        .with_min_inner_size([980.0, 620.0])
        .with_decorations(false)
        .with_transparent(true);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    if let Err(e) = eframe::run_native("X2Win Launcher", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc))))) {
        message_box(&format!("The launcher could not open its window: {e}"), "X2Win Launcher");
    }
}
