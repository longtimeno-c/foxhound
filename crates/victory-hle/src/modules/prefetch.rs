//! `VICTORY_PREFETCH` (off by default): the parts of the title's files it
//! reads while it boots, read ahead into Windows' file cache by a thread of
//! our own, in large sequential reads, so that the title's own small reads
//! find them in memory even on the first boot after a restart.
//!
//! - `=auto` (or `=1`): the parts the previous boot read. Every boot records,
//!   for its first [`Settings::window`] seconds, which 1 MiB pieces of which
//!   files the title read ([`Learn`]), and writes them at the end of that time
//!   to `<cache>/prefetch/boot-<title id>.txt` for the next boot. Pieces of
//!   which the title read less than an eighth are left out, so a huge file
//!   read here and there is not read whole. The first boot has no list yet
//!   and only learns.
//! - `=<path>;<path>;...`: these files whole, in this order (a relative path
//!   is from the title's folder). Nothing is learned.
//!
//! The reads go through the cache and their bytes are thrown away: the title
//! sees the same bytes as without. They stop at `VICTORY_PREFETCH_MB` (1024),
//! at the end of the boot's window (`VICTORY_PREFETCH_S`, 60), and when less
//! than `VICTORY_PREFETCH_FREE_MB` (2048) of RAM is available; the handle
//! asks for low I/O priority and the thread runs below normal priority.
//!
//! The title's `ReadFile` reads gain only with `VICTORY_FILE_BUFFERED=1`: the
//! title opens its archives without the cache, and such an open even throws
//! the file's cached pages away when no cached handle is open (measured,
//! docs/splash.md "Reading ahead"). Without it the thread reads nothing and
//! only learns.
//!
//! Lines: the plan at the start, "prefetch: read ahead ..." when the reads
//! end, and at the end of the window the title's reads in it split by whether
//! the data had been read ahead before, with the microseconds each.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::read_stats::Named;

/// The pieces the title's reads are recorded in, and read ahead by.
const GRANULE: u64 = 1 << 20;
/// The largest read of the thread.
const CHUNK: u64 = 4 << 20;
/// Pieces recorded at most in one boot (16 GiB).
const MAX_LEARNED: usize = 16 << 10;
/// The first line of a list.
const HEADER: &str = "foxhound prefetch list 1";

/// What `VICTORY_PREFETCH` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    Auto,
    Paths(Vec<PathBuf>),
}

/// `VICTORY_PREFETCH`'s value as a mode: unset, empty and `0` are off.
pub(crate) fn parse_mode(value: Option<&str>) -> Mode {
    match value.map(str::trim) {
        None | Some("" | "0") => Mode::Off,
        Some(v) if v.eq_ignore_ascii_case("auto") || v == "1" => Mode::Auto,
        Some(v) => {
            let paths: Vec<PathBuf> = v
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .collect();
            if paths.is_empty() {
                Mode::Off
            } else {
                Mode::Paths(paths)
            }
        }
    }
}

fn mode() -> &'static Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    MODE.get_or_init(|| parse_mode(std::env::var("VICTORY_PREFETCH").ok().as_deref()))
}

/// Whether `VICTORY_PREFETCH` is set.
pub fn wanted() -> bool {
    *mode() != Mode::Off
}

/// The limits, from the environment.
#[derive(Clone, Copy, Debug)]
struct Settings {
    /// `VICTORY_PREFETCH_MB`: MiB read ahead at most.
    mb: u64,
    /// `VICTORY_PREFETCH_S`: the boot's window, from the start.
    window: Duration,
    /// `VICTORY_PREFETCH_FREE_MB`: RAM left available at least, in MiB.
    free_mb: u64,
}

impl Settings {
    fn from_env() -> Settings {
        let num = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default)
        };
        Settings {
            mb: num("VICTORY_PREFETCH_MB", 1024),
            window: Duration::from_secs(num("VICTORY_PREFETCH_S", 60).max(1)),
            free_mb: num("VICTORY_PREFETCH_FREE_MB", 2048),
        }
    }
}

