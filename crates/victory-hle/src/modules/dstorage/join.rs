//! `VICTORY_DSTORAGE_JOIN_KB=<n>` (off; 128 is meant, 64 to 1024 are taken):
//! a worker that starts a read of a file takes along the waiting reads that lie
//! beside it in the same file, up to `n` KiB from the first byte to the last,
//! reads them all at once and then unpacks them one after another.
//!
//! A drive gives a number of reads a second more than a number of bytes: the
//! one this was made for gives about 2,200 reads of 64 KiB a second and 1,600 of
//! 128 KiB (docs/texture-popin.md), so two neighbours read at once cost little
//! more than one. Whether the title's waiting reads do lie side by side was not
//! known when this was written; the log line says how many were taken along.
//! It costs `n` KiB of memory a worker, and a look through the waiting reads at
//! each start, under the scheduler's lock.
//!
//! Only reads of the started one's priority are taken, so no class gets more
//! than its share, and only while the staging buffer has room. A read keeps its
//! number, so status entries and failure reports are unchanged.

use super::*;

/// The most that may lie between two reads for both to be read at once.
const GAP: u64 = 16 << 10;
/// Waiting reads looked at, at most, for each start.
const LOOKED: usize = 4096;

/// Bytes from the first to the last of reads taken together; 0: off.
fn most() -> u64 {
    static MOST: OnceLock<u64> = OnceLock::new();
    *MOST.get_or_init(|| {
        let kb = kb(std::env::var("VICTORY_DSTORAGE_JOIN_KB").ok().as_deref());
        if kb > 0 {
            tracing::info!(kb, "dstorage: waiting reads beside a started one are read with it, up to so many KiB (VICTORY_DSTORAGE_JOIN_KB)");
        }
        kb << 10
    })
}

fn kb(asked: Option<&str>) -> u64 {
    asked.and_then(|v| v.trim().parse().ok()).filter(|kb| (64..=1024).contains(kb)).unwrap_or(0)
}

/// Where a request reads in its file; `None` if it reads no file, or nothing.
fn range(request: &Request) -> Option<(u64, u64)> {
    let from = request.offset;
    let to = from.checked_add(u64::from(request.source_size))?;
    (request.options & MEMORY_SOURCE == 0 && !request.source.is_null() && to > from).then_some((from, to))
}

/// Of `others` (a range and what it is called, any order), those to read with
/// `first`, within `most` bytes, and the range of all of them.
fn beside<T: Copy>(first: (u64, u64), others: &mut [((u64, u64), T)], most: u64) -> (Vec<T>, (u64, u64)) {
    let (mut from, mut to) = first;
    let mut taken = Vec::new();
    others.sort_unstable_by_key(|(range, _)| *range);
    let fits = |from: u64, to: u64| to - from <= most;
    // Behind it, each in turn; then before it, backwards.
    for &((a, b), what) in others.iter().filter(|(r, _)| r.0 >= first.0) {
        if a > to.saturating_add(GAP) || !fits(from, to.max(b)) {
            break;
        }
        to = to.max(b);
        taken.push(what);
    }
    for &((a, b), what) in others.iter().rev().filter(|(r, _)| r.0 < first.0) {
        if b.saturating_add(GAP) < from || !fits(from.min(a), to.max(b)) {
            break;
        }
        from = from.min(a);
        to = to.max(b);
        taken.push(what);
    }
    (taken, (from, to))
}

/// Reads to run after the one started, and where all of them lie in its file.
pub(super) struct Group {
    pub(super) jobs: Vec<Job>,
    range: (u64, u64),
}

/// The waiting reads to run with `job`, just started: theirs is started too.
pub(super) fn take(lanes: &mut Lanes, job: &Job) -> Option<Group> {
    match most() {
        0 => None,
        most => take_within(lanes, job, most),
    }
}

