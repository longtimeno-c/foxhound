//! The title's startup intro movie skipped (`VICTORY_SKIP_INTRO`), after
//! ReVIctory 925ac0a (zeex64), `crates/victory-hle/src/bink.rs`.
//!
//! The title's own Bink DLL stays loaded and opens every movie as before.
//! A movie that is skipped has its first frame decoded by the title's own
//! call (so what the title draws over it has a picture under it) and is then
//! put on its last frame, decoding nothing more, so the title's own
//! end-of-movie check ends it at once.
//!
//! - unset or `0`: off; the imports are bound as before.
//! - `1` or `intro`: the first full-screen (3840 wide) movie that does not
//!   loop is skipped, once a run. In-game cutscenes (2560x1440), the world's
//!   TVs and phone calls (1920x1080) and looping menu backgrounds play.
//! - `log`: nothing is skipped, but every movie is logged when the title
//!   first plays it and when it closes it, with how long it was open: what
//!   the start screens show and for how long.
//!
//! Only with the stock Bink DLL ([`SkipIntro::new`]'s `stock`): the movie
//! structure read here is that DLL's.
//!
//! Only the exports a player loop calls on an open movie are wrapped; they
//! all take the movie first and at most three integer or pointer arguments,
//! so a wrapper passes all four argument registers on unchanged. Opening,
//! frame buffers, sound and the decoding threads go straight to the DLL.
//! Each movie is looked at once, on the first of these calls for it, when
//! its looping flag is final (`BinkSetWillLoop` may change it after opening).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::time::Instant;

use victory_loader::{ImportResolver, Provenance, Resolution};
use victory_pe::ImportSymbol;

/// What is done with the title's movies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Off,
    /// Every movie plays and is logged.
    Log,
    /// The first full-screen movie that plays once is skipped.
    Intro,
}

/// `VICTORY_SKIP_INTRO`: unset, `0` off; `1`/`intro`; `log`.
pub fn parse_mode(value: Option<&str>) -> Mode {
    let Some(value) = value else {
        return Mode::Off;
    };
    match value.trim() {
        "" | "0" => Mode::Off,
        "1" => Mode::Intro,
        v if v.eq_ignore_ascii_case("intro") => Mode::Intro,
        v if v.eq_ignore_ascii_case("log") => Mode::Log,
        v => {
            tracing::warn!(
                value = v,
                "VICTORY_SKIP_INTRO: expected 1, intro or log; nothing skipped"
            );
            Mode::Off
        }
    }
}

/// The asked-for mode (`VICTORY_SKIP_INTRO`).
pub fn asked() -> Mode {
    parse_mode(std::env::var("VICTORY_SKIP_INTRO").ok().as_deref())
}

/// The start of the player's movie structure (`HBINK` points at it).
#[repr(C)]
#[allow(dead_code)] // the layout; not every field is read
struct Movie {
    width: u32,
    height: u32,
    frames: u32,
    /// The frame shown now, from 1.
    frame_num: u32,
    last_frame_num: u32,
    frame_rate: u32,
    frame_rate_div: u32,
    read_error: u32,
    open_flags: u32,
}
const _: () = assert!(std::mem::offset_of!(Movie, open_flags) == 0x20);

/// `open_flags`: the movie starts over after its last frame.
const WILL_LOOP: u32 = 0x80;

/// The narrowest movie skipped: the title's starting intro is 3840x2160.
const SKIP_WIDTH: u32 = 3840;

/// The wrapped exports, in the order of [`WRAPPERS`].
const NAMES: [&str; 9] = [
    "BinkClose",
    "BinkWait",
    "BinkShouldSkip",
    "BinkDoFrame",
    "BinkDoFrameAsync",
    "BinkDoFrameAsyncMulti",
    "BinkDoFrameAsyncWait",
    "BinkNextFrame",
    "BinkGoto",
];
const CLOSE: usize = 0;
const DO_FRAME: usize = 3;
const DO_FRAME_ASYNC: usize = 4;
const DO_FRAME_ASYNC_MULTI: usize = 5;
const DO_FRAME_ASYNC_WAIT: usize = 6;

