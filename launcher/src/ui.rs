//! The launcher's window: a GTA VI themed home page (play, settings, add to
//! Steam, setup and update, logs) and a settings page where every option
//! is saved the moment it changes.

use crate::detect::Detected;
use crate::engine::{self, Engine};
use crate::settings::{self, Settings};
use crate::pin::{self, TaskbarResult, Which};
use crate::{controls, game, intro, steam};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Layout, Mesh,
    Rect, Response, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

// ---- Theme ------------------------------------------------------------------

const PINK: Color32 = Color32::from_rgb(255, 46, 147);
const ORANGE: Color32 = Color32::from_rgb(255, 140, 66);
const CYAN: Color32 = Color32::from_rgb(56, 220, 255);
const INK: Color32 = Color32::from_rgb(12, 8, 22);
const CARD: Color32 = Color32::from_rgba_premultiplied(18, 12, 32, 215);
const LINE: Color32 = Color32::from_rgba_premultiplied(60, 40, 90, 160);
const TEXT: Color32 = Color32::from_rgb(244, 238, 255);
const DIM: Color32 = Color32::from_rgb(170, 158, 196);

const PORTS: [(&str, &str); 5] = [
    ("CONSTANTS", "Constant buffers patch"),
    ("DESCRIPTORS", "Descriptor tables patch"),
    ("CBV", "CBV views patch"),
    ("GUARD", "Guard patch"),
    ("JOURNAL", "Journal patch"),
];

fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heavy".into()))
}
fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}
fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let windows = std::path::Path::new(r"C:\Windows\Fonts");
    let mut add = |name: &str, files: &[&str], family: FontFamily| {
        for file in files {
            if let Ok(bytes) = std::fs::read(windows.join(file)) {
                f.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
                f.families.entry(family.clone()).or_default().insert(0, name.to_owned());
                return;
            }
        }
    };
    add("segoe", &["segoeui.ttf"], FontFamily::Proportional);
    add("semibold", &["seguisb.ttf", "segoeuib.ttf"], FontFamily::Name("semi".into()));
    add("black", &["seguibl.ttf", "segoeuib.ttf"], FontFamily::Name("heavy".into()));
    // Families must exist even when the font files are missing.
    for family in ["semi", "heavy"] {
        let list = f.families.entry(FontFamily::Name(family.into())).or_default();
        list.extend(["Ubuntu-Light".to_owned()].into_iter().filter(|n| !list.contains(n)).collect::<Vec<_>>());
    }
    f
}

fn style(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = INK;
    v.window_fill = INK;
    v.extreme_bg_color = Color32::from_rgb(22, 15, 38);
    v.selection.bg_fill = PINK.gamma_multiply(0.7);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.hyperlink_color = CYAN;
    v.slider_trailing_fill = true;
    let w = &mut v.widgets;
    for (state, fill) in [
        (&mut w.inactive, Color32::from_rgb(52, 38, 82)),
        (&mut w.hovered, Color32::from_rgb(48, 30, 78)),
        (&mut w.active, Color32::from_rgb(70, 36, 104)),
        (&mut w.open, Color32::from_rgb(48, 30, 78)),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = CornerRadius::same(6);
        state.fg_stroke = Stroke::new(1.0, TEXT);
    }
    w.inactive.bg_stroke = Stroke::new(1.0, LINE);
    w.hovered.bg_stroke = Stroke::new(1.0, PINK.gamma_multiply(0.8));
    w.active.bg_stroke = Stroke::new(1.0, PINK);
    w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0, DIM);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(10.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.slider_width = 220.0;
        s.spacing.interact_size.y = 30.0;
        s.text_styles.insert(egui::TextStyle::Body, body(15.0));
        s.text_styles.insert(egui::TextStyle::Button, semi(15.0));
    });
}

/// A convex rounded rectangle filled with a left-to-right gradient.
fn gradient_rect(painter: &egui::Painter, rect: Rect, radius: f32, left: Color32, right: Color32) {
    let mut points = Vec::new();
    let r = radius.min(rect.height() / 2.0).min(rect.width() / 2.0);
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    for (c, start) in corners {
        for i in 0..=8 {
            let a = (start + 90.0 * i as f32 / 8.0).to_radians();
            points.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    let color_at = |x: f32| {
        let t = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        left.lerp_to_gamma(right, t)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), color_at(rect.center().x));
    for p in &points {
        mesh.colored_vertex(*p, color_at(p.x));
    }
    let n = points.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Primary,
    Secondary,
    Ghost,
}

/// The launcher's buttons: neon gradient (primary) or glass (secondary).
fn neon_button(ui: &mut Ui, text: &str, kind: Kind, size: Vec2, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hover = ui.ctx().animate_bool_responsive(response.id.with("hover"), enabled && response.hovered());
    let down = enabled && response.is_pointer_button_down_on();
    let rect = if down { rect.shrink(1.5) } else { rect };
    let p = ui.painter();
    let radius = 8.0;
    match kind {
        Kind::Primary => {
            if enabled {
                for i in 1..=4 {
                    let grow = i as f32 * (3.0 + 3.0 * hover);
                    let alpha = (0.10 + 0.10 * hover) / i as f32;
                    p.rect_filled(rect.expand(grow), radius + grow, PINK.gamma_multiply(alpha));
                }
                gradient_rect(p, rect, radius, PINK.lerp_to_gamma(Color32::WHITE, 0.12 * hover), ORANGE);
            } else {
                gradient_rect(p, rect, radius, Color32::from_rgb(90, 60, 90), Color32::from_rgb(90, 70, 70));
            }
        }
        Kind::Secondary => {
            p.rect_filled(rect, radius, Color32::from_rgba_unmultiplied(28, 18, 48, (190.0 + 40.0 * hover) as u8));
            p.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0 + hover, LINE.lerp_to_gamma(PINK, hover)),
                StrokeKind::Inside,
            );
        }
        Kind::Ghost => {
            if hover > 0.0 {
                p.rect_filled(rect, radius, Color32::from_white_alpha((20.0 * hover) as u8));
            }
        }
    }
    let font = match kind {
        Kind::Primary => heavy((size.y * 0.42).clamp(15.0, 30.0)),
        _ => semi(15.0),
    };
    let color = if enabled { TEXT } else { DIM };
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// An animated on/off switch. Clicking anywhere on it flips the value.
fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let size = vec2(50.0, 26.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(response.id, *on);
    let p = ui.painter();
    let radius = rect.height() / 2.0;
    if t > 0.0 {
        gradient_rect(p, rect, radius, PINK.gamma_multiply(t), ORANGE.gamma_multiply(t));
    }
    p.rect_filled(rect, radius, Color32::from_rgb(40, 30, 62).gamma_multiply(1.0 - t));
    let stroke = if response.hovered() { PINK } else { LINE };
    p.rect_stroke(rect, radius, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let x = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    p.circle_filled(pos2(x, rect.center().y), radius - 4.0, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A segmented choice: the picked one is lit up.
fn segmented(ui: &mut Ui, value: &mut usize, choices: &[&str], width: f32) -> Response {
    let height = 34.0;
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let each = width / choices.len() as f32;
    ui.painter().rect_filled(rect, 8.0, Color32::from_rgb(26, 18, 44));
    ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    for (i, name) in choices.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + each * i as f32, rect.top()), vec2(each, height)).shrink(3.0);
        let id = response.id.with(i);
        let item = ui.interact(r, id, Sense::click());
        if item.clicked() && *value != i {
            *value = i;
            response.mark_changed();
        }
        let picked = *value == i;
        if picked {
            gradient_rect(ui.painter(), r, 6.0, PINK, ORANGE);
        } else if item.hovered() {
            ui.painter().rect_filled(r, 6.0, Color32::from_white_alpha(14));
        }
        ui.painter()
            .text(r.center(), Align2::CENTER_CENTER, *name, semi(14.0), if picked { Color32::WHITE } else { DIM });
        item.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    response
}

fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
            gradient_rect(ui.painter(), Rect::from_min_size(r.left_center() - vec2(0.0, 9.0), vec2(4.0, 18.0)), 2.0, PINK, ORANGE);
            ui.painter().text(r.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, title, heavy(17.0), TEXT);
            ui.add_space(6.0);
            add(ui);
        });
    ui.add_space(14.0);
}

