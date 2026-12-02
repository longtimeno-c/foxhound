//! Steps of a submission that read title memory flights in the air may
//! still write, done on the card in the flights' order instead of on the
//! CPU after a wait for them (`VICTORY_CARD_STEPS`, see [`stage`]).

use std::sync::Arc;

use super::*;
use crate::shadow::Shadow;

/// The stage (`VICTORY_CARD_STEPS`; off by default): `1` constant buffers
/// of descriptor tables (`Step::Fill` with a slot of its own), `2` the
/// title's buffer copies (`Step::Copy`) too, with the steps of the same
/// submission that depend on them. Only with the relay's second stage
/// (`relay_exact`).
///
/// Why: eleven dispatches a frame (the skinning passes, in two early
/// submissions) write through a view of the title's whole 174 MB heap, at
/// places they read out of job records in buffers: no bound of what they
/// write is known before they ran (frame capture replay2: 17af15c4015cb4b6,
/// 55679a0547649d0b, 89d08e561897d4e5, fdd56d97a806bcca and three more,
/// all through one view at offset 5920 of the title's bindless table). The
/// title's ring of constants lies in the same heap. One constant buffer of
/// 480 bytes and one copy of 20 KiB a frame, at a new place of the ring
/// each time, waited for these passes to land: 25-30 ms of a 105 ms frame,
/// the submitting thread standing (run record-1; with `VICTORY_FILL_TITLE=1`
/// in run relaycopy-1 the copy alone took over the wait).
///
/// What is done: a list of ours goes to the card in front of the
/// submission's lists, in the same call. It copies the bytes read from the
/// host copy that the flights write into a buffer of ours, and from there
/// to the destination's host copy (a copy), or the fill's descriptor slot
/// is pointed at that buffer (a fill; the slot is the fill's alone, the
/// root signatures say such descriptors are volatile, and the list that
/// names it has not gone to the card).
///
/// Why that is the value the CPU would have read after the wait. After the
/// wait title memory holds, for every byte read, what the title wrote, or
/// what the last of the flights that wrote it wrote (the landings put it
/// there, in order). The host copy on the card holds the same when our list
/// runs: every flight that may write one of these bytes writes this same
/// host copy ([`holder`]: a write through another host copy, a read-back
/// or a value written behind a flight there, and the old wait is taken),
/// they are all ahead of our list on the queue, and the title's own bytes
/// are brought up to date by a refresh step of our list, which is prepared
/// like any other list's (also under flights' declared writes:
/// `stale_under_flights`, which settles if it cannot). Nothing of this
/// submission writes these bytes earlier than our list: the steps are done
/// in front of all its lists in either case, and among themselves in the
/// order they stand in wherever one depends on another: [`plan`] takes
/// every copy and fill of the submission that writes what a taken one
/// reads or writes, or reads what a taken one writes. Every draw that
/// reads a buffer view of the heap relies on the same refresh and the same
/// order; what is new is only that a constant buffer and a copy do too.
/// Where a page is not mapped the host copy may hold other bytes than the
/// CPU's copy would have left: refused.
///
/// For a copy's destination our list declares a shader write, exactly the
/// bytes copied, after a refresh of them: from there on it is what any
/// shader's write is. The relay compares, and puts what changed into title
/// memory before the title is told anything of this flight (its
/// bottom-of-pipe writes and fences come after, in order); CPU steps of
/// later submissions that read it find it declared and wait, or are done
/// here. Refused: a step of the submission that cannot be taken (a texture,
/// vertices expanded, a fill of memory of another kind) reads the
/// destination behind the copy, or a refresh brings another host copy of it
/// up to date ([`plan`], [`elsewhere`]). While such a copy is in the air a
/// submission that refreshes another host copy of its destination, or
/// reads it in a step that is not checked otherwise, waits for it
/// ([`copied_read`]); with the copy done on the CPU it was there at once.
///
/// What stage 2 does not see: code of ours that reads title memory away
/// from a submission's steps (the pass over textures picked by index, while
/// a list is recorded). With the CPU's copy such a read of the destination
/// found the bytes at once; now it finds them when the flight has landed.
/// The landing tells the guards (`crate::watch::landing`), so a texture
/// made from older bytes is made again. This is why stage 2 is its own.
pub(super) fn stage() -> u32 {
    static STAGE: OnceLock<u32> = OnceLock::new();
    *STAGE.get_or_init(|| match std::env::var("VICTORY_CARD_STEPS").ok().as_deref() {
        Some("1") => 1,
        Some("2") => 2,
        _ => 0,
    })
}

/// Whether a copy at its place in a list ([`place`]) is only in the way of
/// what is done on the card in front of the lists if that stands behind it in
/// them (`VICTORY_PLACED_ORDER=1`; off: wherever it stands), and a
/// submission where it does is cut behind the copy's list ([`cut_for`]). Off:
/// the case did not come up once in runs submit-1 to submit-3, so it has only
/// its tests behind it.
///
/// The fills of constant buffers read the title's ring (7,500 a frame in the
/// opening), and one copy of a few hundred bytes a frame writes into it at its
/// place in a list. The whole submission was refused for it, and stood 40 to
/// 60 ms until the flights had landed (run n19).
fn placed_order() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_PLACED_ORDER") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_ORDER"))
}

/// Whether a fill behind a copy at its place in a list that reads only bytes the copy writes is
/// done on the card out of the bytes the copy reads (`VICTORY_PLACED_READS=1`; off: the
/// submission is refused for it, [`BEHIND_PLACED`], and waits until the flights have landed).
///
/// In an early cutscene this was the one reason submissions were refused for:
/// 0.2 to 0.5 of them a frame, each a wait of about 30 ms for the card, 9 to 14 ms of every
/// frame of the submitting thread (runs v2q and cloud4, 2026-11-27, RTX 4070 SUPER: 37.9 ms a
/// frame where the title asks for 33.3).
///
/// Still off: one character's skin drawn as coloured noise and dark blocks on water in two of
/// four runs. Guards for what can make the source read differ from what the wait gave
/// ([`placed_guards`], [`placed_kept`], `PLACED_OTHER_COPY`) are counted on the frame-rate
/// line while it is on; what they are and how to test them: `docs/placed-reads.md`.
fn placed_reads() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_READS"))
}

/// Whether the faults of copies at their place under flights that remain past
/// [`placed_reads`]'s guards are closed (`VICTORY_PLACED_SAFE=1`; off by default, unmeasured).
/// Most of them also exist without [`placed_reads`], in every submission the card's steps take
/// or that is prepared with flights in the air; the switch makes them more common. See
/// `docs/placed-reads.md`, "Faults left after the first guards".
///
/// What it does, each counted on its own frame-rate line ([`Safe`]):
/// - A copy at its place into memory whose shaders' writes stay on the card
///   (`VICTORY_WC_NO_BACK`) is declared written when its list is recorded, so title memory gets
///   it at the landing in every submission, not only in those with moved fills
///   ([`placed_kept`] is then not needed). Into card memory with no CPU's side (`VICTORY_WC_BAR`)
///   a copy is not done at its place at all. The card's own copies ([`To::Copy`]) are declared
///   the same way, or refused into such memory.
/// - Every submission the card's steps take, moved fills or not, is refused ([`safe_guards`])
///   when: a copy at its place takes its source on the CPU while flights write it; a taken step
///   writes the source a copy at its place takes on the CPU; a step left on the CPU behind a
///   copy at its place whose bytes title memory is left without reads them; another host copy
///   of them is refreshed behind it.
/// - A moved fill whose bytes come from a copy out of upload memory is refused if it would read
///   a host copy that holds shaders' writes title memory lacks; one whose copy reads another
///   host copy than the card's step that wrote its source is refused.
/// - A copy at its place whose bytes title memory is left without is named, until its
///   submission lands, to the check that makes a later submission wait when it reads those
///   bytes through another host copy ([`copied_read`]); in its own submission a refresh of
///   another host copy over them makes it wait too (`place::read_by`).
pub(super) fn placed_safe() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_SAFE"))
}

/// What [`placed_safe`] did since the last frame-rate line.
#[derive(Clone, Copy)]
pub(super) enum Safe {
    /// Refused: a copy at its place takes its source on the CPU, which flights write
    /// ([`source_taken_in_air`]), in a submission without moved fills.
    SourceOnCpu,
    /// Refused: a step done on the card writes the source a copy at its place takes on the CPU.
    SourceTaken,
    /// Refused: a step left on the CPU behind a copy at its place reads its destination, which
    /// title memory does not hold yet.
    ReadBehind,
    /// Refused: another host copy of a copy at its place's destination refreshed behind it.
    Elsewhere,
    /// Refused: a moved fill would read a host copy holding shaders' writes title memory lacks,
    /// while its copy at its place took title memory.
    FillKept,
    /// Refused: a copy at its place reads another host copy than a card's step wrote its
    /// source into.
    SourceOtherCopy,
    /// Refused: a card's step copies into card memory with no CPU's side.
    CopyMapped,
    /// A submission prepared with flights in the air waited: another host copy of a copy at its
    /// place's destination is refreshed in it (`place::read_by`).
    RefreshWaited,
    /// A later submission found such bytes read through another host copy ([`copied_read`]).
    LeftRead,
    /// A copy at its place not done there: card memory with no CPU's side.
    NotPlaced,
    /// Copies at their place into write-combined memory declared written at recording.
    Declared,
    /// Their bytes.
    DeclaredBytes,
    /// The card's copies into such memory declared written.
    CardDeclared,
    /// Of `VICTORY_PLACED_READS`'s refusals for a step reading a copy's destination, those where
    /// every such step stands ahead of the copy (upstream #354 would let them through).
    ReaderAheadOnly,
}

static SAFE: [std::sync::atomic::AtomicU64; 14] = [const { std::sync::atomic::AtomicU64::new(0) }; 14];

pub(super) fn safe_counted(what: Safe) {
    safe_add(what, 1);
}

pub(super) fn safe_add(what: Safe, n: u64) {
    SAFE[what as usize].fetch_add(n, Ordering::Relaxed);
}

/// The guards of [`placed_safe`] over a submission whose steps `chosen` ([`plan`]) are done on
/// the card, moved fills or not; `written`: what flights may write. Counted.
fn safe_guards(does: &[Does], written: &[(usize, usize)], chosen: &[(usize, u32)]) -> Result<(), &'static str> {
    let mut taken = vec![false; does.len()];
    for &(i, _) in chosen {
        taken[i] = true;
    }
    if source_taken_in_air(does, written) {
        safe_counted(Safe::SourceOnCpu);
        return Err(PLACED_SOURCE_ON_CPU);
    }
    if source_written_on_card(does, written, &taken) {
        safe_counted(Safe::SourceTaken);
        return Err(SAFE_SOURCE_TAKEN);
    }
    if read_on_cpu_behind(does, written, &taken) {
        safe_counted(Safe::ReadBehind);
        return Err(SAFE_READ_BEHIND);
    }
    if refreshed_elsewhere_behind(does, written) {
        safe_counted(Safe::Elsewhere);
        return Err(PLACED_ELSEWHERE);
    }
    Ok(())
}

/// Why [`placed_safe`] refuses: a moved fill reads a host copy whose shaders' writes title memory
/// lacks, while its copy at its place took title memory.
const SAFE_FILL_KEPT: &str = "a moved fill reads shaders' writes its copy at its place did not take (VICTORY_PLACED_SAFE)";

/// Why [`placed_safe`] refuses: a copy at its place reads another host copy than the card's step
/// that writes its source.
const SAFE_SOURCE_OTHER: &str = "a copy at its place reads another host copy than a step on the card wrote (VICTORY_PLACED_SAFE)";

/// Why [`placed_safe`] refuses: the card's step would copy into card memory with no CPU's side.
const SAFE_COPY_MAPPED: &str = "a step on the card copies into card memory with no CPU's side (VICTORY_PLACED_SAFE, VICTORY_WC_BAR)";

/// With [`placed_safe`], for the card's copy `i` of `does` into host copy `to` at `[dst, dst +
/// len)`: refused if `to` is card memory with no CPU's side (what it copies would never reach
/// title memory: its write cannot be declared back), or if a copy at its place behind it reads
/// those bytes out of another host copy (it would not see this copy, done in `to` in front of
/// the lists). Into memory whose shaders' writes stay on the card (`VICTORY_WC_NO_BACK`) the
/// write is declared back ([`Shadow::gpu_writes_back`]): with only `gpu_writes` it never
/// reached title memory, and later fills on the CPU read what was there before.
fn safe_copy_into(does: &[Does], i: usize, to: &Arc<Shadow>, dst: usize, len: usize) -> Result<(), &'static str> {
    if to.keeps_writes() && to.mapped_only() {
        safe_counted(Safe::CopyMapped);
        return Err(SAFE_COPY_MAPPED);
    }
    let other = does[i + 1..].iter().any(|d| match *d {
        Does::Placed { src, len: n, scratch: false, .. } if meet((src, src + n), (dst, dst + len)) => {
            !crate::shadow::peek(src as u64, n as u64).is_some_and(|theirs| Arc::ptr_eq(&theirs, to))
        }
        _ => false,
    });
    if other {
        safe_counted(Safe::SourceOtherCopy);
        return Err(SAFE_SOURCE_OTHER);
    }
    Ok(())
}

/// Why [`safe_guards`] refuses: a step done on the card writes the source that a copy at its
/// place takes on the CPU at submission.
const SAFE_SOURCE_TAKEN: &str = "a step done on the card writes what a copy at its place takes on the CPU (VICTORY_PLACED_SAFE)";

/// Whether a step of `does` done on the card (`taken`) writes the source of a copy at its place
/// that takes it on the CPU at submission: out of upload memory, or into title memory as well
/// (nothing in the air touches it: `free`). Title memory does not hold what the card's step
/// writes until the landing, so ahead of the copy (the plan lets one through with
/// [`placed_order`] or moved fills) the copy, or title memory under it, gets the bytes from
/// before it. (Behind it [`plan`] refuses.)
fn source_written_on_card(does: &[Does], written: &[(usize, usize)], taken: &[bool]) -> bool {
    does.iter().any(|d| {
        let Does::Placed { dst, src, len, scratch, .. } = *d else {
            return false;
        };
        (scratch || !placed_in_air(written, dst, src, len))
            && does.iter().zip(taken).any(|(w, &t)| t && reads_writes(w).is_some_and(|(_, w)| w.0 < w.1 && meet(w, (src, src + len))))
    })
}

/// Why [`safe_guards`] refuses: a step on the CPU reads, behind it, what a copy at its place
/// leaves to the landing.
const SAFE_READ_BEHIND: &str = "a step on the CPU behind a copy at its place reads what it writes, under flights (VICTORY_PLACED_SAFE)";

/// Whether a step left on the CPU (not `taken`) stands behind a copy at its place that flights
/// keep out of title memory ([`placed_in_air`]) and reads its destination: a texture, expanded
/// vertices, a buffer copy, a fill, or a copy at its place that takes its source on the CPU
/// (out of upload memory, or into title memory when nothing in the air touches it). Title memory
/// holds the bytes from before the copy until the landing; waited for, it held the copy's.
/// A fill nothing in the air writes is not asked for, so the plan leaves it on the CPU when
/// another step got the submission taken.
///
/// Steps ahead of the copy are not refused: on the CPU and on the card alike they read the bytes
/// from before it, as in the list's order (upstream #354's point; [`placed_read_on_cpu`] keeps
/// refusing them for moved fills, and [`Safe::ReaderAheadOnly`] counts what that costs).
fn read_on_cpu_behind(does: &[Does], written: &[(usize, usize)], taken: &[bool]) -> bool {
    does.iter().enumerate().any(|(p, d)| {
        let Does::Placed { dst, src, len, .. } = *d else {
            return false;
        };
        placed_in_air(written, dst, src, len) && reads_behind(&does[p + 1..], &taken[p + 1..], (dst, dst + len), written)
    })
}

