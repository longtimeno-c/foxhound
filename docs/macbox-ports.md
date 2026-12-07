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

- **What it keeps.** A wall `(a, b)` is a pair of pages, `a - 1` and `b`, that the kernel refuses together. A wall
  is learned when each of a refused run's two halves lies on one side: answered in one call, or a piece alone
  (which `ask_rest` or `writes` asks by itself). That costs no extra call, because the halving makes those calls
  already.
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
  - `walls_are_learned_on_the_game_path_where_runs_halve_down_to_pieces_alone` takes the game's path
    (`ask_first` on its thread, `ask_once`, `ask_ahead`, `ask_rest`) with four reservations of one range each, as
    the game's host copies are. It checks that walls are learned from the first asking, that every wall is known
    after a few, and that each asking finds every page written.
  - `refused_askings_cost` (ignored) is a timing test.

### Why the first game run learned no walls (fixed)

In the first run with the switch (log `foxhound-20261207-223314`, 4.8 minutes in the world, with
`VICTORY_ASK_FIRST=1`), every asking line said about 615 kernel calls a frame, 338 of them refused, and
"0.00 walls learned, 0 known".

- **The cause.** A wall was learned only where both halves of a refused run were answered in a call. A piece alone
  is never asked by `ask_run` (it is left to `ask_rest` or `writes`), so it counted as not answered. In the game
  the ranges a submission refreshes are, it seems, nearly all host copies each in a reservation of its own (in
  4.8 minutes not one refused run had both halves answered). A run of n pieces then
  halves down to pieces alone: n - 1 refused calls and no half ever answered, so no wall, ever. The unit test had
  two pieces in each reservation, so its halves were answered. It also called `ask_run_with` directly, because
  `ask_walls()` was always off in tests, so the game's path (`ask_first`, `ask_once`, `ask_ahead`) was never
  tested with the switch on. The asking thread and the counters were not the cause: `ask_run` is the one place
  every path halves, and its counters are global.
- **The fix.** A piece alone counts as lying on one side. A refused run whose halves are each a piece alone, or
  answered, teaches the wall between them. Cut there, a run is asked exactly as the halving asked it: the piece
  alone still goes to `ask_rest` or `writes`, so what is asked and found is unchanged. A run of n pieces in n
  reservations learns about half its walls a frame (those found at the bottom of the halving), and is cut down to
  its pieces after a few frames, when nothing more is refused. In tests `ask_walls()` now reads a switch the test
  sets.
- **Expect** "walls learned" above 0 in the first seconds, "known" to grow to some hundreds, and "refused" to fall
  toward the calls that no wall can save (ranges that are not write-watched, asked alone by `ask_rest` or
  `writes`).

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

## List translation and draw setup (2026-12-07, branch `macbox-thin`)

### Why

The city frame is CPU-bound by draws (docs/city-drops.md, docs/cpu3.md). In the newest play,
`foxhound-20261203-124258.log`, the in-world seconds have 6,800-9,000 draws and 44,000-75,000 list calls a frame, at
13-17 fps. List translation (`VICTORY_THIN`, 8 threads) takes 290-470 ms of CPU a frame, 5.4-8.1 us a call, which is
4-6 of the 5700X3D's 8 cores. The submitting thread works 57 ms of a 72 ms frame beside it. The translation is
mostly the draws' setup (`crate::draw::State::bind`): tables, root views, vertex buffers and the texture pass. No
line splits that time yet.

### Triage

macbox-gdk has no `THIN`: its lists are translated at the call. So the candidates are its changes to draw setup and
list recording, checked against our tree:

