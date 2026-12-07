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

/// `VICTORY_ALLOCATOR_MOST=N` (off by default; N title calls, 64 or more):
/// a host list whose command allocator ever held a recording of N title
/// calls or more is let go after its run instead of going back to the idle
/// stacks, and a list made new takes its place when one is needed. The
/// driver keeps an allocator's command memory at the most ever recorded
/// into it and gives none back on a reset (`tests::where_buffers_are_charged`),
/// so without it every allocator that once took a big pass holds that
/// memory for the run: in the third session (`ram-lean`, log 061342) 690 of
/// 1,470 host lists had allocators grown for 512 calls or more, while
/// recordings of 512 or more were 4 to 70 a second. The memory goes back to
/// the PC (it is in RAM, written by the driver), unlike the card's memory
/// that is also in the process's private commit. Cost: one list made a
/// second (some 30 us, on the thread that takes a list) and its command
/// memory grown again, for each recording of N calls or more: under one a
/// second at 2048, some 70 at 512 (that session's counts). Works with or
/// without `VICTORY_ALLOCATOR_MATCH`; the line counts what it let go.
pub(crate) fn allocator_most() -> Option<u64> {
    static MOST: OnceLock<Option<u64>> = OnceLock::new();
    *MOST.get_or_init(|| allocator_most_from(std::env::var("VICTORY_ALLOCATOR_MOST").ok().as_deref()))
}

fn allocator_most_from(value: Option<&str>) -> Option<u64> {
    value?.trim().parse::<u64>().ok().filter(|&n| n >= 64)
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
    /// Host lists whose allocators grew past `VICTORY_ALLOCATOR_MOST`.
    Grown,
    /// Our heap's committed memory given back by `VICTORY_HEAP_PURGE_S`
    /// (rounds, and bytes by the heap's own count).
    Heap,
}

/// Since the start, by [`Trim`]: things let go, and their bytes.
static TRIMMED: [[AtomicU64; 2]; 5] = [const { [const { AtomicU64::new(0) }; 2] }; 5];

pub(crate) fn trimmed(what: Trim, count: u64, bytes: u64) {
    TRIMMED[what as usize][0].fetch_add(count, Relaxed);
    TRIMMED[what as usize][1].fetch_add(bytes, Relaxed);
}

/// The sum over the host lists alive of the most title calls one recording
/// into each one's allocator held: what the allocators were grown for, in
/// title calls. Kept always (two atomics at a list's reset).
static ALLOCATOR_CALLS: AtomicU64 = AtomicU64::new(0);

/// Size classes of recordings and allocators, in title calls: under 64,
/// under 256, under 512 (`VICTORY_ALLOCATOR_MATCH`'s default line), under
/// 2,048, under 8,192, and more.
const SIZE_LINES: [u64; 5] = [64, 256, 512, 2048, 8192];

fn size_class(calls: u64) -> usize {
    SIZE_LINES.iter().take_while(|&&line| calls >= line).count()
}

/// Recordings since the last line, by [`size_class`] of their title calls
/// (empty ones too: a reset of a list nothing was recorded into).
static RECORDED: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// Host lists alive whose allocator held a recording, by [`size_class`] of
/// their peak (the rest never held one).
static PEAKS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// At a host list's reset: the recording that ended held `recorded` title
/// calls; its allocator's peak was `before`. Three atomics, at each reset.
pub(crate) fn allocator_recorded(recorded: u64, before: u64) {
    RECORDED[size_class(recorded)].fetch_add(1, Relaxed);
    if recorded > before {
        ALLOCATOR_CALLS.fetch_add(recorded - before, Relaxed);
        if before > 0 {
            PEAKS[size_class(before)].fetch_sub(1, Relaxed);
        }
        PEAKS[size_class(recorded)].fetch_add(1, Relaxed);
    }
}

