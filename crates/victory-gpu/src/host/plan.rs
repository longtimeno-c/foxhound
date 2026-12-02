//! A submission's lists folded per copy on the threads beside while the
//! submitting thread plans the card's steps, waits for flights and sweeps
//! (`VICTORY_PLAN_AHEAD=1`; off by default). After ReVIctory 193c2f3
//! (zeex64, GPL-3.0), adapted to foxhound's one walk ([`Batch::copy_spans`])
//! and its refreshes in front ([`Batch::refresh_front`]).
//!
//! Without it the submitting thread walks all the steps of a submission
//! (some 60,000 in a world submission) twice after the submission lock:
//! once for each copy's span of refreshes (the one asking's ranges and the
//! look under flights' writes), once for the refreshes in front of the steps
//! (`front_spans`). ReVIctory measured about 2.7 ms a frame of such walks
//! moved off the submitting thread (9950X3D). Here a helper folds each list
//! ([`fold`]), longest first, as soon as the submission holds its lock; the
//! submitting thread then joins the folds ([`join_whole`], [`join_front`]),
//! which is the same answer from a few hundred entries.
//!
//! What is read is the same: a list's steps are only ever pushed while it is
//! recorded, and a fold is checked against its list's steps when taken (their
//! number and where they lie) and made again if they changed. A job never
//! waits for a list's lock (the submitting thread may hold it while it does
//! queued jobs of the threads beside); a fold it could not make is made where
//! it is taken, as is the fold of a list the submission gained after it began
//! (the card's own steps). Small submissions are walked as before.
//!
//! With the diagnostics build the gaps counted inside each copy's span
//! (`GAPS`) are counted on the walked path only.

use super::{Batch, ByCopy, HostList, Step};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A copy refreshed, with a span (from, to).
type Span = (Arc<crate::shadow::Shadow>, usize, usize);

/// Whether a submission's lists are folded beside (`VICTORY_PLAN_AHEAD=1`;
/// off by default). Only with the refreshes in front, which take the folds.
pub(super) fn plan_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLAN_AHEAD")) && super::refresh_front()
}

/// Fewer steps than this in a submission: walked where needed, as before.
const WIDE_PLAN_STEPS: usize = 4096;

/// Since the last frame line: submissions planned ahead, lists folded
/// beside, folds made where taken (the list's lock was held, its steps
/// changed, or it joined the submission after it began), nanoseconds waited
/// for the folds beside.
static PLANNED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// One list's steps folded per copy.
pub(super) struct ListFold {
    /// Each copy the list refreshes, in the order of its first refresh, with
    /// the span of all its refreshes: what [`Batch::copy_spans`] gathers.
    whole: Vec<Span>,
    /// Each copy the list refreshes or gives to shaders (by address), in the
    /// order of its first touch: the span of its refreshes before the list's
    /// first write of it by shaders (`usize::MAX, 0`: none), and whether the
    /// list gives it to shaders. What `front_spans` takes of the list.
    copies: Vec<(usize, usize, usize, bool)>,
    /// The textures the list brings up to date, in order (with
    /// `wide_textures`).
    textures: Vec<Arc<crate::texture::Staging>>,
}