/// Whether a step of `does` not `taken` reads any of `range` on the CPU (`written`: what flights
/// may write, for copies at their place).
fn reads_behind(does: &[Does], taken: &[bool], range: (usize, usize), written: &[(usize, usize)]) -> bool {
    does.iter().zip(taken).any(|(r, &t)| {
        !t && match *r {
            Does::Read { from, to, .. } => meet((from, to), range),
            Does::Copy { src, len, .. } | Does::Fill { src, len, .. } => meet((src, src + len), range),
            Does::Placed { dst, src, len, scratch, .. } => {
                (scratch || !placed_in_air(written, dst, src, len)) && meet((src, src + len), range)
            }
            _ => false,
        }
    })
}

/// For [`Safe::ReaderAheadOnly`]: whether no step behind any copy at its place in the air reads
/// its destination (so every reader [`placed_read_on_cpu`] found stands ahead of it).
fn readers_ahead_only(does: &[Does], written: &[(usize, usize)]) -> bool {
    let none = vec![false; does.len()];
    !does.iter().enumerate().any(|(p, d)| {
        let Does::Placed { dst, src, len, .. } = *d else {
            return false;
        };
        placed_in_air(written, dst, src, len)
            && (reads_behind(&does[p + 1..], &none[p + 1..], (dst, dst + len), written)
                || does[p + 1..].iter().any(|r| matches!(*r, Does::Placed { src: s, len: n, .. } if meet((s, s + n), (dst, dst + len)))))
    })
}

/// Whether the list of steps done on the card is recorded on a thread of its own,
/// `victory-card-rec` (`VICTORY_CARD_REC=1`; off: on the submitting thread, as before). Upstream
/// readmet3xt-lab/foxhound#404 (leixner): card_steps 5.2 to 3.3 ms and the submitting thread 41.5
/// to 37.0 ms p50 on a Ryzen 7 5700X + RTX 3070, not measured here yet.
///
/// What is decided (the steps, their places, the refreshes, the declared writes) is still
/// decided on the submitting thread; only the copies and barriers into the list and its close go
/// aside. The list goes to the queue only after that recording is done: a submission sent by the
/// submitting thread waits for it before it is sent, a published one ([`split_send`]) on the
/// sender, after its preludes ([`prep_split`]) and slots. Only a list whose close would record
/// nothing of its own ([`HostList::close_bare`]) is recorded aside; any other is recorded and
/// closed here, as before, and counted on the frame-rate line.
pub(super) fn record_aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_CARD_REC"))
}

/// With [`record_aside`], since the last frame-rate line: lists recorded aside, and those
/// recorded here because their close had something of its own to record.
static ASIDE: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

/// Set when a list recorded aside ([`record_aside`]) is closed.
type Recorded = Arc<(Mutex<bool>, std::sync::Condvar)>;

/// What `victory-card-rec` records ([`record_aside`]): the levels of [`record`], with the buffers
/// held until it is done.
struct CardRecordJob {
    list: ID3D12GraphicsCommandList,
    between: ID3D12Resource,
    levels: Vec<CardLevel>,
}

/// One level's reads and writes for [`record`], the buffers held.
type CardLevel = (Vec<(ID3D12Resource, u64, u64, u64)>, Vec<(ID3D12Resource, u64, u64, u64)>);

// SAFETY: D3D12 objects are free-threaded; the list is recorded by this job
// alone: nothing else records into it, sends it or resets it until its
// [`Recorded`] is set ([`Taken::wait_recorded`]).
unsafe impl Send for CardRecordJob {}

impl CardRecordJob {
    fn run(self) {
        for (i, (reads, writes)) in self.levels.iter().enumerate() {
            let reads: Vec<(&ID3D12Resource, u64, u64, u64)> = reads.iter().map(|(b, o, a, l)| (b, *o, *a, *l)).collect();
            let writes: Vec<(&ID3D12Resource, u64, u64, u64)> = writes.iter().map(|(b, o, a, l)| (b, *o, *a, *l)).collect();
            record(i == 0, &self.list, &self.between, &reads, &writes);
        }
        // SAFETY: the open list this job alone records (see above).
        if let Err(e) = unsafe { self.list.Close() } {
            fail(format_args!(
                "a host card_steps command list did not close ({e}): a command recorded into it was invalid"
            ));
        }
    }
}

/// `job` done on `victory-card-rec` (started at the first); here if the thread could not be made.
fn record_async(job: CardRecordJob) -> Recorded {
    type Task = Box<dyn FnOnce() + Send>;
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Task>>>> = OnceLock::new();
    let done: Recorded = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let signal = done.clone();
    let task: Task = Box::new(move || {
        job.run();
        *signal.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
        signal.1.notify_all();
    });
    let thread = THREAD.get_or_init(|| {
        let (send, recv) = std::sync::mpsc::channel::<Task>();
        std::thread::Builder::new()
            .name("victory-card-rec".into())
            .spawn(move || {
                crate::cores::keep_helper_on_fast_cores("victory-card-rec");
                for task in recv {
                    task();
                }
            })
            .ok()
            .map(|_| Mutex::new(send))
    });
    match thread {
        Some(send) => {
            if let Err(err) = send.lock().unwrap_or_else(|e| e.into_inner()).send(task) {
                (err.0)();
            }
        }
        None => task(),
    }
    done
}

/// Until `recorded` is set.
pub(super) fn wait_recorded(recorded: &Recorded) {
    let mut finished = recorded.0.lock().unwrap_or_else(|e| e.into_inner());
    while !*finished {
        finished = recorded.1.wait(finished).unwrap_or_else(|e| e.into_inner());
    }
}

/// Fills of `does` that stand behind a copy at its place, read nothing but bytes it writes and
/// would have to be done on the card (flights write what the copy reads or writes, or what
/// the fill reads): they are made to read the same bytes where the copy takes them from.
/// Returns how many.
///
/// A fill done on the card is done in front of all the lists, the copy at its place in one:
/// the fill would read the destination as it was before the copy. What the copy puts there
/// is its source as the submission finds it (so the CPU does it too, when the submission
/// waits: [`place::Placed`] puts the source's bytes into title memory, the fill reads them
/// there), and that the card holds in front of the lists.
///
/// Left as it is, and refused as before: a fill that reads more than the copy wrote, one
/// whose memory cannot be given bytes on the card, and one with a buffer copy between the
/// copy at its place and itself that writes what either of them reads. Of copies in a row
/// (one reads what one ahead of it wrote), also a buffer copy anywhere between the first of
/// them and the fill that writes what that first one read ([`Guard::Chain`]; before, only
/// copies up to the next copy in the row were looked at): the fill, put behind it on the
/// card, would read its bytes, the copy at its place read those before it.
///
/// The fills moved, each with the copies its bytes were followed back through.
/// See `docs/placed-reads.md`.
fn read_behind_placed(does: &mut [Does], written: &[(usize, usize)]) -> Vec<Moved> {
    let placed: Vec<(usize, (usize, usize), usize)> = does
        .iter()
        .enumerate()
        .filter_map(|(i, d)| match *d {
            Does::Placed { dst, src, len, .. } => Some((i, (dst, dst + len), src)),
            _ => None,
        })
        .collect();
    if placed.is_empty() {
        return Vec::new();
    }
    let mut moved = Vec::new();
    for i in 0..does.len() {
        let Does::Fill { src, len, asked, to: true } = does[i] else {
            continue;
        };
        // From the fill back: each copy at its place whose bytes it reads (a copy may read
        // what one ahead of it wrote).
        let (mut at, mut before, mut waits) = (src, i, asked);
        let mut links = Vec::new();
        let found = loop {
            let Some(&(p, to, from)) = placed.iter().rev().find(|&&(p, to, _)| p < before && meet(to, (at, at + len))) else {
                break before < i;
            };
            // What the copy wrote is changed again before the one behind it (or the fill)
            // reads it.
            if at < to.0 || at + len > to.1 || copied_over(&does[p + 1..before], (at, at + len)) {
                break false;
            }
            waits |= touches(written, to.0, to.1) || touches(written, from, from + (to.1 - to.0));
            (at, before) = (from + (at - to.0), p);
            links.push(p);
        };
        // What the last copy read is changed between it and the fill: the fill done on the
        // card would be put behind that change. (What a nearer copy read may change behind
        // it: the fill no longer reads that.)
        let found = found && {
            let over = copied_over(&does[before + 1..i], (at, at + len));
            if over && links.len() > 1 {
                guarded(Guard::Chain, 1);
            }
            !over
        };
        // (Nothing in the air writes any of it: title memory has the copy's bytes, the CPU's
        // fill reads them there.)
        if found && waits {
            does[i] = Does::Fill { src: at, len, asked: true, to: true };
            moved.push(Moved { fill: i, links });
        }
    }
    if !moved.is_empty() {
        DONE[4].fetch_add(moved.len() as u64, Ordering::Relaxed);
    }
    moved
}

/// A fill [`read_behind_placed`] made read where copies at their place take their bytes
/// from: its place among the steps, and those of the copies, nearest first.
#[derive(Debug, PartialEq, Eq)]
struct Moved {
    fill: usize,
    links: Vec<usize>,
}

/// Whether a buffer copy of `steps` writes any of `range`.
fn copied_over(steps: &[Does], range: (usize, usize)) -> bool {
    steps.iter().any(|d| matches!(*d, Does::Copy { dst, len, .. } if meet((dst, dst + len), range)))
}

/// Whether flights may write the source or the destination of a copy at its place: its
/// submission, not waited for, leaves title memory to the landing (`place::Placed::prepare`
/// is not `free`).
fn placed_in_air(written: &[(usize, usize)], dst: usize, src: usize, len: usize) -> bool {
    touches(written, src, src + len) || touches(written, dst, dst + len)
}

/// Why a submission with fills moved by [`read_behind_placed`] is refused: a copy at its place
/// takes its source from title memory on the CPU, and flights may write that source.
const PLACED_SOURCE_ON_CPU: &str = "a copy at its place takes its source on the CPU, which flights write (VICTORY_PLACED_READS)";

/// Whether a copy at its place takes its source on the CPU at submission (out of the list's
/// upload memory) while flights may write that source ([`place::Waits::Yes`]).
///
/// Waited for, the upload memory takes the source once they have landed. Not waited for
/// (the fills behind the copy moved), it takes title memory as it is, without what they
/// write: the copy on the card puts older bytes than the moved fills read, and the landing
/// puts them into title memory.
fn source_taken_in_air(does: &[Does], written: &[(usize, usize)]) -> bool {
    does.iter().any(|d| matches!(*d, Does::Placed { src, len, scratch: true, .. } if touches(written, src, src + len)))
}

/// Why a submission with fills moved by [`read_behind_placed`] is refused: another host copy
/// of a copy at its place's destination is brought up to date behind it.
const PLACED_ELSEWHERE: &str = "another host copy of what a copy at its place writes is refreshed behind it (VICTORY_PLACED_READS)";

/// Whether a step behind a copy at its place, which flights keep out of title memory until
/// they land ([`placed_in_air`]), refreshes a host copy other than the copy's destination over
/// its bytes: it takes title memory, which does not hold them; waited for, it did.
fn refreshed_elsewhere_behind(does: &[Does], written: &[(usize, usize)]) -> bool {
    does.iter().enumerate().any(|(p, d)| {
        let Does::Placed { dst, src, len, shadow, .. } = *d else {
            return false;
        };
        placed_in_air(written, dst, src, len) && elsewhere(&does[p + 1..], shadow, dst, dst + len)
    })
}

/// Why a submission with fills moved by [`read_behind_placed`] is refused: the moved fill would
/// read another host copy than the one the copy at its place copies out of.
const PLACED_OTHER_COPY: &str = "a moved fill reads another host copy than its copy at its place (VICTORY_PLACED_READS)";

/// Why a submission with fills moved by [`read_behind_placed`] is refused: the destination of a
/// copy at its place is card memory with no CPU's side, which title memory cannot be given
/// what the card puts there.
const PLACED_MAPPED: &str = "a copy at its place writes card memory with no CPU's side (VICTORY_PLACED_READS, VICTORY_WC_BAR)";

/// What the guards of `VICTORY_PLACED_READS` did since the last frame-rate line (see
/// `docs/placed-reads.md`, "Reading the counters").
#[derive(Clone, Copy)]
enum Guard {
    /// A fill not moved: a buffer copy between a copy in a row and the fill writes what
    /// that copy read.
    Chain,
    /// Refused: [`PLACED_READER`].
    Reader,
    /// Refused: [`PLACED_SOURCE_ON_CPU`].
    SourceOnCpu,
    /// Refused: [`PLACED_ELSEWHERE`].
    Elsewhere,
    /// Refused: [`PLACED_OTHER_COPY`].
    OtherCopy,
    /// Refused: [`PLACED_MAPPED`].
    Mapped,
    /// Not refused: a copy at its place into write-combined memory whose shaders' writes stay
    /// on the card (`VICTORY_WC_NO_BACK`) is declared written by our list, so the landing
    /// puts its bytes into title memory.
    Declared,
}

static GUARDS: [std::sync::atomic::AtomicU64; 7] = [const { std::sync::atomic::AtomicU64::new(0) }; 7];

fn guarded(guard: Guard, n: u64) {
    GUARDS[guard as usize].fetch_add(n, Ordering::Relaxed);
}

/// The guards that refuse a whole submission with moved fills, before its plan, if one does.
fn placed_guards(does: &[Does], written: &[(usize, usize)]) -> Result<(), &'static str> {
    if placed_read_on_cpu(does, written) {
        guarded(Guard::Reader, 1);
        if readers_ahead_only(does, written) {
            safe_counted(Safe::ReaderAheadOnly);
        }
        return Err(PLACED_READER);
    }
    if source_taken_in_air(does, written) {
        guarded(Guard::SourceOnCpu, 1);
        return Err(PLACED_SOURCE_ON_CPU);
    }
    if refreshed_elsewhere_behind(does, written) {
        guarded(Guard::Elsewhere, 1);
        return Err(PLACED_ELSEWHERE);
    }
    Ok(())
}

/// Why a submission whose fills read where a copy at its place does ([`read_behind_placed`]) is
/// refused all the same.
const PLACED_READER: &str = "a step other than a fill done on the card reads what a copy at its place writes";

/// Whether a step reads the destination of a copy at its place whose source or destination
/// flights may write: title memory does not hold that copy's bytes until they have landed
/// (`place::Placed`), so a texture, expanded vertices, a buffer copy or a fill that reads them
/// there reads what was there before. Without [`read_behind_placed`] the fills behind the copy
/// had the submission refused, and it waited; with them out of the way nothing did.
/// Seen as one character's skin drawn as coloured noise for some seconds in an early scene (runs
/// d1 and rel2b of 2026-11-27, not in v5q and v6q with the same switches).
fn placed_read_on_cpu(does: &[Does], written: &[(usize, usize)]) -> bool {
    does.iter().enumerate().any(|(p, d)| {
        let Does::Placed { dst, src, len, .. } = *d else {
            return false;
        };
        if !placed_in_air(written, dst, src, len) {
            return false;
        }
        let to = (dst, dst + len);
        does.iter().enumerate().any(|(i, r)| match *r {
            Does::Read { from, to: end, .. } => meet((from, end), to),
            Does::Copy { src, len: n, .. } | Does::Fill { src, len: n, .. } => meet((src, src + n), to),
            Does::Placed { src, len: n, .. } => i != p && meet((src, src + n), to),
            _ => false,
        })
    })
}

