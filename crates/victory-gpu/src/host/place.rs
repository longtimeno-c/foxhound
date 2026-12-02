//! The title's buffer copies, done on the card at their place in the list
//! (`VICTORY_COPIES_IN_PLACE`, on by default; `0`: all at submission, on the
//! CPU, as before).
//!
//! A buffer copy was done in title memory when its list was submitted, before
//! any draw of the submission ran, and the host copies refreshed after it.
//! That is another order than the list's: draws ahead of the copy read what
//! it put; of two copies to the same bytes with a draw behind each, both
//! draws read the second; a source that a dispatch of the same submission
//! writes first was read as it was before it; and a destination the
//! submissions in the air still read changed under them (where its host copy
//! has one side only, `crate::shadow::card_all`).
//!
//! Now the list copies, in the destination's host copy: out of the source's
//! host copy where shaders write that one, else out of upload memory of the
//! list that takes the source's bytes when the list is submitted (a source
//! shaders never wrote is the title's CPU's, or a copy's put there earlier in
//! the submission). What is written there is a shader's write from then on:
//! the bytes are declared, and what the card made of them is put into title
//! memory before the title is told of the submission.
//!
//! Title memory takes the copy at submission as well, as it did: fills of
//! upload memory, textures and host copies that lie over the same bytes read
//! it there. The reference of the destination's host copy takes the same
//! bytes ([`Shadow::placed_copy`]), so what the landing finds is what the card
//! made of them afterwards (a counter copied to zero and counted up; a source
//! that a shader wrote in between), and nothing is sent up over it. Where
//! flights in the air may write the source or the destination this is left to
//! the landing: what they wrote is not in title memory yet, and what they
//! will put there must not stand over this copy's bytes. If a step of the
//! submission reads the destination on the CPU, it waits for them instead
//! ([`Placed::waits`]).
//!
//! Copies to memory that has no host copy yet are done as before: nothing on
//! the card has read or written it. So are those of more than 8 MiB out of
//! memory shaders do not write (streaming).

use super::*;
use crate::shadow::Shadow;

pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_COPIES_IN_PLACE").is_none_or(|v| v != "0"))
}

/// The most bytes copied out of memory shaders do not write.
const MOST: usize = 8 << 20;

/// Since the last frame-rate line: copies at their place, their bytes, those
/// out of a host copy, and texture copies out of one.
pub(super) static STATS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// What the CPU does at submission for a copy at its place in a list.
pub(super) struct Placed {
    pub(super) dst: usize,
    pub(super) src: usize,
    pub(super) len: usize,
    /// The destination's host copy.
    pub(super) shadow: std::sync::Arc<Shadow>,
    /// Upload memory the list copies from, to be given the source's bytes.
    from: Option<usize>,
}

impl Placed {
    /// Whether the list copies out of its own upload memory, which takes the
    /// source's bytes from title memory at submission (not out of the
    /// source's host copy at its place).
    pub(super) fn source_on_cpu(&self) -> bool {
        self.from.is_some()
    }

    /// Whether the copy's bytes are the title's own although flights in the
    /// air (`written`) may write them ([`placed_is_titles`]): the destination
    /// by what flights declare and what has landed there, and the source
    /// either not declared or the title's by the rule for fills
    /// (`super::fill_is_titles`).
    pub(super) fn titles(&self, written: &[(usize, usize)]) -> bool {
        placed_is_titles(self.dst, self.len, touches(written, self.dst, self.dst + self.len))
            && (!touches(written, self.src, self.src + self.len) || super::fill_is_titles(self.src, self.len))
    }