/// Folds a list's `steps` ([`ListFold`]); `textures`: its textures noted.
pub(super) fn fold(steps: &[Step], textures: bool) -> ListFold {
    let mut whole: Vec<Span> = Vec::new();
    let mut whole_at: ByCopy<usize> = ByCopy::default();
    let mut copies: Vec<(usize, usize, usize, bool)> = Vec::new();
    let mut copies_at: ByCopy<usize> = ByCopy::default();
    let mut staged = Vec::new();
    // (Most come several times on end.)
    let (mut last_whole, mut last_copy) = (usize::MAX, usize::MAX);
    let mut copy_of = |copies: &mut Vec<(usize, usize, usize, bool)>, key: usize, last: &mut usize| {
        let i = if copies.get(*last).is_some_and(|c| c.0 == key) {
            *last
        } else {
            *copies_at.entry(key).or_insert_with(|| {
                copies.push((key, usize::MAX, 0, false));
                copies.len() - 1
            })
        };
        *last = i;
        i
    };
    for step in steps {
        match step {
            Step::Refresh(shadow, at, len) => {
                let (from, to) = (*at, *at + *len);
                let key = Arc::as_ptr(shadow) as usize;
                let i = if whole.get(last_whole).is_some_and(|w| Arc::as_ptr(&w.0) as usize == key) {
                    last_whole
                } else {
                    *whole_at.entry(key).or_insert_with(|| {
                        whole.push((shadow.clone(), from, to));
                        whole.len() - 1
                    })
                };
                last_whole = i;
                let w = &mut whole[i];
                (w.1, w.2) = (w.1.min(from), w.2.max(to));
                let c = copy_of(&mut copies, key, &mut last_copy);
                let c = &mut copies[c];
                if !c.3 {
                    (c.1, c.2) = (c.1.min(from), c.2.max(to));
                }
            }
            Step::GpuWrite(shadow, ..) => {
                let key = Arc::as_ptr(shadow) as usize;
                let c = copy_of(&mut copies, key, &mut last_copy);
                copies[c].3 = true;
            }
            Step::Texture(staging) if textures => staged.push(staging.clone()),
            _ => {}
        }
    }
    ListFold { whole, copies, textures: staged }
}

/// Per copy the span of everything `folds` refresh, in the order of the
/// copies' first refreshes, into `spans` and `spans_at`: what
/// [`Batch::copy_spans`] finds walking the steps.
pub(super) fn join_whole(folds: &[ListFold], spans: &mut Vec<Span>, spans_at: &mut ByCopy<usize>) {
    spans.clear();
    spans_at.clear();
    for fold in folds {
        for (shadow, from, to) in &fold.whole {
            match spans_at.entry(Arc::as_ptr(shadow) as usize) {
                std::collections::hash_map::Entry::Occupied(at) => {
                    let s = &mut spans[*at.get()];
                    (s.1, s.2) = (s.1.min(*from), s.2.max(*to));
                }
                std::collections::hash_map::Entry::Vacant(place) => {
                    place.insert(spans.len());
                    spans.push((shadow.clone(), *from, *to));
                }
            }
        }
    }
}

/// What `front_spans` finds over the steps of the lists `folds` are of, a
/// new part of the submission beginning at each of `parts`: per copy, in the
/// order of its first touch, the span of its refreshes up to its first write
/// by shaders in each part.
pub(super) fn join_front(folds: &[ListFold], parts: &[usize]) -> Vec<(usize, usize, usize)> {
    let mut at: ByCopy<usize> = ByCopy::default();
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    // The part that gave each to shaders last.
    let mut given: Vec<u32> = Vec::new();
    let mut part = 1;
    for (n, fold) in folds.iter().enumerate() {
        if parts.contains(&n) {
            part += 1;
        }
        for &(copy, from, to, writes) in &fold.copies {
            let i = *at.entry(copy).or_insert_with(|| {
                spans.push((copy, usize::MAX, 0));
                given.push(0);
                spans.len() - 1
            });
            if given[i] != part {
                let span = &mut spans[i];
                (span.1, span.2) = (span.1.min(from), span.2.max(to));
            }
            if writes {
                given[i] = part;
            }
        }
    }
    spans.retain(|s| s.1 < s.2);
    spans
}

/// [`Batch::refresh_front`]'s spans from the folds: the copies' spans (if the
/// one asking did not take them already), the textures due, and the spans in
/// front of the steps.
pub(super) fn front(
    batch: &mut Batch,
    folds: &[ListFold],
    parts: &[usize],
    due: &mut Vec<Arc<crate::texture::Staging>>,
) -> Vec<(usize, usize, usize)> {
    if batch.spans.is_empty() {
        join_whole(folds, &mut batch.spans, &mut batch.spans_at);
    }
    for fold in folds {
        for staging in &fold.textures {
            if batch.texture_due(staging) {
                due.push(staging.clone());
            }
        }
    }
    join_front(folds, parts)
}

