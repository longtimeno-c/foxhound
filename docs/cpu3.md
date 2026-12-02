# The submitting thread's time per frame, ranked (2026-12-02)

The game is CPU-bound on one thread of ours: the one that prepares and submits the title's lists. This note
ranks what that thread spends per frame, in ordinary and in city scenes, says which switches already in the
tree address each part, and adds a counter and one switch for the biggest part nothing addressed.

## The data

The "preparing per frame, the submitting thread" line (host.rs `submit_split_line`, every build, each second),
joined to the nearest 5-second "N fps ... draws/frame" line, seconds under 5 ms left out (menus, loads):

- **Ordinary:** `foxhound-20261202-062316.log` (newest build, `VICTORY_PLAN_AHEAD`,
  `VICTORY_TITLE_SUBMIT_MERGE` and the RAM cuts on). 95 seconds under 4,000 draws, 1,600 on average, 28 fps.
  `061342` is the same build; its seconds under 4,000 draws include the world's load, so they are not used.
- **City:** `foxhound-20261202-020137.log` (older build, the session of docs/city-drops.md). 125 seconds at
  8,000 draws or more, 10,000 on average, 13 fps.

The parser was a throwaway; every number can be redone with grep over those two lines.

## The ranking

ms per frame of the submitting thread. "Rest of the steps" is the lists' steps less refreshes and copies:
the steps' own bookkeeping and the preludes.

