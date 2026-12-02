//! The Esc panel (`VICTORY_ESC_PANEL`, off by default): foxhound's own small
//! menu on the picture, beside the title's pause menu. It offers **Quit game**
//! (the clean way out, as the window's close button, Alt+F4 and the launcher's
//! F1 → Quit take: `lifecycle::end_title`) and **Chapter select**, a list of
//! the save containers in the profile's saves folder by name and date, copied-in
//! ones included. foxhound cannot make the title load a save; choosing one says
//! to load it from the title's own load menu.
//!
//! With `VICTORY_CHAPTERS=1` as well (off by default), **Play a chapter** lists
//! the chapter library (`crate::chapters`). Picking one asks first, then tells
//! the launcher on standard output (`victory-chapter <folder>`) and ends the
//! title the same clean way; the launcher backs up the "Chapters" profile's
//! saves, copies the chapter in and starts the game again on that profile.
//! Without the launcher (`VICTORY_LAUNCHER_KEYS` unset) the page says so and
//! offers no Yes.
//!
//! - `VICTORY_ESC_PANEL=1`: F6, or View and Menu pressed together on a pad,
//!   opens and closes the panel. Besides, when foxhound guesses that the
//!   title's pause menu opened (below), a one-line hint is shown beside it.
//! - `VICTORY_ESC_PANEL=key`: the keys only, no hint. The guess is still
//!   logged, so a session can tell how well it works.
//!
//! While the panel is open it has the controller and the keyboard: the title
//! sees no buttons, keys or mouse (its pause menu stays as it was). Up and
//! down (D-pad, left stick, arrows, W/S) move, A (Enter, Space) chooses, B
//! (Backspace), Menu (Esc) or F6 closes; input held at closing is kept from
//! the title until it is let go.
//!
//! The guess at the title's pause menu: nothing the title calls says that it
//! paused, so the panel looks at what it draws. In the logs of this PC the
//! title's front-end menus run 1–11 draws a frame and play hundreds (470 run on
//! the host a frame, over 4,096 frames of play). A Menu press (Esc or the pad's Menu)
//! while the title draws at least [`SCENE_DRAWS`] a frame, then a fall below a
//! quarter of that within 2.5 s, counts as its pause menu opening; draws back
//! above 60 % of the level before (twice in a row) as it closing. Each press
//! is logged with the numbers, opened or not. If the pause menu keeps drawing
//! the world, the guess never fires and the keys are the way in.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use super::xgamesave::{self, Listed};
use crate::chapters::{self, Chapter};

/// The least draws a frame that count as the title showing its world.
const SCENE_DRAWS: f64 = 60.0;
/// A fall to below this share of the level before the press: the menu opened.
const DROP: f64 = 0.25;
/// Back above this share of it: closed.
const BACK: f64 = 0.6;
/// How long after a press the fall may come.
const WITHIN: Duration = Duration::from_millis(2500);
/// How often the draw counters are read, and how many readings are kept.
const SAMPLE: Duration = Duration::from_millis(250);
const KEPT: usize = 24;
/// Saves shown at once on the list.
const ROWS: usize = 8;
/// Characters in a line of the box (`victory_gpu`'s text box).
const WIDTH: usize = 40;
/// F6.
const HOTKEY: u8 = 0x75;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    /// The keys only.
    Key,
    /// The keys, and a hint when the title's pause menu seems open.
    Auto,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let text = std::env::var("VICTORY_ESC_PANEL").unwrap_or_default();
        let mode = match text.trim().to_ascii_lowercase().as_str() {
            "" | "0" => Mode::Off,
            "key" | "keys" => Mode::Key,
            _ => Mode::Auto,
        };
        if mode != Mode::Off {
            tracing::info!(
                ?mode,
                "VICTORY_ESC_PANEL: F6, or View and Menu together on a pad, opens foxhound's panel (Quit game, Chapter select)"
            );
        }
        mode
    })
}

/// Whether the panel is switched on.
pub(crate) fn on() -> bool {
    mode() != Mode::Off
}

/// The buttons the panel reads, from the pads and the keyboard's stand-in
/// pad together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pad {
    pub(crate) menu: bool,
    pub(crate) view: bool,
    pub(crate) a: bool,
    pub(crate) b: bool,
    pub(crate) up: bool,
    pub(crate) down: bool,
}