type Export = extern "system" fn(*mut Movie, usize, usize, usize) -> usize;

const WRAPPERS: [Export; 9] = [
    close,
    wait,
    should_skip,
    do_frame,
    do_frame_async,
    do_frame_async_multi,
    do_frame_async_wait,
    next_frame,
    goto,
];

/// The DLL's own address of each wrapped export (0 until bound).
static ORIGINALS: [AtomicUsize; 9] = [const { AtomicUsize::new(0) }; 9];
/// The [`Mode`] the wrappers were bound with.
static MODE: AtomicU8 = AtomicU8::new(Mode::Off as u8);
/// Open movies seen so far.
static MOVIES: Mutex<Option<HashMap<usize, Seen>>> = Mutex::new(None);
/// Movies skipped so far in this run (at most one).
static SKIPPED: AtomicU32 = AtomicU32::new(0);

fn is_bink(dll: &str) -> bool {
    dll.get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("bink"))
}

/// The address an import of `dll!name` found at `address` is bound to: a
/// wrapper when `mode` is on and it is a wrapped Bink export.
fn wrap_with(mode: Mode, dll: &str, name: &str, address: usize) -> usize {
    if mode == Mode::Off || !is_bink(dll) || address == 0 {
        return address;
    }
    let Some(i) = NAMES.iter().position(|&n| n == name) else {
        return address;
    };
    // One Bink DLL: the wrappers call the first one's exports.
    let first = ORIGINALS[i].compare_exchange(0, address, Ordering::AcqRel, Ordering::Acquire);
    if first.is_err_and(|bound| bound != address) {
        tracing::warn!(dll, name, "a second Bink DLL: its movies are not looked at");
        return address;
    }
    MODE.store(mode as u8, Ordering::Relaxed);
    WRAPPERS[i] as usize
}

/// Calls the DLL's own export `i`.
fn forward(i: usize, movie: *mut Movie, a: usize, b: usize, c: usize) -> usize {
    let address = ORIGINALS[i].load(Ordering::Acquire);
    // SAFETY: only a wrapper calls this, and a wrapper is only bound once
    // its original is stored; every wrapped export has this shape (see the
    // module comment).
    let original: Export = unsafe { std::mem::transmute::<usize, Export>(address) };
    original(movie, a, b, c)
}

/// Where a movie the title opened is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Not skipped: every call goes to the DLL.
    Played,
    /// Skipped, its first frame not decoded yet: the title's own decode of
    /// it goes to the DLL.
    First,
    /// Skipped, the title's asynchronous decode of its first frame started:
    /// its wait goes to the DLL.
    Started,
    /// Skipped and on its last frame; the DLL is not called for it any more
    /// (except to close it).
    Settled,
}

/// A movie seen: its phase, the title's calls for it while its first frame
/// was waited for, and when it was first seen.
#[derive(Clone, Copy)]
struct Seen {
    phase: Phase,
    calls: u32,
    since: Instant,
}

/// Calls of the title's for a skipped movie after which it is settled even
/// if its first frame was never decoded (the title asks for a decode right
/// after its first wait; 2 s of 60 calls a second).
const FIRST_CALLS: u32 = 120;

fn movies() -> std::sync::MutexGuard<'static, Option<HashMap<usize, Seen>>> {
    MOVIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a wrapper does with a call.
#[derive(PartialEq, Eq, Debug)]
enum Action {
    /// Calls the DLL (a movie played, or a skipped one's first decode).
    Forward,
    /// Answers for the DLL.
    Skip,
}

