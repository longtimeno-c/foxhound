//! `VICTORY_READ_STATS=1` (off by default): the title's reads of its files,
//! by file, through DirectStorage and through `ReadFile`. Every 30 s, when
//! there were reads since the last time, an info line sums them up and up to
//! [`SHOWN`] more name the files that took the most time reading: reads (and
//! of them those under 28 KiB, which a SATA drive without memory of its own
//! answers many times slower), MB, milliseconds in all and each, the share of
//! all reading time, and the file's size.
//!
//! What it is for: the files the time goes to, and how large they are, say
//! which of them are worth moving to a faster drive (with a file link in the
//! game folder, CLAUDE.md "Disk layout"). On the PC of docs/texture-popin.md
//! "The session of 21:27" the game's drive is the limit while a scene loads,
//! and no switch makes that drive a fast one.
//!
//! After macbox-gdk's `MACBOX_READ_STATS` (crates/gdk-hle/src/modules/
//! read_stats.rs, GPL-3.0-or-later; its README's changelog has the commits),
//! which counts reads and bytes by the name the title gave. Here the files are
//! named by the host's path of the handle, so DirectStorage's and `ReadFile`'s
//! reads of one file come together and the drive shows, and the time is
//! counted too: reads are what a slow drive limits, not bytes.
//!
//! A `ReadFile` handle is named once. A handle the title closes and the host
//! gives out again for another file keeps the first name; the title keeps its
//! package files open, so that is rare. An overlapped `ReadFile` counts only
//! the time of the call, not of the read.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Whether the statistics are kept (`VICTORY_READ_STATS=1`).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_READ_STATS").is_some_and(|v| v == "1");
        if on {
            tracing::info!("read stats: the title's file reads counted by file, a summary every 30 s (VICTORY_READ_STATS=1)");
        }
        on
    })
}

/// Files named in a summary at most.
const SHOWN: usize = 20;
/// Reads smaller than this are counted apart (as in the dstorage line).
const SMALL: u64 = 28 << 10;

/// A file as it is counted: the host's path, and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) path: Box<str>,
    pub(crate) size: u64,
}

/// One file's reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Row {
    reads: u64,
    small: u64,
    bytes: u64,
    nanos: u64,
    size: u64,
}

/// Every file's reads since the start.
#[derive(Default)]
struct Table {
    rows: HashMap<Box<str>, Row>,
}

impl Table {
    fn add(&mut self, file: &Named, len: u64, nanos: u64) {
        let row = match self.rows.get_mut(&file.path) {
            Some(row) => row,
            None => self.rows.entry(file.path.clone()).or_default(),
        };
        row.reads += 1;
        row.small += u64::from(len < SMALL);
        row.bytes += len;
        row.nanos += nanos;
        row.size = file.size;
    }

    /// All files summed up.
    fn total(&self) -> Row {
        self.rows.values().fold(Row::default(), |a, r| Row {
            reads: a.reads + r.reads,
            small: a.small + r.small,
            bytes: a.bytes + r.bytes,
            nanos: a.nanos + r.nanos,
            size: a.size + r.size,
        })
    }

    /// The `n` files that took the most time reading, most first (by path
    /// where the times are equal).
    fn top(&self, n: usize) -> Vec<(&str, Row)> {
        let mut rows: Vec<(&str, Row)> = self.rows.iter().map(|(k, v)| (&**k, *v)).collect();
        rows.sort_by(|a, b| b.1.nanos.cmp(&a.1.nanos).then_with(|| a.0.cmp(b.0)));
        rows.truncate(n);
        rows
    }
}

static TABLE: Mutex<Option<Table>> = Mutex::new(None);

/// A read of `len` bytes of `file` that took `nanos`.
pub(crate) fn add(file: &Named, len: u64, nanos: u64) {
    static REPORT: std::sync::Once = std::sync::Once::new();
    REPORT.call_once(|| {
        let _ = std::thread::Builder::new().name("read stats".into()).spawn(report);
    });
    TABLE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Table::default).add(file, len, nanos);
}

/// A `ReadFile` of `len` bytes through the title's `handle` that took `nanos`.
pub(crate) fn add_handle(handle: *mut std::ffi::c_void, len: u64, nanos: u64) {
    if let Some(named) = name_of(handle) {
        add(&named, len, nanos);
    }
}

/// The file the title's `handle` reads, named at its first read (also for
/// `VICTORY_PREFETCH`).
pub(crate) fn name_of(handle: *mut std::ffi::c_void) -> Option<Named> {
    static NAMES: Mutex<Option<HashMap<usize, Option<Named>>>> = Mutex::new(None);
    NAMES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(handle as usize)
        .or_insert_with(|| named(handle))
        .clone()
}

