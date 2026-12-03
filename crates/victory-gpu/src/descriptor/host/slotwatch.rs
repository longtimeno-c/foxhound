//! `VICTORY_SLOT_WATCH=<lines a second>`: which texture slots showed something
//! else than the title wrote into them, what, and for how many frames (off by
//! default).
//!
//! A recording of 2026-12-03 has one material of a character at a time wrong for
//! one or two pictures: hard-edged brown patches on the skin, then a vest solid
//! black, then both right again. Shown meanwhile in such a slot can be nothing (a
//! null view, which reads as zeros), the gray stand-in, or the texture the slot
//! showed before. That one's host copy belongs to a place in title memory, so it
//! may have been filled anew meanwhile, with what the title put there next.
//!
//! Counted are all slots, apart by whether the texture wanted was on the card
//! already when the slot was written (then nothing had to be waited for). Those
//! of 256 texels and more that were on the card get a line each, as many a second
//! as the switch says; its time tells which belongs to a picture recorded.
//!
//! Not seen here: which of the slots a draw of the frame picked (the card
//! decides that), and what a material reads from buffers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::{HostHeap, Kin, View, kin, view_at};
use crate::object::This;

/// Lines a second; 0: off.
fn lines() -> u32 {
    static LINES: OnceLock<u32> = OnceLock::new();
    *LINES.get_or_init(|| std::env::var("VICTORY_SLOT_WATCH").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// What a slot shows in place of its texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// A null view: zeros. (With `VICTORY_NEUTRAL_PENDING=1` gray for
    /// block-compressed ones.)
    Nothing,
    /// The gray stand-in, or a null view of a kind that has none.
    Gray,
    /// The texture it showed before.
    Before,
}

/// What a host copy was filled from: the first level and the bytes' digest.
type Held = Option<(u32, crate::texture::Digest)>;

struct Away {
    /// The record the title wrote.
    wanted: u64,
    /// Whether the host copy of that one was filled when the slot was written.
    on_card: bool,
    since: u64,
    /// What it showed since, a bit for each [`Shows`].
    shows: u8,
    /// The record it showed before (0: none), and what that one's copy held.
    before: u64,
    held: Held,
}

/// Slots that were away, by whether their texture was on the card: how many, for
/// how many frames, how many showed nothing, gray, the texture before, and of
/// those how many whose copy was filled anew meanwhile.
type Counts = [[u64; 6]; 2];

struct Watch {
    /// By heap and slot.
    away: HashMap<(usize, u32), Away>,
    counts: Counts,
    /// When the last summary and the second of the lines began, and the lines in it.
    told: Instant,
    second: Instant,
    lines: u32,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// Notes that the slot goes on without `wanted`, showing `shows`.
fn begin(away: &mut HashMap<(usize, u32), Away>, at: (usize, u32), shows: Shows, new: Away) {
    let bit = 1 << shows as u8;
    let slot = away.entry(at).and_modify(|a| a.shows |= bit).or_insert(Away { shows: bit, ..new });
    if slot.wanted != new.wanted {
        *slot = Away { shows: bit, ..new };
    }
}

fn count(counts: &mut Counts, away: &Away, frames: u64, refilled: bool) {
    let c = &mut counts[usize::from(away.on_card)];
    c[0] += 1;
    c[1] += frames;
    for (i, shows) in [Shows::Nothing, Shows::Gray, Shows::Before].into_iter().enumerate() {
        c[2 + i] += u64::from(away.shows >> shows as u8 & 1);
    }
    c[5] += u64::from(refilled);
}

fn view(key: u64) -> Option<View> {
    view_at(key as u32, (key >> 32) as u32)
}

/// The title resource a texture view shows, if it is made.
fn resource(view: &View) -> Option<This> {
    match view {
        View::Placed(false, resource, desc) if resource[0] != 1 => {
            crate::resource::texture_at_made(u64::from(desc[10]) | u64::from(desc[11]) << 32, resource)
        }
        View::Shader(r, _) if super::is_texture_view(view) => Some(*r as This),
        _ => None,
    }
}

fn held(view: Option<&View>) -> Held {
    let copy = crate::resource::made_copy(view.and_then(resource)?)?;
    *copy.holds.lock().unwrap_or_else(|e| e.into_inner())
}

/// A view in a few words.
fn words(view: Option<&View>) -> String {
    match view {
        Some(View::Placed(_, r, desc)) => format!(
            "{}x{}x{}, {} levels, format {} (view: format {}, dimension {}, first level {}) at {:#x}",
            r[4],
            r[6],
            r[7] & 0xffff,
            r[7] >> 16,
            r[8],
            desc[0],
            desc[1],
            crate::resource::first_mip(desc),
            u64::from(desc[10]) | u64::from(desc[11]) << 32
        ),
        Some(View::Shader(r, desc)) => format!("texture object {r:#x} {:?}", desc.map(|d| (d[0], d[1]))),
        _ => "nothing".into(),
    }
}

/// Whether a texture is large enough for a line.
fn large(view: &View) -> bool {
    match view {
        View::Placed(_, r, _) => r[4] >= 256 && r[6] >= 256,
        _ => true,
    }
}

impl HostHeap {
    /// Slot `index` was written with record `wanted` (or still holds it) and
    /// shows something else; `before`: the record it showed. Not under the
    /// slot's lock.
    pub(super) fn slot_away(&self, index: u32, wanted: u64, before: u64, shows: Shows) {
        if lines() == 0 || self.sampler {
            return;
        }
        let Some(new) = view(wanted) else { return };
        let old = view(before);
        // (An earlier view of the same texture is the right one.)
        if shows == Shows::Before && old.as_ref().is_none_or(|old| kin(old, &new) == Kin::Same) {
            return;
        }
        let on_card = held(Some(&new)).is_some();
        let held = held(old.as_ref());
        let away = Away { wanted, on_card, since: crate::frame::current(), shows: 0, before, held };
        let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        let watch = watch.get_or_insert_with(|| Watch {
            away: HashMap::new(),
            counts: Counts::default(),
            told: Instant::now(),
            second: Instant::now(),
            lines: 0,
        });
        begin(&mut watch.away, (std::ptr::from_ref(self) as usize, index), shows, away);
    }

    /// Slot `index` shows record `key` now.
    pub(super) fn slot_back(&self, index: u32, key: u64) {
        if lines() == 0 || self.sampler {
            return;
        }
        let away = {
            let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
            watch.as_mut().and_then(|w| w.away.remove(&(std::ptr::from_ref(self) as usize, index)))
        };
        let Some(away) = away.filter(|a| a.wanted == key) else {
            return;
        };
        let (new, before) = (view(key), view(away.before));
        let showed_before = away.shows >> Shows::Before as u8 & 1 != 0;
        let refilled = showed_before && held(before.as_ref()) != away.held;
        let frames = crate::frame::current().saturating_sub(away.since);
        let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        let Some(watch) = watch.as_mut() else { return };
        count(&mut watch.counts, &away, frames, refilled);
        if watch.second.elapsed() >= Duration::from_secs(1) {
            (watch.second, watch.lines) = (Instant::now(), 0);
        }
        if away.on_card && new.as_ref().is_some_and(large) && watch.lines < lines() {
            watch.lines += 1;
            let mut showed = Vec::new();
            for (shows, name) in [(Shows::Nothing, "nothing (zeros)"), (Shows::Gray, "gray")] {
                if away.shows >> shows as u8 & 1 != 0 {
                    showed.push(name.to_owned());
                }
            }
            if showed_before {
                let kin = before.as_ref().zip(new.as_ref()).map_or(Kin::None, |(a, b)| kin(a, b));
                let anew = if refilled { ", FILLED ANEW meanwhile" } else { "" };
                showed.push(format!("{} ({kin:?}{anew})", words(before.as_ref())));
            }
            tracing::info!(
                "slot {index} showed {} for {frames} frames, from frame {}, in place of {}, which was on the card",
                showed.join(", then "),
                away.since,
                words(new.as_ref())
            );
        }
        if watch.told.elapsed() >= Duration::from_secs(5) {
            watch.told = Instant::now();
            let [new, there] = std::mem::take(&mut watch.counts);
            tracing::info!(
                "slots that showed something else than their texture (VICTORY_SLOT_WATCH), since the last such line: of textures on the card already {}, for {} frames in all ({} showed nothing, {} gray, {} the texture before, {} of these filled anew meanwhile); of textures not there yet {}, for {} frames ({} nothing, {} gray, {} the texture before, {} of these filled anew)",
                there[0], there[1], there[2], there[3], there[4], there[5], new[0], new[1], new[2], new[3], new[4], new[5]
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away(wanted: u64, since: u64) -> Away {
        Away { wanted, on_card: true, since, shows: 0, before: 5, held: None }
    }

    /// A slot written, shown as nothing, then gray, is one time away; written
    /// with another texture it begins anew.
    #[test]
    fn a_slot_is_away_once_until_it_is_written_again() {
        let mut slots = HashMap::new();
        begin(&mut slots, (1, 2), Shows::Nothing, away(7, 10));
        begin(&mut slots, (1, 2), Shows::Gray, away(7, 11));
        let one = &slots[&(1, 2)];
        assert_eq!((one.since, one.shows), (10, 0b011));
        let mut counts = Counts::default();
        count(&mut counts, one, 3, false);
        assert_eq!(counts, [[0; 6], [1, 3, 1, 1, 0, 0]]);
        begin(&mut slots, (1, 2), Shows::Before, away(8, 12));
        let one = &slots[&(1, 2)];
        assert_eq!((one.wanted, one.since, one.shows), (8, 12, 0b100));
        count(&mut counts, one, 1, true);
        assert_eq!(counts[1], [2, 4, 1, 1, 1, 1]);
        assert_eq!(slots.len(), 1);
    }
}