    /// Notes a copy taken for the title's own ([`Placed::titles`]), at a
    /// power-of-two count.
    pub(super) fn taken(&self) {
        static TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = TAKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::info!(
                n,
                dst = format_args!("{:#x}", self.dst),
                src = format_args!("{:#x}", self.src),
                len = self.len,
                "a copy at its place taken for the title's own under flights' declared writes: what reads it on \
                 the CPU does not wait for them (VICTORY_PLACED_TITLE)"
            );
        }
    }

    /// Whether flights that write `written` are waited for.
    pub(super) fn waits(&self, written: &[(usize, usize)]) -> Waits {
        if self.titles(written) {
            return Waits::No;
        }
        let source = touches(written, self.src, self.src + self.len);
        if source && self.from.is_some() {
            return Waits::Yes;
        }
        match source || touches(written, self.dst, self.dst + self.len) {
            true => Waits::ForReaders,
            false => Waits::No,
        }
    }

    /// At submission, in the order of the steps: the list's upload memory
    /// takes the source's bytes and, if `free` (no flight in the air may write
    /// source or destination) or `titles` ([`Placed::titles`]), title memory
    /// at the destination does. Gives the bytes if it took them and the
    /// destination's reference is to take them too (`free` alone: with
    /// flights in the air the reference is left to this submission's landing,
    /// so that a flight ahead of it does not find the bytes from before the
    /// copy to differ from it and put them back).
    pub(super) fn prepare(&self, free: bool, titles: bool) -> Option<Vec<u8>> {
        if !free && !titles && super::card_steps::placed_safe() {
            left(&self.shadow, self.dst, self.len);
        }
        if !free && !titles && self.from.is_none() {
            return None;
        }
        let mut bytes = vec![0u8; self.len];
        // (What is not there reads as zeros, as any copy's source.)
        copy_mapped(bytes.as_mut_ptr(), self.src as *const u8, self.len, false);
        if let Some(to) = self.from {
            // SAFETY: the list's own upload memory of that many bytes.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, self.len) };
        }
        if !free && !titles {
            return None;
        }
        copy_mapped(self.dst as *mut u8, bytes.as_ptr(), self.len, true);
        crate::watch::wrote(self.dst, self.len);
        if !free {
            return None;
        }
        // Title memory that is not all there was left alone.
        let mut there = vec![0u8; self.len];
        (read_into(self.dst as *const u8, &mut there) && there == bytes).then_some(bytes)
    }
}

/// Whether a copy at its place in a list into bytes that flights in the air
/// may write is taken for the title's own: title memory takes it at
/// submission, as with nothing in the air, and the steps of the submission
/// that read its destination on the CPU do not wait for the flights
/// (`VICTORY_PLACED_TITLE=1`; off by default). After Leila patch 0010
/// (tshadofr/Leila).
///
/// The title copies a few hundred bytes of constants a frame into its ring,
/// in the heap that the skinning passes declare written as a whole, and fills
/// a constant buffer from them in the same submission. The copy was left to
/// the card alone, so the fill stood until every flight had landed (Leila
/// measured 30 to 52 ms a frame of the submitting thread on an RTX 2060 SUPER,
/// the frame line's "title memory read ... a fill of upload memory").
///
/// Only copies of 64 KiB or less. `declared`: whether a flight in the air
/// declares the destination at all. Where none does, nothing in the air can
/// write it, so only the copy's source is in question
/// (`super::fill_is_titles`, `VICTORY_FILL_TITLE`). Where one does, the
/// destination counts as the title's while no shader's write went into it in
/// the last 600 frames. `VICTORY_PLACED_UNDECLARED=0`: the last 600 frames
/// asked of every destination.
///
/// The reference of the destination's host copy is left as it is (it takes
/// the bytes when this submission lands, [`Placed::prepare`]): a flight ahead
/// of it, whose snapshot holds the bytes from before the copy, finds them
/// equal to the reference and puts nothing over the copy in title memory.
///
/// What can go wrong: a flight in the air whose shader does write those
/// bytes, for the first time in 600 frames, lands after the copy was taken:
/// title memory holds its bytes, not the copy's, until this submission lands
/// (the card has them in the right order all along). That is the class of the
/// skin and dark-water noise seen with `VICTORY_PLACED_READS`.
pub(super) fn placed_is_titles(dst: usize, len: usize, declared: bool) -> bool {
    const SMALL: usize = 64 << 10;
    crate::asked_for!("VICTORY_PLACED_TITLE")
        && len <= SMALL
        && (!declared && crate::toggled!("VICTORY_PLACED_UNDECLARED") || !crate::watch::landed_lately(dst, len, 600))
}

/// Whether a copy waits for flights before its submission is prepared: not;
/// yes, as it takes a source on the CPU that they may write; or only if
/// another step of the submission reads its destination on the CPU.
pub(super) enum Waits {
    No,
    ForReaders,
    Yes,
}

/// Copies at their place whose bytes title memory was left without until their submission lands
/// (`VICTORY_PLACED_SAFE`): the destination's host copy, the destination, its end, and the
/// submission ([`STARTED`]'s number while it was prepared).
type Left = (std::sync::Arc<Shadow>, usize, usize, u64);

