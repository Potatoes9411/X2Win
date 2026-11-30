//! The title's level-of-detail scale (`VICTORY_LOD_SCALE`; off without it):
//! one load in the title's code changed at load, compared byte for byte
//! first and left alone, said so, if it differs (another build).
//!
//! What the title does (game_scarlett_master.exe 1.0.2.1, image offsets):
//! the settings are applied by +0x22434a0 (see [`crate::resolution`]) from
//! a flat copy of them (`rsi`). Its advanced graphics lie there in the
//! order of `settings.xml`'s `advancedGraphics`: `lodScale` at +0xd4, the
//! thirteen `texLodScale_*` at +0xd8..+0x10c (`texLodScale_LOD`, the 2.0
//! of the run 2, 4, 8, 16, 32, at +0xf8), `smallCullThreshold` at +0x10c and
//! `maxTexUpgradesPerFrame` at +0x110 (the globals they go to hold 1.0 and
//! the integer 5 before, as the file's defaults). At +0x224360a it loads
//! `lodScale` into xmm0, stores it in the one global the renderer reads it
//! from (+0xa15e200: the getter +0x45f460, and +0x3e579ed divides by it
//! every frame), and calls +0x5edebc0 with it (50 + 950 x clamp(lodScale,
//! 0, 1) into +0x6b520b0). No other code writes that global but two static
//! initialisers. The console build fills the flat copy from its own preset
//! (lodScale 1.0, whatever the file says), which is why the file's value,
//! and a value written into the copies at run time (after this ran), change
//! nothing.
//!
//! Here the load reads a constant placed in the padding after +0x22420d5
//! instead, so the global and the call get `VICTORY_LOD_SCALE`.
//!
//! Not done: `grassLod` (+0xc8 of the copy, 0.8 in the presets, 1.0 live)
//! is not read by +0x22434a0, and where it is read was not found.

use crate::frame_rate::Patched;
use crate::resolution::Site;

/// +0x22434a0 at +0x224360a: `vmovss xmm0, [rsi+0D4h]` (the settings'
/// `lodScale`), before `vmovss [+0xa15e200], xmm0` and the call of +0x5edebc0.
pub const LOD_LOAD: Site = Site {
    at: 0x224360a,
    what: "settings' lodScale applied",
    bytes: &[0xc5, 0xfa, 0x10, 0x86, 0xd4, 0x00, 0x00, 0x00],
};

/// The store and call after [`LOD_LOAD`], compared (not changed) so that the
/// load is changed only where they follow it.
pub const LOD_USE: Site = Site {
    at: 0x2243612,
    what: "lodScale's global and its call",
    bytes: &[0xc5, 0xfa, 0x11, 0x05, 0xe6, 0xab, 0xf1, 0x07, 0xe8, 0xa1, 0xb5, 0xc9, 0x03],
};

/// Padding between +0x22420d5 (`ret`) and +0x22420e0: where the asked scale
/// is put.
pub const LOD_SLOT: Site = Site {
    at: 0x22420d8,
    what: "padding for the lodScale asked for",
    bytes: &[0xcc, 0xcc, 0xcc, 0xcc],
};

/// The global the title keeps `lodScale` in, and the function called with it.
pub const LOD_GLOBAL: usize = 0xa15e200;
pub const LOD_CALL: usize = 0x5edebc0;

/// `VICTORY_LOD_SCALE=<s>`, 0.1 to 1.0 (the title clamps it to 0..1 for one
/// of its uses and divides by it for another). `None` if unset or out of
/// range (said why).
pub fn asked_lod_scale() -> Option<f32> {
    let spec = std::env::var("VICTORY_LOD_SCALE").ok()?;
    let scale = parse_lod_scale(&spec);
    if scale.is_none() {
        eprintln!("VIctory: VICTORY_LOD_SCALE={spec}: expected 0.1 to 1.0");
    }
    scale
}

pub fn parse_lod_scale(spec: &str) -> Option<f32> {
    spec.trim().parse::<f32>().ok().filter(|s| (0.1..=1.0).contains(s))
}

/// What goes at [`LOD_LOAD`]: `vmovss xmm0, [rip+d]`, reading [`LOD_SLOT`].
pub fn lod_load_code() -> Vec<u8> {
    let next = LOD_LOAD.at + 8;
    let mut c = vec![0xc5, 0xfa, 0x10, 0x05];
    c.extend(((LOD_SLOT.at as i64 - next as i64) as i32).to_le_bytes());
    c
}