/// What wrapper `i` does for `movie`, deciding whether it is skipped the
/// first time. A settled movie is (kept) on its last frame.
///
/// The first frame is the title's own decode: without it the frame buffers
/// hold whatever they were made with, and the title's opening credits,
/// drawn over the movie, showed green and coloured noise in ReVIctory.
/// Seeking to the last frame instead (`BinkGoto`) crashed in the DLL there.
fn decide(i: usize, movie: *mut Movie) -> Action {
    if movie.is_null() {
        return Action::Forward;
    }
    let mut movies = movies();
    let movies = movies.get_or_insert_with(HashMap::new);
    let seen = movies.entry(movie as usize).or_insert_with(|| {
        // SAFETY: the title passes the handle the DLL opened; it points at
        // the movie structure, which starts with `Movie`.
        let m = unsafe { &*movie };
        let looping = m.open_flags & WILL_LOOP != 0;
        let skip = MODE.load(Ordering::Relaxed) == Mode::Intro as u8
            && m.frames > 0
            && !looping
            && m.width >= SKIP_WIDTH
            && SKIPPED.load(Ordering::Relaxed) == 0;
        if skip {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
        }
        let seconds = if m.frame_rate > 0 {
            f64::from(m.frames) * f64::from(m.frame_rate_div.max(1)) / f64::from(m.frame_rate)
        } else {
            0.0
        };
        tracing::info!(
            width = m.width,
            height = m.height,
            frames = m.frames,
            length_s = format_args!("{seconds:.1}"),
            looping,
            skip,
            "Bink movie (VICTORY_SKIP_INTRO)"
        );
        Seen {
            phase: if skip { Phase::First } else { Phase::Played },
            calls: 0,
            since: Instant::now(),
        }
    });
    let action = match (seen.phase, i) {
        (Phase::Played, _) => Action::Forward,
        // The first decode: synchronous, or an asynchronous one started.
        (Phase::First, DO_FRAME | DO_FRAME_ASYNC | DO_FRAME_ASYNC_MULTI) => Action::Forward,
        (Phase::Started, DO_FRAME_ASYNC_WAIT) => Action::Forward,
        _ => Action::Skip,
    };
    if matches!(seen.phase, Phase::First | Phase::Started) && action == Action::Skip {
        seen.calls += 1;
        if seen.calls >= FIRST_CALLS {
            tracing::warn!(phase = ?seen.phase, "Bink movie skipped without its first frame decoded: no decode was asked for");
            seen.phase = Phase::Settled;
        }
    }
    if seen.phase == Phase::Settled {
        settle(movie);
    }
    action
}

/// Moves `movie` on after the DLL ran export `i` for it: a skipped movie
/// whose first frame is decoded (`result` nonzero for an asynchronous
/// wait: finished) is settled on its last frame.
fn decoded(i: usize, movie: *mut Movie, result: usize) {
    let mut movies = movies();
    let Some(seen) = movies.as_mut().and_then(|m| m.get_mut(&(movie as usize))) else {
        return;
    };
    let next = match (seen.phase, i) {
        (Phase::First, DO_FRAME) => Phase::Settled,
        (Phase::First, DO_FRAME_ASYNC | DO_FRAME_ASYNC_MULTI) => Phase::Started,
        (Phase::Started, DO_FRAME_ASYNC_WAIT) if result != 0 => Phase::Settled,
        (phase, _) => phase,
    };
    if next == Phase::Settled && seen.phase != Phase::Settled {
        tracing::info!(
            "Bink movie skipped: its first frame decoded, now on its last (VICTORY_SKIP_INTRO)"
        );
        settle(movie);
    }
    seen.phase = next;
}

/// Puts a skipped `movie` on its last frame, where the title's own
/// end-of-movie check ends it.
fn settle(movie: *mut Movie) {
    // SAFETY: as in [`decide`]; the title reads these fields, the DLL does
    // not run for this movie any more (except to close it).
    unsafe {
        let frames = (*movie).frames;
        (*movie).frame_num = frames;
        (*movie).last_frame_num = frames;
    }
}

