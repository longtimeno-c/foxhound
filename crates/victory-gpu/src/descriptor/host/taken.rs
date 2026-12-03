//! `VICTORY_STALE_LATER=<frames>`: slots another texture's view made stale keep
//! their picture for so many frames (off by default: they are made null at once).
//!
//! When the title writes a view of a texture over the memory of an older one
//! (`VICTORY_STALE_TEXTURES`), the slots that show the older are made null: what
//! they view is gone. But the host copy still holds the older one's
//! picture. If the title puts a texture with more or fewer levels at the same
//! address and writes its slots one after another, those not written yet read
//! zeros meanwhile: a material solid black for a frame or two. (In the
//! session of 2026-12-03, 11:02, 1,259 slots in 31 minutes with
//! `VICTORY_STALE_TEXTURES=apart`, 40 of them in the five seconds a vest was black;
//! that they are the vest's is not shown.) Also taken were slots the title had
//! given a texture at address 0, which went on showing the one before until then:
//! the default rule takes those for views of one place.
//!
//! With the switch such a slot is made null when its frames have passed and the
//! title has not written it. Meanwhile it holds the older host copy in memory.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use super::{HostHeap, record_key};

/// Frames a stale slot keeps its picture; 0: none.
pub(super) fn frames() -> u64 {
    static FRAMES: OnceLock<u64> = OnceLock::new();
    *FRAMES.get_or_init(|| {
        std::env::var("VICTORY_STALE_LATER").ok().and_then(|v| v.trim().parse().ok()).map_or(0, |n: u64| n.min(600))
    })
}

/// Slots to be made null: the frame, the slot, the record it shows.
#[derive(Default)]
pub(super) struct Taken(Mutex<Vec<(u64, u32, u64)>>);

impl Taken {
    pub(super) fn put(&self, frame: u64, slot: u32, key: u64) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push((frame, slot, key));
    }

    /// Those due in `frame`, out of the list.
    fn due(&self, frame: u64) -> Vec<(u32, u64)> {
        let mut waiting = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut due = Vec::new();
        waiting.retain(|&(at, slot, key)| {
            if at <= frame {
                due.push((slot, key));
            }
            at > frame
        });
        due
    }
}

/// Since the start: slots made null when their frames had passed, and those the
/// title had written by then.
static COUNTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

impl HostHeap {
    /// Makes null the stale slots whose frames have passed, but those whose
    /// record (at `handle`) is another now: they show the new texture, or what
    /// they showed until it is there.
    pub(crate) fn texture_slots_taken(&self, frame: u64, handle: impl Fn(u32) -> Option<u64>) {
        if frames() == 0 {
            return;
        }
        for (slot, key) in self.taken.due(frame) {
            let made = self.made.lock(slot);
            let shows = self.made.get(slot) == Some(key);
            let written = !shows || handle(slot).is_none_or(|handle| record_key(handle) != key);
            if !written {
                let gray = self.unmake(slot);
                drop(made);
                self.slot_taken(slot, key, gray);
            }
            let n = COUNTS[usize::from(written)].fetch_add(1, Relaxed);
            if n.is_multiple_of(1000) {
                tracing::info!(
                    "slots made stale that kept their picture (VICTORY_STALE_LATER={}), since the start: {} made null after their frames, {} written again by then",
                    frames(),
                    COUNTS[0].load(Relaxed),
                    COUNTS[1].load(Relaxed)
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_due_when_their_frames_have_passed() {
        let taken = Taken::default();
        taken.put(10, 1, 100);
        taken.put(12, 2, 200);
        assert_eq!(taken.due(9), []);
        assert_eq!(taken.due(10), [(1, 100)]);
        assert_eq!(taken.due(11), []);
        assert_eq!(taken.due(20), [(2, 200)]);
        assert_eq!(taken.due(20), []);
    }
}
