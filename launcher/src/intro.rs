//! The launch animation: the X2Win logo builds itself over the launcher when
//! PLAY starts the game, with its sounds (`logo/INTRO.md` has the timeline,
//! taken from Opera GX's startup). 3.8 seconds; launcher.ini `Intro=0` leaves it out.
//!
//! The logo comes as layers (`logo/`): two palm leaves, each drawn in behind a
//! spark that sweeps along it, the sunset, and the name. A leaf's "drawn so far"
//! part is the picture cut by a moving line, made as a small mesh.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use std::time::Instant;

pub const LENGTH: f32 = 3.8;

/// The sounds, one track timed to the pictures (made with ElevenLabs, see INTRO.md).
static SOUND: &[u8] = include_bytes!("../logo/intro.wav");

pub struct Layers {
    cyan: TextureHandle,
    pink: TextureHandle,
    sun: TextureHandle,
    word: TextureHandle,
    word_aspect: f32,
}

fn texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> Option<(TextureHandle, f32)> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let aspect = img.width() as f32 / img.height() as f32;
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some((ctx.load_texture(name, color, TextureOptions::LINEAR), aspect))
}

/// The logo's small symbol, for the title bar.
pub fn symbol(ctx: &egui::Context) -> Option<TextureHandle> {
    texture(ctx, "x2win-symbol", include_bytes!("../logo/symbol-64.png")).map(|t| t.0)
}

impl Layers {
    pub fn load(ctx: &egui::Context) -> Option<Layers> {
        let (cyan, _) = texture(ctx, "intro-cyan", include_bytes!("../logo/leaf-cyan.png"))?;
        let (pink, _) = texture(ctx, "intro-pink", include_bytes!("../logo/leaf-pink.png"))?;
        let (sun, _) = texture(ctx, "intro-sun", include_bytes!("../logo/sun.png"))?;
        let (word, word_aspect) = texture(ctx, "intro-word", include_bytes!("../logo/wordmark.png"))?;
        Some(Layers { cyan, pink, sun, word, word_aspect })
    }
}

pub struct Intro {
    began: Instant,
}

impl Intro {
    pub fn start() -> Intro {
        play_sound();
        Intro { began: Instant::now() }
    }

    pub fn done(&self) -> bool {
        self.began.elapsed().as_secs_f32() >= LENGTH
    }

    /// Paints the frame for now over `rect`.
    pub fn paint(&self, painter: &egui::Painter, rect: Rect, layers: &Layers) {
        paint_at(painter, rect, layers, self.began.elapsed().as_secs_f32());
    }
}

impl Drop for Intro {
    fn drop(&mut self) {
        stop_sound();
    }
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(sound: *const u8, module: *mut core::ffi::c_void, flags: u32) -> i32;
}
const SND_ASYNC: u32 = 0x1;
const SND_NODEFAULT: u32 = 0x2;
const SND_MEMORY: u32 = 0x4;

fn play_sound() {
    // SAFETY: a whole WAV file that lives as long as the program.
    unsafe { PlaySoundW(SOUND.as_ptr(), std::ptr::null_mut(), SND_ASYNC | SND_MEMORY | SND_NODEFAULT) };
}

fn stop_sound() {
    // SAFETY: no sound: stops the one playing.
    unsafe { PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0) };
}

/// 0 before `from`, 1 after `to`, smooth between.
fn span(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}
fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x).powi(3)
}
fn ease_in_out(x: f32) -> f32 {
    if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 }
}
fn lerp(a: f32, b: f32, x: f32) -> f32 {
    a + (b - a) * x
}

fn white(alpha: f32) -> Color32 {
    Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Adds light instead of covering: a premultiplied colour with no alpha.
fn light(amount: f32) -> Color32 {
    let v = (amount.clamp(0.0, 1.0) * 255.0) as u8;
    Color32::from_rgba_premultiplied(v, v, v, 0)
}

/// A polygon in a picture's own 0..1 square, cut by the planes `n·uv <= k`
/// (Sutherland-Hodgman, one plane at a time).
fn clip(planes: &[(Vec2, f32)]) -> Vec<Vec2> {
    let mut poly = vec![vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)];
    for &(n, k) in planes {
        let side = |p: Vec2| n.dot(p) - k;
        let mut out = Vec::new();
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let (da, db) = (side(a), side(b));
            if da <= 0.0 {
                out.push(a);
            }
            if (da <= 0.0) != (db <= 0.0) {
                out.push(a + (b - a) * (da / (da - db)));
            }
        }
        // A line through a corner gives that point twice.
        out.dedup_by(|a, b| (*a - *b).length() < 1e-5);
        while out.len() > 1 && (out[0] - out[out.len() - 1]).length() < 1e-5 {
            out.pop();
        }
        poly = out;
        if poly.is_empty() {
            break;
        }
    }
    poly
}