pub(crate) fn allocator_gone(peak: u64) {
    ALLOCATOR_CALLS.fetch_sub(peak, Relaxed);
    if peak > 0 {
        PEAKS[size_class(peak)].fetch_sub(1, Relaxed);
    }
}

/// What the title's memory calls (`victory-hle`'s xmem) hold, asked by the
/// line: the title's `XMemVirtualAlloc` allocations, the bytes they reserve
/// and those they commit (private), the bytes of physical pages committed
/// (pagefile-backed sections: the PC's commit, not private), and what
/// `XMemAllocDefault` holds in our heap.
pub type TitleMemory = [u64; 5];

static TITLE_MEMORY: OnceLock<fn() -> TitleMemory> = OnceLock::new();

/// `victory-hle` hands the line its way of asking what the title's memory
/// calls hold ([`TitleMemory`]); the line runs it on its own thread.
pub fn title_memory_probe(probe: fn() -> TitleMemory) {
    let _ = TITLE_MEMORY.set(probe);
}

/// mimalloc's statistics (`mimalloc-stats.h`, `MI_STAT_VERSION` 5, as built
/// by libmimalloc-sys 0.1.49): a header, then counts of three numbers
/// (total, peak, current), of which the line reads `reserved` and
/// `committed`. mimalloc keeps those two in every build (its OS layer
/// counts them whatever `MI_STAT` says). The size must match exactly or
/// mimalloc refuses to fill it in.
#[repr(C)]
struct MiStats {
    size: usize,
    version: usize,
    pages: [i64; 3],
    reserved: [i64; 3],
    committed: [i64; 3],
    rest: [u64; (MI_STATS_BYTES - 88) / 8],
}

const MI_STATS_BYTES: usize = 4368;
const MI_STAT_VERSION: usize = 5;

unsafe extern "C" {
    fn mi_stats_get(stats: *mut MiStats) -> bool;
}

/// What mimalloc, the allocator of our Rust code (`crate::heap`; the
/// title's `XMemAllocDefault` too), has committed and reserved from
/// Windows, in bytes. `None` if mimalloc would not say (another layout).
fn our_heap() -> Option<[u64; 2]> {
    let mut stats = Box::new(MiStats {
        size: MI_STATS_BYTES,
        version: MI_STAT_VERSION,
        pages: [0; 3],
        reserved: [0; 3],
        committed: [0; 3],
        rest: [0; (MI_STATS_BYTES - 88) / 8],
    });
    // SAFETY: a zeroed structure of the size and version mimalloc checks
    // before it writes; it takes its own locks.
    unsafe { mi_stats_get(&raw mut *stats) }
        .then(|| [stats.committed[2].max(0) as u64, stats.reserved[2].max(0) as u64])
}

/// Whether the host memory line is on: `VICTORY_RAM_LINE=1`, or
/// `VICTORY_MEMORY_MAP=1`. (`victory-hle` asks too: its title books are kept
/// for the line then.)
pub fn ram_line_on() -> bool {
    line_on()
}

/// `VICTORY_RAM_LINE=1`, or `VICTORY_MEMORY_MAP=1` (off by default; any
/// build): one line a minute, "host memory (VICTORY_RAM_LINE)", on a thread
/// of its own, and beside it "host memory split (VICTORY_RAM_LINE)". They
/// read counters the layer keeps anyway, take the windows' table for
/// reading once, ask mimalloc and DXGI once, and walk the title's own
/// allocations (a query per stretch of each, not per page): no walk of the
/// address space, nothing on the frame path. Next to `VICTORY_MEMORY_MAP=1`'s
/// commit books (which also say what of the title's heaps is in memory) it
/// covers the process.
fn line_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let one = |name: &str| std::env::var(name).is_ok_and(|v| v.trim() == "1");
        one("VICTORY_RAM_LINE") || one("VICTORY_MEMORY_MAP")
    })
}