/// Of a submission with fills moved by [`read_behind_placed`]: the copies at their place
/// ([`placed_in_air`]) whose destination's host copy keeps what shaders write on the card
/// (`Shadow::keeps_writes`: `VICTORY_WC_NO_BACK`), as (host copy, destination, bytes); or why
/// the submission is refused ([`PLACED_MAPPED`]).
///
/// Such a copy declares no write (`Shadow::gpu_writes`): title memory takes its bytes only
/// from `place::Placed::prepare` at submission, which leaves them to the landing when flights
/// may write source or destination. Waited for, they had landed and title memory took them;
/// not waited for, nothing ever put them there. Later fills on the CPU then read the bytes the
/// destination held before, and a refresh of a page the title writes beside them (write-combined
/// pages go up whole) puts those back over what the card copied. Declared written by our list,
/// the landing compares and puts what the card copied into title memory, and until then no
/// refresh writes over it, as for any shader's write.
fn placed_kept(
    does: &[Does],
    steps: &[(usize, usize)],
    runs: &[&HostList],
    written: &[(usize, usize)],
) -> Result<Vec<(Arc<Shadow>, usize, usize)>, &'static str> {
    let mut kept = Vec::new();
    for (j, d) in does.iter().enumerate() {
        let Does::Placed { dst, src, len, .. } = *d else {
            continue;
        };
        if !placed_in_air(written, dst, src, len) {
            continue;
        }
        let (list, at) = steps[j];
        let Some(list) = runs.iter().find(|l| std::ptr::from_ref::<HostList>(l) as usize == list) else {
            continue;
        };
        let shadow = match list.deferred().copies.get(at) {
            Some(Step::Placed(p)) => p.shadow.clone(),
            _ => continue,
        };
        if !shadow.keeps_writes() {
            continue;
        }
        if shadow.mapped_only() {
            guarded(Guard::Mapped, 1);
            return Err(PLACED_MAPPED);
        }
        kept.push((shadow, dst, len));
    }
    Ok(kept)
}

/// Why [`plan`] refuses for [`place`].
const BEHIND_PLACED: &str = "a copy at its place in a list writes what it reads, or reads or writes what it writes";

/// The bytes of our buffer between reading and writing: what one submission
/// may do this way (each place read once, however many fills take it).
const BETWEEN: u64 = 4 << 20;

/// The most steps of a submission done this way.
const MOST: usize = 16384;

/// The most bytes between two places of one host copy read by one copy into
/// the buffer between (`VICTORY_CARD_STEPS_JOIN`, 4096 when unset; 0: each
/// place its own copy, as before).
///
/// A frame's 2,000-5,000 fills of constant buffers read some hundreds of
/// bytes each out of the title's ring, one after the other: each was a copy
/// of its own on the card, and with the copy back out of it 10,000 commands
/// a frame of the card's ~11,000 (run of 2026-11-28 04:05, the card 92 %
/// busy in the drive). The gaps are copied too (into our buffer only: no
/// step reads them), and the refresh of the host copy covers them already
/// (it runs from the first range read to the last).
fn join_gap() -> usize {
    static GAP: OnceLock<usize> = OnceLock::new();
    *GAP.get_or_init(|| {
        std::env::var("VICTORY_CARD_STEPS_JOIN").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(4096)
    })
}

/// A range of a host copy that steps read, and where it goes in the buffer
/// between ([`lay_out`]).
#[derive(Clone, Copy, Debug, Default)]
struct Place {
    /// The host copy, by its address.
    from: usize,
    src: usize,
    len: usize,
    level: u32,
    /// Read through a descriptor slot: a constant buffer view, whose address
    /// must lie on 256 bytes.
    slot: bool,
    at: u64,
}

/// One copy into the buffer between: of the host copy that place `first`
/// reads, `[src, src + len)` to `at`.
#[derive(Debug)]
struct Span {
    first: usize,
    src: usize,
    len: usize,
    level: u32,
    at: u64,
}

/// Lays out the places in the buffer between (sets their `at`) and returns
/// the copies that bring them there: the places of one host copy and level
/// in address order, one copy for each run whose gaps are at most `gap`
/// bytes. A place in a run lies as far from the run's start as its address
/// does, and a run starts at an offset that is its address's modulo 256, so
/// a place on 256 bytes in title memory is on 256 bytes here too. A place
/// read by a slot whose address is not on 256 bytes gets a copy of its own
/// at an offset on 256 bytes, as every place did with no joining (`gap` 0
/// keeps that for all).
fn lay_out(places: &mut [Place], gap: usize) -> Vec<Span> {
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by_key(|&i| (places[i].from, places[i].level, places[i].src));
    let mut spans: Vec<Span> = Vec::new();
    // Whether the last span takes more places.
    let mut open = false;
    let mut end = 0u64;
    for i in order {
        let p = places[i];
        let mirrored = gap > 0 && (!p.slot || p.src.is_multiple_of(256));
        let joins = open
            && mirrored
            && spans.last().is_some_and(|s| {
                places[s.first].from == p.from && s.level == p.level && p.src <= s.src + s.len + gap
            });
        if joins {
            let s = spans.last_mut().unwrap_or_else(|| unreachable!());
            s.len = s.len.max(p.src + p.len - s.src);
            places[i].at = s.at + (p.src - s.src) as u64;
            end = end.max(s.at + s.len as u64);
        } else {
            let base = end.next_multiple_of(256);
            let at = if mirrored { base + (p.src % 256) as u64 } else { base };
            places[i].at = at;
            spans.push(Span { first: i, src: p.src, len: p.len, level: p.level, at });
            end = at + p.len as u64;
            open = mirrored;
        }
    }
    spans
}

/// How a fill's bytes get where its list reads them, if the card brings
/// them.
#[derive(Clone)]
pub(super) enum FillTo {
    /// A descriptor slot that shows the fill's memory, and nothing else does
    /// (title heap, slot): it is made to show our buffer instead.
    Slot(usize, u32),
    /// A buffer the card can write, filled from its beginning.
    Buffer(ID3D12Resource),
}

/// Title memory something in the air writes: the host copy it goes through
/// (`None`: none, the bytes reach title memory when the flight lands), from,
/// to, and whether it is the destination of a copy done here.
pub(super) struct Writer {
    shadow: Option<Arc<Shadow>>,
    from: usize,
    to: usize,
    copy: bool,
    /// A copy at its place whose bytes title memory is left without until it lands
    /// (`place::left_in_air`, [`placed_safe`]).
    left: bool,
}

/// What `items` of the line write.
pub(super) fn writers(items: &[Late]) -> Vec<Writer> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Late::Run(flight) => {
                for (shadow, ranges) in &flight.back {
                    out.extend(ranges.iter().map(|&(from, to)| Writer {
                        shadow: Some(shadow.clone()),
                        from,
                        to,
                        copy: false,
                        left: false,
                    }));
                }
                for &i in &flight.order {
                    for &(_, at, [row, rows, pitch]) in &flight.lists[i].host().deferred().backs {
                        out.push(Writer {
                            shadow: None,
                            from: at,
                            to: at + rows.saturating_sub(1) * pitch + row,
                            copy: false,
                            left: false,
                        });
                    }
                }
                out.extend(flight.own.iter().flat_map(Taken::copied));
            }
            Late::Write(at, _, bytes) => out.push(Writer {
                shadow: None,
                from: *at,
                to: *at + *bytes,
                copy: false,
                left: false,
            }),
            Late::Signal(..) => {}
        }
    }
    out
}

/// The destinations of copies done here that have not landed; with [`placed_safe`], also of
/// copies at their place whose bytes title memory was left without (`place::left_in_air`).
pub(super) fn copies(line: &Line) -> Vec<Writer> {
    let mut out = Vec::new();
    if stage() >= 2 {
        let flying = line.line.iter().filter_map(|l| match l {
            Late::Run(flight) => flight.own.as_ref(),
            _ => None,
        });
        let landing = line.landing.iter().filter(|w| w.copy).map(|w| Writer {
            shadow: w.shadow.clone(),
            ..*w
        });
        out.extend(flying.flat_map(Taken::copied).chain(landing));
    }
    if placed_safe() {
        let sent = line.line.iter().filter_map(|l| match l {
            Late::Run(flight) => Some(flight.number),
            _ => None,
        });
        out.extend(place::left_in_air(sent.max().unwrap_or(0)).into_iter().map(|(shadow, from, to)| Writer {
            shadow: Some(shadow),
            from,
            to,
            copy: true,
            left: true,
        }));
    }
    out
}

/// Whether `runs` refresh another host copy of a destination in `copies`,
/// or read it in a step that flights are not waited for otherwise
/// (`Step::Host`): that reads title memory, where the copy is not yet.
pub(super) fn copied_read(copies: &[Writer], runs: &[&HostList]) -> bool {
    if copies.is_empty() {
        return false;
    }
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| match step {
            Step::Refresh(shadow, at, len) => copies
                .iter()
                .any(|w| w.from < *at + *len && *at < w.to && w.shadow.as_ref().is_none_or(|s| !Arc::ptr_eq(s, shadow))),
            Step::Host(_, (from, to)) => copies.iter().any(|w| w.from < *to && *from < w.to),
            Step::Plane((at, len), _) => copies.iter().any(|w| w.from < at.saturating_add(*len) && *at < w.to),
            _ => false,
        })
    })
}

/// What a step of a submission does to title memory, as the plan sees it.
/// `asked`: flights in the air stop it from being done on the CPU now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Copy { dst: usize, src: usize, len: usize, asked: bool },
    /// `to`: its memory can be given the bytes on the card.
    Fill { src: usize, len: usize, asked: bool, to: bool },
    /// Another read on the CPU (a texture, vertices expanded).
    Read { from: usize, to: usize, asked: bool },
    /// A refresh of a host copy (named by its address).
    Refresh { shadow: usize, from: usize, to: usize },
    /// A copy that its list does on the card ([`place`]). `scratch`: out of the list's
    /// upload memory, which takes the source on the CPU at submission
    /// (`place::Placed::source_on_cpu`); `shadow`: the destination's host copy, by its
    /// address.
    Placed { dst: usize, src: usize, len: usize, scratch: bool, shadow: usize },
    /// Anything, anywhere.
    Run,
}

fn meet(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// The bytes `d` reads and writes as a copy or a fill (empty ranges for
/// what it does not).
fn reads_writes(d: &Does) -> Option<((usize, usize), (usize, usize))> {
    match *d {
        Does::Copy { dst, src, len, .. } => Some(((src, src + len), (dst, dst + len))),
        Does::Fill { src, len, .. } => Some(((src, src + len), (0, 0))),
        _ => None,
    }
}

fn touched(ranges: &[(usize, usize)], r: (usize, usize)) -> bool {
    touches(ranges, r.0, r.1)
}

/// The steps of `does` (by place) to be done on the card, in order, each
/// with its level; or why not. All that are asked for, and every copy and
/// fill that is in the way of one that is done there: it writes what that
/// one reads or writes, or reads what it writes, whichever comes first. So
/// what is left on the CPU writes none of their bytes, and reads of them
/// only what a taken copy has not been told to write yet: bytes a step
/// ahead of it reads, in title memory as it is.
///
/// `behind`: for [`BEHIND_PLACED`], the copy at its place and the first step
/// behind it that is in its way.
///
/// Steps of a level are done together, every read before every write; a
/// step that writes what an earlier one reads or writes, or reads what it
/// writes, is of a higher level. Our list does them level by level.
fn plan(does: &[Does], stage: u32, by_order: bool, behind: &mut Option<(usize, usize)>) -> Result<Vec<(usize, u32)>, &'static str> {
    let takes = |d: &Does| match *d {
        Does::Copy { .. } if stage < 2 => Err("a buffer copy (VICTORY_CARD_STEPS=2 does it on the card)"),
        Does::Fill { to: false, .. } => Err("a fill of memory the card cannot be given the bytes of"),
        _ => Ok(()),
    };
    let has_copy = does.iter().any(|d| matches!(d, Does::Copy { .. }));
    let has_placed = does.iter().any(|d| matches!(d, Does::Placed { .. }));
    let mut taken = vec![false; does.len()];
    let (mut read, mut written) = (Vec::new(), Vec::new());
    let mut more = Vec::new();
    for (i, d) in does.iter().enumerate() {
        match *d {
            Does::Run => return Err("a step of ours runs"),
            Does::Read { asked: true, .. } => return Err("a texture reads it"),
            Does::Copy { asked: true, .. } | Does::Fill { asked: true, .. } => more.push(i),
            _ => {}
        }
    }
    while !more.is_empty() {
        // (Joined once for the round: one by one the 2,800 fills of a frame
        // sorted the ranges each time, 16 ms of the submitting thread.)
        let (mut reads, mut writes) = (Vec::new(), Vec::new());
        for i in std::mem::take(&mut more) {
            takes(&does[i])?;
            taken[i] = true;
            if let Some((r, w)) = reads_writes(&does[i]) {
                if w.0 < w.1 && meet(r, w) {
                    return Err("a copy onto itself");
                }
                if has_copy || has_placed {
                    reads.push(r);
                }
                if w.0 < w.1 {
                    writes.push(w);
                }
            }
        }
        if !reads.is_empty() {
            join_ranges(&mut read, reads);
        }
        if !writes.is_empty() {
            join_ranges(&mut written, writes);
        }
        if taken.iter().filter(|t| **t).count() > MOST {
            return Err("too many steps depend on it");
        }
        if !written.is_empty() || has_copy {
            for (i, d) in does.iter().enumerate() {
                // A fill that cannot be taken is looked at below.
                if taken[i] || matches!(d, Does::Fill { to: false, .. }) {
                    continue;
                }
                if let Some((r, w)) = reads_writes(d)
                    && (touched(&written, r) || touched(&written, w) || touched(&read, w))
                {
                    more.push(i);
                }
            }
        }
    }
    // A copy at its place in a list comes after what is done in front of all
    // of them: as it should after the steps ahead of it, but not after those
    // behind it that read or write its bytes.
    if has_placed {
        for (p, d) in does.iter().enumerate() {
            if let Does::Placed { dst, src, len, .. } = *d
                && (touched(&read, (dst, dst + len)) || touched(&written, (dst, dst + len)) || touched(&written, (src, src + len)))
            {
                let (to, from) = ((dst, dst + len), (src, src + len));
                let in_the_way = |i: usize| {
                    reads_writes(&does[i]).is_some_and(|(r, w)| meet(r, to) || w.0 < w.1 && (meet(w, to) || meet(w, from)))
                };
                let found = (p + 1..does.len()).find(|&i| taken[i] && in_the_way(i));
                *behind = found.map(|i| (p, i));
                if !by_order || found.is_some() {
                    return Err(BEHIND_PLACED);
                }
            }
        }
    }
    let order: Vec<usize> = (0..does.len()).filter(|&i| taken[i]).collect();
    // What stays on the CPU and reads what an earlier taken copy writes
    // would read it too early.
    if !written.is_empty() {
        let mut behind: Vec<(usize, usize)> = Vec::new();
        let mut behind_dirty = false;
        for (i, d) in does.iter().enumerate() {
            if taken[i] {
                if let Some((_, w)) = reads_writes(d)
                    && w.0 < w.1
                {
                    behind.push(w);
                    behind_dirty = true;
                }
                continue;
            }
            match *d {
                Does::Read { from, to, .. } => {
                    if behind_dirty {
                        let pending = std::mem::take(&mut behind);
                        join_ranges(&mut behind, pending);
                        behind_dirty = false;
                    }
                    if touched(&behind, (from, to)) {
                        return Err("a texture or expanded vertices read what it writes");
                    }
                }
                Does::Fill { src, len, .. } => {
                    if behind_dirty {
                        let pending = std::mem::take(&mut behind);
                        join_ranges(&mut behind, pending);
                        behind_dirty = false;
                    }
                    if touched(&behind, (src, src + len)) {
                        return Err("a fill of memory the card cannot be given the bytes of reads what it writes");
                    }
                }
                _ => {}
            }
        }
    }
    let mut out: Vec<(usize, u32)> = Vec::with_capacity(order.len());
    // The copies among them, which alone put others behind them or have to
    // stand behind others.
    let mut copies: Vec<usize> = Vec::new();
    for &i in &order {
        let Some((r, w)) = reads_writes(&does[i]) else {
            continue;
        };
        let writes = w.0 < w.1;
        let mut level = 0;
        // Behind what writes what this reads or writes, and, if this
        // writes, behind what reads it.
        if writes {
            for (j, at) in out.iter().copied() {
                let Some((jr, jw)) = reads_writes(&does[j]) else {
                    continue;
                };
                if at >= level && (meet(jw, r) || meet(jw, w) || meet(jr, w)) {
                    level = at + 1;
                }
            }
        } else if !copies.is_empty() {
            for &k in &copies {
                let (j, at) = out[k];
                let Some((jr, jw)) = reads_writes(&does[j]) else {
                    continue;
                };
                if at >= level && (meet(jw, r) || meet(jw, w) || meet(jr, w)) {
                    level = at + 1;
                }
            }
        }
        if writes {
            copies.push(out.len());
        }
        out.push((i, level));
    }
    Ok(out)
}

