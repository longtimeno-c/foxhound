//! Table entries a list prepared already, not prepared again at every draw
//! while nothing they depend on changed (`VICTORY_TABLE_MEMO=1`, off by
//! default).
//!
//! After macbox-gdk (`crates/gdk-gpu/src/draw/table_memo.rs`, commit
//! 6dc67af), itself a port of upstream's macOS port 31485db9
//! (gdemontalivet), "opt-in per-list descriptor table entry memoization".
//! Adapted to this tree: only the entries of tables the draw reads where
//! the title has them (`State::table_entry`; the tables made afresh have
//! their own, `VICTORY_READY_ONCE`), and only shader resource views and
//! samplers, as `VICTORY_READY_ONCE` and the listed views keep only shader
//! resource views. What stands for "nothing changed" is the tree's own: the
//! list's epoch (`HostList::epoch`, moved on by every state change, twin,
//! title copy and reset in the list).
//!
//! Why: the title's draws bind the same tables again and again, 9,000 or
//! more draws a frame in the city, and each draw prepared every entry of
//! them: the slot mirrored into the host heap (`HostHeap::mirror`), the
//! view's buffer copy found and its refresh asked, or its texture's host
//! copy found (each under that texture's lock), its upload asked and its
//! state checked, and the slot noted as read for the texture pass. List
//! translation (`VICTORY_THIN`) took 450-620 ms of processor time a frame
//! on all threads there (docs/city-drops.md).
//!
//! An entry is skipped when all of these hold since the list prepared it:
//!
//! - the slot's record (its 32 bytes) is the same, and the host slot is
//!   still made from it and stays so (`HostHeap::quick_made_from`: the slot
//!   is neither waiting for its texture nor showing another one);
//! - the list's epoch is the same (no texture of the list changed state, no
//!   twin was written, no title copy or step was recorded since);
//! - it is the same frame (the texture pass hears of each slot read once a
//!   frame);
//! - the depth target the draw only tests is the same one (the entry's
//!   texture may be it, and then needs both read states).
//!
//! Never remembered: unordered access views (each draw declares its
//! writes), entries of textures that another texture's memory holds (their
//! copy is made each time), and entries whose upload was put off for want
//! of staging memory (`crate::residency::take_staging_deferred`).
//!
//! `VICTORY_TABLE_MEMO=verify` (or `2`) prepares every entry as before, and
//! counts the entries it would have skipped whose preparation changed the
//! list's epoch or what the tested depth target reads (both must be 0).
//! It is also the measure without the switch's effect: the line gives the
//! time the entries took in both modes.

use std::sync::atomic::{AtomicU64, Ordering};

use victory_shader::ResourceType;

/// What `VICTORY_TABLE_MEMO` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Unset or anything else: every entry prepared at every draw, nothing
    /// counted.
    Off,
    /// `1`: entries that stand as prepared are skipped.
    Skip,
    /// `verify` or `2`: every entry prepared, the ones that would be skipped
    /// checked.
    Verify,
}

/// `VICTORY_TABLE_MEMO`'s rule.
fn mode_rule(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("1") => Mode::Skip,
        Some("2" | "verify") => Mode::Verify,
        _ => Mode::Off,
    }
}

/// `VICTORY_TABLE_MEMO`, read once.
pub(super) fn mode() -> Mode {
    static MODE: std::sync::OnceLock<Mode> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = mode_rule(std::env::var("VICTORY_TABLE_MEMO").ok().as_deref());
        match mode {
            Mode::Off => {}
            Mode::Skip => tracing::info!(
                "VICTORY_TABLE_MEMO=1: table entries a list prepared already are not prepared again while nothing they depend on changed"
            ),
            Mode::Verify => tracing::info!(
                "VICTORY_TABLE_MEMO=verify: table entries are prepared at every draw, and the ones that would be skipped are checked"
            ),
        }
        mode
    })
}

/// Whether entries read as `kind` may be remembered.
pub(super) fn kept_kind(kind: ResourceType) -> bool {
    matches!(kind, ResourceType::Srv | ResourceType::Sampler)
}

