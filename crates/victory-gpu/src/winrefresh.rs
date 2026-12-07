//! Refreshes of the host copies of windows of title memory (title memory outside buffers,
//! `crate::shadow`'s `window: true`): what their time goes to, and `VICTORY_WINDOW_LOCK_MB`
//! (docs/window-refresh.md).
//!
//! The windows' refreshes took two thirds of the refresh helpers' time (6.9 ms a frame in
//! ordinary scenes, 19.7 ms in the city) and copied at about 1 GB/s, where the big title
//! buffers, through the same copy and compare, went at about 6 GB/s (docs/cpu3.md). Outside
//! the game (the ignored test below) the copy and compare of 64 KiB takes 7.5 us on an idle
//! PC; it takes 24 us when the copy's pages are out of the process's working set and 41 us
//! when title memory's are too: a soft fault of 1-1.5 us for each 4 KiB page, 1.0-1.6 GB/s. The
//! windows' CPU sides are touched only when a refresh copies into them (nine in ten refreshes
//! copy nothing), and the game ran with 20 of its 30 GB of private memory in RAM and under
//! 1 GB of RAM free in the city: Windows takes the cold pages out of the working set, and
//! each refresh faults them back in, from the standby list or, once written out, from the
//! page file.
//!
//! Every build, beside the card-buffers line: the window refreshes per frame split into
//! asking and planning, taking, and whole copies of unwatched memory, their runs, and (one
//! refresh in four) how many of the pages about to be copied are out of the working set, on
//! the copy's side and on title memory's.
//!
//! `VICTORY_WINDOW_LOCK_MB=<n>` (off by default): the 64 KiB pages of a window's CPU side
//! that a refresh copied into are locked in the working set (`VirtualLock`), up to `n` MB in
//! all, and unlocked when the window goes. The process's working-set minimum is raised by `n`
//! MB once, as locking needs. What is locked is only ever the host's own copy, never title
//! memory; a page that cannot be locked is counted and left as it was.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// 64 KiB: the pages a window is locked by (as `crate::watch::PAGE`).
const PAGE: usize = crate::watch::PAGE;

/// A window's pages a lock mask holds: a window is at most 4 MiB.
const MASKED: usize = 64;

/// Frames since the last line (`crate::card_small::frames`).
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// Since the last line: window refreshes' pieces (`Shadow::update_free` calls), their
/// nanoseconds asking and planning, taking, and copying unwatched memory whole; runs taken
/// and their bytes; bytes copied whole.
static T: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// Since the last line: refreshes sampled, the copy's pages looked at and out of the working
/// set, title memory's pages looked at and out of it; of those out, views in the runtime's
/// books alone (`VICTORY_SOFT_VIEWS`), section views (the title's physical pages, shared),
/// and pages in a run taken for the first time (not a refresh of a page written since).
static WS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Bit 15 of a `QueryWorkingSetEx` answer, valid or not: the page belongs to a section (shared
/// memory: here the title's physical pages), not to the process alone.
const SHARED: usize = 1 << 15;

/// Bytes locked now, pages locked since the last line, and refusals since the start (over
/// the budget, or the kernel said no).
static LOCKED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Whether the kernel refused a lock once (its error is said once).
static SAID: AtomicBool = AtomicBool::new(false);

/// `VICTORY_WINDOW_LOCK_MB` in bytes; 0 (off) when unset or not a number.
fn budget() -> u64 {
    static MB: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MB.get_or_init(|| parse_mb(std::env::var("VICTORY_WINDOW_LOCK_MB").ok().as_deref()))
}

/// The budget in bytes for a setting in MB: 0 for nothing, 0 or what isn't a number; at most
/// 8 GiB.
fn parse_mb(v: Option<&str>) -> u64 {
    v.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0).min(8192) << 20
}

/// Whether window pages are locked (`VICTORY_WINDOW_LOCK_MB`).
pub(crate) fn locking() -> bool {
    budget() > 0
}

/// `n` frames were drawn.
pub(crate) fn frames(n: u64) {
    FRAMES.fetch_add(n, Relaxed);
}

/// One piece of a window's refresh: nanoseconds asking the watch and planning, and taking.
pub(crate) fn piece(asking_ns: u64, taking_ns: u64) {
    T[0].fetch_add(1, Relaxed);
    T[1].fetch_add(asking_ns, Relaxed);
    T[2].fetch_add(taking_ns, Relaxed);
}