/// One settings row: the name and a hint on the left, the control on the right.
fn row(ui: &mut Ui, name: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 360.0).max(260.0));
            ui.add_space(2.0);
            ui.label(egui::RichText::new(name).font(semi(15.5)).color(TEXT));
            if !hint.is_empty() {
                ui.label(egui::RichText::new(hint).font(body(12.5)).color(DIM));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn load_texture(ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
    let bytes = std::fs::read(settings::art(name)).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color, TextureOptions::LINEAR))
}

/// The part of a picture that covers `rect` without stretching it.
fn cover_uv(texture: &TextureHandle, rect: Rect) -> Rect {
    let [w, h] = texture.size();
    let (img, area) = (w as f32 / h as f32, rect.width() / rect.height());
    if img > area {
        let part = area / img;
        Rect::from_min_max(pos2(0.5 - part / 2.0, 0.0), pos2(0.5 + part / 2.0, 1.0))
    } else {
        let part = img / area;
        Rect::from_min_max(pos2(0.0, 0.5 - part / 2.0), pos2(1.0, 0.5 + part / 2.0))
    }
}

// ---- Settings form ----------------------------------------------------------

/// The settings page's controls. Every change is written to launcher.ini at once.
#[derive(Clone, PartialEq)]
struct Form {
    game_path: String,
    custom: bool,
    console: usize,
    quality: usize,
    output: usize,
    upscale: usize,
    brightness: i32,
    ray_tracing: bool,
    fps60: bool,
    safe: bool,
    card: usize,
    ports: [bool; 5],
    wait: i32,
    workers: i32,
    build: usize,
    kbm: bool,
    sens: f32,
    invert_y: bool,
    panel: bool,
    extra: String,
    grid_key: String,
    // Not part of Automatic/Custom: which engine, and Darner's own picture options.
    engine: usize,
    dlss: usize,
    frame_gen: usize,
}

const CONSOLES: [&str; 3] = ["auto", "series-x", "series-s"];
const DLSS_MODES: [&str; 5] = ["off", "dlaa", "quality", "balanced", "performance"];
const FRAME_GENS: [&str; 4] = ["0", "2", "3", "4"];
const QUALITIES: [&str; 3] = ["full", "balanced", "performance"];
const OUTPUTS: [&str; 3] = ["", "1920x1080", "2560x1440"];
const UPSCALES: [&str; 4] = ["", "quality", "balanced", "performance"];

fn num(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Form {
    /// What the automatic mode picks for this PC.
    fn recommended(d: &Detected, game_path: String, grid_key: String) -> Form {
        let auto = |k: &str| d.auto(k).to_owned();
        let parse = |k: &str, or: f64| auto(k).parse::<f64>().unwrap_or(or);
        Form {
            game_path,
            custom: false,
            console: CONSOLES.iter().position(|c| *c == auto("Console")).unwrap_or(0),
            quality: QUALITIES.iter().position(|q| *q == auto("Quality")).unwrap_or(0),
            output: 0,
            upscale: 0,
            brightness: ((parse("VICTORY_AMBIENT", 0.8) * 100.0).round() as i32).clamp(20, 120),
            ray_tracing: false,
            fps60: false,
            safe: false,
            card: 0,
            ports: PORTS.map(|(p, _)| auto(&format!("VICTORY_PORT_{p}")) == "1"),
            wait: (parse("VICTORY_PIPELINE_WAIT_MS", 500.0) as i32).clamp(0, 2000),
            workers: (parse("VICTORY_PIPELINE_WORKERS", 4.0) as i32).clamp(1, 32),
            build: 0,
            kbm: false,
            sens: 1.0,
            invert_y: false,
            panel: false,
            extra: String::new(),
            grid_key,
            engine: 0,
            dlss: 0,
            frame_gen: 0,
        }
    }

    /// The recommended settings, keeping this form's engine choices.
    fn reset(&self, d: &Detected) -> Form {
        Form {
            engine: self.engine,
            dlss: self.dlss,
            frame_gen: self.frame_gen,
            ..Form::recommended(d, self.game_path.clone(), self.grid_key.clone())
        }
    }

    fn load(s: &Settings, d: &Detected) -> Form {
        let game = s.game_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| s.get("GameExe").to_owned());
        let mut f = Form::recommended(d, game, s.get("SteamGridDbKey").to_owned());
        f.engine = engine::CHOICES.iter().position(|c| *c == s.get("Engine")).unwrap_or(0);
        f.dlss = DLSS_MODES.iter().position(|m| *m == s.get("NvDlss")).unwrap_or(0);
        f.frame_gen = FRAME_GENS.iter().position(|n| *n == s.get("NvFrameGen")).unwrap_or(0);
        if !s.custom() {
            return f;
        }
        let parse = |k: &str| s.get(k).parse::<f64>().ok();
        f.custom = true;
        f.console = CONSOLES.iter().position(|c| *c == s.get("Console")).unwrap_or(0);
        if let Some(q) = QUALITIES.iter().position(|q| *q == s.get("Quality")) {
            f.quality = q;
        }
        f.output = OUTPUTS.iter().position(|o| !o.is_empty() && *o == s.get("VICTORY_OUTPUT")).unwrap_or(0);
        f.upscale = UPSCALES.iter().position(|u| !u.is_empty() && *u == s.get("Fsr4K")).unwrap_or(0);
        if let Some(a) = parse("VICTORY_AMBIENT") {
            f.brightness = ((a * 100.0).round() as i32).clamp(20, 120);
        }
        f.ray_tracing = s.get("RayTracing") == "1";
        f.fps60 = !s.get("VICTORY_FRAME_INTERVAL_MS").is_empty();
        f.safe = s.get("Safe") == "1";
        let adapter = s.get("VICTORY_D3D12_ADAPTER");
        f.card = d.cards.iter().position(|c| !adapter.is_empty() && c == adapter).map_or(0, |i| i + 1);
        for (i, (p, _)) in PORTS.iter().enumerate() {
            let v = s.get(&format!("VICTORY_PORT_{p}"));
            if !v.is_empty() {
                f.ports[i] = v == "1";
            }
        }
        if let Some(w) = parse("VICTORY_PIPELINE_WAIT_MS") {
            f.wait = (w as i32).clamp(0, 2000);
        }
        if let Some(w) = parse("VICTORY_PIPELINE_WORKERS") {
            f.workers = (w as i32).clamp(1, 32);
        }
        f.build = usize::from(s.get("Build") == "release");
        f.kbm = s.get("VICTORY_KBM_GTA") != "0";
        if let Some(v) = parse("VICTORY_MOUSE_SENS") {
            f.sens = (v as f32).clamp(0.0, 10.0);
        }
        f.invert_y = s.get("VICTORY_MOUSE_INVERT_Y") == "1";
        f.panel = s.get("VICTORY_PANEL") == "1";
        f.extra = s.get("Extra").replace(';', "\n");
        f
    }

    fn settings(&self, d: &Detected) -> Settings {
        let mut s = Settings::default();
        s.set("GameExe", self.game_path.trim());
        s.set("SteamGridDbKey", self.grid_key.trim());
        s.set("Tuning", "auto");
        if self.engine > 0 {
            s.set("Engine", engine::CHOICES[self.engine]);
        }
        if self.dlss > 0 {
            s.set("NvDlss", DLSS_MODES[self.dlss]);
        }
        if self.frame_gen > 0 {
            s.set("NvFrameGen", FRAME_GENS[self.frame_gen]);
        }
        if !self.custom {
            s.set("Mode", "auto");
            s.set("Console", "auto");
            return s;
        }
        s.set("Mode", "custom");
        s.set("Console", CONSOLES[self.console]);
        s.set("Quality", QUALITIES[self.quality]);
        s.set("VICTORY_OUTPUT", OUTPUTS[self.output]);
        s.set("Fsr4K", UPSCALES[self.upscale]);
        s.set("VICTORY_AMBIENT", num(f64::from(self.brightness) / 100.0));
        if self.ray_tracing {
            s.set("RayTracing", "1");
        }
        if self.fps60 {
            s.set("VICTORY_FRAME_INTERVAL_MS", "16.667");
        }
        if self.safe {
            s.set("Safe", "1");
        }
        if self.card > 0 {
            if let Some(c) = d.cards.get(self.card - 1) {
                s.set("VICTORY_D3D12_ADAPTER", c.as_str());
            }
        }
        for (i, (p, _)) in PORTS.iter().enumerate() {
            s.set(&format!("VICTORY_PORT_{p}"), if self.ports[i] { "1" } else { "0" });
        }
        s.set("VICTORY_PIPELINE_WAIT_MS", self.wait.to_string());
        s.set("VICTORY_PIPELINE_WORKERS", self.workers.to_string());
        if self.build == 1 {
            s.set("Build", "release");
        }
        if self.kbm {
            s.set("VICTORY_KBM_GTA", "1");
            s.set("VICTORY_MOUSE_SENS", num(f64::from(self.sens)));
            if self.invert_y {
                s.set("VICTORY_MOUSE_INVERT_Y", "1");
            }
        } else {
            s.set("VICTORY_KBM_GTA", "0");
        }
        if self.panel {
            s.set("VICTORY_PANEL", "1");
        }
        let mut kept = Vec::new();
        for line in self.extra.lines() {
            let t = line.trim();
            if let Some((k, v)) = t.split_once('=') {
                let k = k.trim().to_uppercase();
                if k.starts_with("VICTORY_") && k.len() > 8 {
                    s.set(&k, v.trim());
                    kept.push(format!("{k}={}", v.trim()));
                }
            }
        }
        s.set("Extra", kept.join(";"));
        s
    }
}

