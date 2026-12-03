//! A history of the title's story saves (`VICTORY_SAVE_HISTORY=<n>`, off by
//! default): after a story save (`SARC…`) was committed, a whole, checked copy
//! of its container goes into the chapter library (`crate::chapters`), as a
//! chapter of its own named by the save's title and the time. The newest `n`
//! copies stay.
//!
//! Why: a container keeps its newest version only (`modules::xgamesave`), and
//! the title writes its autosave into one container again and again, so the
//! save before each autosave is gone. With the history, each is kept and can
//! be played from the launcher's Chapters window.
//!
//! An entry is a folder of the library:
//!
//! ```text
//! save 20261203-101955 SARC0015 (Autosave) Title\
//!     chapter.txt            name = (Autosave) Title, 2026-12-03 10:19:55
//!     save-history.txt       ours: what we wrote here, with sizes and hashes
//!     SARC0015~<hash>\v7\0, 1, manifest
//! ```
//!
//! **The title's save never waits for the history and never fails by it.** The
//! committed version's files are read into memory as part of the save (they
//! were just written, some 250 KB); a thread of its own writes the copy under a
//! name ending in `.new` (which the library leaves out), reads it back,
//! compares it, and gives it its name. Any failure is a line in the log.
//!
//! **Only entries made here are ever removed**, file by file and only while
//! they are as they were written: an entry whose folder was renamed, or in
//! which any file was changed or added (a new name in `chapter.txt`, say), is
//! the player's from then on and is neither counted nor removed.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::chapters::{self, CHAPTER_FILE};
use crate::modules::storage;

/// The file that says an entry is ours and what is in it.
const MARKER: &str = "save-history.txt";
/// The marker's first line.
const MAGIC: &str = "foxhound save history 1";
/// How an entry's folder name begins, and how an unfinished one's ends.
const PREFIX: &str = "save ";
const STAGED: &str = ".new";
/// The largest container that is kept (they are some 250 KB).
const LARGEST: u64 = 64 << 20;
/// Disk space left alone.
const SPARE: u64 = 256 << 20;

/// How many story saves are kept; 0: none (`VICTORY_SAVE_HISTORY` unset).
pub(crate) fn most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| parse(std::env::var("VICTORY_SAVE_HISTORY").ok().as_deref()))
}

fn parse(value: Option<&str>) -> usize {
    value.and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(10_000)
}

/// Whether the container `name` is a story save.
pub(crate) fn wanted(name: &str) -> bool {
    name.starts_with("SARC")
}

/// A committed version of a container, in memory.
pub(crate) struct Snapshot {
    /// The container's exact name.
    name: String,
    /// The name the title gave the save.
    title: String,
    /// The files' paths under the entry (`SARC0015~<hash>/v7/0`) and bytes.
    files: Vec<(String, Vec<u8>)>,
}

/// Reads the committed version folder `version` of container `name`.
pub(crate) fn snapshot(version: &Path, name: &str, title: &str) -> std::io::Result<Snapshot> {
    let leaf = |p: Option<&Path>| {
        p.and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| std::io::Error::other("no folder name"))
    };
    let (container, number) = (leaf(version.parent())?, leaf(Some(version))?);
    let mut files = Vec::new();
    let mut bytes = 0;
    for entry in std::fs::read_dir(version)? {
        let entry = entry?;
        bytes += entry.metadata()?.len();
        if bytes > LARGEST {
            return Err(std::io::Error::other("larger than the history keeps"));
        }
        let file = entry.file_name().to_string_lossy().into_owned();
        files.push((format!("{container}/{number}/{file}"), std::fs::read(entry.path())?));
    }
    files.sort();
    Ok(Snapshot { name: name.to_owned(), title: title.to_owned(), files })
}

/// Copies under way.
static PENDING: AtomicUsize = AtomicUsize::new(0);
/// One copy at a time.
static WRITING: Mutex<()> = Mutex::new(());