/// Pieces `first..first + count` of the file at `path`, which was `size`
/// bytes long.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) path: Box<str>,
    pub(crate) size: u64,
    pub(crate) first: u64,
    pub(crate) count: u64,
}

/// The pieces a span of `len` bytes at `offset` touches.
fn granules(offset: u64, len: u64) -> std::ops::RangeInclusive<u64> {
    offset / GRANULE..=(offset + len.max(1) - 1) / GRANULE
}

/// The title's reads of one boot, by piece.
#[derive(Default)]
struct Learn {
    /// Files by first read: path and size.
    files: Vec<(Box<str>, u64)>,
    ids: HashMap<Box<str>, u32>,
    /// Bytes the title read of each piece.
    read: HashMap<(u32, u64), u64>,
}

impl Learn {
    fn add(&mut self, path: &str, size: u64, offset: u64, len: u64) {
        if len == 0 {
            return;
        }
        let id = match self.ids.get(path) {
            Some(&id) => id,
            None => {
                let id = self.files.len() as u32;
                self.files.push((path.into(), size));
                self.ids.insert(path.into(), id);
                id
            }
        };
        let end = offset + len;
        for g in granules(offset, len) {
            if self.read.len() >= MAX_LEARNED && !self.read.contains_key(&(id, g)) {
                continue;
            }
            let (a, b) = (offset.max(g * GRANULE), end.min((g + 1) * GRANULE));
            *self.read.entry((id, g)).or_default() += b - a;
        }
    }

    /// The pieces worth reading ahead, as runs: files in the order the title
    /// first read them, each file's pieces in order. A piece is kept when the
    /// title read at least an eighth of it (of the file's last piece, of
    /// what there is of it).
    fn runs(&self) -> Vec<Run> {
        let mut kept: Vec<(u32, u64)> = self
            .read
            .iter()
            .filter(|&(&(id, g), &bytes)| {
                let size = self.files[id as usize].1;
                let len = size.saturating_sub(g * GRANULE).clamp(1, GRANULE);
                bytes * 8 >= len
            })
            .map(|(&k, _)| k)
            .collect();
        kept.sort_unstable();
        let mut out: Vec<Run> = Vec::new();
        for (id, g) in kept {
            let (path, size) = &self.files[id as usize];
            match out.last_mut() {
                Some(run) if run.path == *path && run.first + run.count == g => run.count += 1,
                _ => out.push(Run {
                    path: path.clone(),
                    size: *size,
                    first: g,
                    count: 1,
                }),
            }
        }
        out
    }
}

/// `runs` as a list file.
fn list_text(runs: &[Run]) -> String {
    let mut text = format!("{HEADER}\n# size in bytes, first MiB, MiB, path\n");
    for r in runs {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            r.size, r.first, r.count, r.path
        ));
    }
    text
}

/// The runs of a list file; none when it is not one. Lines that do not read
/// are left out.
fn parse_list(text: &str) -> Vec<Run> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some(HEADER) {
        return Vec::new();
    }
    lines
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.splitn(4, '\t');
            let size = f.next()?.parse().ok()?;
            let first = f.next()?.parse().ok()?;
            let count: u64 = f.next()?.parse().ok()?;
            let path = f.next()?.trim();
            (count > 0 && !path.is_empty()).then(|| Run {
                path: path.into(),
                size,
                first,
                count,
            })
        })
        .collect()
}

/// `runs` cut to `mb` MiB in all, from the front.
fn cap(runs: Vec<Run>, mb: u64) -> Vec<Run> {
    let mut left = mb;
    let mut out = Vec::new();
    for mut r in runs {
        if left == 0 {
            break;
        }
        r.count = r.count.min(left);
        left -= r.count;
        out.push(r);
    }
    out
}

/// Where a title read's data was when it came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Read ahead before, all of it.
    Ahead,
    /// Planned, but not all read ahead yet.
    Pending,
    /// Not planned.
    Other,
}