impl Pad {
    fn any(self) -> bool {
        self.menu || self.view || self.a || self.b || self.up || self.down
    }
}

/// What the guess at the title's pause menu saw.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    /// A Menu press, then the draws fell: (level before, level now).
    Opened(f64, f64),
    /// A Menu press, and no fall within [`WITHIN`].
    NoFall(f64, f64),
    /// A Menu press while the title drew too little to tell (a front-end menu).
    TooFew(f64),
    /// The draws came back.
    Closed(f64, f64),
}

/// The guess at the title's pause menu, from Menu presses and the title's
/// draws a frame.
#[derive(Default)]
struct Guess {
    /// Readings: when, presents and draws since the start.
    readings: VecDeque<(Instant, u64, u64)>,
    /// A Menu press waiting for the fall: when, and the level before it.
    asked: Option<(Instant, f64)>,
    /// The pause menu seems open: the level before it, and readings above
    /// [`BACK`] in a row.
    open: Option<(f64, u32)>,
}

impl Guess {
    /// Draws a frame between the newest reading and the one `back` before it.
    fn rate(&self, back: usize) -> Option<f64> {
        let n = self.readings.len();
        let (_, p1, d1) = *self.readings.get(n.checked_sub(1)?)?;
        let (_, p0, d0) = *self.readings.get(n.checked_sub(1 + back)?)?;
        (p1 > p0).then(|| (d1 - d0) as f64 / (p1 - p0) as f64)
    }

    /// A Menu press at `now`.
    fn pressed(&mut self, now: Instant) -> Option<Seen> {
        if self.open.is_some() {
            return None;
        }
        // The last second.
        let before = self.rate(4).or_else(|| self.rate(1))?;
        if before < SCENE_DRAWS {
            return Some(Seen::TooFew(before));
        }
        self.asked = Some((now, before));
        None
    }

    /// A reading of the counters at `now`.
    fn read(&mut self, now: Instant, presents: u64, draws: u64) -> Option<Seen> {
        if self.readings.len() == KEPT {
            self.readings.pop_front();
        }
        self.readings.push_back((now, presents, draws));
        // The last half second; nothing presented, nothing to tell.
        let recent = self.rate(2)?;
        if let Some((before, high)) = self.open {
            let high = if recent >= before * BACK { high + 1 } else { 0 };
            self.open = Some((before, high));
            if high >= 2 {
                self.open = None;
                return Some(Seen::Closed(before, recent));
            }
            return None;
        }
        let (at, before) = self.asked?;
        if recent < before * DROP {
            self.asked = None;
            self.open = Some((before, 0));
            return Some(Seen::Opened(before, recent));
        }
        if now.duration_since(at) > WITHIN {
            self.asked = None;
            return Some(Seen::NoFall(before, recent));
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Main,
    Quit,
    Saves,
    /// A save of the list, by its place.
    Save(usize),
    Quitting,
    /// The chapter library (`VICTORY_CHAPTERS`).
    Chapters,
    /// A chapter of it, by its place: Yes or No.
    Chapter(usize),
}

/// The main page's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Back,
    Saves,
    Chapters,
    Quit,
}

impl Item {
    fn text(self) -> &'static str {
        match self {
            Item::Back => "BACK TO THE GAME",
            Item::Saves => "CHAPTER SELECT (SAVES)",
            Item::Chapters => "PLAY A CHAPTER (LIBRARY)",
            Item::Quit => "QUIT GAME",
        }
    }
}

/// What a poll asks of the caller.
#[derive(Debug, Default, PartialEq)]
struct Outcome {
    /// Keep this poll's input from the title.
    swallow: bool,
    /// End the title, cleanly.
    quit: bool,
    /// Ask the launcher for this chapter (its folder), then end the title.
    chapter: Option<String>,
}

/// The panel's state.
struct Panel {
    mode: Mode,
    focused: bool,
    page: Page,
    cursor: usize,
    /// Input is kept from the title until everything is let go.
    hold: bool,
    was: Pad,
    hotkey_was: bool,
    guess: Guess,
    last_read: Option<Instant>,
    /// The saves folder and its saves, read when the list opens.
    saves: Option<(String, Vec<Listed>)>,
    /// The chapter page is offered (`VICTORY_CHAPTERS`).
    chapters_on: bool,
    /// The launcher started the title and can swap chapters.
    launcher: bool,
    /// The chapter library, read when its page opens.
    chapters: Vec<Chapter>,
}