/// A window's piece takes `runs` runs of `bytes` in all.
pub(crate) fn taken(runs: usize, bytes: u64) {
    if runs > 0 {
        T[4].fetch_add(runs as u64, Relaxed);
        T[5].fetch_add(bytes, Relaxed);
    }
}

/// One piece of a window's refresh copied whole (memory not write-watched).
pub(crate) fn whole(ns: u64, bytes: u64) {
    T[0].fetch_add(1, Relaxed);
    T[3].fetch_add(ns, Relaxed);
    T[6].fetch_add(bytes, Relaxed);
}

/// Before a window's runs are taken: one call in four, whether the first 4 KiB of each 64 KiB
/// page they cover (at most 16) is in the working set, on the copy's side (`data`, which
/// holds title memory from `start` on) and on title memory's. Title memory that the host has
/// not mapped (a view in the runtime's books alone) counts as out, and is counted apart too:
/// it is read from its pages (`crate::host::copy_mapped`), so its "out" is no fault. Of title
/// memory's other pages out, those of sections (the physical pages; an alias the process has
/// not touched through this address reads as out though the page is in RAM) and those in a
/// run taken for the first time (a window new, or let go and made again) are counted apart.
pub(crate) fn sample(data: *mut u8, start: usize, runs: &[(usize, usize, bool)]) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    if runs.is_empty() || !TURN.fetch_add(1, Relaxed).is_multiple_of(4) {
        return;
    }
    const MOST: usize = 16;
    let mut asked = [[0usize; 2]; 2 * MOST];
    let mut first_copy = [false; MOST];
    let mut n = 0;
    'runs: for &(from, to, known) in runs {
        let mut at = from;
        while at < to {
            if n == MOST {
                break 'runs;
            }
            asked[n] = [data.wrapping_add(at - start) as usize, 0];
            asked[MOST + n] = [at, 0];
            first_copy[n] = !known;
            n += 1;
            at = (at / PAGE + 1) * PAGE;
        }
    }
    let [copy_out, title_out] = [0, MOST].map(|first| {
        let part = &mut asked[first..first + n];
        if query(part) { part.iter().filter(|a| a[1] & 1 == 0).count() as u64 } else { 0 }
    });
    let soft = crate::watch::soft();
    let (mut in_books, mut shared, mut first) = (0u64, 0u64, 0u64);
    // (A question that failed counted nothing out, and its answers are not read.)
    for (i, &[at, answer]) in asked[MOST..MOST + n].iter().enumerate().filter(|_| title_out > 0) {
        if answer & 1 != 0 {
            continue;
        }
        if soft.is_some_and(|soft| !(soft.runs)(at, 1).is_empty()) {
            in_books += 1;
            continue;
        }
        shared += u64::from(answer & SHARED != 0);
        first += u64::from(first_copy[i]);
    }
    WS[0].fetch_add(1, Relaxed);
    WS[1].fetch_add(n as u64, Relaxed);
    WS[2].fetch_add(copy_out, Relaxed);
    WS[3].fetch_add(n as u64, Relaxed);
    WS[4].fetch_add(title_out, Relaxed);
    WS[5].fetch_add(in_books, Relaxed);
    WS[6].fetch_add(shared, Relaxed);
    WS[7].fetch_add(first, Relaxed);
}

/// `QueryWorkingSetEx` of `asked` (address, answer); bit 0 of an answer: in the working set.
fn query(asked: &mut [[usize; 2]]) -> bool {
    use windows_sys::Win32::System::ProcessStatus::K32QueryWorkingSetEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: our own process; `asked` holds that many entries of two words each, as the call
    // fills them in.
    unsafe { K32QueryWorkingSetEx(GetCurrentProcess(), asked.as_mut_ptr().cast(), size_of_val(asked) as u32) != 0 }
}

/// After a window's runs were taken into its CPU side (`data`, `len` bytes, holding title
/// memory from `start` on): with `VICTORY_WINDOW_LOCK_MB`, the 64 KiB pages they wrote that
/// `mask` (the window's locked pages) doesn't hold yet are locked, within the budget.
pub(crate) fn keep(mask: &AtomicU64, data: *mut u8, start: usize, len: usize, runs: &[(usize, usize, bool)]) {
    keep_within(budget(), mask, data, start, len, runs);
}