/// The planned pieces by path, and those read ahead.
#[derive(Default)]
struct Pieces {
    planned: HashMap<Box<str>, HashSet<u64>>,
    done: HashMap<Box<str>, HashSet<u64>>,
}

impl Pieces {
    fn plan(runs: &[Run]) -> Pieces {
        let mut p = Pieces::default();
        for r in runs {
            p.planned
                .entry(r.path.clone())
                .or_default()
                .extend(r.first..r.first + r.count);
        }
        p
    }

    fn mark(&mut self, path: &str, range: std::ops::Range<u64>) {
        let done = match self.done.get_mut(path) {
            Some(d) => d,
            None => self.done.entry(path.into()).or_default(),
        };
        done.extend(range);
    }

    fn kind(&self, path: &str, offset: u64, len: u64) -> Kind {
        let Some(planned) = self.planned.get(path) else {
            return Kind::Other;
        };
        let done = self.done.get(path);
        let mut any = false;
        let mut all = true;
        for g in granules(offset, len) {
            any |= planned.contains(&g);
            all &= done.is_some_and(|d| d.contains(&g));
        }
        match (all, any) {
            (true, _) => Kind::Ahead,
            (false, true) => Kind::Pending,
            (false, false) => Kind::Other,
        }
    }
}

/// Everything shared with the title's reads during the window.
struct State {
    learn: Option<Learn>,
    pieces: Pieces,
    /// Reads and nanoseconds by [`Kind`].
    counts: [(u64, u64); 3],
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the title's reads are recorded now (the switch is on and the
/// boot's window is not over).
pub(crate) fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// A read of the title's of `len` bytes at `offset` of `file`, which took
/// `nanos`.
pub(crate) fn note(file: &Named, offset: u64, len: u64, nanos: u64) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    if let Some(learn) = &mut s.learn {
        learn.add(&file.path, file.size, offset, len);
    }
    let slot = &mut s.counts[s.pieces.kind(&file.path, offset, len) as usize];
    slot.0 += 1;
    slot.1 += nanos;
}

/// As [`note`], through the title's `handle`.
pub(crate) fn note_handle(handle: *mut std::ffi::c_void, offset: u64, len: u64, nanos: u64) {
    if let Some(named) = super::read_stats::name_of(handle) {
        note(&named, offset, len, nanos);
    }
}

/// Where a `ReadFile` through `handle` with `overlapped` reads: the offset in
/// the OVERLAPPED block, else the handle's file pointer (asked before the
/// read).
///
/// # Safety
/// `overlapped` is null or the title's OVERLAPPED block.
pub(crate) unsafe fn offset(
    handle: *mut std::ffi::c_void,
    overlapped: *const std::ffi::c_void,
) -> Option<u64> {
    if !overlapped.is_null() {
        // SAFETY: Offset and OffsetHigh follow the two pointer-sized words.
        let words = unsafe {
            overlapped
                .cast::<u8>()
                .add(2 * size_of::<usize>())
                .cast::<u32>()
        };
        // SAFETY: as above.
        let (low, high) = unsafe { (words.read_unaligned(), words.add(1).read_unaligned()) };
        return Some(u64::from(high) << 32 | u64::from(low));
    }
    let mut at = 0i64;
    // SAFETY: a handle the title holds; `at` is ours. Moving by 0 from the
    // current place only asks for it.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::SetFilePointerEx(
            handle,
            0,
            &mut at,
            windows_sys::Win32::Storage::FileSystem::FILE_CURRENT,
        )
    };
    (ok != 0).then_some(at.max(0) as u64)
}

/// RAM available now, in MiB.
fn available_mb() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: our block with its length.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return u64::MAX;
    }
    m.ullAvailPhys >> 20
}

/// How the reads ahead went.
#[derive(Debug, Default, PartialEq, Eq)]
struct Done {
    files: u64,
    bytes: u64,
    changed: u64,
    missing: u64,
    /// Why they stopped before the end of the plan, if they did.
    stopped: Option<&'static str>,
}