| Part | Ordinary | City | Already addressed by (all off unless noted) |
|---|---|---|---|
| **Refreshes** of host copies | **9.4** (36 flushes, 6,250 refreshes, 5,520 known to copy nothing) | **19.9** (42 flushes, 10,830, 9,650 known to copy nothing) | `VICTORY_FOUND_WIDE`, `VICTORY_WIDE_LATCH`, `VICTORY_COPY_OUTSIDE_LOCK` (helper overheads, under 1 ms each), `VICTORY_PLAN_AHEAD` (the walk, 1-3 ms). The copies themselves: nothing (below) |
| **Asking the write watch** | **5.6** (1.2 finding what to ask) | **12.0** (1.8 finding) | `VICTORY_ASK_FIRST=1` (the launcher sets it; overlaps the asking with the planning, but only ~3 of the frame's submissions use it), `VICTORY_ASK_NEAR` (0.1-0.4 ms). The kernel's share: **`VICTORY_ASK_WIDE`, new** |
| Rest of the lists' steps | 3.8 | 5.4 | `VICTORY_PREP_SPLIT`, `VICTORY_PRELUDES_WIDE` (preludes, 2-3 ms) |
| Copies in the card's memory | 3.8 | 5.2 | `VICTORY_CARD_BUFFERS_MIN_KB` (the launcher sets 64), docs/card-buffers.md |
| Planning steps done on the card | 1.6 | 6.5 (11 in the densest seconds) | `VICTORY_CARD_REC` (#404, about -4.5 ms) |
| Copies and fills | 1.5 | 4.0 | `VICTORY_PLACED_READS`, `VICTORY_PLACED_TITLE` |
| Title bytes under flights' writes | 1.4 | 2.2 | nothing |
| Heaps' records and the sweep (+ the wait at the end) | 0.7 | 2.6 | `VICTORY_HEAP_SYNC_FIRST=1` (set), `VICTORY_SWEEP_AHEAD` |
| Waiting for flights | 0.7 | 1.9 | (the card; small) |
| Waiting for the submission lock | 0.2 | 1.2 | `VICTORY_TITLE_SUBMIT_MERGE` (fewer submissions) |
| **All** | **28.8** | **61.0** | |

Between 4,000 and 8,000 draws the thread spends 42-46 ms, the same parts in between.

### What the refreshes are

The refreshes are 33 % of the thread in both kinds of scene, and nearly nine in ten are known to copy nothing.
The time goes to the other one in ten, copied on the helpers while the submitting thread waits. The card-buffers
line (`card_small.rs`, "refreshes per frame (thread time, bytes, calls)") splits them by kind of copy; the
averages over the in-world seconds of each log are:

| Kind of copy | Ordinary: thread ms, MB, calls | City: thread ms, MB, calls | MB per thread ms |
|---|---|---|---|
| Windows and mapped windows (`Kind::Other`) | 6.9, 9.2, 134 | **19.7**, 19.4, 236 | **1.0-1.3** |
| Big title buffers with a card side | 3.9, 28.3, 26 | 6.4, 37.0, 30 | 5.8-7.3 |
| Small title buffers with a card side | 3.8, 5.2, 588 | 4.3, 5.9, 703 | 1.4 (calls, not bytes) |

**The windows** (title memory outside buffers, refreshed by 4 MiB window: `shadow.rs`, `window: true`) take 2 of
every 3 ms of refresh thread time and copy at a sixth of the speed of the big buffers. Nothing in the tree
addresses them. They are the next thing to look at, and are not built here: the log doesn't say why they are slow.
A refresh with a card side reads each 64 KiB page into a buffer, compares it word by word with the CPU side, and
copies the changed words (`Shadow::take`). It may also be a window that isn't write-watched and is taken whole at
each refresh (`refresh_unwatched_diff`). Either needs a timeline (`VICTORY_TIMELINE`) or the diagnostics build's
copystat lines to tell. Until then, try `VICTORY_WINDOWS_BAR_MB` (windows in card memory the CPU fills, no
compare; off by default) and `VICTORY_WINDOW_KB` (the window's size; the RAM cuts set 1024) as A/B variants in the
city.

### What the asking is

`SPLIT[0]` holds, in order: finding the ranges (`Batch::copy_spans` or the plan's fold), the wait for the asking
begun beside the first steps (`VICTORY_ASK_FIRST`), the asking itself (`watch::ask_once` / `ask_more`: kernel
calls with reset, the journal noted), and guarding the view memory the lists refresh (`watch::guard_ahead`:
`VirtualProtect` per written block). None of these was timed apart in a release build.

Apart from the game (a throwaway Rust program, 5700X3D, eight write-watched regions of 128 MiB, 12 other busy
threads in the process), `GetWriteWatch` with reset took:

| Pages of 4 KiB written | 1 thread | 2 | 4 | 8 |
|---|---|---|---|---|
| 8,000 | 2.74 ms | 2.03 | 1.91 | 1.39 |
| 32,000 | 3.27 ms | 1.76 | 1.53 | 1.52 |

Without the busy threads, 8,000 pages took 1.3 ms on one thread. The kernel's walk and reset of a frame's
written pages is thus 1.5-3 ms, not the 5.6-12 ms the line shows. The rest is waiting, guarding or the journal,
in a split no line gave until now.

## What was built

1. **A counter, every build:** "the write watch's asking per frame", beside the preparing line (`watch.rs`
   `ask_split_line` and `kernel_asks`, timed in `host.rs` around the asking). It gives the submitting thread's wait for the asking begun beside
   the first steps, the asking itself, and the guarding of view memory, per frame. For the kernel on all threads
   it gives calls, calls refused (a run across reservations or into memory that isn't write-watched, asked again
   by halves), ms, and the 4 KiB pages found written. One `Instant::now()` pair per kernel call and three per
   submission.
2. **`VICTORY_ASK_WIDE=<threads>`** (off by default; 1-8; preset `ask-wide` = 4). One asking's runs (each run is
   pieces within 8 MiB, or 512 KiB with `VICTORY_ASK_NEAR`) go to the kernel on that many threads kept for it,
   plus the asking thread, one run per thread, where they went one after the other.
   - What is asked and found doesn't change. The pages of all runs are held as before (`Askings`), the answers
     go into the journal together as before, and the kept threads take no lock: they only call the kernel, into
     answer buffers of their own. So a kept thread can never wait for a page the asking thread holds.
   - A unit test checks that the runs asked side by side find what asking them one after the other finds.

## Expected gain

- `VICTORY_ASK_WIDE=4`: at most the kernel's share times 0.3-0.5 (the table above), so **0.5-1 ms in ordinary
  scenes and 1-2 ms in the city**. The new line says the share. If its "the kernel ... ms" is small against the
  thread's "asking itself", the switch can't help. Then the cost is in the journal or the `Askings` waits, or, if
  "guarding" is large, in `guard_ahead`'s `VirtualProtect` calls. That points the next switch at moving
  `guard_ahead` onto the asking helper (`VICTORY_ASK_FIRST`), not at more threads.
- The bigger lead is the windows' refreshes: about 13 ms of helper time in the city and 4-5 ms of the
  submitting thread's wait. See "What the refreshes are".

## How to test

`.\scripts\ab-test.ps1 -Exe <game> -Variants base,ask-wide`, A-B-B-A, once in an ordinary scene and once in the
city drive of docs/city-drops.md. Compare the preparing line's "asking the write watch" and the new line's
"the kernel ... ms". Under 5 % is noise. Read the new line in `base` before anything else: it decides which part
of the asking to work on next.
