//! The chapter library: whole, unedited save containers the player keeps in
//! `%LOCALAPPDATA%\foxhound\chapters\<chapter>\` (or `VICTORY_CHAPTERS_DIR`),
//! one folder a chapter, and the swap that puts one of them into a profile's
//! saves folder (`victory chapter-swap`, run by the launcher while the title is
//! not running).
//!
//! A chapter folder holds one or more containers as the title's saves folder
//! does (`SARC0015~<hash>\v1\...`, or the old flat layout), copied there whole.
//! An optional `chapter.txt` beside them gives a name to show and a place in
//! the list:
//!
//! ```text
//! name = Chapter 2: the house
//! order = 2
//! ```
//!
//! (a first line without `=` is the name too). A container put straight into
//! the library folder is a chapter of its own, named by its save.
//!
//! Nothing here reads a save past its plain header, and nothing in the library
//! is ever written, but for the copies of story saves that `VICTORY_SAVE_HISTORY`
//! adds and removes itself (`crate::save_history`). The swap:
//! 1. copies the whole saves folder to the backup folder it is given and
//!    compares every file, byte for byte; if that fails nothing else happens;
//! 2. copies the chapter's containers beside the saves folder and compares them;
//! 3. moves the story saves (`SARC…`) and any container of the same name as one
//!    of the chapter's out of the saves folder, and the chapter's in;
//! 4. compares the saves folder's copies with the chapter's again.
//!
//! A step that fails puts back what the steps before it moved. The moved-out
//! containers are deleted only at the end, when they are safe in the checked
//! backup.
//!
//! The Esc panel's chapter list (`VICTORY_CHAPTERS=1`, off by default) reads
//! the same library: `modules::esc_panel`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::modules::xgamesave::{self, Listed};

/// The file that names a chapter.
pub const CHAPTER_FILE: &str = "chapter.txt";

/// `VICTORY_CHAPTERS=1` (off by default): the Esc panel (`VICTORY_ESC_PANEL`)
/// offers the chapter library, and picking a chapter asks the launcher to copy
/// it into the "Chapters" profile and start the game again. The launcher's
/// own Chapters window does not need it.
pub fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_CHAPTERS").is_ok_and(|v| v.trim() == "1"))
}

/// The library folder: `VICTORY_CHAPTERS_DIR`, else
/// `%LOCALAPPDATA%\foxhound\chapters`.
pub fn library_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("VICTORY_CHAPTERS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let local = std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty())?;
    Some(PathBuf::from(local).join("foxhound").join("chapters"))
}

/// A save container of a chapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Save {
    /// Its folder.
    pub dir: PathBuf,
    /// The container's exact name (`SARC0015`).
    pub name: String,
    /// The name the title gave it (`(Autosave) Prologue`).
    pub title: String,
    pub written: Option<SystemTime>,
}

/// A chapter of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    /// Its folder.
    pub dir: PathBuf,
    /// The folder's name: what the panel sends the launcher.
    pub folder: String,
    /// The name to show: `chapter.txt`'s, else its story save's, else the folder's.
    pub name: String,
    /// `chapter.txt`'s order; chapters without one come after, by name.
    pub order: Option<i64>,
    pub saves: Vec<Save>,
}

impl Chapter {
    /// When its newest save was written.
    pub fn written(&self) -> Option<SystemTime> {
        self.saves.iter().filter_map(|s| s.written).max()
    }
}

fn save(dir: PathBuf, l: Listed) -> Save {
    Save { dir, name: l.name, title: l.title, written: l.written }
}

/// The containers in a chapter folder. A folder without `~` counts (as the old
/// flat layout) only if it holds files and no folders, so that anything else
/// the player keeps there is left out.
fn saves_in(dir: &Path) -> Vec<Save> {
    xgamesave::listed_dirs(dir)
        .into_iter()
        .filter(|(d, l)| !l.copied_in || flat(d))
        .map(|(d, l)| save(d, l))
        .collect()
}