extern "system" fn close(movie: *mut Movie, a: usize, b: usize, c: usize) -> usize {
    let seen = movies()
        .as_mut()
        .and_then(|movies| movies.remove(&(movie as usize)));
    if let Some(seen) = seen {
        // SAFETY: as in [`decide`]; still open until the DLL's close below.
        let (frame, frames) = unsafe { ((*movie).frame_num, (*movie).frames) };
        tracing::info!(
            open_s = format_args!("{:.1}", seen.since.elapsed().as_secs_f64()),
            frame,
            frames,
            skipped = seen.phase != Phase::Played,
            "Bink movie closed (VICTORY_SKIP_INTRO)"
        );
    }
    forward(CLOSE, movie, a, b, c)
}

/// Generates the wrapper of export `$i` (in [`NAMES`]): it answers
/// `$skipped` for a skipped movie and calls the DLL for any other (and for
/// a skipped one's first decode).
macro_rules! wrapper {
    ($name:ident, $i:expr, $skipped:expr) => {
        extern "system" fn $name(movie: *mut Movie, a: usize, b: usize, c: usize) -> usize {
            if decide($i, movie) == Action::Skip {
                return $skipped;
            }
            let result = forward($i, movie, a, b, c);
            if !movie.is_null() {
                decoded($i, movie, result);
            }
            result
        }
    };
}

// No waiting for the frame's time; nothing to skip; decoding done at once
// (a started asynchronous decode is reported started and finished); no
// advancing or seeking off the last frame.
wrapper!(wait, 1, 0);
wrapper!(should_skip, 2, 0);
wrapper!(do_frame, 3, 0);
wrapper!(do_frame_async, 4, 1);
wrapper!(do_frame_async_multi, 5, 1);
wrapper!(do_frame_async_wait, 6, 1);
wrapper!(next_frame, 7, 0);
wrapper!(goto, 8, 0);

/// Resolves through `inner`, binding the title's Bink imports to the
/// wrappers above when `VICTORY_SKIP_INTRO` asks for it and the title's
/// Bink DLL is the stock one.
pub struct SkipIntro<'a> {
    inner: &'a dyn ImportResolver,
    mode: Mode,
}

impl<'a> SkipIntro<'a> {
    /// `stock` tells whether the title's Bink DLL is the one whose movie
    /// structure is known; it is asked only when the switch is on. Another
    /// DLL leaves the imports alone.
    pub fn new(inner: &'a dyn ImportResolver, mode: Mode, stock: impl FnOnce() -> bool) -> Self {
        let mode = match mode {
            Mode::Off => Mode::Off,
            _ if !stock() => {
                tracing::warn!(
                    "VICTORY_SKIP_INTRO: the title's Bink DLL is not the known build; movies left alone"
                );
                Mode::Off
            }
            mode => {
                tracing::info!(
                    ?mode,
                    "VICTORY_SKIP_INTRO: the title's Bink imports go through ours"
                );
                mode
            }
        };
        Self { inner, mode }
    }
}