/// Starts the line's thread, once, if it is asked for, and the heap purge's
/// ([`heap_purge_ms`]), and the working-set floor and its line
/// (`crate::wsfloor`, `VICTORY_WS_FLOOR_MB`). Called by the sweep.
pub(crate) fn start_line() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    start_heap_purge();
    crate::wsfloor::start();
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

/// `VICTORY_HEAP_PURGE_S=N` (off by default; 1 to 3600): every N seconds a
/// thread of its own asks mimalloc (our heap, `crate::heap`) to give back
/// to Windows at once what it holds free: `mi_collect(true)`, which purges
/// every range of its arenas that waits for its purge delay (1 s, and only
/// done when some thread next allocates) and the free pages of the calling
/// thread. Our heap held 1.5 GB committed in the menu and 2.9 GB in play in
/// the third session (log 061342); how much of it was free is not said in a
/// release build, so the line counts what the purges gave back (the heap's
/// committed bytes before and after each). Cost: the decommits take
/// Windows' address-space lock for a moment, on that thread, off the frame
/// path; a block freed and asked for again is committed again.
pub(crate) fn heap_purge_ms() -> Option<u64> {
    static MS: OnceLock<Option<u64>> = OnceLock::new();
    *MS.get_or_init(|| env_seconds("VICTORY_HEAP_PURGE_S"))
}

unsafe extern "C" {
    fn mi_collect(force: bool);
}

fn start_heap_purge() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    let Some(every) = heap_purge_ms() else {
        return;
    };
    if crate::heap::name() != "mimalloc" {
        return;
    }
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("victory-heap-purge".into()).spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(every));
                purge_heap();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no thread for the heap purge");
        }
    });
}

/// One purge of our heap ([`heap_purge_ms`]); what it gave back is counted.
fn purge_heap() {
    let before = our_heap().map_or(0, |h| h[0]);
    // SAFETY: mimalloc's own call; it takes its own locks.
    unsafe { mi_collect(true) };
    let after = our_heap().map_or(before, |h| h[0]);
    trimmed(Trim::Heap, 1, before.saturating_sub(after));
}

/// The process's memory as Windows counts it, in bytes.
#[derive(Clone, Copy, Default, Debug)]
struct ProcessMemory {
    /// Private commit (Task Manager's "Commit size").
    private: u64,
    /// Working set: what of the process is in memory, its own and shared.
    working: u64,
    /// Of the private commit, what is in memory.
    private_working: u64,
    /// Commit of shared memory the process maps: pagefile-backed sections
    /// (the title's physical pages) and the like. In the PC's commit, not in
    /// `private`.
    shared_commit: u64,
}

/// [`ProcessMemory`] of our process. (`PROCESS_MEMORY_COUNTERS_EX2` from
/// Windows 10 1809 on; older systems fill only the first part, and the two
/// figures it adds stay 0.)
fn process_memory() -> ProcessMemory {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure (its own size in `cb`).
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) };
    ProcessMemory {
        private: c.PagefileUsage as u64,
        working: c.WorkingSetSize as u64,
        private_working: c.PrivateWorkingSetSize as u64,
        shared_commit: c.SharedCommitUsage,
    }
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
    let ProcessMemory { private, working, .. } = process_memory();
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
         buffers of textures {} MB; private beyond what this line counts (the title's heaps, the card's memory, the allocators' \
         command memory, the driver's and our heaps; VICTORY_MEMORY_MAP=1's commit books split the title's part) \
         {} MB; let go since the start: {} idle lists and {} preludes (VICTORY_LIST_IDLE_S), {} chunks {} MB \
         (VICTORY_SCRATCH_IDLE_S), {} lists with allocators grown past VICTORY_ALLOCATOR_MOST ({}), {} MB of our \
         heap in {} purges (VICTORY_HEAP_PURGE_S); VICTORY_ALLOCATOR_MATCH {}, VICTORY_RAM_KEEP_S {}",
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
        trimmed[Trim::Grown as usize][0],
        allocator_most().map_or_else(|| "off".to_string(), |n| format!("{n} calls")),
        mb(trimmed[Trim::Heap as usize][1]),
        trimmed[Trim::Heap as usize][0],
        allocator_match().map_or_else(|| "off".to_string(), |n| format!("from {n} calls")),
        ram_keep_ms().map_or_else(|| "off".to_string(), |ms| format!("{} s", ms / 1000)),
    );
    split_line(lists + preludes, counted);
}