impl Panel {
    fn new(mode: Mode) -> Panel {
        Panel {
            mode,
            focused: false,
            page: Page::Main,
            cursor: 0,
            hold: false,
            was: Pad::default(),
            hotkey_was: false,
            guess: Guess::default(),
            last_read: None,
            saves: None,
            chapters_on: false,
            launcher: false,
            chapters: Vec::new(),
        }
    }

    /// The main page's choices.
    fn items(&self) -> Vec<Item> {
        let mut items = vec![Item::Back, Item::Saves];
        if self.chapters_on {
            items.push(Item::Chapters);
        }
        items.push(Item::Quit);
        items
    }

    /// The main page with the cursor on `item`.
    fn to_main(&self, item: Item) -> (Page, usize) {
        (Page::Main, self.items().iter().position(|&i| i == item).unwrap_or(0))
    }

    /// One poll of the input: `pad` and whether F6 is down, at `now`;
    /// `counts` the title's presents and draws so far.
    fn poll(&mut self, pad: Pad, hotkey: bool, now: Instant, counts: (u64, u64)) -> Outcome {
        let pressed = |now: bool, was: bool| now && !was;
        let was = std::mem::replace(&mut self.was, pad);
        let hotkey_pressed = pressed(hotkey, std::mem::replace(&mut self.hotkey_was, hotkey));
        let chord = pad.view && pad.menu && !(was.view && was.menu);
        let mut out = Outcome::default();
        if self.last_read.is_none_or(|t| now.duration_since(t) >= SAMPLE) {
            self.last_read = Some(now);
            if let Some(seen) = self.guess.read(now, counts.0, counts.1) {
                log(seen);
            }
        }
        if !self.focused {
            if hotkey_pressed || chord {
                self.open();
                out.swallow = true;
                return out;
            }
            if pressed(pad.menu, was.menu)
                && let Some(seen) = self.guess.pressed(now)
            {
                log(seen);
            }
            if self.hold {
                self.hold = pad.any() || hotkey;
            }
            out.swallow = self.hold;
            return out;
        }
        out.swallow = true;
        if self.page == Page::Quitting {
            return out;
        }
        let back = pressed(pad.b, was.b) || pressed(pad.menu, was.menu) && !pad.view;
        if hotkey_pressed || chord || back && self.page == Page::Main {
            self.close();
            return out;
        }
        let rows = self.rows();
        if pressed(pad.up, was.up) && rows > 0 {
            self.cursor = (self.cursor + rows - 1) % rows;
        }
        if pressed(pad.down, was.down) && rows > 0 {
            self.cursor = (self.cursor + 1) % rows;
        }
        if back {
            (self.page, self.cursor) = match self.page {
                Page::Save(i) => (Page::Saves, i),
                Page::Saves => self.to_main(Item::Saves),
                Page::Chapter(i) => (Page::Chapters, i),
                Page::Chapters => self.to_main(Item::Chapters),
                _ => self.to_main(Item::Quit),
            };
            return out;
        }
        if !pressed(pad.a, was.a) {
            return out;
        }
        match (self.page, self.cursor) {
            (Page::Main, i) => match self.items().get(i) {
                Some(Item::Back) | None => self.close(),
                Some(Item::Saves) => {
                    self.saves = Some(saves());
                    (self.page, self.cursor) = (Page::Saves, 0);
                }
                Some(Item::Chapters) => {
                    self.chapters = library();
                    (self.page, self.cursor) = (Page::Chapters, 0);
                }
                Some(Item::Quit) => (self.page, self.cursor) = (Page::Quit, 0),
            },
            (Page::Quit, 1) => {
                self.page = Page::Quitting;
                out.quit = true;
            }
            (Page::Quit, _) => (self.page, self.cursor) = self.to_main(Item::Quit),
            (Page::Saves, i) if i < rows => self.page = Page::Save(i),
            (Page::Chapters, i) if i < rows => (self.page, self.cursor) = (Page::Chapter(i), 0),
            (Page::Chapter(i), 1) if self.launcher && i < self.chapters.len() => {
                self.page = Page::Quitting;
                out.chapter = Some(self.chapters[i].folder.clone());
                out.quit = true;
            }
            (Page::Chapter(i), _) => (self.page, self.cursor) = (Page::Chapters, i),
            _ => {}
        }
        out
    }