/// Reads `runs` ahead, through the cache, a chunk at a time; `marked` hears
/// of each chunk's pieces as it is done. Stops at `deadline` and when
/// `low_memory` says so (asked before each chunk). A file whose size is not
/// the run's is left alone.
fn read_ahead(
    runs: &[Run],
    deadline: Instant,
    mut low_memory: impl FnMut() -> bool,
    mut marked: impl FnMut(&str, std::ops::Range<u64>),
) -> Done {
    use std::os::windows::fs::{FileExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_SEQUENTIAL_SCAN, FILE_IO_PRIORITY_HINT_INFO, FileIoPriorityHintInfo,
        IoPriorityHintLow, SetFileInformationByHandle,
    };
    let mut done = Done::default();
    let mut buffer = vec![0u8; CHUNK as usize];
    let mut open: Option<(Box<str>, Option<std::fs::File>)> = None;
    for run in runs {
        if open.as_ref().is_none_or(|(p, _)| *p != run.path) {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
                .open(&*run.path)
                .ok();
            let file = match file {
                None => {
                    done.missing += 1;
                    None
                }
                Some(f) if f.metadata().map(|m| m.len()).ok() != Some(run.size) => {
                    done.changed += 1;
                    None
                }
                Some(f) => {
                    let hint = FILE_IO_PRIORITY_HINT_INFO {
                        PriorityHint: IoPriorityHintLow,
                    };
                    // SAFETY: our handle and block. A refusal leaves normal priority.
                    unsafe {
                        SetFileInformationByHandle(
                            f.as_raw_handle(),
                            FileIoPriorityHintInfo,
                            std::ptr::from_ref(&hint).cast(),
                            size_of::<FILE_IO_PRIORITY_HINT_INFO>() as u32,
                        )
                    };
                    done.files += 1;
                    Some(f)
                }
            };
            open = Some((run.path.clone(), file));
        }
        let Some((_, Some(file))) = &open else {
            continue;
        };
        let end = ((run.first + run.count) * GRANULE).min(run.size);
        let mut at = run.first * GRANULE;
        while at < end {
            if Instant::now() >= deadline {
                done.stopped = Some("the boot's window ended");
                return done;
            }
            if low_memory() {
                done.stopped = Some("RAM ran low");
                return done;
            }
            let want = (end - at).min(CHUNK) as usize;
            let n = match file.seek_read(&mut buffer[..want], at) {
                Ok(0) | Err(_) => break,
                Ok(n) => n as u64,
            };
            done.bytes += n;
            marked(&run.path, at / GRANULE..(at + n).div_ceil(GRANULE));
            at += n;
        }
    }
    done
}

/// The plan for `mode`: the list's runs, or the named files whole.
fn plan(mode: &Mode, list: &Path, title_dir: &Path) -> Vec<Run> {
    match mode {
        Mode::Off => Vec::new(),
        Mode::Auto => std::fs::read_to_string(list)
            .map(|t| parse_list(&t))
            .unwrap_or_default(),
        Mode::Paths(paths) => paths
            .iter()
            .filter_map(|p| {
                let path = if p.is_absolute() {
                    p.clone()
                } else {
                    title_dir.join(p)
                };
                let size = std::fs::metadata(&path).ok()?.len();
                Some(Run {
                    path: path.to_string_lossy().into(),
                    size,
                    first: 0,
                    count: size.div_ceil(GRANULE),
                })
            })
            .collect(),
    }
}

/// A count's reads and microseconds each.
fn per_read((reads, nanos): (u64, u64)) -> String {
    format!(
        "{reads} reads, {:.0} us each",
        nanos as f64 / reads.max(1) as f64 / 1e3
    )
}