static LEFT: Mutex<Vec<Left>> = Mutex::new(Vec::new());

/// With `VICTORY_PLACED_SAFE`: the submission being prepared leaves title memory at `[dst, dst +
/// len)` to its landing ([`Placed::prepare`], not `free`). Until it has landed, another host copy
/// of those bytes takes them from title memory without the copy (a buffer nested in a heap, a
/// second view): [`left_in_air`] names them to [`super::card_steps::copies`], whose readers wait.
fn left(shadow: &std::sync::Arc<Shadow>, dst: usize, len: usize) {
    let number = STARTED.load(Ordering::Acquire);
    let mut all = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    still_in_air(&mut all, FINISHED.load(Ordering::Acquire));
    all.push((shadow.clone(), dst, dst + len, number));
}

/// Of `all`, those whose submission has not landed by `finished` (each was prepared as the
/// submission of its number: [`FINISHED`] at or past it has merged what the card copied).
fn still_in_air<T>(all: &mut Vec<(T, usize, usize, u64)>, finished: u64) {
    all.retain(|l| l.3 > finished);
}

/// The highest submission number seen in the line of flights ([`left_in_air`]).
static SENT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The copies at their place, of submissions in the air, whose bytes title memory was left
/// without ([`left`]): host copy, destination, end. `sent`: the highest submission number in the
/// line of flights now. Only those of submissions seen in the line are named: one prepared but
/// not yet sent (by the thread that sends, `VICTORY_SUBMIT_SPLIT`) has nothing on the card to
/// land, and a wait for it ([`super::relay_wait`]) could stand until the sender comes to it.
pub(super) fn left_in_air(sent: u64) -> Vec<(std::sync::Arc<Shadow>, usize, usize)> {
    let sent = SENT.fetch_max(sent, Ordering::AcqRel).max(sent);
    let mut all = LEFT.lock().unwrap_or_else(|e| e.into_inner());
    if all.is_empty() {
        return Vec::new();
    }
    still_in_air(&mut all, FINISHED.load(Ordering::Acquire));
    all.iter().filter(|l| l.3 <= sent).map(|l| (l.0.clone(), l.1, l.2)).collect()
}

/// Whether a step of `runs` reads one of `ranges` on the CPU.
///
/// With `VICTORY_PLACED_SAFE`, also a refresh of a host copy other than the destination's of a
/// copy at its place there: it takes title memory, which does not hold the copy until the
/// landing (a buffer nested in the title's heap, read through a view of the whole heap).
pub(super) fn read_by(runs: &[&HostList], mut ranges: Vec<(usize, usize)>) -> bool {
    join_ranges(&mut ranges, []);
    if super::card_steps::placed_safe() && refreshed_elsewhere(runs, &ranges) {
        super::card_steps::safe_counted(super::card_steps::Safe::RefreshWaited);
        return true;
    }
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| match step {
            &Step::Copy(_, src, len) | &Step::Fill(_, src, len, _) => touches(&ranges, src, src + len),
            Step::Texture(staging) => {
                let (at, len) = staging.memory();
                touches(&ranges, at, at + len)
            }
            &Step::Plane((at, len), _) => touches(&ranges, at, at.saturating_add(len)),
            Step::Host(_, (from, to)) => touches(&ranges, *from, *to),
            Step::Placed(p) => p.from.is_some() && touches(&ranges, p.src, p.src + p.len),
            _ => false,
        })
    })
}

/// Whether `runs` refresh, over `ranges` (destinations of copies at their place), a host copy
/// that is none of those copies' own.
fn refreshed_elsewhere(runs: &[&HostList], ranges: &[(usize, usize)]) -> bool {
    let mut own: Vec<usize> = Vec::new();
    for list in runs {
        for step in &list.deferred().copies {
            if let Step::Placed(p) = step
                && touches(ranges, p.dst, p.dst + p.len)
            {
                own.push(std::sync::Arc::as_ptr(&p.shadow) as usize);
            }
        }
    }
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| match step {
            Step::Refresh(shadow, at, len) => {
                touches(ranges, *at, *at + *len) && !own.contains(&(std::sync::Arc::as_ptr(shadow) as usize))
            }
            _ => false,
        })
    })
}

