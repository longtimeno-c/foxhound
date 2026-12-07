//! `VICTORY_FIRST_USE=<ms>`: what the first use of pipelines made long before
//! costs a frame, and the hard faults the process had in it (off by default;
//! `1` means 100 ms). A frame at least that long gets a line.
//!
//! In a session of 2026-12-03 one frame took 5.2 s while some 70 pipelines were
//! bound for the first time, most of them made minutes before, with 10 GB of
//! the process's memory out of RAM and the page file on a hard disk. Nothing
//! logged then tells pages read back in from work the driver leaves to the first
//! use. Here each pipeline's first `SetPipelineState`, first draw or dispatch,
//! and the whole of its first [`crate::draw::State::bind`] are timed, with the
//! processor time the thread had in them: time without it was spent waiting (a
//! page, a lock, a busy core); time with it was work.
//!
//! Hard faults are the process's (`SystemProcessInformation`), asked for on a
//! thread of its own every 20 ms: the count of a frame is that much off at its
//! ends.

use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU8, AtomicU64};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThread};

/// The frame time from which on a frame gets a line, in ms; `None`: off.
fn limit() -> Option<f32> {
    static LIMIT: OnceLock<Option<f32>> = OnceLock::new();
    *LIMIT.get_or_init(|| {
        let limit = parse(std::env::var("VICTORY_FIRST_USE").ok().as_deref())?;
        let spawned = std::thread::Builder::new().name("victory-faults".into()).spawn(watch_faults);
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no hard faults counted (VICTORY_FIRST_USE)");
        }
        Some(limit)
    })
}

fn parse(setting: Option<&str>) -> Option<f32> {
    match setting?.trim().parse::<f32>().ok()? {
        1.0 => Some(100.0),
        ms if ms > 0.0 => Some(ms),
        _ => None,
    }
}

/// What is timed of a pipeline's first use.
#[derive(Clone, Copy)]
pub(crate) enum Step {
    /// `SetPipelineState`.
    Set,
    /// The draw or dispatch call itself.
    Draw,
    /// All of `State::bind`, [`Step::Set`] with it: the tables, the shaders'
    /// views, the textures picked by index.
    Bind,
}

/// The steps a host pipeline has had, a bit each.
#[derive(Default)]
pub(crate) struct Used(AtomicU8);

/// A first use being timed, until it is dropped.
pub(crate) struct First<'a> {
    step: Step,
    name: &'a str,
    began: Instant,
    cycles: u64,
    stamp: u64,
}

/// Times this step if it is the first of its kind with the pipeline.
pub(crate) fn first<'a>(used: &Used, step: Step, name: &'a str) -> Option<First<'a>> {
    limit()?;
    let bit = 1 << step as u8;
    if used.0.load(Relaxed) & bit != 0 || used.0.fetch_or(bit, Relaxed) & bit != 0 {
        return None;
    }
    Some(First { step, name, began: Instant::now(), cycles: thread_cycles(), stamp: stamp() })
}

/// The first uses since the last frame.
#[derive(Default)]
struct Frame {
    /// By [`Step`]: how many, their microseconds, those on a processor.
    steps: [(u32, u64, u64); 3],
    /// The longest of any step.
    longest: (u64, &'static str, String),
}

static FRAME: Mutex<Option<Frame>> = Mutex::new(None);

impl Drop for First<'_> {
    fn drop(&mut self) {
        let us = self.began.elapsed().as_micros() as u64;
        // (Both counters run at the time-stamp counter's rate.)
        let all = stamp().saturating_sub(self.stamp).max(1);
        let ran = thread_cycles().saturating_sub(self.cycles).min(all);
        let on_core = (us as u128 * u128::from(ran) / u128::from(all)) as u64;
        let mut frame = FRAME.lock().unwrap_or_else(|e| e.into_inner());
        let frame = frame.get_or_insert_default();
        let step = &mut frame.steps[self.step as usize];
        *step = (step.0 + 1, step.1 + us, step.2 + on_core);
        if us > frame.longest.0 {
            let what = match self.step {
                Step::Set => "set",
                Step::Draw => "drawn with",
                Step::Bind => "bound",
            };
            frame.longest = (us, what, self.name.to_owned());
        }
    }
}