struct Pending;
impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Keeps `snapshot`, on a thread of its own. `saves`: the title's saves
/// folder, in which the history must not be.
pub(crate) fn keep_later(snapshot: Snapshot, saves: PathBuf) {
    PENDING.fetch_add(1, Ordering::SeqCst);
    let pending = Pending;
    let made = SystemTime::now();
    let at = local_time();
    let spawned = std::thread::Builder::new().name("victory-save-history".into()).spawn(move || {
        let _pending = pending;
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let began = Instant::now();
        let Some(library) = chapters::library_dir() else {
            tracing::warn!("save history: no folder for it (LOCALAPPDATA is unset)");
            return;
        };
        match keep(&library, &saves, &snapshot, made, at) {
            Ok(folder) => {
                let removed = prune(&library, most());
                tracing::info!(
                    container = snapshot.name,
                    title = snapshot.title,
                    folder = %folder.display(),
                    removed,
                    ms = began.elapsed().as_millis() as u64,
                    "save history: a copy kept"
                );
            }
            Err(e) => tracing::warn!(
                container = snapshot.name,
                title = snapshot.title,
                %e,
                "save history: no copy kept (the save itself is fine)"
            ),
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(%e, "save history: no thread for a copy (the save itself is fine)");
    }
}

/// For the end of the process: waits up to `most` for the copies under way.
/// Whether they are done.
pub(crate) fn finish(most: Duration) -> bool {
    let began = Instant::now();
    while PENDING.load(Ordering::SeqCst) != 0 {
        if began.elapsed() >= most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The local time: year, month, day, hour, minute, second.
fn local_time() -> [u16; 6] {
    #[cfg(windows)]
    {
        let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
        // SAFETY: fills in the structure it is given.
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        [t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond]
    }
    #[cfg(not(windows))]
    [1970, 1, 1, 0, 0, 0]
}

/// 64-bit FNV-1a: tells a file that was changed by hand.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// The part of an entry's folder name that says what the save is: no
/// character Windows refuses, no `~` (the library takes a folder with one for
/// a container), no dot or space at the end.
fn plain(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_()',&!".contains(c) { c } else { '_' })
        .take(60)
        .collect();
    text.trim().to_owned()
}

/// What the marker says.
struct Marker {
    folder: String,
    made: u128,
    /// Path (with `/`), length, hash.
    files: Vec<(String, u64, u64)>,
}

impl Marker {
    fn text(&self) -> String {
        let mut out = format!(
            "{MAGIC}\nfolder = {}\nmade = {}\n\
             # Made by VICTORY_SAVE_HISTORY, which removes its oldest copies. To keep this one for good,\n\
             # rename its folder or change the name in {CHAPTER_FILE}.\n",
            self.folder, self.made
        );
        for (path, len, hash) in &self.files {
            out.push_str(&format!("file = {len} {hash:016x} {path}\n"));
        }
        out
    }

    fn parse(text: &str) -> Option<Marker> {
        let mut lines = text.lines();
        if lines.next()? != MAGIC {
            return None;
        }
        let (mut folder, mut made, mut files) = (None, None, Vec::new());
        for line in lines.filter(|l| !l.starts_with('#') && !l.is_empty()) {
            match line.split_once(" = ")? {
                ("folder", v) => folder = Some(v.to_owned()),
                ("made", v) => made = Some(v.parse().ok()?),
                ("file", v) => {
                    let mut parts = v.splitn(3, ' ');
                    let len = parts.next()?.parse().ok()?;
                    let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
                    let path = parts.next()?;
                    // Only plain names below the entry.
                    if path.split('/').any(|p| p.is_empty() || p == "." || p == ".." || p.contains(['\\', ':'])) {
                        return None;
                    }
                    files.push((path.to_owned(), len, hash));
                }
                _ => return None,
            }
        }
        Some(Marker { folder: folder?, made: made?, files })
    }
}

/// Whether folder `name` is an entry still being written (or left so by a
/// crash): the library leaves it out.
pub(crate) fn unfinished(name: &str) -> bool {
    name.starts_with(PREFIX) && name.ends_with(STAGED)
}

/// Writes `snapshot` as a new entry of `library`; returns its folder.
fn keep(library: &Path, saves: &Path, snapshot: &Snapshot, made: SystemTime, at: [u16; 6]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(library)?;
    if library.canonicalize()?.starts_with(saves.canonicalize()?) {
        return Err(std::io::Error::other("the chapters folder is inside the title's saves folder"));
    }
    let bytes: u64 = snapshot.files.iter().map(|(_, d)| d.len() as u64).sum();
    if storage::disk_free(library) < bytes + SPARE {
        return Err(std::io::Error::other("the disk is nearly full"));
    }
    let [year, month, day, hour, minute, second] = at;
    let base = format!(
        "{PREFIX}{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02} {}",
        plain(&format!("{} {}", snapshot.name, snapshot.title))
    );
    // The first free name. The staged folder is made, never found, so it is ours.
    let mut tries = 1..=100;
    let (folder, staged) = loop {
        let Some(n) = tries.next() else {
            return Err(std::io::Error::other("no free folder name"));
        };
        let folder = if n == 1 { base.clone() } else { format!("{base} {n}") };
        let staged = library.join(format!("{folder}{STAGED}"));
        if library.join(&folder).exists() {
            continue;
        }
        match std::fs::create_dir(&staged) {
            Ok(()) => break (folder, staged),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    };
    let chapter = format!(
        "name = {}, {year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}\n",
        snapshot.title.replace(['\r', '\n'], " ")
    );
    let files: Vec<(&str, &[u8])> = std::iter::once((CHAPTER_FILE, chapter.as_bytes()))
        .chain(snapshot.files.iter().map(|(p, d)| (p.as_str(), d.as_slice())))
        .collect();
    let marker = Marker {
        folder: folder.clone(),
        made: made.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()),
        files: files.iter().map(|(p, d)| ((*p).to_owned(), d.len() as u64, hash(d))).collect(),
    };
    // The marker first: what a crash leaves is known as ours.
    let written = write_new(&staged, MARKER, marker.text().as_bytes())
        .and_then(|()| files.iter().try_for_each(|(p, d)| write_new(&staged, p, d)))
        .and_then(|()| std::fs::rename(&staged, library.join(&folder)));
    if let Err(e) = written {
        remove(&staged, &marker);
        return Err(e);
    }
    Ok(library.join(folder))
}

/// Writes a file that is not there yet, to the disk, and reads it back.
fn write_new(entry: &Path, path: &str, data: &[u8]) -> std::io::Result<()> {
    let path = entry.join(path);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::File::create_new(&path)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    if std::fs::read(&path)? != data {
        return Err(std::io::Error::other("the copy read back differs"));
    }
    Ok(())
}

/// The files under `dir`, with `/` between folders; none if anything there is
/// neither a file nor a folder, or cannot be read.
fn files_in(dir: &Path, under: &str, out: &mut Vec<String>) -> Option<()> {
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = format!("{under}{}", entry.file_name().to_str()?);
        let kind = entry.file_type().ok()?;
        if kind.is_dir() {
            files_in(&entry.path(), &format!("{name}/"), out)?;
        } else if kind.is_file() {
            out.push(name);
        } else {
            return None;
        }
    }
    Some(())
}

/// The marker of `entry` if it is still ours: the folder has the name we gave
/// it, and holds nothing but files we wrote, as we wrote them. Files may be
/// missing (a removal that was cut short); in a `staged` entry one may also be
/// shorter (a copy that was).
fn ours(entry: &Path, staged: bool) -> Option<Marker> {
    let marker = Marker::parse(&std::fs::read_to_string(entry.join(MARKER)).ok()?)?;
    let name = entry.file_name()?.to_str()?;
    let named = if staged { name.strip_suffix(STAGED)? } else { name };
    if named != marker.folder || !named.starts_with(PREFIX) {
        return None;
    }
    let mut found = Vec::new();
    files_in(entry, "", &mut found)?;
    for path in found.iter().filter(|p| *p != MARKER) {
        let (_, len, want) = marker.files.iter().find(|(p, ..)| p == path)?;
        let data = std::fs::read(entry.join(path)).ok()?;
        let whole = data.len() as u64 == *len && hash(&data) == *want;
        if !whole && !(staged && (data.len() as u64) < *len) {
            return None;
        }
    }
    Some(marker)
}

/// Removes the files `marker` lists from `entry`, then its folders if nothing
/// else is in them, the marker last: until then what is left is known as ours.
/// Never a file it does not list.
fn remove(entry: &Path, marker: &Marker) -> bool {
    let mut dirs = Vec::new();
    for (path, ..) in &marker.files {
        let _ = std::fs::remove_file(entry.join(path));
        let above = Path::new(path).ancestors().skip(1).filter(|a| !a.as_os_str().is_empty());
        dirs.extend(above.map(|a| entry.join(a)));
    }
    // The deepest first; only an empty one goes.
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in dirs {
        let _ = std::fs::remove_dir(dir);
    }
    let only_marker = std::fs::read_dir(entry).is_ok_and(|all| all.flatten().all(|e| e.file_name() == MARKER));
    if only_marker {
        let _ = std::fs::remove_file(entry.join(MARKER));
    }
    std::fs::remove_dir(entry).is_ok()
}

/// Removes our oldest entries beyond the newest `most`, and what crashes left.
/// Returns how many whole entries went.
fn prune(library: &Path, most: usize) -> usize {
    let mut entries: Vec<(u128, PathBuf, Marker)> = Vec::new();
    for entry in std::fs::read_dir(library).into_iter().flatten().flatten() {
        // (A link is not a folder here.)
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let path = entry.path();
        if unfinished(&entry.file_name().to_string_lossy()) {
            // Only one copy is written at a time, and it is done by now.
            if let Some(marker) = ours(&path, true) {
                remove(&path, &marker);
            }
        } else if let Some(marker) = ours(&path, false) {
            if marker.files.iter().all(|(p, ..)| path.join(p).is_file()) {
                entries.push((marker.made, path, marker));
            } else {
                remove(&path, &marker); // the rest of a removal cut short
            }
        }
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    entries.iter().skip(most.max(1)).filter(|(_, path, marker)| remove(path, marker)).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::xgamesave::{fake_container, listed_dirs};

    struct Place {
        _temp: tempfile::TempDir,
        library: PathBuf,
        saves: PathBuf,
    }

    fn place() -> Place {
        let temp = tempfile::tempdir().unwrap();
        let (library, saves) = (temp.path().join("chapters"), temp.path().join("data").join("saves"));
        std::fs::create_dir_all(&saves).unwrap();
        Place { _temp: temp, library, saves }
    }

    impl Place {
        /// A made-up save kept as the `n`th, a second after the one before.
        fn keep(&self, n: u16, title: &str) -> std::io::Result<PathBuf> {
            let scratch = tempfile::tempdir().unwrap();
            let dir = fake_container(scratch.path(), "SARC0015", title, format!("data {n}").as_bytes());
            let snapshot = snapshot(&dir.join("v1"), "SARC0015", title).unwrap();
            let made = UNIX_EPOCH + Duration::from_secs(1_000 + u64::from(n));
            keep(&self.library, &self.saves, &snapshot, made, [2026, 12, 3, 10, 0, n])
        }

        fn folders(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&self.library)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        }
    }

    #[test]
    fn the_switch_is_a_number_and_off_unless_given() {
        assert_eq!([None, Some(""), Some("0"), Some("on"), Some("-1")].map(parse), [0; 5]);
        assert_eq!((parse(Some(" 20 ")), parse(Some("99999999"))), (20, 10_000));
        assert!(wanted("SARC0015") && !wanted("Player") && !wanted("SettingsProfileSettings"));
    }

    #[test]
    fn a_kept_save_is_a_chapter_that_can_be_played() {
        let p = place();
        let folder = p.keep(7, "(Autosave) A: Title?").unwrap();
        assert_eq!(p.folders(), ["save 20261203-100007 SARC0015 (Autosave) A_ Title_"]);
        let listed = chapters::library(&p.library);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "(Autosave) A: Title?, 2026-12-03 10:00:07");
        assert_eq!(listed[0].saves.len(), 1);
        let save = &listed[0].saves[0];
        assert_eq!((save.name.as_str(), save.title.as_str()), ("SARC0015", "(Autosave) A: Title?"));
        // Played: the swap takes the container and nothing of ours.
        let profile = p.saves.join("scid");
        let chapter = chapters::find(&p.library, &listed[0].folder).unwrap();
        chapters::swap(&chapter, &profile, &p.saves.join("backup")).unwrap();
        let there = listed_dirs(&profile);
        assert_eq!(there.len(), 1);
        chapters::same_tree(&save.dir, &there[0].0).unwrap();
        assert_eq!(std::fs::read(there[0].0.join("v1").join("0")).unwrap(), b"data 7");
        assert!(ours(&folder, false).is_some(), "playing it changes nothing in it");
    }

    #[test]
    fn two_saves_in_a_second_get_folders_of_their_own() {
        let p = place();
        let (a, b) = (p.keep(1, "Same").unwrap(), p.keep(1, "Same").unwrap());
        assert_ne!(a, b);
        assert_eq!(chapters::library(&p.library).len(), 2);
        assert!(ours(&a, false).is_some() && ours(&b, false).is_some());
    }

    #[test]
    fn only_the_oldest_of_ours_go() {
        let p = place();
        // The player's own: a chapter named like one of ours, one with a name
        // of its own, a loose container, and a file.
        std::fs::create_dir_all(&p.library).unwrap();
        let mine = p.library.join("save 20200101-000000 SARC0015 mine");
        std::fs::create_dir_all(&mine).unwrap();
        fake_container(&mine, "SARC0015", "Mine", b"mine");
        let noted = p.library.join("02 the second");
        std::fs::create_dir_all(&noted).unwrap();
        fake_container(&noted, "SARC0001", "Second", b"second");
        fake_container(&p.library, "SARC0009", "Loose", b"loose");
        std::fs::write(p.library.join("notes.txt"), "x").unwrap();
        // Five of ours, of which the player took three: one renamed, one given
        // another name in its chapter.txt, one with a file added.
        let made: Vec<PathBuf> = (1..=5).map(|n| p.keep(n, "Auto").unwrap()).collect();
        let renamed = p.library.join("my favourite");
        std::fs::rename(&made[0], &renamed).unwrap();
        std::fs::write(made[1].join(CHAPTER_FILE), "name = The good one\n").unwrap();
        std::fs::write(made[2].join("note.txt"), "keep this").unwrap();
        assert_eq!(prune(&p.library, 2), 0, "two are left to us");
        p.keep(6, "Auto").unwrap();
        assert_eq!(prune(&p.library, 2), 1);
        assert!(!made[3].exists(), "our oldest went");
        assert!(made[4].exists());
        for kept in [&mine, &noted, &renamed, &made[1], &made[2]] {
            assert!(!listed_dirs(kept).is_empty(), "{}", kept.display());
        }
        assert!(p.library.join("notes.txt").exists());
        assert_eq!(chapters::library(&p.library).len(), 8);
        // A copy of one of ours under another name is the player's too.
        let copy = p.library.join("save copy");
        chapters::copy_tree(&made[4], &copy).unwrap();
        assert_eq!(prune(&p.library, 1), 1);
        assert!(!made[4].exists() && copy.join(MARKER).exists());
    }

    #[test]
    fn what_a_crash_left_is_out_of_the_list_and_cleared() {
        let p = place();
        let whole = p.keep(1, "Auto").unwrap();
        // Cut while a file was being written.
        let cut = p.library.join(format!("{}{STAGED}", whole.file_name().unwrap().to_str().unwrap()));
        chapters::copy_tree(&whole, &cut).unwrap();
        let chapter = chapters::library(&p.library);
        assert_eq!(chapter.len(), 1, "an unfinished entry is not listed");
        let data = chapter[0].saves[0].dir.strip_prefix(&whole).unwrap().join("v1").join("0");
        std::fs::write(cut.join(&data), b"da").unwrap();
        // A folder of the player's with such a name.
        let theirs = p.library.join(format!("save theirs{STAGED}"));
        std::fs::create_dir_all(&theirs).unwrap();
        fake_container(&theirs, "SARC0001", "Theirs", b"x");
        // A removal that was cut: some files are gone.
        let half = p.keep(2, "Auto").unwrap();
        std::fs::remove_file(half.join(&data)).unwrap();
        assert_eq!(prune(&p.library, 1), 0);
        assert!(!cut.exists() && !half.exists());
        assert!(whole.exists() && theirs.exists());
    }

    #[test]
    fn a_library_inside_the_saves_folder_gets_nothing() {
        let mut p = place();
        p.library = p.saves.join("chapters");
        assert!(p.keep(1, "Auto").is_err());
        assert!(p.folders().is_empty());
    }

    #[test]
    fn a_marker_names_only_files_below_its_entry() {
        let marker = Marker { folder: "save x".into(), made: 5, files: vec![("a~1/v1/0".into(), 3, 9)] };
        let back = Marker::parse(&marker.text()).unwrap();
        assert_eq!((back.folder.as_str(), back.made, back.files), ("save x", 5, marker.files));
        for path in ["../x", "a//b", "C:/x", "a\\..\\b", "./a", ""] {
            let text = format!("{MAGIC}\nfolder = save x\nmade = 5\nfile = 1 01 {path}\n");
            assert!(Marker::parse(&text).is_none(), "{path}");
        }
        assert!(Marker::parse("something else\nfolder = save x\nmade = 5\n").is_none());
    }
}
