//! A flush's refreshes spread over the kept threads ([`run`]), timed in every
//! build for the "refresh flushes on several threads" line ([`line`]), and the
//! `VICTORY_REFRESH_SIEVE` way of spreading them (off by default).
//!
//! A world submission refreshes some 700 copies in front of its steps, nine in
//! ten known to copy nothing (the play of 2026-12-03, `124258`: 12,600 pieces a
//! frame in 45 flushes, 11,800 known to copy nothing). Those above 256 are
//! looked at on the threads: as before, in slices of 128 (32 without
//! `VICTORY_REFRESH_MIN`), each slice looked at under one take of the
//! write-watch journal and its copies done at once by the thread that looked.
//! A slice is then one piece of work, and the 60-70 copies of a submission
//! that do copy something fall into five or six slices for seven threads: the
//! submitting thread waits for the slice with the most of them.
//!
//! With `VICTORY_REFRESH_SIEVE=1` the same slices are looked at, under the same
//! takes of the journal, but a copy found to need its refresh is put in a list
//! the threads share, and those copies are taken from it one at a time, by
//! whichever thread is free. What is copied doesn't change: the same pieces are
//! said to copy nothing by the same question, the others are refreshed by the
//! same call, each once; only which thread does it, and when, changes.
//! `VICTORY_REFRESH_SIEVE=verify` does the same and counts, per piece, that it
//! was either left out or refreshed, exactly once (the line's "pieces not done
//! exactly once", which must stay 0).

use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};

/// How a flush's refreshes are spread ([`mode`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    /// As before: a slice looked at and its copies done by the same thread.
    Off,
    /// Slices looked at, then the copies found taken one at a time.
    On,
    /// [`Mode::On`], each piece's turn counted.
    Verify,
}

/// `VICTORY_REFRESH_SIEVE`: `1` [`Mode::On`], `verify` [`Mode::Verify`],
/// unset or anything else [`Mode::Off`] (the default). Read once.
pub(super) fn mode() -> Mode {
    #[cfg(test)]
    if let Some(mode) = FORCED.get() {
        return mode;
    }
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| parse(std::env::var("VICTORY_REFRESH_SIEVE").ok().as_deref()))
}

fn parse(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        Some("1") => Mode::On,
        Some("verify") => Mode::Verify,
        _ => Mode::Off,
    }
}

#[cfg(test)]
thread_local! {
    /// The tests' mode for flushes begun on this thread.
    pub(super) static FORCED: std::cell::Cell<Option<Mode>> = const { std::cell::Cell::new(None) };
}

/// Since the last line, of [`run`]'s calls (nanoseconds where timed):
const CALLS: usize = 0;
/// the time each took on the thread that called it;
const WALL: usize = 1;
/// of it, the time after the last piece of work was handed out: the wait for
/// the pieces still being done;
const TAIL: usize = 2;
/// the threads' time inside the work, all threads;
const BUSY: usize = 3;
/// looking whether pieces copy nothing, and the pieces left out and kept;
const SIEVE: usize = 4;
const SKIPPED: usize = 5;
const KEPT: usize = 6;
/// waiting for the write-watch journal's lock to look ([`journal_waited`]);
const JOURNAL: usize = 7;
/// the copies' refreshes, and how many;
const COPY: usize = 8;
const COPIES: usize = 9;
/// the textures brought up to date in the same call, and how many;
const TEXTURE: usize = 10;
const TEXTURES: usize = 11;
/// kept threads that joined, and how long after the call began, summed;
const JOINED: usize = 12;
const JOIN_DELAY: usize = 13;
/// with [`Mode::Verify`], pieces not done exactly once;
const ODD: usize = 14;
/// pieces looked at on the submitting thread, in flushes of 256 or fewer
/// ([`small`]), and the time;
const SMALL_NS: usize = 15;
const SMALL: usize = 16;
/// the longest single piece of work of each call, summed: what the call can't
/// go under however it is spread.
const LONGEST: usize = 17;
static COUNTS: [AtomicU64; 18] = [const { AtomicU64::new(0) }; 18];

fn add(what: usize, n: u64) {
    COUNTS[what].fetch_add(n, Ordering::Relaxed);
}

