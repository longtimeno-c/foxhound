//! `VICTORY_DSTORAGE_SAME=1` (off): a request for a piece read before, into
//! the same destination, whose bytes there still hash to what the read before
//! left, completes at once without reading or inflating anything. The result
//! is byte for byte what the read would write. A title may read a fixed set of
//! pieces again every streaming cycle (44 % of the bytes read in one run,
//! 2026-12-02), most into pages that held them all the while.
//!
//! Guards: the same file (its identity of this open: a reused object address
//! or handle never matches, and a file's entries go when it is closed), offset,
//! sizes and options; the same destination
//! (the same address, or the same page numbers and offset in the first); none
//! of those pages stopped being shown at an address since the read before
//! (xmem's let-go counts, kept with this on); no copy of ours on the card
//! that holds it was ever written by shaders or may be written now
//! (`victory_gpu::card_may_have_written`); a destination that one view
//! shows (pages of one run) or an address; and its bytes hashing (BLAKE3) to
//! what the read before left. A piece is hashed from its second read on: a
//! first read is only noted. A line every 10 s: requests and bytes skipped,
//! repeats run anyway (by reason), and the hashing's cost.
//!
//! (Upstream 0433dc9, ad49c2d and d406463, readmet3xt-lab; off there too.)

use super::*;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_DSTORAGE_SAME").is_some_and(|v| v == "1");
        if on {
            super::super::xmem::count_let_go();
            tracing::info!("dstorage: a repeat into a destination that holds what it would get completes at once (VICTORY_DSTORAGE_SAME=1)");
        }
        on
    })
}

/// The file's identity ([`File::identity`]), offset, source and
/// destination sizes, options.
type Key = (u64, u64, u32, u32, u64);

/// What a destination held after the read before.
struct Left {
    /// The address, or the page numbers and the offset in the first.
    to: To,
    /// Let-go counts of its pages then (`xmem::pages_let_go`).
    let_go: (u64, u32),
    /// BLAKE3 of its bytes; `None` until the piece's second read.
    hash: Option<[u8; 32]>,
}

#[derive(PartialEq, Eq, Clone)]
enum To {
    Address(usize),
    Pages(Vec<usize>, usize),
}

static LEFT: Mutex<Option<HashMap<Key, Left>>> = Mutex::new(None);
/// Requests skipped, bytes skipped, repeats run (destination changed,
/// its pages let go, bytes differ, not one view), hashing nanoseconds,
/// repeats run as the card may have written there.
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Whether the card may have written the destination in a copy of ours
/// (`victory_gpu::card_may_have_written`): title memory then need not
/// hold what the card has, and the read's write would have made the
/// copy be taken again from title memory.
fn card_wrote(to: &To, len: usize) -> bool {
    match to {
        To::Address(at) => victory_gpu::card_may_have_written(*at as u64, len as u64),
        To::Pages(pages, offset) => super::super::xmem::shown_at(pages, *offset, len)
            .iter()
            .any(|&(at, bytes)| victory_gpu::card_may_have_written(at as u64, bytes as u64)),
    }
}

fn key(r: &Request) -> Key {
    // SAFETY: a file object we created (not a memory source: the
    // callers return before); the title keeps it open until completion.
    let identity = unsafe { &*r.source.cast::<Instance<File>>() }.state.identity;
    key_of(identity, r)
}

fn key_of(identity: u64, r: &Request) -> Key {
    (identity, r.offset, r.source_size, r.destination_size, r.options)
}

/// The file whose identity is `identity` is closed: its entries go
/// (another open, even of the same path, has its own identity).
pub(super) fn closed(identity: u64) {
    if let Some(map) = LEFT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        map.retain(|k, _| k.0 != identity);
    }
}

/// The bytes a request writes.
fn len(r: &Request) -> usize {
    if r.options & (ZLIB | BCPACK) == 0 { r.source_size as usize } else { r.destination_size as usize }
}

fn to(r: &Request) -> Option<To> {
    if r.options & PAGE_DESTINATION == 0 {
        return Some(To::Address(r.destination as usize));
    }
    list_of(r).map(|pages| To::Pages(pages, (r.page_offset & 0xffff) as usize))
}

fn let_go(to: &To, len: usize) -> (u64, u32) {
    match to {
        To::Address(at) => {
            let (n, emptied, _) = super::super::xmem::address_let_go(*at, len);
            (n, emptied)
        }
        To::Pages(pages, offset) => super::super::xmem::pages_let_go(pages, *offset, len),
    }
}

/// BLAKE3 of the destination's bytes, if one view shows them.
fn hash(to: &To, len: usize) -> Option<[u8; 32]> {
    let started = std::time::Instant::now();
    let hash = match to {
        // SAFETY: the title's destination of `len` bytes, mapped while
        // the request is its (it reads it only after completion).
        To::Address(at) => Some(*blake3::hash(unsafe { std::slice::from_raw_parts(*at as *const u8, len) }).as_bytes()),
        To::Pages(pages, offset) => {
            super::super::xmem::page_window(pages, *offset, len).map(|mut w| *blake3::hash(w.bytes()).as_bytes())
        }
    };
    COUNTS[6].fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    hash
}

/// Whether `r`'s destination holds what it would get: then it is done.
pub(super) fn holds(r: &Request) -> bool {
    on() && r.options & MEMORY_SOURCE == 0 && held(key(r), r)
}