/// A frame that took `ms` was presented.
pub(crate) fn presented(ms: f32) {
    let Some(limit) = limit() else { return };
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let now = FAULTS.load(Acquire);
    let faults = now.saturating_sub(LAST.swap(now, Relaxed));
    let frame = FRAME.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    if ms < limit {
        return;
    }
    let [set, draw, bind] = frame.steps.map(|(n, us, ran)| (n, us as f64 / 1e3, ran as f64 / 1e3));
    let (longest, what, name) = frame.longest;
    tracing::info!(
        "first uses of pipelines in a frame of {ms:.0} ms (VICTORY_FIRST_USE), all threads: {} bound for the first time in {:.1} ms ({:.1} of them on a core), of it {:.1} ms ({:.1}) setting them; {} first draws in {:.1} ms ({:.1}); the longest {:.1} ms, {what}: {name}; hard faults of the process in the frame: {faults}",
        bind.0, bind.1, bind.2, set.1, set.2, draw.0, draw.1, draw.2,
        longest as f64 / 1e3,
    );
}

fn stamp() -> u64 {
    // SAFETY: every x86-64 processor has it.
    unsafe { std::arch::x86_64::_rdtsc() }
}

fn thread_cycles() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryThreadCycleTime(thread: *mut std::ffi::c_void, cycles: *mut u64) -> i32;
    }
    let mut cycles = 0;
    // SAFETY: this thread, and a place for the count.
    unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut cycles) };
    cycles
}

/// The process's hard faults since it began, as last asked for.
static FAULTS: AtomicU64 = AtomicU64::new(0);

fn watch_faults() {
    let mut buffer = vec![0u64; 1 << 17];
    loop {
        if let Some(faults) = hard_faults(&mut buffer) {
            FAULTS.store(faults, Release);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// This process's hard faults since it began, asked now (`crate::wsfloor`'s line).
pub(crate) fn process_hard_faults() -> Option<u64> {
    hard_faults(&mut vec![0u64; 1 << 17])
}

/// This process's hard faults since it began.
fn hard_faults(buffer: &mut Vec<u64>) -> Option<u64> {
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: u32, at: *mut std::ffi::c_void, len: u32, needed: *mut u32) -> i32;
    }
    const PROCESSES: u32 = 5;
    const TOO_SHORT: i32 = 0xc000_0004_u32 as i32;
    loop {
        let (len, mut needed) = (buffer.len() * 8, 0);
        // SAFETY: the buffer and its size.
        match unsafe { NtQuerySystemInformation(PROCESSES, buffer.as_mut_ptr().cast(), len as u32, &mut needed) } {
            0 => break,
            TOO_SHORT if buffer.len() < 1 << 22 => buffer.resize(buffer.len() * 2, 0),
            _ => return None,
        }
    }
    // SAFETY: the buffer's own bytes.
    let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), buffer.len() * 8) };
    // SAFETY: no preconditions.
    of_process(bytes, u64::from(unsafe { GetCurrentProcessId() }))
}

/// The hard faults of process `id` in the list `bytes` of
/// SYSTEM_PROCESS_INFORMATION records.
fn of_process(bytes: &[u8], id: u64) -> Option<u64> {
    // (The offsets of the 64-bit record.)
    const HARD_FAULTS: usize = 16;
    const ID: usize = 80;
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let mut at = 0;
    loop {
        if u64::from(word(at + ID)?) | u64::from(word(at + ID + 4)?) << 32 == id {
            return word(at + HARD_FAULTS).map(u64::from);
        }
        match word(at)? {
            0 => return None,
            next => at += next as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_means_a_hundred_milliseconds() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("no")), None);
        assert_eq!(parse(Some("1")), Some(100.0));
        assert_eq!(parse(Some("250")), Some(250.0));
    }

    #[test]
    fn the_processs_own_record_is_found() {
        let mut list = vec![0u8; 400];
        let mut put = |at: usize, value: u32| list[at..at + 4].copy_from_slice(&value.to_le_bytes());
        put(0, 200);
        put(16, 7);
        put(80, 41);
        put(216, 9);
        put(280, 42);
        assert_eq!(of_process(&list, 41), Some(7));
        assert_eq!(of_process(&list, 42), Some(9));
        assert_eq!(of_process(&list, 43), None);
        assert_eq!(of_process(&list[..100], 42), None);
        // The kernel's own list has this process.
        assert!(hard_faults(&mut vec![0; 16]).is_some());
    }

    #[test]
    fn a_thread_that_sleeps_has_no_core() {
        let (cycles, all) = (thread_cycles(), stamp());
        std::thread::sleep(std::time::Duration::from_millis(50));
        let (ran, all) = (thread_cycles() - cycles, stamp() - all);
        assert!(ran < all / 2, "{ran} of {all}");
    }
}