/// [`keep`] within `most` bytes locked in all.
fn keep_within(most: u64, mask: &AtomicU64, data: *mut u8, start: usize, len: usize, runs: &[(usize, usize, bool)]) {
    if most == 0 || runs.is_empty() {
        return;
    }
    let mut want = 0u64;
    for &(from, to, _) in runs {
        if to <= from {
            continue;
        }
        let (first, last) = ((from - start) / PAGE, (to - 1 - start) / PAGE);
        for page in first..=last.min(MASKED - 1) {
            want |= 1 << page;
        }
    }
    // Claimed first: two refreshes of the window on two threads lock a page once.
    let new = want & !mask.fetch_or(want, Relaxed);
    if new == 0 {
        return;
    }
    quota(most);
    let mut bits = new;
    while bits != 0 {
        let first = bits.trailing_zeros() as usize;
        let n = (bits >> first).trailing_ones() as usize;
        let run = (((1u128 << n) - 1) << first) as u64;
        bits &= !run;
        let bytes = (n * PAGE).min(len.saturating_sub(first * PAGE));
        let locked = bytes > 0 && LOCKED[0].fetch_add(bytes as u64, Relaxed) + bytes as u64 <= most && {
            // SAFETY: `[first * PAGE, + bytes)` lies in the window's CPU side, mapped as long
            // as the window lives; locking changes no byte of it.
            let ok = unsafe { windows_sys::Win32::System::Memory::VirtualLock(data.add(first * PAGE).cast(), bytes) } != 0;
            if !ok && !SAID.swap(true, Relaxed) {
                let error = std::io::Error::last_os_error();
                tracing::warn!(%error, "a window's CPU side could not be locked in the working set (VICTORY_WINDOW_LOCK_MB); counted, left as it was");
            }
            ok
        };
        if locked {
            LOCKED[1].fetch_add(n as u64, Relaxed);
        } else {
            if bytes > 0 {
                LOCKED[0].fetch_sub(bytes as u64, Relaxed);
            }
            LOCKED[2].fetch_add(1, Relaxed);
            mask.fetch_and(!run, Relaxed);
        }
    }
}

/// When a window goes: its locked pages (`mask`) are unlocked while its CPU side (`data`,
/// `len` bytes) is still mapped.
pub(crate) fn unlock(mask: u64, data: *mut u8, len: usize) {
    let mut bits = mask;
    while bits != 0 {
        let first = bits.trailing_zeros() as usize;
        let n = (bits >> first).trailing_ones() as usize;
        bits &= !((((1u128 << n) - 1) << first) as u64);
        let bytes = (n * PAGE).min(len.saturating_sub(first * PAGE));
        if bytes > 0 {
            // SAFETY: pages of the window's CPU side, still mapped; unlocking changes no byte.
            unsafe { windows_sys::Win32::System::Memory::VirtualUnlock(data.add(first * PAGE).cast(), bytes) };
            LOCKED[0].fetch_sub(bytes as u64, Relaxed);
        }
    }
}

/// Raises the process's working-set minimum (and its maximum, if under it) by `most` once:
/// pages locked count against the minimum.
fn quota(most: u64) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        use windows_sys::Win32::System::Memory::{GetProcessWorkingSetSizeEx, SetProcessWorkingSetSizeEx};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let (mut min, mut max, mut flags) = (0usize, 0usize, 0u32);
        // SAFETY: our own process; plain out values.
        let set = unsafe {
            GetProcessWorkingSetSizeEx(GetCurrentProcess(), &mut min, &mut max, &mut flags) != 0 && {
                let min = min + most as usize;
                SetProcessWorkingSetSizeEx(GetCurrentProcess(), min, max.max(min + (64 << 20)), flags) != 0
            }
        };
        if set {
            tracing::info!(mb = most >> 20, "working-set minimum raised for the windows' locked pages (VICTORY_WINDOW_LOCK_MB)");
        } else {
            let error = std::io::Error::last_os_error();
            tracing::warn!(%error, "the working-set minimum could not be raised (VICTORY_WINDOW_LOCK_MB); locks may be refused");
        }
    });
}

/// The line for the log, with what was counted since the last one; `None` if no frame was
/// drawn or no window refreshed.
pub(crate) fn line() -> Option<String> {
    let frames = FRAMES.swap(0, Relaxed);
    let t = T.each_ref().map(|a| a.swap(0, Relaxed));
    let ws = WS.each_ref().map(|a| a.swap(0, Relaxed));
    let locked = [LOCKED[0].load(Relaxed), LOCKED[1].swap(0, Relaxed), LOCKED[2].load(Relaxed)];
    if frames == 0 || t[0] == 0 {
        return None;
    }
    Some(format_line(frames, t, ws, locked, budget()))
}