fn flat(dir: &Path) -> bool {
    let mut files = 0;
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => return false,
            Ok(_) => files += 1,
            Err(_) => return false,
        }
    }
    files > 0
}

/// `chapter.txt`: (name, order).
fn chapter_file(dir: &Path) -> (Option<String>, Option<i64>) {
    let Ok(text) = std::fs::read_to_string(dir.join(CHAPTER_FILE)) else {
        return (None, None);
    };
    let (mut name, mut order) = (None, None);
    for (i, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.split_once('=') {
            Some((k, v)) if k.trim().eq_ignore_ascii_case("name") => name = Some(v.trim().to_owned()),
            Some((k, v)) if k.trim().eq_ignore_ascii_case("order") => order = v.trim().parse().ok(),
            Some(_) => {}
            None if i == 0 || name.is_none() => name = Some(line.to_owned()),
            None => {}
        }
    }
    (name.filter(|n| !n.is_empty()), order)
}

/// The chapters in `library`, in their order (then by name). Folders with no
/// container are left out. Only reads.
pub fn library(library: &Path) -> Vec<Chapter> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(library).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let folder = entry.file_name().to_string_lossy().into_owned();
        // (A copy `VICTORY_SAVE_HISTORY` is still writing.)
        if crate::save_history::unfinished(&folder) {
            continue;
        }
        let dir = entry.path();
        let (saves, (name, order)) = if folder.contains('~') {
            // A container put straight into the library.
            let saves: Vec<Save> = xgamesave::listed_dirs(library)
                .into_iter()
                .filter(|(d, _)| *d == dir)
                .map(|(d, l)| save(d, l))
                .collect();
            (saves, (None, None))
        } else {
            (saves_in(&dir), chapter_file(&dir))
        };
        if saves.is_empty() {
            continue;
        }
        let story = saves.iter().find(|s| s.name.starts_with("SARC")).unwrap_or(&saves[0]);
        let name = name.unwrap_or_else(|| if folder.contains('~') { story.title.clone() } else { folder.clone() });
        out.push(Chapter { dir, folder, name, order, saves });
    }
    out.sort_by(|a, b| match (a.order, b.order) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| a.name.cmp(&b.name)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });
    out
}

/// The chapter in `library` whose folder is `folder`. Refuses names that are
/// not a plain folder name.
pub fn find(library: &Path, folder: &str) -> Result<Chapter, String> {
    if folder.is_empty() || folder.contains(['/', '\\', ':']) || folder == "." || folder == ".." {
        return Err(format!("'{folder}' is not a chapter folder's name"));
    }
    self::library(library)
        .into_iter()
        .find(|c| c.folder == folder)
        .ok_or_else(|| format!("no chapter '{folder}' with a save in it in {}", library.display()))
}

/// A user's saves folder under a title's data folder:
/// `<title id>\saves\<16 hex digits>\<configuration>`.
fn providers(data: &Path) -> Vec<PathBuf> {
    let dirs = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    };
    let mut out = Vec::new();
    for title in dirs(data) {
        for user in dirs(&title.join("saves")) {
            let name = user.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.len() != 16 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            out.extend(dirs(&user).into_iter().filter(|d| !d.to_string_lossy().ends_with(".chapter-swap")));
        }
    }
    out
}

/// The saves folder to put a chapter in under the profile's data folder
/// `data`: the one there with the most containers, else the same place as one
/// under one of `others` (the other profiles' data folders), which the title
/// makes at its first start.
pub fn saves_folder(data: &Path, others: &[PathBuf]) -> Result<PathBuf, String> {
    let most = |dirs: Vec<PathBuf>| dirs.into_iter().max_by_key(|d| xgamesave::listed_dirs(d).len());
    if let Some(found) = most(providers(data)) {
        return Ok(found);
    }
    for other in others {
        if let Some(found) = most(providers(other))
            && let Ok(rel) = found.strip_prefix(other)
        {
            return Ok(data.join(rel));
        }
    }
    Err(format!(
        "no saves folder under {} or the other profiles yet: start the game once on any profile, as far as its main menu",
        data.display()
    ))
}