/// An entry as it is at a draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Now {
    /// The slot's record.
    pub(super) bytes: [u64; 4],
    pub(super) kind: ResourceType,
    /// The list's epoch.
    pub(super) epoch: u64,
    pub(super) frame: u64,
    /// The depth target the draw only tests (0: none).
    pub(super) tested: usize,
    /// The host slot is made from this record and stays so.
    pub(super) made_from: bool,
}

/// An entry as the list prepared it.
#[derive(Clone, Copy, Debug)]
struct Remembered {
    bytes: [u64; 4],
    kind: ResourceType,
    /// The list's epoch after it was prepared (what it changed itself it
    /// need not do again).
    epoch: u64,
    frame: u64,
    tested: usize,
    /// Its view was of the tested depth target.
    depth: bool,
}

/// What [`Memo::look`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// It stands as prepared; `depth`: its view is of the tested depth
    /// target.
    Stands { depth: bool },
    /// Prepare it: why.
    Prepare(Why),
}

/// Why an entry is prepared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The list did not prepare it yet.
    First,
    /// The title wrote another record into the slot, or reads it as another
    /// kind.
    Rewritten,
    /// The list changed since.
    List,
    /// Another frame.
    Frame,
    /// Another tested depth target.
    Depth,
    /// The host slot is not made from the record, or does not stay so.
    Slot,
}

/// A list's remembered entries, by title slot address.
#[derive(Default)]
pub(super) struct Memo(
    std::collections::HashMap<u64, Remembered, std::hash::BuildHasherDefault<crate::host::AddressHash>>,
);

/// Entries a list remembers at most; past it, it starts again.
const MOST: usize = 1 << 16;

impl Memo {
    pub(super) fn clear(&mut self) {
        if !self.0.is_empty() {
            self.0.clear();
        }
    }

    /// Whether the entry at `handle`, as it is `now`, stands as the list
    /// prepared it.
    pub(super) fn look(&self, handle: u64, now: &Now) -> Look {
        let Some(r) = self.0.get(&handle) else {
            return Look::Prepare(Why::First);
        };
        if r.bytes != now.bytes || r.kind != now.kind {
            Look::Prepare(Why::Rewritten)
        } else if r.epoch != now.epoch {
            Look::Prepare(Why::List)
        } else if r.frame != now.frame {
            Look::Prepare(Why::Frame)
        } else if r.tested != now.tested {
            Look::Prepare(Why::Depth)
        } else if !now.made_from {
            Look::Prepare(Why::Slot)
        } else {
            Look::Stands { depth: r.depth }
        }
    }

    /// The entry at `handle` was prepared as it was `now`, leaving the list
    /// at `epoch`; `depth`: its view is of the tested depth target. `kept`
    /// false: it is not to be remembered (it is forgotten).
    pub(super) fn prepared(&mut self, handle: u64, now: &Now, epoch: u64, depth: bool, kept: bool) {
        if !kept {
            self.0.remove(&handle);
            return;
        }
        if self.0.len() >= MOST {
            self.0.clear();
        }
        let r = Remembered { bytes: now.bytes, kind: now.kind, epoch, frame: now.frame, tested: now.tested, depth };
        self.0.insert(handle, r);
    }
}

/// Places of the counts.
pub(super) mod at {
    pub(crate) const LOOKUPS: usize = 0;
    pub(crate) const STANDS: usize = 1;
    pub(crate) const FIRST: usize = 2;
    pub(crate) const REWRITTEN: usize = 3;
    pub(crate) const LIST: usize = 4;
    pub(crate) const FRAME: usize = 5;
    pub(crate) const DEPTH: usize = 6;
    pub(crate) const SLOT: usize = 7;
    /// Entries of kinds never remembered (unordered access).
    pub(crate) const OTHER_KIND: usize = 8;
    /// Prepared entries not remembered (no view, a texture in another's
    /// memory, an upload put off).
    pub(crate) const NOT_KEPT: usize = 9;
    pub(crate) const VERIFY_EPOCH: usize = 10;
    pub(crate) const VERIFY_DEPTH: usize = 11;
    /// Nanoseconds of the draws' loops over these entries, and the loops.
    pub(crate) const NANOS: usize = 12;
    pub(crate) const LOOPS: usize = 13;
    pub(crate) const COUNT: usize = 14;
}