/// Whether a refresh of `does` brings a host copy other than `shadow` up to
/// date in `[from, to)`.
fn elsewhere(does: &[Does], shadow: usize, from: usize, to: usize) -> bool {
    does.iter().any(|d| match *d {
        Does::Refresh { shadow: s, from: a, to: b } => s != shadow && meet((a, b), (from, to)),
        _ => false,
    })
}

/// The host copy that holds `[from, to)` on the card once what `writers`
/// write is there: the one they all write it through, or without any the
/// one shaders would be given.
fn holder(writers: &[Writer], from: usize, to: usize) -> Result<Arc<Shadow>, &'static str> {
    let mut found: Option<&Arc<Shadow>> = None;
    for w in writers.iter().filter(|w| meet((w.from, w.to), (from, to))) {
        match (&w.shadow, found) {
            (None, _) => return Err("a read-back or a value behind a flight is written there"),
            (Some(s), Some(f)) if !Arc::ptr_eq(s, f) => return Err("flights write it through two host copies"),
            (Some(s), _) => found = Some(s),
        }
    }
    let shadow = match found {
        Some(s) => s.clone(),
        None => crate::shadow::find(from as u64, (to - from) as u64).ok_or("no host copy of it")?,
    };
    let (start, len) = shadow.span();
    if shadow.in_place() || (from as u64) < start || to as u64 > start + len {
        return Err("no host copy holds all of it");
    }
    Ok(shadow)
}

/// What the steps of `runs` do, and which step each is (its list by address,
/// its place in it). `written`: what flights may write.
fn does_of(written: &[(usize, usize)], runs: &[&HostList]) -> (Vec<Does>, Vec<(usize, usize)>) {
    let (does, steps, _) = does_and_fills(written, runs, false);
    (does, steps)
}

/// [`does_of`], and with `fills` where each fill goes ([`FillTo`], `None` for
/// every other step), read in the same walk under each list's lock: one
/// look-up and lock per fill afterwards was some 6,500 a frame on the
/// submitting thread.
fn does_and_fills(
    written: &[(usize, usize)],
    runs: &[&HostList],
    fills: bool,
) -> (Vec<Does>, Vec<(usize, usize)>, Vec<Option<FillTo>>) {
    let mut does = Vec::new();
    let mut dests = Vec::new();
    // Which step each is. One list's lock at a time: a submission may
    // name a list twice.
    let mut steps = Vec::new();
    for list in runs {
        for (i, step) in list.deferred().copies.iter().enumerate() {
            does.push(match step {
                &Step::Copy(dst, src, len) => Does::Copy {
                    dst,
                    src,
                    len,
                    asked: copy_blocked(written, dst, src, len).is_some(),
                },
                Step::Fill(_, src, len, to) => Does::Fill {
                    src: *src,
                    len: *len,
                    asked: read_blocked(written, *src, *len),
                    to: to.is_some(),
                },
                Step::Texture(staging) => {
                    let (at, len) = staging.memory();
                    Does::Read {
                        from: at,
                        to: at + len,
                        asked: touches(written, at, at + len),
                    }
                }
                &Step::Plane((at, len), _) => Does::Read {
                    from: at,
                    to: at.saturating_add(len),
                    asked: touches(written, at, at.saturating_add(len)),
                },
                &Step::Host(_, (from, to)) if from < to => Does::Read { from, to, asked: false },
                Step::Refresh(shadow, at, len) => Does::Refresh {
                    shadow: Arc::as_ptr(shadow) as usize,
                    from: *at,
                    to: *at + *len,
                },
                Step::Run(_) => Does::Run,
                Step::Placed(p) => Does::Placed {
                    dst: p.dst,
                    src: p.src,
                    len: p.len,
                    scratch: p.source_on_cpu(),
                    shadow: Arc::as_ptr(&p.shadow) as usize,
                },
                Step::GpuWrite(..) | Step::Host(..) => continue,
            });
            steps.push((std::ptr::from_ref::<HostList>(list) as usize, i));
            if fills {
                dests.push(match step {
                    Step::Fill(_, _, _, to) => to.clone(),
                    _ => None,
                });
            }
        }
    }
    (does, steps, dests)
}

/// With flights in the air: before which of `runs` the submission is cut so
/// that what reads or writes the bytes of a copy at its place in an earlier
/// list ([`BEHIND_PLACED`]) is done on the card in front of a submission of
/// its own, behind that copy.
pub(super) fn cut_for(runs: &[&HostList]) -> Option<usize> {
    if stage() == 0 || !relay_exact() || !placed_order() || runs.len() < 2 {
        return None;
    }
    // (Most submissions have none.)
    let first = runs.iter().position(|l| l.deferred().copies.iter().any(|s| matches!(s, Step::Placed(_))))?;
    if first + 1 == runs.len() {
        return None;
    }
    let written = line().written.clone();
    blocked_by(&written, runs, false)?;
    let (does, steps) = does_of(&written, runs);
    let mut behind = None;
    if plan(&does, stage(), true, &mut behind) != Err(BEHIND_PLACED) {
        return None;
    }
    let (placed, reader) = behind?;
    let place = |i: usize| runs.iter().position(|l| std::ptr::from_ref::<HostList>(l) as usize == steps[i].0);
    let cut = place(placed)? + 1;
    (place(reader)? >= cut).then_some(cut)
}

/// Whether every page of `[from, to)` can be read (through the kernel:
/// asking Windows walks the page tables, milliseconds in the title's heap).
/// `known`: pages that could be, of the same submission: its fills' places
/// lie eight to a page, and each was read whole to find out.
fn mapped(from: usize, to: usize, known: &mut HashMap<usize, ()>) -> bool {
    const PAGE: usize = 4096;
    (from / PAGE..to.div_ceil(PAGE)).all(|page| {
        known.contains_key(&page) || {
            let there = read_into((page * PAGE).max(from) as *const u8, &mut [0]);
            if there {
                known.insert(page, ());
            }
            there
        }
    })
}

/// A table by addresses and numbers of ours.
type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<AddressHash>>;


/// A step done on the card.
struct Op {
    from: (Arc<Shadow>, usize),
    len: usize,
    /// Its place in the buffer between.
    at: u64,
    level: u32,
    to: To,
}

enum To {
    /// A host copy, and the title address.
    Copy(Arc<Shadow>, usize),
    /// A descriptor slot (title heap, slot).
    Slot(usize, u32),
    /// A buffer's beginning.
    Buffer(ID3D12Resource),
}

/// Records a level of what [`stage`] describes into `list` (open): `reads`
/// are copied into `between` (source, offset in it, offset in `between`,
/// bytes), then `writes` out of it (destination, offset in it, offset in
/// `between`, bytes). `between` is left readable as constants (and must be
/// so, unless this is the `first` level), the others in the common state,
/// as the submission's lists expect them.
fn record(
    first: bool,
    list: &ID3D12GraphicsCommandList,
    between: &ID3D12Resource,
    reads: &[(&ID3D12Resource, u64, u64, u64)],
    writes: &[(&ID3D12Resource, u64, u64, u64)],
) {
    let common = D3D12_RESOURCE_STATE_COMMON;
    let (source, dest) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    let mut sources: Vec<&ID3D12Resource> = Vec::new();
    let mut dests: Vec<&ID3D12Resource> = Vec::new();
    for (all, list) in [(reads, &mut sources), (writes, &mut dests)] {
        for &(buffer, ..) in all {
            if !list.iter().any(|b| b.as_raw() == buffer.as_raw()) {
                list.push(buffer);
            }
        }
    }
    let both = |b: &ID3D12Resource| dests.iter().any(|d| d.as_raw() == b.as_raw());
    let constants = source | D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER;
    let mut barriers = vec![transition(between, dest, constants)];
    barriers.extend(sources.iter().map(|b| transition(b, source, if both(b) { dest } else { common })));
    let done: Vec<D3D12_RESOURCE_BARRIER> = dests.iter().map(|b| transition(b, dest, common)).collect();
    // SAFETY: an open list; live buffers, and the callers' ranges lie in
    // them. The buffers start in the common state (the list is the first of
    // its call) and are promoted by their first use.
    unsafe {
        if first {
            // What earlier lists' shaders wrote, first.
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                        pResource: std::mem::ManuallyDrop::new(None),
                    }),
                },
            }]);
        } else {
            list.ResourceBarrier(&[transition(between, constants, dest)]);
        }
        for &(buffer, offset, at, len) in reads {
            list.CopyBufferRegion(between, at, buffer, offset, len);
        }
        list.ResourceBarrier(&barriers);
        for &(buffer, offset, at, len) in writes {
            list.CopyBufferRegion(buffer, offset, between, at, len);
        }
        if !done.is_empty() {
            list.ResourceBarrier(&done);
        }
    }
}

/// The list in front of a submission's, and its buffer ([`BETWEEN`] bytes).
struct Own {
    list: HostList,
    between: ID3D12Resource,
}

// SAFETY: D3D12 objects are free-threaded, and the list is touched by one
// thread at a time (the submitting one until it is sent, then the one that
// lands it, then nobody until it is taken out of `POOL`).
unsafe impl Send for Own {}

/// Those that have landed: closed, their steps dropped.
static POOL: Mutex<Vec<Own>> = Mutex::new(Vec::new());

/// Since the last frame-rate line: fills and copies done on the card, their
/// bytes, submissions that waited instead, refused by a check, and fills that read where a
/// copy at its place ahead of them takes its bytes from ([`read_behind_placed`]).
static DONE: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];

/// Since the last frame-rate line: copies into the buffer between (the spans
/// of [`lay_out`]).
static READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What [`Host::card_steps`] took off a submission: the list that does it,
/// for the submission to run first, and the steps the CPU leaves out (their
/// list by address, their place in it).
pub(super) struct Taken {
    /// (Always there; taken out only when it has landed.)
    own: Option<Own>,
    steps: std::collections::HashSet<(usize, usize), std::hash::BuildHasherDefault<AddressHash>>,
    copied: Vec<(Arc<Shadow>, usize, usize)>,
    /// The slots it fills, if they are written later ([`Host::card_steps`]).
    slots: Option<Slots>,
    /// With [`record_aside`]: set when the list is recorded and closed.
    recorded: Option<Recorded>,
}

/// The descriptor slots a submission's steps on the card fill: each is
/// made a view of the bytes the list copies into the buffer between
/// ([`Own`]) for them (heap, index, address, bytes).
pub(super) struct Slots {
    ops: Vec<(usize, u32, u64, u32)>,
    between: ID3D12Resource,
    parts: usize,
}

// SAFETY: D3D12 objects are free-threaded; the slots are written by one
// thread, once.
unsafe impl Send for Slots {}

impl Slots {
    /// By the sender ([`crate::host::off_line`], from Biskwit/VIctory-reloaded
    /// 821867c), on the threads of the heaps' records, which it has just
    /// waited for, not on those the line's thread puts title bytes under
    /// flights' writes with: those were 1.4 ms a frame longer beside the
    /// sender's slots (split-now-off-1..3). (11,000 slots a frame in a
    /// street, two descriptors each: on several threads, a slot always on
    /// the same one, in the steps' order.)
    pub(super) fn write(self) {
        let Slots { ops, between, parts } = self;
        crate::land::each_view(true, parts, &|part| {
            for &(heap, index, gpu, len) in &ops {
                if index as usize / 4 % parts == part {
                    // (A heap that is gone: nothing can read the slot.)
                    crate::descriptor::constant_slot(heap, index, &between, gpu, len);
                }
            }
        });
    }
}

impl Taken {
    pub(super) fn list(&self) -> &HostList {
        &self.own.as_ref().unwrap_or_else(|| unreachable!("a landed list of steps on the card")).list
    }

    /// With [`record_aside`]: what is set when the list is recorded and closed, for the thread
    /// that sends it to wait for ([`wait_recorded`]).
    pub(super) fn recorded(&self) -> Option<Recorded> {
        self.recorded.clone()
    }

    /// With [`record_aside`]: until the list is recorded and closed.
    pub(super) fn wait_recorded(&self) {
        if let Some(recorded) = &self.recorded {
            wait_recorded(recorded);
        }
    }

    /// The slots left for later, to write before the submission's lists go
    /// to the queue.
    pub(super) fn slots(&mut self) -> Option<Slots> {
        self.slots.take()
    }

    /// Whether step `i` of `list` is done by this.
    pub(super) fn takes(&self, list: &HostList, i: usize) -> bool {
        self.steps.contains(&(std::ptr::from_ref(list) as usize, i))
    }

    fn copied(&self) -> impl Iterator<Item = Writer> {
        self.copied.iter().map(|(shadow, from, to)| Writer {
            shadow: Some(shadow.clone()),
            from: *from,
            to: *to,
            copy: true,
            left: false,
        })
    }

    /// The submission has run and landed: the list and its buffer are free.
    pub(super) fn landed(mut self) {
        self.wait_recorded();
        if let Some(own) = self.own.take() {
            // The host copies its steps held go; its commands stay until the
            // next use resets it.
            drop(std::mem::take(&mut *own.list.deferred()));
            POOL.lock().unwrap_or_else(|e| e.into_inner()).push(own);
        }
    }
}

impl Drop for Taken {
    /// (With [`record_aside`]: the list and its buffers are not let go while it is recorded.)
    fn drop(&mut self) {
        self.wait_recorded();
    }
}

impl Host {
    /// With flights in the air: if what keeps `runs` from being prepared
    /// now is reads of title memory that can all be done on the card
    /// ([`stage`]), the list that does them. `None` if nothing is in the
    /// way or the old wait is due. Under the submission lock. With `later`
    /// the slots it fills are not written here but kept in it
    /// ([`Taken::slots`]).
    pub(super) fn card_steps(&self, runs: &[&HostList], later: bool) -> Option<Taken> {
        if stage() == 0 || !relay_exact() {
            return None;
        }
        let (written, copies) = {
            let line = line();
            if line.written.is_empty() {
                return None;
            }
            (line.written.clone(), copies(&line))
        };
        blocked_by(&written, runs, false)?;
        let taken = if copied_read(&copies, runs) {
            // (Counted once a submission: the check is made again while one waits.)
            if placed_safe() {
                let left: Vec<Writer> = copies.iter().filter(|w| w.left).map(|w| Writer { shadow: w.shadow.clone(), ..*w }).collect();
                if copied_read(&left, runs) {
                    safe_counted(Safe::LeftRead);
                }
            }
            Err("a copy done on the card is read through another host copy")
        } else {
            self.take_steps(&written, runs, later)
        };
        match taken {
            Ok(taken) => taken,
            Err(why) => {
                DONE[3].fetch_add(1, Ordering::Relaxed);
                count_refusal(why);
                #[cfg(feature = "diagnostics")]
                refused(why);
                let _ = why;
                None
            }
        }
    }