/// `texture` over `at`, only its part inside `planes`, tinted.
fn image_part(painter: &egui::Painter, texture: &TextureHandle, at: Rect, planes: &[(Vec2, f32)], tint: Color32) {
    let poly = clip(planes);
    if poly.len() < 3 {
        return;
    }
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for uv in &poly {
        let pos = at.min + vec2(uv.x * at.width(), uv.y * at.height());
        mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(uv.x, uv.y), color: tint });
    }
    for i in 1..poly.len() as u32 - 1 {
        mesh.indices.extend([0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));
}

fn image(painter: &egui::Painter, texture: &TextureHandle, at: Rect, tint: Color32) {
    painter.image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

/// A spark: a hot white core in a coloured glow, with a fading trail behind it.
fn spark(painter: &egui::Painter, at: Pos2, back: Vec2, colour: Color32, size: f32, alpha: f32) {
    for i in (1..=10).rev() {
        let f = i as f32 / 10.0;
        let p = at - back * f;
        let c = colour.gamma_multiply(alpha * (1.0 - f) * 0.7);
        painter.circle_filled(p, size * (1.0 - f * 0.6), c);
    }
    for (r, a) in [(4.0, 0.08), (2.6, 0.16), (1.7, 0.32)] {
        painter.circle_filled(at, size * r, colour.gamma_multiply(alpha * a));
    }
    painter.circle_filled(at, size, white(alpha));
}

/// The frame at `t` seconds.
pub fn paint_at(painter: &egui::Painter, rect: Rect, l: &Layers, t: f32) {
    let fade_in = span(t, 0.0, 0.12);
    let fade_out = 1.0 - span(t, 3.3, LENGTH);
    let all = fade_in * fade_out;
    painter.rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(9, 7, 14, (all * 255.0) as u8));
    if t < 0.12 {
        return;
    }
    let c = rect.center();
    let s0 = rect.width().min(rect.height()) * 0.55;

    // The symbol shrinks and lifts while the name comes in (1.65-1.84), with a punch on landing.
    let m = ease_in_out(span(t, 1.65, 1.84));
    let punch = 1.0 + 0.05 * (1.0 - span(t, 1.84, 2.05)) * span(t, 1.83, 1.84);
    let size = lerp(s0, s0 * 0.6, m) * punch;
    let centre = pos2(c.x, lerp(c.y, c.y - s0 * 0.24, m));
    let sym = Rect::from_center_size(centre, Vec2::splat(size));
    let to = |uv: Vec2| sym.min + uv * sym.width();

    // The glow builds to 1.45, breathes, and holds.
    let glow = span(t, 0.9, 1.45) * (0.75 + 0.25 * (t * 5.0).sin().abs());

    // The sunset fades in behind the crossing.
    let sun = ease_out(span(t, 1.1, 1.45));
    if sun > 0.0 {
        let r = Rect::from_center_size(centre, Vec2::splat(size * lerp(0.7, 1.0, sun)));
        image(painter, &l.sun, r, white(sun * all));
    }

    // The leaves: cyan from the top left to the bottom right, pink from the top
    // right to the bottom left. A spark streaks in to the leaf's end (0.15-0.55),
    // then sweeps along it with the leaf drawn behind (0.55-1.25).
    let leaves = [
        (&l.cyan, vec2(0.02, 0.02), vec2(0.98, 0.98), Color32::from_rgb(40, 240, 255)),
        (&l.pink, vec2(0.98, 0.02), vec2(0.02, 0.98), Color32::from_rgb(255, 40, 170)),
    ];
    let enter = ease_out(span(t, 0.15, 0.55));
    let sweep = ease_in_out(span(t, 0.55, 1.25));
    for (texture, from, to_uv, colour) in leaves {
        let dir = (to_uv - from).normalized();
        let length = (to_uv - from).length();
        if sweep >= 1.0 {
            image(painter, texture, sym, white(all));
            if glow > 0.0 {
                image(painter, texture, sym.expand(size * 0.015), light(glow * 0.22 * all));
            }
        } else if sweep > 0.0 {
            // Drawn up to the spark: uv·dir <= from·dir + sweep * length.
            let k = from.dot(dir) + sweep * length;
            image_part(painter, texture, sym, &[(dir, k)], white(all));
        }
        if t >= 0.15 && sweep < 1.0 {
            let head = if t < 0.55 {
                // In from beyond the corner.
                to(from) - dir * size * 0.9 * (1.0 - enter)
            } else {
                to(from + dir * sweep * length)
            };
            let back = dir * size * if t < 0.55 { 0.25 } else { 0.12 };
            spark(painter, head, back, colour, size * 0.012, all);
        }
    }
    // The sparks burst where the leaves end.
    let burst = span(t, 1.25, 1.45);
    if burst > 0.0 && burst < 1.0 {
        for (p, colour) in [(to(vec2(0.98, 0.98)), Color32::from_rgb(40, 240, 255)), (to(vec2(0.02, 0.98)), Color32::from_rgb(255, 40, 170))] {
            painter.circle_filled(p, size * (0.02 + burst * 0.08), colour.gamma_multiply((1.0 - burst) * 0.35 * all));
        }
    }

    // The name: smears in from below (1.65-1.84) in a blur, then lands sharp.
    let word_w = s0 * 1.05;
    let word_size = vec2(word_w, word_w / l.word_aspect);
    let word_y = lerp(c.y + s0 * 0.75, c.y + s0 * 0.27, ease_out(span(t, 1.65, 1.84)));
    if t >= 1.65 {
        let landed = t >= 1.84;
        let at = Rect::from_center_size(pos2(c.x, word_y), word_size * punch);
        if !landed {
            // The blur: copies trailing behind, fainter further back.
            for i in 1..=5 {
                let back = Rect::from_center_size(pos2(c.x, word_y + i as f32 * s0 * 0.05), word_size);
                image(painter, &l.word, back, white(0.12 * (6 - i) as f32 / 5.0 * all));
            }
        }
        let a = if landed { 1.0 } else { span(t, 1.65, 1.84) * 0.7 };
        image(painter, &l.word, at, white(a * all));
        // The shine: a bright band sweeps across the name (2.2-2.5).
        let shine = span(t, 2.2, 2.5);
        if shine > 0.0 && shine < 1.0 {
            let d = vec2(1.0, -0.35).normalized();
            let at_k = lerp(-0.4, 1.3, shine);
            let bright = (shine * std::f32::consts::PI).sin();
            image_part(painter, &l.word, at, &[(d, at_k + 0.07), (-d, -(at_k - 0.07))], light(0.85 * bright * all));
        }
    }

    // The landing flash: the logo itself lights up, then settles.
    let flash = 1.0 - span(t, 1.84, 2.15);
    if t >= 1.84 && flash > 0.0 {
        let f = flash * flash * all;
        for texture in [&l.cyan, &l.pink, &l.sun] {
            image(painter, texture, sym.expand(size * 0.02 * f), light(0.6 * f));
        }
        let at = Rect::from_center_size(pos2(c.x, word_y), word_size * punch);
        image(painter, &l.word, at, light(0.5 * f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_keeps_the_part_behind_the_line() {
        // Everything with u + v <= 1 (the top left half).
        let d = vec2(1.0, 1.0).normalized();
        let poly = clip(&[(d, d.dot(vec2(0.5, 0.5)))]);
        assert_eq!(poly.len(), 3, "{poly:?}");
        assert!(poly.iter().all(|p| p.x + p.y <= 1.0 + 1e-5));
        assert!(clip(&[(d, -1.0)]).is_empty());
        assert_eq!(clip(&[(d, 5.0)]).len(), 4);
        // A band is two planes.
        assert!(clip(&[(vec2(1.0, 0.0), 0.6), (vec2(-1.0, 0.0), -0.4)]).iter().all(|p| (0.4 - 1e-5..=0.6 + 1e-5).contains(&p.x)));
    }

    #[test]
    fn the_sound_is_a_wav_file() {
        assert_eq!(&SOUND[..4], b"RIFF");
        assert_eq!(&SOUND[8..12], b"WAVE");
    }

    #[test]
    fn the_timeline_runs_through() {
        assert_eq!(span(0.0, 1.0, 2.0), 0.0);
        assert_eq!(span(3.0, 1.0, 2.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
    }
}
