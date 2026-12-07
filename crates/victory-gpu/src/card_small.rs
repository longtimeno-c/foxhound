//! What the small title buffers' copies in the card's memory cost and hold
//! (`VICTORY_CARD_BUFFERS_MIN_KB`, after fxceless c36971b2), so that the switch can be
//! measured against leaving it unset (docs/card-buffers.md).
//!
//! "Small" is below the least size `crate::shadow::card_limits` would have without
//! `VICTORY_CARD_BUFFERS_MIN_KB` and `VICTORY_CARD_ALL` (16 MiB on a card of 12 GB, 4 on one
//! of 16, 1 from 20 on, or `VICTORY_CARD_BUFFERS_MIN_MB`): the copies the switch adds to the
//! card's memory. With the switch unset the same buffers' copies stay in the PC's memory and
//! are counted as such, so both runs of an A/B name the same buffers.
//!
//! Every five seconds the frame line's companion says, per frame: the refreshes of title
//! buffers' copies by kind (thread time, bytes, calls), the time the submitting side spent
//! taking and recording what goes up to card sides, and what small copies hold on the card
//! (`small title buffers on the card`).

use std::sync::atomic::{AtomicU64, Ordering};

/// What kind of copy a refresh brought up to date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Two sides, the shaders' in the card's memory, below the least size of before.
    CardSmall = 0,
    /// Two sides, at the least size of before or more.
    CardBig = 1,
    /// One side in the PC's memory that the card reads over the bus, small.
    PcSmall = 2,
    /// One side in the PC's memory, big (turned down for room, or `VICTORY_CARD_BUFFERS=0`).
    PcBig = 3,
    /// Windows outside buffers, copies in place, mapped card memory.
    Other = 4,
}

const KINDS: usize = 5;

/// The kind of a title buffer's copy: `carded` (it has a card side), `plain` (a title
/// buffer's copy with a buffer of its own: not a window, not in place, not mapped), `size`
/// its bytes rounded up to 64 KiB, `small_below` the least size of before (0: not known yet,
/// nothing is small).
pub(crate) fn kind(carded: bool, plain: bool, size: u64, small_below: u64) -> Kind {
    let small = size < small_below;
    match (plain, carded, small) {
        (false, ..) => Kind::Other,
        (true, true, true) => Kind::CardSmall,
        (true, true, false) => Kind::CardBig,
        (true, false, true) => Kind::PcSmall,
        (true, false, false) => Kind::PcBig,
    }
}

/// The least size of a copy on the card from `base_min` (bytes, from the card's budget or
/// `VICTORY_CARD_BUFFERS_MIN_MB`), `VICTORY_CARD_BUFFERS_MIN_KB` (`kib`; 0 or not a number:
/// not given) and `VICTORY_CARD_ALL` (`all`: every size).
pub(crate) fn least_with_kb(base_min: u64, kib: Option<u64>, all: bool) -> u64 {
    if all {
        return 0;
    }
    match kib {
        Some(kib) if kib > 0 => kib.saturating_mul(1 << 10),
        _ => base_min,
    }
}

/// Whether a small copy of `size` bytes still fits under `cap` (bytes of small copies on the
/// card at most, `VICTORY_CARD_BUFFERS_SMALL_MB`; `None`: no limit of their own, they share
/// `VICTORY_CARD_BUFFERS_MB` with the big ones as before) with `held` bytes held already.
pub(crate) fn small_fits(held: u64, size: u64, cap: Option<u64>) -> bool {
    cap.is_none_or(|cap| held.saturating_add(size) <= cap)
}

/// The card memory a committed buffer of `bytes` takes, as the system counts it against the
/// budget: whole pages of 4 KiB. (The hashes of a copy of 64 KiB are 48 bytes and were
/// counted as such. On an RTX 4070, 1,024 committed buffers of 48 bytes took 4 MB of the
/// card's memory in use while D3D12 names 64 KiB for each: examples/card_small_probe.rs.)
pub(crate) fn committed(bytes: u64) -> u64 {
    bytes.max(1).next_multiple_of(4 << 10)
}

/// The least size of before ([`kind`]'s `small_below`), set once with the card's limits.
static SMALL_BELOW: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set_small_below(bytes: u64) {
    SMALL_BELOW.store(bytes, Ordering::Relaxed);
}

pub(crate) fn small_below() -> u64 {
    SMALL_BELOW.load(Ordering::Relaxed)
}

/// Whether a copy of `size` bytes is small.
pub(crate) fn is_small(size: u64) -> bool {
    size < small_below()
}

