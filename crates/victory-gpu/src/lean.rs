//! Host memory: switches that let go of what the layer keeps idle in the
//! PC's memory, and a once-a-minute line that says where the process's
//! private memory is (docs/memory-commit.md).
//!
//! The first play session (2026-12-02) ran at 26.6 GB private on average,
//! 30 GB at most, and the PC committed 49 GB of its 56 GB limit with 0.5 GB
//! of RAM free; the title itself has about 13.5 GB. The host side's big
//! holders are D3D12 objects the driver commits whole: command allocators
//! (each list's, grown to the most ever recorded into it and kept so), the
//! lists' upload chunks, and windows of title memory. Every switch here is
//! off by default and only lets go of what nothing used for a while; what
//! is let go is released by the bury thread (`crate::host::retire`), not
//! by the thread that submits.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Seconds from a switch's value: a whole number from 1 to 3600, as
/// milliseconds; anything else (unset, 0, words) is `None`.
fn seconds(value: Option<&str>) -> Option<u64> {
    let s: u64 = value?.trim().parse().ok()?;
    (1..=3600).contains(&s).then_some(s * 1000)
}

fn env_seconds(name: &str) -> Option<u64> {
    seconds(std::env::var(name).ok().as_deref())
}

/// `VICTORY_LIST_IDLE_S=N` (off by default): idle host lists, and kept
/// preludes, that no list took for N seconds are let go. Each is a command
/// allocator and a list: about 0.7 to 2.9 MB of the PC's memory when made
/// (runs 69 and leak3), more once something big was recorded into it, since
/// the driver keeps an allocator's command memory at its most until the
/// allocator goes. Unset, up to 512 lists (`crate::list`'s `IDLE_MOST`) and
/// 256 preludes are kept for the whole run, however few the scene needs
/// now. The lists are taken from the tops of their stacks, so those at the
/// bottoms are what the busiest moment of the last N seconds did not need.
/// Cost: a scene busier than any in the last N seconds makes lists again
/// (some 30 us each in the driver, on the thread that detaches them).
pub(crate) fn list_idle_ms() -> Option<u64> {
    static MS: OnceLock<Option<u64>> = OnceLock::new();
    *MS.get_or_init(|| env_seconds("VICTORY_LIST_IDLE_S"))
}

/// `VICTORY_SCRATCH_IDLE_S=N` (off by default): spare scratch chunks of the
/// lists (upload memory, 256 KiB and 4 MiB each) that no list took for N
/// seconds are let go. Unset, up to 1 GiB of them is kept for the run while
/// the PC's memory is not short (`crate::host`'s `SPARE_KEPT`). Cost as
/// above: a busier scene makes chunks again.
pub(crate) fn scratch_idle_ms() -> Option<u64> {
    static MS: OnceLock<Option<u64>> = OnceLock::new();
    *MS.get_or_init(|| env_seconds("VICTORY_SCRATCH_IDLE_S"))
}

/// `VICTORY_RAM_KEEP_S=N` (off by default): the longest that copies of
/// windows of title memory, staging buffers of textures and the pipeline
/// library's pages are kept once nothing uses them. Unset, five minutes
/// while 12 GiB of the PC's memory is free (`crate::host::keep_freed`), and
/// 2 to 10 s when it is short. The five minutes were for safety (reads past
/// a view into memory given back seconds before lost the device on
/// 2026-11-25); everything let go still waits for the bury lag first.
pub(crate) fn ram_keep_ms() -> Option<u64> {
    static MS: OnceLock<Option<u64>> = OnceLock::new();
    *MS.get_or_init(|| env_seconds("VICTORY_RAM_KEEP_S"))
}

/// Title calls from which a recording counts as big, for
/// `VICTORY_ALLOCATOR_MATCH`.
const BIG_CALLS: u64 = 512;

/// `VICTORY_ALLOCATOR_MATCH=1` (off by default; a number above 1 names the
/// threshold in title calls, 512 for `1`): idle host lists are kept in two
/// stacks by what their allocator grew to, and the title's list that
/// recorded big last time gets a big one again, a small one a small one.
/// Without it a single stack hands any list to any of the title's lists,
/// and since the driver never shrinks an allocator, over minutes every
/// allocator in the pool grows to the biggest recording (a pass of
/// thousands of draws) while most recordings are a handful of calls. With
/// it, the allocators that are big are about as many as the big recordings
/// need at once. Cost: none on the frame path (a stack picked by a flag).
pub(crate) fn allocator_match() -> Option<u64> {
    static MOST: OnceLock<Option<u64>> = OnceLock::new();
    *MOST.get_or_init(|| match std::env::var("VICTORY_ALLOCATOR_MATCH").ok()?.trim().parse::<u64>().ok()? {
        0 => None,
        1 => Some(BIG_CALLS),
        n => Some(n),
    })
}

/// What the switches let go of.
#[derive(Clone, Copy)]
pub(crate) enum Trim {
    /// Idle host lists (`VICTORY_LIST_IDLE_S`).
    Lists,
    /// Kept preludes (the same switch).
    Preludes,
    /// Spare scratch chunks (`VICTORY_SCRATCH_IDLE_S`), with bytes.
    Chunks,
}

/// Since the start, by [`Trim`]: things let go, and their bytes.
static TRIMMED: [[AtomicU64; 2]; 3] = [const { [const { AtomicU64::new(0) }; 2] }; 3];

