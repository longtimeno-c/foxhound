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

## Refreshes known to copy nothing (2026-12-07)

The question: the preparing line says that of some 12,600 pieces a frame in the city, about 11,800 are known to copy
nothing, and the refreshes take 17.6-21.8 ms of the submitting thread. Is the time in those pieces?

### Where the time goes

From the code (`host.rs` `Batch::refresh_found` / `flush_all`, `shadow.rs` `Shadow::nothing_new_in`, `watch.rs`
`nothing_new_min` / `nothing_new_in`) and the logs `foxhound-20261203-124258.log` (city, 12:49:33-39) and
`foxhound-20261207-222013.log` (build a59354b, 22:25-22:26):

- **Where the pieces go.** 11,964 of the 12,590 pieces a frame (124258) are in flushes of more than 256: a
  submission's refreshes in front of its steps (`VICTORY_JOIN_PARTS=8` turns on `refresh_front`), about 18 a frame,
  some 700 pieces each. Those are looked at on the kept threads, not by the submitting thread, in slices of 128
  (`VICTORY_REFRESH_MIN=1`, 32 without). Each slice takes the journal's read lock once. The other 25-27 flushes are
  small; they are looked at on the submitting thread (about 600 pieces a frame).
- **What a piece known to copy nothing costs.** For each such piece: a look at the copy's pending ranges, the
  published bits of its blocks, a lookup in the journal (a hash for up to 8 pages, a B-tree range above), and,
  without `min_taken`, the copy's `copied` lock. Nothing is allocated, hashed or asked of the kernel. That is
  estimated at 0.1-0.3 us a piece, so 1-3.5 ms of all threads' time a frame, a fraction of a millisecond on the
  submitting thread. This is not measured; the new line below measures it ("ms looking at").
- **What the rest costs.** The 800-1,300 pieces that are refreshed take 42 ms of thread time a frame in the city
  (the card-buffers line: windows 25.0 ms in 338 calls, big buffers 10.3 in 36, small 6.9 in 934; 222013 the same:
  22-32 ms windows, 12 ms big, 5-6 ms small). With the textures due in the same flushes (the texture line: 17-22
  ms of all threads, part of it here), that is 45-60 ms of work for 7 threads (6 kept + the submitting one). Spread
  evenly it would take 7-9 ms; the submitting thread waits 17.6-21.8 ms.
- **So about 10 ms of the "refreshes" is threads waiting, not work.** The likely cause is how the work is cut. A
  submission's ~700 pieces make 5-6 slices for 7 threads. The 60-70 pieces of a submission that do copy something
  stay in the slice where they were found: one slice holding a big buffer (300 us) and a few windows (75 us each)
  sets the flush's length, while the other threads have nothing left. Three other parts can't be told apart in the
  logs: queue delay behind other work on the kept threads (plan-ahead folds), the threads' wake-up, and waits for
  the journal's lock.
- **The flushes.** 42-48 a frame in the city: about 18 front flushes and 25-30 small ones (`title_written`, the
  ends of submissions), plus about 300 single refreshes before shader writes (`flush_one`, 0.4-0.8 ms). Each wide
  flush wakes the kept threads, which spin while a submission is prepared, so a flush costs little by itself.
- **Nothing to decide once per frame.** A piece's "nothing" depends on the submission's own asking, which is new in
  every submission, and on the copy's stamps. It can't be carried across submissions without a page-to-copy index
  in the journal. What is per piece is already cheap.
- **A lead outside this question (222013):** in the menu-like seconds at 30 fps (9 flushes of 11,000 pieces, 10,800
  known to copy nothing, 5-6 ms of refreshes), the windows' "asking the watch and planning" stays at 14-15 ms a
  frame of thread time for only 100 window pieces: about 145 us a piece, against 43 us in the city. That cost
  doesn't follow the pieces. It is probably the hold of the asked range (`Asking::hold`) or the guards, and is worth
  a timeline.

### What was built