/// Time waited for the write-watch journal's lock before a slice is looked at.
pub(super) fn journal_waited(took: std::time::Duration) {
    add(JOURNAL, took.as_nanos() as u64);
}

/// A flush of `pieces` (256 or fewer) looked at on the submitting thread, in
/// `took`.
pub(super) fn small(pieces: usize, took: std::time::Duration) {
    add(SMALL, pieces as u64);
    add(SMALL_NS, took.as_nanos() as u64);
}

/// What one call shares between its threads.
struct Shared {
    began: std::time::Instant,
    caller: std::thread::ThreadId,
    next_first: AtomicUsize,
    /// [`Mode::Off`]: the next slice; else the next slice to look at.
    next_slice: AtomicUsize,
    /// Slices looked at ([`Mode::On`]).
    slices_done: AtomicUsize,
    /// Places taken in `found`, and the next of them to be refreshed.
    reserved: AtomicUsize,
    next_copy: AtomicUsize,
    /// The pieces found to need their refresh, in the order found
    /// ([`EMPTY`] until written).
    found: Vec<AtomicUsize>,
    /// [`Mode::Verify`]: each piece's turns.
    turns: Vec<AtomicU8>,
    /// Nanoseconds after `began` at which a thread first found nothing more
    /// to take (0: not yet).
    out_at: AtomicU64,
    longest: AtomicU64,
}

const EMPTY: usize = usize::MAX;

impl Shared {
    fn since(&self) -> u64 {
        (self.began.elapsed().as_nanos() as u64).max(1)
    }

    fn out_of_work(&self) {
        let _ = self.out_at.compare_exchange(0, self.since(), Ordering::Relaxed, Ordering::Relaxed);
    }

    fn turn(&self, piece: usize) {
        if let Some(turns) = self.turns.get(piece) {
            turns.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Brings up to date `first_n` textures (`first`, one per take) and `n` pieces
/// on the kept threads and this one, and returns when all are done. With
/// `sieved`, the pieces are looked at first, by slices of `chunk`: `sieve(start,
/// end, kept)` pushes those of `start..end` not known to copy nothing onto
/// `kept`, and only those are refreshed (`work`). Without it every piece is
/// refreshed. How the pieces are spread is [`mode`]'s (`mode`); what is done is
/// the same in every mode.
#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    mode: Mode,
    first_n: usize,
    first: impl Fn(usize) + Send + Sync + 'static,
    n: usize,
    sieved: bool,
    chunk: usize,
    sieve: impl Fn(usize, usize, &mut Vec<usize>) + Send + Sync + 'static,
    work: impl Fn(usize) + Send + Sync + 'static,
) {
    let chunk = chunk.max(1);
    let slices = n.div_ceil(chunk);
    let pieces_of_work = match mode {
        Mode::Off => first_n + slices,
        // (At most: the looks are quick, the copies are what is spread.)
        Mode::On | Mode::Verify => first_n + n,
    };
    if pieces_of_work == 0 {
        return;
    }
    let shared = Arc::new(Shared {
        began: std::time::Instant::now(),
        caller: std::thread::current().id(),
        next_first: AtomicUsize::new(0),
        next_slice: AtomicUsize::new(0),
        slices_done: AtomicUsize::new(0),
        reserved: AtomicUsize::new(0),
        next_copy: AtomicUsize::new(0),
        found: if mode != Mode::Off && sieved { (0..n).map(|_| AtomicUsize::new(EMPTY)).collect() } else { Vec::new() },
        turns: if mode == Mode::Verify { (0..n).map(|_| AtomicU8::new(0)).collect() } else { Vec::new() },
        out_at: AtomicU64::new(0),
        longest: AtomicU64::new(0),
    });
    let (first, sieve, work) = (Arc::new(first), Arc::new(sieve), Arc::new(work));
    let threads = (crate::shadow::wide_count() + 1).min(pieces_of_work);
    let jobs: Vec<Box<dyn FnOnce() + Send>> = (0..threads)
        .map(|_| {
            let (shared, first, sieve, work) = (shared.clone(), first.clone(), sieve.clone(), work.clone());
            Box::new(move || {
                let job = Job { shared: &shared, first: &*first, sieve: &*sieve, work: &*work, n, sieved, chunk, slices, first_n };
                job.run(mode);
            }) as Box<dyn FnOnce() + Send>
        })
        .collect();
    crate::shadow::wide_run(jobs);
    let wall = shared.since();
    add(CALLS, 1);
    add(WALL, wall);
    let out_at = shared.out_at.load(Ordering::Relaxed);
    add(TAIL, if out_at == 0 { 0 } else { wall.saturating_sub(out_at) });
    add(LONGEST, shared.longest.load(Ordering::Relaxed));
    if mode == Mode::Verify {
        let odd = shared.turns.iter().filter(|t| t.load(Ordering::Relaxed) != 1).count();
        add(ODD, odd as u64);
    }
}

/// One thread's share of a [`run`].
struct Job<'a> {
    shared: &'a Shared,
    first: &'a (dyn Fn(usize) + Send + Sync),
    sieve: &'a (dyn Fn(usize, usize, &mut Vec<usize>) + Send + Sync),
    work: &'a (dyn Fn(usize) + Send + Sync),
    n: usize,
    sieved: bool,
    chunk: usize,
    slices: usize,
    first_n: usize,
}

impl Job<'_> {
    fn run(&self, mode: Mode) {
        let began = std::time::Instant::now();
        let mut did = false;
        match mode {
            Mode::Off => self.as_before(&mut did),
            Mode::On | Mode::Verify => self.sieve_first(&mut did),
        }
        add(BUSY, began.elapsed().as_nanos() as u64);
        if did && std::thread::current().id() != self.shared.caller {
            add(JOINED, 1);
            add(JOIN_DELAY, (began - self.shared.began).as_nanos() as u64);
        }
    }

