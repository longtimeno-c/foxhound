//! Two translator fixes after Leila patches 0011 (c, d) and 0013
//! (tshadofr/Leila), each behind its own switch, off by default. Both are part
//! of the translation: `victory-gpu`'s shader cache keys on their switches.
//!
//! - [`null_view_size`] (`VICTORY_NULL_VIEW_SIZE=1`): the size fields a
//!   program reads from a descriptor count a view that shows nothing as one
//!   texel and one level, as the console's empty descriptor reads.
//! - [`hdr_clamp`] (`VICTORY_HDR_CLAMP=1`): the float colours a pixel program
//!   writes are held to [-[`HDR_MAX`], [`HDR_MAX`]], a NaN written as it is.
//!
//! (0011 b, `s_min`/`s_max` setting SCC, is `VICTORY_ISA_EXACT`'s, ported from
//! ReVIctory; 0011 a, the legacy multiply-add, is not ported.)

#[cfg(test)]
thread_local! {
    /// [`null_view_size`] and [`hdr_clamp`] for the tests of one thread.
    static FOR_TESTS: std::cell::Cell<[Option<bool>; 2]> = const { std::cell::Cell::new([None; 2]) };
}

/// Runs `f` with [`null_view_size`] and [`hdr_clamp`] set to `null` and `hdr`
/// on this thread (tests).
#[cfg(test)]
pub(crate) fn with_console_ranges<T>(null: bool, hdr: bool, f: impl FnOnce() -> T) -> T {
    FOR_TESTS.with(|c| c.set([Some(null), Some(hdr)]));
    let out = f();
    FOR_TESTS.with(|c| c.set([None; 2]));
    out
}

/// `VICTORY_NULL_VIEW_SIZE=1` (off by default): the size fields a program
/// reads from a descriptor count a view that shows nothing (a texture not there
/// yet, a view the host refused) as one texel and one level. The host reports
/// no texels and no levels for it, and the translation's `count - 1` filled
/// every bit of the console's fields: 65,536 texels each way, sixteen levels.
/// The console's empty descriptor holds 0 there, which reads as one texel and
/// one level. Wrong sizes and LODs for textures not yet resident follow.
pub fn null_view_size() -> bool {
    #[cfg(test)]
    if let Some(on) = FOR_TESTS.with(std::cell::Cell::get)[0] {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_NULL_VIEW_SIZE").is_some_and(|v| v == "1"))
}

/// `VICTORY_HDR_CLAMP=1` (off by default): the float colours a pixel program
/// writes are held to what every HDR format of the console can hold. The title
/// renders light into R9G9B9E5 targets, which clamp at 65408 on the console;
/// the host has no such target and gives it a 16-bit float one, where a value
/// past 65504 is stored as infinity, which the title's tonemap makes black:
/// the black sun and black glitter on water and bright sky. A NaN is written
/// as it is (Leila 0013: held at the top, a NaN in a pass the title averages
/// for its exposure blacked out whole cutscenes).
pub fn hdr_clamp() -> bool {
    #[cfg(test)]
    if let Some(on) = FOR_TESTS.with(std::cell::Cell::get)[1] {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_HDR_CLAMP").is_some_and(|v| v == "1"))
}

/// The largest value [`hdr_clamp`] lets a colour be: R11G11B10_FLOAT's
/// largest, the smallest maximum of the console's HDR formats (R9G9B9E5 ends
/// at 65408, a 16-bit float at 65504).
pub(crate) const HDR_MAX: f32 = 65024.0;