    fn open(&mut self) {
        (self.focused, self.page, self.cursor) = (true, Page::Main, 0);
        tracing::info!("the Esc panel opened");
    }

    fn close(&mut self) {
        (self.focused, self.hold) = (false, true);
        tracing::info!("the Esc panel closed");
    }

    /// Choices on the page.
    fn rows(&self) -> usize {
        match self.page {
            Page::Main => self.items().len(),
            Page::Quit => 2,
            Page::Saves => self.saves.as_ref().map_or(0, |(_, s)| s.len()),
            Page::Chapters => self.chapters.len(),
            Page::Chapter(_) if self.launcher => 2,
            Page::Chapter(_) => 1,
            Page::Save(_) | Page::Quitting => 0,
        }
    }

    /// The box's lines; none while closed and nothing to hint.
    fn lines(&self, now: SystemTime) -> Vec<String> {
        if !self.focused {
            if self.mode == Mode::Auto && self.guess.open.is_some() {
                return vec!["FOXHOUND MENU: F6 OR VIEW+MENU".into()];
            }
            return Vec::new();
        }
        let choice = |i: usize, text: &str| format!("{} {text}", if i == self.cursor { '>' } else { ' ' });
        let mut out: Vec<String> = Vec::new();
        match self.page {
            Page::Main => {
                out.extend(["FOXHOUND".into(), String::new()]);
                out.extend(self.items().iter().enumerate().map(|(i, t)| choice(i, t.text())));
                out.extend([String::new(), "A/ENTER: CHOOSE  B/ESC: CLOSE".into()]);
            }
            Page::Quit => {
                out.extend(["QUIT THE GAME?".into(), "PROGRESS SINCE THE GAME'S LAST SAVE".into()]);
                out.extend(["IS LOST.".into(), String::new(), choice(0, "NO"), choice(1, "YES, QUIT")]);
            }
            Page::Quitting => out.push("QUITTING...".into()),
            Page::Chapters if self.chapters.is_empty() => out.extend(NO_CHAPTERS.iter().map(|&l| l.to_owned())),
            Page::Chapters => {
                out.push(format!("PLAY A CHAPTER: {}", self.chapters.len()));
                let first = self.cursor.saturating_sub(ROWS - 1).min(self.chapters.len().saturating_sub(ROWS));
                for (i, c) in self.chapters.iter().enumerate().skip(first).take(ROWS) {
                    out.push(choice(i, &c.name));
                }
                out.extend([String::new(), "A: CHOOSE  B: BACK".into()]);
            }
            Page::Chapter(i) => {
                if let Some(c) = self.chapters.get(i) {
                    out.push(c.name.clone());
                    if let Some(story) = c.saves.iter().find(|s| s.name.starts_with("SARC")).or(c.saves.first()) {
                        out.push(format!("SAVE: {}", story.title));
                    }
                    out.push(String::new());
                    if self.launcher {
                        out.extend(CHAPTER_HELP.iter().map(|&l| l.to_owned()));
                        out.extend([String::new(), choice(0, "NO"), choice(1, "YES, PLAY THIS CHAPTER")]);
                    } else {
                        out.extend(["THIS NEEDS THE LAUNCHER: START THE".into(), "GAME FROM FOXHOUND.EXE.".into()]);
                        out.extend([String::new(), choice(0, "BACK")]);
                    }
                }
            }
            Page::Saves => match &self.saves {
                Some((_, saves)) if !saves.is_empty() => {
                    out.push(format!("CHAPTER SELECT: {} SAVES", saves.len()));
                    let first = self.cursor.saturating_sub(ROWS - 1).min(saves.len().saturating_sub(ROWS));
                    for (i, s) in saves.iter().enumerate().skip(first).take(ROWS) {
                        let mark = if s.copied_in { "+" } else { "" };
                        out.push(choice(i, &format!("{} {mark}{}", when(s.written, now), s.title)));
                    }
                    if saves.iter().any(|s| s.copied_in) {
                        out.push("+ COPIED IN, NOT YET SEEN BY THE GAME".into());
                    }
                    out.extend([String::new(), "A: CHOOSE  B: BACK".into()]);
                }
                _ => out.extend([
                    "CHAPTER SELECT".into(),
                    String::new(),
                    "NO SAVES YET, OR THE GAME HAS NOT".into(),
                    "OPENED ITS SAVES FOLDER YET.".into(),
                    String::new(),
                    "B: BACK".into(),
                ]),
            },
            Page::Save(i) => {
                if let Some(s) = self.saves.as_ref().and_then(|(_, s)| s.get(i)) {
                    out.push(s.title.clone());
                    out.push(format!("SLOT {}, {}", s.name, when(s.written, now)));
                    out.push(String::new());
                    out.extend(LOAD_HELP.iter().map(|&l| l.to_owned()));
                    if s.copied_in {
                        out.extend([String::new(), "COPIED IN: THE GAME LISTS IT ONCE".into()]);
                        out.push("IT OPENS ITS SAVES AGAIN (A RESTART).".into());
                    }
                    out.extend([String::new(), "B: BACK".into()]);
                }
            }
        }
        out.into_iter().map(|l| fit(&l)).collect()
    }
}