    fn texture(&self, i: usize) {
        let began = std::time::Instant::now();
        (self.first)(i);
        let ns = began.elapsed().as_nanos() as u64;
        add(TEXTURE, ns);
        add(TEXTURES, 1);
        self.shared.longest.fetch_max(ns, Ordering::Relaxed);
    }

    fn copy(&self, i: usize) {
        let began = std::time::Instant::now();
        (self.work)(i);
        let ns = began.elapsed().as_nanos() as u64;
        add(COPY, ns);
        add(COPIES, 1);
        self.shared.longest.fetch_max(ns, Ordering::Relaxed);
        self.shared.turn(i);
    }

    /// Looks at `start..end` into `kept`, timed; the pieces left out counted.
    fn look(&self, start: usize, end: usize, kept: &mut Vec<usize>) {
        let began = std::time::Instant::now();
        kept.clear();
        (self.sieve)(start, end, kept);
        add(SIEVE, began.elapsed().as_nanos() as u64);
        let skipped = (end - start - kept.len()) as u64;
        add(SKIPPED, skipped);
        add(KEPT, kept.len() as u64);
        super::FLUSHES[2].fetch_add(skipped, Ordering::Relaxed);
        if !self.shared.turns.is_empty() {
            // Left out: their one turn. (Kept ones have theirs when refreshed.)
            let mut next = kept.iter().copied().peekable();
            for i in start..end {
                if next.peek() == Some(&i) {
                    next.next();
                } else {
                    self.shared.turn(i);
                }
            }
        }
    }

    /// As `wide_chunks` in `crate::shadow` did it (gone since): textures one at a time, then
    /// slices, each looked at and its copies done here.
    fn as_before(&self, did: &mut bool) {
        loop {
            let i = self.shared.next_first.fetch_add(1, Ordering::Relaxed);
            if i >= self.first_n {
                break;
            }
            *did = true;
            self.texture(i);
        }
        let mut kept = Vec::with_capacity(self.chunk);
        loop {
            let start = self.shared.next_slice.fetch_add(self.chunk, Ordering::Relaxed);
            if start >= self.n {
                break;
            }
            *did = true;
            let end = (start + self.chunk).min(self.n);
            if self.sieved {
                self.look(start, end, &mut kept);
            } else {
                kept.clear();
                kept.extend(start..end);
            }
            for &i in &kept {
                self.copy(i);
            }
        }
        self.shared.out_of_work();
    }