/// Starts reading ahead (`VICTORY_PREFETCH`), before the title runs. `dir`
/// holds the learned lists; `title_dir` is the title's folder.
pub fn start(dir: PathBuf, title_dir: &Path, title_id: u32) {
    let mode = mode().clone();
    if mode == Mode::Off {
        return;
    }
    let settings = Settings::from_env();
    let list = dir.join(format!("boot-{title_id:08X}.txt"));
    let runs = cap(plan(&mode, &list, title_dir), settings.mb);
    let planned: u64 = runs.iter().map(|r| r.count).sum();
    let files: HashSet<&str> = runs.iter().map(|r| &*r.path).collect();
    let learning = mode == Mode::Auto;
    let buffered = std::env::var_os("VICTORY_FILE_BUFFERED").is_some_and(|v| v == "1");
    tracing::info!(
        "prefetch: {} runs of {} files, {planned} MB planned ({}); the title's reads of the first {} s {}",
        runs.len(),
        files.len(),
        match &mode {
            Mode::Auto if runs.is_empty() => format!("no list yet at {}", list.display()),
            Mode::Auto => format!("learned by the last boot, {}", list.display()),
            _ => "the files named".to_string(),
        },
        settings.window.as_secs(),
        if learning {
            "counted and learned for the next boot"
        } else {
            "counted"
        },
    );
    *state() = Some(State {
        learn: learning.then(Learn::default),
        pieces: Pieces::plan(&runs),
        counts: [(0, 0); 3],
    });
    ACTIVE.store(true, Relaxed);
    let began = Instant::now();
    let deadline = began + settings.window;
    let spawned = std::thread::Builder::new().name("prefetch".into()).spawn(move || {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        // SAFETY: this thread's pseudo handle.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
        if runs.is_empty() {
            // Nothing planned: only counted and learned.
        } else if !buffered {
            tracing::info!("prefetch: nothing read ahead: without VICTORY_FILE_BUFFERED=1 the title reads its files past the cache");
        } else if available_mb() < settings.free_mb + planned {
            tracing::info!(
                available_mb = available_mb(),
                planned,
                free_mb = settings.free_mb,
                "prefetch: nothing read ahead: too little RAM available"
            );
        } else {
            let done = read_ahead(
                &runs,
                deadline,
                || available_mb() < settings.free_mb,
                |path, range| {
                    if let Some(s) = state().as_mut() {
                        s.pieces.mark(path, range);
                    }
                },
            );
            let secs = began.elapsed().as_secs_f64();
            tracing::info!(
                "prefetch: read ahead {} files, {:.0} MB in {:.0} ms ({:.0} MB/s){}; {} files changed size, {} missing (left alone)",
                done.files,
                done.bytes as f64 / 1e6,
                secs * 1e3,
                done.bytes as f64 / 1e6 / secs.max(1e-3),
                done.stopped.map(|why| format!(", stopped: {why}")).unwrap_or_default(),
                done.changed,
                done.missing,
            );
        }
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        ACTIVE.store(false, Relaxed);
        let Some(s) = state().take() else { return };
        let [ahead, pending, other] = s.counts;
        tracing::info!(
            "prefetch: the title's reads in the first {} s: {} of data read ahead before; {} of planned data not read ahead yet; {} elsewhere",
            settings.window.as_secs(),
            per_read(ahead),
            per_read(pending),
            per_read(other),
        );
        let Some(learn) = s.learn else { return };
        let runs = learn.runs();
        if runs.is_empty() {
            return;
        }
        let mb: u64 = runs.iter().map(|r| r.count).sum();
        let tmp = list.with_extension("tmp");
        let wrote = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&tmp, list_text(&runs)))
            .and_then(|()| std::fs::rename(&tmp, &list));
        match wrote {
            Ok(()) => tracing::info!(
                "prefetch: learned {} runs, {mb} MB of {} files for the next boot ({})",
                runs.len(),
                learn.files.len(),
                list.display()
            ),
            Err(e) => tracing::warn!(error = %e, path = %list.display(), "prefetch: the learned list could not be written"),
        }
    });
    if spawned.is_err() {
        ACTIVE.store(false, Relaxed);
        *state() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = GRANULE;

    #[test]
    fn modes() {
        assert_eq!(parse_mode(None), Mode::Off);
        assert_eq!(parse_mode(Some("")), Mode::Off);
        assert_eq!(parse_mode(Some("0")), Mode::Off);
        assert_eq!(parse_mode(Some("auto")), Mode::Auto);
        assert_eq!(parse_mode(Some("AUTO")), Mode::Auto);
        assert_eq!(parse_mode(Some("1")), Mode::Auto);
        assert_eq!(
            parse_mode(Some(r"a.bin; E:\b.bin ;")),
            Mode::Paths(vec![PathBuf::from("a.bin"), PathBuf::from(r"E:\b.bin")])
        );
        assert_eq!(parse_mode(Some(" ; ")), Mode::Off);
    }

    #[test]
    fn learned_pieces_are_dense_ones_by_file_in_first_read_order() {
        let mut l = Learn::default();
        // b first: its pieces 0-2 read whole, piece 5 a little (left out).
        l.add("b", 10 * MB, 0, 3 * MB);
        l.add("b", 10 * MB, 5 * MB + 100, 4096);
        // a: pieces 4 and 2 read an eighth each, out of order; piece 3 not.
        l.add("a", 8 * MB, 4 * MB, MB / 8);
        l.add("a", 8 * MB, 2 * MB + 7, MB / 8);
        // A read across a boundary counts on both sides.
        l.add("a", 8 * MB, 6 * MB - MB / 16, MB / 8);
        // c: 100 KB of a 300 KB file is its last piece's third.
        l.add("c", 300_000, 0, 100_000);
        let runs = l.runs();
        let r = |path: &str, size, first, count| Run {
            path: path.into(),
            size,
            first,
            count,
        };
        assert_eq!(
            runs,
            vec![
                r("b", 10 * MB, 0, 3),
                r("a", 8 * MB, 2, 1),
                r("a", 8 * MB, 4, 1),
                r("c", 300_000, 0, 1)
            ],
        );
        // Pieces 5 and 6 of a got a sixteenth each: left out above, kept with more.
        l.add("a", 8 * MB, 5 * MB, MB / 16);
        l.add("a", 8 * MB, 6 * MB, MB / 16);
        assert_eq!(l.runs()[1..3], [r("a", 8 * MB, 2, 1), r("a", 8 * MB, 4, 3)]);
    }

    #[test]
    fn lists_read_back_and_refuse_what_is_not_one() {
        let runs = vec![
            Run {
                path: r"E:\Game\x.bin".into(),
                size: 123,
                first: 0,
                count: 1,
            },
            Run {
                path: r"E:\Game\with space\y.bin".into(),
                size: 9 * MB,
                first: 3,
                count: 6,
            },
        ];
        let text = list_text(&runs);
        assert_eq!(parse_list(&text), runs);
        assert!(parse_list(&text.replacen("list 1", "list 2", 1)).is_empty());
        assert!(parse_list("").is_empty());
        let junk = format!("{text}not a line\n1\t2\n5\t0\t0\tzero.bin\n");
        assert_eq!(parse_list(&junk), runs);
    }

    #[test]
    fn the_cap_cuts_from_the_back() {
        let r = |first, count| Run {
            path: "p".into(),
            size: 100 * MB,
            first,
            count,
        };
        assert_eq!(
            cap(vec![r(0, 5), r(10, 5), r(20, 5)], 7),
            vec![r(0, 5), r(10, 2)]
        );
        assert_eq!(cap(vec![r(0, 5)], 0), vec![]);
        assert_eq!(cap(vec![r(0, 5)], 1024), vec![r(0, 5)]);
    }

    #[test]
    fn reads_are_told_apart_by_what_was_read_ahead() {
        let mut p = Pieces::plan(&[Run {
            path: "a".into(),
            size: 10 * MB,
            first: 2,
            count: 3,
        }]);
        assert_eq!(p.kind("a", 2 * MB, 10), Kind::Pending);
        assert_eq!(p.kind("a", 0, 10), Kind::Other);
        assert_eq!(p.kind("b", 2 * MB, 10), Kind::Other);
        p.mark("a", 2..3);
        assert_eq!(p.kind("a", 2 * MB, 10), Kind::Ahead);
        // Across into a piece not done yet.
        assert_eq!(p.kind("a", 3 * MB - 5, 10), Kind::Pending);
        p.mark("a", 3..5);
        assert_eq!(p.kind("a", 3 * MB - 5, 10), Kind::Ahead);
    }

    #[test]
    fn reading_ahead_reads_the_runs_and_leaves_changed_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bin");
        let b = dir.path().join("b.bin");
        std::fs::write(&a, vec![1u8; (9 * MB + 5) as usize]).unwrap();
        std::fs::write(&b, vec![2u8; 1000]).unwrap();
        let s = |p: &Path| -> Box<str> { p.to_string_lossy().into() };
        let runs = vec![
            Run {
                path: s(&a),
                size: 9 * MB + 5,
                first: 1,
                count: 2,
            },
            Run {
                path: s(&a),
                size: 9 * MB + 5,
                first: 8,
                count: 4,
            },
            Run {
                path: s(&b),
                size: 999,
                first: 0,
                count: 1,
            },
            Run {
                path: s(&dir.path().join("none.bin")),
                size: 1,
                first: 0,
                count: 1,
            },
        ];
        let before = std::fs::read(&a).unwrap();
        let mut marked = Vec::new();
        let far = Instant::now() + Duration::from_secs(600);
        let done = read_ahead(&runs, far, || false, |p, r| marked.push((p.to_string(), r)));
        assert_eq!(
            done,
            Done {
                files: 1,
                bytes: 2 * MB + MB + 5,
                changed: 1,
                missing: 1,
                stopped: None
            }
        );
        let a_text = s(&a).to_string();
        assert_eq!(marked, vec![(a_text.clone(), 1..3), (a_text, 8..10)]);
        // The bytes are the same.
        assert_eq!(std::fs::read(&a).unwrap(), before);
        // Low memory and the deadline stop it before any read.
        let low = read_ahead(&runs, far, || true, |_, _| {});
        assert_eq!((low.bytes, low.stopped), (0, Some("RAM ran low")));
        let late = read_ahead(&runs, Instant::now(), || false, |_, _| {});
        assert_eq!(
            (late.bytes, late.stopped),
            (0, Some("the boot's window ended"))
        );
    }

    #[test]
    fn explicit_paths_are_planned_whole_and_relative_ones_from_the_title() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("x.bin"), vec![0u8; (2 * MB + 1) as usize]).unwrap();
        let mode = Mode::Paths(vec![PathBuf::from("x.bin"), PathBuf::from("gone.bin")]);
        let runs = plan(&mode, Path::new("unused"), dir.path());
        assert_eq!(runs.len(), 1);
        assert_eq!(
            (runs[0].first, runs[0].count, runs[0].size),
            (0, 3, 2 * MB + 1)
        );
    }

    #[test]
    fn offsets_come_from_the_overlapped_block_or_the_file_pointer() {
        use std::io::{Seek, SeekFrom};
        use std::os::windows::io::AsRawHandle;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("o.bin");
        std::fs::write(&path, vec![0u8; 100]).unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        f.seek(SeekFrom::Start(42)).unwrap();
        // SAFETY: our handle, no block.
        assert_eq!(
            unsafe { offset(f.as_raw_handle(), std::ptr::null()) },
            Some(42)
        );
        let block: [u32; 8] = [0, 0, 0, 0, 7, 1, 0, 0];
        // SAFETY: a block laid out as OVERLAPPED on x64.
        assert_eq!(
            unsafe { offset(f.as_raw_handle(), block.as_ptr().cast()) },
            Some((1 << 32) | 7)
        );
    }
}
