//! `VICTORY_DSTORAGE_SCRATCH_MB=<n>` (off; 128 is meant, 16 to 1024 are
//! taken): the buffers a request needs on its way (a compressed source read
//! from the file, zlib's output on its way to BCPack, the bytes for
//! scattered physical pages) are kept after the request, up to `n` MiB, and
//! the next request takes the smallest one large enough, instead of a fresh
//! zeroed allocation each time.
//!
//! Why: a fresh multi-megabyte allocation comes from memory the allocator has
//! given back to the host (mimalloc purges what it frees after a few
//! milliseconds), so every 4 KiB page of it faults in zeroed on first touch.
//! A worker pays that beside its read and its unpacking. Kept buffers are
//! already in memory. Only buffers of [`SMALLEST`] and up are kept; below that
//! the allocator's own free lists serve as well. The pool holds at most
//! [`MOST`] buffers, so a request looks through few.
//!
//! After macbox-gdk's `Scratch` (crates/gdk-hle/src/modules/dstorage.rs,
//! GPL-3.0-or-later), which keeps 128 MiB always. Here it is a switch, buffers
//! for scattered pages are zeroed as before (their bytes reach the title even
//! where a decoder wrote fewer), and a line counts what it saved.

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Buffers smaller than this are not kept.
const SMALLEST: usize = 64 << 10;
/// Buffers kept at most.
const MOST: usize = 64;

/// The bytes kept, 0 for off.
fn kept() -> usize {
    static KEPT: OnceLock<usize> = OnceLock::new();
    *KEPT.get_or_init(|| {
        let mb = mb(std::env::var("VICTORY_DSTORAGE_SCRATCH_MB").ok().as_deref());
        if mb > 0 {
            tracing::info!(mb, "dstorage: request buffers kept for the next requests, up to so many MiB (VICTORY_DSTORAGE_SCRATCH_MB)");
        }
        mb << 20
    })
}

/// [`kept`]'s MiB from the switch: 16 to 1024, else 0.
fn mb(asked: Option<&str>) -> usize {
    asked.and_then(|v| v.trim().parse::<usize>().ok()).filter(|mb| (16..=1024).contains(mb)).unwrap_or(0)
}

pub(super) fn on() -> bool {
    kept() > 0
}

/// Buffers kept, by size.
#[derive(Default)]
struct Pool {
    buffers: Vec<Vec<u8>>,
}

impl Pool {
    /// The smallest kept buffer of at least `len` bytes.
    fn take(&mut self, len: usize) -> Option<Vec<u8>> {
        let i = (0..self.buffers.len())
            .filter(|&i| self.buffers[i].len() >= len)
            .min_by_key(|&i| self.buffers[i].len())?;
        Some(self.buffers.swap_remove(i))
    }

    /// Keeps `buffer`, then lets the smallest go while more than `most_bytes`
    /// or [`MOST`] buffers are kept.
    fn give(&mut self, buffer: Vec<u8>, most_bytes: usize) {
        if buffer.len() < SMALLEST || buffer.len() > most_bytes {
            return;
        }
        self.buffers.push(buffer);
        let mut bytes: usize = self.buffers.iter().map(Vec::len).sum();
        while bytes > most_bytes || self.buffers.len() > MOST {
            let Some(smallest) = (0..self.buffers.len()).min_by_key(|&i| self.buffers[i].len()) else {
                break;
            };
            bytes -= self.buffers.swap_remove(smallest).len();
        }
    }

    fn bytes(&self) -> usize {
        self.buffers.iter().map(Vec::len).sum()
    }
}

static POOL: Mutex<Pool> = Mutex::new(Pool { buffers: Vec::new() });

/// Since the last line: buffers taken from the pool, made new, and the bytes
/// made new.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// A buffer of `len` bytes for one request.
pub(super) struct Scratch {
    buffer: Vec<u8>,
    len: usize,
}

impl Scratch {
    /// `len` bytes of whatever an earlier request left in them (with the
    /// switch off, or none kept large enough: zeroed). The request writes
    /// all of them before it reads any, or [`Scratch::truncate`]s to what
    /// it wrote.
    pub(super) fn new(len: usize) -> Scratch {
        Scratch::with(len, kept())
    }

    /// As [`Scratch::new`], every byte zero.
    pub(super) fn zeroed(len: usize) -> Scratch {
        let mut s = Scratch::new(len);
        // (Off, or too small to keep: made zeroed already.)
        if on() && len >= SMALLEST {
            s.fill(0);
        }
        s
    }

