//! `VICTORY_WS_FLOOR_MB=<n>`: a floor under the process's working set, so that Windows takes
//! pages from other programs and its caches before ours (docs/memory-commit.md "Fifth round").
//!
//! In play on a 32 GB PC the process held 14.7-21.4 GB in RAM, with RAM free at 0.4-2 GB:
//! Windows' working-set manager trims the biggest working set first, ours, and of the some
//! 19-20 GB of our private memory that lives in RAM (the rest is the card's), 5-11 GB was out
//! of the working set. A trimmed page goes to the standby list (or into memory compression)
//! and costs a fault when it is touched again; the window refreshes found 50-80 % of the title
//! memory they read out of the working set, though that share also counts views that were
//! never ours to fault (`crate::winrefresh` now tells them apart). Hard faults were near 0 a
//! frame in one session and came in bursts of up to 1,241 a frame in the other, when RAM was
//! shortest.
//!
//! The floor is the process's minimum working set (`SetProcessWorkingSetSizeEx`), raised to
//! `n` MB once when the layer starts, as a soft limit (`QUOTA_LIMITS_HARDWS_MIN_DISABLE`):
//! Windows trims a working set above its minimum first, and below it only when memory is
//! critically short. Nothing is locked, nothing is read in ahead, and no page changes: what
//! changes is whose pages Windows takes first. The minimum is charged against the memory
//! Windows can keep resident for everyone ("resident available"), so it is capped at the PC's
//! RAM less 6 GiB; if Windows refuses it, it is asked again 1 GiB lower, down to 1 GiB, and the
//! refusal is logged. It ends with the process.
//!
//! Risks: other programs (a browser, the launcher, the shell) lose RAM before we do, and are
//! slower when they are next used; the system's file cache shrinks first, which the title's
//! buffered file reads (`VICTORY_FILE_BUFFERED`) may feel. `VICTORY_WINDOW_LOCK_MB` raises the
//! minimum by its own budget; the floor never lowers a minimum already higher.
//!
//! Every 10 s, with the switch or `VICTORY_RAM_LINE=1`, a line: the floor, the working set and
//! its minimum, and the process's page faults a frame, hard and all (most are soft: a trimmed
//! page faulted back, a page touched for the first time). With the floor on, the faults a
//! frame should fall; RAM free and the other programs' memory pay for it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// `QUOTA_LIMITS_HARDWS_MIN_DISABLE`: the minimum is a soft limit.
const MIN_SOFT: u32 = 0x2;
/// `QUOTA_LIMITS_HARDWS_MAX_DISABLE`: the maximum is a soft limit.
const MAX_SOFT: u32 = 0x8;

/// What is left to the rest of the PC under the floor.
const LEAVE: u64 = 6 << 30;

/// The smallest floor asked for, and the step down after a refusal.
const STEP: u64 = 1 << 30;

/// Frames drawn since the last line (`crate::card_small::frames`).
static FRAMES: AtomicU64 = AtomicU64::new(0);

/// The floor set (bytes; 0: none), and how often Windows refused one.
static SET: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// `VICTORY_WS_FLOOR_MB` in bytes; `None` (off) when unset, not a number or under 1024.
fn asked() -> Option<u64> {
    static FLOOR: OnceLock<Option<u64>> = OnceLock::new();
    *FLOOR.get_or_init(|| parse(std::env::var("VICTORY_WS_FLOOR_MB").ok().as_deref()))
}

fn parse(value: Option<&str>) -> Option<u64> {
    let mb = value?.trim().parse::<u64>().ok()?;
    (mb >= STEP >> 20).then_some(mb.min(1 << 20) << 20)
}

/// The floor to ask for first: what was asked, at most the PC's RAM less [`LEAVE`], in whole
/// steps; `None` if that is under one step.
fn first_floor(asked: u64, ram: u64) -> Option<u64> {
    let floor = asked.min(ram.saturating_sub(LEAVE)) / STEP * STEP;
    (floor >= STEP).then_some(floor)
}

/// `n` frames were drawn.
pub(crate) fn frames(n: u64) {
    FRAMES.fetch_add(n, Relaxed);
}