/// What picking a chapter does.
const CHAPTER_HELP: [&str; 7] = [
    "THE GAME QUITS. THE LAUNCHER BACKS UP",
    "THE CHAPTERS PROFILE'S SAVES, COPIES",
    "THIS CHAPTER IN AND STARTS THE GAME",
    "AGAIN ON THAT PROFILE: LOAD IT FROM",
    "THE GAME'S LOAD MENU. YOUR PROFILE'S",
    "SAVES ARE NOT TOUCHED. PROGRESS SINCE",
    "THE LAST SAVE HERE IS LOST.",
];

/// The chapter page with nothing in the library.
const NO_CHAPTERS: [&str; 8] = [
    "PLAY A CHAPTER",
    "",
    "NO CHAPTERS YET. PUT A CHAPTER'S SAVE",
    "FOLDERS (SARC...~...) IN A FOLDER OF",
    "ITS OWN IN FOXHOUND'S CHAPTERS FOLDER",
    "(THE LAUNCHER'S CHAPTERS BUTTON).",
    "",
    "B: BACK",
];

/// What a chosen save says: the title has to load it.
const LOAD_HELP: [&str; 4] = [
    "FOXHOUND CANNOT LOAD A SAVE ITSELF.",
    "TO PLAY IT: CLOSE THIS PANEL, OPEN",
    "THE GAME'S OWN LOAD MENU AND PICK",
    "THIS NAME THERE.",
];

/// A line as the box shows it: capitals of plain ASCII, cut to its width.
fn fit(line: &str) -> String {
    line.chars()
        .map(|c| if c.is_ascii() && !c.is_ascii_control() { c.to_ascii_uppercase() } else { '?' })
        .take(WIDTH)
        .collect()
}

fn log(seen: Seen) {
    match seen {
        Seen::Opened(before, now) => tracing::info!(
            draws_before = before as u64,
            draws_now = now as u64,
            "Esc panel: a Menu press, then the title's draws a frame fell: its pause menu looks open"
        ),
        Seen::NoFall(before, now) => tracing::info!(
            draws_before = before as u64,
            draws_now = now as u64,
            "Esc panel: a Menu press, but the title's draws a frame did not fall: no pause menu seen"
        ),
        Seen::TooFew(before) => tracing::debug!(
            draws_before = before,
            "Esc panel: a Menu press while the title draws too little to tell (a front-end menu)"
        ),
        Seen::Closed(before, now) => tracing::info!(
            draws_before = before as u64,
            draws_now = now as u64,
            "Esc panel: the title's draws a frame came back: its pause menu looks closed"
        ),
    }
}

/// The saves folder and its saves; the folder is logged.
fn saves() -> (String, Vec<Listed>) {
    let Some((root, mut saves)) = xgamesave::listed() else {
        tracing::info!("Esc panel: the title has not opened its saves yet");
        return (String::new(), Vec::new());
    };
    // Story saves (`SARC…`) only, unless there are none.
    if saves.iter().any(|s| s.name.starts_with("SARC")) {
        saves.retain(|s| s.name.starts_with("SARC"));
    }
    tracing::info!(folder = %root.display(), saves = saves.len(), "Esc panel: the saves listed (copy a save's folder here, whole, to see it)");
    (root.display().to_string(), saves)
}