    fn with(len: usize, kept: usize) -> Scratch {
        if kept == 0 || len < SMALLEST {
            return Scratch { buffer: vec![0; len], len };
        }
        let taken = POOL.lock().unwrap_or_else(|e| e.into_inner()).take(len);
        let buffer = match taken {
            Some(buffer) => {
                COUNTS[0].fetch_add(1, Ordering::Relaxed);
                buffer
            }
            None => {
                COUNTS[1].fetch_add(1, Ordering::Relaxed);
                COUNTS[2].fetch_add(len as u64, Ordering::Relaxed);
                vec![0; len]
            }
        };
        Scratch { buffer, len }
    }

    /// Only the first `n` bytes count from now on.
    pub(super) fn truncate(&mut self, n: usize) {
        self.len = self.len.min(n);
    }
}

impl std::ops::Deref for Scratch {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.buffer[..self.len]
    }
}

impl std::ops::DerefMut for Scratch {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.buffer[..self.len]
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let kept = kept();
        if kept == 0 {
            return;
        }
        let buffer = std::mem::take(&mut self.buffer);
        POOL.lock().unwrap_or_else(|e| e.into_inner()).give(buffer, kept);
    }
}

/// For the 10 s dstorage summary, with the switch on: buffers reused, made
/// new, MB made new, MB kept now. The counts start anew.
pub(super) fn line() {
    if !on() {
        return;
    }
    let [reused, new, bytes] = COUNTS.each_ref().map(|n| n.swap(0, Ordering::Relaxed));
    let kept = POOL.lock().unwrap_or_else(|e| e.into_inner()).bytes();
    tracing::info!(
        reused,
        new,
        new_mb = format_args!("{:.1}", bytes as f64 / 1e6),
        kept_mb = format_args!("{:.1}", kept as f64 / 1e6),
        "dstorage: request buffers of 64 KiB and up since the last line (VICTORY_DSTORAGE_SCRATCH_MB)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_takes_16_to_1024() {
        assert_eq!(mb(None), 0);
        assert_eq!(mb(Some("8")), 0);
        assert_eq!(mb(Some(" 128 ")), 128);
        assert_eq!(mb(Some("1024")), 1024);
        assert_eq!(mb(Some("2048")), 0);
        assert_eq!(mb(Some("x")), 0);
    }

    #[test]
    fn the_smallest_large_enough_buffer_is_taken() {
        let mut pool = Pool::default();
        for len in [1 << 20, 256 << 10, 4 << 20] {
            pool.give(vec![0; len], 64 << 20);
        }
        assert_eq!(pool.take(200 << 10).map(|b| b.len()), Some(256 << 10));
        assert_eq!(pool.take(2 << 20).map(|b| b.len()), Some(4 << 20));
        assert_eq!(pool.take(2 << 20), None);
        assert_eq!(pool.bytes(), 1 << 20);
    }

    #[test]
    fn the_pool_keeps_its_bytes_and_count() {
        let mut pool = Pool::default();
        // Too small, too large: not kept.
        pool.give(vec![0; 4096], 8 << 20);
        pool.give(vec![0; 16 << 20], 8 << 20);
        assert_eq!(pool.buffers.len(), 0);
        // Over the bytes: the smallest go first.
        for len in [1 << 20, 3 << 20, 2 << 20, 4 << 20] {
            pool.give(vec![0; len], 8 << 20);
        }
        let mut lens: Vec<usize> = pool.buffers.iter().map(Vec::len).collect();
        lens.sort_unstable();
        assert_eq!(lens, [3 << 20, 4 << 20]);
        // Over the count.
        let mut pool = Pool::default();
        for _ in 0..MOST + 5 {
            pool.give(vec![0; SMALLEST], usize::MAX);
        }
        assert_eq!(pool.buffers.len(), MOST);
    }

    #[test]
    fn a_buffer_is_its_length_and_truncates() {
        let mut s = Scratch::with(100 << 10, 0);
        assert_eq!(s.len(), 100 << 10);
        s[0] = 5;
        s.truncate(10);
        assert_eq!(&s[..], &[5, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        s.truncate(1 << 30);
        assert_eq!(s.len(), 10);
    }

    #[test]
    fn a_zeroed_buffer_is_zero() {
        let s = Scratch::zeroed(SMALLEST);
        assert!(s.iter().all(|&b| b == 0));
    }
}
