# Frame drops in a dense city scene (2026-12-02)

One player, alone, in a busy part of the city saw severe drops. This note reads that session's log second by
second and ranks what cost the time. In short: **the processor work that grows with the scene's draws is the
sustained cost, pipelines made in play are the spikes, host RAM gives two rare whole-process stalls, and the
card's memory is not a cost in this log.** The VRAM fixes first thought of were not built, because the log
refutes the premise; what was built is a counter for the spikes and two A/B presets.

## The session

- Log `foxhound-20261202-020137.log` (ANSI codes stripped), in the world from 02:05:58 to 02:17:05.
- Series X 1440p, DLSS Balanced, Frame Generation on, RTX 4070 12 GB, Ryzen 7 5700X3D, 32 GB RAM. Launcher
  switches as in `launcher/Launcher.cs` (`VICTORY_THIN=1`, `VICTORY_CARD_STEPS=2`, `VICTORY_SUBMIT_SPLIT=1`,
  ...). `VICTORY_PIPELINE_WAIT_MS` was unset, so 500 ms a frame.
- The pipeline warm-up had been stopped at 35,000 of 83,559 pipelines (CLAUDE.md, "This PC").
- 113 in-world samples: median 19.6 fps, p10 11.3, min 3.8.

The lines used: `frame_times` (every second), the submitting thread's "preparing per frame", the relay line,
the "card's clock" line (how long the card had nothing of ours queued), `list::thin`, the 5-second "N fps"
line (draws a frame), the room and "card's memory by what holds it" lines, `host pipeline shaders=` (a host
pipeline made), "new memory waited for" (`MakeResident`), the `VICTORY_RAM_LINE` minute line, the residency
"host memory pressure" warnings, and Streamline's "Frame rate over 100.00ms". The scripts that cut the log
into seconds were throwaway; the numbers below can be redone with grep.

## The five worst seconds

Per frame unless marked. "Card busy" is 100 % less the card's clock's "nothing of ours queued". "Pipelines made"
counts `host pipeline shaders=` lines in that second and the one before. Card memory and RAM are the nearest
line (every 60 s); "room" is the nearest 15-second room line.