    /// [`Mode::On`]: slices looked at first, the pieces kept put in the shared
    /// list; then textures, then the pieces of the list, one at a time.
    fn sieve_first(&self, did: &mut bool) {
        let shared = self.shared;
        if self.sieved {
            let mut kept = Vec::with_capacity(self.chunk);
            loop {
                let start = shared.next_slice.fetch_add(self.chunk, Ordering::Relaxed);
                if start >= self.n {
                    break;
                }
                *did = true;
                let end = (start + self.chunk).min(self.n);
                self.look(start, end, &mut kept);
                let at = shared.reserved.fetch_add(kept.len(), Ordering::AcqRel);
                for (k, &i) in kept.iter().enumerate() {
                    shared.found[at + k].store(i, Ordering::Release);
                }
                // (After the places are written: a thread that sees every
                // slice done sees them.)
                shared.slices_done.fetch_add(1, Ordering::AcqRel);
            }
        }
        loop {
            let i = shared.next_first.fetch_add(1, Ordering::Relaxed);
            if i >= self.first_n {
                break;
            }
            *did = true;
            self.texture(i);
        }
        let mut turns = 0u32;
        loop {
            let k = shared.next_copy.fetch_add(1, Ordering::Relaxed);
            // The piece in place `k`, once there is one; `None` once every
            // slice is looked at and fewer than `k + 1` were kept.
            let piece = loop {
                if !self.sieved {
                    break (k < self.n).then_some(k);
                }
                if k < shared.reserved.load(Ordering::Acquire) {
                    let i = shared.found[k].load(Ordering::Acquire);
                    if i != EMPTY {
                        break Some(i);
                    }
                } else if shared.slices_done.load(Ordering::Acquire) == self.slices {
                    // Every place is taken and written now.
                    if k < shared.reserved.load(Ordering::Acquire) {
                        continue;
                    }
                    break None;
                }
                // Another thread is looking at a slice: a few microseconds.
                std::hint::spin_loop();
                turns = turns.wrapping_add(1);
                if turns.is_multiple_of(64) {
                    std::thread::yield_now();
                }
            };
            match piece {
                Some(i) => {
                    *did = true;
                    self.copy(i);
                }
                None => break,
            }
        }
        shared.out_of_work();
    }
}

/// The line, every build, after the preparing line: how the flushes spread
/// over the threads spent the submitting thread's time. Nothing while no flush
/// went wide.
pub(super) fn line(frames: f64) {
    let c: [u64; 18] = std::array::from_fn(|i| COUNTS[i].swap(0, Ordering::Relaxed));
    if c[CALLS] == 0 && c[SMALL] == 0 {
        return;
    }
    let ms = |i: usize| c[i] as f64 / 1e6 / frames;
    let per = |i: usize| c[i] as f64 / frames;
    let threads = crate::shadow::wide_count() + 1;
    let joined = if c[CALLS] == 0 { 0.0 } else { c[JOINED] as f64 / c[CALLS] as f64 };
    let delay_us = if c[JOINED] == 0 { 0.0 } else { c[JOIN_DELAY] as f64 / 1e3 / c[JOINED] as f64 };
    // What the calls would have taken with the threads' work spread evenly
    // over all of them, or the longest piece where that is more.
    let even = (ms(BUSY) / threads as f64).max(ms(LONGEST));
    let verify = match mode() {
        Mode::Verify => format!(", {} pieces not done exactly once", c[ODD]),
        _ => String::new(),
    };
    tracing::info!(
        "refresh flushes on several threads per frame (VICTORY_REFRESH_SIEVE={}): {:.1} flushes, {:.2} ms on the submitting thread, \
         {:.2} ms of it after the last piece was handed out; all threads busy {:.2} ms: {:.2} ms looking at {:.0} pieces ({:.0} known \
         to copy nothing; {:.2} ms of it waiting for the journal's lock), {:.2} ms refreshing {:.0} copies, {:.2} ms bringing {:.0} \
         textures up to date; {:.1} kept threads joined a flush, {:.0} us after it began; spread evenly over {threads} threads (or \
         the longest piece) {:.2} ms; flushes of 256 or fewer looked at on the submitting thread: {:.0} pieces in {:.2} ms{verify}",
        match mode() {
            Mode::Off => "unset",
            Mode::On => "1",
            Mode::Verify => "verify",
        },
        per(CALLS),
        ms(WALL),
        ms(TAIL),
        ms(BUSY),
        ms(SIEVE),
        per(SKIPPED) + per(KEPT),
        per(SKIPPED),
        ms(JOURNAL),
        ms(COPY),
        per(COPIES),
        ms(TEXTURE),
        per(TEXTURES),
        joined,
        delay_us,
        even,
        per(SMALL),
        ms(SMALL_NS),
    );
}