/// What one host list, or one prelude, costs empty, in the process's
/// private commit: 256 empty host lists made on an RTX 4070 (driver of
/// 2026-12) took 214 MB private, 51 MB of it in DXGI's non-local use
/// (`tests::where_buffers_are_charged`). What their allocators grew to
/// beyond that is not said by the driver.
const EMPTY_LIST_BYTES: u64 = 214 * (1 << 20) / 256;

/// The second line: the private commit beyond the first line's, split by
/// who holds it. `lists` are host lists and preludes alive, `named` the
/// bytes the first line named (scratch chunks, upload buffers, host copies,
/// staging).
///
/// System-memory buffers (upload heaps, the write-back windows and host
/// copies, staging) are the process's private commit one for one, and DXGI
/// counts them as its non-local use (`tests::where_buffers_are_charged`):
/// so non-local use less what the first line named is the driver's other
/// buffers in the PC's memory.
fn split_line(lists: u64, named: u64) {
    let mb = |v: u64| v >> 20;
    let p = process_memory();
    let title = TITLE_MEMORY.get().map(|probe| probe());
    let heap = our_heap();
    let video = crate::host::host().and_then(|h| h.video_memory());
    let non_local = video.map(|v| v[3]);
    // The card's own memory the process uses: in its private commit one for
    // one, not in the PC's RAM (`tests::where_card_memory_is_charged`).
    let card = video.map(|v| v[1]);
    let recorded: Vec<u64> = RECORDED.iter().map(|r| r.swap(0, Relaxed)).collect();
    let peaks: Vec<u64> = PEAKS.iter().map(|r| r.load(Relaxed) as i64).map(|n| n.max(0) as u64).collect();
    let [copied, slot_held, slot_bytes, list_held, list_bytes, lengthless, lengthless_bytes, grid] =
        crate::shadow::window_use();
    let floor = lists * EMPTY_LIST_BYTES;
    let title_private = title.map_or(0, |t| t[2]);
    let heap_committed = heap.map_or(0, |h| h[0]);
    // The driver's buffers in the PC's memory beyond what the first line named.
    let driver_buffers = non_local.map_or(0, |n| n.saturating_sub(named));
    let left = p
        .private
        .saturating_sub(named)
        .saturating_sub(title_private)
        .saturating_sub(heap_committed)
        .saturating_sub(driver_buffers)
        .saturating_sub(card.unwrap_or(0))
        .saturating_sub(floor);
    let title_text = title.map_or_else(
        || "not said (the title's books are kept only when the line is on from the start)".to_string(),
        |t| {
            format!(
                "{} XMemVirtualAlloc allocations reserving {} MB, {} MB committed (private); its physical pages {} MB \
                 committed (sections: the PC's commit, not private); XMemAllocDefault {} MB (in our heap)",
                t[0],
                mb(t[1]),
                mb(t[2]),
                mb(t[3]),
                mb(t[4])
            )
        },
    );
    let classes = |v: &[u64]| {
        let names = ["<64", "<256", "<512", "<2048", "<8192", "8192+"];
        names.iter().zip(v).map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(", ")
    };
    tracing::info!(
        "host memory split (VICTORY_RAM_LINE): process private {} MB ({} MB of it in memory), shared commit {} MB; \
         the first line named {} MB; the title: {}; our heap (mimalloc, our Rust code) {}; the driver's buffers in \
         the PC's memory beyond those named (DXGI non-local use {} MB, less the named): {} MB; the card's own \
         memory (DXGI local use: in the private commit, not in RAM) {} MB; private not in memory {} MB; host lists \
         and preludes {} at {:.2} MB empty: {} MB; left (the allocators' grown command memory, the driver's and runtime's \
         own heaps, pipelines, other code's heaps): {} MB. Recordings in the last minute by title calls: {}; host \
         lists by their allocator's peak: {} (the rest never recorded). Windows of title memory: {} MB ever copied \
         into; {} shown by a descriptor slot ({} MB), {} held by a list or pass ({} MB), {} asked for without a \
         length ({} MB, root views: 4 MiB grid whatever VICTORY_WINDOW_KB says); grid {} KiB",
        mb(p.private),
        mb(p.private_working),
        mb(p.shared_commit),
        mb(named),
        title_text,
        heap.map_or_else(|| "not said".to_string(), |h| format!("{} MB committed of {} MB reserved", mb(h[0]), mb(h[1]))),
        non_local.map_or_else(|| "not said".to_string(), |n| mb(n).to_string()),
        mb(driver_buffers),
        card.map_or_else(|| "not said".to_string(), |c| mb(c).to_string()),
        mb(p.private.saturating_sub(p.private_working)),
        lists,
        EMPTY_LIST_BYTES as f64 / (1u64 << 20) as f64,
        mb(floor),
        mb(left),
        classes(&recorded),
        classes(&peaks),
        mb(copied),
        slot_held,
        mb(slot_bytes),
        list_held,
        mb(list_bytes),
        lengthless,
        mb(lengthless_bytes),
        grid >> 10,
    );
}