/// Small copies alive with a card side: count, bytes, bytes of their hashes' buffers.
static LIVE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Small copies turned down for the limits (`VICTORY_CARD_BUFFERS_MB`,
/// `VICTORY_CARD_BUFFERS_SMALL_MB`), and big ones, with their bytes, since the start.
static LIMITED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Refreshes since the last line, by [`Kind`]: nanoseconds (summed over threads), bytes copied, calls.
static REFRESH: [[AtomicU64; 3]; KINDS] = [const { [const { AtomicU64::new(0) }; 3] }; KINDS];

/// Taking and recording what goes up to card sides since the last line: nanoseconds, times.
static SEND: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Frames since the last line.
static FRAMES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn made(size: u64) {
    LIVE[0].fetch_add(1, Ordering::Relaxed);
    LIVE[1].fetch_add(size, Ordering::Relaxed);
}

pub(crate) fn hashed(bytes: u64) {
    LIVE[2].fetch_add(bytes, Ordering::Relaxed);
}

pub(crate) fn gone(size: u64, hashes: u64) {
    LIVE[0].fetch_sub(1, Ordering::Relaxed);
    LIVE[1].fetch_sub(size, Ordering::Relaxed);
    LIVE[2].fetch_sub(hashes, Ordering::Relaxed);
}

/// Bytes of small copies on the card now.
pub(crate) fn held() -> u64 {
    LIVE[1].load(Ordering::Relaxed)
}

pub(crate) fn limited(size: u64) {
    let at = if is_small(size) { 0 } else { 2 };
    LIMITED[at].fetch_add(1, Ordering::Relaxed);
    LIMITED[at + 1].fetch_add(size, Ordering::Relaxed);
}

pub(crate) fn refreshed(kind: Kind, nanos: u64, bytes: u64) {
    let r = &REFRESH[kind as usize];
    r[0].fetch_add(nanos, Ordering::Relaxed);
    r[1].fetch_add(bytes, Ordering::Relaxed);
    r[2].fetch_add(1, Ordering::Relaxed);
}

/// Times a stretch of taking or recording what goes up to card sides, until dropped.
pub(crate) struct Sending(std::time::Instant);

impl Sending {
    pub(crate) fn start() -> Sending {
        Sending(std::time::Instant::now())
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        SEND[0].fetch_add(self.0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        SEND[1].fetch_add(1, Ordering::Relaxed);
    }
}

/// `n` frames were drawn.
pub(crate) fn frames(n: u64) {
    FRAMES.fetch_add(n, Ordering::Relaxed);
    #[cfg(windows)]
    crate::winrefresh::frames(n);
    #[cfg(windows)]
    crate::wsfloor::frames(n);
}

/// The line for the log, with what was counted since the last one taken; `None` if no frame
/// was drawn or no title buffer refreshed.
pub(crate) fn line(min_kb_set: Option<u64>) -> Option<String> {
    let frames = FRAMES.swap(0, Ordering::Relaxed);
    let r: [[u64; 3]; KINDS] = std::array::from_fn(|k| std::array::from_fn(|i| REFRESH[k][i].swap(0, Ordering::Relaxed)));
    let [send_ns, sends] = [0, 1].map(|i| SEND[i].swap(0, Ordering::Relaxed));
    if frames == 0 || r.iter().all(|k| k[2] == 0) {
        return None;
    }
    let live = LIVE.each_ref().map(|a| a.load(Ordering::Relaxed));
    let limited = LIMITED.each_ref().map(|a| a.load(Ordering::Relaxed));
    Some(format_line(frames, &r, [send_ns, sends], live, limited, small_below(), min_kb_set))
}

fn format_line(
    frames: u64,
    r: &[[u64; 3]; KINDS],
    [send_ns, sends]: [u64; 2],
    live: [u64; 3],
    limited: [u64; 4],
    small_below: u64,
    min_kb_set: Option<u64>,
) -> String {
    let f = frames.max(1) as f64;
    let one = |k: Kind| {
        let [ns, bytes, calls] = r[k as usize];
        format!("{:.2} ms {:.2} MB {:.0} calls", ns as f64 / 1e6 / f, bytes as f64 / 1e6 / f, calls as f64 / f)
    };
    format!(
        "small title buffers on the card (below {} KiB; VICTORY_CARD_BUFFERS_MIN_KB={}): {} copies, {:.1} MB, their hashes \
         {:.1} MB; turned down for the limits since the start {} small ({:.1} MB) and {} big ({:.1} MB); refreshes per frame \
         (thread time, bytes, calls): small on the card {}, big on the card {}, small in PC memory {}, big in PC memory {}, \
         other {}; taking and recording what goes up to card sides {:.2} ms in {:.1} calls a frame",
        small_below >> 10,
        min_kb_set.map_or_else(|| "unset".to_owned(), |k| k.to_string()),
        live[0],
        live[1] as f64 / 1e6,
        live[2] as f64 / 1e6,
        limited[0],
        limited[1] as f64 / 1e6,
        limited[2],
        limited[3] as f64 / 1e6,
        one(Kind::CardSmall),
        one(Kind::CardBig),
        one(Kind::PcSmall),
        one(Kind::PcBig),
        one(Kind::Other),
        send_ns as f64 / 1e6 / f,
        sends as f64 / f,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn least_size_from_the_switches() {
        // Unset or 0: the size from the card's budget.
        assert_eq!(least_with_kb(16 * MIB, None, false), 16 * MIB);
        assert_eq!(least_with_kb(16 * MIB, Some(0), false), 16 * MIB);
        // In KiB, under a MiB too, and over the size from the budget as well.
        assert_eq!(least_with_kb(16 * MIB, Some(64), false), 64 << 10);
        assert_eq!(least_with_kb(MIB, Some(32 << 10), false), 32 * MIB);
        // Every size with VICTORY_CARD_ALL.
        assert_eq!(least_with_kb(16 * MIB, Some(64), true), 0);
        // No wrap for absurd numbers.
        assert_eq!(least_with_kb(MIB, Some(u64::MAX), false), u64::MAX);
    }

    #[test]
    fn kinds() {
        let below = 16 * MIB;
        assert_eq!(kind(true, true, 64 << 10, below), Kind::CardSmall);
        assert_eq!(kind(true, true, below, below), Kind::CardBig);
        assert_eq!(kind(false, true, below - (64 << 10), below), Kind::PcSmall);
        assert_eq!(kind(false, true, 32 * MIB, below), Kind::PcBig);
        assert_eq!(kind(true, false, 64 << 10, below), Kind::Other);
        assert_eq!(kind(false, false, 32 * MIB, below), Kind::Other);
        // Before the limits are known nothing is small.
        assert_eq!(kind(false, true, 64 << 10, 0), Kind::PcBig);
    }

    #[test]
    fn small_cap() {
        assert!(small_fits(u64::MAX - 1, 64 << 10, None));
        assert!(small_fits(0, 64 << 10, Some(64 << 10)));
        assert!(!small_fits(1, 64 << 10, Some(64 << 10)));
        assert!(small_fits(255 * MIB, MIB, Some(256 * MIB)));
        assert!(!small_fits(255 * MIB, MIB + 1, Some(256 * MIB)));
        assert!(!small_fits(u64::MAX, 1, Some(u64::MAX - 1)));
    }

    #[test]
    fn committed_sizes() {
        assert_eq!(committed(0), 4 << 10);
        assert_eq!(committed(48), 4 << 10);
        assert_eq!(committed(64 << 10), 64 << 10);
        assert_eq!(committed((64 << 10) + 1), 68 << 10);
        // The hashes of a copy of 16 MiB: 258 pieces of 16 bytes.
        assert_eq!(committed(258 * 16), 8 << 10);
    }

    #[test]
    fn the_line() {
        let mut r = [[0u64; 3]; KINDS];
        r[Kind::CardSmall as usize] = [20_000_000, 3_000_000, 6_000];
        r[Kind::PcBig as usize] = [10_000_000, 1_000_000, 100];
        let line = format_line(10, &r, [5_000_000, 280], [3_900, 255_590_400, 0], [1, 65_536, 0, 0], 16 * MIB, Some(64));
        assert!(line.contains("below 16384 KiB; VICTORY_CARD_BUFFERS_MIN_KB=64"), "{line}");
        assert!(line.contains("3900 copies, 255.6 MB"), "{line}");
        assert!(line.contains("small on the card 2.00 ms 0.30 MB 600 calls"), "{line}");
        assert!(line.contains("big in PC memory 1.00 ms 0.10 MB 10 calls"), "{line}");
        assert!(line.contains("0.50 ms in 28.0 calls a frame"), "{line}");
        let unset = format_line(1, &r, [0, 0], [0; 3], [0; 4], 16 * MIB, None);
        assert!(unset.contains("VICTORY_CARD_BUFFERS_MIN_KB=unset"), "{unset}");
    }
}