/// Everything recorded so far is done, and seen, before what follows.
///
/// # Safety
/// An open list.
unsafe fn wait_for_all(host: &Host, list: &ID3D12GraphicsCommandList) {
    static ENHANCED: OnceLock<bool> = OnceLock::new();
    let enhanced = *ENHANCED.get_or_init(|| {
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        // SAFETY: a feature structure of its size.
        let known = unsafe {
            host.device.CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS12,
                (&raw mut o).cast(),
                size_of::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>() as u32,
            )
        };
        known.is_ok() && o.EnhancedBarriersSupported.as_bool()
    });
    // SAFETY: the caller's.
    unsafe {
        if enhanced && let Ok(list) = list.cast::<ID3D12GraphicsCommandList7>() {
            let all = [D3D12_GLOBAL_BARRIER {
                SyncBefore: D3D12_BARRIER_SYNC_ALL,
                SyncAfter: D3D12_BARRIER_SYNC_ALL,
                AccessBefore: D3D12_BARRIER_ACCESS_COMMON,
                AccessAfter: D3D12_BARRIER_ACCESS_COMMON,
            }];
            list.Barrier(&[D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_GLOBAL,
                NumBarriers: 1,
                Anonymous: D3D12_BARRIER_GROUP_0 {
                    pGlobalBarriers: all.as_ptr(),
                },
            }]);
            return;
        }
        let alias = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                Aliasing: std::mem::ManuallyDrop::new(D3D12_RESOURCE_ALIASING_BARRIER {
                    pResourceBefore: std::mem::ManuallyDrop::new(None),
                    pResourceAfter: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        let uav = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(None),
                }),
            },
        };
        list.ResourceBarrier(&[alias, uav]);
    }
}

/// The host copy of `[src, src + len)` if shaders write it: what it holds at
/// a place in a list is not what title memory holds at submission.
fn shaders_own(src: usize, len: usize) -> Option<std::sync::Arc<Shadow>> {
    crate::shadow::peek(src as u64, len as u64).filter(|s| s.written() && !s.in_place())
}

impl HostList {
    /// Copies `len` bytes of title memory at `src` to `dst`, at this place of
    /// the list (see the file). `false` if it is to be done at submission.
    pub(crate) fn place_copy(&self, dst: usize, src: usize, len: usize) -> bool {
        if !on() {
            return false;
        }
        let Some(host) = host() else {
            return false;
        };
        let Some(to) = crate::shadow::peek(dst as u64, len as u64).filter(|s| !s.in_place()) else {
            return false;
        };
        // (`VICTORY_PLACED_SAFE`.) Card memory with no CPU's side (`VICTORY_WC_BAR`): title memory
        // could never be given what the card copies there while flights are in the air; done at
        // submission instead, as before copies at their place.
        let safe = super::card_steps::placed_safe();
        if safe && to.mapped_only() {
            super::card_steps::safe_counted(super::card_steps::Safe::NotPlaced);
            return false;
        }
        let own = shaders_own(src, len);
        let scratch = match &own {
            Some(_) => None,
            None if len <= MOST => match self.scratch_at(len as u64) {
                Some(scratch) => Some(scratch),
                None => return false,
            },
            None => return false,
        };
        let at = to.offset(dst as u64);
        // What the title's CPU wrote around and under it so far goes first.
        to.refresh(self, dst as u64, len as u64);
        // SAFETY (both): an open list; live buffers (the list holds the
        // copies and its scratch memory), ranges inside them.
        unsafe { wait_for_all(host, &self.list) };
        match (&own, &scratch) {
            (Some(from), _) => {
                from.refresh(self, src as u64, len as u64);
                let offset = from.offset(src as u64);
                if from.buffer.as_raw() == to.buffer.as_raw() {
                    let Some(between) = self.between(host, len as u64) else {
                        return false;
                    };
                    unsafe {
                        self.list.CopyBufferRegion(&between, 0, &from.buffer, offset, len as u64);
                        self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                        wait_for_all(host, &self.list);
                        self.list.CopyBufferRegion(&to.buffer, at, &between, 0, len as u64);
                    }
                } else {
                    unsafe { self.list.CopyBufferRegion(&to.buffer, at, &from.buffer, offset, len as u64) };
                }
                STATS[2].fetch_add(1, Ordering::Relaxed);
            }
            (None, Some((from, offset, _))) => unsafe {
                self.list.CopyBufferRegion(&to.buffer, at, from, *offset, len as u64);
            },
            (None, None) => return false,
        }
        unsafe { wait_for_all(host, &self.list) };
        STATS[0].fetch_add(1, Ordering::Relaxed);
        STATS[1].fetch_add(len as u64, Ordering::Relaxed);
        // With `VICTORY_PLACED_SAFE`, also where shaders' writes stay on the card
        // (`VICTORY_WC_NO_BACK`, `Shadow::keeps_writes`): a copy is not a shader's result the
        // title never reads. Declared nothing, title memory had the copy only when nothing in the
        // air wrote its source or destination at submission (`Placed::prepare`, `free`); else
        // never, and later fills on the CPU read the old bytes, and a refresh of a page beside
        // them put those back over the card's. Declared, the landing compares and merges the
        // copied bytes, readers in the air wait for them, and no refresh writes over them.
        if safe && to.keeps_writes() {
            to.gpu_writes_back(self, dst as u64, len as u64);
            super::card_steps::safe_counted(super::card_steps::Safe::Declared);
            super::card_steps::safe_add(super::card_steps::Safe::DeclaredBytes, len as u64);
        } else {
            to.gpu_writes(self, dst as u64, len as u64);
        }
        let mut deferred = self.deferred();
        deferred.copies.push(Step::Placed(Placed {
            dst,
            src,
            len,
            shadow: to,
            from: scratch.map(|s| s.2 as usize),
        }));
        deferred.title_written();
        self.changed_something();
        true
    }