fn take_within(lanes: &mut Lanes, job: &Job, most: u64) -> Option<Group> {
    let first = range(&job.request).filter(|r| r.1 - r.0 < most)?;
    let class = lanes.lanes.get(&job.lane)?.class;
    let mut near: Vec<((u64, u64), (u64, u64))> = Vec::new();
    let mut looked = 0;
    for (&id, lane) in lanes.lanes.iter().filter(|(_, l)| l.class == class) {
        for (seq, read) in lane.reads.iter().take(LOOKED - looked) {
            looked += 1;
            if read.request.source == job.request.source
                && let Some(range) = range(&read.request)
                && range.1.max(first.1) - range.0.min(first.0) <= most
            {
                near.push((range, (id, *seq)));
            }
        }
        if looked >= LOOKED {
            break;
        }
    }
    if near.is_empty() {
        return None;
    }
    let (taken, _) = beside(first, &mut near, most);
    let mut jobs = Vec::new();
    for (id, seq) in taken {
        let Some(lane) = lanes.lanes.get_mut(&id) else { continue };
        let Some(at) = lane.reads.iter().position(|r| r.0 == seq) else { continue };
        let staging = staging_bytes(&lane.reads[at].1.request);
        if lanes.staged + staging > lanes.staging {
            break;
        }
        let Some((seq, Read { request, note })) = lane.reads.remove(at) else { continue };
        lane.running.insert(seq);
        lanes.staged += staging;
        let size = u64::from(request.destination_size.max(request.source_size)).max(1);
        lanes.clock[class] += size * COST[class];
        lane.clock += size;
        jobs.push(Job { lane: id, seq, request, note, staging });
    }
    if jobs.is_empty() {
        return None;
    }
    // (Those the staging buffer had no room for are not read.)
    let mut range = first;
    for job in &jobs {
        range = (range.0.min(job.request.offset), range.1.max(job.request.offset + u64::from(job.request.source_size)));
    }
    Some(Group { jobs, range })
}

/// What a group's one read brought: the file (the address of its object), where
/// it starts, its bytes.
#[derive(Default)]
struct Held {
    file: usize,
    from: u64,
    bytes: Vec<u8>,
    len: usize,
}

thread_local! {
    static HELD: std::cell::RefCell<Held> = std::cell::RefCell::new(Held::default());
}

/// Since the last summary: reads of groups, reads taken along.
static JOINED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Reads what `first` and `group` read, for [`held`] until the value returned
/// is dropped. (If the read fails, each reads its own.)
pub(super) fn read(first: &Request, group: &Group) -> Forget {
    // SAFETY: a file object we created; the title keeps it open until the
    // requests that read it are done.
    let files = &unsafe { &*first.source.cast::<Instance<File>>() }.state.files;
    fill(files, first.source as usize, group.range);
    JOINED[0].fetch_add(1, Ordering::Relaxed);
    JOINED[1].fetch_add(group.jobs.len() as u64, Ordering::Relaxed);
    Forget
}

fn fill(files: &Files, file: usize, (from, to): (u64, u64)) {
    let len = (to - from) as usize;
    let started = std::time::Instant::now();
    HELD.with_borrow_mut(|held| {
        held.len = 0;
        if held.bytes.len() < len {
            held.bytes.resize(len, 0);
        }
        let mut done = 0;
        while done < len {
            match files.read_wide(&mut held.bytes[done..len], from + done as u64, widen()) {
                Ok(n) if n > 0 => done += n,
                _ => break,
            }
        }
        (held.file, held.from, held.len) = (file, from, done);
    });
    let took = started.elapsed().as_nanos() as u64;
    READING.fetch_add(took, Ordering::Relaxed);
    note_read(len, took);
    files.note(from, len, took);
}

/// The end of a group: nothing is held any more (the file's object may go, and
/// another come at its address).
pub(super) struct Forget;

impl Drop for Forget {
    fn drop(&mut self) {
        HELD.with_borrow_mut(|held| held.len = 0);
    }
}

/// Fills `out` from what this thread's group read of `file`, if all of it is
/// there.
pub(super) fn held(file: *const c_void, offset: u64, out: &mut [u8]) -> bool {
    HELD.with_borrow(|held| {
        let Some(at) = offset.checked_sub(held.from).and_then(|at| usize::try_from(at).ok()) else {
            return false;
        };
        let there = held.file == file as usize && at.checked_add(out.len()).is_some_and(|end| end <= held.len);
        if there {
            out.copy_from_slice(&held.bytes[at..at + out.len()]);
        }
        there
    })
}