/// The place of [`at`] that counts `why`.
pub(super) fn place(why: Why) -> usize {
    match why {
        Why::First => at::FIRST,
        Why::Rewritten => at::REWRITTEN,
        Why::List => at::LIST,
        Why::Frame => at::FRAME,
        Why::Depth => at::DEPTH,
        Why::Slot => at::SLOT,
    }
}

/// Since the last line, of all threads but what they hold in [`LOCAL`].
static COUNTED: [AtomicU64; at::COUNT] = [const { AtomicU64::new(0) }; at::COUNT];

thread_local! {
    /// This thread's counts not yet in [`COUNTED`], and the events since
    /// they were put there: eight translating threads adding to shared
    /// counters at every entry would make their own contention.
    static LOCAL: std::cell::RefCell<([u64; at::COUNT], u32)> = const { std::cell::RefCell::new(([0; at::COUNT], 0)) };
}

/// Adds `n` at place `i` (of [`at`]).
pub(super) fn add(i: usize, n: u64) {
    LOCAL.with_borrow_mut(|(c, events)| {
        c[i] += n;
        *events += 1;
        if *events >= 1024 {
            flush(c, events);
        }
    });
}

fn flush(c: &mut [u64; at::COUNT], events: &mut u32) {
    *events = 0;
    for (i, v) in c.iter_mut().enumerate() {
        let v = std::mem::take(v);
        if v != 0 {
            COUNTED[i].fetch_add(v, Ordering::Relaxed);
        }
    }
}