/// The host's path and the size of the file `handle` reads; `None` for a
/// handle that is no file of a drive (a pipe, a console).
pub(crate) fn named(handle: *mut std::ffi::c_void) -> Option<Named> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileSizeEx, GetFinalPathNameByHandleW};
    let mut path = vec![0u16; 512];
    // SAFETY: a handle the title or we hold, and our buffer with its length.
    let mut n = unsafe { GetFinalPathNameByHandleW(handle, path.as_mut_ptr(), path.len() as u32, 0) } as usize;
    if n > path.len() {
        path.resize(n, 0);
        // SAFETY: as above, with the length asked for.
        n = unsafe { GetFinalPathNameByHandleW(handle, path.as_mut_ptr(), path.len() as u32, 0) } as usize;
    }
    if n == 0 || n > path.len() {
        return None;
    }
    let mut size = 0i64;
    // SAFETY: as above; `size` is ours.
    if unsafe { GetFileSizeEx(handle, &mut size) } == 0 {
        size = 0;
    }
    Some(Named { path: plain_path(&String::from_utf16_lossy(&path[..n])).into(), size: size.max(0) as u64 })
}

/// `path` without the `\\?\` the host puts before a final path.
fn plain_path(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

/// The summary's lines for `table`.
fn lines(table: &Table) -> Vec<String> {
    let all = table.total();
    let ms = |ns: u64| ns as f64 / 1e6;
    let mut out = vec![format!(
        "read stats: the title's file reads since the start, by time spent reading: {} files, {} reads ({} under 28 KiB), {:.1} MB, {:.0} ms in all",
        table.rows.len(),
        all.reads,
        all.small,
        all.bytes as f64 / 1e6,
        ms(all.nanos)
    )];
    for (path, r) in table.top(SHOWN) {
        out.push(format!(
            "read stats: {path}: {} reads ({} under 28 KiB), {:.1} MB, {:.0} ms in all, {:.2} ms each, {:.1} % of the time; the file {:.0} MB",
            r.reads,
            r.small,
            r.bytes as f64 / 1e6,
            ms(r.nanos),
            ms(r.nanos) / r.reads.max(1) as f64,
            r.nanos as f64 * 100.0 / all.nanos.max(1) as f64,
            r.size as f64 / 1e6
        ));
    }
    out
}

/// Every 30 s, the summary, if there were reads since the last.
fn report() {
    let mut last = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(30));
        let text = {
            let table = TABLE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(table) = table.as_ref() else { continue };
            let reads = table.total().reads;
            if reads == last {
                continue;
            }
            last = reads;
            lines(table)
        };
        for line in text {
            tracing::info!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64) -> Named {
        Named { path: path.into(), size }
    }

    #[test]
    fn files_are_ranked_by_time_and_small_reads_counted() {
        let mut t = Table::default();
        let (a, b) = (file(r"E:\Game\a.rpf", 1 << 30), file(r"E:\Game\b.rpf", 2 << 30));
        t.add(&a, 4096, 3_000_000);
        t.add(&a, 28 << 10, 1_000_000);
        t.add(&b, 1 << 20, 2_000_000);
        let top = t.top(5);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].0, r"E:\Game\a.rpf");
        assert_eq!(top[0].1, Row { reads: 2, small: 1, bytes: 4096 + (28 << 10), nanos: 4_000_000, size: 1 << 30 });
        assert_eq!(top[1].1.reads, 1);
        assert_eq!(top[1].1.small, 0);
        assert_eq!(t.total().reads, 3);
        assert_eq!(t.top(1).len(), 1);
        let text = lines(&t);
        assert_eq!(text.len(), 3);
        assert!(text[0].contains("2 files, 3 reads (1 under 28 KiB)"), "{}", text[0]);
        assert!(text[1].contains("66.7 % of the time"), "{}", text[1]);
    }

    #[test]
    fn host_paths_lose_their_prefix() {
        assert_eq!(plain_path(r"\\?\E:\Game\x.rpf"), r"E:\Game\x.rpf");
        assert_eq!(plain_path(r"\\?\UNC\server\share\x.rpf"), r"\\server\share\x.rpf");
        assert_eq!(plain_path(r"E:\x"), r"E:\x");
    }

    #[test]
    fn a_handle_is_named_by_its_path_and_size() {
        use std::os::windows::io::AsRawHandle;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.bin");
        std::fs::write(&path, vec![7u8; 5000]).unwrap();
        let f = std::fs::File::open(&path).unwrap();
        let named = named(f.as_raw_handle()).unwrap();
        assert_eq!(named.size, 5000);
        assert!(named.path.ends_with("data.bin"), "{}", named.path);
        assert!(!named.path.starts_with(r"\\?\"), "{}", named.path);
    }
}