// ---- The app ----------------------------------------------------------------

#[derive(PartialEq)]
enum Page {
    Home,
    Settings,
    Controls,
}

/// The Controls page: the bindings, and the action waiting for a key.
struct ControlsPage {
    controls: controls::Controls,
    /// The action waiting for a key, and the keys already held when it began.
    waiting: Option<(usize, [bool; 256])>,
    note: String,
    reset_asked: bool,
}

impl ControlsPage {
    fn open() -> ControlsPage {
        ControlsPage { controls: controls::Controls::load(), waiting: None, note: String::new(), reset_asked: false }
    }

    fn save(&mut self) {
        // X2Win's engine reads controls.txt; Darner its own bindings.ini (the walking keys).
        self.note = match self.controls.save().and_then(|()| self.controls.save_darner()) {
            Ok(_) => "✔ Saved for both engines".to_owned(),
            Err(e) => format!("Could not save the controls: {e}"),
        };
    }
}

/// Keys and mouse buttons held now (by virtual key).
fn held_keys() -> [bool; 256] {
    unsafe extern "system" {
        fn GetAsyncKeyState(vk: i32) -> i16;
    }
    let mut held = [false; 256];
    for vk in 1..=0xFE_usize {
        // SAFETY: a plain query.
        held[vk] = unsafe { GetAsyncKeyState(vk as i32) } < 0;
    }
    held
}