/// The chapter library, logged.
fn library() -> Vec<Chapter> {
    let Some(dir) = chapters::library_dir() else {
        return Vec::new();
    };
    let found = chapters::library(&dir);
    tracing::info!(folder = %dir.display(), chapters = found.len(), "Esc panel: the chapter library listed");
    found
}

/// Tells the launcher which chapter to put in once the title has ended.
fn ask_launcher(folder: &str) {
    use std::io::Write;
    tracing::info!(chapter = folder, "the Esc panel's Play a chapter: the launcher is asked for it");
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "victory-chapter {}", chapters::encode(folder));
    let _ = out.flush();
}

/// A save's time as `MM-DD HH:MM`, local time; the year too when it is not
/// this one.
fn when(written: Option<SystemTime>, now: SystemTime) -> String {
    let Some(written) = written else {
        return "??-?? ??:??".into();
    };
    let local = |t: SystemTime| {
        let secs = t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        civil(secs + local_offset(secs))
    };
    let (year, month, day, hour, minute) = local(written);
    let this_year = local(now).0;
    if year == this_year {
        format!("{month:02}-{day:02} {hour:02}:{minute:02}")
    } else {
        format!("{year}-{month:02}-{day:02}")
    }
}

/// Unix seconds to (year, month, day, hour, minute) of the proleptic Gregorian
/// calendar (days to civil date, after Howard Hinnant).
fn civil(secs: i64) -> (i64, u32, u32, u32, u32) {
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, (rest / 3600) as u32, (rest % 3600 / 60) as u32)
}

/// Seconds the local time is ahead of UTC at unix time `secs`.
#[cfg(windows)]
fn local_offset(secs: i64) -> i64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
    let ticks = (secs + 11_644_473_600) as u64 * 10_000_000;
    let utc = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut local = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    // SAFETY: two file times of their size.
    if unsafe { FileTimeToLocalFileTime(&utc, &mut local) } == 0 {
        return 0;
    }
    let local = u64::from(local.dwHighDateTime) << 32 | u64::from(local.dwLowDateTime);
    (local as i64 - ticks as i64) / 10_000_000
}

#[cfg(not(windows))]
fn local_offset(_: i64) -> i64 {
    0
}

/// One poll of the title's input (`gameinput`): the panel's turn. Whether
/// the title is to see none of this poll's input.
pub(crate) fn poll(pad: Pad, hotkey: bool) -> bool {
    static PANEL: Mutex<Option<Panel>> = Mutex::new(None);
    static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut panel = PANEL.lock().unwrap_or_else(|e| e.into_inner());
    let panel = panel.get_or_insert_with(|| {
        let mut p = Panel::new(mode());
        p.chapters_on = chapters::on();
        p.launcher = std::env::var_os("VICTORY_LAUNCHER_KEYS").is_some_and(|v| v == "1");
        p
    });
    let out = panel.poll(pad, hotkey, Instant::now(), victory_gpu::overlay::presents_and_draws());
    let lines = panel.lines(SystemTime::now());
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if *shown != lines {
        if lines.is_empty() {
            victory_gpu::overlay::hide();
        } else {
            victory_gpu::overlay::show(lines.clone());
        }
        *shown = lines;
    }
    if let Some(folder) = &out.chapter {
        ask_launcher(folder);
    }
    if out.quit {
        #[cfg(windows)]
        super::lifecycle::end_title(
            if out.chapter.is_some() { "the Esc panel's Play a chapter" } else { "the Esc panel's Quit game" },
            Box::new(|| {}),
        );
    }
    out.swallow
}