/// The per-frame line (with the frame-rate line, `frames` since the last
/// one), with the switch set. A thread's last 1,024 counts come in a later
/// line.
pub(crate) fn line(frames: f64) {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    LOCAL.with_borrow_mut(|(c, events)| flush(c, events));
    let v: [f64; at::COUNT] = std::array::from_fn(|i| COUNTED[i].swap(0, Ordering::Relaxed) as f64 / frames.max(1.0));
    if v[at::LOOKUPS] + v[at::OTHER_KIND] == 0.0 {
        return;
    }
    let share = 100.0 * v[at::STANDS] / v[at::LOOKUPS].max(1.0);
    let us = if v[at::LOOKUPS] + v[at::OTHER_KIND] > 0.0 {
        1e-3 * v[at::NANOS] / (v[at::LOOKUPS] + v[at::OTHER_KIND])
    } else {
        0.0
    };
    tracing::info!(
        "table entries read where the title has them, per frame (VICTORY_TABLE_MEMO={}): {:.0} looked up, {:.0} stood as \
         prepared ({share:.1}%, {}); prepared: {:.0} first in the list, {:.0} slot rewritten, {:.0} list changed, {:.0} \
         another frame, {:.0} another tested depth, {:.0} host slot not made from it; {:.0} not remembered after, {:.0} \
         unordered access (never); the entries took {:.2} ms on all threads in {:.0} stages' tables ({us:.2} us an entry); \
         verify: {:.1} changed the list, {:.1} changed the tested depth (both must be 0)",
        match mode {
            Mode::Skip => "1",
            _ => "verify",
        },
        v[at::LOOKUPS],
        v[at::STANDS],
        if mode == Mode::Skip { "skipped" } else { "prepared anyway" },
        v[at::FIRST],
        v[at::REWRITTEN],
        v[at::LIST],
        v[at::FRAME],
        v[at::DEPTH],
        v[at::SLOT],
        v[at::NOT_KEPT],
        v[at::OTHER_KIND],
        v[at::NANOS] * 1e-6,
        v[at::LOOPS],
        v[at::VERIFY_EPOCH],
        v[at::VERIFY_DEPTH],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Now {
        Now { bytes: [1, 2, 3, 4], kind: ResourceType::Srv, epoch: 7, frame: 100, tested: 0, made_from: true }
    }

    #[test]
    fn the_memo_is_off_unless_asked_for() {
        for off in [None, Some(""), Some("0"), Some("on"), Some("3"), Some("yes")] {
            assert_eq!(mode_rule(off), Mode::Off, "{off:?}");
        }
        assert_eq!(mode_rule(Some("1")), Mode::Skip);
        assert_eq!(mode_rule(Some(" 1 ")), Mode::Skip);
        assert_eq!(mode_rule(Some("2")), Mode::Verify);
        assert_eq!(mode_rule(Some("verify")), Mode::Verify);
    }

    #[test]
    fn only_shader_views_and_samplers_are_remembered() {
        assert!(kept_kind(ResourceType::Srv));
        assert!(kept_kind(ResourceType::Sampler));
        assert!(!kept_kind(ResourceType::Uav));
        assert!(!kept_kind(ResourceType::Cbv));
    }

    #[test]
    fn an_entry_stands_only_while_nothing_it_depends_on_changed() {
        let mut memo = Memo::default();
        let n = now();
        assert_eq!(memo.look(0x1000, &n), Look::Prepare(Why::First));
        // Prepared at epoch 7, which its own preparation moved to 8.
        memo.prepared(0x1000, &n, 8, false, true);
        assert_eq!(memo.look(0x1000, &n), Look::Prepare(Why::List));
        let n = Now { epoch: 8, ..n };
        assert_eq!(memo.look(0x1000, &n), Look::Stands { depth: false });
        // Another slot is another entry.
        assert_eq!(memo.look(0x1020, &n), Look::Prepare(Why::First));
        let cases = [
            (Now { bytes: [1, 2, 3, 5], ..n }, Why::Rewritten),
            (Now { kind: ResourceType::Sampler, ..n }, Why::Rewritten),
            (Now { epoch: 9, ..n }, Why::List),
            (Now { frame: 101, ..n }, Why::Frame),
            (Now { tested: 0x5000, ..n }, Why::Depth),
            (Now { made_from: false, ..n }, Why::Slot),
        ];
        for (changed, why) in cases {
            assert_eq!(memo.look(0x1000, &changed), Look::Prepare(why), "{changed:?}");
        }
        // Still standing as it was.
        assert_eq!(memo.look(0x1000, &n), Look::Stands { depth: false });
    }

    #[test]
    fn what_the_tested_depth_read_comes_back_with_the_entry() {
        let mut memo = Memo::default();
        let n = Now { tested: 0x5000, ..now() };
        memo.prepared(0x1000, &n, n.epoch, true, true);
        assert_eq!(memo.look(0x1000, &n), Look::Stands { depth: true });
    }

    #[test]
    fn an_entry_not_kept_is_forgotten() {
        let mut memo = Memo::default();
        let n = now();
        memo.prepared(0x1000, &n, n.epoch, false, true);
        assert_eq!(memo.look(0x1000, &n), Look::Stands { depth: false });
        memo.prepared(0x1000, &n, n.epoch, false, false);
        assert_eq!(memo.look(0x1000, &n), Look::Prepare(Why::First));
        memo.prepared(0x1000, &n, n.epoch, false, true);
        memo.clear();
        assert_eq!(memo.look(0x1000, &n), Look::Prepare(Why::First));
    }

    #[test]
    fn a_full_memo_starts_again() {
        let mut memo = Memo::default();
        let n = now();
        for i in 0..MOST as u64 {
            memo.prepared(i * 32, &n, n.epoch, false, true);
        }
        assert_eq!(memo.0.len(), MOST);
        memo.prepared(u64::MAX - 31, &n, n.epoch, false, true);
        assert_eq!(memo.0.len(), 1);
        assert_eq!(memo.look(u64::MAX - 31, &n), Look::Stands { depth: false });
    }

    #[test]
    fn counts_reach_the_shared_counters_on_flush() {
        add(at::LOOKUPS, 3);
        add(at::STANDS, 2);
        LOCAL.with_borrow_mut(|(c, events)| {
            assert_eq!(c[at::LOOKUPS], 3);
            assert_eq!(*events, 2);
            flush(c, events);
            assert_eq!(c[at::LOOKUPS], 0);
            assert_eq!(*events, 0);
        });
        assert!(COUNTED[at::LOOKUPS].load(Ordering::Relaxed) >= 3);
        assert_eq!(place(Why::Slot), at::SLOT);
        assert_eq!(place(Why::First), at::FIRST);
    }
}