/// "MOVE FORWARD" as "Move forward".
fn sentence(label: &str) -> String {
    let lower = label.to_lowercase();
    let mut c = lower.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

struct PinDialog {
    which: usize,
    log: String,
    busy: bool,
}

struct SteamDialog {
    direct: bool,
    online: bool,
    log: String,
    busy: bool,
    confirm_close: bool,
}

pub struct App {
    page: Page,
    detected: Option<Detected>,
    detect_rx: Option<Receiver<Detected>>,
    settings: Settings,
    form: Option<Form>,
    background: Option<TextureHandle>,
    logo: Option<TextureHandle>,
    /// The logo's symbol, beside the name in the title bar.
    symbol: Option<TextureHandle>,
    /// The launch animation's pictures, loaded the first time it plays.
    intro_layers: Option<intro::Layers>,
    /// The launch animation, while it plays.
    intro: Option<intro::Intro>,
    game: Option<Child>,
    started: Option<Instant>,
    status: String,
    controls: Option<ControlsPage>,
    /// The low-memory warning is showing: PLAY reads PLAY ANYWAY.
    memory_warned: bool,
    saved_at: Option<Instant>,
    steam: Option<SteamDialog>,
    steam_tx: Sender<(String, bool)>,
    steam_rx: Receiver<(String, bool)>,
    pin: Option<PinDialog>,
    pin_tx: Sender<String>,
    pin_rx: Receiver<String>,
    /// `--screenshots <folder>`: pictures of the pages for the README.
    shots: Option<Shots>,
    /// The settings page's scroll position, held while a picture is taken.
    scroll: Option<f32>,
    /// The launch animation's time in the picture being taken.
    intro_shot: Option<f32>,
}

/// The README's pictures: each page drawn with default settings and a sample game path,
/// saved as PNG files, then the window closes. Nothing is saved to launcher.ini.
struct Shots {
    dir: std::path::PathBuf,
    step: usize,
    frames: u32,
    waiting: Arc<std::sync::atomic::AtomicBool>,
}

const SHOTS: [&str; 5] = ["home", "settings", "settings-more", "steam", "pin"];
/// With X2WIN_INTRO_SHOTS set, the launch animation at these times too.
const INTRO_SHOTS: [f32; 10] = [0.3, 0.6, 0.9, 1.2, 1.5, 1.72, 1.8, 1.88, 2.35, 3.0];

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, shots: Option<std::path::PathBuf>) -> App {
        let mut app = App::open(cc, shots.is_none());
        if let Some(dir) = shots {
            app.settings = Settings::default();
            app.shots = Some(Shots { dir, step: 0, frames: 0, waiting: Default::default() });
        }
        app
    }

    fn open(cc: &eframe::CreationContext<'_>, shortcuts: bool) -> App {
        style(&cc.egui_ctx);
        let (tx, rx) = channel();
        let ctx = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Detected::run());
            ctx.request_repaint();
        });
        let (steam_tx, steam_rx) = channel();
        let (pin_tx, pin_rx) = channel();
        // Start menu shortcuts with the programs' app ids (the taskbar prompt needs them).
        if shortcuts {
            std::thread::spawn(pin::start_shortcuts);
        }
        App {
            page: Page::Home,
            detected: None,
            detect_rx: Some(rx),
            settings: Settings::load(),
            form: None,
            background: load_texture(&cc.egui_ctx, "background.png"),
            logo: load_texture(&cc.egui_ctx, "logo.png"),
            symbol: intro::symbol(&cc.egui_ctx),
            intro_layers: None,
            intro: None,
            game: None,
            started: None,
            status: String::new(),
            controls: None,
            memory_warned: false,
            saved_at: None,
            steam: None,
            steam_tx,
            steam_rx,
            pin: None,
            pin_tx,
            pin_rx,
            shots: None,
            scroll: None,
            intro_shot: None,
        }
    }

    /// One step of `--screenshots`: sets up the page, lets it settle for a
    /// few frames, then asks for a picture of it.
    fn shoot(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;
        let Some(s) = &self.shots else { return };
        ctx.request_repaint();
        if self.detected.is_none() || s.waiting.load(Ordering::SeqCst) {
            return;
        }
        let step = s.step;
        let frames = if std::env::var("X2WIN_INTRO_SHOTS").is_ok() { INTRO_SHOTS.len() } else { 0 };
        if step == SHOTS.len() + frames {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.page = if step == 1 || step == 2 { Page::Settings } else { Page::Home };
        self.intro_shot = step.checked_sub(SHOTS.len()).and_then(|i| INTRO_SHOTS.get(i).copied());
        self.scroll = match step {
            1 => Some(0.0),
            2 => Some(400.0),
            _ => None,
        };
        if step == 3 && self.steam.is_none() {
            self.steam = Some(SteamDialog {
                direct: true,
                online: false,
                log: "Steam has to be closed while the game is added; it is started again after.".to_owned(),
                busy: false,
                confirm_close: false,
            });
        }
        if step >= SHOTS.len() {
            self.pin = None;
        }
        if step == 4 {
            self.steam = None;
            if self.pin.is_none() {
                self.pin = Some(PinDialog { which: 0, log: "Choose a program, then where to put it.".to_owned(), busy: false });
            }
        }
        let Some(s) = &mut self.shots else { return };
        s.frames += 1;
        if s.frames < 20 {
            return;
        }
        s.frames = 0;
        s.step += 1;
        let path = match SHOTS.get(step) {
            Some(name) => s.dir.join(format!("launcher-{name}.png")),
            None => s.dir.join(format!("intro-{:.2}.png", INTRO_SHOTS[step - SHOTS.len()])),
        };
        let waiting = s.waiting.clone();
        waiting.store(true, Ordering::SeqCst);
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            let [w, h] = image.size;
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            if let Err(e) = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                eprintln!("{}: {e}", path.display());
            }
            waiting.store(false, Ordering::SeqCst);
            repaint.request_repaint();
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.detect_rx {
            if let Ok(d) = rx.try_recv() {
                // Kept for Play GTA VI.exe, which starts without detecting.
                let before = self.settings.clone();
                self.settings.set("Vendor", d.vendor.as_str());
                self.settings.set("AutoConsole", d.auto("Console"));
                if self.settings != before && self.shots.is_none() {
                    let _ = self.settings.save();
                }
                let mut form = Form::load(&self.settings, &d);
                if self.shots.is_some() {
                    form.game_path = r"D:\Games\GTA VI\game_scarlett_master.exe".to_owned();
                }
                self.form = Some(form);
                self.detected = Some(d);
                self.detect_rx = None;
            }
        }
        if let Some(child) = &mut self.game {
            match child.try_wait() {
                Ok(Some(code)) => {
                    let ran = self.started.map(|s| s.elapsed()).unwrap_or_default();
                    self.status = if code.success() || ran > Duration::from_secs(60) {
                        "The game closed.".to_owned()
                    } else {
                        "The game stopped early: open Logs to see why.".to_owned()
                    };
                    self.game = None;
                }
                Ok(None) => ctx.request_repaint_after(Duration::from_millis(500)),
                Err(_) => self.game = None,
            }
        }
        while let Ok(line) = self.pin_rx.try_recv() {
            if let Some(dialog) = &mut self.pin {
                dialog.log = line;
                dialog.busy = false;
            }
        }
        while let Ok((line, done)) = self.steam_rx.try_recv() {
            if let Some(dialog) = &mut self.steam {
                dialog.log = line;
                if done {
                    dialog.busy = false;
                }
            }
        }
    }

    fn play(&mut self) {
        // Short of memory: warn once; the next click (PLAY ANYWAY) starts.
        if !self.memory_warned {
            if let Some(w) = game::memory_warning() {
                self.memory_warned = true;
                self.status = w;
                return;
            }
        }
        self.memory_warned = false;
        match game::start(&mut self.settings) {
            Ok((child, engine)) => {
                // The launch animation plays while the game starts (launcher.ini Intro=0: none).
                if self.settings.get("Intro") != "0" {
                    self.intro = Some(intro::Intro::start());
                }
                self.game = Some(child);
                self.started = Some(Instant::now());
                self.status = format!("Starting GTA VI on {}... the first start can take a few minutes.", engine.name());
            }
            Err(e) => self.status = e,
        }
    }

    fn save(&mut self) {
        let (Some(form), Some(d)) = (&self.form, &self.detected) else { return };
        let mut s = form.settings(d);
        for k in settings::KEPT {
            s.set(k, self.settings.get(k));
        }
        self.settings = s;
        match self.settings.save() {
            Ok(()) => self.saved_at = Some(Instant::now()),
            Err(e) => self.status = format!("Could not save launcher.ini: {e}"),
        }
    }

    fn title_bar(&mut self, ui: &mut Ui, rect: Rect) {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 44.0));
        let drag = ui.interact(bar, Id::unique("title-drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        p.rect_filled(bar, 0.0, Color32::from_black_alpha(110));
        let mut x = bar.left() + 18.0;
        if let Some(symbol) = &self.symbol {
            let r = Rect::from_center_size(pos2(x + 14.0, bar.center().y), vec2(30.0, 30.0));
            p.image(symbol.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            x += 36.0;
        }
        p.text(pos2(x, bar.center().y), Align2::LEFT_CENTER, "X2WIN", heavy(16.0), PINK);
        p.text(pos2(x + 58.0, bar.center().y), Align2::LEFT_CENTER, "LAUNCHER", semi(13.0), DIM);
        let mut x = bar.right();
        for (label, close) in [("close", true), ("minimize", false)] {
            let r = Rect::from_min_size(pos2(x - 52.0, bar.top()), vec2(52.0, bar.height()));
            x -= 52.0;
            let b = ui.interact(r, Id::unique(label), Sense::click());
            if b.hovered() {
                ui.painter().rect_filled(r, 0.0, if close { Color32::from_rgb(220, 40, 80) } else { Color32::from_white_alpha(22) });
            }
            let c = r.center();
            let stroke = Stroke::new(1.4, TEXT);
            if close {
                ui.painter().line_segment([c - vec2(6.0, 6.0), c + vec2(6.0, 6.0)], stroke);
                ui.painter().line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)], stroke);
            } else {
                ui.painter().line_segment([c - vec2(6.0, 0.0), c + vec2(6.0, 0.0)], stroke);
            }
            if b.clicked() {
                ui.ctx().send_viewport_cmd(if close {
                    egui::ViewportCommand::Close
                } else {
                    egui::ViewportCommand::Minimized(true)
                });
            }
        }
    }

    fn backdrop(&self, ui: &mut Ui, rect: Rect) {
        let p = ui.painter();
        p.rect_filled(rect, 0.0, INK);
        if let Some(bg) = &self.background {
            let tint = if self.page == Page::Home { Color32::WHITE } else { Color32::from_gray(90) };
            p.image(bg.id(), rect, cover_uv(bg, rect), tint);
        } else {
            gradient_rect(p, rect, 0.0, Color32::from_rgb(60, 14, 70), Color32::from_rgb(110, 40, 30));
        }
        // Shade the left side so the menu reads over the picture.
        let mut mesh = Mesh::default();
        let shade = |a: u8| Color32::from_rgba_premultiplied(8, 4, 16, a);
        let mid = rect.left() + rect.width() * 0.62;
        for (x, a) in [(rect.left(), 235u8), (mid, 120), (rect.right(), 20)] {
            mesh.colored_vertex(pos2(x, rect.top()), shade(a));
            mesh.colored_vertex(pos2(x, rect.bottom()), shade(a));
        }
        for i in 0..2u32 {
            let b = i * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 2, b + 3);
        }
        p.add(egui::Shape::mesh(mesh));
        // A sunset line along the bottom.
        gradient_rect(p, Rect::from_min_size(pos2(rect.left(), rect.bottom() - 3.0), vec2(rect.width(), 3.0)), 0.0, PINK, ORANGE);
    }

    fn home(&mut self, ui: &mut Ui, rect: Rect) {
        let area = Rect::from_min_max(rect.min + vec2(56.0, 70.0), pos2(rect.left() + 600.0, rect.bottom() - 140.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::LEFT)));
        if let Some(logo) = &self.logo {
            let [w, h] = logo.size();
            let height = 150.0f32;
            let size = vec2(height * w as f32 / h as f32, height);
            ui.add(egui::Image::new((logo.id(), size)));
        } else {
            ui.label(egui::RichText::new("GRAND THEFT AUTO").font(heavy(30.0)).color(TEXT));
            ui.label(egui::RichText::new("VI").font(heavy(96.0)).color(PINK));
        }
        ui.add_space(6.0);
        ui.label(egui::RichText::new("The Xbox Series version, on your PC with X2Win").font(semi(17.0)).color(DIM));
        ui.add_space(18.0);

        let running = self.game.is_some();
        let label = if running {
            "GAME RUNNING"
        } else if self.memory_warned {
            "PLAY ANYWAY"
        } else {
            "PLAY"
        };
        if neon_button(&mut ui, label, Kind::Primary, vec2(360.0, 68.0), !running).clicked() {
            self.play();
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if neon_button(ui, "SETTINGS", Kind::Secondary, vec2(174.0, 44.0), true).clicked() {
                if let (Some(d), None) = (&self.detected, &self.form) {
                    self.form = Some(Form::load(&self.settings, d));
                }
                self.page = Page::Settings;
            }
            if neon_button(ui, "ADD TO STEAM", Kind::Secondary, vec2(174.0, 44.0), true).clicked() {
                self.steam = Some(SteamDialog {
                    direct: true,
                    online: !self.settings.get("SteamGridDbKey").is_empty(),
                    log: "Steam has to be closed while the game is added; it is started again after.".to_owned(),
                    busy: false,
                    confirm_close: false,
                });
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if neon_button(ui, "PIN & SHORTCUTS", Kind::Secondary, vec2(174.0, 44.0), true).clicked() {
                self.pin = Some(PinDialog {
                    which: 0,
                    log: "Choose a program, then where to put it.".to_owned(),
                    busy: false,
                });
            }
            if neon_button(ui, "SETUP & UPDATE", Kind::Secondary, vec2(174.0, 44.0), true).clicked() {
                self.status = match setup() {
                    Ok(()) => "Setup is running in its own window.".to_owned(),
                    Err(e) => e,
                };
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if neon_button(ui, "CONTROLS", Kind::Secondary, vec2(174.0, 44.0), true).clicked() {
                self.controls = Some(ControlsPage::open());
                self.page = Page::Controls;
            }
            if neon_button(ui, "OPEN LOGS", Kind::Ghost, vec2(174.0, 44.0), true).clicked() {
                std::fs::create_dir_all(game::logs()).ok();
                let _ = Command::new("explorer.exe").arg(game::logs()).spawn();
            }
        });
        if !self.status.is_empty() {
            ui.add_space(14.0);
            ui.label(egui::RichText::new(&self.status).font(semi(14.0)).color(ORANGE));
        }

        // Your PC, bottom left.
        let info = Rect::from_min_size(pos2(rect.left() + 56.0, rect.bottom() - 128.0), vec2(560.0, 92.0));
        let p = ui.painter();
        p.rect_filled(info, 12.0, CARD);
        p.rect_stroke(info, 12.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let (summary, rec) = match &self.detected {
            Some(d) => (d.summary(), d.recommendation()),
            None => ("Detecting your PC...".to_owned(), String::new()),
        };
        let mode = if self.settings.custom() { "CUSTOM SETTINGS" } else { "AUTOMATIC SETTINGS" };
        let mode = format!("{mode}  ·  {} ENGINE", engine::resolve(&self.settings).0.name().to_uppercase());
        p.text(info.min + vec2(18.0, 14.0), Align2::LEFT_TOP, mode, heavy(13.0), CYAN);
        p.text(info.min + vec2(18.0, 36.0), Align2::LEFT_TOP, summary, semi(14.5), TEXT);
        let rec = egui::text::LayoutJob::simple(rec, body(12.5), DIM, info.width() - 36.0);
        let galley = ui.fonts_mut(|f| f.layout_job(rec));
        ui.painter().galley(info.min + vec2(18.0, 58.0), galley, DIM);
    }

    fn controls_page(&mut self, ui: &mut Ui, rect: Rect) {
        use controls::{ACTIONS, Mode};
        let Some(page) = &mut self.controls else {
            self.page = Page::Home;
            return;
        };
        // Waiting: the first key or mouse button pressed that was not held already.
        if let Some((i, before)) = page.waiting {
            let now = held_keys();
            let pressed = (1..=0xFE_u8).find(|&vk| {
                now[vk as usize] && !before[vk as usize] && !(0x10..=0x12).contains(&vk) && controls::bindable(vk)
            });
            let mut still = before;
            for vk in 0..256 {
                still[vk] &= now[vk];
            }
            page.waiting = Some((i, still));
            match pressed {
                Some(0x1B) => {
                    page.waiting = None;
                    page.note = "Not changed".to_owned();
                }
                Some(vk) if controls::reserved(vk) => {
                    page.note = format!("{} is kept for the game's menus: pick another key", controls::key_name(vk).unwrap_or_default());
                }
                Some(vk) => {
                    page.waiting = None;
                    page.controls.bind(i, vk);
                    let clashes = page.controls.clashes(i, vk);
                    page.save();
                    if let Some(&j) = clashes.first() {
                        page.note = format!("Also on {}: {}", controls::key_name(vk).unwrap_or_default(), sentence(ACTIONS[j].label));
                    }
                }
                None => {}
            }
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }

        let area = Rect::from_min_max(rect.min + vec2(40.0, 60.0), rect.max - vec2(40.0, 20.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::LEFT)));
        let mut back = false;
        ui.horizontal(|ui| {
            back = neon_button(ui, "‹  BACK", Kind::Ghost, vec2(96.0, 36.0), page.waiting.is_none()).clicked();
            ui.add_space(8.0);
            ui.label(egui::RichText::new("CONTROLS").font(heavy(26.0)).color(TEXT));
            ui.add_space(12.0);
            ui.label(egui::RichText::new(&page.note).font(semi(13.5)).color(if page.note.starts_with('✔') { CYAN } else { ORANGE }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if page.reset_asked { "CLICK AGAIN TO RESET" } else { "RESET TO GTA V KEYS" };
                if neon_button(ui, label, Kind::Secondary, vec2(220.0, 36.0), page.waiting.is_none()).clicked() {
                    if page.reset_asked {
                        page.controls = controls::Controls::default();
                        page.reset_asked = false;
                        page.save();
                    } else {
                        page.reset_asked = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Keyboard and mouse like GTA V on PC, for both engines. Click a key, then press the new key or mouse button \
                 (Esc keeps the old one). X2Win's engine: F1 in the game opens the same list; entering or leaving a vehicle (F) \
                 switches between the walking and driving keys, and F4 switches them back if they get out of step. Darner: it gets \
                 the walking keys (it has no driving set), read when the game starts; its F1 MOUSE AND KEYBOARD page changes them \
                 and the mouse sensitivity too.",
            )
            .font(body(13.0))
            .color(DIM),
        );
        ui.add_space(10.0);

        egui::ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            for (mode, title) in [(Mode::Foot, "ON FOOT"), (Mode::Car, "DRIVING"), (Mode::Both, "ALWAYS")] {
                card(ui, title, |ui| {
                    for i in (0..ACTIONS.len()).filter(|&i| ACTIONS[i].mode == mode) {
                        let waiting = page.waiting.is_some_and(|(w, _)| w == i);
                        let shown = if waiting { "Press a key…".to_owned() } else { page.controls.shown(i) };
                        row(ui, &sentence(ACTIONS[i].label), "", |ui| {
                            if ui
                                .add_enabled(!page.controls.keys[i].is_empty() && page.waiting.is_none(), egui::Button::new(
                                    egui::RichText::new("✕").font(semi(13.0)).color(DIM),
                                ).frame(false))
                                .on_hover_text("No key")
                                .clicked()
                            {
                                page.controls.keys[i].clear();
                                page.save();
                            }
                            let colour = if waiting { ORANGE } else if shown == "-" { DIM } else { CYAN };
                            let chip = egui::Button::new(egui::RichText::new(&shown).font(semi(14.0)).color(colour))
                                .min_size(vec2(200.0, 32.0))
                                .corner_radius(8.0)
                                .fill(if waiting { Color32::from_rgb(60, 36, 20) } else { CARD })
                                .stroke(Stroke::new(1.0, if waiting { ORANGE } else { LINE }));
                            if ui.add(chip).on_hover_text("Click, then press the new key").clicked() && page.waiting.is_none() {
                                page.waiting = Some((i, held_keys()));
                                page.reset_asked = false;
                                page.note = format!("Press the new key for {} (Esc keeps the old one)", sentence(ACTIONS[i].label));
                            }
                        });
                    }
                });
            }
        });
        if back {
            self.controls = None;
            self.page = Page::Home;
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, rect: Rect) {
        let area = Rect::from_min_max(rect.min + vec2(40.0, 60.0), rect.max - vec2(40.0, 20.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::LEFT)));
        ui.horizontal(|ui| {
            if neon_button(ui, "‹  BACK", Kind::Ghost, vec2(96.0, 36.0), true).clicked() {
                self.page = Page::Home;
            }
            ui.add_space(8.0);
            ui.label(egui::RichText::new("SETTINGS").font(heavy(26.0)).color(TEXT));
            if let Some(t) = self.saved_at {
                let a = 1.0 - (t.elapsed().as_secs_f32() - 1.2).clamp(0.0, 1.0);
                if a > 0.0 {
                    ui.label(egui::RichText::new("✔ Saved").font(semi(14.0)).color(CYAN.gamma_multiply(a)));
                    ui.ctx().request_repaint();
                }
            }
            if !self.status.is_empty() {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(&self.status).font(semi(13.5)).color(ORANGE));
            }
        });
        ui.add_space(10.0);
        let Some(d) = self.detected.clone() else {
            ui.label(egui::RichText::new("Detecting your PC...").font(semi(16.0)).color(DIM));
            ui.ctx().request_repaint_after(Duration::from_millis(200));
            return;
        };
        let Some(mut f) = self.form.clone() else { return };
        let before = f.clone();
        let (installed, files, menu) = (engine::nvidia_installed(), engine::nvidia_files(), engine::menu_file().is_file());
        let mut message: Option<String> = None;

        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if let Some(y) = self.scroll {
            scroll = scroll.vertical_scroll_offset(y);
        }
        scroll.show(&mut ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            card(ui, "MODE", |ui| {
                row(
                    ui,
                    "How settings are chosen",
                    "Automatic picks the best settings for your PC. Change anything below and it becomes Custom.",
                    |ui| {
                        let mut mode = usize::from(f.custom);
                        if segmented(ui, &mut mode, &["Automatic", "Custom"], 260.0).changed() {
                            if mode == 0 {
                                f = f.reset(&d);
                            } else {
                                f.custom = true;
                            }
                        }
                    },
                );
                ui.label(egui::RichText::new(format!("Detected: {}", d.summary())).font(semi(13.5)).color(CYAN));
                ui.label(egui::RichText::new(format!("Recommended: {}", d.recommendation())).font(body(13.0)).color(DIM));
                ui.add_space(6.0);
                if neon_button(ui, "RESET TO RECOMMENDED", Kind::Secondary, vec2(230.0, 36.0), true).clicked() {
                    f = f.reset(&d);
                }
            });
            card(ui, "ENGINE", |ui| {
                row(
                    ui,
                    "Emulator",
                    "Automatic: Darner (VIctory-NVIDIA's continuation) on NVIDIA cards, X2Win (from Belobug's AMD version) on AMD and other cards",
                    |ui| {
                        segmented(ui, &mut f.engine, &["Automatic", "X2Win", "Darner"], 390.0);
                    },
                );
                let (eng, why) = engine::resolve_with(engine::CHOICES[f.engine], &d.vendor, installed);
                ui.label(egui::RichText::new(format!("Plays with: {} ({why})", eng.name())).font(semi(13.5)).color(CYAN));
                ui.label(
                    egui::RichText::new("Both read the same saves; they are copied aside each time the engine changes.")
                        .font(body(13.0))
                        .color(DIM),
                );
            });
            let (eng, _) = engine::resolve_with(engine::CHOICES[f.engine], &d.vendor, installed);
            let x2 = eng == Engine::X2Win;
            if !x2 {
                card(ui, "DARNER (NVIDIA)", |ui| {
                    let dlss_hint = if files {
                        "NVIDIA's upscaler: a sharper picture. It does not raise the frame rate here"
                    } else {
                        "Needs NVIDIA's DLSS files: GET NVIDIA FILES below"
                    };
                    row(ui, "DLSS", dlss_hint, |ui| {
                        combo(ui, "dlss", &mut f.dlss, &["Off", "DLAA", "Quality", "Balanced", "Performance"]);
                    });
                    row(
                        ui,
                        "Frame generation",
                        "Adds made-up frames between real ones: smoother motion, but the game responds no faster. Turns DLSS on",
                        |ui| {
                            combo(ui, "framegen", &mut f.frame_gen, &["Off", "2x", "3x", "4x"]);
                        },
                    );
                    if f.frame_gen > 0 && f.dlss == 0 {
                        f.dlss = 2;
                    }
                    if !files {
                        ui.add_space(4.0);
                        if neon_button(ui, "GET NVIDIA FILES", Kind::Secondary, vec2(200.0, 36.0), true).clicked() {
                            message = Some(match engine::get_nvidia_files() {
                                Ok(()) => "Getting NVIDIA's files in their own window (about 70 MB, once).".to_owned(),
                                Err(e) => e,
                            });
                        }
                        ui.label(
                            egui::RichText::new("Downloads about 70 MB from NVIDIA's own GitHub, once. Without them: no DLSS and no frame generation.")
                                .font(body(13.0))
                                .color(DIM),
                        );
                    }
                    if menu {
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("Settings saved in the game's F1 menu win over the ones here.")
                                .font(semi(13.5))
                                .color(ORANGE),
                        );
                        if neon_button(ui, "CLEAR F1 MENU SETTINGS", Kind::Secondary, vec2(240.0, 36.0), true).clicked() {
                            let file = engine::menu_file();
                            message = Some(match std::fs::rename(&file, file.with_extension("txt.old")) {
                                Ok(()) => "F1 menu settings cleared (kept as darner-settings.txt.old).".to_owned(),
                                Err(e) => format!("Could not clear the F1 menu settings: {e}"),
                            });
                        }
                    }
                    ui.label(
                        egui::RichText::new("In the game, F1 opens Darner's own menu (picture, DLSS, frame generation, MOUSE AND KEYBOARD, save sharing).")
                            .font(body(13.0))
                            .color(DIM),
                    );
                });
            }
            card(ui, "GAME", |ui| {
                row(ui, "Game program", "game_scarlett_master.exe in your own copy of the game", |ui| {
                    if neon_button(ui, "BROWSE", Kind::Secondary, vec2(96.0, 32.0), true).clicked() {
                        if let Some(p) = browse_exe(&f.game_path) {
                            f.game_path = p;
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut f.game_path).desired_width(250.0));
                });
            });
            // From here on, any change switches to Custom.
            let auto_before = f.clone();
            card(ui, "PICTURE", |ui| {
                if x2 {
                    row(
                        ui,
                        "Graphics quality",
                        "Detail distance (VICTORY_LOD_SCALE): Performance 0.5, Balanced 0.75, Full the game's own; closer detail means fewer draws a frame",
                        |ui| {
                            segmented(ui, &mut f.quality, &["Full", "Balanced", "Performance"], 330.0);
                        },
                    );
                }
                row(ui, "Console profile", "Series S uses less memory (best under 48 GB of RAM); Series X is sharper", |ui| {
                    segmented(ui, &mut f.console, &["Auto", "Series X", "Series S"], 300.0);
                });
                row(ui, "Brightness", "Ambient light (100 = normal)", |ui| {
                    ui.add(egui::Slider::new(&mut f.brightness, 20..=120).suffix(" %"));
                });
                row(ui, "Unlock 60 fps", "Lets the game run past 30 fps (may break timing)", |ui| {
                    toggle(ui, &mut f.fps60);
                });
                if !x2 {
                    return;
                }
                row(ui, "Output resolution", "The window's picture size", |ui| {
                    combo(ui, "output", &mut f.output, &["Native", "1920 x 1080", "2560 x 1440"]);
                });
                // The emulator refuses FSR 4K outside the Series X profile.
                let series_x = f.console == 1;
                if !series_x {
                    f.upscale = 0;
                }
                let hint = if series_x {
                    "AMD FSR: renders lower and sharpens up to 4K"
                } else {
                    "Needs the Series X console profile"
                };
                row(ui, "FSR upscaling to 4K", hint, |ui| {
                    ui.add_enabled_ui(series_x, |ui| combo(ui, "fsr", &mut f.upscale, &["Off", "Quality", "Balanced", "Performance"]));
                });
                row(ui, "Ray tracing", "Better lighting, much slower", |ui| {
                    toggle(ui, &mut f.ray_tracing);
                });
            });
            card(ui, "PERFORMANCE", |ui| {
                let mut cards = vec!["Automatic".to_owned()];
                cards.extend(d.cards.iter().cloned());
                let names: Vec<&str> = cards.iter().map(String::as_str).collect();
                row(ui, "Graphics card", "Which card runs the game", |ui| {
                    combo(ui, "card", &mut f.card, &names);
                });
                row(ui, "Emulator build", "Release is faster; build it once in Setup", |ui| {
                    segmented(ui, &mut f.build, &["diag", "release"], 200.0);
                });
                if !x2 {
                    return;
                }
                row(ui, "Shader wait", "How long a frame waits for a new shader (ms). Lower can show black frames", |ui| {
                    ui.add(egui::Slider::new(&mut f.wait, 0..=2000).suffix(" ms"));
                });
                row(ui, "Shader workers", "Threads that build shaders", |ui| {
                    ui.add(egui::Slider::new(&mut f.workers, 1..=32));
                });
                row(ui, "Safe mode", "Turns the renderer patches off, for crashes", |ui| {
                    toggle(ui, &mut f.safe);
                });
            });
            if x2 {
                card(ui, "RENDERER PATCHES", |ui| {
                    for (i, (_, name)) in PORTS.iter().enumerate() {
                        let hint = match i {
                            1 | 2 => "Off on NVIDIA by default",
                            _ => "",
                        };
                        row(ui, name, hint, |ui| {
                            toggle(ui, &mut f.ports[i]);
                        });
                    }
                });
                card(ui, "CONTROLS", |ui| {
                    row(ui, "Keyboard and mouse", "Play without a controller", |ui| {
                        toggle(ui, &mut f.kbm);
                    });
                    row(ui, "Mouse sensitivity", "", |ui| {
                        ui.add_enabled(f.kbm, egui::Slider::new(&mut f.sens, 0.1..=10.0).fixed_decimals(1));
                    });
                    row(ui, "Invert mouse Y", "", |ui| {
                        ui.add_enabled_ui(f.kbm, |ui| toggle(ui, &mut f.invert_y));
                    });
                });
                card(ui, "ADVANCED", |ui| {
                    row(ui, "Performance overlay", "Frame time and stats on screen", |ui| {
                        toggle(ui, &mut f.panel);
                    });
                    ui.label(egui::RichText::new("More switches, one VICTORY_NAME=value per line (README lists them)").font(body(13.0)).color(DIM));
                    ui.add(
                        egui::TextEdit::multiline(&mut f.extra)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .font(egui::TextStyle::Monospace),
                    );
                });
            }
            if f != auto_before && !f.custom {
                f.custom = true;
            }
            card(ui, "STEAM ARTWORK", |ui| {
                ui.label(egui::RichText::new("Add to Steam makes the cover, banner, hero and icon from your own copy of the game: no key or account needed.").font(body(13.0)).color(DIM));
                row(ui, "SteamGridDB key (optional extra)", "Only if you want community-made art instead (steamgriddb.com, Preferences, API)", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut f.grid_key).password(true).desired_width(300.0));
                });
            });
        });

        if let Some(m) = message {
            self.status = m;
        }
        if f != before {
            self.form = Some(f);
            self.save();
        }
    }

    fn pin_dialog(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(dialog) = &mut self.pin else { return };
        let _block = ui.interact(rect, Id::unique("pin-modal"), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(170));
        let r = Rect::from_center_size(rect.center(), vec2(620.0, 400.0));
        ui.painter().rect_filled(r, 16.0, Color32::from_rgb(20, 13, 36));
        ui.painter().rect_stroke(r, 16.0, Stroke::new(1.5, PINK.gamma_multiply(0.7)), StrokeKind::Inside);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(r.shrink(28.0)).layout(Layout::top_down(Align::LEFT)));
        ui.label(egui::RichText::new("PIN & SHORTCUTS").font(heavy(24.0)).color(TEXT));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Which program?").font(semi(15.0)).color(DIM));
        segmented(&mut ui, &mut dialog.which, &["Play GTA VI (straight into the game)", "X2Win Launcher (this menu)"], 564.0);
        let which = if dialog.which == 0 { Which::Game } else { Which::Launcher };
        ui.add_space(14.0);
        let busy = dialog.busy;
        let mut clicked = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if neon_button(ui, "TASKBAR", Kind::Primary, vec2(180.0, 46.0), !busy).clicked() {
                clicked = Some(0);
            }
            if neon_button(ui, "START MENU", Kind::Secondary, vec2(180.0, 46.0), !busy).clicked() {
                clicked = Some(1);
            }
            if neon_button(ui, "DESKTOP", Kind::Secondary, vec2(180.0, 46.0), !busy).clicked() {
                clicked = Some(2);
            }
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Taskbar uses the Windows 11 \"Pin to taskbar?\" prompt: click Yes in it.")
                .font(body(12.5))
                .color(DIM),
        );
        ui.add_space(12.0);
        ui.label(egui::text::LayoutJob::simple(dialog.log.clone(), semi(14.0), ORANGE, 564.0));
        let bottom = Rect::from_min_size(pos2(r.left() + 28.0, r.bottom() - 72.0), vec2(r.width() - 56.0, 48.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(bottom).layout(Layout::left_to_right(Align::Center)));
        if neon_button(&mut b, "CLOSE", Kind::Secondary, vec2(120.0, 46.0), !busy).clicked() {
            self.pin = None;
            return;
        }
        match clicked {
            Some(0) => {
                dialog.busy = true;
                dialog.log = "Asking Windows... answer the prompt that appears.".to_owned();
                let tx = self.pin_tx.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let line = match pin::request_taskbar(which) {
                        TaskbarResult::Pinned => format!("\"{}\" is pinned to your taskbar.", which.name()),
                        TaskbarResult::AlreadyPinned => format!("\"{}\" is already on your taskbar.", which.name()),
                        TaskbarResult::Declined => "You chose No. Click Taskbar again any time.".to_owned(),
                        TaskbarResult::NotAllowed | TaskbarResult::Failed(_) => {
                            pin::open_apps_folder();
                            format!(
                                "Windows didn't allow the automatic prompt here (it needs a recent Windows 11 update). \
                                 In the Apps window that just opened, right-click \"{}\" and choose Pin to taskbar.",
                                which.name()
                            )
                        }
                    };
                    let _ = tx.send(line);
                    ctx.request_repaint();
                });
            }
            Some(1) => {
                dialog.log = match pin::start_dir().and_then(|d| pin::shortcut(which, &d)) {
                    Ok(_) => {
                        pin::open_apps_folder();
                        format!(
                            "Added to Start (All apps). Windows doesn't let programs pin themselves to the top of Start: \
                             in the Apps window that just opened, right-click \"{}\" and choose Pin to Start.",
                            which.name()
                        )
                    }
                    Err(e) => format!("Could not add it: {e}"),
                };
            }
            Some(_) => {
                dialog.log = match pin::desktop_dir().and_then(|d| pin::shortcut(which, &d)) {
                    Ok(_) => format!("\"{}\" is on your Desktop.", which.name()),
                    Err(e) => format!("Could not add it: {e}"),
                };
            }
            None => {}
        }
    }

    fn steam_dialog(&mut self, ui: &mut Ui, rect: Rect) {
        let Some(dialog) = &mut self.steam else { return };
        let block = ui.interact(rect, Id::unique("steam-modal"), Sense::click());
        ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(170));
        let r = Rect::from_center_size(rect.center(), vec2(600.0, 380.0));
        ui.painter().rect_filled(r, 16.0, Color32::from_rgb(20, 13, 36));
        ui.painter().rect_stroke(r, 16.0, Stroke::new(1.5, PINK.gamma_multiply(0.7)), StrokeKind::Inside);
        let mut ui = ui.new_child(UiBuilder::new().max_rect(r.shrink(28.0)).layout(Layout::top_down(Align::LEFT)));
        ui.label(egui::RichText::new("ADD TO STEAM").font(heavy(24.0)).color(TEXT));
        ui.add_space(8.0);
        ui.label(egui::RichText::new("What should Steam start?").font(semi(15.0)).color(DIM));
        let mut which = usize::from(!dialog.direct);
        segmented(&mut ui, &mut which, &["The game, straight away", "This launcher"], 540.0);
        dialog.direct = which == 0;
        ui.add_space(10.0);
        let has_key = !self.settings.get("SteamGridDbKey").is_empty();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(has_key, |ui| toggle(ui, &mut dialog.online));
            let text = if has_key {
                "Use SteamGridDB community art instead (optional)"
            } else {
                "Community art from SteamGridDB (optional, needs a free key in Settings)"
            };
            ui.label(egui::RichText::new(text).font(semi(14.5)));
        });
        ui.label(
            egui::RichText::new("Artwork is included automatically: cover, banner, hero and icon from your own game files.")
                .font(body(12.5))
                .color(DIM),
        );
        ui.add_space(10.0);
        ui.label(egui::RichText::new(&dialog.log).font(semi(14.0)).color(ORANGE));
        let bottom = Rect::from_min_size(pos2(r.left() + 28.0, r.bottom() - 72.0), vec2(r.width() - 56.0, 48.0));
        let mut b = ui.new_child(UiBuilder::new().max_rect(bottom).layout(Layout::left_to_right(Align::Center)));
        let busy = dialog.busy;
        let label = if dialog.confirm_close { "CLOSE STEAM & ADD" } else { "ADD" };
        let add = neon_button(&mut b, label, Kind::Primary, vec2(220.0, 46.0), !busy).clicked();
        let close = neon_button(&mut b, "CLOSE", Kind::Secondary, vec2(120.0, 46.0), !busy).clicked();
        let _ = block;
        if close {
            self.steam = None;
            return;
        }
        if add {
            let running = steam::steam_running();
            if running && !dialog.confirm_close {
                dialog.confirm_close = true;
                dialog.log = "Steam is open: it has to close while the game is added. Click again to close it.".to_owned();
                return;
            }
            dialog.busy = true;
            dialog.log = "Working...".to_owned();
            let (direct, online) = (dialog.direct, dialog.online && has_key);
            let key = self.settings.get("SteamGridDbKey").to_owned();
            let tx = self.steam_tx.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let say = |line: String, done: bool| {
                    let _ = tx.send((line, done));
                    ctx.request_repaint();
                };
                let result = add_to_steam(direct, online, &key, running, &|l| say(l, false));
                say(result.unwrap_or_else(|e| format!("Could not add it: {e}")), true);
            });
        }
    }
}

