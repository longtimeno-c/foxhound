//! `VICTORY_KEEP_SHOWN=3`: texture slots written after the frame's texture
//! pass get a pass of their own before the next draw that picks from the heap.
//! After SandBar 77d3cbc3f (trustno1-coder).
//!
//! The pass that uploads the textures shaders pick by an index runs once a
//! frame. A slot written with a new texture after it waited for the next
//! frame's, and a draw that reads it meanwhile shows the gray texture, or with
//! `VICTORY_KEEP_SHOWN=2` the texture the slot held before, which may be any
//! other of the title's. (Log of 2026-12-02, 21:27, 20 minutes: 750,000 slots
//! shown late, about a frame each; 176,000 of them an unrelated texture
//! meanwhile.) With 3 such a slot keeps what it showed as with 2, and is
//! hurried: the next draw runs the pass again, `VICTORY_HURRY_PASSES` times a
//! frame at most. With `VICTORY_TEXTURES_LAND_US` its upload can then land
//! before the lists that read it run.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::{HostHeap, Kin, View};

/// Whether slots are hurried.
fn on() -> bool {
    super::keep_shown() == 3
}

/// Hurried passes a frame at most, for each heap (`VICTORY_HURRY_PASSES`, 4).
/// Each looks through the whole queue and may take as long as the frame's own
/// pass (`VICTORY_TEXTURE_STAGE_MS`, or what is left of the frame's
/// `VICTORY_TEXSPK_PASS_MS`), on the thread that records the draw.
fn most() -> u32 {
    static MOST: OnceLock<u32> = OnceLock::new();
    *MOST.get_or_init(|| std::env::var("VICTORY_HURRY_PASSES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(4))
}

/// A heap's hurried slots.
#[derive(Default)]
pub(super) struct Hurry {
    /// Slots hurried since the last pass took them.
    pending: AtomicU64,
    /// The frame `passes` counts for.
    frame: AtomicU64,
    passes: AtomicU32,
    /// Held while a texture pass of the heap runs, when slots are hurried.
    pass: Mutex<()>,
}

/// Since the start: slots hurried, hurried passes, slots they were run for,
/// their microseconds, and draws that found another pass running.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// Whether a slot that waits for its new texture is hurried: not a buffer's
/// (the buffer pass makes it), and not one written with another view of the
/// texture it shows.
fn hurried(kin: Option<Kin>, texture: bool) -> bool {
    texture && kin != Some(Kin::Same)
}

/// Whether a hurried pass runs now: for slots `pending`, after the frame's own
/// pass (`own_ran`; it takes what was written before it), with fewer than
/// `most` run this frame.
fn pass_due(pending: u64, own_ran: bool, passes: u32, most: u32) -> bool {
    pending > 0 && own_ran && passes < most
}

/// Held while a hurried pass runs; its end counts the pass's time.
pub(crate) struct Pass<'a> {
    began: std::time::Instant,
    _held: MutexGuard<'a, ()>,
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        COUNTS[3].fetch_add(self.began.elapsed().as_micros() as u64, Relaxed);
        let n = COUNTS[1].load(Relaxed);
        if n == 1 || n.is_multiple_of(1000) {
            let [slots, passes, taken, micros, busy] = COUNTS.each_ref().map(|n| n.load(Relaxed));
            tracing::info!(
                "texture slots hurried (VICTORY_KEEP_SHOWN=3), since the start: {slots}; {passes} passes of {:.2} ms for {taken} of them, {busy} draws found a pass running",
                micros as f64 / passes.max(1) as f64 / 1e3
            );
        }
    }
}

impl HostHeap {
    /// A slot was written with `view`, which is not shown yet; `kin`: how the
    /// texture it showed is related, if it showed one.
    pub(super) fn hurry_written(&self, kin: Option<Kin>, view: &View) {
        if !self.sampler && on() && hurried(kin, super::is_texture_view(view)) {
            self.hurry.pending.fetch_add(1, Relaxed);
            COUNTS[0].fetch_add(1, Relaxed);
        }
    }

    /// Whether a draw about to pick from this heap runs the texture pass again
    /// first; what to hold while it does.
    pub(crate) fn hurry_pass(&self, frame: u64) -> Option<Pass<'_>> {
        if self.hurry.pending.load(Relaxed) == 0 || !on() {
            return None;
        }
        if self.hurry.frame.swap(frame, Relaxed) != frame {
            self.hurry.passes.store(0, Relaxed);
        }
        let own_ran = self.buffer_frame.load(Relaxed) == frame;
        if !pass_due(self.hurry.pending.load(Relaxed), own_ran, self.hurry.passes.load(Relaxed), most()) {
            return None;
        }
        let Ok(held) = self.hurry.pass.try_lock() else {
            COUNTS[4].fetch_add(1, Relaxed);
            return None;
        };
        let taken = self.hurry.pending.swap(0, Relaxed);
        if taken == 0 {
            return None;
        }
        self.hurry.passes.fetch_add(1, Relaxed);
        COUNTS[1].fetch_add(1, Relaxed);
        COUNTS[2].fetch_add(taken, Relaxed);
        Some(Pass { began: std::time::Instant::now(), _held: held })
    }

    /// What the frame's own texture pass holds while it runs, when slots are
    /// hurried: no hurried pass beside it.
    pub(crate) fn texture_pass_guard(&self) -> Option<MutexGuard<'_, ()>> {
        on().then(|| {
            let held = self.hurry.pass.lock().unwrap_or_else(|e| e.into_inner());
            self.hurry.pending.store(0, Relaxed);
            held
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3 keeps what 2 keeps; every new texture is hurried but another view of
    /// the one shown.
    #[test]
    fn new_textures_are_hurried_and_kept_as_at_2() {
        for kin in [Kin::Same, Kin::Moved, Kin::Sized, Kin::Other, Kin::None] {
            assert_eq!(kin.kept(3), kin.kept(2), "{kin:?}");
            assert_eq!(hurried(Some(kin), true), kin != Kin::Same, "{kin:?}");
            assert!(!hurried(Some(kin), false), "{kin:?}: a buffer");
        }
        assert!(hurried(None, true), "showed nothing before");
    }

    #[test]
    fn a_hurried_pass_waits_for_the_frames_own_and_has_a_count() {
        assert!(pass_due(1, true, 0, 4));
        assert!(pass_due(9, true, 3, 4));
        assert!(!pass_due(0, true, 0, 4), "nothing waits");
        assert!(!pass_due(1, false, 0, 4), "the frame's own pass takes them");
        assert!(!pass_due(1, true, 4, 4), "as many as a frame may have");
        assert!(!pass_due(1, true, 0, 0), "VICTORY_HURRY_PASSES=0");
    }
}