/// A list's steps as they were folded: how many, and where they lay.
fn steps_mark(steps: &[Step]) -> (usize, usize) {
    (steps.len(), steps.as_ptr() as usize)
}

type Folded = Mutex<Option<(ListFold, (usize, usize))>>;

/// The folds of a submission's lists made beside ([`plan_ahead`]).
pub(super) struct Plan {
    /// The lists, by address.
    lists: Vec<usize>,
    folds: Arc<Vec<Folded>>,
    /// The jobs: waited for before the lists may go (on drop at the latest).
    spawned: Option<crate::shadow::Spawned>,
}

impl Plan {
    /// Begins folding `runs` beside, the longest first; `None` for a small
    /// submission (walked where needed, as before).
    ///
    /// The lists must outlive the plan: it waits for its jobs when taken or
    /// dropped.
    pub(super) fn start(runs: &[&HostList]) -> Option<Plan> {
        let lens: Vec<usize> = runs.iter().map(|l| l.deferred().copies.len()).collect();
        if runs.len() < 2 || lens.iter().sum::<usize>() < WIDE_PLAN_STEPS {
            return None;
        }
        PLANNED[0].fetch_add(1, Ordering::Relaxed);
        let lists: Vec<usize> = runs.iter().map(|&l| std::ptr::from_ref(l) as usize).collect();
        let folds: Arc<Vec<Folded>> = Arc::new((0..runs.len()).map(|_| Mutex::new(None)).collect());
        let mut order: Vec<usize> = (0..runs.len()).collect();
        order.sort_by_key(|&n| std::cmp::Reverse(lens[n]));
        let textures = super::wide_textures();
        let jobs: Vec<Box<dyn FnOnce() + Send>> = order
            .into_iter()
            .filter(|&n| lens[n] > 0)
            .map(|n| {
                let (list, folds) = (lists[n], folds.clone());
                Box::new(move || {
                    // SAFETY: the list outlives the plan, which waits for its
                    // jobs before it is dropped (`crate::shadow::Spawned`).
                    let list = unsafe { &*(list as *const HostList) };
                    // Never waits for a list's lock: the submitting thread
                    // may hold it while it does jobs of the queue.
                    let Ok(deferred) = list.deferred.try_lock() else {
                        return;
                    };
                    let folded = (fold(&deferred.copies, textures), steps_mark(&deferred.copies));
                    drop(deferred);
                    *folds[n].lock().unwrap_or_else(|e| e.into_inner()) = Some(folded);
                }) as Box<dyn FnOnce() + Send>
            })
            .collect();
        Some(Plan { lists, folds, spawned: Some(crate::shadow::wide_spawn(jobs)) })
    }