    fn take_steps(&self, written: &[(usize, usize)], runs: &[&HostList], later: bool) -> Result<Option<Taken>, &'static str> {
        let mut spent = crate::timeline::span("steps on the card: chosen");
        let (mut does, steps, mut dests) = does_and_fills(written, runs, true);
        let moved = if placed_reads() { read_behind_placed(&mut does, written) } else { Vec::new() };
        let by_source = !moved.is_empty();
        if by_source {
            placed_guards(&does, written)?;
        }
        let chosen = plan(&does, stage(), placed_order() || by_source, &mut None)?;
        if chosen.is_empty() {
            return Ok(None);
        }
        let safe = placed_safe();
        if safe {
            safe_guards(&does, written, &chosen)?;
        }
        // Of each moved fill, the last copy its bytes were followed back through: its source,
        // bytes, and whether it copies out of upload memory (else out of the source's host copy
        // at its place).
        let mut deepest: Vec<Option<(usize, usize, bool)>> = Vec::new();
        // Copies at their place, not waited for, whose destinations keep shaders' writes on
        // the card: declared written by our list.
        let mut kept: Vec<(Arc<Shadow>, usize, usize)> = Vec::new();
        if by_source {
            deepest = vec![None; does.len()];
            for m in &moved {
                if let Some(&p) = m.links.last()
                    && let Does::Placed { src, len, scratch, .. } = does[p]
                {
                    deepest[m.fill] = Some((src, len, scratch));
                }
            }
            // (With [`placed_safe`] they were declared when recorded.)
            if !safe {
                kept = placed_kept(&does, &steps, runs, written)?;
            }
        }
        spent.next("steps on the card: what holds their bytes");
        let mut writers = {
            let line = line();
            let mut all = writers(&line.line);
            all.extend(line.landing.iter().map(|w| Writer {
                shadow: w.shadow.clone(),
                ..*w
            }));
            all
        };
        let mut ops: Vec<Op> = Vec::with_capacity(chosen.len());
        // The places read (host copy, address, bytes, level), by their number
        // in `read_at`: where in the buffer between their bytes are is laid
        // out once all are known ([`lay_out`]), and `Op::at` holds the number
        // until then.
        let mut places: HashMap<(usize, usize, usize, u32), usize> = HashMap::with_capacity_and_hasher(chosen.len(), Default::default());
        let mut read_at: Vec<Place> = Vec::new();
        // The host copy each of `read_at` reads.
        let mut read_from: Vec<Arc<Shadow>> = Vec::new();
        // Some 2,800 fills a frame, of a few hundred places: what holds each
        // is looked for once, as long as no copy is added to the writers.
        let mut held: HashMap<(usize, usize), Arc<Shadow>> = HashMap::with_capacity_and_hasher(chosen.len(), Default::default());
        let mut room: HashMap<usize, ()> = HashMap::default();
        for &(i, level) in &chosen {
            let Some(((src, _), (dst, _))) = reads_writes(&does[i]) else {
                continue;
            };
            let (Does::Copy { len, .. } | Does::Fill { len, .. }) = does[i] else {
                continue;
            };
            if len == 0 {
                return Err("nothing to read");
            }
            let from = match held.get(&(src, len)) {
                Some(from) => from.clone(),
                None => {
                    let from = holder(&writers, src, src + len)?;
                    held.insert((src, len), from.clone());
                    from
                }
            };
            // A moved fill reads the host copy its copy at its place copies out of: another
            // one of the same bytes need not hold what that one does (shaders' writes through
            // the other are not told to it).
            if let Some(Some((s, n, false))) = deepest.get(i)
                && !crate::shadow::peek(*s as u64, *n as u64).is_some_and(|theirs| Arc::ptr_eq(&theirs, &from))
            {
                guarded(Guard::OtherCopy, 1);
                return Err(PLACED_OTHER_COPY);
            }
            // (`VICTORY_PLACED_SAFE`.) Its copy took title memory into upload memory: the host
            // copy must hold what title memory does. One whose shaders' writes stay on the card
            // (`VICTORY_WC_NO_BACK`; a window, which `place` never copies out of) does not.
            if safe
                && let Some(Some((_, _, true))) = deepest.get(i)
                && from.keeps_writes()
                && from.written()
            {
                safe_counted(Safe::FillKept);
                return Err(SAFE_FILL_KEPT);
            }
            let place = (Arc::as_ptr(&from) as usize, src, len, level);
            let number = match places.get(&place) {
                Some(&number) => number,
                None => {
                    if !mapped(src, src + len, &mut room) {
                        return Err("not all of what it reads is mapped");
                    }
                    read_at.push(Place { from: place.0, src, len, level, slot: false, at: 0 });
                    read_from.push(from.clone());
                    places.insert(place, read_at.len() - 1);
                    read_at.len() - 1
                }
            };
            let at = number as u64;
            let to = match does[i] {
                Does::Copy { .. } => {
                    let to = holder(&writers, dst, dst + len)?;
                    if elsewhere(&does, Arc::as_ptr(&to) as usize, dst, dst + len) {
                        return Err("another host copy of what it writes is read");
                    }
                    if safe {
                        safe_copy_into(&does, i, &to, dst, len)?;
                    }
                    if !mapped(dst, dst + len, &mut room) {
                        return Err("not all of what it writes is mapped");
                    }
                    // What the steps behind it read of it is in that host
                    // copy, or nowhere.
                    writers.push(Writer {
                        shadow: Some(to.clone()),
                        from: dst,
                        to: dst + len,
                        copy: true,
                        left: false,
                    });
                    held.retain(|&(s, l), _| !(s < dst + len && dst < s + l));
                    To::Copy(to, dst)
                }
                _ => match dests[i].take() {
                    Some(FillTo::Slot(heap, index)) => To::Slot(heap, index),
                    Some(FillTo::Buffer(buffer)) => To::Buffer(buffer),
                    None => continue,
                },
            };
            ops.push(Op {
                from: (from, src),
                len,
                at,
                level,
                to,
            });
        }
        // Where each place's bytes go in the buffer between: places read by a
        // slot are constant buffer views, whose address must be on 256 bytes.
        for op in &ops {
            if matches!(op.to, To::Slot(..)) {
                read_at[op.at as usize].slot = true;
            }
        }
        let read_spans = lay_out(&mut read_at, join_gap());
        READS.fetch_add(read_spans.len() as u64, Ordering::Relaxed);
        let end = read_spans.iter().map(|s| s.at + s.len as u64).max().unwrap_or(0);
        if end > BETWEEN {
            return Err("too much at once");
        }
        for op in &mut ops {
            op.at = read_at[op.at as usize].at;
        }
        spent.next("steps on the card: the list");
        let Some(own) = self.own_list() else {
            return Err("no host list or buffer for it");
        };
        // First every refresh, then the writes: the bytes compared with are
        // the title's. (One step for each host copy, over all that is read of
        // it: a flush brings a copy up to date from the first range asked for
        // to the last, whatever the steps.)
        let mut spans: ByCopy<(Arc<Shadow>, usize, usize)> = ByCopy::default();
        for op in &ops {
            let to = match &op.to {
                To::Copy(to, dst) => Some((to, *dst)),
                _ => None,
            };
            for (shadow, at) in std::iter::once((&op.from.0, op.from.1)).chain(to) {
                let span = spans.entry(Arc::as_ptr(shadow) as usize).or_insert_with(|| (shadow.clone(), at, at + op.len));
                (span.1, span.2) = (span.1.min(at), span.2.max(at + op.len));
            }
        }
        for (shadow, from, to) in spans.into_values() {
            shadow.refresh(&own.list, from as u64, (to - from) as u64);
        }
        let mut copied = Vec::new();
        for op in &ops {
            if let To::Copy(to, dst) = &op.to {
                // (`VICTORY_PLACED_SAFE`: also where shaders' writes stay on the card, see
                // [`safe_copy_into`].)
                if safe && to.keeps_writes() {
                    to.gpu_writes_back(&own.list, *dst as u64, op.len as u64);
                    safe_counted(Safe::CardDeclared);
                } else {
                    to.gpu_writes(&own.list, *dst as u64, op.len as u64);
                }
                copied.push((to.clone(), *dst, *dst + op.len));
            }
        }
        // (`VICTORY_PLACED_READS`, see [`placed_kept`].) As a copy done here: refreshed, then
        // declared, and named a copy of this submission until it lands ([`copied_read`]).
        for (shadow, dst, len) in kept {
            shadow.refresh(&own.list, dst as u64, len as u64);
            shadow.gpu_writes_back(&own.list, dst as u64, len as u64);
            guarded(Guard::Declared, 1);
            copied.push((shadow, dst, dst + len));
        }
        #[cfg(feature = "diagnostics")]
        own.list.note_op(|| format!("{} copies of title memory done on the card, {end} bytes (VICTORY_CARD_STEPS)", ops.len()));
        let levels = ops.iter().map(|op| op.level).max().unwrap_or(0);
        // With [`record_aside`]: the same levels, the buffers held, recorded and the list closed
        // by `victory-card-rec`. (Only a list whose close records nothing of its own: else here.)
        let aside = record_aside() && {
            let bare = own.list.close_bare();
            ASIDE[usize::from(!bare)].fetch_add(1, Ordering::Relaxed);
            bare
        };
        let recorded = aside.then(|| {
            let levels = (0..=levels)
                .map(|level| {
                    let reads = read_spans
                        .iter()
                        .filter(|s| s.level == level)
                        .map(|s| {
                            let from = &read_from[s.first];
                            (from.buffer.clone(), from.offset(s.src as u64), s.at, s.len as u64)
                        })
                        .collect();
                    let writes = ops
                        .iter()
                        .filter(|op| op.level == level)
                        .filter_map(|op| match &op.to {
                            To::Copy(to, dst) => Some((to.buffer.clone(), to.offset(*dst as u64), op.at, op.len as u64)),
                            To::Buffer(buffer) => Some((buffer.clone(), 0, op.at, op.len as u64)),
                            To::Slot(..) => None,
                        })
                        .collect();
                    (reads, writes)
                })
                .collect();
            // As [`HostList::close`] marks it; the rest of that close records nothing here.
            own.list.left_open[0].store(0, Ordering::Release);
            record_async(CardRecordJob {
                list: own.list.list.clone(),
                between: own.between.clone(),
                levels,
            })
        });
        for level in (0..=levels).filter(|_| !aside) {
            // One copy for each span of places of this level.
            let reads: Vec<(&ID3D12Resource, u64, u64, u64)> = read_spans
                .iter()
                .filter(|s| s.level == level)
                .map(|s| {
                    let from = &read_from[s.first];
                    (&from.buffer, from.offset(s.src as u64), s.at, s.len as u64)
                })
                .collect();
            let mut writes = Vec::new();
            for op in ops.iter().filter(|op| op.level == level) {
                let len = op.len as u64;
                match &op.to {
                    To::Copy(to, dst) => writes.push((&to.buffer, to.offset(*dst as u64), op.at, len)),
                    To::Buffer(buffer) => writes.push((buffer, 0, op.at, len)),
                    To::Slot(..) => {}
                }
            }
            record(level == 0, &own.list.list, &own.between, &reads, &writes);
        }
        if !aside {
            own.list.close();
        }
        // SAFETY: a live buffer.
        let gpu = unsafe { own.between.GetGPUVirtualAddress() };
        spent.next("steps on the card: the slots");
        let parts = if ops.len() < 256 { 1 } else { 4 };
        // With `later` (`VICTORY_OFF_LINE`): kept for the thread that sends
        // the submission ([`Slots::write`]); else written here, as always.
        let slots = if later {
            Some(Slots {
                ops: ops
                    .iter()
                    .filter_map(|op| match op.to {
                        To::Slot(heap, index) => Some((heap, index, gpu + op.at, op.len as u32)),
                        _ => None,
                    })
                    .collect(),
                between: own.between.clone(),
                parts,
            })
        } else {
            // (11,000 slots a frame in a street, two descriptors each: on
            // several threads, a slot always on the same one, in the steps'
            // order.)
            if parts == 1 {
                let mut batch = Vec::with_capacity(ops.len());
                for op in &ops {
                    if let To::Slot(heap, index) = &op.to {
                        batch.push((*heap, *index, gpu + op.at, op.len as u32));
                    }
                }
                crate::descriptor::constant_slots(&own.between, &batch);
            } else {
                let mut buckets: Vec<Vec<(usize, u32, u64, u32)>> =
                    (0..parts).map(|_| Vec::with_capacity(ops.len() / parts + 16)).collect();
                for op in &ops {
                    if let To::Slot(heap, index) = &op.to {
                        buckets[*index as usize / 4 % parts].push((*heap, *index, gpu + op.at, op.len as u32));
                    }
                }
                let jobs: Vec<Box<dyn FnOnce() + Send>> = buckets
                    .into_iter()
                    .filter(|b| !b.is_empty())
                    .map(|bucket| {
                        let between = own.between.clone();
                        Box::new(move || crate::descriptor::constant_slots(&between, &bucket)) as Box<dyn FnOnce() + Send>
                    })
                    .collect();
                crate::shadow::wide_run(jobs);
            }
            None
        };
        let copies = ops.iter().filter(|op| matches!(op.to, To::Copy(..))).count();
        DONE[0].fetch_add((ops.len() - copies) as u64, Ordering::Relaxed);
        DONE[1].fetch_add(copies as u64, Ordering::Relaxed);
        DONE[2].fetch_add(ops.iter().map(|op| op.len as u64).sum(), Ordering::Relaxed);
        #[cfg(feature = "diagnostics")]
        noted(&ops);
        spent.end();
        Ok(Some(Taken {
            own: Some(own),
            steps: chosen.iter().map(|&(i, _)| steps[i]).collect(),
            copied,
            slots,
            recorded,
        }))
    }

    /// A list of ours open for recording, and its buffer.
    fn own_list(&self) -> Option<Own> {
        let pooled = POOL.lock().unwrap_or_else(|e| e.into_inner()).pop();
        if let Some(own) = pooled {
            own.list.reset();
            return Some(own);
        }
        let between = self.uav_buffer(BETWEEN)?;
        name(&between, || "copies of title memory on the card".into());
        let list = self.new_list().ok()?;
        Some(Own { list, between })
    }
}

/// Diagnostics: the copies and fills done on the card since the last
/// frame-rate line, by bytes, host copy read and host copy written (start
/// and length; zeros for a fill): how many, and the last title addresses.
#[cfg(feature = "diagnostics")]
type Noted = std::collections::HashMap<(usize, (u64, u64), (u64, u64)), (u64, usize, usize)>;
#[cfg(feature = "diagnostics")]
static NOTED: Mutex<Option<Noted>> = Mutex::new(None);

#[cfg(feature = "diagnostics")]
fn noted(ops: &[Op]) {
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let noted = noted.get_or_insert_with(Default::default);
    for op in ops {
        let (to, dst) = match &op.to {
            To::Copy(to, dst) => (to.span(), *dst),
            To::Slot(..) | To::Buffer(_) => ((0, 0), 0),
        };
        let e = noted.entry((op.len, op.from.0.span(), to)).or_default();
        *e = (e.0 + 1, op.from.1, dst);
    }
}