/// Sets the floor if asked for, and starts the line's thread if the floor or
/// `VICTORY_RAM_LINE` is on; once. Called with the host memory line's start.
pub(crate) fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        if let Some(asked) = asked() {
            raise(asked);
        }
        if asked().is_none() && !crate::lean::ram_line_on() {
            return;
        }
        let spawned = std::thread::Builder::new().name("victory-ws-floor".into()).spawn(|| {
            let mut before = Faults::now();
            FRAMES.swap(0, Relaxed);
            loop {
                std::thread::sleep(std::time::Duration::from_secs(10));
                let now = Faults::now();
                let frames = FRAMES.swap(0, Relaxed);
                if frames > 0 {
                    tracing::info!("{}", line(&before, &now, frames));
                }
                before = now;
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no thread for the working-set line");
        }
    });
}

/// The process's minimum and maximum working set and its flags.
fn limits() -> Option<(usize, usize, u32)> {
    use windows_sys::Win32::System::Memory::GetProcessWorkingSetSizeEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let (mut min, mut max, mut flags) = (0usize, 0usize, 0u32);
    // SAFETY: our own process; plain out values.
    (unsafe { GetProcessWorkingSetSizeEx(GetCurrentProcess(), &mut min, &mut max, &mut flags) } != 0)
        .then_some((min, max, flags))
}

/// The PC's RAM and what of it is free, in bytes.
fn ram() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPhys, m.ullAvailPhys)
}

/// Raises the process's minimum working set to the floor asked for, as a soft limit: lower by
/// a step after each refusal.
fn raise(asked: u64) {
    use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let (ram, _) = ram();
    let Some(mut floor) = first_floor(asked, ram) else {
        tracing::warn!(asked_mb = asked >> 20, ram_mb = ram >> 20, "no working-set floor: the PC has too little RAM for one (VICTORY_WS_FLOOR_MB)");
        return;
    };
    let Some((min, max, _)) = limits() else {
        let error = std::io::Error::last_os_error();
        tracing::warn!(%error, "no working-set floor: the process's limits could not be read (VICTORY_WS_FLOOR_MB)");
        return;
    };
    if min as u64 >= floor {
        SET[0].store(min as u64, Relaxed);
        tracing::info!(min_mb = min >> 20, "the process's minimum working set is at the floor already (VICTORY_WS_FLOOR_MB)");
        return;
    }
    let mut refused = None;
    loop {
        let max = max.max(floor as usize + (64 << 20));
        // SAFETY: our own process; sizes only.
        if unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), floor as usize, max, MIN_SOFT | MAX_SOFT) } != 0 {
            SET[0].store(floor, Relaxed);
            tracing::info!(
                floor_mb = floor >> 20,
                asked_mb = asked >> 20,
                refused = SET[1].load(Relaxed),
                error = refused.map(|e: std::io::Error| e.to_string()),
                "the process's working set has a floor: Windows trims other memory first (VICTORY_WS_FLOOR_MB, soft)"
            );
            return;
        }
        SET[1].fetch_add(1, Relaxed);
        refused = Some(std::io::Error::last_os_error());
        if floor < 2 * STEP {
            break;
        }
        floor -= STEP;
    }
    tracing::warn!(
        asked_mb = asked >> 20,
        error = refused.map(|e| e.to_string()),
        "no working-set floor: Windows refused every size down to 1 GiB (VICTORY_WS_FLOOR_MB)"
    );
}

/// The process's page faults and working set as asked at one moment.
#[derive(Clone, Copy, Default)]
struct Faults {
    /// All page faults since the process began (soft and hard; 32 bits, wraps).
    all: u32,
    /// Hard faults since the process began (`SystemProcessInformation`), if had.
    hard: Option<u64>,
    /// Working set and its private part, bytes.
    working: u64,
    private_working: u64,
}

impl Faults {
    fn now() -> Self {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
            ..Default::default()
        };
        // SAFETY: our own process and a sized structure (its own size in `cb`).
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) };
        Self {
            all: c.PageFaultCount,
            hard: crate::firstuse::process_hard_faults(),
            working: c.WorkingSetSize as u64,
            private_working: c.PrivateWorkingSetSize as u64,
        }
    }
}

/// The line for the log, from two readings `frames` frames apart.
fn line(before: &Faults, now: &Faults, frames: u64) -> String {
    let (min, _, flags) = limits().unwrap_or_default();
    let (_, free) = ram();
    format_line(before, now, frames, [asked().unwrap_or(0), SET[0].load(Relaxed), SET[1].load(Relaxed)], min as u64, flags, free)
}