#[cfg(test)]
mod tests {
    use super::seconds;

    #[test]
    fn size_classes_follow_their_lines() {
        use super::size_class;
        assert_eq!([0, 63, 64, 255, 256, 511, 512, 2047, 2048, 8191, 8192, u64::MAX].map(size_class), [
            0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5
        ]);
    }

    /// The layout handed to mimalloc is the one it was built with: it says
    /// nothing otherwise.
    #[test]
    fn mimalloc_says_what_it_committed() {
        let held: Vec<u8> = vec![1; 8 << 20];
        let [committed, reserved] = super::our_heap().expect("mimalloc's statistics");
        assert!(committed >= held.len() as u64 && reserved >= committed, "{committed} {reserved}");
    }

    #[test]
    fn allocator_most_takes_64_calls_or_more() {
        use super::allocator_most_from as most;
        assert_eq!([None, Some(""), Some("0"), Some("1"), Some("63"), Some("x")].map(most), [None; 6]);
        assert_eq!(most(Some(" 2048 ")), Some(2048));
        assert_eq!(most(Some("64")), Some(64));
    }

    #[test]
    fn seconds_take_whole_numbers_in_range() {
        assert_eq!(seconds(None), None);
        assert_eq!(seconds(Some("0")), None);
        assert_eq!(seconds(Some("abc")), None);
        assert_eq!(seconds(Some(" 30 ")), Some(30_000));
        assert_eq!(seconds(Some("3600")), Some(3_600_000));
        assert_eq!(seconds(Some("3601")), None);
    }