/// Why submissions were refused since the last line, and how often (few a frame: a list is enough).
static REFUSALS: std::sync::Mutex<Vec<(&'static str, u32)>> = std::sync::Mutex::new(Vec::new());

fn count_refusal(why: &'static str) {
    let mut all = REFUSALS.lock().unwrap_or_else(|e| e.into_inner());
    match all.iter_mut().find(|(w, _)| std::ptr::eq(*w, why)) {
        Some((_, n)) => *n += 1,
        None => all.push((why, 1)),
    }
}

/// For the frame-rate line.
pub(super) fn log(frames: f64) {
    if stage() == 0 {
        return;
    }
    let refusals = std::mem::take(&mut *REFUSALS.lock().unwrap_or_else(|e| e.into_inner()));
    if !refusals.is_empty() {
        let all: Vec<String> = refusals.iter().map(|(why, n)| format!("{:.2} {why}", f64::from(*n) / frames)).collect();
        tracing::info!("submissions refused for the card's steps, per frame: {}", all.join("; "));
    }
    let d: Vec<f64> = DONE.iter().map(|d| d.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    tracing::info!(
        "steps done on the card instead of waiting for flights, per frame (VICTORY_CARD_STEPS={}): {:.2} fills, {:.2} buffer \
         copies, {:.1} KB in {:.1} copies into the buffer between (VICTORY_CARD_STEPS_JOIN={}); {:.2} submissions refused \
         and waited; {:.2} fills read where a copy at its place takes its bytes from (VICTORY_PLACED_READS)",
        stage(),
        d[0],
        d[1],
        d[2] / 1024.0,
        READS.swap(0, Ordering::Relaxed) as f64 / frames,
        join_gap(),
        d[3],
        d[4],
    );
    // (Only with the switch on: the log is as it was without it.)
    if record_aside() {
        tracing::info!(
            "lists of steps on the card recorded aside, per frame (VICTORY_CARD_REC): {:.2}; recorded here, their close \
             recording something of its own: {:.2}",
            ASIDE[0].swap(0, Ordering::Relaxed) as f64 / frames,
            ASIDE[1].swap(0, Ordering::Relaxed) as f64 / frames,
        );
    }
    if placed_reads() {
        let g: Vec<f64> = GUARDS.iter().map(|g| g.swap(0, Ordering::Relaxed) as f64 / frames).collect();
        tracing::info!(
            "VICTORY_PLACED_READS guards, per frame: {:.2} fills not moved for a copy between copies in a row; submissions \
             refused for {:.2} a step on the CPU reading a copy's destination, {:.2} a copy's source taken on the CPU \
             under flights, {:.2} another host copy refreshed behind a copy, {:.2} a moved fill reading another host \
             copy, {:.2} a destination with no CPU's side; {:.2} copies into write-combined memory declared written",
            g[0],
            g[1],
            g[2],
            g[3],
            g[4],
            g[5],
            g[6],
        );
    }
    // (Only with the switch on.)
    if placed_safe() {
        let s: Vec<f64> = SAFE.iter().map(|s| s.swap(0, Ordering::Relaxed) as f64 / frames).collect();
        tracing::info!(
            "VICTORY_PLACED_SAFE, per frame: submissions refused for {:.2} a copy's source taken on the CPU under \
             flights, {:.2} a copy's source written on the card, {:.2} a step on the CPU reading behind a copy, {:.2} \
             another host copy refreshed behind a copy, {:.2} a moved fill reading shaders' writes its copy did not \
             take, {:.2} a copy reading another host copy than the card wrote, {:.2} a card copy into memory with no \
             CPU's side; waited for {:.2} another host copy refreshed in the submission, {:.2} another host copy read \
             while a copy is in the air; {:.2} copies not placed (no CPU's side); declared written: {:.2} copies at \
             their place ({:.1} KB), {:.2} card copies; {:.2} of PLACED_READS's reader refusals with readers ahead only",
            s[0],
            s[1],
            s[2],
            s[3],
            s[4],
            s[5],
            s[6],
            s[7],
            s[8],
            s[9],
            s[10],
            s[11] / 1024.0,
            s[12],
            s[13],
        );
    }
    #[cfg(feature = "diagnostics")]
    {
        let noted = NOTED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        let mut noted: Vec<_> = noted.into_iter().collect();
        noted.sort_unstable_by_key(|(_, e)| std::cmp::Reverse(e.0));
        for ((len, from, to), (n, src, dst)) in noted.into_iter().take(5) {
            let n = n as f64 / frames;
            if to.1 == 0 {
                tracing::info!("done on the card, per frame: {n:.2} fills of {len:#x} bytes from the host copy of {:#x}+{:#x} (last {src:#x})", from.0, from.1);
            } else {
                tracing::info!(
                    "done on the card, per frame: {n:.2} copies of {len:#x} bytes from the host copy of {:#x}+{:#x} (last {src:#x}) \
                     to that of {:#x}+{:#x} (last {dst:#x})",
                    from.0,
                    from.1,
                    to.0,
                    to.1
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(from: usize, src: usize, len: usize, level: u32, slot: bool) -> Place {
        Place { from, src, len, level, slot, at: 0 }
    }

    /// Every place's bytes lie in a span of its host copy and level, as far
    /// from the span's start in the buffer as in title memory; spans do not
    /// meet; slots are on 256 bytes.
    fn laid_out_right(places: &[Place], spans: &[Span]) {
        for p in places {
            assert!(!p.slot || p.at % 256 == 0, "{p:?}");
            let s = spans
                .iter()
                .find(|s| {
                    places[s.first].from == p.from
                        && s.level == p.level
                        && s.src <= p.src
                        && p.src + p.len <= s.src + s.len
                        && s.at + (p.src - s.src) as u64 == p.at
                })
                .unwrap_or_else(|| panic!("no span holds {p:?}: {spans:?}"));
            let _ = s;
        }
        let mut by_at: Vec<(u64, u64)> = spans.iter().map(|s| (s.at, s.at + s.len as u64)).collect();
        by_at.sort_unstable();
        assert!(by_at.windows(2).all(|w| w[0].1 <= w[1].0), "{by_at:?}");
    }

    /// The fills of one frame's constant buffers, one after the other in the
    /// title's ring: one copy instead of one each.
    #[test]
    fn places_next_to_each_other_are_one_copy() {
        let mut places: Vec<Place> =
            (0..40).map(|n| place(7, 0x1000 + n * 0x300, if n % 2 == 0 { 0x290 } else { 0x1e0 }, 0, true)).collect();
        let spans = lay_out(&mut places, 4096);
        assert_eq!(spans.len(), 1);
        laid_out_right(&places, &spans);
    }

    /// Gaps over the limit, other host copies and other levels are copies of
    /// their own.
    #[test]
    fn far_places_other_copies_and_levels_are_apart() {
        let mut places = vec![
            place(7, 0x1000, 0x100, 0, true),
            place(7, 0x1100, 0x100, 0, true),
            place(7, 0x1200 + 8192, 0x100, 0, true),
            place(9, 0x1300, 0x100, 0, true),
            place(7, 0x1400, 0x100, 1, false),
        ];
        let spans = lay_out(&mut places, 4096);
        assert_eq!(spans.len(), 4);
        laid_out_right(&places, &spans);
    }

    /// A slot place not on 256 bytes in title memory gets a copy of its own
    /// on 256 bytes here; other places off 256 bytes keep their offset.
    #[test]
    fn slots_stay_on_256_bytes() {
        let mut places = vec![
            place(7, 0x1000, 0x100, 0, true),
            place(7, 0x1110, 0x40, 0, true),
            place(7, 0x1150, 0x40, 0, false),
            place(7, 0x1200, 0x100, 0, true),
        ];
        let spans = lay_out(&mut places, 4096);
        laid_out_right(&places, &spans);
        assert_eq!(places[1].at % 256, 0);
        assert_eq!(places[2].at % 256, 0x50);
        assert!(spans.len() <= 3, "{spans:?}");
    }

    /// No joining: every place its own copy on 256 bytes, as before.
    #[test]
    fn no_gap_is_a_copy_for_each_place() {
        let mut places: Vec<Place> = (0..5).map(|n| place(7, 0x1010 + n * 0x100, 0x80, 0, n % 2 == 0)).collect();
        let spans = lay_out(&mut places, 0);
        assert_eq!(spans.len(), 5);
        assert!(places.iter().all(|p| p.at % 256 == 0));
        laid_out_right(&places, &spans);
    }

    /// Places that overlap or repeat share the bytes.
    #[test]
    fn overlapping_places_share_bytes() {
        let mut places = vec![place(7, 0x2000, 0x200, 0, true), place(7, 0x2100, 0x200, 0, false), place(7, 0x2000, 0x40, 0, true)];
        let spans = lay_out(&mut places, 4096);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].len, 0x300);
        laid_out_right(&places, &spans);
    }

    fn copy(dst: usize, src: usize, len: usize, asked: bool) -> Does {
        Does::Copy { dst, src, len, asked }
    }

    fn fill(src: usize, len: usize, asked: bool) -> Does {
        Does::Fill { src, len, asked, to: true }
    }

    fn stuck(src: usize, len: usize) -> Does {
        Does::Fill { src, len, asked: false, to: false }
    }

    /// What is done on the card, as (place, level), in stage 2.
    fn planned(does: &[Does]) -> Vec<(usize, u32)> {
        plan(does, 2, true, &mut None).unwrap()
    }

    /// Only what is asked for is taken, all of it, and a step that stands
    /// in none of their ways stays where it is.
    #[test]
    fn steps_apart_from_one_another_are_taken() {
        let does = [
            copy(1000, 5000, 100, false),
            fill(2000, 64, true),
            Does::Refresh { shadow: 1, from: 0, to: 9000 },
            copy(3000, 6000, 100, true),
            fill(1000, 64, false),
            Does::Read { from: 3100, to: 4000, asked: false },
            stuck(3100, 5),
        ];
        assert_eq!(planned(&does), [(1, 0), (3, 0)]);
        // Two fills of the same bytes.
        assert_eq!(plan(&[fill(0, 64, true), fill(32, 64, true)], 1, true, &mut None), Ok(vec![(0, 0), (1, 0)]));
        assert_eq!(plan(&[fill(0, 64, false)], 1, true, &mut None), Ok(vec![]));
        // Ends that touch are apart.
        let does = [
            copy(1000, 5000, 100, true),
            copy(900, 9000, 100, false),
            copy(1100, 9000, 5, false),
            copy(4900, 9000, 100, false),
        ];
        assert_eq!(planned(&does), [(0, 0)]);
    }

    /// What depends on a taken step, or it on it, is taken too, on the level
    /// the order of the steps asks for.
    #[test]
    fn steps_that_depend_on_one_another_are_taken_in_order() {
        let taken = copy(1000, 5000, 100, true);
        // Reads what it writes, behind and ahead of it.
        assert_eq!(planned(&[taken, fill(1099, 64, false)]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[fill(1099, 64, false), taken]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(7000, 1050, 10, false)]), [(0, 0), (1, 1)]);
        // Writes what it reads, and what it writes.
        assert_eq!(planned(&[copy(5099, 9000, 1, false), taken]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(5099, 9000, 1, false)]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(999, 9000, 2, false)]), [(0, 0), (1, 1)]);
        // The same list twice.
        assert_eq!(planned(&[taken, taken]), [(0, 0), (1, 1)]);
        // A chain, with steps apart from it in between, and two fills of one
        // copy on one level.
        let does = [
            copy(8000, 7000, 50, false),
            taken,
            copy(2000, 1010, 20, false),
            fill(90_000, 10, false),
            fill(2000, 20, false),
            fill(2010, 20, true),
            copy(1000, 2005, 5, false),
            fill(1000, 100, false),
        ];
        assert_eq!(planned(&does), [(1, 0), (2, 1), (4, 2), (5, 2), (6, 2), (7, 3)]);
        // A fill is in nobody's way.
        assert_eq!(planned(&[taken, fill(5000, 100, false)]), [(0, 0)]);
        // A copy ahead that a taken one only shares its source with.
        assert_eq!(planned(&[copy(7000, 5000, 10, false), taken]), [(1, 0)]);
    }

    /// A copy at its place in a list is in the way of what reads or writes its
    /// bytes behind it, not of what did ahead of it.
    #[test]
    fn copies_at_their_place_stand_in_the_way_of_what_is_behind_them() {
        let placed = at_place(2000, 3000, 64);
        let behind = |does: &[Does]| {
            let mut found = None;
            let refused = plan(does, 2, true, &mut found);
            assert!(refused.is_ok() || found.is_some() && refused == Err(BEHIND_PLACED));
            assert_eq!(plan(does, 2, false, &mut None).is_err(), does.len() > 1 && !matches!(does, [_, Does::Fill { src: 5000, .. }]));
            found
        };
        assert_eq!(behind(&[fill(2032, 64, true), placed]), None);
        assert_eq!(behind(&[placed, fill(2032, 64, true)]), Some((0, 1)));
        assert_eq!(behind(&[placed, fill(5000, 64, true)]), None);
        assert_eq!(behind(&[fill(2000, 8, true), placed, fill(2000, 8, true)]), Some((1, 2)));
        // One that writes what it copies from, and one that writes over it.
        assert_eq!(behind(&[copy(3000, 5000, 8, true), placed]), None);
        assert_eq!(behind(&[placed, copy(3000, 5000, 8, true)]), Some((0, 1)));
        assert_eq!(behind(&[copy(2060, 5000, 8, true), placed]), None);
        assert_eq!(behind(&[placed, copy(2060, 5000, 8, true)]), Some((0, 1)));
    }

    /// Whatever the steps, done level by level (in a level every read
    /// before every write) they read and leave what they read and leave one
    /// after the other, the CPU's steps ahead of all of them.
    #[test]
    fn levels_do_what_the_order_does() {
        let mut seed = 12345u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let (mut done, mut refused) = (0, 0);
        for _ in 0..4000 {
            let does: Vec<Does> = (0..2 + random(9))
                .map(|_| {
                    let (at, other, len) = (random(60) as usize, random(60) as usize, 1 + random(8) as usize);
                    let asked = random(4) == 0;
                    match random(8) {
                        0..4 => copy(at, other, len, asked),
                        4..6 => fill(at, len, asked),
                        6 => stuck(at, len),
                        _ => Does::Read { from: at, to: at + len, asked: false },
                    }
                })
                .collect();
            let Ok(chosen) = plan(&does, 2, true, &mut None) else {
                refused += 1;
                continue;
            };
            done += 1;
            let start: Vec<u32> = (0..80).collect();
            // One after the other: what each reads, and what is left.
            let mut memory = start.clone();
            let mut wanted = Vec::new();
            for d in &does {
                let (from, to) = match *d {
                    Does::Read { from, to, .. } => (from, to),
                    _ => reads_writes(d).unwrap().0,
                };
                wanted.push(memory[from..to].to_vec());
                if let Does::Copy { dst, src, len, .. } = *d {
                    memory.copy_within(src..src + len, dst);
                }
            }
            // The CPU's, then the card's.
            let mut cpu = start.clone();
            let taken = |i: usize| chosen.iter().any(|c| c.0 == i);
            for (i, d) in does.iter().enumerate().filter(|&(i, _)| !taken(i)) {
                let (from, to) = match *d {
                    Does::Read { from, to, .. } => (from, to),
                    _ => reads_writes(d).unwrap().0,
                };
                assert_eq!(cpu[from..to], wanted[i][..], "step {i} of {does:?}");
                if let Does::Copy { dst, src, len, .. } = *d {
                    cpu.copy_within(src..src + len, dst);
                }
            }
            let mut card = cpu.clone();
            for level in 0..=chosen.iter().map(|c| c.1).max().unwrap_or(0) {
                let of: Vec<usize> = chosen.iter().filter(|c| c.1 == level).map(|c| c.0).collect();
                let before = card.clone();
                for i in of {
                    let ((from, to), (dst, _)) = reads_writes(&does[i]).unwrap();
                    assert_eq!(before[from..to], wanted[i][..], "step {i} of {does:?}: {chosen:?}");
                    if matches!(does[i], Does::Copy { .. }) {
                        card[dst..dst + to - from].copy_from_slice(&before[from..to]);
                    }
                }
            }
            assert_eq!(card, memory, "{does:?}: {chosen:?}");
        }
        assert!(done > 500 && refused > 100, "{done} {refused}");
    }

    /// What cannot be done on the card refuses the lot, where it stands in
    /// the way.
    #[test]
    fn a_fill_behind_a_copy_at_its_place_reads_where_the_copy_does() {
        let fill = |src| Does::Fill { src, len: 0x100, asked: true, to: true };
        let mut does = vec![
            fill(0x1000),
            at_place(0x1000, 0x9000, 0x200),
            fill(0x1080),
            fill(0x1180),
        ];
        // Ahead of the copy: as it was. Behind it and inside: from the source. Partly outside: as it was.
        assert_eq!(read_behind_placed(&mut does, &[(0x1000, 0x1200)]).len(), 1);
        assert!(matches!(does[0], Does::Fill { src: 0x1000, .. }));
        assert!(matches!(does[2], Does::Fill { src: 0x9080, .. }));
        assert!(matches!(does[3], Does::Fill { src: 0x1180, .. }));
        // The one partly outside is still in the copy's way; without it nothing is.
        assert_eq!(plan(&does, 2, true, &mut None), Err(BEHIND_PLACED));
        does.pop();
        assert!(plan(&does, 2, true, &mut None).is_ok());
        // A buffer copy between them that writes what the fill reads: left alone.
        let mut does = vec![
            at_place(0x1000, 0x9000, 0x200),
            Does::Copy { dst: 0x1040, src: 0x5000, len: 0x80, asked: false },
            fill(0x1080),
        ];
        assert_eq!(read_behind_placed(&mut does, &[(0x1000, 0x1200)]).len(), 0);
        // Nothing in the air writes any of it: the CPU's fill is right.
        let mut does = vec![at_place(0x1000, 0x9000, 0x200), Does::Fill { src: 0x1080, len: 0x100, asked: false, to: true }];
        assert_eq!(read_behind_placed(&mut does, &[(0x4000, 0x5000)]).len(), 0);
        // Two copies in a row: the bytes are followed back through both.
        let mut does = vec![
            at_place(0x9000, 0x7000, 0x200),
            at_place(0x1000, 0x9000, 0x200),
            fill(0x1080),
        ];
        assert_eq!(read_behind_placed(&mut does, &[(0x1000, 0x1200)]), [Moved { fill: 2, links: vec![1, 0] }]);
        assert!(matches!(does[2], Does::Fill { src: 0x7080, .. }));
    }

    /// A copy at its place out of the source's host copy, into the host copy numbered 1.
    fn at_place(dst: usize, src: usize, len: usize) -> Does {
        Does::Placed { dst, src, len, scratch: false, shadow: 1 }
    }

    /// Of copies in a row, a buffer copy between the first and the fill that writes what the
    /// first read: the fill would be put behind it, the copies read before it.
    #[test]
    fn a_copy_over_the_source_of_copies_in_a_row_keeps_the_fill() {
        let fill = |src| Does::Fill { src, len: 0x100, asked: true, to: true };
        let air = [(0x1000, 0x1200)];
        // Behind both copies: not moved.
        let mut does = vec![
            at_place(0x9000, 0x7000, 0x200),
            at_place(0x1000, 0x9000, 0x200),
            copy(0x7080, 0x5000, 0x10, false),
            fill(0x1080),
        ];
        assert!(read_behind_placed(&mut does, &air).is_empty());
        assert!(matches!(does[3], Does::Fill { src: 0x1080, .. }));
        // Between them (as before), and ahead of both, where it is right to see it.
        let mut does = vec![
            at_place(0x9000, 0x7000, 0x200),
            copy(0x7080, 0x5000, 0x10, false),
            at_place(0x1000, 0x9000, 0x200),
            fill(0x1080),
        ];
        assert!(read_behind_placed(&mut does, &air).is_empty());
        let mut does = vec![
            copy(0x7080, 0x5000, 0x10, false),
            at_place(0x9000, 0x7000, 0x200),
            at_place(0x1000, 0x9000, 0x200),
            fill(0x1080),
        ];
        assert_eq!(read_behind_placed(&mut does, &air).len(), 1);
        // Over the bytes between the two only: those the fill no longer reads.
        let mut does = vec![
            at_place(0x9000, 0x7000, 0x200),
            at_place(0x1000, 0x9000, 0x200),
            copy(0x9080, 0x5000, 0x10, false),
            fill(0x1080),
        ];
        assert_eq!(read_behind_placed(&mut does, &air).len(), 1);
    }

    /// A copy at its place that takes its source on the CPU, which flights write: refused.
    #[test]
    fn a_source_taken_on_the_cpu_under_flights_is_refused() {
        let scratch = Does::Placed { dst: 0x1000, src: 0x9000, len: 0x200, scratch: true, shadow: 1 };
        assert!(source_taken_in_air(&[scratch], &[(0x9100, 0x9101)]));
        // Only the destination in the air: the source on the CPU is as the flights leave it.
        assert!(!source_taken_in_air(&[scratch], &[(0x1000, 0x1200)]));
        // Out of the source's host copy, at its place: behind the flights on the card.
        assert!(!source_taken_in_air(&[at_place(0x1000, 0x9000, 0x200)], &[(0x9000, 0x9200)]));
        // A fill moved to read the source.
        let fill = Does::Fill { src: 0x9080, len: 0x100, asked: true, to: true };
        assert_eq!(placed_guards(&[scratch, fill], &[(0x9000, 0x9200)]), Err(PLACED_SOURCE_ON_CPU));
        assert_eq!(placed_guards(&[at_place(0x1000, 0x9000, 0x200), fill], &[(0x9000, 0x9200)]), Ok(()));
    }

    /// Another host copy of a destination refreshed behind the copy at its place, under
    /// flights: refused. Its own host copy, one ahead of it, or nothing in the air: not.
    #[test]
    fn another_host_copy_refreshed_behind_a_copy_is_refused() {
        let air = [(0x9000, 0x9200)];
        let other = Does::Refresh { shadow: 2, from: 0x1100, to: 0x1180 };
        let own = Does::Refresh { shadow: 1, from: 0x1100, to: 0x1180 };
        let placed = at_place(0x1000, 0x9000, 0x200);
        assert!(refreshed_elsewhere_behind(&[placed, other], &air));
        assert!(!refreshed_elsewhere_behind(&[placed, own], &air));
        assert!(!refreshed_elsewhere_behind(&[other, placed], &air));
        assert!(!refreshed_elsewhere_behind(&[placed, other], &[(0x4000, 0x5000)]));
        assert!(!refreshed_elsewhere_behind(&[placed, Does::Refresh { shadow: 2, from: 0x1200, to: 0x1300 }], &air));
        assert_eq!(placed_guards(&[placed, other], &air), Err(PLACED_ELSEWHERE));
    }

    /// Whatever the steps, a fill moved by [`read_behind_placed`] in a submission the guards
    /// and the plan let through reads, in front of all the lists, what it would have read
    /// where it stands once the steps ahead of it were done one after the other (copies at
    /// their place too), as when the submission waited.
    #[test]
    fn moved_fills_read_what_the_order_gives() {
        let mut seed = 777u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let (mut checked, mut moved_any) = (0, 0);
        for round in 0..40_000 {
            // What flights write: all of it, or a part (copies in a row out of the air get
            // past [`placed_read_on_cpu`]).
            let air = if round % 2 == 0 {
                [(0, 1 << 20)]
            } else {
                let from = random(56) as usize;
                [(from, from + 1 + random(16) as usize)]
            };
            let start = |r: &mut dyn FnMut(u32) -> u32| (r(48) as usize, 1 + r(8) as usize);
            let was: Vec<Does> = (0..2 + random(7))
                .map(|_| {
                    let (at, len) = start(&mut random);
                    let other = random(48) as usize;
                    match random(6) {
                        0 => copy(at, other, len, random(3) == 0),
                        1 | 2 => {
                            // A copy at its place whose source and destination are apart.
                            let src = if other < at + len && at < other + len { (at + len + 1) % 48 } else { other };
                            if src < at + len && at < src + len {
                                Does::Fill { src: at, len, asked: true, to: true }
                            } else {
                                at_place(at, src, len)
                            }
                        }
                        _ => Does::Fill { src: at, len, asked: random(2) == 0, to: true },
                    }
                })
                .collect();
            let mut does = was.clone();
            let moved = read_behind_placed(&mut does, &air);
            if moved.is_empty() {
                continue;
            }
            moved_any += 1;
            if placed_guards(&does, &air).is_err() {
                continue;
            }
            let Ok(chosen) = plan(&does, 2, true, &mut None) else {
                continue;
            };
            // One after the other: what each fill reads.
            let first: Vec<u32> = (0..64).collect();
            let mut memory = first.clone();
            let mut wanted = vec![Vec::new(); was.len()];
            for (i, d) in was.iter().enumerate() {
                match *d {
                    Does::Copy { dst, src, len, .. } | Does::Placed { dst, src, len, .. } => memory.copy_within(src..src + len, dst),
                    Does::Fill { src, len, .. } => wanted[i] = memory[src..src + len].to_vec(),
                    _ => {}
                }
            }
            // The CPU's copies, then the card's steps level by level, in front of the lists.
            let taken = |i: usize| chosen.iter().any(|c| c.0 == i);
            let mut card = first.clone();
            for (i, d) in does.iter().enumerate() {
                if let Does::Copy { dst, src, len, .. } = *d
                    && !taken(i)
                {
                    card.copy_within(src..src + len, dst);
                }
            }
            for level in 0..=chosen.iter().map(|c| c.1).max().unwrap_or(0) {
                let before = card.clone();
                for &(i, _) in chosen.iter().filter(|c| c.1 == level) {
                    match does[i] {
                        Does::Fill { src, len, .. } => {
                            assert_eq!(before[src..src + len], wanted[i][..], "fill {i} of {was:?} as {does:?}: {chosen:?}");
                            checked += 1;
                        }
                        Does::Copy { dst, src, len, .. } => card[dst..dst + len].copy_from_slice(&before[src..src + len]),
                        _ => {}
                    }
                }
            }
        }
        assert!(moved_any > 1000 && checked > 500, "{moved_any} {checked}");
    }

    /// What one submission's steps leave wrong when it is not waited for, against the order of
    /// its steps with every flight landed (the wait); `None` if the guards or the plan refuse it,
    /// or nothing is done on the card (it waits). `reads`: [`placed_reads`]; `by_order`:
    /// [`placed_order`]; `safe`: [`placed_safe`]'s [`safe_guards`].
    ///
    /// The model: one host copy for all bytes. Flights have written `air` on the card (bytes
    /// `1000 + i`), not yet in title memory (bytes `i`). The CPU runs the steps it keeps in
    /// order on title memory: a copy at its place there only if nothing in the air touches it
    /// (`free`), its upload memory taking the source as it then is. The card runs its steps in
    /// front of the lists, then each copy at its place, in order, out of upload memory or the
    /// host copy. Checked: what every read on the CPU or the card finds, and what every copy at
    /// its place writes.
    fn faults(was: &[Does], air: &[(usize, usize)], reads: bool, by_order: bool, safe: bool) -> Option<Vec<&'static str>> {
        const N: usize = 64;
        let mut does = was.to_vec();
        let moved = if reads { read_behind_placed(&mut does, air) } else { Vec::new() };
        if !moved.is_empty() && placed_guards(&does, air).is_err() {
            return None;
        }
        let chosen = plan(&does, 2, by_order || !moved.is_empty(), &mut None).ok()?;
        if chosen.is_empty() || safe && safe_guards(&does, air, &chosen).is_err() {
            return None;
        }
        let taken = |i: usize| chosen.iter().any(|c| c.0 == i);
        // In the order, everything landed.
        let landed: Vec<u32> = (0..N).map(|i| if touches(air, i, i + 1) { 1000 + i as u32 } else { i as u32 }).collect();
        let mut memory = landed.clone();
        let mut wanted = vec![Vec::new(); was.len()];
        for (i, d) in was.iter().enumerate() {
            match *d {
                Does::Copy { dst, src, len, .. } => memory.copy_within(src..src + len, dst),
                Does::Placed { dst, src, len, .. } => {
                    memory.copy_within(src..src + len, dst);
                    wanted[i] = memory[dst..dst + len].to_vec();
                }
                Does::Fill { src, len, .. } => wanted[i] = memory[src..src + len].to_vec(),
                Does::Read { from, to, .. } => wanted[i] = memory[from..to].to_vec(),
                _ => {}
            }
        }
        let mut found = Vec::new();
        // The CPU, in order; its copies reach the host copy by the refreshes.
        let mut title: Vec<u32> = (0..N as u32).collect();
        let mut card = landed;
        let mut upload = vec![None; does.len()];
        for (i, d) in does.iter().enumerate().filter(|&(i, _)| !taken(i)) {
            match *d {
                Does::Copy { dst, src, len, .. } => {
                    title.copy_within(src..src + len, dst);
                    card[dst..dst + len].copy_from_slice(&title[dst..dst + len]);
                }
                Does::Fill { src, len, .. } if title[src..src + len] != wanted[i][..] => found.push("a fill on the CPU"),
                Does::Read { from, to, .. } if title[from..to] != wanted[i][..] => found.push("a read on the CPU"),
                Does::Placed { dst, src, len, scratch, .. } => {
                    if scratch {
                        upload[i] = Some(title[src..src + len].to_vec());
                    }
                    if !touches(air, src, src + len) && !touches(air, dst, dst + len) {
                        title.copy_within(src..src + len, dst);
                    }
                }
                _ => {}
            }
        }
        // The card: its steps in front of the lists, level by level.
        for level in 0..=chosen.iter().map(|c| c.1).max().unwrap_or(0) {
            let before = card.clone();
            for &(i, _) in chosen.iter().filter(|c| c.1 == level) {
                match does[i] {
                    Does::Fill { src, len, .. } if before[src..src + len] != wanted[i][..] => found.push("a fill on the card"),
                    Does::Copy { dst, src, len, .. } => card[dst..dst + len].copy_from_slice(&before[src..src + len]),
                    _ => {}
                }
            }
        }
        // Then the copies at their place, in the lists' order.
        for (i, d) in does.iter().enumerate() {
            if let Does::Placed { dst, src, len, .. } = *d {
                let bytes = upload[i].clone().unwrap_or_else(|| card[src..src + len].to_vec());
                card[dst..dst + len].copy_from_slice(&bytes);
                if bytes != wanted[i] {
                    found.push("what a copy at its place writes");
                }
            }
        }
        Some(found)
    }

    /// Random submissions of buffer copies, copies at their place (out of upload memory or not),
    /// fills and reads, some of their bytes in the air. Without [`safe_guards`] some come out
    /// wrong, with [`placed_reads`] and without it; with them none does, and most of what was
    /// taken still is.
    #[test]
    fn the_safe_guards_leave_nothing_stale() {
        let mut seed = 4242u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let mut found: std::collections::BTreeMap<(bool, bool, &str), u32> = Default::default();
        let (mut taken, mut taken_safe) = ([0u32; 2], [0u32; 2]);
        for round in 0..60_000 {
            let raw: Vec<(usize, usize)> = (0..1 + random(2))
                .map(|_| {
                    let from = random(48) as usize;
                    (from, from + 1 + random(12) as usize)
                })
                .collect();
            let mut air = Vec::new();
            join_ranges(&mut air, raw);
            let was: Vec<Does> = (0..2 + random(6))
                .map(|_| {
                    let (at, len, other) = (random(48) as usize, 1 + random(8) as usize, random(48) as usize);
                    let apart = |a: usize| if a < at + len && at < a + len { (at + len + 1) % 48 } else { a };
                    let src = apart(other);
                    match random(8) {
                        0 => copy(at, src, len, touches(&air, src, src + len) || touches(&air, at, at + len)),
                        1..=3 if !(src < at + len && at < src + len) => {
                            Does::Placed { dst: at, src, len, scratch: random(2) == 0, shadow: 1 }
                        }
                        4 => Does::Read { from: at, to: at + len, asked: touches(&air, at, at + len) },
                        _ => Does::Fill { src: at, len, asked: touches(&air, at, at + len), to: true },
                    }
                })
                .collect();
            // Left out: a buffer copy on the CPU behind a copy at its place over its source or
            // destination, which the refresh puts ahead of it on the card whatever is in the air
            // (not this model's question; such a copy is itself done at its place where it can).
            let cpu_over_source = was.iter().enumerate().any(|(p, d)| {
                matches!(*d, Does::Placed { dst: to, src, len, .. }
                    if was[p + 1..].iter().any(|c| matches!(*c, Does::Copy { dst, len: n, .. }
                        if meet((dst, dst + n), (src, src + len)) || meet((dst, dst + n), (to, to + len)))))
            });
            if cpu_over_source {
                continue;
            }
            let reads = round % 2 == 0;
            let by_order = round % 4 == 1;
            if let Some(f) = faults(&was, &air, reads, by_order, false) {
                taken[usize::from(reads)] += 1;
                for what in f {
                    *found.entry((reads, false, what)).or_default() += 1;
                }
            }
            if let Some(f) = faults(&was, &air, reads, by_order, true) {
                taken_safe[usize::from(reads)] += 1;
                assert!(f.is_empty(), "{f:?}: {was:?} with {air:?}, reads {reads}, by order {by_order}");
            }
        }
        // (`--nocapture`: the counts docs/placed-reads.md gives.)
        eprintln!("faults without the guards (reads, _, what): {found:?}; taken without them {taken:?}, with them {taken_safe:?}");
        let of = |reads: bool, what: &str| found.get(&(reads, false, what)).copied().unwrap_or(0);
        assert!(of(true, "what a copy at its place writes") > 0, "{found:?}");
        assert!(of(true, "a fill on the CPU") + of(true, "a read on the CPU") > 0, "{found:?}");
        assert!(of(false, "a fill on the CPU") + of(false, "a read on the CPU") > 0, "{found:?}");
        assert!(of(false, "what a copy at its place writes") > 0, "{found:?}");
        for r in 0..2 {
            assert!(taken_safe[r] * 2 > taken[r], "{taken_safe:?} of {taken:?}");
        }
    }

    /// The faults [`the_safe_guards_leave_nothing_stale`] finds, each in its smallest form.
    #[test]
    fn each_safe_guard_closes_its_fault() {
        let air = [(40, 48)];
        let scratch = |dst, src| Does::Placed { dst, src, len: 8, scratch: true, shadow: 1 };
        let other = fill(56, 4, true);
        // A copy out of upload memory, its source in the air, taken because of another fill.
        let does = [scratch(0, 40), other];
        let chosen = plan(&does, 2, false, &mut None).unwrap();
        assert_eq!(chosen, [(1, 0)]);
        assert_eq!(faults(&does, &air, false, false, false), Some(vec!["what a copy at its place writes"]));
        assert_eq!(safe_guards(&does, &air, &chosen), Err(PLACED_SOURCE_ON_CPU));
        // A fill nothing in the air writes, behind a copy whose source flights write: left on
        // the CPU, where title memory does not hold the copy.
        let does = [at_place(0, 40, 8), fill(0, 4, false), other];
        let chosen = plan(&does, 2, false, &mut None).unwrap();
        assert_eq!(faults(&does, &air, false, false, false), Some(vec!["a fill on the CPU"]));
        assert_eq!(safe_guards(&does, &air, &chosen), Err(SAFE_READ_BEHIND));
        // Ahead of the copy it reads the bytes from before it: right, and let through.
        let does = [fill(0, 4, false), at_place(0, 40, 8), other];
        assert_eq!(faults(&does, &air, false, false, true), Some(vec![]));
        assert!(readers_ahead_only(&does, &air));
        // A copy on the card ahead of a copy at its place out of upload memory writes its source.
        let does = [copy(16, 40, 8, true), scratch(0, 16)];
        let chosen = plan(&does, 2, true, &mut None).unwrap();
        assert_eq!(faults(&does, &air, false, true, false), Some(vec!["what a copy at its place writes"]));
        assert_eq!(safe_guards(&does, &air, &chosen), Err(SAFE_SOURCE_TAKEN));
        // Out of the host copy, the copy is right; title memory under it, which a fill behind
        // it reads, is not.
        let does = [copy(16, 40, 8, true), at_place(0, 16, 8)];
        assert_eq!(faults(&does, &air, false, true, false), Some(vec![]));
        let does = [copy(16, 40, 8, true), at_place(0, 16, 8), fill(0, 4, false)];
        assert_eq!(faults(&does, &air, false, true, false), Some(vec!["a fill on the CPU"]));
        assert_eq!(faults(&does, &air, false, true, true), None);
        // A copy at its place out of upload memory behind one whose bytes title memory is left
        // without, reading them.
        let does = [at_place(16, 40, 8), scratch(0, 16), other];
        let chosen = plan(&does, 2, false, &mut None).unwrap();
        assert_eq!(faults(&does, &air, false, false, false), Some(vec!["what a copy at its place writes"]));
        assert_eq!(safe_guards(&does, &air, &chosen), Err(SAFE_READ_BEHIND));
    }

    #[test]
    fn steps_in_the_way_are_refused() {
        let taken = copy(1000, 5000, 100, true);
        assert!(plan(&[taken, Does::Run], 2, true, &mut None).is_err());
        // A texture that itself waits for flights; a fill that cannot be
        // taken but waits.
        assert!(plan(&[taken, Does::Read { from: 1, to: 2, asked: true }], 2, true, &mut None).is_err());
        assert!(plan(&[Does::Fill { src: 1, len: 1, asked: true, to: false }], 2, true, &mut None).is_err());
        // Reads on the CPU of what it writes: behind it, not ahead of it.
        for read in [Does::Read { from: 900, to: 1001, asked: false }, stuck(1050, 3)] {
            assert!(plan(&[taken, read], 2, true, &mut None).is_err(), "{read:?} behind");
            assert_eq!(planned(&[read, taken]), [(1, 0)], "{read:?} ahead");
        }
        // Also of what is taken along.
        assert!(plan(&[taken, copy(3000, 1000, 10, false), stuck(3005, 1)], 2, true, &mut None).is_err());
        // Into itself, and copies without stage 2.
        assert!(plan(&[copy(1000, 1050, 100, true)], 2, true, &mut None).is_err());
        assert!(plan(&[taken], 1, true, &mut None).is_err());
        assert!(plan(&[fill(1000, 4, true), copy(1000, 5000, 100, false)], 1, true, &mut None).is_err());
    }

    #[test]
    fn a_refresh_of_another_host_copy_is_seen() {
        let does = [Does::Refresh { shadow: 7, from: 100, to: 200 }];
        assert!(!elsewhere(&does, 7, 100, 200));
        assert!(elsewhere(&does, 8, 199, 300));
        assert!(!elsewhere(&does, 8, 200, 300));
    }

    /// A value written behind a flight, or a read-back, is in no host copy
    /// before it lands.
    #[test]
    fn what_no_host_copy_holds_is_refused() {
        let writers = [Writer { shadow: None, from: 100, to: 108, copy: false, left: false }];
        assert!(holder(&writers, 104, 120).is_err());
    }

    /// Reads are all before writes, between two buffers and within one, and
    /// the buffers are usable in the lists that follow in the same call.
    #[test]
    fn the_card_copies_what_is_recorded() {
        let Some(host) = host() else {
            return; // no host GPU
        };
        let (a, a_data) = host.shared_buffer(1 << 16).unwrap();
        let (b, b_data) = host.shared_buffer(1 << 16).unwrap();
        // SAFETY: mappings of 64 KiB.
        let (a_bytes, b_bytes) =
            unsafe { (std::slice::from_raw_parts_mut(a_data, 1 << 16), std::slice::from_raw_parts_mut(b_data, 1 << 16)) };
        for (i, (x, y)) in a_bytes.iter_mut().zip(b_bytes.iter_mut()).enumerate() {
            (*x, *y) = (i as u8 ^ (i >> 8) as u8, 0xee);
        }
        let was = a_bytes.to_vec();
        let own = host.own_list().unwrap();
        // Within `a` (there and back), from `a` to `b`, and a read alone.
        record(
            true,
            &own.list.list,
            &own.between,
            &[(&a, 33, 0, 100), (&a, 2000, 256, 100), (&a, 5001, 512, 7), (&a, 9, 1024, 4)],
            &[(&a, 2000, 0, 100), (&a, 33, 256, 100), (&b, 77, 512, 7)],
        );
        // A level behind it, of what it wrote.
        record(false, &own.list.list, &own.between, &[(&b, 77, 2048, 7)], &[(&b, 1077, 2048, 7)]);
        own.list.close();
        // A list behind it that uses the buffers in other ways.
        let next = host.new_list().unwrap();
        let (out, out_data) = host.shared_buffer(1 << 16).unwrap();
        // SAFETY: an open list; live buffers.
        unsafe {
            next.list.CopyBufferRegion(&out, 0, &own.between, 1024, 4);
            next.list.CopyBufferRegion(&b, 4096, &a, 33, 100);
        }
        next.close();
        host.execute(&[&own.list, &next]);
        // With the debug layer (`VICTORY_D3D12_DEBUG=1`, diagnostics).
        assert_eq!(host.log_messages(), None);
        assert_eq!(a_bytes[2000..2100], was[33..133]);
        assert_eq!(a_bytes[33..133], was[2000..2100]);
        assert_eq!(b_bytes[77..84], was[5001..5008]);
        assert_eq!(b_bytes[1077..1084], was[5001..5008]);
        assert_eq!(b_bytes[4096..4196], was[2000..2100]);
        // SAFETY: a mapping of 64 KiB.
        assert_eq!(unsafe { std::slice::from_raw_parts(out_data, 4) }, &was[9..13]);
        assert!(b_bytes[..77].iter().all(|&x| x == 0xee));
        a_bytes[2000..2100].copy_from_slice(&was[2000..2100]);
        a_bytes[33..133].copy_from_slice(&was[33..133]);
        assert_eq!(a_bytes, &was[..]);
        // As the landing does: its next use records anew.
        POOL.lock().unwrap().push(own);
        let own = host.own_list().unwrap();
        own.list.close();
    }

    /// The whole way, in a process of its own with the relay on:
    /// `VICTORY_RELAY=2 VICTORY_CARD_STEPS=2 cargo test -p victory-gpu --lib
    /// card_steps -- --ignored --test-threads=1`. A flight's list writes
    /// part of what the next submission's copy reads, the title wrote the
    /// rest; the copy is done on the card behind the flight, and a second
    /// one reads what the first wrote. Title memory ends as on the CPU.
    #[test]
    #[ignore = "wants VICTORY_RELAY=2 VICTORY_CARD_STEPS=2 and a process of its own"]
    fn a_copy_behind_a_flight_reads_what_the_flight_wrote() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        const LEN: usize = 4 << 20;
        // Without it (`TEST_UNWATCHED=1`) the title's bytes cannot be put in
        // under a flight's writes: the flights that declared them are waited
        // for.
        let write_watch = if std::env::var_os("TEST_UNWATCHED").is_some() { 0 } else { 0x20_0000 };
        let Some(host) = host() else {
            return;
        };
        assert!(relay_exact() && stage() == 2, "set VICTORY_RELAY=2 VICTORY_CARD_STEPS=2");
        // Two title buffers: in the first a copy within it, from it into the
        // second, and back.
        let (title, start) = {
            // SAFETY: memory of our own, never freed.
            let base = unsafe { VirtualAlloc(std::ptr::null(), LEN, MEM_RESERVE | MEM_COMMIT | write_watch, PAGE_READWRITE) }.cast::<u8>();
            assert!(!base.is_null());
            // SAFETY: `LEN` bytes just committed.
            (unsafe { std::slice::from_raw_parts_mut(base, LEN) }, base as usize)
        };
        const HALF: usize = LEN / 2;
        crate::shadow::register(0x1111, start as u64, HALF as u64);
        crate::shadow::register(0x2222, (start + HALF) as u64, HALF as u64);
        let first = crate::shadow::find(start as u64, 64).unwrap();
        let (slow_from, slow_to) = (host.uav_buffer(64 << 20).unwrap(), host.uav_buffer(64 << 20).unwrap());
        let before = DONE[1].load(Ordering::Relaxed);
        let mut lists = Vec::new();
        for round in 0..8usize {
            // The title writes; then a "shader" of a flight writes 300 bytes
            // of what the copy reads, behind some work.
            let seed = |i: usize| (i * 7 + round * 13 + i / 251) as u8;
            for (i, b) in title[4000..6000].iter_mut().enumerate() {
                *b = seed(i);
            }
            let (upload, data) = host.upload_buffer(4096).unwrap();
            for i in 0..300 {
                // SAFETY: inside the mapping.
                unsafe { data.add(i).write(0x80 | (round * 31 + i) as u8) };
            }
            let a = host.new_list().unwrap();
            first.refresh(&a, start as u64, HALF as u64);
            first.gpu_writes(&a, start as u64, HALF as u64);
            // SAFETY: an open list; live buffers.
            unsafe {
                for _ in 0..24 {
                    a.list.CopyBufferRegion(&slow_to, 0, &slow_from, 0, 64 << 20);
                }
                a.list.CopyBufferRegion(&first.buffer, 4500, &upload, 0, 300);
                a.list
                    .ResourceBarrier(&[transition(&first.buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);
            }
            a.close();
            host.execute_own(&a);
            // With the flight in the air, beside what it writes.
            for (i, b) in title[5300..5400].iter_mut().enumerate() {
                *b = seed(1300 + i) ^ 0x5c;
            }
            // Thousands of runs of bytes of its own.
            for b in title[1_700_000..1_708_000].iter_mut().step_by(2) {
                *b = 1 + round as u8;
            }
            // Into the second buffer, and within the first.
            let b = host.new_list().unwrap();
            b.defer_copy((start + HALF + 100) as *mut u8, (start + 4001) as *const u8, 1500);
            b.defer_copy((start + 900_001) as *mut u8, (start + 4400) as *const u8, 777);
            b.defer_copy((start + HALF + 10_000) as *mut u8, (start + 1_700_000) as *const u8, 8000);
            // What depends on them: a copy of the first copy, upload memory
            // filled from that, and the first one's bytes copied over.
            b.defer_copy((start + 1_500_000) as *mut u8, (start + HALF + 600) as *const u8, 700);
            let (staging, staged) = b.upload(host, 4096).unwrap();
            b.defer_fill_buffer(&staging, staged, (start + 1_500_100) as *const u8, 500);
            b.defer_copy((start + HALF + 300) as *mut u8, (start + 8000) as *const u8, 64);
            b.close();
            host.execute_own(&b);
            // What the first wrote, read by the next submission.
            let c = host.new_list().unwrap();
            c.defer_copy((start + 1_200_000) as *mut u8, (start + HALF + 100) as *const u8, 1500);
            c.close();
            let number = host.execute_own(&c);
            settle_now(WHY_SYNC);
            assert!(FINISHED.load(Ordering::Acquire) >= number);
            let wanted: Vec<u8> = (0..2000)
                .map(|i| match i {
                    500..800 => 0x80 | (round * 31 + i - 500) as u8,
                    1300..1400 => seed(i) ^ 0x5c,
                    _ => seed(i),
                })
                .collect();
            assert!(title[4000..6000] == wanted[..], "what the flight wrote, round {round}");
            // (The copy over the first one's bytes came last.)
            let mut over = wanted[1..1501].to_vec();
            over[200..264].fill(0);
            assert!(title[HALF + 100..HALF + 1600] == over[..], "the copy to the other buffer, round {round}");
            assert!(title[1_500_000..1_500_700] == wanted[501..1201], "the copy behind a copy, round {round}");
            // SAFETY: the mapping, which the flight wrote and has landed.
            let staged = unsafe { std::slice::from_raw_parts(staged, 500) };
            assert!(staged == &wanted[601..1101], "the fill behind it, round {round}");
            assert!(title[900_001..900_778] == wanted[400..1177], "the copy within the buffer, round {round}");
            assert!(title[1_200_000..1_201_500] == over[..], "the copy of the copy, round {round}");
            assert!(title[HALF..HALF + 100].iter().all(|&x| x == 0));
            assert!(title[HALF + 1600..HALF + 10_000].iter().all(|&x| x == 0));
            assert!(title[HALF + 18_000..].iter().all(|&x| x == 0));
            let runs = &title[HALF + 10_000..HALF + 18_000];
            assert!(runs.chunks(2).all(|b| b == [1 + round as u8, 0]), "the runs, round {round}");
            a.keep(&upload);
            lists.extend([a, b, c]);
        }
        assert_eq!(host.log_messages(), None);
        let done = DONE[1].load(Ordering::Relaxed) - before;
        eprintln!("{done} of 48 copies were done on the card, {} submissions waited", DONE[3].load(Ordering::Relaxed));
        eprintln!("settles for title memory under shader writes: {}", LATE_STATS[WHY_STALE].load(Ordering::Relaxed));
        assert!(done >= 20, "only {done} copies were done on the card");
    }
}