#[cfg(test)]
mod tests {
    use super::{Mode, parse, run};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn the_switch_reads_as_documented() {
        assert_eq!(parse(None), Mode::Off);
        assert_eq!(parse(Some("0")), Mode::Off);
        assert_eq!(parse(Some("1")), Mode::On);
        assert_eq!(parse(Some(" verify ")), Mode::Verify);
        assert_eq!(parse(Some("yes")), Mode::Off);
    }

    /// Whatever the pieces, slices and textures: in every mode each texture is
    /// brought up to date once, each piece the look keeps is refreshed once,
    /// and none it leaves out is.
    #[test]
    fn every_kept_piece_is_done_once_in_every_mode() {
        let mut seed = 0x5EED_1234_9876_ABCDu64;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize % n.max(1)
        };
        for round in 0..120 {
            let n = [0, 1, 3, 31, 128, 129, 700, 2500][round % 8];
            let first_n = below(6);
            let chunk = [1, 7, 32, 128][below(4)];
            let sieved = below(4) != 0;
            // One piece in `every` kept (all of them unsieved).
            let every = 1 + below(12);
            for mode in [Mode::Off, Mode::On, Mode::Verify] {
                let done: Arc<Vec<AtomicU32>> = Arc::new((0..n).map(|_| AtomicU32::new(0)).collect());
                let textures: Arc<Vec<AtomicU32>> = Arc::new((0..first_n).map(|_| AtomicU32::new(0)).collect());
                let looked: Arc<Vec<AtomicU32>> = Arc::new((0..n).map(|_| AtomicU32::new(0)).collect());
                let (t, l, d) = (textures.clone(), looked.clone(), done.clone());
                run(
                    mode,
                    first_n,
                    move |i| {
                        t[i].fetch_add(1, Ordering::Relaxed);
                    },
                    n,
                    sieved,
                    chunk,
                    move |start, end, kept| {
                        for i in start..end {
                            l[i].fetch_add(1, Ordering::Relaxed);
                            if i % every == 0 {
                                kept.push(i);
                            }
                        }
                    },
                    move |i| {
                        // Some work, unevenly.
                        if i % 97 == 0 {
                            std::thread::sleep(std::time::Duration::from_micros(50));
                        }
                        d[i].fetch_add(1, Ordering::Relaxed);
                    },
                );
                for (i, d) in done.iter().enumerate() {
                    let expected = u32::from(!sieved || i % every == 0);
                    assert_eq!(d.load(Ordering::Relaxed), expected, "round {round} {mode:?}: piece {i} of {n}, chunk {chunk}");
                    let looks = looked[i].load(Ordering::Relaxed);
                    assert_eq!(looks, u32::from(sieved), "round {round} {mode:?}: piece {i} looked at {looks} times");
                }
                assert!(textures.iter().all(|t| t.load(Ordering::Relaxed) == 1), "round {round} {mode:?}: textures");
            }
        }
    }

    /// The new way spreads the copies: one slice holding all the slow copies
    /// no longer makes the flush wait for one thread to do them all. (Timing:
    /// run with `--ignored --nocapture`.)
    #[test]
    #[ignore]
    fn slow_copies_in_one_slice() {
        for mode in [Mode::Off, Mode::On] {
            let mut best = f64::MAX;
            for _ in 0..20 {
                let began = std::time::Instant::now();
                run(
                    mode,
                    0,
                    |_| {},
                    700,
                    true,
                    128,
                    |start, end, kept| kept.extend((start..end).filter(|i| i % 128 < 12 && *i < 128 || i % 50 == 0)),
                    |_| {
                        let began = std::time::Instant::now();
                        while began.elapsed() < std::time::Duration::from_micros(200) {
                            std::hint::spin_loop();
                        }
                    },
                );
                best = best.min(began.elapsed().as_secs_f64() * 1e3);
            }
            println!("{mode:?}: best {best:.2} ms");
        }
    }
}
