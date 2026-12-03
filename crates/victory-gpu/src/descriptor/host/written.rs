//! `VICTORY_WRITTEN_NEUTRAL`: what a slot shows from the moment the title writes
//! a placed texture's view into it until the texture pass gets to it.
//!
//! Such a slot is made later ([`HostHeap::mirror`](super::HostHeap::mirror)): a
//! slot that shows nothing worth keeping got a null view until then, so the
//! material read zeros, and was black for a frame or more. (Not changed by
//! `VICTORY_NEUTRAL_PENDING=1`: that is for texture objects that wait and for
//! slots taken back.) And with `VICTORY_KEEP_SHOWN=2` or 3 "nothing worth
//! keeping" left out the title's own null views: a slot that held one counted as
//! one that shows another texture of the same dimension, and stayed black until
//! the new texture's upload had run. In the sessions of 2026-12-03, 12:08 and
//! 12:20, 1,959 of the 1,974 slots named as showing an unrelated view showed the
//! title's null.
//!
//! - unset or `0`: as before.
//! - `1`: the gray stand-in from the write on, and a null view of the title's
//!   (no object, or a texture at address 0) is never kept in place of a texture.
//! - `2`: as 1, and a texture whose host copy was filled from the very bytes
//!   title memory holds now is shown at the write. They are read to tell, so for
//!   textures of 2 MiB at most and 8 MiB a frame; the others as with 1. Not a
//!   texture made in the last second (lists on the card may have begun before).

use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

use super::{View, is_texture_view};

fn level() -> u8 {
    static LEVEL: OnceLock<u8> = OnceLock::new();
    *LEVEL.get_or_init(|| std::env::var("VICTORY_WRITTEN_NEUTRAL").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// Whether a texture view has no texture: the title's null view, or a texture it
/// has placed nowhere yet.
pub(super) fn empty(view: &View) -> bool {
    match view {
        View::Shader(resource, _) => *resource == 0,
        View::Placed(false, resource, desc) => resource[0] != 1 && desc[10] == 0 && desc[11] == 0,
        _ => false,
    }
}

/// Whether a slot that shows `old` counts as one that shows nothing.
pub(super) fn not_kept(old: &View) -> bool {
    level() >= 1 && empty(old)
}

/// Whether a slot written with `view`, not made yet, shows the gray stand-in.
pub(super) fn gray(view: &View) -> bool {
    level() >= 1 && is_texture_view(view) && !empty(view)
}

/// The most bytes read of a texture, and in a frame.
const MOST: u64 = 2 << 20;
const MOST_FRAME: u64 = 8 << 20;

/// The frame `BYTES` counts for, and the bytes read in it.
static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
static BYTES: AtomicU64 = AtomicU64::new(0);

/// Whether `bytes` more may be read in `frame`.
fn room(frame: u64, bytes: u64) -> bool {
    if FRAME.swap(frame, Relaxed) != frame {
        BYTES.store(0, Relaxed);
    }
    bytes <= MOST && BYTES.fetch_add(bytes, Relaxed) + bytes <= MOST_FRAME
}

/// Since the start: slots whose texture was looked at, and those shown at the write.
static SHOWN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether the placed texture `view` is on the card as title memory holds it, so
/// that the slot may show it at the write.
pub(super) fn there(view: &View) -> bool {
    let View::Placed(false, resource, desc) = view else {
        return false;
    };
    if level() < 2 || resource[0] == 1 || empty(view) {
        return false;
    }
    let at = u64::from(desc[10]) | u64::from(desc[11]) << 32;
    let Some(texture) = crate::resource::texture_at_made(at, resource) else {
        return false;
    };
    let first = crate::resource::first_mip(desc);
    let Some(copy) = crate::resource::made_copy(texture) else {
        return false;
    };
    if copy.holds.lock().unwrap_or_else(|e| e.into_inner()).is_none()
        || crate::pool::fresh(&copy.texture)
        || crate::resource::shown_whole_from(texture) != 0
    {
        return false;
    }
    let Some((_, bytes)) = crate::texture::title_span(texture, first) else {
        return false;
    };
    if !room(crate::frame::current(), bytes) || crate::texture::mapped_bytes(at as *const u8, bytes as usize) < bytes {
        return false;
    }
    let same = crate::texture::unchanged(texture, first);
    let looked = SHOWN[0].fetch_add(1, Relaxed) + 1;
    let shown = SHOWN[1].fetch_add(u64::from(same), Relaxed) + u64::from(same);
    if looked == 1 || looked.is_multiple_of(5000) {
        tracing::info!(
            "slots written with a texture whose host copy was filled before (VICTORY_WRITTEN_NEUTRAL=2), since the start: {looked} looked at, {shown} of them shown at the write as the bytes were the same"
        );
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(at: u64) -> View {
        let mut desc = [0; 16];
        (desc[0], desc[1], desc[10], desc[11]) = (98, 4, at as u32, (at >> 32) as u32);
        View::Placed(false, [3, 0, 0, 0, 64, 0, 64, 0x1_0001, 98, 1, 0, 0x105, 0, 0], desc)
    }

    #[test]
    fn null_views_and_textures_placed_nowhere_are_empty() {
        assert!(empty(&View::Shader(0, Some([42, 4, 0, 0, 0, 0, 0, 0, 0, 0]))));
        assert!(empty(&placed(0)));
        assert!(!empty(&placed(0x7_0000_0000)), "the low word alone is 0");
        assert!(!empty(&placed(0x1000)));
        assert!(!empty(&View::Constant(0, 0)));
    }

    #[test]
    fn a_frame_reads_so_much() {
        assert!(!room(1, MOST + 1));
        for _ in 0..4 {
            assert!(room(2, MOST));
        }
        assert!(!room(2, 1));
        assert!(room(3, 1), "a new frame");
    }
}