fn format_line(frames: u64, t: [u64; 7], ws: [u64; 8], locked: [u64; 3], budget: u64) -> String {
    let f = frames as f64;
    let ms = |ns: u64| ns as f64 / 1e6 / f;
    let share = |out: u64, of: u64| if of == 0 { 0.0 } else { out as f64 * 100.0 / of as f64 };
    let (copy_out, title_out) = (share(ws[2], ws[1]), share(ws[4], ws[3]));
    let in_books = share(ws[5], ws[3]);
    let shared = share(ws[6], ws[3]);
    let private = share(ws[4].saturating_sub(ws[5] + ws[6]), ws[3]);
    // The 4 KiB pages taken a frame, times the share sampled out (views in the books alone
    // are read from their pages: no fault), at about 1 us a fault.
    let pages = t[5] as f64 / 4096.0 / f;
    let faults_ms = pages * (copy_out + title_out - in_books) / 100.0 * 1e-3;
    format!(
        "window refreshes per frame (title memory outside buffers): {:.0} pieces, {:.2} ms asking the watch and \
         planning, {:.2} ms taking {:.0} runs of {:.1} KB on average ({:.2} MB), {:.2} ms copying unwatched memory \
         whole ({:.2} MB); before taking ({:.0} refreshes sampled a frame), {:.0} % of the copy's pages and {:.0} % \
         of title memory's were out of the working set ({:.0} % views in the books alone, read from their pages; \
         {:.0} % section views, the physical pages; {:.0} % the title's private heaps; {:.0} % in runs taken for the \
         first time): about {:.2} ms of faults at 1 us a 4 KiB page, more from the page file; locked pages \
         (VICTORY_WINDOW_LOCK_MB={}): {} MB now, {:.1} pages of 64 KiB locked a frame, {} refused since the start",
        t[0] as f64 / f,
        ms(t[1]),
        ms(t[2]),
        t[4] as f64 / f,
        if t[4] == 0 { 0.0 } else { t[5] as f64 / t[4] as f64 / 1e3 },
        t[5] as f64 / 1e6 / f,
        ms(t[3]),
        t[6] as f64 / 1e6 / f,
        ws[0] as f64 / f,
        copy_out,
        title_out,
        in_books,
        shared,
        private,
        share(ws[7], ws[3]),
        faults_ms,
        if budget == 0 { "unset".to_owned() } else { (budget >> 20).to_string() },
        locked[0] >> 20,
        locked[1] as f64 / f,
        locked[2],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_read_in_mb() {
        assert_eq!(parse_mb(None), 0);
        assert_eq!(parse_mb(Some("x")), 0);
        assert_eq!(parse_mb(Some(" 512 ")), 512 << 20);
        assert_eq!(parse_mb(Some("100000")), 8192 << 20);
    }

    #[test]
    fn the_line_reads_per_frame() {
        let line = format_line(2, [20, 4_000_000, 10_000_000, 0, 10, 2 << 20, 0], [8, 32, 16, 32, 0, 0, 0, 0], [0, 0, 0], 0);
        assert!(line.contains("10 pieces"), "{line}");
        assert!(line.contains("2.00 ms asking"), "{line}");
        assert!(line.contains("50 % of the copy's pages"), "{line}");
        // Title memory's pages out, split: a quarter in the books alone (no fault), an eighth
        // section views, the rest the title's private heaps.
        let line = format_line(1, [1, 0, 0, 0, 1, 4096 * 400, 0], [1, 32, 0, 32, 16, 8, 4, 2], [0, 0, 0], 0);
        assert!(line.contains("50 % of title memory's were out of the working set (25 % views in the books alone"), "{line}");
        assert!(line.contains("12 % section views"), "{line}");
        assert!(line.contains("12 % the title's private heaps; 6 % in runs taken for the first time"), "{line}");
        // 400 pages taken, a quarter of them faulting (half out, less the books' quarter).
        assert!(line.contains("about 0.10 ms of faults"), "{line}");
        assert!(line.contains("VICTORY_WINDOW_LOCK_MB=unset"), "{line}");
    }

    /// Pages of a private allocation locked by `keep` are counted, claimed in the mask, and
    /// given back by `unlock`.
    #[test]
    fn locked_pages_are_counted_and_given_back() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
        let len = 4 << 20;
        // SAFETY: a fresh private allocation, freed below.
        let data = unsafe { VirtualAlloc(std::ptr::null(), len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast::<u8>();
        assert!(!data.is_null());
        let mask = AtomicU64::new(0);
        let start = 0x1000_0000;
        let before = LOCKED[0].load(Relaxed);
        keep_within(64 << 20, &mask, data, start, len, &[(start + 100, start + PAGE + 1, true)]);
        assert_eq!(mask.load(Relaxed), 0b11);
        assert_eq!(LOCKED[0].load(Relaxed) - before, 2 * PAGE as u64);
        // Locked once: a second refresh of the same pages locks nothing more.
        keep_within(64 << 20, &mask, data, start, len, &[(start, start + 2 * PAGE, true)]);
        assert_eq!(LOCKED[0].load(Relaxed) - before, 2 * PAGE as u64);
        unlock(mask.load(Relaxed), data, len);
        assert_eq!(LOCKED[0].load(Relaxed), before);
        // SAFETY: allocated above.
        unsafe { VirtualFree(data.cast(), 0, MEM_RELEASE) };
    }

    /// The copy pattern of a window refresh outside the game: 64 KiB pages copied into a
    /// scratch page, compared word by word with the CPU side and the changed words put in
    /// (`Shadow::take`), warm, with the CPU side out of the working set, and with both sides
    /// out (`VirtualUnlock` of pages that are not locked takes them out), and with the CPU side
    /// locked as `VICTORY_WINDOW_LOCK_MB` does. 5700X3D, 2026-12-02, other builds running:
    /// 16-21, 37-59, 62-93 and 37-65 us a page (about 3.5, 1.5, 1.0 and 1.6 GB/s), some 1.3 us
    /// a fault of a 4 KiB page; the same pattern alone on an idle PC: 7.5, 24 and 41 us.
    /// `cargo test -p victory-gpu --release --lib winrefresh -- --ignored --nocapture`
    #[test]
    #[ignore = "a benchmark: run by hand"]
    fn copy_pattern_with_pages_out_of_the_working_set() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualLock, VirtualUnlock};
        const N: usize = 1024;
        let total = N * PAGE;
        let alloc = || {
            // SAFETY: a fresh private allocation, freed below.
            let p = unsafe { VirtualAlloc(std::ptr::null(), total, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE) }.cast::<u8>();
            assert!(!p.is_null());
            // SAFETY: just allocated, `total` bytes.
            unsafe { std::ptr::write_bytes(p, 1, total) };
            p
        };
        let (title, copy) = (alloc(), alloc());
        let mut scratch = vec![0u8; PAGE];
        let take = |i: usize, scratch: &mut [u8]| {
            // SAFETY: page `i` of both allocations.
            let (t, held) = unsafe { (title.add(i * PAGE), std::slice::from_raw_parts_mut(copy.add(i * PAGE), PAGE)) };
            // SAFETY: as above.
            unsafe { std::ptr::copy_nonoverlapping(t, scratch.as_mut_ptr(), PAGE) };
            for w in (0..PAGE).step_by(4) {
                if scratch[w..w + 4] != held[w..w + 4] {
                    held[w..w + 4].copy_from_slice(&scratch[w..w + 4]);
                }
            }
        };
        let mut round = |name: &str, out_copy: bool, out_title: bool, lock: bool| {
            for i in 0..N {
                // SAFETY: inside the allocation; a word the title changed.
                unsafe { *title.add(i * PAGE + 128) ^= 0xff };
            }
            // SAFETY: our own allocations; unlocking pages that aren't locked takes them out
            // of the working set and changes no byte.
            unsafe {
                if lock {
                    quota(256 << 20);
                    assert!(VirtualLock(copy.cast(), total) != 0, "{}", std::io::Error::last_os_error());
                }
                if out_copy && !lock {
                    VirtualUnlock(copy.cast(), total);
                }
                if out_title {
                    VirtualUnlock(title.cast(), total);
                }
            }
            let started = std::time::Instant::now();
            for i in 0..N {
                take(i, &mut scratch);
            }
            let us = started.elapsed().as_secs_f64() * 1e6 / N as f64;
            println!("{name:52} {us:7.2} us a 64 KiB page ({:.2} GB/s)", PAGE as f64 / us / 1e3);
            if lock {
                // SAFETY: locked above.
                unsafe { VirtualUnlock(copy.cast(), total) };
            }
        };
        round("warm", false, false, false);
        round("the copy's side out of the working set", true, false, false);
        round("both sides out", true, true, false);
        round("the copy's side locked, title memory out", false, true, true);
        // SAFETY: allocated above.
        unsafe {
            VirtualFree(title.cast(), 0, MEM_RELEASE);
            VirtualFree(copy.cast(), 0, MEM_RELEASE);
        }
    }
}