pub(crate) fn trimmed(what: Trim, count: u64, bytes: u64) {
    TRIMMED[what as usize][0].fetch_add(count, Relaxed);
    TRIMMED[what as usize][1].fetch_add(bytes, Relaxed);
}

/// The sum over the host lists alive of the most title calls one recording
/// into each one's allocator held: what the allocators were grown for, in
/// title calls. Kept always (two atomics at a list's reset).
static ALLOCATOR_CALLS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn allocator_grew(calls: u64) {
    ALLOCATOR_CALLS.fetch_add(calls, Relaxed);
}

pub(crate) fn allocator_gone(peak: u64) {
    ALLOCATOR_CALLS.fetch_sub(peak, Relaxed);
}

/// `VICTORY_RAM_LINE=1`, or `VICTORY_MEMORY_MAP=1` (off by default; any
/// build): one line a minute, "host memory (VICTORY_RAM_LINE)", on a thread
/// of its own. It reads counters the layer keeps anyway and takes the
/// windows' table for reading once: no walk of the address space, nothing
/// on the frame path. Next to `VICTORY_MEMORY_MAP=1`'s commit books (the
/// title's heaps and physical pages) it covers the process.
fn line_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let one = |name: &str| std::env::var(name).is_ok_and(|v| v.trim() == "1");
        one("VICTORY_RAM_LINE") || one("VICTORY_MEMORY_MAP")
    })
}

/// Starts the line's thread, once, if it is asked for. Called by the sweep.
pub(crate) fn start_line() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    if !line_on() {
        return;
    }
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("victory-ram-line".into()).spawn(|| {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
                log_line();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no thread for the host memory line");
        }
    });
}

/// The process's private bytes and working set.
fn process_memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (c.PagefileUsage as u64, c.WorkingSetSize as u64)
}

/// The PC's commit in use and its limit, and its physical memory free.
fn system_memory() -> (u64, u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile), m.ullTotalPageFile, m.ullAvailPhys)
}

fn log_line() {
    use crate::host::{ALIVE, LISTS, PRELUDES_ALIVE};
    let mb = |v: u64| v >> 20;
    let (private, working) = process_memory();
    let (commit, limit, free) = system_memory();
    let alive: Vec<u64> = ALIVE.iter().map(|a| a.load(Relaxed)).collect();
    let [idle, idle_big] = crate::list::idle_lists();
    let lists = ALIVE[0].load(Relaxed);
    let preludes = PRELUDES_ALIVE.load(Relaxed);
    let calls = ALLOCATOR_CALLS.load(Relaxed);
    let [copies, copy_bytes, windows, window_bytes] = crate::shadow::host_memory();
    let staging = crate::texture::live_staging_bytes();
    let trimmed: Vec<[u64; 2]> = TRIMMED.iter().map(|t| [t[0].load(Relaxed), t[1].load(Relaxed)]).collect();
    // What the line names that lies in the PC's memory as the process's own.
    let counted = alive[2] + alive[7] + copy_bytes + staging;
    tracing::info!(
        "host memory (VICTORY_RAM_LINE): process private {} MB ({} MB in memory); the PC's commit {} MB of {} MB, \
         {} MB of RAM free; command allocators: {} host lists alive ({} idle, {} of them big; {} never reset), \
         {} preludes alive ({} kept), grown for {} title calls in all ({} a list); the lists' scratch chunks: {} \
         alive {} MB, of them {} spare {} MB; their other upload buffers: {} alive {} MB; host copies of title \
         memory: {} alive {} MB, of them {} windows outside buffers {} MB (grid by VICTORY_WINDOW_KB); staging \
         buffers of textures {} MB; private beyond what this line counts (the title's heaps, the allocators' \
         command memory, the driver's and our heaps; VICTORY_MEMORY_MAP=1's commit books split the title's part) \
         {} MB; let go since the start: {} idle lists and {} preludes (VICTORY_LIST_IDLE_S), {} chunks {} MB \
         (VICTORY_SCRATCH_IDLE_S); VICTORY_ALLOCATOR_MATCH {}, VICTORY_RAM_KEEP_S {}",
        mb(private),
        mb(working),
        mb(commit),
        mb(limit),
        mb(free),
        lists,
        idle,
        idle_big,
        LISTS[3].load(Relaxed),
        preludes,
        crate::host::preludes_kept(),
        calls,
        calls.checked_div(lists).unwrap_or(0),
        alive[1],
        mb(alive[2]),
        alive[3],
        mb(alive[4]),
        alive[6],
        mb(alive[7]),
        copies,
        mb(copy_bytes),
        windows,
        mb(window_bytes),
        mb(staging),
        mb(private.saturating_sub(counted)),
        trimmed[Trim::Lists as usize][0],
        trimmed[Trim::Preludes as usize][0],
        trimmed[Trim::Chunks as usize][0],
        mb(trimmed[Trim::Chunks as usize][1]),
        allocator_match().map_or_else(|| "off".to_string(), |n| format!("from {n} calls")),
        ram_keep_ms().map_or_else(|| "off".to_string(), |ms| format!("{} s", ms / 1000)),
    );
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn seconds_take_whole_numbers_in_range() {
        assert_eq!(seconds(None), None);
        assert_eq!(seconds(Some("0")), None);
        assert_eq!(seconds(Some("abc")), None);
        assert_eq!(seconds(Some(" 30 ")), Some(30_000));
        assert_eq!(seconds(Some("3600")), Some(3_600_000));
        assert_eq!(seconds(Some("3601")), None);
    }
}