| | 02:15:19 | 02:10:56 | 02:12:53 | 02:12:00 | 02:11:55 |
|---|---|---|---|---|---|
| frames in the second, median / longest ms | 7, 44 / **1,385** | 6, 157 / 529 | 8, 164 / 278 (556 next s) | 8, 91 / 304 | 10, 101 / 197 |
| 5 s line: fps, ms a frame | 3.8, 261 | 5.7, 175 | 7.5, 134 | 7.7, 130 | 9.6, 105 |
| draws a frame (5 s line) | 2,926 | 4,734 | 10,224 | 12,564 | **13,542** |
| submitting thread, ms in its submissions | 83.7 | 64.9 | 62.9 | 74.1 | 72.3 |
| of it waiting for flights (the card) | 4.0 | 0.1 | 0.1 | 0.2 | 0.2 |
| list calls translated (`THIN`), CPU ms on all threads | 31,520 in **1,710** | 42,004 in 641 | 68,315 in 507 | 84,184 in 617 | 91,387 in 471 |
| card busy | 13 % | 24 % | 38 % | 37 % | 46 % |
| relay: copy-back thread idle for the card, ms | 34.2 | 55.4 | 38.2 | 37.6 | 39.7 |
| card memory in use / budget, MB | 10,188 / 10,470 | 9,675 / 10,382 | 10,039 / 10,394 | 10,039 / 10,394 | 10,039 / 10,394 |
| room line | no room | no room | no room | room | room |
| pipelines made (this s + the one before) | 1 | 0 | 3 | 4 | 11 |
| `MakeResident` ms a second (from the counter's steps) | 58 | 64 | 90 | 97 | 97 |
| RAM: private / in memory GB, PC commit / limit GB, RAM free | 29.9 / 18.5, 55.0 / 59.3, 4.4 GB | 28.8 / 20.2, 54.8 / 57.3, 0.8 GB | 31.0 / 20.8, 58.1 / 59.3, **0.3 GB** | 30.1 / 21.1, 56.0 / 57.3, 0.9 GB | as 02:12:00 |
| memory-pressure warning / log silence | warning at :13, **1.53 s with no line from any thread** before :19 | none | none | none | none |
| Streamline "Frame rate over 100 ms" lines | 0 (the stall) | 1 | 3 | 2 | 6 |

Two kinds of bad second show. 02:15:19 and 02:10:56 are **stalls** at a moderate draw count (3,000-4,700):
CPU per unit of work jumps (THIN 54 us a call at 02:15:19 against 5.4 normally). 02:11:55, 02:12:00 and 02:12:53
are **sustained** slow seconds at 10,000-13,500 draws, with the card idle half the time.

## Over the whole session (129 five-second windows in the world)

Correlation of fps with each figure, per window:

| Figure | r with fps |
|---|---|
| THIN CPU ms a frame | -0.87 |
| submitting thread's ms a frame | -0.85 |
| draws a frame | -0.74 |
| Streamline "over 100 ms" lines (a symptom: presents far apart) | -0.71 |
| pipelines made in the window | -0.53 |
| card busy % | 0.00 |
| `MakeResident` ms a second | -0.17 |
| "no room" lines | -0.08 |

Cost per unit, by RAM phase (windows with 1,000 draws or more):

| Phase | RAM free | fps | draws | submitting thread ms per 1,000 draws | THIN us a call |
|---|---|---|---|---|---|
| 06:40-13:31 | 0.3-1.1 GB | 19.8 | 5,868 | 9.2 | 5.4 |
| 13:31-15:13, pressure cleared | 3.4-4.7 GB | 18.5 | 6,267 | 8.7 | 5.5 |

The submitting thread's time by draws (averages of the per-second lines):

| Draws a frame | its ms | write-watch asks | refreshes | card-steps planning | card copies | copies and fills | heaps | flights |
|---|---|---|---|---|---|---|---|---|
| under 4,000 | 28.5 | 5.3 | 8.9 | 1.7 | 3.5 | 1.3 | 0.9 | 0.9 |
| 4,000-8,000 | 45.0 | 8.5 | 14.5 | 3.8 | 4.7 | 2.5 | 1.3 | 1.0 |
| 8,000 or more | 60.0 | 11.8 | 19.6 | 6.4 | 5.2 | 3.9 | 2.1 | 2.0 |

The lists' preludes were 2.1-3.1 ms of it and the sending thread worked 5-10 ms a frame, so moving preludes
(`VICTORY_PREP_SPLIT`) has about 3 ms to gain here.

## Findings, ranked

1. **Processor work that grows with the draws: the sustained cost. Confirmed.** In the dense seconds the
   title makes 10,000-13,500 draws and 65,000-97,000 list calls a frame. The submitting thread then works
   60-80 ms a frame (fps r = -0.85), and THIN translation takes 450-620 ms of CPU a frame on all threads,
   4.5-6 cores at 8-10 fps (r = -0.87). The card stands idle: busy 37-46 %, about 30 ms a frame of that idle
   while the submitting thread works and 27 ms while the title has not submitted. Frame time is CPU-bound on
   both sides of the line of submissions. The submitting thread's growth is in refreshes (8.9 to 19.6 ms) and
   write-watch asks (5.3 to 11.8 ms), then card-steps planning (1.7 to 6.4). Card busy time per 1,000 draws is
   6-7.5 ms, so a city frame needs 40-50 ms of the card too: CPU cuts beyond about 20 fps there would meet
   the card.
2. **Pipelines made in play: the spikes. Confirmed.** 665 host pipelines were made in the world, about one a
   second; from a draw's first bind to its pipeline made took a median 60 ms, p90 225 ms, 29 over 300 ms. Of the
   149 seconds with a frame of 150 ms or more, 72 % had a pipeline made in that second or the one before,
   against 26 % of the other seconds (300 ms or more: 68 % against 34 %). The title's recording threads wait
   for a pipeline being made up to `VICTORY_PIPELINE_WAIT_MS` a frame, 500 ms unset. This is the unfinished
   warm-up: the cache had 35,000 of 83,559 pipelines.
3. **Host RAM: two whole-process stalls, not the sustained fps. Partly confirmed.** RAM free was 0.3-1.1 GB from
   02:06:46 to 02:12:46. Private memory was 29-31 GB with only 17.6-21.1 GB of it in memory, so about 10 GB was
   paged out. The PC's commit reached 58.1 of 59.3 GB, and its limit grew from 57,270 to 59,334 MB between
   02:11:46 and 02:12:46, so the page file grew in play. Yet the cost per draw and per list call was the same
   with 0.3-1.1 GB free as with 3.4-4.7 GB free (above), so paging did not slow the steady frame. The log has
   two silences of over 1.15 s from every thread:
   - 1.88 s at 02:05:52, the world's load, where `MakeResident` took its longest, 1,590 ms;
   - 1.53 s before 02:15:19, 6 s after a "host memory pressure" warning (`under_commit_limit_mib=2852`), with
     no `MakeResident` over 0.64 ms on average then.

   `MakeResident` waits run steadily at 55-100 ms a second, about 0.6 ms each. They are no higher in spike
   seconds (62 against 57 ms a second) and are a guard against device losses (`VICTORY_WAIT_RESIDENT`, host.rs).
4. **The card's memory: refuted as a cost here.**
   - The memory in use never passed the budget: 9,675-10,331 MB in use against budgets of 10,089-10,470 MB.
     The OS demotes memory to the PC only past the budget. Frame Generation's buffers are already in "in use",
     inside the 1,243-1,604 MB the layer doesn't count, so the room line doesn't need a Frame Generation term.
   - The card's busy time per 1,000 draws was 6.2 ms in "no room" windows against 7.5 ms in "room" windows:
     no sign of the card paging or of textures read over the bus. Windows with no room had lower fps (14
     against 20) because they were the dense ones (7,487 draws against 5,398).
   - "Card has no room" (560 lines) is one warning plus 559 info lines, "a texture already on the card is
     brought up to date although the card has no room": textures still go up, as docs/vram-textures.md says.
   - The relay's 30-55 ms "waited for the card with nothing to land" is the copy-back thread idle on its own
     thread, which grows with the frame time. What waits for the card on the frame's path is the submitting
     thread's "waiting for flights": 0.1-4.0 ms a frame in the worst seconds, 2.0 on average at 8,000 draws.

## What was built

- **A counter, every build** (`pipeline/make.rs` `note_wait`). Every 5 s with a wait it logs "pipelines waited
  for by the title's threads in the last N s: W waits in F frames, X ms in all, the most in one frame Y ms
  (VICTORY_PIPELINE_WAIT_MS: B ms a frame); R ended without the pipeline, its draws dropped". Until now this
  time was counted only in the diagnostics build, so finding 2 rests on timing and needed this line to be
  measured directly.
- **Preset `pipe-wait-100`** (`VICTORY_PIPELINE_WAIT_MS=100`, an existing switch): spikes from pipelines made in
  play are capped near 100 ms a frame. A draw whose pipeline is not made by then is dropped until it is, so
  something can show a frame or a few late. CLAUDE.md already names 100 in place of upstream #397.
- **Preset `city-cpu`**: the existing off-by-default switches aimed at the submitting thread parts that grow with
  draws:
  - write-watch asks: `VICTORY_ASK_NEAR`;
  - refreshes: `VICTORY_FOUND_WIDE`, `VICTORY_WIDE_LATCH`, `VICTORY_COPY_OUTSIDE_LOCK`, `VICTORY_PLAN_AHEAD`;
  - card steps: `VICTORY_CARD_REC`.

  Each has its own preset for a split once the bundle shows a gain.

Not built, and why: a VRAM headroom margin for Frame Generation, earlier eviction of idle host textures, and
taking the copy-back thread's wait off the card. The card was under its budget, its time per draw wasn't worse
without room, and the copy-back thread's wait is idle time off the frame's path (finding 4). Nothing in this log
says any of them would gain a frame.

## What to test

1. **Finish the warm-up first** (launcher "Pipeline warm-up", or `victory warm`; about 30 minutes once). The
   spikes should mostly go, whatever else is tried. The new line's "ms in all" should fall toward 0.
2. In the same dense part of the city, same save, A-B-B-A:
   `.\scripts\ab-test.ps1 -Exe <game> -Variants base,pipe-wait-100` and `-Variants base,city-cpu`. Compare:
   - frames of 150 ms or more and the longest frames, plus the new line's "the most in one frame", for
     `pipe-wait-100`;
   - the submitting thread's ms against draws a frame, at 8,000 draws or more, for `city-cpu`. Gains under 5 %
     are noise.
3. Keep `VICTORY_RAM_LINE=1` in the runs and look for log silences over 1 s near "host memory pressure".

## Recommended settings for this PC

| Setting | Choice | Why |
|---|---|---|
| Pipeline warm-up | Full, once | finding 2: 665 pipelines made in play |
| Page file | fixed, minimum = maximum = 32 GB on D: | the commit limit grew in play (finding 3); a fixed size doesn't grow |
| DLSS | Balanced or Performance | the card is 37-57 % busy in the city; neither changes the CPU-bound frame. Performance leaves more VRAM spare |
| Frame Generation | On | the card has the time; Streamline resets its timer on presents over 100 ms, so it only helps once the rendered frame stays under that |
| Frame rate | 30 | as before |
| Process priority | High; close other programs | the city frame is CPU-bound on both sides: THIN alone takes 4.5-6 cores at 8-10 fps |
| `VICTORY_PIPELINE_WAIT_MS` | 100, once `pipe-wait-100` is confirmed | caps the spikes of pipelines still made in play |

## A frame of 5.2 seconds (2026-12-03, 11:28:47)

Frame 31695 of the run of 11:02 took 5,215 ms. No shader was translated and hardly a pipeline made in it. Some 70
pipelines were bound for the first time, most of them made minutes before, 15 to 380 ms apart, and the threads that
translate lists spent about 21 s in the ten frames around it. About 10 GB of the process's private memory was out of
RAM then, with the page file on a hard disk. Best guess: the pipelines' memory had been paged out, and each first use
read it back. Not excluded: work the driver leaves to a pipeline's first use, or a lock.

`VICTORY_FIRST_USE=1` (off by default; another number is the limit in ms) tells them apart. A frame of 100 ms or more
gets a line: how many pipelines were bound, set and drawn with for the first time, the time that took on all threads,
how much of it the thread had a core, and the process's hard faults in the frame (Windows' count, asked every 50 ms
on a thread of its own, so off by that much at the ends).

| The line shows | Then |
|---|---|
| long first uses, hardly any of it on a core, hundreds of hard faults or more | paging: RAM, or the page file on an SSD |
| long first uses, most of it on a core | the driver's work, or ours in binding (compare "setting them" and the first draws with the whole) |
| long first uses, little on a core, few hard faults | a lock, or no free core |
| short first uses | something else |

Not timed: indirect draws, and reads of pages that belong to no pipeline (they show in the hard faults only).