/// For the summary: groups read, and reads taken along.
pub(super) fn counts() -> [u64; 2] {
    JOINED.each_ref().map(|n| n.swap(0, Ordering::Relaxed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: u64 = 1 << 10;

    #[test]
    fn the_switch_takes_64_to_1024() {
        assert_eq!(kb(None), 0);
        assert_eq!(kb(Some("0")), 0);
        assert_eq!(kb(Some("32")), 0);
        assert_eq!(kb(Some(" 128 ")), 128);
        assert_eq!(kb(Some("4096")), 0);
    }

    #[test]
    fn reads_beside_one_another_are_taken_within_the_limit() {
        let at = |from: u64, len: u64| (from * K, (from + len) * K);
        let mut others = [
            (at(132, 20), 'f'), // past the limit with the ones before
            (at(116, 8), 'b'),
            (at(108, 8), 'a'),
            (at(90, 6), 'c'),  // before it, 4 KiB between
            (at(40, 8), 'd'),  // too far before
        ];
        let (taken, range) = beside(at(100, 8), &mut others, 48 * K);
        assert_eq!(taken, ['a', 'b', 'c']);
        assert_eq!(range, (90 * K, 124 * K));
        // A gap larger than the one allowed ends it.
        let (taken, range) = beside(at(0, 8), &mut [(at(40, 8), 'x')], 128 * K);
        assert!(taken.is_empty());
        assert_eq!(range, at(0, 8));
        // One that begins where it does, or lies inside it.
        let (taken, range) = beside(at(0, 16), &mut [(at(0, 8), 'x'), (at(4, 4), 'y')], 128 * K);
        assert_eq!(taken, ['x', 'y']);
        assert_eq!(range, at(0, 16));
    }

    fn lanes() -> Lanes {
        let mut lanes = super::super::tests::lanes(STAGING);
        lanes.lanes.insert(0, Lane::new(0, 4096));
        lanes.lanes.insert(1, Lane::new(0, 4096));
        lanes.lanes.insert(2, Lane::new(1, 4096));
        lanes
    }

    fn add(lanes: &mut Lanes, id: u64, file: usize, offset: u64, len: u64) {
        let request = Request {
            options: 0,
            destination: std::ptr::null_mut(),
            page_offset: 0,
            destination_size: len as u32,
            source: file as *const c_void,
            offset,
            source_size: len as u32,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        let lane = lanes.lanes.get_mut(&id).unwrap();
        lane.unsubmitted.push(Command::Read(Read { request, note: Note::default() }));
    }

    /// Of the same file and priority only, from any queue; every one of them
    /// is running until it is finished.
    #[test]
    fn a_started_read_takes_its_neighbours_along() {
        let mut l = lanes();
        add(&mut l, 0, 1, 0, 8 * K);
        add(&mut l, 0, 2, 8 * K, 8 * K); // another file
        add(&mut l, 0, 1, 900 * K, 8 * K); // far away
        add(&mut l, 1, 1, 8 * K, 8 * K); // another queue
        add(&mut l, 2, 1, 16 * K, 8 * K); // another priority
        l.submit(0, false);
        l.submit(1, false);
        let job = l.start().unwrap();
        assert_eq!((job.lane, job.request.offset), (0, 0));
        l.submit(2, false);
        let group = take_within(&mut l, &job, 128 * K).unwrap();
        assert_eq!(group.range, (0, 16 * K));
        let taken: Vec<_> = group.jobs.iter().map(|j| (j.lane, j.request.offset)).collect();
        assert_eq!(taken, [(1, 8 * K)]);
        assert_eq!(l.lanes[&0].reads.len(), 2);
        assert!(l.lanes[&1].reads.is_empty());
        assert_eq!(l.lanes[&1].running.len(), 1);
        l.finish(&job, Ok(()));
        l.finish(&group.jobs[0], Ok(()));
        assert!(l.lanes[&1].running.is_empty());
        assert_eq!(l.staged, 0);
        // A read as large as the limit goes alone.
        let job = l.start().unwrap();
        assert!(take_within(&mut l, &job, 4 * K).is_none());
    }

    /// The bytes are the file's, and nothing is held once the group is done.
    #[test]
    fn a_group_reads_the_files_bytes_once() {
        let plain: Vec<u8> = (0..100_000u32).map(|i| (i * 7 + i / 251) as u8).collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, &plain).unwrap();
        let files = Files::open_for_test(path.to_str().unwrap(), Io::Handles);
        let file = 0x1234usize as *const c_void;
        let mut out = [0u8; 5_000];
        fill(&files, 0x1234, (10_000, 40_000));
        let forget = Forget;
        assert!(held(file, 12_345, &mut out));
        assert_eq!(out[..], plain[12_345..17_345]);
        assert!(!held(file, 36_000, &mut out), "past its end");
        assert!(!held(file, 9_999, &mut out), "before its start");
        assert!(!held(0x99 as *const c_void, 12_345, &mut out), "another file");
        drop(forget);
        assert!(!held(file, 12_345, &mut out));
        // Cut short by the file's end: what is there.
        fill(&files, 0x1234, (96_000, 120_000));
        assert!(!held(file, 96_000, &mut out));
        assert!(held(file, 96_000, &mut out[..4_000]));
        assert_eq!(out[..4_000], plain[96_000..]);
        drop(Forget);
    }
}