1. **A line, every build:** "refresh flushes on several threads per frame (VICTORY_REFRESH_SIEVE=...)"
   (`host/sieve.rs`, after the preparing line). Per frame it gives:
   - the wide flushes and the submitting thread's ms in them;
   - **the ms after the last piece was handed out** (the tail: the wait for pieces still being done);
   - all threads' busy ms, split into looking at pieces (with how many and how many were known to copy nothing,
     and the ms waiting for the journal's lock), refreshing copies, and bringing textures up to date;
   - how many kept threads joined a flush, and how late;
   - what the flushes would take spread evenly over the threads, or the longest single piece if that is more;
   - the pieces of the small flushes looked at on the submitting thread, and their ms.

   Its cost is one clock pair per slice of 128 and one per piece refreshed (about 1,300 a frame). If "after the
   last piece" is most of the flush and "spread evenly" far under it, the cut below helps. If "ms looking at" or
   "waiting for the journal's lock" is large, the pieces known to copy nothing are the cost after all.
2. **`VICTORY_REFRESH_SIEVE=1`** (off by default; preset `refresh-sieve`).
   - The slices are looked at as before, under the same takes of the journal.
   - The pieces found to need their refresh go into a list the threads share. Every thread, the submitting one
     too, takes them one at a time once the slices are looked at (textures first, as before).
   - What is copied doesn't change: the same question leaves the same pieces out, and the others are refreshed by
     the same `Shadow::update`, each once. Only the thread that does a piece, and when, changes.
   - Old order and new: a piece can be looked at after another copy of the same memory was refreshed, or before.
     Both orders already happened between slices on different threads.
   - **`=verify`** does the same and counts, per piece, that it was left out or refreshed exactly once. The line
     shows "pieces not done exactly once", which must be 0.
3. **Tests.**
   - `host::sieve::tests::every_kept_piece_is_done_once_in_every_mode`: random flushes, slices and textures, every
     mode. Each texture is done once, each piece is looked at once, each kept piece is refreshed once, and no piece
     left out is refreshed.
   - `host::refresh_tests::the_sieve_copies_what_the_slices_copied`: two sets of 320 card copies over their own
     title memory, written alike (write-watched and view memory), refreshed in flushes of more than 256, the old
     way and the new. Over 40 rounds both sets hold the same bytes, which are title memory's, and the same pages
     go up to their card sides. (In its first form both sets shared title memory. That failed in the old way
     alone: card copies of the same addresses share what went up.)
   - `host::sieve::tests::slow_copies_in_one_slice` (ignored; `cargo test --release -p victory-gpu --lib
     slow_copies -- --ignored --nocapture`): 700 pieces, 26 of 200 us, 12 of them in the first slice. The old way
     takes 2.82 ms, the new 0.81 ms (5700X3D, 7 threads).
4. `shadow::wide_chunks` is gone. Its one user is now `host::sieve::run`, which does the same in `Mode::Off`.

### Expected gain

Up to the line's "after the last piece was handed out", less "spread evenly". From the numbers above, about 10 ms
of the city's 17.6-21.8 ms is threads waiting. The part that comes from how the work is cut, which the switch
removes, is guessed at half or more: **2-6 ms of the submitting thread in the city, under 1 ms in ordinary scenes**
(fewer copies to spread). The switch can't remove a single long piece (the longest is in the line), queue delay
behind other work, or the time the windows really take. For those, see the lead above and docs/window-refresh.md.

### How to test

`.\scripts\ab-test.ps1 -Exe <game> -Variants base,refresh-sieve`, A-B-B-A, in the city drive of
docs/city-drops.md. Read in `base` first:

- the new line's "after the last piece was handed out" against "spread evenly";
- its "ms looking at" and "waiting for the journal's lock".

Then compare:

- the preparing line's "refreshes ... in N flushes";
- the new line's ms on the submitting thread;
- the frame times.

Under 5 % is noise. Run `VICTORY_REFRESH_SIEVE=verify` once and check that "pieces not done exactly once" is 0.