fn held(key: Key, r: &Request) -> bool {
    let len = len(r);
    let Some(to) = to(r) else { return false };
    let (left_to, left_let_go, left_hash) = {
        let left = LEFT.lock().unwrap_or_else(|e| e.into_inner());
        match left.as_ref().and_then(|m| m.get(&key)) {
            Some(l) => (l.to.clone(), l.let_go, l.hash),
            None => return false,
        }
    };
    let why = if left_to != to {
        2
    } else if let_go(&to, len) != left_let_go {
        3
    } else if card_wrote(&to, len) {
        7
    } else if let Some(want) = left_hash {
        match hash(&to, len) {
            Some(now) if now == want => {
                COUNTS[0].fetch_add(1, Ordering::Relaxed);
                COUNTS[1].fetch_add(len as u64, Ordering::Relaxed);
                line();
                return true;
            }
            Some(_) => 4,
            None => 5,
        }
    } else {
        // Its second read: run, and hashed after.
        return false;
    };
    COUNTS[why].fetch_add(1, Ordering::Relaxed);
    line();
    false
}

/// `r` has written its destination.
pub(super) fn wrote(r: &Request) {
    if on() && r.options & MEMORY_SOURCE == 0 {
        note(key(r), r);
    }
}

fn note(k: Key, r: &Request) {
    let len = len(r);
    let Some(to) = to(r) else { return };
    let seen = LEFT.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(&k));
    // A first read is only noted; from the second its bytes are hashed.
    let hash = if seen { hash(&to, len) } else { None };
    let let_go = let_go(&to, len);
    let mut left = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    let map = left.get_or_insert_with(HashMap::new);
    if map.len() >= 1 << 18 && !map.contains_key(&k) {
        map.retain(|_, l| l.hash.is_some());
        if map.len() >= 1 << 18 {
            map.clear();
        }
    }
    map.insert(k, Left { to, let_go, hash });
}

fn line() {
    static SAID: AtomicU64 = AtomicU64::new(0);
    let now = stream_log::now();
    let said = SAID.load(Ordering::Relaxed);
    if now < said + 10_000 || SAID.compare_exchange(said, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    let c = COUNTS.each_ref().map(|n| n.load(Ordering::Relaxed));
    tracing::info!(
        "dstorage: repeats into a destination holding what they would get (VICTORY_DSTORAGE_SAME), since the start: {} completed at once ({} MB not read); run anyway: {} to another destination, {} whose pages were let go, {} the card may have written, {} whose bytes differ, {} not shown by one view; hashing {} ms in all",
        c[0],
        c[1] >> 20,
        c[2],
        c[3],
        c[7],
        c[4],
        c[5],
        c[6] / 1_000_000
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noted(identity: u64) -> usize {
        LEFT.lock().unwrap().as_ref().map_or(0, |m| m.keys().filter(|k| k.0 == identity).count())
    }

    /// A piece is skipped from its third read on, while its destination is
    /// the same and holds what the read before left there.
    #[test]
    fn a_repeat_is_held_only_while_its_destination_holds_the_same_bytes() {
        let mut out = vec![7u8; 4096];
        let mut other = vec![7u8; 4096];
        let request = |out: &mut Vec<u8>| Request {
            options: ZLIB,
            destination: out.as_mut_ptr().cast(),
            page_offset: 0,
            destination_size: 4096,
            source: std::ptr::null(),
            offset: 64,
            source_size: 100,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        // (Identities of opens are hashes: this one is no file's.)
        let k = key_of(1, &request(&mut out));
        assert!(!held(k, &request(&mut out)), "never read");
        note(k, &request(&mut out));
        assert!(!held(k, &request(&mut out)), "read once: not hashed yet");
        note(k, &request(&mut out));
        assert!(held(k, &request(&mut out)));
        assert!(!held(k, &request(&mut other)), "another destination, though it holds the same");
        out[4095] = 8;
        assert!(!held(k, &request(&mut out)), "a byte changed");
        note(k, &request(&mut out));
        assert!(held(k, &request(&mut out)));
        closed(1);
        assert!(!held(k, &request(&mut out)), "the file was closed");
    }

    /// A file opened again, at the same object address or not, never matches
    /// what an earlier open noted: each open has its own identity, and a
    /// closed file's entries go.
    #[test]
    fn a_reused_file_object_does_not_match_the_old_file() {
        let path = std::env::temp_dir().join(format!("victory-same-{}.bin", std::process::id()));
        std::fs::write(&path, b"first contents").unwrap();
        let open = || std::fs::File::open(&path).unwrap();
        let name = path.to_string_lossy().to_string();
        let first = file_identity(&name, &open());
        let again = file_identity(&name, &open());
        assert_ne!(first, again, "two opens of one path have two identities");
        let mut out = [0u8; 16];
        let request = Request {
            options: 0,
            destination: out.as_mut_ptr().cast(),
            page_offset: 0,
            destination_size: 16,
            source: std::ptr::null(),
            offset: 0,
            source_size: 14,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        note(key_of(first, &request), &request);
        assert_eq!(noted(first), 1);
        assert_eq!(noted(again), 0, "the later open does not see the earlier one's entry");
        // Closed: its entries go.
        closed(first);
        assert_eq!(noted(first), 0);
        let _ = std::fs::remove_file(&path);
    }
}