    /// For a copy of `[src, src + len)` into a texture: a buffer (readable by
    /// copies) that holds what shaders wrote there, at this place of the list.
    /// `None` where shaders do not write it.
    pub(crate) fn place_source(&self, src: usize, len: usize) -> Option<ID3D12Resource> {
        if !on() {
            return None;
        }
        let host = host()?;
        let from = shaders_own(src, len)?;
        let between = self.between(host, len as u64)?;
        from.refresh(self, src as u64, len as u64);
        STATS[3].fetch_add(1, Ordering::Relaxed);
        // SAFETY: an open list; live buffers, ranges inside them.
        unsafe {
            wait_for_all(host, &self.list);
            self.list.CopyBufferRegion(&between, 0, &from.buffer, from.offset(src as u64), len as u64);
            self.list.ResourceBarrier(&[transition(&between, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            wait_for_all(host, &self.list);
        }
        Some(between)
    }

    /// A buffer on the card for this recording alone.
    fn between(&self, host: &Host, len: u64) -> Option<ID3D12Resource> {
        let buffer = host.uav_buffer(len.next_multiple_of(1 << 16))?;
        name(&buffer, || "bytes between copies".into());
        self.keep(&buffer);
        Some(buffer)
    }
}

#[cfg(test)]
mod tests {
    /// Copies at their place left to the landing are named until their submission has landed.
    #[test]
    fn left_copies_go_when_their_submission_lands() {
        let mut all = vec![((), 0x1000, 0x1100, 7u64), ((), 0x2000, 0x2100, 9)];
        super::still_in_air(&mut all, 6);
        assert_eq!(all.len(), 2);
        super::still_in_air(&mut all, 7);
        assert_eq!(all, [((), 0x2000, 0x2100, 9)]);
        super::still_in_air(&mut all, 12);
        assert!(all.is_empty());
    }

    /// What copies with two sides cost to make (ignored: a measurement for
    /// `VICTORY_CARD_ALL`): buffers of 64 KiB on the card and in the PC's
    /// memory.
    #[test]
    #[ignore]
    fn small_buffers_cost() {
        let Some(host) = super::host() else {
            return;
        };
        const N: usize = 1000;
        let used = || host.video_memory().map_or(0, |m| m[1] >> 20);
        let before = used();
        let t = std::time::Instant::now();
        let card: Vec<_> = (0..N).map(|_| host.uav_buffer(1 << 16)).collect();
        let card_us = t.elapsed().as_micros() as f64 / N as f64;
        let after = used();
        let t = std::time::Instant::now();
        let pc: Vec<_> = (0..N).map(|_| host.shared_buffer(1 << 16)).collect();
        let pc_us = t.elapsed().as_micros() as f64 / N as f64;
        println!(
            "{N} buffers of 64 KiB: on the card {card_us:.0} us each, {} MB of its memory; in the PC's memory {pc_us:.0} us each",
            after.saturating_sub(before)
        );
        drop((card, pc));
    }
}