| Candidate (macbox-gdk) | What it cuts | In our tree | Verdict |
|---|---|---|---|
| `MACBOX_TABLE_MEMO` (`draw/table_memo.rs`, after upstream's macOS port 31485db9) | each draw prepared every entry of the tables it reads where the title has them, though a list's draws bind the same tables again and again | not there. Tables made afresh have `VICTORY_READY_ONCE` and the listed views, but the direct entries (`State::table_entry`) are prepared at every draw: mirror, buffer copy found and refresh asked, or texture host copy found under its lock, upload asked, state checked, slot noted for the texture pass | **ported** (`VICTORY_TABLE_MEMO`, below). The one cut in the draw path that we lack |
| `AddressHasher` for `Batch`'s maps (`host.rs`, "4.4 ms a frame in `hash_one`") | SipHash on the submitting thread's per-copy maps | done already: `crate::host::AddressHash` on `Batch`, `ByCopy`, the fresh tables and the root slots; `RecordHash` for table contents | nothing to port |
| `MACBOX_WIDENED_IN_PLACE` (50-90 ms a frame of heap churn at barriers) | the widened RGB32 views' history copied at every barrier | our tree has no widened-views path (`grep widened`: only comments) | not applicable |
| `MACBOX_BATCH_CLAMPS`, `MACBOX_DISPATCH_CLAMPS`, `MACBOX_DISPATCH_BATCH` | a clamp dispatch per indirect draw | ours batches them already (`VICTORY_INDIRECT_BATCH=1` by default; the merge line: 8-12 executions a frame clamped by a pass of their own) | nothing to port |
| Redundant state elision (pipeline, root signature, heaps) | setting what is set | ours checks pipeline, root signature, heaps and depth state, and counts rebinds (`State::rebinds`) | nothing to port |
| Per-draw allocation | `Vec`s in `tables` | ours uses `Few` arrays, a thread-local table batch and a 64-dword stack array for user data | nothing to port |
| `MACBOX_VIEW_INLINE`, `MACBOX_PLACED_AT_ONCE`, `MACBOX_HEAP_SYNC_FAST`, `MACBOX_CENSUS_*` | the view table and heap sync | another agent's area (`descriptor/`, census) | left to it |
| `MACBOX_COPY_ORDER`, `MACBOX_SNAPSHOT_SPANS`, `MACBOX_COPY_BACK_SPANS`, `MACBOX_FLUSH_OVERLAPPING`, `MACBOX_SYNC_EPOCH` | the submitting thread's refreshes and copy-back | another agent's area | left to it |
| `MACBOX_HALVES_*`, `MACBOX_FAST_MATH`, `MACBOX_FREE_LOCKS`, Metal relay | Metal and Apple GPUs | not applicable on D3D12 | not applicable |

So one port. What it saves can't be ranked against a number yet: nothing times the direct entries. Its line does,
in both its modes.

### What was built

**`VICTORY_TABLE_MEMO=1`** (off by default; `crates/victory-gpu/src/draw/table_memo.rs`). Each list remembers the
direct table entries it prepared. A later draw of the same list skips an entry while all of these hold:

- the slot's 32-byte record is the same;
- the host slot is still made from that record and stays so. This is `HostHeap::quick_made_from`, the lock-free
  check `mirror` makes first. A slot that waits for its texture, or shows another one, fails it;
- the list's epoch is the same. `HostList::epoch` moves on with every texture state change, twin, title copy, step
  and reset in the list, as `VICTORY_READY_ONCE` already relies on;
- it is the same frame, because the texture pass hears of each slot read once a frame;
- the draw tests the same depth target. When the entry's view is that target, the skip sets the "read" flag as the
  preparation would.

Only shader resource views and samplers are remembered, as `VICTORY_READY_ONCE` and the listed views remember only
shader resource views. Three kinds of entry are never remembered:

- unordered access views, because each draw declares its writes;
- textures held in another texture's memory, because they are copied each time (`readable_kept`);
- entries whose upload was put off for want of staging memory (`take_staging_deferred`).

Changes from macbox-gdk:

- our epochs stand in for its `deferred_epoch` and `shadow::generation`;
- the quick slot check stands in for its `texture_slot_made_from`, which takes the slot's lock;
- it is keyed by slot address alone (the kind is compared);
- frame and tested-depth checks were added;
- it is restricted to the kinds above.

**`VICTORY_TABLE_MEMO=verify`** (or `2`) prepares every entry as before. It counts the entries it would have
skipped whose preparation then changed the list's epoch or the tested-depth read. Both counts must be 0. It is also
the measured side without the effect, because it gives the same timing.

Other changes, all small:

- `State::table_entry` now takes `&mut self`.
- `readable` became `readable_kept`, which returns whether the work may be remembered. `readable` wraps it and
  behaves as before.
- One accessor in `descriptor/host.rs` (`quick_made_from`, read only).
- One line call in `host.rs` beside the indirect-merge line.

### The line (with the switch set, every frame-rate line)

"table entries read where the title has them, per frame (VICTORY_TABLE_MEMO=1|verify)". It has these parts:

- entries looked up, and how many stood as prepared (skipped, or "prepared anyway");
- why the rest were prepared: first in the list, slot rewritten, list changed, another frame, another tested depth,
  host slot not made from it;
- how many were not remembered after, and the unordered-access entries (never remembered);
- **the ms the entries took on all threads**, in how many stages' tables, and us an entry;
- the two verify counts.

`scripts/ab-summary.py` has rows for:

- list translation's CPU ms a frame (the THIN line, every build with `VICTORY_THIN=1`);
- entries looked up and skipped;
- the entries' ms.

### Expected gain

Unmeasured. With `verify`, the line gives the ceiling: its "the entries took X ms" is what the direct entries cost.
The skipped share of that is what `1` can save, less the lookup (a 32-byte read, one atomic load and a map lookup per
entry).

A guess for the city: 6-10 direct entries a draw at 9,000 draws is 55,000-90,000 entries a frame. At 0.5-2 us each,
mostly the texture host-copy locks shared by 8 threads, that is 30-180 ms of the 290-470 ms THIN CPU. At hit rates
of 60-90 %, `1` would save 20-150 ms of CPU a frame across the translating threads. The frame gains when those threads
finish lists sooner, so the submitting thread waits less for them, and when cores are freed for the submitting thread
and the title's own threads. If "the entries took" is only a few ms, the switch can't help. The THIN time is then
elsewhere in the draw (root views, vertex buffers, the texture pass), and the next counter belongs there.

### How to test

In the city drive of docs/city-drops.md, same save, A-B-B-A:

`.\scripts\ab-test.ps1 -Exe <game> -Variants table-memo-verify,table-memo`

1. Read the `table-memo-verify` runs first:
   - "the entries took ... ms on all threads" against the THIN line's "in ... ms (all threads)";
   - the share "stood as prepared";
   - the verify counts, which must be 0. If they are not, the memo misses a dependency: leave it off.
2. Then compare across the variants:
   - "list translation (THIN), CPU ms/frame" and "table entries, ms/frame";
   - the submitting thread's ms, fps and frame times.

   Under 5 % is noise.
3. Look at the picture: textures that stay stale or gray after streaming, and shadows or depth-tested decals that
   change. A skipped entry that should have been prepared shows as an old texture until the list changes.

## DirectStorage and file reading (2026-12-07, branch `macbox-io`)

The question: does macbox-gdk's streaming code have something that cuts the load-in stalls on this PC's game
drive (E:, a SATA SSD without memory of its own, docs/texture-popin.md "The session of 21:27")? Its author shows
the title running from a hard disk over SMB.

### What the drive does now (log `foxhound-20261203-124258.log`, `VICTORY_DSTORAGE_WIDEN_KB=32`)

The busiest 10 s of the world load had 43,757 requests, one file read each:

| | reads | MB | ms each |
|---|---|---|---|
| under 28 KiB | 38,478 (88 %) | 230.9 | 2.4 |
| 28-128 KiB | 3,669 | 212.2 | 5.0 |
| larger | 1,610 | 639.1 | 10.8 |

12.7 of the 16 workers were inside reads, 0.8 more were unpacking (BCPack 0.67), 1,167 reads were waiting, and a
request waited 327 ms on average for a worker (1.7 s at most). With the widened reads the drive gave about 4,400
reads a second, above the 3,500 measured for 32 KiB reads on their own. So the drive is still the limit, and the
workers' own processor time is about a sixteenth of theirs. Through the rest of the session the lines show
9,000-26,000 requests per 10 s with 1-8 workers reading and `queued_ms` mostly 6-80.

### Triage, by stall time saved on this drive

| # | macbox-gdk | Ours already | Expected here | Verdict |
|---|---|---|---|---|
| 1 | `MACBOX_READ_STATS`: reads and bytes by file, DirectStorage and `ReadFile` (`read_stats.rs`) | the 10 s line has reads by size, not by file; `VICTORY_DSTORAGE_LOG` logs every request, too heavy to leave on | none by itself. It names the files the drive's time goes to and their sizes, so the hot ones can go to a faster drive with a file link. That is the one change known to remove this stall ("no switch makes this drive a fast one") | **ported**, `VICTORY_READ_STATS=1` |
| 2 | `MACBOX_DSTORAGE_WORKERS` (6 by default there, for the share's latency) | `VICTORY_DSTORAGE_WORKERS` (all processors) | fewer workers can only lower the reads in flight. More might raise the drive's rate: a SATA drive queues 32, we send at most 16. Not measured past 16 readers | preset `ds-workers-32`, no code |
| 3 | `Scratch`: request buffers (sources, zlib output, scattered pages) kept in a 128 MiB pool | a fresh zeroed `Vec` for each | worker processor time only: the page faults of fresh multi-MB buffers. The workers spend about 1/16 of their time outside reads in loads, so the stall gains little; it frees processor time beside the frame | **ported**, `VICTORY_DSTORAGE_SCRATCH_MB=128` |
| 4 | thread-local `zlib-rs` decoder per worker (f12ab26) | already: `inflate`'s thread-local `zlib_rs::Inflate` | 0 | nothing to port |
| 5 | `MACBOX_DSTORAGE_OPTIONS` (queues that disable auto-submit wait for Submit) | our queues never submit themselves unless `VICTORY_DSTORAGE_HALF=1` | 0 | not applicable |
| 6 | `MACBOX_DSTORAGE_ORDER=1` (held page reads keep their enqueue numbers) | nothing is held (see 5); `VICTORY_DSTORAGE_ORDER=oldest` orders batches | 0 | not applicable |
| 7 | 60c3ac4, 7a267fd (write watch, texture uploads, descriptor sync, coalesced physical spans) | GPU side | | outside this work (victory-gpu, owned by others) |

macbox-gdk has no read coalescing, block cache or prefetch of its own; ours has more there already
(`VICTORY_DSTORAGE_WIDEN_KB`, `_JOIN_KB`, `_SAME`, `_IO`, `VICTORY_FILE_BUFFERED`). Its README's advice for its own
case is a local SSD rather than a share, because "streaming titles rely heavily on random DirectStorage IOPS".

### `VICTORY_READ_STATS=1` (crates/victory-hle/src/modules/read_stats.rs)

After macbox-gdk's `crates/gdk-hle/src/modules/read_stats.rs`. Every DirectStorage file read (also the groups of
`VICTORY_DSTORAGE_JOIN_KB`) and every title `ReadFile` is counted by the host's path of its handle, so both kinds of
read of one file come together and the drive letter shows. Every 30 s, when there were reads since the last
summary:

```
read stats: the title's file reads since the start, by time spent reading: <files>, <reads> (<small> under 28 KiB), <MB>, <ms> in all
read stats: <path>: <reads> (<small> under 28 KiB), <MB>, <ms> in all, <ms> each, <%> of the time; the file <MB>
```

up to 20 files, the most time first. Differences from macbox-gdk: the time is counted (a slow drive limits reads,
not bytes), small reads apart, the file's size is given, and DirectStorage's files are named by the host path, not
the title's (`G:\...`). A `ReadFile` handle is named once; a handle the host gives out again for another file keeps
the first name (rare: the title keeps its package files open). An overlapped `ReadFile` counts only its call's time.

What to do with it: if a few files hold most of the time and fit on a faster drive, move them and leave a file link
in the game folder (CLAUDE.md "Disk layout": `mklink` with the game closed). C: has about 20 GB free.

### `VICTORY_DSTORAGE_SCRATCH_MB=<n>` (crates/victory-hle/src/modules/dstorage/scratch.rs)

After macbox-gdk's `Scratch` in `crates/gdk-hle/src/modules/dstorage.rs`. 16 to 1024 are taken, 128 is meant. A
request's buffers of 64 KiB and up (the compressed source read from the file, zlib's output on its way to BCPack, the
bytes for physical pages that are not one view) come from a pool of at most 64 buffers and `n` MiB, the smallest
large enough first, and go back to it. Differences from macbox-gdk: it is a switch; buffers for scattered pages are
still zeroed (memset on memory already there), since their bytes reach the title even where a decoder wrote less;
buffers under 64 KiB are left to the allocator.

With it on, every 10 s beside the dstorage line:

```
dstorage: request buffers of 64 KiB and up since the last line (VICTORY_DSTORAGE_SCRATCH_MB) reused=… new=… new_mb=… kept_mb=…
```

Expected: `new` falls to near 0 after the first load, and `busy_workers` minus `reading_workers` falls by a few
hundredths of a worker. If it does not, the allocator was already reusing the memory and the switch can go.

### To test

1. `read-stats` once, on the usual load (the first 90 s of the world). Read the "read stats:" lines at the end of
   the load.
2. `base` against `ds-workers-32`, A-B-B-A, same save: `queued_ms`, `reading_workers`, `file_reads` of the 10 s
   dstorage lines in the load.
3. `base` against `ds-scratch`: the request-buffers line, `busy_workers` minus `reading_workers`.

None of them was run with the game yet. The checks (clippy both ways, `cargo test --workspace`, `cargo xtask
policy`) passed, with unit tests for the read-stats table, path naming, and the buffer pool.