/// What a swap did.
#[derive(Debug, Default, PartialEq)]
pub struct Swapped {
    /// The backup of the saves folder, if it held anything.
    pub backup: Option<PathBuf>,
    /// Files in the backup.
    pub backed_up: usize,
    /// Containers taken out of the saves folder (they are in the backup).
    pub removed: Vec<String>,
    /// The chapter's containers put in.
    pub copied: Vec<String>,
}

fn io(what: &str, path: &Path, e: std::io::Error) -> String {
    format!("{what} {}: {e}", path.display())
}

/// Copies the folder `from` to `to` (which must not exist), every file.
/// Returns the files copied.
pub fn copy_tree(from: &Path, to: &Path) -> Result<usize, String> {
    if to.exists() {
        return Err(format!("{} is there already", to.display()));
    }
    std::fs::create_dir_all(to).map_err(|e| io("making", to, e))?;
    let mut files = 0;
    let entries = std::fs::read_dir(from).map_err(|e| io("reading", from, e))?;
    for entry in entries {
        let entry = entry.map_err(|e| io("reading", from, e))?;
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().map_err(|e| io("reading", &src, e))?;
        if kind.is_dir() {
            files += copy_tree(&src, &dst)?;
        } else if kind.is_file() {
            std::fs::copy(&src, &dst).map_err(|e| io("copying", &src, e))?;
            files += 1;
        } else {
            return Err(format!("{} is neither a file nor a folder; copy saves as plain files", src.display()));
        }
    }
    Ok(files)
}

/// Whether `b` holds the same folders and files as `a`, byte for byte. The
/// files compared, or what differs.
pub fn same_tree(a: &Path, b: &Path) -> Result<usize, String> {
    let names = |p: &Path| -> Result<Vec<(String, bool)>, String> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(p).map_err(|e| io("reading", p, e))? {
            let e = e.map_err(|err| io("reading", p, err))?;
            let dir = e.file_type().map_err(|err| io("reading", p, err))?.is_dir();
            v.push((e.file_name().to_string_lossy().into_owned(), dir));
        }
        v.sort();
        Ok(v)
    };
    let (left, right) = (names(a)?, names(b)?);
    if left != right {
        return Err(format!("{} and {} do not hold the same files", a.display(), b.display()));
    }
    let mut files = 0;
    for (name, dir) in left {
        let (x, y) = (a.join(&name), b.join(&name));
        if dir {
            files += same_tree(&x, &y)?;
        } else {
            let bx = std::fs::read(&x).map_err(|e| io("reading", &x, e))?;
            let by = std::fs::read(&y).map_err(|e| io("reading", &y, e))?;
            if bx != by {
                return Err(format!("{} differs from {}", y.display(), x.display()));
            }
            files += 1;
        }
    }
    Ok(files)
}

