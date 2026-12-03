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
//! Counted are all slots, apart by whether the texture wanted had a filled host
//! copy when the slot was written. That copy may hold what lay at the address
//! before: "the right bytes all along" are those it needed nothing for. Those of
//! 256 texels and more with such a copy get a line each, as many a second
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
    /// A null view: zeros.
    Nothing,
    /// The gray stand-in, or a null view of a kind that has none.
    Gray,
    /// The texture it showed before.
    Before,
    /// The title's own empty view it held before ([`super::written`]): zeros.
    Null,
}

/// What a host copy was filled from: the first level and the bytes' digest.
type Held = Option<(u32, crate::texture::Digest)>;

struct Away {
    /// The record the title wrote.
    wanted: u64,
    /// What the host copy of that one was filled from when the slot was written
    /// (nothing: not on the card). Whether those were the bytes wanted shows when
    /// the slot is back: the copy was filled from others then, or not.
    had: Held,
    /// Another texture's view came over its memory, and the slot was made null or
    /// gray for that, now or before the write it waits for.
    taken: bool,
    since: u64,
    /// What it showed since, a bit for each [`Shows`].
    shows: u8,
    /// The record it showed before (0: none), and what that one's copy held.
    before: u64,
    held: Held,
}

/// Slots that were away, by whether their texture had a filled host copy: how
/// many, for how many frames, how many showed nothing, gray, the texture before,
/// the title's null; of those with the texture before how many whose copy was
/// filled anew meanwhile; how many whose own copy was right all along; and how
/// many had been taken.
type Counts = [[u64; 9]; 2];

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
    let taken = new.taken;
    let slot = away.entry(at).or_insert(Away { shows: bit, ..new });
    if slot.wanted == new.wanted {
        slot.shows |= bit;
        slot.taken |= taken;
    } else {
        *slot = Away { shows: bit, ..new };
    }
}

fn count(counts: &mut Counts, away: &Away, frames: u64, refilled: bool, right: bool) {
    let c = &mut counts[usize::from(away.had.is_some())];
    c[0] += 1;
    c[1] += frames;
    for (i, shows) in [Shows::Nothing, Shows::Gray, Shows::Before, Shows::Null].into_iter().enumerate() {
        c[2 + i] += u64::from(away.shows >> shows as u8 & 1);
    }
    c[6] += u64::from(refilled);
    c[7] += u64::from(right);
    c[8] += u64::from(away.taken);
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
        self.away(index, wanted, before, shows, false);
    }

    /// Slot `index`, made from record `key`, was made null (or `gray`) as another
    /// texture's view came over its memory.
    pub(super) fn slot_taken(&self, index: u32, key: u64, gray: bool) {
        self.away(index, key, 0, if gray { Shows::Gray } else { Shows::Nothing }, true);
    }

    fn away(&self, index: u32, wanted: u64, before: u64, shows: Shows, taken: bool) {
        if lines() == 0 || self.sampler {
            return;
        }
        let Some(new) = view(wanted) else { return };
        let old = view(before);
        // (An earlier view of the same texture is the right one.)
        if shows == Shows::Before && old.as_ref().is_none_or(|old| kin(old, &new) == Kin::Same) {
            return;
        }
        let shows = if shows == Shows::Before && old.as_ref().is_some_and(super::written::empty) { Shows::Null } else { shows };
        let had = held(Some(&new));
        let held = held(old.as_ref());
        let away = Away { wanted, had, taken, since: crate::frame::current(), shows: 0, before, held };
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
        // The copy was filled from no other bytes since: they were the right ones.
        let right = away.had.is_some() && held(new.as_ref()) == away.had;
        let frames = crate::frame::current().saturating_sub(away.since);
        let mut watch = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        let Some(watch) = watch.as_mut() else { return };
        count(&mut watch.counts, &away, frames, refilled, right);
        if watch.second.elapsed() >= Duration::from_secs(1) {
            (watch.second, watch.lines) = (Instant::now(), 0);
        }
        if away.had.is_some() && new.as_ref().is_some_and(large) && watch.lines < lines() {
            watch.lines += 1;
            let mut showed = Vec::new();
            for (shows, name) in [(Shows::Nothing, "nothing (zeros)"), (Shows::Null, "the title's null view (zeros)"), (Shows::Gray, "gray")] {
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
                "slot {index} showed {} for {frames} frames, from frame {}, in place of {}, {}{}",
                showed.join(", then "),
                away.since,
                words(new.as_ref()),
                if right { "which was on the card" } else { "whose copy was on the card with other bytes" },
                if away.taken { "; another texture's view had come over the slot's memory" } else { "" }
            );
        }
        if watch.told.elapsed() >= Duration::from_secs(5) {
            watch.told = Instant::now();
            let [new, there] = std::mem::take(&mut watch.counts).map(|c| {
                format!(
                    "{}, for {} frames in all ({} showed nothing, {} gray, {} the texture before, {} of these filled anew meanwhile, {} the title's null view; {} held the right bytes all along; {} had another texture's view come over their memory)",
                    c[0], c[1], c[2], c[3], c[4], c[6], c[5], c[7], c[8]
                )
            });
            tracing::info!(
                "slots that showed something else than their texture (VICTORY_SLOT_WATCH), since the last such line: of textures with a filled host copy {there}; of textures not there yet {new}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn away(wanted: u64, since: u64) -> Away {
        Away { wanted, had: Some((0, crate::texture::digest(b"a"))), taken: false, since, shows: 0, before: 5, held: None }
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
        count(&mut counts, one, 3, false, true);
        assert_eq!(counts, [[0; 9], [1, 3, 1, 1, 0, 0, 0, 1, 0]]);
        begin(&mut slots, (1, 2), Shows::Nothing, Away { taken: true, ..away(7, 12) });
        begin(&mut slots, (1, 2), Shows::Before, away(8, 12));
        let one = &slots[&(1, 2)];
        assert_eq!((one.wanted, one.since, one.shows), (8, 12, 0b100));
        count(&mut counts, one, 1, true, false);
        assert_eq!(counts[1], [2, 4, 1, 1, 1, 0, 1, 1, 0]);
        assert_eq!(slots.len(), 1);
    }
}
