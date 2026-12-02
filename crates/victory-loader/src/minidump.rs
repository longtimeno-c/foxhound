//! Our own minidumps, with every thread's stack, for crashes and hangs.
//! After ReVIctory 2260c1d (zeex64), cut down, and written by a second
//! process: `MiniDumpWriteDump` called on its own process suspends the
//! other threads and can wait forever for a lock one of them holds (seen in
//! this crate's tests, one run in four). So the process starts its own
//! program again with [`WRITER_ARG`] ([`writer_main`]), which writes the dump
//! of the first and ends; the first waits for it. dbghelp is loaded from
//! System32 by name there, not imported.
//!
//! `VICTORY_DUMP` (off when unset or `0`): `1` writes a `crash` dump from
//! the unhandled-exception report and a `hang` dump when no frame begins for
//! `VICTORY_HANG_DUMP` seconds (20 unset, 0 off; once per stall, at most
//! [`MAX_HANG_DUMPS`]), before the title's own watchdog (30 s) crashes on
//! purpose. A dump holds threads, stacks, handles, the images' data sections
//! (the title's globals) and the memory the stacks point at, typically some
//! hundred MB. `full` adds all committed memory (about 27 GB here).
//!
//! `VICTORY_DUMP_DIR` names the folder (the launcher: its logs folder's
//! `dumps`); else the runtime's, beside `crashes.log`. The newest
//! [`KEEP`] dumps there are kept. Dumps hold the title's data: game data,
//! never for the repository or a public issue.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS;

/// Hang dumps written per process at most.
pub(crate) const MAX_HANG_DUMPS: u32 = 3;

/// Dumps kept in the folder (older ones are removed before a new one).
pub(crate) const KEEP: usize = 5;

/// The first argument that makes the program the dump writer
/// ([`writer_main`]): then pid, thread id, exception pointers (hex, 0: none),
/// MINIDUMP_TYPE, file.
pub const WRITER_ARG: &str = "--victory-write-minidump";

/// The folder dumps go to and the program that writes them; none are
/// written until set.
static DIR: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();

/// What a dump holds (`VICTORY_DUMP`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Off,
    Normal,
    Full,
}

pub(crate) fn kind_from(value: Option<&str>) -> Kind {
    match value.map(str::trim) {
        None | Some("" | "0" | "off") => Kind::Off,
        Some("full") => Kind::Full,
        _ => Kind::Normal,
    }
}

fn kind() -> Kind {
    static KIND: OnceLock<Kind> = OnceLock::new();
    *KIND.get_or_init(|| kind_from(std::env::var("VICTORY_DUMP").ok().as_deref()))
}

/// MINIDUMP_TYPE bits: data sections, handles, memory the stacks point
/// at, process and thread data, unloaded modules, the memory map, thread
/// times; `full` adds all memory.
pub(crate) fn dump_type(kind: Kind) -> u32 {
    let normal = 0x1 | 0x4 | 0x20 | 0x40 | 0x100 | 0x800 | 0x1000;
    match kind {
        Kind::Full => normal | 0x2,
        _ => normal,
    }
}

/// Writes dumps into `VICTORY_DUMP_DIR`, else into `otherwise`, when
/// `VICTORY_DUMP` is on (the folder is made with the first dump). The
/// writer is this program, which must hand [`WRITER_ARG`] to
/// [`writer_main`] before anything else.
pub fn write_dumps_to(otherwise: PathBuf) {
    // Read the switch now, not first inside an exception filter.
    if kind() == Kind::Off {
        return;
    }
    let dir = std::env::var_os("VICTORY_DUMP_DIR").filter(|d| !d.is_empty()).map_or(otherwise, PathBuf::from);
    let Ok(writer) = std::env::current_exe() else {
        tracing::warn!("minidumps asked for (VICTORY_DUMP), but this program's path is not known");
        return;
    };
    tracing::info!(dir = %dir.display(), "minidumps on (VICTORY_DUMP)");
    let _ = DIR.set((dir, writer));
}

/// `victory-<unix time>-<pid>-<reason>.dmp`.
pub(crate) fn file_name(reason: &str, unix: u64, pid: u32) -> String {
    format!("victory-{unix}-{pid}-{reason}.dmp")
}

/// Removes all but the newest `keep - 1` dumps in `dir`, to make room for
/// one more.
fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut dumps: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".dmp"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    dumps.sort();
    let extra = (dumps.len() + 1).saturating_sub(keep);
    for (_, path) in dumps.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