/// Puts `chapter`'s containers into the saves folder `saves`, after a checked
/// backup of it to `backup` (a folder that must not exist yet). See the
/// module's text. The title must not be running.
pub fn swap(chapter: &Chapter, saves: &Path, backup: &Path) -> Result<Swapped, String> {
    if chapter.saves.is_empty() {
        return Err(format!("{} holds no save container", chapter.dir.display()));
    }
    if backup.exists() {
        return Err(format!("the backup folder {} is there already", backup.display()));
    }
    let leaf = saves.file_name().ok_or_else(|| format!("{} is not a saves folder", saves.display()))?;
    let work = saves.with_file_name(format!("{}.chapter-swap", leaf.to_string_lossy()));
    if work.exists() {
        return Err(format!(
            "{} is left from an earlier swap that did not finish; look at it, move its saves where they belong, then remove it",
            work.display()
        ));
    }
    std::fs::create_dir_all(saves).map_err(|e| io("making", saves, e))?;
    let mut out = Swapped::default();

    // 1. The backup, checked.
    let held = std::fs::read_dir(saves).map_err(|e| io("reading", saves, e))?.next().is_some();
    if held {
        let copy = backup.join("saves");
        out.backed_up = copy_tree(saves, &copy)?;
        let checked = same_tree(saves, &copy).map_err(|e| format!("the backup does not match the saves: {e}"))?;
        if checked != out.backed_up {
            return Err(format!("the backup holds {checked} files of {}", out.backed_up));
        }
        let note = format!(
            "A copy of\r\n{}\r\nmade before the chapter \"{}\" was put in. To restore: close the game, \
             then copy the folders in saves\\ back over that folder.\r\n",
            saves.display(),
            chapter.name
        );
        std::fs::write(backup.join("from.txt"), note).map_err(|e| io("writing", backup, e))?;
        out.backup = Some(backup.to_owned());
    }

    // 2. The chapter's containers beside the saves folder, checked.
    let (new, old) = (work.join("new"), work.join("old"));
    let staged = (|| -> Result<Vec<(PathBuf, &Save)>, String> {
        let mut v = Vec::new();
        for s in &chapter.saves {
            let leaf = s.dir.file_name().ok_or_else(|| format!("{}: no folder name", s.dir.display()))?;
            let to = new.join(leaf);
            copy_tree(&s.dir, &to)?;
            same_tree(&s.dir, &to)?;
            v.push((to, s));
        }
        Ok(v)
    })();
    let staged = match staged {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work);
            return Err(e);
        }
    };

    // 3. Out with the story saves and the same-named ones, in with the chapter's.
    let names: Vec<&str> = chapter.saves.iter().map(|s| s.name.as_str()).collect();
    let leaves: Vec<_> = chapter.saves.iter().filter_map(|s| s.dir.file_name()).collect();
    let going: Vec<(PathBuf, String)> = xgamesave::listed_dirs(saves)
        .into_iter()
        .filter(|(d, l)| {
            l.name.starts_with("SARC") || names.contains(&l.name.as_str()) || d.file_name().is_some_and(|f| leaves.contains(&f))
        })
        .map(|(d, l)| (d, l.name))
        .collect();
    let mut moved_out: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut moved_in: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<(), String> {
        std::fs::create_dir_all(&old).map_err(|e| io("making", &old, e))?;
        for (dir, _) in &going {
            let to = old.join(dir.file_name().unwrap_or_default());
            std::fs::rename(dir, &to).map_err(|e| io("moving", dir, e))?;
            moved_out.push((dir.clone(), to));
        }
        for (from, s) in &staged {
            let to = saves.join(from.file_name().unwrap_or_default());
            if to.exists() {
                return Err(format!("{} is still there", to.display()));
            }
            std::fs::rename(from, &to).map_err(|e| io("moving", from, e))?;
            moved_in.push(to.clone());
            // 4. Checked where it now is.
            same_tree(&s.dir, &to)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        // Back as it was: the chapter's out, the saves in.
        for p in moved_in.iter().rev() {
            let _ = std::fs::remove_dir_all(p);
        }
        let mut stuck = Vec::new();
        for (home, at) in moved_out.iter().rev() {
            if std::fs::rename(at, home).is_err() {
                stuck.push(at.display().to_string());
            }
        }
        if stuck.is_empty() {
            let _ = std::fs::remove_dir_all(&work);
            return Err(format!("{e}; the saves folder is as it was"));
        }
        return Err(format!("{e}; these could not be put back and are still in {}: {}", work.display(), stuck.join(", ")));
    }
    out.removed = going.into_iter().map(|(_, n)| n).collect();
    out.copied = chapter.saves.iter().map(|s| s.name.clone()).collect();
    // The ones taken out are in the checked backup.
    let _ = std::fs::remove_dir_all(&work);
    Ok(out)
}