impl ImportResolver for SkipIntro<'_> {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        match (self.inner.resolve(dll, symbol), symbol) {
            (
                Resolution::Found {
                    address,
                    provenance: Provenance::Title,
                },
                ImportSymbol::Name { name, .. },
            ) => Resolution::Found {
                address: wrap_with(self.mode, dll, name, address),
                provenance: Provenance::Title,
            },
            (found, _) => found,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_values() {
        assert_eq!(parse_mode(None), Mode::Off);
        assert_eq!(parse_mode(Some("")), Mode::Off);
        assert_eq!(parse_mode(Some("0")), Mode::Off);
        assert_eq!(parse_mode(Some("1")), Mode::Intro);
        assert_eq!(parse_mode(Some(" INTRO ")), Mode::Intro);
        assert_eq!(parse_mode(Some("log")), Mode::Log);
        assert_eq!(parse_mode(Some("all")), Mode::Off);
    }

    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static CLOSED: AtomicUsize = AtomicUsize::new(0);

    extern "system" fn dll_wait(_: *mut Movie, _: usize, _: usize, _: usize) -> usize {
        CALLS.fetch_add(1, Ordering::Relaxed);
        7
    }
    extern "system" fn dll_next(movie: *mut Movie, _: usize, _: usize, _: usize) -> usize {
        CALLS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: the test's own movie.
        unsafe { (*movie).frame_num += 1 };
        0
    }
    static WAITS: AtomicUsize = AtomicUsize::new(0);
    static DONE: AtomicUsize = AtomicUsize::new(1);
    extern "system" fn dll_done(_: *mut Movie, _: usize, _: usize, _: usize) -> usize {
        WAITS.fetch_add(1, Ordering::Relaxed);
        DONE.load(Ordering::Relaxed)
    }
    extern "system" fn dll_close(_: *mut Movie, _: usize, _: usize, _: usize) -> usize {
        CLOSED.fetch_add(1, Ordering::Relaxed);
        0
    }

    fn movie(width: u32, frames: u32, open_flags: u32) -> Box<Movie> {
        Box::new(Movie {
            width,
            height: width * 9 / 16,
            frames,
            frame_num: 1,
            last_frame_num: 0,
            frame_rate: 30,
            frame_rate_div: 1,
            read_error: 0,
            open_flags,
        })
    }

    #[test]
    fn a_different_bink_dll_or_the_switch_off_binds_as_before() {
        struct Fixed;
        impl ImportResolver for Fixed {
            fn resolve(&self, _: &str, _: &ImportSymbol) -> Resolution {
                Resolution::Found {
                    address: 0x1234,
                    provenance: Provenance::Title,
                }
            }
        }
        let symbol = ImportSymbol::Name {
            hint: 0,
            name: "BinkWait".into(),
        };
        let mut asked = false;
        let off = SkipIntro::new(&Fixed, Mode::Off, || {
            asked = true;
            true
        });
        assert!(!asked, "the DLL is not looked at with the switch off");
        assert_eq!(
            off.resolve("Bink2Scarlett.dll", &symbol),
            Fixed.resolve("", &symbol)
        );
        let other = SkipIntro::new(&Fixed, Mode::Intro, || false);
        assert_eq!(
            other.resolve("Bink2Scarlett.dll", &symbol),
            Fixed.resolve("", &symbol)
        );
    }

    // The wrappers' state is global, so all of it in one test.
    #[test]
    fn skips_the_intro_once_and_passes_the_rest_through() {
        let bind = |mode, dll: &str, name: &str, f: Export| -> Export {
            let address = wrap_with(mode, dll, name, f as usize);
            // SAFETY: either `f` or a wrapper of the same type.
            unsafe { std::mem::transmute::<usize, Export>(address) }
        };
        let dll = "Bink2Scarlett.dll";
        // Off, other DLLs and exports that are not wrapped stay as they are.
        assert_eq!(wrap_with(Mode::Off, dll, "BinkWait", 0x1000), 0x1000);
        assert_eq!(
            wrap_with(Mode::Intro, "game.dll", "BinkWait", 0x1000),
            0x1000
        );
        assert_eq!(wrap_with(Mode::Intro, dll, "BinkGetRects", 0x1000), 0x1000);

        let wait = bind(Mode::Intro, dll, "BinkWait", dll_wait);
        let next = bind(Mode::Intro, dll, "BinkNextFrame", dll_next);
        let close = bind(Mode::Intro, dll, "BinkClose", dll_close);
        let do_async = bind(Mode::Intro, dll, "BinkDoFrameAsyncMulti", dll_wait);
        let async_wait = bind(Mode::Intro, dll, "BinkDoFrameAsyncWait", dll_done);
        assert_ne!(wait as usize, dll_wait as *const () as usize);
        // A second Bink DLL keeps its own exports.
        assert_eq!(
            wrap_with(Mode::Intro, "bink2other.dll", "BinkWait", 0x2000),
            0x2000
        );

        // A looping menu background plays.
        let mut menu = movie(3840, 120, WILL_LOOP);
        let menu_ptr: *mut Movie = &mut *menu;
        assert_eq!(wait(menu_ptr, 0, 0, 0), 7);
        next(menu_ptr, 0, 0, 0);
        assert_eq!(menu.frame_num, 2);
        assert_eq!(CALLS.load(Ordering::Relaxed), 2);

        // So does a 2560x1440 cutscene.
        let mut cutscene = movie(2560, 217, 0);
        let cutscene_ptr: *mut Movie = &mut *cutscene;
        assert_eq!(wait(cutscene_ptr, 0, 0, 0), 7);
        assert_eq!(cutscene.frame_num, 1);
        close(cutscene_ptr, 0, 0, 0);

        // The 4K intro has its first frame decoded by the title's own
        // asynchronous decode, then is on its last frame and stays there;
        // the DLL is not called for it again until it is closed.
        let mut intro = movie(3840, 450, 0);
        let intro_ptr: *mut Movie = &mut *intro;
        let calls = CALLS.load(Ordering::Relaxed);
        assert_eq!(wait(intro_ptr, 0, 0, 0), 0);
        assert_eq!(intro.frame_num, 1);
        assert_eq!(do_async(intro_ptr, 0, 0, 0), 7);
        assert_eq!(CALLS.load(Ordering::Relaxed), calls + 1);
        assert_eq!(next(intro_ptr, 0, 0, 0), 0);
        assert_eq!(intro.frame_num, 1);
        // Not finished yet: still waited for; then finished.
        DONE.store(0, Ordering::Relaxed);
        assert_eq!(async_wait(intro_ptr, 0, 0, 0), 0);
        assert_eq!(intro.frame_num, 1);
        DONE.store(1, Ordering::Relaxed);
        assert_eq!(async_wait(intro_ptr, 0, 0, 0), 1);
        assert_eq!((intro.frame_num, intro.last_frame_num), (450, 450));
        assert_eq!(do_async(intro_ptr, 0, 0, 0), 1);
        assert_eq!(async_wait(intro_ptr, 0, 0, 0), 1);
        assert_eq!(next(intro_ptr, 0, 0, 0), 0);
        assert_eq!(intro.frame_num, 450);
        assert_eq!(CALLS.load(Ordering::Relaxed), calls + 1);
        assert_eq!(WAITS.load(Ordering::Relaxed), 2);
        close(intro_ptr, 0, 0, 0);

        // Only the first: a later 4K movie plays.
        let mut later = movie(3840, 300, 0);
        let later_ptr: *mut Movie = &mut *later;
        assert_eq!(wait(later_ptr, 0, 0, 0), 7);
        next(later_ptr, 0, 0, 0);
        assert_eq!(later.frame_num, 2);
        close(later_ptr, 0, 0, 0);

        // With `log` nothing is skipped.
        SKIPPED.store(0, Ordering::Relaxed);
        bind(Mode::Log, dll, "BinkWait", dll_wait);
        let mut logged = movie(3840, 450, 0);
        let logged_ptr: *mut Movie = &mut *logged;
        assert_eq!(wait(logged_ptr, 0, 0, 0), 7);
        next(logged_ptr, 0, 0, 0);
        assert_eq!(logged.frame_num, 2);
        close(logged_ptr, 0, 0, 0);

        // A skipped movie whose decode is never asked for is settled all
        // the same.
        bind(Mode::Intro, dll, "BinkWait", dll_wait);
        let mut logo = movie(3840, 90, 0);
        let logo_ptr: *mut Movie = &mut *logo;
        for _ in 0..FIRST_CALLS {
            assert_eq!(wait(logo_ptr, 0, 0, 0), 0);
        }
        assert_eq!(logo.frame_num, 90);
        close(logo_ptr, 0, 0, 0);

        close(menu_ptr, 0, 0, 0);
        assert_eq!(CLOSED.load(Ordering::Relaxed), 6);
        assert!(movies().as_ref().unwrap().is_empty());
        // A null handle (a failed open) goes to the DLL.
        assert_eq!(wait(std::ptr::null_mut(), 0, 0, 0), 7);
    }
}
