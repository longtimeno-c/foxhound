//! A box of text another part of foxhound asks to have on the picture: the
//! Esc panel of `victory-hle` (`VICTORY_ESC_PANEL`). This only keeps the
//! lines; the presenter copies them onto the swap chain's buffer at the right
//! edge of what is shown (`host::textbox`), after the title's picture, so the
//! frame recorder and saved frames see the title's own. Nothing is drawn while
//! no lines are set.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Lines asked for, and a number that changes with every new set.
static LINES: Mutex<(u64, Vec<String>)> = Mutex::new((0, Vec::new()));
/// Whether any lines are set: the presenter's only look while there are none.
static SHOWN: AtomicBool = AtomicBool::new(false);
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// Shows `lines` (characters past the box's width are cut, small letters shown
/// as capitals) from the next present on, until [`hide`].
pub fn show(lines: Vec<String>) {
    let mut held = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if held.1 == lines && SHOWN.load(Ordering::Relaxed) {
        return;
    }
    let change = CHANGES.fetch_add(1, Ordering::Relaxed) + 1;
    *held = (change, lines);
    SHOWN.store(true, Ordering::Release);
}

/// Takes the box away.
pub fn hide() {
    SHOWN.store(false, Ordering::Release);
}

/// The lines to draw if any are set: `None` while hidden, and the lines only
/// when they changed since `seen` (else an empty list beside the same number).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn wanted(seen: u64) -> Option<(u64, Option<Vec<String>>)> {
    if !SHOWN.load(Ordering::Acquire) {
        return None;
    }
    let held = LINES.lock().unwrap_or_else(|e| e.into_inner());
    Some((held.0, (held.0 != seen).then(|| held.1.clone())))
}

/// Frames the title has presented and draws run on the host, both since the
/// start: what the Esc panel's guess at the title's pause menu reads.
pub fn presents_and_draws() -> (u64, u64) {
    #[cfg(windows)]
    {
        (crate::queue::presents_so_far(), crate::draw::drawn())
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_handed_over_once_per_change() {
        show(vec!["A".into()]);
        let (n, lines) = wanted(0).unwrap();
        assert_eq!(lines.as_deref(), Some(&["A".to_owned()][..]));
        assert_eq!(wanted(n).unwrap().1, None);
        show(vec!["A".into()]);
        assert_eq!(wanted(n).unwrap().0, n, "the same lines are no change");
        hide();
        assert!(wanted(n).is_none());
    }
}