/// A chapter folder's name as the Esc panel sends it on standard output:
/// `%` and anything not printable ASCII as `%XX` of its UTF-8 bytes.
pub fn encode(folder: &str) -> String {
    let mut out = String::new();
    for b in folder.bytes() {
        if (0x20..0x7F).contains(&b) && b != b'%' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// [`encode`] undone.
pub fn decode(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::xgamesave::fake_container;

    /// A library with two chapters of made-up containers.
    fn library_with_two(root: &Path) -> PathBuf {
        let lib = root.join("chapters");
        let two = lib.join("two");
        std::fs::create_dir_all(&two).unwrap();
        fake_container(&two, "SARC0003", "Chapter Two", b"two's bytes");
        std::fs::write(two.join(CHAPTER_FILE), "name = Chapter 2\norder = 2\n").unwrap();
        let one = lib.join("first one");
        std::fs::create_dir_all(&one).unwrap();
        fake_container(&one, "SARC0001", "Chapter One", b"one's bytes");
        fake_container(&one, "Player", "Player", b"player");
        std::fs::write(one.join(CHAPTER_FILE), "\u{feff}The opening\norder=1").unwrap();
        // Not chapters: an empty folder, a folder of notes, a loose file.
        std::fs::create_dir_all(lib.join("empty")).unwrap();
        std::fs::create_dir_all(lib.join("notes").join("deeper")).unwrap();
        std::fs::write(lib.join("readme.txt"), "x").unwrap();
        lib
    }

    #[test]
    fn the_library_lists_chapters_in_their_order_by_their_names() {
        let t = tempfile::tempdir().unwrap();
        let lib = library_with_two(t.path());
        // A container put straight into the library is a chapter too.
        fake_container(&lib, "SARC0009", "(Autosave) Late", b"late");
        let chapters = library(&lib);
        let names: Vec<_> = chapters.iter().map(|c| (c.name.as_str(), c.saves.len())).collect();
        assert_eq!(names, [("The opening", 2), ("Chapter 2", 1), ("(Autosave) Late", 1)]);
        assert_eq!(chapters[1].saves[0].title, "Chapter Two");
        assert!(chapters[0].written().is_some());
        assert_eq!(find(&lib, "two").unwrap().name, "Chapter 2");
        assert!(find(&lib, "..").is_err() && find(&lib, "a\\b").is_err() && find(&lib, "empty").is_err());
        assert!(library(&t.path().join("none")).is_empty());
    }

    #[test]
    fn the_saves_folder_is_found_or_made_like_another_profiles() {
        let t = tempfile::tempdir().unwrap();
        let mine = t.path().join("data-chapters");
        let other = t.path().join("data");
        let provider = other.join("7952987A").join("saves").join("0009000000000001").join("scid");
        std::fs::create_dir_all(&provider).unwrap();
        std::fs::create_dir_all(other.join("7952987A").join("saves").join("not-a-user").join("x")).unwrap();
        assert!(saves_folder(&mine, &[]).is_err());
        let found = saves_folder(&mine, std::slice::from_ref(&other)).unwrap();
        assert_eq!(found, mine.join("7952987A").join("saves").join("0009000000000001").join("scid"));
        std::fs::create_dir_all(&found).unwrap();
        assert_eq!(saves_folder(&mine, &[]).unwrap(), found);
    }

    #[test]
    fn a_swap_backs_up_checks_and_puts_the_chapter_in() {
        let t = tempfile::tempdir().unwrap();
        let lib = library_with_two(t.path());
        let saves = t.path().join("profile").join("scid");
        std::fs::create_dir_all(&saves).unwrap();
        let mine = fake_container(&saves, "SARC0015", "(Autosave) Mine", b"my own progress");
        let player = fake_container(&saves, "Player", "Player", b"my player");
        let settings = fake_container(&saves, "SettingsProfileSettings", "Settings", b"my settings");
        let chapter = find(&lib, "first one").unwrap();
        let backup = t.path().join("save-backups").join("20261202-101500");
        let done = swap(&chapter, &saves, &backup).unwrap();
        assert_eq!(done.backup.as_deref(), Some(backup.as_path()));
        assert_eq!(done.backed_up, 9, "three containers of a manifest and two blobs");
        let mut removed = done.removed.clone();
        removed.sort();
        assert_eq!(removed, ["Player", "SARC0015"]);
        assert_eq!(done.copied.len(), 2);
        // The backup holds the saves as they were; the chapter is in, the
        // other saves stay, the library is unchanged.
        assert!(backup.join("from.txt").exists());
        assert_eq!(std::fs::read(backup.join("saves").join(mine.file_name().unwrap()).join("v1").join("0")).unwrap(), b"my own progress");
        assert!(!mine.exists() && settings.exists());
        for s in &chapter.saves {
            same_tree(&s.dir, &saves.join(s.dir.file_name().unwrap())).unwrap();
        }
        assert_eq!(std::fs::read(player.join("v1").join("0")).unwrap(), b"player", "the chapter's Player replaced mine");
        assert!(!saves.with_file_name("scid.chapter-swap").exists());
        let listed: Vec<_> = xgamesave::listed_dirs(&saves).into_iter().map(|(_, l)| l.title).collect();
        assert!(listed.contains(&"Chapter One".to_owned()) && !listed.contains(&"(Autosave) Mine".to_owned()));
        // The same backup folder is never written twice.
        assert!(swap(&chapter, &saves, &backup).is_err());
    }

    #[test]
    fn an_empty_saves_folder_needs_no_backup_and_a_failed_swap_changes_nothing() {
        let t = tempfile::tempdir().unwrap();
        let lib = library_with_two(t.path());
        let saves = t.path().join("fresh").join("scid");
        let two = find(&lib, "two").unwrap();
        let done = swap(&two, &saves, &t.path().join("b1")).unwrap();
        assert_eq!((done.backup, done.backed_up), (None, 0));
        assert!(!t.path().join("b1").exists());
        // Left over from an unfinished swap: refused, nothing touched.
        let work = saves.with_file_name("scid.chapter-swap");
        std::fs::create_dir_all(&work).unwrap();
        let one = find(&lib, "first one").unwrap();
        let before = same_tree(&saves, &saves).unwrap();
        assert!(swap(&one, &saves, &t.path().join("b2")).is_err());
        assert_eq!(same_tree(&saves, &saves).unwrap(), before);
        assert!(!t.path().join("b2").exists());
        std::fs::remove_dir_all(&work).unwrap();
        // A chapter whose container went missing after listing: refused, the
        // saves are as they were.
        let gone = Chapter { saves: vec![Save { dir: t.path().join("missing~0"), ..one.saves[0].clone() }], ..one };
        let kept: Vec<_> = xgamesave::listed_dirs(&saves).into_iter().map(|(_, l)| l.name).collect();
        assert!(swap(&gone, &saves, &t.path().join("b3")).is_err());
        let now: Vec<_> = xgamesave::listed_dirs(&saves).into_iter().map(|(_, l)| l.name).collect();
        assert_eq!(kept, now);
        assert!(!work.exists());
    }

    #[test]
    fn copies_are_compared_byte_for_byte() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a");
        std::fs::create_dir_all(a.join("v1")).unwrap();
        std::fs::write(a.join("v1").join("0"), b"abc").unwrap();
        let b = t.path().join("b");
        assert_eq!(copy_tree(&a, &b).unwrap(), 1);
        assert_eq!(same_tree(&a, &b).unwrap(), 1);
        std::fs::write(b.join("v1").join("0"), b"abd").unwrap();
        assert!(same_tree(&a, &b).is_err());
        std::fs::write(b.join("v1").join("0"), b"abc").unwrap();
        std::fs::write(b.join("extra"), b"").unwrap();
        assert!(same_tree(&a, &b).is_err());
        assert!(copy_tree(&a, &b).is_err(), "never into a folder that is there");
    }

    #[test]
    fn folder_names_travel_on_one_line() {
        for name in ["two", "Chapter 2: the house", "50% done", "Kapitel \u{e4}"] {
            assert_eq!(decode(&encode(name)).as_deref(), Some(name));
            assert!(encode(name).bytes().all(|b| (0x20..0x7F).contains(&b)));
        }
    }
}