    /// The folds of `runs` (those planned, after one more list at their
    /// front at most), in order: waited for, and made here where there is
    /// none or the list's steps changed since.
    pub(super) fn take(&mut self, runs: &[&HostList]) -> Vec<ListFold> {
        if let Some(spawned) = self.spawned.take() {
            let waiting = std::time::Instant::now();
            spawned.wait();
            PLANNED[3].fetch_add(waiting.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
        let textures = super::wide_textures();
        let ours = runs.len().saturating_sub(self.lists.len());
        let mut out = Vec::with_capacity(runs.len());
        for (n, list) in runs.iter().enumerate() {
            let deferred = list.deferred();
            let planned = n
                .checked_sub(ours)
                .filter(|&k| self.lists.get(k) == Some(&(std::ptr::from_ref(*list) as usize)))
                .and_then(|k| self.folds[k].lock().unwrap_or_else(|e| e.into_inner()).take())
                .filter(|(_, mark)| *mark == steps_mark(&deferred.copies));
            match planned {
                Some((folded, _)) => {
                    PLANNED[1].fetch_add(1, Ordering::Relaxed);
                    out.push(folded);
                }
                None => {
                    if !deferred.copies.is_empty() {
                        PLANNED[2].fetch_add(1, Ordering::Relaxed);
                    }
                    out.push(fold(&deferred.copies, textures));
                }
            }
        }
        out
    }
}

/// The frame line's part ([`plan_ahead`]): said only while it is on.
pub(super) fn line(frames: f64) {
    let p: Vec<f64> = PLANNED.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    if p[0] > 0.0 {
        tracing::info!(
            "the lists folded per copy beside while the submission waits and asks, per frame (VICTORY_PLAN_AHEAD=1): {:.1} \
             submissions, {:.1} lists folded beside, {:.1} folded where taken, {:.2} ms waited for the folds",
            p[0],
            p[1],
            p[2],
            p[3] / 1e6
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Touch, front_spans};

    /// The folds joined are what `front_spans` finds over all the steps, and
    /// the copies' spans what one walk finds, for lists of refreshes and
    /// writes by shaders in several parts.
    #[test]
    fn joined_folds_are_the_walk() {
        // Per list: (copy, from, to) refreshes, or (copy, 0, 0) a write.
        let lists: Vec<Vec<(usize, usize, usize)>> = vec![
            vec![(1, 0, 10), (2, 5, 6), (1, 20, 30), (1, 0, 0), (1, 40, 50), (3, 0, 0)],
            vec![(2, 0, 4), (1, 60, 70), (3, 7, 9), (2, 0, 0), (2, 8, 12)],
            vec![(1, 100, 110), (4, 1, 2), (1, 0, 0), (1, 200, 210)],
            vec![(3, 50, 60), (5, 0, 0), (5, 3, 4)],
        ];
        // The fold of a list of touches, as `fold` makes it of steps.
        let fold_of = |touches: &[(usize, usize, usize)]| {
            let mut copies: Vec<(usize, usize, usize, bool)> = Vec::new();
            for &(copy, from, to) in touches {
                let i = copies.iter().position(|c| c.0 == copy).unwrap_or_else(|| {
                    copies.push((copy, usize::MAX, 0, false));
                    copies.len() - 1
                });
                let c = &mut copies[i];
                if to == 0 {
                    c.3 = true;
                } else if !c.3 {
                    (c.1, c.2) = (c.1.min(from), c.2.max(to));
                }
            }
            super::ListFold { whole: Vec::new(), copies, textures: Vec::new() }
        };
        let folds: Vec<super::ListFold> = lists.iter().map(|l| fold_of(l)).collect();
        for parts in [vec![], vec![1], vec![2], vec![1, 3], vec![0, 1, 2, 3]] {
            let mut touches = Vec::new();
            for (n, list) in lists.iter().enumerate() {
                if parts.contains(&n) {
                    touches.push(Touch::Part);
                }
                for &(copy, from, to) in list {
                    touches.push(if to == 0 { Touch::Write(copy) } else { Touch::Refresh(copy, from, to) });
                }
            }
            assert_eq!(super::join_front(&folds, &parts), front_spans(touches.into_iter()), "parts {parts:?}");
        }
    }

    /// Jobs handed to the threads beside run once each, and are waited for
    /// when waited or dropped.
    #[test]
    fn spawned_jobs_are_waited_for() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let ran = Arc::new(AtomicUsize::new(0));
        let jobs = |n: usize| -> Vec<Box<dyn FnOnce() + Send>> {
            (0..n)
                .map(|_| {
                    let ran = ran.clone();
                    Box::new(move || {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                        ran.fetch_add(1, Ordering::Relaxed);
                    }) as Box<dyn FnOnce() + Send>
                })
                .collect()
        };
        drop(crate::shadow::wide_spawn(jobs(50)));
        assert_eq!(ran.load(Ordering::Relaxed), 50);
        crate::shadow::wide_spawn(jobs(7)).wait();
        assert_eq!(ran.load(Ordering::Relaxed), 57);
        crate::shadow::wide_spawn(Vec::new()).wait();
    }
}