fn combo(ui: &mut Ui, id: &str, value: &mut usize, names: &[&str]) {
    let shown = names.get(*value).copied().unwrap_or("");
    egui::ComboBox::from_id_salt(id).width(260.0).selected_text(shown).show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            ui.selectable_value(value, i, *name);
        }
    });
}

fn browse_exe(current: &str) -> Option<String> {
    // The Windows file dialog, through PowerShell (no extra crate).
    let start = std::path::Path::new(current).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Title = 'Choose game_scarlett_master.exe'; $d.Filter = 'Game|game_scarlett_master.exe;*.exe'; \
         $d.InitialDirectory = '{}'; if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}",
        start.replace('\'', "''")
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", &script])
        .creation_flags(crate::detect::NO_WINDOW)
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!path.is_empty()).then_some(path)
}

fn setup() -> Result<(), String> {
    let script = settings::root().join("scripts").join("setup.ps1");
    Command::new("powershell.exe")
        .args(["-NoExit", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .current_dir(settings::root())
        .creation_flags(0x0000_0010) // CREATE_NEW_CONSOLE
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start Setup: {e}"))
}

fn add_to_steam(direct: bool, online: bool, key: &str, was_running: bool, say: &dyn Fn(String)) -> Result<String, String> {
    let exe = settings::root().join(if direct { "Play GTA VI.exe" } else { "X2Win Launcher.exe" });
    if !exe.is_file() {
        return Err(format!("{} is missing: run Setup to build it.", exe.display()));
    }
    let name = if direct { "Grand Theft Auto VI" } else { "Grand Theft Auto VI (X2Win Launcher)" };
    let steam_dir = steam::steam_dir().ok_or("Steam is not installed (no Steam folder found).")?;
    if was_running {
        say("Closing Steam...".to_owned());
        steam::close_steam(&steam_dir);
    }
    let users = steam::users(&steam_dir);
    if users.is_empty() {
        return Err("No Steam account found on this PC: sign in to Steam once first.".to_owned());
    }
    let mut pictures = 0;
    for user in &users {
        let id = steam::add_shortcut(user, name, &exe, &settings::art("icon.ico")).map_err(|e| e.to_string())?;
        say("Putting in the artwork...".to_owned());
        let grid = user.join("config").join("grid");
        std::fs::create_dir_all(&grid).map_err(|e| e.to_string())?;
        pictures = if online { steam::art_from_steamgriddb(key, &grid, id, say) } else { 0 };
        if pictures == 0 {
            pictures = steam::art_from_local(&grid, id);
        }
    }
    if was_running {
        let _ = Command::new(steam_dir.join("steam.exe")).spawn();
    }
    Ok(format!(
        "Done: \"{name}\" is in your Steam library ({} account(s), {pictures} pictures).{}",
        users.len(),
        if was_running { " Steam is starting again." } else { " Start Steam to see it." }
    ))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let rect = ui.max_rect();
        self.backdrop(ui, rect);
        match self.page {
            Page::Home => self.home(ui, rect),
            Page::Settings => self.settings_page(ui, rect),
            Page::Controls => self.controls_page(ui, rect),
        }
        self.title_bar(ui, rect);
        if self.steam.is_some() {
            self.steam_dialog(ui, rect);
        }
        if self.pin.is_some() {
            self.pin_dialog(ui, rect);
        }
        self.intro_frame(ui, &ctx, rect);
        if let Some(t) = self.intro_shot {
            if self.intro_layers.is_none() {
                self.intro_layers = intro::Layers::load(&ctx);
            }
            if let Some(layers) = &self.intro_layers {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("intro")));
                intro::paint_at(&painter, rect, layers, t);
            }
        }
        self.shoot(&ctx);
    }
}

impl App {
    /// The launch animation over everything, while it plays.
    fn intro_frame(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect) {
        let Some(playing) = &self.intro else { return };
        if playing.done() {
            self.intro = None;
            return;
        }
        if self.intro_layers.is_none() {
            self.intro_layers = intro::Layers::load(ctx);
        }
        let Some(layers) = &self.intro_layers else {
            self.intro = None;
            return;
        };
        // On top, and it takes the clicks while it plays.
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("intro")));
        playing.paint(&painter, rect, layers);
        ui.interact(rect, Id::unique("intro-block"), Sense::click_and_drag());
        ctx.request_repaint();
    }
}