/// Whether `keys` (virtual keys held) hold the panel's key.
pub(crate) fn hotkey(keys: impl IntoIterator<Item = u8>) -> bool {
    keys.into_iter().any(|k| k == HOTKEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(p: &mut Panel, pad: Pad, at: Instant) -> Outcome {
        let out = p.poll(pad, false, at, (0, 0));
        p.poll(Pad::default(), false, at, (0, 0));
        out
    }

    #[test]
    fn the_keys_open_it_and_it_takes_the_input_until_let_go() {
        let t = Instant::now();
        let mut p = Panel::new(Mode::Key);
        assert!(!p.poll(Pad::default(), false, t, (0, 0)).swallow);
        assert!(p.lines(SystemTime::now()).is_empty());
        assert!(p.poll(Pad::default(), true, t, (0, 0)).swallow, "F6 opens");
        assert!(p.focused && p.lines(SystemTime::now())[0] == "FOXHOUND");
        assert!(p.poll(Pad { up: true, ..Pad::default() }, false, t, (0, 0)).swallow);
        assert_eq!(p.cursor, 2, "up from the first goes round to the last");
        // B closes; while B is held the title still sees nothing.
        assert!(p.poll(Pad { b: true, ..Pad::default() }, false, t, (0, 0)).swallow);
        assert!(!p.focused);
        assert!(p.poll(Pad { b: true, ..Pad::default() }, false, t, (0, 0)).swallow);
        assert!(!p.poll(Pad::default(), false, t, (0, 0)).swallow);
        // View and Menu together open it as well.
        assert!(p.poll(Pad { view: true, menu: true, ..Pad::default() }, false, t, (0, 0)).swallow);
        assert!(p.focused);
    }

    #[test]
    fn quit_asks_first() {
        let t = Instant::now();
        let mut p = Panel::new(Mode::Key);
        p.poll(Pad::default(), true, t, (0, 0));
        for _ in 0..2 {
            press(&mut p, Pad { down: true, ..Pad::default() }, t);
        }
        assert!(!press(&mut p, Pad { a: true, ..Pad::default() }, t).quit);
        assert_eq!(p.page, Page::Quit);
        assert!(!press(&mut p, Pad { a: true, ..Pad::default() }, t).quit, "No is first");
        assert_eq!(p.page, Page::Main);
        press(&mut p, Pad { a: true, ..Pad::default() }, t);
        press(&mut p, Pad { down: true, ..Pad::default() }, t);
        assert!(press(&mut p, Pad { a: true, ..Pad::default() }, t).quit);
        assert_eq!(p.lines(SystemTime::now()), ["QUITTING..."]);
    }

    #[test]
    fn a_save_chosen_says_to_load_it_in_the_game() {
        let t = Instant::now();
        let mut p = Panel::new(Mode::Key);
        p.poll(Pad::default(), true, t, (0, 0));
        let save = |name: &str, title: &str, copied_in| Listed {
            name: name.into(),
            title: title.into(),
            written: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
            copied_in,
        };
        p.saves = Some((String::new(), vec![save("SARC0015", "(Autosave) Prologue", false), save("SARC0002", "Mine", true)]));
        (p.page, p.cursor) = (Page::Saves, 0);
        let lines = p.lines(SystemTime::now());
        assert!(lines[1].starts_with("> ") && lines[1].ends_with("(AUTOSAVE) PROLOGUE"), "{lines:?}");
        assert!(lines[2].ends_with("+MINE"));
        assert!(lines.iter().all(|l| l.len() <= WIDTH));
        press(&mut p, Pad { down: true, ..Pad::default() }, t);
        press(&mut p, Pad { a: true, ..Pad::default() }, t);
        assert_eq!(p.page, Page::Save(1));
        let lines = p.lines(SystemTime::now());
        assert!(lines.iter().any(|l| l == LOAD_HELP[2]) && lines.iter().any(|l| l.starts_with("COPIED IN")));
        press(&mut p, Pad { b: true, ..Pad::default() }, t);
        assert_eq!((p.page, p.cursor), (Page::Saves, 1));
        press(&mut p, Pad { b: true, ..Pad::default() }, t);
        press(&mut p, Pad { b: true, ..Pad::default() }, t);
        assert!(!p.focused);
    }

    #[test]
    fn a_chapter_asks_first_and_then_the_launcher() {
        let t = Instant::now();
        let chapter = |folder: &str| Chapter {
            dir: folder.into(),
            folder: folder.into(),
            name: folder.into(),
            order: None,
            saves: vec![chapters::Save { dir: folder.into(), name: "SARC0003".into(), title: "Chapter Two".into(), written: None }],
        };
        // Off: the main page as before.
        let mut p = Panel::new(Mode::Key);
        assert_eq!(p.items(), [Item::Back, Item::Saves, Item::Quit]);
        p.chapters_on = true;
        p.launcher = true;
        p.poll(Pad::default(), true, t, (0, 0));
        assert_eq!(p.rows(), 4);
        (p.page, p.cursor) = (Page::Chapters, 0);
        p.chapters = vec![chapter("one"), chapter("two")];
        press(&mut p, Pad { down: true, ..Pad::default() }, t);
        assert!(press(&mut p, Pad { a: true, ..Pad::default() }, t).chapter.is_none());
        assert_eq!((p.page, p.cursor), (Page::Chapter(1), 0));
        assert!(p.lines(SystemTime::now()).iter().any(|l| l == "SAVE: CHAPTER TWO"));
        // No is first; it goes back to the list.
        assert!(press(&mut p, Pad { a: true, ..Pad::default() }, t).chapter.is_none());
        assert_eq!((p.page, p.cursor), (Page::Chapters, 1));
        press(&mut p, Pad { a: true, ..Pad::default() }, t);
        press(&mut p, Pad { down: true, ..Pad::default() }, t);
        let out = press(&mut p, Pad { a: true, ..Pad::default() }, t);
        assert_eq!(out.chapter.as_deref(), Some("two"));
        assert!(out.quit && p.page == Page::Quitting);
        // Without the launcher there is no Yes.
        let mut p = Panel::new(Mode::Key);
        (p.chapters_on, p.focused, p.page, p.cursor) = (true, true, Page::Chapter(0), 0);
        p.chapters = vec![chapter("one")];
        assert_eq!(p.rows(), 1);
        press(&mut p, Pad { down: true, ..Pad::default() }, t);
        let out = press(&mut p, Pad { a: true, ..Pad::default() }, t);
        assert!(out.chapter.is_none() && !out.quit);
        assert_eq!(p.page, Page::Chapters);
        // B from the list goes back to its line on the main page.
        press(&mut p, Pad { b: true, ..Pad::default() }, t);
        assert_eq!((p.page, p.cursor), (Page::Main, 2));
        assert!(p.lines(SystemTime::now()).iter().all(|l| l.len() <= WIDTH));
        assert!(CHAPTER_HELP.iter().chain(NO_CHAPTERS.iter()).all(|l| l.len() <= WIDTH && fit(l) == *l));
    }

    /// Readings every 250 ms at `draws` a frame, two frames each.
    fn feed(g: &mut Guess, t: &mut Instant, frames: &mut u64, draws: &mut u64, rate: u64, n: usize) -> Vec<Seen> {
        let mut seen = Vec::new();
        for _ in 0..n {
            *t += SAMPLE;
            *frames += 2;
            *draws += 2 * rate;
            seen.extend(g.read(*t, *frames, *draws));
        }
        seen
    }

    #[test]
    fn a_menu_press_then_a_fall_in_draws_is_the_pause_menu() {
        let (mut g, mut t, mut f, mut d) = (Guess::default(), Instant::now(), 0, 0);
        assert!(feed(&mut g, &mut t, &mut f, &mut d, 400, 8).is_empty());
        assert_eq!(g.pressed(t), None);
        let seen = feed(&mut g, &mut t, &mut f, &mut d, 20, 3);
        assert!(matches!(seen[..], [Seen::Opened(b, n)] if b == 400.0 && n == 20.0), "{seen:?}");
        // Back to play: closed after two readings above 60 %.
        let seen = feed(&mut g, &mut t, &mut f, &mut d, 380, 4);
        assert!(matches!(seen[..], [Seen::Closed(..)]), "{seen:?}");
        // A press with no fall is told too.
        g.pressed(t);
        let seen = feed(&mut g, &mut t, &mut f, &mut d, 390, 12);
        assert!(matches!(seen[..], [Seen::NoFall(..)]), "{seen:?}");
        // A press in a front-end menu tells nothing.
        let mut g = Guess::default();
        feed(&mut g, &mut t, &mut f, &mut d, 5, 8);
        assert!(matches!(g.pressed(t), Some(Seen::TooFew(_))));
    }

    #[test]
    fn the_hint_shows_only_when_asked_for() {
        let mut p = Panel::new(Mode::Auto);
        p.guess.open = Some((400.0, 0));
        assert_eq!(p.lines(SystemTime::now()).len(), 1);
        p.mode = Mode::Key;
        assert!(p.lines(SystemTime::now()).is_empty());
    }

    #[test]
    fn dates_are_civil() {
        assert_eq!(civil(0), (1970, 1, 1, 0, 0));
        assert_eq!(civil(1_796_178_840), (2026, 12, 2, 2, 34));
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0));
        assert_eq!(fit("ab\u{e9}c"), "AB?C");
        assert_eq!(fit(&"x".repeat(60)).len(), WIDTH);
    }
}