/// Has the writer write a dump of this process into the folder set by
/// [`write_dumps_to`], waits for it, and returns the dump's path; `None`
/// when dumps are off or it failed.
///
/// # Safety
/// `exception` is null, or the pointers of an exception being dispatched on
/// this thread (they stay valid while the writer reads them).
pub(crate) unsafe fn write(reason: &str, exception: *const EXCEPTION_POINTERS) -> Option<PathBuf> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    let kind = kind();
    if kind == Kind::Off {
        return None;
    }
    let (dir, writer) = DIR.get()?;
    std::fs::create_dir_all(dir).ok()?;
    prune(dir, KEEP);
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    // SAFETY: plain queries.
    let (pid, tid) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    let path = dir.join(file_name(reason, unix, pid));
    let status = std::process::Command::new(writer)
        .arg(WRITER_ARG)
        .args([pid.to_string(), tid.to_string(), format!("{:x}", exception as usize), dump_type(kind).to_string()])
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    (status.success() && path.exists()).then_some(path)
}

/// The dump writer's `main`: `args` are those after [`WRITER_ARG`]. Returns
/// the exit code (0: written).
pub fn writer_main(args: &[String]) -> i32 {
    let parsed = (|| {
        let [pid, tid, exception, kind, path] = args else { return None };
        Some((
            pid.parse().ok()?,
            tid.parse().ok()?,
            usize::from_str_radix(exception, 16).ok()?,
            kind.parse().ok()?,
            PathBuf::from(path),
        ))
    })();
    let Some((pid, tid, exception, kind, path)) = parsed else { return 2 };
    if dump_process(pid, tid, exception, kind, &path) { 0 } else { 1 }
}

/// `MINIDUMP_EXCEPTION_INFORMATION` (packed to 4 in dbghelp.h).
#[repr(C, packed(4))]
struct ExceptionInfo {
    thread: u32,
    pointers: usize,
    client_pointers: i32,
}

type WriteDump = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    u32,
    *mut std::ffi::c_void,
    u32,
    *const ExceptionInfo,
    *const std::ffi::c_void,
    *const std::ffi::c_void,
) -> i32;

/// dbghelp's `MiniDumpWriteDump`, from System32 only.
fn load_write_dump() -> Option<WriteDump> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExA};
    // SAFETY: the system's own library and function, by its name and
    // signature.
    unsafe {
        let module = LoadLibraryExA(c"dbghelp.dll".as_ptr().cast(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let f = GetProcAddress(module, c"MiniDumpWriteDump".as_ptr().cast())?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, WriteDump>(f))
    }
}

/// Writes a dump of process `pid` to `path`, of MINIDUMP_TYPE `kind`; with
/// `exception` (an address in that process, 0: none) raised on thread
/// `tid`. False when it failed (the file is then removed).
fn dump_process(pid: u32, tid: u32, exception: usize, kind: u32, path: &Path) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_DUP_HANDLE, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ};
    let Some(write_dump) = load_write_dump() else { return false };
    // SAFETY: a plain open by id; the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ | PROCESS_DUP_HANDLE, 0, pid) };
    if process.is_null() {
        return false;
    }
    let ok = std::fs::File::create(path).is_ok_and(|file| {
        let info = ExceptionInfo { thread: tid, pointers: exception, client_pointers: 1 };
        let info_ptr = if exception == 0 { std::ptr::null() } else { &raw const info };
        // SAFETY: an open process and file; `info` lives across the call and
        // its pointers are read in that process (client_pointers).
        unsafe {
            write_dump(process, pid, file.as_raw_handle(), kind, info_ptr, std::ptr::null(), std::ptr::null()) != 0
        }
    });
    // SAFETY: opened above.
    unsafe { CloseHandle(process) };
    if !ok {
        let _ = std::fs::remove_file(path);
    }
    ok
}

/// When progress has stood still long enough for a hang dump.
pub(crate) struct Stall {
    after: Duration,
    last: u64,
    since: Instant,
    dumped: bool,
    dumps: u32,
}

impl Stall {
    pub(crate) fn new(after: Duration, now: Instant) -> Self {
        Self { after, last: 0, since: now, dumped: false, dumps: 0 }
    }

    /// Takes the progress counter's value at `now`; true once per stall of
    /// `after` (never before progress began, nor after [`MAX_HANG_DUMPS`]).
    pub(crate) fn tick(&mut self, progress: u64, now: Instant) -> bool {
        if progress != self.last {
            self.last = progress;
            self.since = now;
            self.dumped = false;
            return false;
        }
        if progress == 0 || self.dumped || self.dumps >= MAX_HANG_DUMPS || now.duration_since(self.since) < self.after {
            return false;
        }
        self.dumped = true;
        self.dumps += 1;
        true
    }
}