fn format_line(before: &Faults, now: &Faults, frames: u64, floor: [u64; 3], min: u64, flags: u32, free: u64) -> String {
    let f = frames.max(1) as f64;
    let all = now.all.wrapping_sub(before.all) as f64 / f;
    let hard = match (before.hard, now.hard) {
        (Some(a), Some(b)) => format!("{:.1}", b.saturating_sub(a) as f64 / f),
        _ => "?".to_owned(),
    };
    let mb = |v: u64| v >> 20;
    let [asked, set, refused] = floor;
    format!(
        "working set (VICTORY_WS_FLOOR_MB={}): floor {} MB ({} refused), the process's minimum {} MB ({}); working set \
         {} MB, {} MB of it private; page faults of the process a frame: {all:.0}, {hard} of them hard; RAM free {} MB",
        if asked == 0 { "unset".to_owned() } else { mb(asked).to_string() },
        mb(set),
        refused,
        mb(min),
        if flags & 0x1 != 0 { "hard" } else { "soft" },
        mb(now.working),
        mb(now.private_working),
        mb(free),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floor_is_read_in_mb_from_a_gib_on() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some("x")), None);
        assert_eq!(parse(Some("512")), None);
        assert_eq!(parse(Some(" 16384 ")), Some(16 << 30));
    }

    #[test]
    fn the_floor_leaves_the_rest_of_the_pc_six_gib() {
        let gib = 1u64 << 30;
        assert_eq!(first_floor(16 * gib, 32 * gib), Some(16 * gib));
        assert_eq!(first_floor(30 * gib, 32 * gib), Some(26 * gib));
        // Whole steps.
        assert_eq!(first_floor(16 * gib + 5, 32 * gib), Some(16 * gib));
        assert_eq!(first_floor(16 * gib, 6 * gib), None);
    }

    #[test]
    fn the_line_reads_per_frame() {
        let before = Faults { all: u32::MAX - 99, hard: Some(10), ..Faults::default() };
        let now = Faults { all: 900, hard: Some(30), working: 20 << 30, private_working: 14 << 30 };
        let line = format_line(&before, &now, 10, [16 << 30, 15 << 30, 1], 15 << 30, MIN_SOFT, 2 << 30);
        assert!(line.contains("VICTORY_WS_FLOOR_MB=16384): floor 15360 MB (1 refused)"), "{line}");
        assert!(line.contains("minimum 15360 MB (soft)"), "{line}");
        assert!(line.contains("working set 20480 MB, 14336 MB of it private"), "{line}");
        // 1,000 faults over the wrap in 10 frames; 20 hard.
        assert!(line.contains("a frame: 100, 2.0 of them hard"), "{line}");
        let line = format_line(&before, &Faults { hard: None, ..now }, 10, [0, 0, 0], 0, 0, 0);
        assert!(line.contains("VICTORY_WS_FLOOR_MB=unset"), "{line}");
        assert!(line.contains("100, ? of them hard"), "{line}");
    }

    /// A soft floor can be set on this PC without a privilege beyond a user's, and is read back.
    /// The process's limits and flags as they were are put back at the end, whether the test
    /// passed or not: the other tests in this binary share the process.
    #[test]
    fn a_soft_floor_is_set_and_read_back() {
        use windows_sys::Win32::System::Memory::SetProcessWorkingSetSizeEx;
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        struct Restore(usize, usize, u32);
        impl Drop for Restore {
            fn drop(&mut self) {
                // SAFETY: our own process; the sizes and flags it had.
                unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), self.0, self.1, self.2) };
            }
        }
        let (min, max, flags) = limits().expect("limits");
        let _restore = Restore(min, max, flags);
        let floor = min + STEP as usize;
        // SAFETY: our own process; sizes only.
        let set = unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), floor, max.max(floor + (64 << 20)), MIN_SOFT | MAX_SOFT) } != 0;
        assert!(set, "{}", std::io::Error::last_os_error());
        let (now, _, flags) = limits().expect("limits");
        assert!(now >= floor, "{now} under {floor}");
        assert_eq!(flags & 0x1, 0, "soft");
    }
}
