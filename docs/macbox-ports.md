# Ports from macbox-gdk (2026-12-07)

macbox-gdk (GPL-3.0-or-later, as is this tree) is a sibling fork of the same lineage, at 6dc67af. Its descriptor
code descends from a later upstream: it has a bindless census, a widened-write history and a Metal back end that
this tree lacks. Its code was read only, never built or run. Each section below is one agent's share of the
candidates.

## The submitting thread: refresh flush, write watch, guards, heap sync, view table, census

### What our tree already spends

From the newest play, `foxhound-20261203-124258.log`, in the world: about 10,000 draws a frame, 15-16 fps. Per frame:

- **Refreshes: 17.6-17.9 ms** of the submitting thread, in 45 flushes of 13,000 pieces. 11,800 of the pieces are
  known to copy nothing, and 12,400 run on several threads.
- **Asking the write watch: 11.8-12.4 ms.** Of it:
  - 4.5-6.0 ms waiting for the asking begun beside the first steps;
  - 2.7-4.4 ms guarding the view memory the lists refresh (`guard_ahead`).

  On all threads the kernel took 606-657 calls in 6.3-7.0 ms, and **338-370 of those calls were refused**, then
  asked again by halves.
- **Heap sync: 17-19 ms on the helpers**, but the submitting thread waited only 0.2-1.4 ms of it. Of the
  7,000-9,700 slots mirrored, about 3,000 were made null because their record is no longer a view.

### Triage, ranked by submitting-thread ms saved here

| macbox candidate | Same structure here? | Expected here | Verdict |
|---|---|---|---|
| `MACBOX_WATCH_RUNS` / the `region` memo in `watch.rs` (where write-watched memory begins and ends, so each run is asked once) | Yes. `ask_run` asks a run whole, and when the kernel refuses it, asks again by halves. More than half the calls are refused | 0.3-1 ms (below) | **Ported, adapted: `VICTORY_ASK_WALLS`** |
| `MACBOX_PREP_FLUSH` (guards of a flush in one hold of the lock, then copies with no lock, the submitting thread taking turns) | Already here. `guard_ahead` (`VICTORY_GUARD_BATCH`, on; after upstream #3585) guards all of a submission's view ranges in one go and publishes them, so the refreshes then read the journal with no lock. `shadow::wide_chunks`/`wide_each` already run the copies on the kept threads and the submitting thread together | about 0 | Skipped |
| `MACBOX_PREP_NULLS` (a slot whose record is no longer a view keeps its old view) | Yes (`descriptor.rs` `sync_heaps`; slots that show nothing are already skipped) | About 2 ms of helper time for 3,000 null views a frame; 0.1-0.3 ms of the submitting thread's wait | Skipped. Little gain on the thread that limits us, and the kept view must be guarded against its resource going away |
| `MACBOX_PREP_GATHER` (the upload list's walk over the bindless census, reused) | No: no bindless census here | - | Skipped |
| `take_many` with streaks over a window of frames, `hot_pages.rs`, `MACBOX_HOT_OPEN` | The idea is here already. `VICTORY_GUARD_HOT` (the launcher sets 50) leaves blocks that are written again and again unguarded, by time where macbox counts takes. macbox's per-copy changed sets are built for Wine, which has no usable `GetWriteWatch`; our pools use the kernel's write watch | about 0 | Skipped |
| `descriptor/inline.rs` `MACBOX_VIEW_INLINE` | Already here: `descriptor.rs` keeps `CONSTANT`/`PLACED` records whole, with no entry in the table | 0 | Skipped |
| `census_fast.rs`, `MACBOX_QUICK_SYNC` (`census_maps.rs`) | No census here | - | Skipped |
| `descriptor/host/sync_fast.rs` `MACBOX_HEAP_SYNC_FAST` (a staging heap plus `CopyDescriptorsSimple`) | The heap sync is here, without the census or the `WRAPS` it builds on. Its gain was measured on D3DMetal, where view creation is 10-40 times slower than a copy. On native D3D12 the gap is far smaller | under 1 ms of the submitting thread (it waits 0.2-1.4 ms for the whole sync) | Skipped. Worth a look later for helper time |

### What was built: `VICTORY_ASK_WALLS=1` (off by default, preset `ask-walls`)

The code is in `crates/victory-gpu/src/watch.rs`: `ask_run_with`, `WallSet`, `forget_walls`.

- **What it keeps.** A wall `(a, b)` is a pair of pages, `a - 1` and `b`, that the kernel answers for one at a
  time but refuses together. A wall is learned when a refused run's two halves are each answered. That costs no
  extra call, because the halving makes those calls already.
- **How it is used.** Before a run is asked, it is cut at the first known wall that has pages of the run on both
  sides. Each side is then asked as a run of its own, which is where the halving would have ended, minus the
  refused calls on the way.
- **What stays as before.** What is asked and what is found are unchanged.
  - A run that is still refused is asked by halves.
  - A piece left alone goes to `writes`.
  - When the title frees memory (`title_memory_freed`), the walls with a page there are forgotten. New memory moves
    no wall.
  - A wrong wall can only cost extra calls.
- **Counter.** The existing "the write watch's asking per frame" line gets
  `; VICTORY_ASK_WALLS=1: N runs cut at a known wall before asking, L walls learned, F forgotten, K known`.
  The refused count on the same line shows the effect.
- **Tests.**
  - `walls_cut_runs_where_they_stand_and_are_forgotten_where_memory_goes` covers the rules.
  - `runs_cut_at_walls_find_what_the_halving_finds` uses two real write-watched reservations. It checks that the
    halving and the cut find the same pages, that the wall is learned on the first asking and used on the
    second, and how a wrong wall behaves.
  - `refused_askings_cost` (ignored) is a timing test.

### The gain to expect

On the 5700X3D with an idle PC (`refused_askings_cost`), a refused call costs **1.6 us**, and an answered 4 MiB
call with a few pages written costs **5.6 us**. At 340-370 refused calls a frame, that is about 0.6 ms of the
kernel's time with the PC idle. Under the game's load it is 1-1.5 ms: there, calls average about 10 us
(6.5 ms in 620 calls), against about 4 us for the bench's mix of calls.

The submitting thread waits for most of that time, because the asking begun beside the first steps is what it
waits 4.5-6 ms for. Expect **0.3-1 ms a frame in the city**, and less in ordinary scenes. This is a small cut. It
is cheap and can't change what is copied.

### How to test

Run `.\scripts\ab-test.ps1 -Exe <game> -Variants base,ask-walls` in A-B-B-A order in the city, and compare the
asking line:

- "refused" should fall toward 0 after the first seconds;
- "runs cut at a known wall" should rise;
- "the kernel ... ms" and "waiting for the asking begun beside the first steps" should fall.

Then compare the preparing line's "asking the write watch" and the frame times. Under 5 % is noise. If "forgotten"
stays high, the title frees memory often, and the walls are learned again each time.