/// `VICTORY_HANG_DUMP`: seconds without a frame before a hang dump; 0 off.
pub(crate) fn hang_after(value: Option<&str>) -> Option<Duration> {
    let seconds = value.and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(20.0);
    (seconds > 0.0).then(|| Duration::try_from_secs_f64(seconds).ok()).flatten()
}

/// Starts a thread that writes a `hang` dump (and says so in the crash log)
/// when `progress` (the frames begun) stands still for `VICTORY_HANG_DUMP`
/// seconds. Does nothing while dumps are off.
pub fn watch_for_hangs(progress: fn() -> u64) {
    if kind() == Kind::Off || DIR.get().is_none() {
        return;
    }
    let Some(after) = hang_after(std::env::var("VICTORY_HANG_DUMP").ok().as_deref()) else {
        return;
    };
    let spawned = std::thread::Builder::new().name("victory-hang-watch".into()).spawn(move || {
        let mut stall = Stall::new(after, Instant::now());
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let frame = progress();
            if !stall.tick(frame, Instant::now()) {
                continue;
            }
            // SAFETY: no exception: a dump of the threads as they are.
            let path = unsafe { write("hang", std::ptr::null()) };
            let text = match path {
                Some(path) => format!(
                    "no frame begun for {:.0} s (still frame {frame}): every thread's stack in {}",
                    after.as_secs_f64(),
                    path.display()
                ),
                None => format!(
                    "no frame begun for {:.0} s (still frame {frame}); the dump could not be written",
                    after.as_secs_f64()
                ),
            };
            tracing::warn!("{text}");
            crate::crash::log_crash(&text);
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "hang watch thread not started");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_is_off_unless_set() {
        assert_eq!(kind_from(None), Kind::Off);
        assert_eq!(kind_from(Some("0")), Kind::Off);
        assert_eq!(kind_from(Some(" off ")), Kind::Off);
        assert_eq!(kind_from(Some("1")), Kind::Normal);
        assert_eq!(kind_from(Some("full")), Kind::Full);
        assert_ne!(dump_type(Kind::Full) & 0x2, 0);
        assert_eq!(dump_type(Kind::Normal) & 0x2, 0);
        assert_eq!(std::mem::size_of::<ExceptionInfo>(), 16);
    }

    #[test]
    fn hang_seconds_default_to_20_and_0_is_off() {
        assert_eq!(hang_after(None), Some(Duration::from_secs(20)));
        assert_eq!(hang_after(Some("5")), Some(Duration::from_secs(5)));
        assert_eq!(hang_after(Some("0")), None);
        assert_eq!(hang_after(Some("-3")), None);
        assert_eq!(hang_after(Some("1e30")), None);
    }

    #[test]
    fn a_stall_dumps_once_after_its_time_and_again_after_progress() {
        let t0 = Instant::now();
        let s = |n| t0 + Duration::from_secs(n);
        let mut stall = Stall::new(Duration::from_secs(20), t0);
        assert!(!stall.tick(0, s(30)), "never before the first frame");
        assert!(!stall.tick(5, s(31)));
        assert!(!stall.tick(5, s(50)));
        assert!(stall.tick(5, s(51)));
        assert!(!stall.tick(5, s(80)), "once per stall");
        assert!(!stall.tick(6, s(81)));
        assert!(stall.tick(6, s(101)));
        assert!(!stall.tick(7, s(102)));
        assert!(stall.tick(7, s(122)));
        assert!(!stall.tick(8, s(123)));
        assert!(!stall.tick(8, s(200)), "no more than MAX_HANG_DUMPS");
    }


    #[test]
    fn old_dumps_are_pruned_to_make_room() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..KEEP + 2 {
            std::fs::write(dir.path().join(format!("old-{i}.dmp")), b"x").unwrap();
        }
        std::fs::write(dir.path().join("other.txt"), b"x").unwrap();
        prune(dir.path(), KEEP);
        let dumps = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(dumps, KEEP - 1 + 1, "room for one dump, other files kept");
    }

    #[test]
    fn the_writer_dumps_another_process_with_its_threads() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.dmp");
        let args = [child.id().to_string(), "0".into(), "0".into(), dump_type(Kind::Normal).to_string(), path.display().to_string()];
        let code = writer_main(&args);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(code, 0);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"MDMP");
        // The stream directory names a thread list (stream type 3).
        let streams = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let at = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let types: Vec<u32> = (0..streams)
            .map(|i| u32::from_le_bytes(bytes[at + 12 * i..at + 12 * i + 4].try_into().unwrap()))
            .collect();
        assert!(types.contains(&3), "{types:?}");
        assert_eq!(writer_main(&["x".into()]), 2, "bad arguments");
    }
}