/// Applies `VICTORY_LOD_SCALE` if set; a line in the log and on standard
/// output.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize) {
    let Some(scale) = asked_lod_scale() else {
        return;
    };
    // SAFETY: the caller's promise.
    let done = unsafe {
        match crate::resolution::matches(base, size, &LOD_USE) {
            Patched::Done => match crate::resolution::matches(base, size, &LOD_LOAD) {
                Patched::Done => match crate::resolution::write(base, size, &LOD_SLOT, &scale.to_le_bytes()) {
                    Patched::Done => crate::resolution::write(base, size, &LOD_LOAD, &lod_load_code()),
                    other => other,
                },
                other => other,
            },
            other => other,
        }
    };
    let offset = format!("{:#x}", LOD_LOAD.at);
    match done {
        Patched::Done => tracing::info!(site = %offset, what = LOD_LOAD.what, value = scale, "lod: patched"),
        Patched::Differs => tracing::warn!(site = %offset, what = LOD_LOAD.what, "lod: not patched, the title's bytes there are not the ones expected (another build?)"),
        Patched::Failed(why) => tracing::warn!(site = %offset, what = LOD_LOAD.what, why, "lod: not patched"),
    }
    println!("lod: {} ({scale}) at title+{offset}: {done:?}", LOD_LOAD.what);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_parses() {
        assert_eq!(parse_lod_scale("0.5"), Some(0.5));
        assert_eq!(parse_lod_scale(" 1 "), Some(1.0));
        assert_eq!(parse_lod_scale("0.1"), Some(0.1));
        assert_eq!(parse_lod_scale("0.05"), None, "the title divides by it");
        assert_eq!(parse_lod_scale("1.5"), None);
        assert_eq!(parse_lod_scale("far"), None);
    }

    /// The store and call compared after the load are the ones the module's
    /// notes say: the global +0xa15e200 and +0x5edebc0.
    #[test]
    fn the_load_is_the_one_before_the_global_and_the_call() {
        assert_eq!(LOD_LOAD.at + LOD_LOAD.bytes.len(), LOD_USE.at);
        let b = LOD_USE.bytes;
        assert_eq!(b[..4], [0xc5, 0xfa, 0x11, 0x05], "vmovss [rip+d], xmm0");
        let store = LOD_USE.at + 8 + i32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        assert_eq!(store, LOD_GLOBAL);
        assert_eq!(b[8], 0xe8);
        let call = (LOD_USE.at + 13) as i64 + i64::from(i32::from_le_bytes(b[9..13].try_into().unwrap()));
        assert_eq!(call, LOD_CALL as i64);
        // The load: vmovss xmm0, [rsi+disp32] with disp 0xd4.
        assert_eq!(LOD_LOAD.bytes[..4], [0xc5, 0xfa, 0x10, 0x86]);
        assert_eq!(u32::from_le_bytes(LOD_LOAD.bytes[4..8].try_into().unwrap()), 0xd4);
    }

    #[test]
    fn the_new_load_reads_the_slot() {
        let c = lod_load_code();
        assert_eq!(c.len(), LOD_LOAD.bytes.len(), "the same length");
        assert_eq!(c[..4], [0xc5, 0xfa, 0x10, 0x05], "vmovss xmm0, [rip+d]");
        let at = (LOD_LOAD.at + 8) as i64 + i64::from(i32::from_le_bytes(c[4..8].try_into().unwrap()));
        assert_eq!(at, LOD_SLOT.at as i64);
        // The slot lies in the padding between +0x22420d5's ret and +0x22420e0.
        assert!(LOD_SLOT.at > 0x22420d5 && LOD_SLOT.at + 4 <= 0x22420e0);
    }

    #[cfg(windows)]
    #[test]
    fn written_only_over_the_titles_bytes() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, VirtualAlloc, VirtualFree, VirtualProtect};
        // A fake image as large as the title's code, with the three sites.
        let size = 0x2244000;
        // SAFETY: fresh memory of our own, read-only to code as the image's is.
        unsafe {
            let place = VirtualAlloc(std::ptr::null(), size, MEM_COMMIT | MEM_RESERVE, 0x04) as *mut u8;
            assert!(!place.is_null());
            for site in [&LOD_LOAD, &LOD_USE, &LOD_SLOT] {
                std::ptr::copy_nonoverlapping(site.bytes.as_ptr(), place.add(site.at), site.bytes.len());
            }
            let mut old = 0;
            VirtualProtect(place.cast(), size, PAGE_EXECUTE_READ, &mut old);
            let base = place as usize;
            assert_eq!(crate::resolution::write(base, size, &LOD_SLOT, &0.5f32.to_le_bytes()), Patched::Done);
            assert_eq!(crate::resolution::write(base, size, &LOD_LOAD, &lod_load_code()), Patched::Done);
            assert_eq!(std::slice::from_raw_parts(place.add(LOD_SLOT.at), 4), 0.5f32.to_le_bytes());
            assert_eq!(std::slice::from_raw_parts(place.add(LOD_LOAD.at), 8), lod_load_code().as_slice());
            // Done once: the bytes differ now.
            assert_eq!(crate::resolution::write(base, size, &LOD_LOAD, &lod_load_code()), Patched::Differs);
            VirtualFree(place.cast(), 0, MEM_RELEASE);
        }
    }
}