    /// Where the driver charges system-memory buffers: made on this PC's
    /// card, 1 GiB each of write-back custom buffers (windows, host copies)
    /// and of upload buffers (scratch chunks), written through, with the
    /// process's private commit and DXGI's non-local use before and after.
    /// `cargo test -p victory-gpu --lib where_buffers_are_charged -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a D3D12 card; prints figures"]
    fn where_buffers_are_charged() {
        let Some(host) = crate::host::host() else {
            return;
        };
        let look = |what: &str| {
            let p = super::process_memory();
            let v = host.video_memory().unwrap_or_default();
            eprintln!(
                "{what}: private {} MB ({} MB in memory), shared commit {} MB, non-local use {} MB, local use {} MB",
                p.private >> 20,
                p.private_working >> 20,
                p.shared_commit >> 20,
                v[3] >> 20,
                v[1] >> 20
            );
        };
        look("start");
        let mut kept = Vec::new();
        for _ in 0..8 {
            let (b, at) = host.shared_buffer_now(128 << 20).expect("a write-back buffer");
            // SAFETY: a mapped buffer of that size.
            unsafe { std::ptr::write_bytes(at, 1, 128 << 20) };
            kept.push(b);
        }
        look("1 GiB of write-back custom buffers, written");
        for _ in 0..8 {
            let (b, at) = host.upload_buffer(128 << 20).expect("an upload buffer");
            // SAFETY: a mapped buffer of that size.
            unsafe { std::ptr::write_bytes(at, 1, 128 << 20) };
            kept.push(b);
        }
        look("and 1 GiB of upload buffers, written");
        let lists: Vec<_> = (0..256).map(|_| host.new_list().expect("a host list")).collect();
        look("and 256 host lists, empty");
        // A command allocator grown by 200,000 small copies, then reset:
        // where its command memory is charged, and whether a reset gives
        // any back.
        {
            use windows::Win32::Graphics::Direct3D12::*;
            // SAFETY: plain creation and recording on our own objects.
            unsafe {
                let allocator: ID3D12CommandAllocator =
                    host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("an allocator");
                let list: ID3D12GraphicsCommandList = host
                    .device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)
                    .expect("a list");
                let (a, _) = host.upload_buffer(1 << 16).expect("a buffer");
                let (b, _) = host.shared_buffer_now(1 << 16).expect("a buffer");
                for i in 0..200_000u64 {
                    list.CopyBufferRegion(&b, (i % 1024) * 16, &a, (i % 1024) * 16, 16);
                }
                list.Close().expect("closed");
                look("and one allocator holding 200,000 copies");
                allocator.Reset().expect("reset");
                list.Reset(&allocator, None).expect("reset");
                look("that allocator reset");
                list.Close().expect("closed");
            }
            look("that allocator gone");
        }
        drop(lists);
        drop(kept);
        look("all let go");
    }

    /// Whether the card's own memory is charged to the process's private
    /// commit: 1 GiB of default-heap buffers and 1 GiB of textures, made
    /// committed on this PC's card, with private, the private working set
    /// and DXGI's local use before and after.
    /// `cargo test -p victory-gpu --lib where_card_memory_is_charged -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a D3D12 card; prints figures"]
    fn where_card_memory_is_charged() {
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        let Some(host) = crate::host::host() else {
            return;
        };
        let look = |what: &str| {
            let p = super::process_memory();
            let v = host.video_memory().unwrap_or_default();
            let (commit, _, _) = super::system_memory();
            eprintln!(
                "{what}: private {} MB ({} MB in memory), the PC's commit {} MB, local use {} MB, non-local use {} MB",
                p.private >> 20,
                p.private_working >> 20,
                commit >> 20,
                v[1] >> 20,
                v[3] >> 20
            );
        };
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let made = |desc: &D3D12_RESOURCE_DESC| {
            let mut r: Option<ID3D12Resource> = None;
            // SAFETY: plain creation of a resource on our device.
            unsafe {
                host.device
                    .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, D3D12_RESOURCE_STATE_COMMON, None, &mut r)
                    .expect("a resource");
            }
            r.expect("a resource")
        };
        look("start");
        let buffer = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 128 << 20,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut kept: Vec<ID3D12Resource> = (0..8).map(|_| made(&buffer)).collect();
        look("1 GiB of default-heap buffers");
        // 4096 x 4096 x 4 bytes = 64 MiB each.
        let texture = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 4096,
            Height: 4096,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        kept.extend((0..16).map(|_| made(&texture)));
        look("and 1 GiB of textures");
        drop(kept);
        look("all let go");
    }
}
