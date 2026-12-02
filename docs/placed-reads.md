# Fills read where a copy at its place takes its bytes from (`VICTORY_PLACED_READS`)

`VICTORY_PLACED_READS=1` is still off by default. This note covers what it does,
what can make it read other bytes than the wait it replaces would have read,
which of those cases are guarded, and how to test it with the game. The guards
came from reading the code. They have not been run with the game. A second
review found more faults, most of which also exist with the switch off. They
are closed by `VICTORY_PLACED_SAFE=1`, also off by default (see "Faults left
after the first guards"). Test the two together, with the preset
`placed-reads-safe`.

## What it does

It needs `VICTORY_RELAY=2` and `VICTORY_CARD_STEPS=2` (the launcher sets both).

- **Copies at their place** (`crates/victory-gpu/src/host/place.rs`,
  `VICTORY_COPIES_IN_PLACE`, on). A title buffer copy is done on the card at
  its place in its list. It copies into the destination's host copy, out of
  one of two things:
  - the source's host copy at that place, where shaders write the source;
  - otherwise the list's upload memory ("scratch"), which takes the source
    from title memory at submission (`Placed::prepare`).

  At submission the CPU also puts the source into title memory at the
  destination, but only if no flight in the air may write the source or the
  destination (`free`, `crates/victory-gpu/src/host.rs:9126`). Otherwise that
  is left to the landing.
- **Card steps** (`crates/victory-gpu/src/host/card_steps.rs`). A
  submission's fills of constants that flights in the air keep it from doing
  on the CPU are done on the card instead. A list of ours runs in front of all
  the submission's lists, behind the flights on the queue.
- **The conflict.** A fill behind a copy at its place that reads that copy's
  destination would, done in front of all the lists, read the destination
  from before the copy. `plan` refuses such a submission (`BEHIND_PLACED`). It
  then waits about 30 ms for the flights to land and does everything on the
  CPU.
- **The redirect** (`read_behind_placed`, `card_steps.rs:145`). Such a fill,
  if it reads only bytes the copy wrote, is made to read the same bytes at the
  copy's source. For copies in a row it follows the bytes back through each
  one. The submission is then not refused, and nothing waits.

What the redirect must match is what the waiting path gives. There, once the
flights have landed, `prepare(free = true)` puts title memory's source at the
destination, and the fill reads it there. So the fill reads title memory's
source at submission, with every flight landed, after the CPU's steps ahead of
the copy.

## What can make the source differ

| # | Hazard | Status |
|---|---|---|
| 1 | **The destination is in write-combined memory whose shaders' writes stay on the card** (`VICTORY_WC_NO_BACK=1`, set by the launcher and the play script, for copies of 1 MB and more; `Shadow::keeps_writes`, `shadow.rs:3862`). The copy declares no write (`gpu_writes` returns early). Every redirected submission is one where flights may write the source or the destination, so `prepare(free = false)` never gives title memory the copied bytes, and nothing else does either. Later fills on the CPU read the destination's old bytes. A refresh of a page the title writes beside them (write-combined pages go up whole) puts the old bytes back over what the card copied. When the submission waited, title memory took them at once. | **New guard (keeps the speed):** `placed_kept` (`card_steps.rs:350`) finds such copies. Our list refreshes and declares their destination written (`Shadow::gpu_writes_back`, `shadow.rs:3879`) and names it a copy of this submission. The landing then compares and merges what the card copied into title memory, as for a shader's write, and until then no refresh writes over it. Card memory with no CPU's side (`VICTORY_WC_BAR`) cannot be compared, so the submission is refused (`PLACED_MAPPED`). |
| 2 | **A copy takes its source on the CPU (scratch) while flights may write that source** (`place::Waits::Yes`). When the submission is not waited for, the scratch takes title memory without the flights' writes. The card copies those older bytes, while the moved fill reads the source after the flights. The landing then puts the older bytes into title memory. | **New guard:** `source_taken_in_air` (`card_steps.rs:233`). The submission is refused and waits. |
| 3 | **Another host copy of the destination is refreshed behind the copy** (a buffer nested in the heap, a second view). It takes title memory, which does not hold the copy's bytes until the landing. | **New guard:** `refreshed_elsewhere_behind` (`card_steps.rs:244`). The submission is refused. |
| 4 | **The moved fill reads another host copy than the one the copy at its place copies from.** `holder` and `shadow::find` give the innermost buffer for the fill's few bytes. `shaders_own` gave the one for the copy's whole range. Shaders' writes through one are not told to the other. | **New guard:** in `take_steps` (`card_steps.rs:1238`). The submission is refused (`PLACED_OTHER_COPY`). |
| 5 | **A step on the CPU (texture, expanded vertices, buffer copy, unmoved fill, another copy at its place) reads the destination** while title memory does not hold it yet. | **Old guard** (the "cause found", runs d1 and rel2b): `placed_read_on_cpu` (`card_steps.rs:319`), refused (`PLACED_READER`). Now counted. |
| 6 | **The source or a deeper source in a row of copies is written between a copy and the fill** (by a buffer copy, or by another copy at its place). | Already covered by `plan`: a taken step behind a copy at its place that writes its source refuses the submission (`BEHIND_PLACED`). `read_behind_placed` now also checks the last source of a row against everything up to the fill (before, it checked up to the next copy). It also no longer turns a fill down for a write to a nearer copy's source, which the fill no longer reads. The randomized model test shows the ordering is right either way. |
| 7 | The fill reads more than the copy wrote, or only partly inside it. | Old guard: not moved. |
| 8 | Pages not mapped, or tiled-heap mappings changed (`VICTORY_SOFT_VIEWS`). | Unchanged: `mapped()` refuses unmapped pages. Aliases of the same pages at other addresses are not seen by any host copy, with or without the switch. |
| 9 | Shaders of the same submission write the source ahead of the copy. | Not a difference: the waiting path's CPU fill also reads the source from before them. |
| 10 | Barriers and queues. | Our list runs first in the same call, behind a UAV barrier for earlier lists. Flights on the queue are ahead of it. This is the same argument as for every card step. |

### Ranked hypotheses for the noise and the dark blocks

1. **#1, write-combined destination left out of title memory.** The title's
   ring of constants lies in its 174 MB heap, which `VICTORY_WC_NO_BACK`
   covers if the heap is write-combined. The bug comes and goes with timing:
   it needs a flight writing source or destination at submission, so it
   showed in two runs of four. It would show as old constants (bone matrices,
   tile parameters) wherever a later submission reads the place on the CPU, or
   where a page refresh puts old bytes back. That fits skin as noise (skinning
   reads bone constants and job records) and dark tiles on water (compute
   tiles reading constants). This needs no other fault; the code path
   (`gpu_writes` early return plus `free = false`) is certain.
2. **#2, scratch source under flights.** The copy on the card writes older
   bytes than the moved fill reads, and the landing makes them permanent.
   This needs a copied source that shaders never wrote but that flights write
   (read-backs, values written behind flights, copies done on the card), so
   it is less common.
3. **#4 and #3, two host copies of the same bytes.** This needs nested
   buffers or views in the heap. It is possible for the skinning heap view,
   but rarer.
4. **#5,** the cause already found, which is guarded.
5. **#6 and #7** (ordering and ranges): the model test
   (`moved_fills_read_what_the_order_gives`) runs 40,000 random submissions
   and finds no wrong read once the plan accepts.

Pre-existing hazards found on the way, with the switch off (not changed,
because behaviour without the switch must stay as it was):

- With `VICTORY_CARD_STEPS=2`, a submission taken by card steps that holds a
  `Waits::Yes` copy at its place, or a copy with `free = false` into a
  `WC_NO_BACK` destination, has the same faults as #2 and #1 (unrelated fills
  or copies are what get it taken).
- A fill that nothing in the air writes, behind a copy whose source flights
  write, is done on the CPU over a destination that `prepare` left alone.

The switch makes these cases far more common, and its guards cover them in
submissions it moves fills in. `VICTORY_PLACED_SAFE` closes them everywhere
(#11 to #13 below).

## What it costs

- #1 adds a compare of the copied bytes (a few hundred bytes to 20 KiB) at the
  landing, and a declared range that later submissions reading it wait for,
  or do on the card. It does not take back the wait the switch saves.
- #2 to #5 refuse the submission. If one of them fires on most of the
  cutscene's submissions, the gain is gone, and the counters say which one.

## Faults left after the first guards (`VICTORY_PLACED_SAFE`)

A second review (2026-12-02) went through every way a read can see other bytes
than the wait gives: writes by the title or by copies that are not declared,
flights still writing, the CPU copying while the card reads, two host copies
of the same bytes, and the gaps of the guards above. The guards above look only
at submissions with moved fills. Most of the faults below also exist without
`VICTORY_PLACED_READS`, in any submission the card's steps take
(`VICTORY_CARD_STEPS=2`, which the launcher sets) or that is prepared with
flights in the air. Without the switch they are rarer, because the submissions
behind a copy at its place mostly waited.

`VICTORY_PLACED_SAFE=1` (off by default, unmeasured) closes them. It changes
nothing while it is off, and it does not need `VICTORY_PLACED_READS`.

| # | Fault | Without the switch | What `VICTORY_PLACED_SAFE` does |
|---|---|---|---|
| 11 | **Copies into write-combined memory are never declared** (`VICTORY_WC_NO_BACK`). Fix #1 covers only submissions with moved fills. Every other copy at its place into such memory that is prepared while flights touch its source or destination never reaches title memory. A card step's own buffer copy into it (`To::Copy`) never does either. Later fills on the CPU read the old bytes, and refreshes of the page put them back on the card. | **Every submission prepared under flights** (the default path, with the launcher's `WC_NO_BACK=1`) | The copy is declared written when its list is recorded (`gpu_writes_back`), so the landing merges it, readers in the air wait for it, and no refresh writes over it. The card step's copy is declared the same way. Card memory with no CPU's side (`VICTORY_WC_BAR`): the copy is not done at its place, and the card step is refused. |
| 12 | **A copy at its place takes its source on the CPU while flights write it**, in a submission taken for other steps. This is #2 without moved fills. | Taken submissions | Refused (`source_taken_in_air` for every taken submission). |
| 13 | **A step left on the CPU behind a copy at its place reads its destination**, while flights keep the copy out of title memory. A fill nothing in the air writes is not asked for, so the plan leaves it on the CPU as soon as any other step gets the submission taken. So is a texture, a buffer copy, or a copy at its place that takes its source on the CPU. Read only partly inside the copy, such a fill is not moved by `PLACED_READS` either. | Taken submissions | Refused (`read_on_cpu_behind`). Only steps **behind** the copy count: those ahead read the bytes from before it, as the order says. |
| 14 | **A step done on the card writes the source of a copy at its place that takes it on the CPU** (upload memory, or title memory when the copy is `free`). The plan lets such a step stand ahead of the copy with moved fills or `VICTORY_PLACED_ORDER`. Title memory does not hold the card's bytes yet, so the copy, or title memory under it, gets the bytes from before the step. | `VICTORY_PLACED_ORDER=1` and moved fills | Refused (`source_written_on_card`). |
| 15 | **A card step writes a copy's source into another host copy than the one the copy reads.** The copy does not see it. | The same | Refused (`safe_copy_into`). |
| 16 | **A moved fill whose copy took title memory reads a host copy holding shaders' writes that title memory lacks.** This is a window (which `place` never copies out of), or `WC_NO_BACK` memory whose writes stay on the card. The fill and the copy then read different bytes. | `PLACED_READS` | Refused. |
| 17 | **Another host copy of a copy's destination is refreshed** while title memory is left without the copy: a buffer nested in the title's heap, read through a view of the whole heap. That is what the skinning passes do. In the copy's own submission it takes the old bytes. The guard #3 refuses this only for submissions with moved fills. In later submissions, until the landing, nothing waits for it. Card steps' own copies already wait (`copied_read`); copies at their place did not. | **Every submission prepared under flights** | In its own submission the refresh is counted as a reader, so the submission waits (`place::read_by`), or it is refused (taken). Until the landing, such copies are named to `copied_read` (`place::left_in_air`: only for submissions already sent, so that no wait depends on one still to be sent; dropped once `FINISHED` passes their submission), so later submissions that refresh another host copy over them wait. |

Of the ranked hypotheses above, #17 fits the symptom as well as #1 does. The
skin is drawn by passes that read bone matrices through a view of the whole
174 MB heap, the ring of constants lies in it, and a buffer nested there has a
host copy of its own. #11 is #1 for every submission, not only those with moved
fills.

What is left, and why it is not covered:

- **Pages aliased at other addresses** (tiled heaps, `VICTORY_SOFT_VIEWS`): as
  #8.
- **Memory shared in place** (`crate::port`, `crate::inplace`: the card reads
  title memory itself). An in-place host copy over a copy's destination sees
  the copy only at the landing. Both are off by default.
- **`VICTORY_PLACED_TITLE`**: it writes title memory at submission, so #13
  refuses some of its submissions it need not. Measure the two apart.
- **Shaders of the same submission ahead of a copy that write its source**: as
  #9. The wait reads the same old bytes.
- **A buffer copy left on the CPU behind a copy at its place, over its source
  or destination**: the refresh puts it ahead of the copy on the card. This has
  nothing to do with flights, and such a copy is itself done at its place
  wherever it can be. The model test leaves it out.

What it costs: #11 adds a compare of each copied range at the landing (a few
hundred bytes to 20 KiB for the ring; counted in KB a frame). #12 to #17 refuse
or wait. If one of them fires on most of the cutscene's submissions, the gain
of `PLACED_READS` is gone, and the counters say which. #13 lets through the
readers ahead of a copy that `PLACED_READS`'s own reader guard (#5) refuses.
That guard is kept as it was, and how often it refused for readers ahead only
is counted (upstream #354's case).

## Testing with the game

Switches (the launcher's "Further switches", or the environment of
`scripts/play-foxhound.ps1`): `VICTORY_PLACED_READS=1`, keeping the launcher's
defaults, especially `VICTORY_RELAY=2`, `VICTORY_CARD_STEPS=2` and
`VICTORY_WC_NO_BACK=1`. The log level must be info (the launcher's Log
"full"). A diagnostics build (`victory-diag`) also logs why each submission
was refused.

Where: the early cutscene where it was measured, from a fresh start. Without
the switch it has 61 slow seconds of 256 on an RTX 4070 SUPER; with it, 28.

What to look for:

- One character's skin drawn as coloured noise for some seconds.
- Dark blocks on water around objects.
- Any flicker of constants: wrong colours, bones or tiles for a frame.

How many runs: the fault showed in 2 of 4 runs. Make at least 8 runs with the
switch, and 2 or more without it on the same build, as a baseline. With a
50 % rate per run, 8 clean runs leave about 1 chance in 256 that it is still
there.

### Reading the counters

On each frame-rate line, with the switch on:

- `steps done on the card ... {x} fills read where a copy at its place takes
  its bytes from (VICTORY_PLACED_READS)`: fills moved, per frame. This should
  stay near the 0.2 to 0.5 submissions a frame that used to wait. Zero means
  nothing is moved, and the gain is lost.
- `submissions refused for the card's steps, per frame: ...`: the reasons, by
  text. The new ones end in `(VICTORY_PLACED_READS)`.
- `VICTORY_PLACED_READS guards, per frame:`, in this order:
  1. fills not moved for a copy between copies in a row (#6);
  2. refused for a step on the CPU reading a copy's destination (#5);
  3. refused for a copy's source taken on the CPU under flights (#2);
  4. refused for another host copy refreshed behind a copy (#3);
  5. refused for a moved fill reading another host copy (#4);
  6. refused for a destination with no CPU's side (#1 with `VICTORY_WC_BAR`);
  7. copies into write-combined memory declared written (#1, the fix that
     keeps the gain).

How to read a run:

- **Clean picture, and the last number above zero:** #1 was the cause. If the
  frame times keep the gain, the switch can be considered for default on.
- **Clean picture with a refusal counter well above zero:** that guard caught
  something. Compare the slow seconds with the old run to see how much of the
  gain it costs.
- **Noise still there:** note which counters were non-zero around the moment
  it showed (the lines are once a second). If all of them are zero, the cause
  is none of those analysed here.
- **Ruling #1 out:** a run with `VICTORY_WC_NO_BACK=0` and the switch on. If
  the noise goes, #1 is confirmed independently.

With `VICTORY_PLACED_SAFE=1`, one more line, `VICTORY_PLACED_SAFE, per frame:`,
in this order (the A/B summary's "placed safe" rows add up 1 to 7 and 8 to 9):

1. refused for a copy's source taken on the CPU under flights (#12);
2. refused for a copy's source written on the card (#14);
3. refused for a step on the CPU reading behind a copy (#13);
4. refused for another host copy refreshed behind a copy (#17, taken
   submissions);
5. refused for a moved fill reading shaders' writes its copy did not take
   (#16);
6. refused for a copy reading another host copy than the card wrote (#15);
7. refused for a card copy into memory with no CPU's side (#11, `WC_BAR`);
8. waited: another host copy refreshed in the submission (#17, prepared under
   flights);
9. waited: another host copy read while a copy is in the air (#17, later
   submissions; counted once a submission);
10. copies not placed, no CPU's side (#11, `WC_BAR`);
11. copies at their place declared written, and 12. their KB (#11);
13. card copies declared written (#11);
14. of `PLACED_READS`'s reader refusals (#5), those with readers ahead of the
    copy only (what upstream #354 would let through).

Any of 1 to 9 above zero means a fault that could have drawn wrong bytes was
caught there. Most of these show up with `PLACED_SAFE` alone too: compare it
with `base` to see what they cost without `PLACED_READS`.

## Game test plan (`placed-reads-safe`)

The aim is to decide whether `VICTORY_PLACED_READS=1` with
`VICTORY_PLACED_SAFE=1` is safe and keeps its gain. Use the same build for
every run, the same save, and the same route: the early cutscene where the
noise showed, then a walk past water, at night or in shade (the dark-water
blocks), and close to a character's face and arms (the skin noise).

1. **A/B, at least 8 runs each**, in A-B-B-A order:
   `.\scripts\ab-test.ps1 -Exe <game> -Variants base,placed-reads-safe -Repeat 4`
   gives 8 runs of each. Watch every run of `placed-reads-safe` through the
   whole cutscene and the water. Note each run as clean, or as the time and
   kind of fault seen.
2. **Picture.** Faults to look for: coloured noise on skin, dark blocks on
   water around objects, a frame of wrong colours, bones or tiles. With a
   per-run fault rate of 50 % (2 runs in 4 before), 8 clean runs leave about 1
   chance in 256 that the fault is still there. One faulty run is enough to
   stop: keep its log, and note which `VICTORY_PLACED_SAFE` and
   `VICTORY_PLACED_READS` counters were above zero within a second or two of
   it.
3. **Cutscene frame time.** From the A/B summary: the frame times (median,
   p95, the count over 50 ms) and the submitting thread's ms a frame, `base`
   against `placed-reads-safe`. Before, the switch saved 9 to 14 ms a frame of
   the submitting thread in cutscenes (61 slow seconds of 256 down to 28).
   Also read "card steps refused+waited/frame", "placed reads: fills
   moved/frame" (0.2 to 0.5 means the gain is there), and the "placed safe"
   rows.
4. **RAM.** From the same runs: "process commit, MiB (peak)" and "commit left",
   and, with `VICTORY_RAM_LINE=1` set for both variants (a `-Custom` variant
   of each), the host memory line. Fourth
   round of docs/memory-commit.md: host copies hold about 3.2 GB that this
   switch is the lever for. Note the peak against `base`.
5. **If the gain is gone:** the "placed safe" refusal that is highest names the
   guard. #13 and #17 are the likely ones. Then run `placed-reads` (without
   `SAFE`) twice to see how much `SAFE` took back, and report the counters.
6. **Without `PLACED_READS`:** a variant with `VICTORY_PLACED_SAFE=1` alone
   (`-Variants base,safe -Custom @{ safe = @{ VICTORY_PLACED_SAFE = '1' } }`,
   two runs each) shows what the guards cost on the default
   path, and whether the rarer faults with the switch off were real (any of
   counters 1 to 9 above zero).

Ready to turn on by default: 8 or more clean runs, the fills moved near their
old rate, the cutscene frame time keeping most of the 9 to 14 ms, and no rise
in RAM.

## Tests

`cargo test -p victory-gpu --lib card_steps`:

- `moved_fills_read_what_the_order_gives`: random submissions of copies,
  copies at their place and fills, with everything in the air or part of it.
  Every fill the guards and the plan let through, moved or not, reads what it
  would have read in order.
- `a_copy_over_the_source_of_copies_in_a_row_keeps_the_fill`,
  `a_source_taken_on_the_cpu_under_flights_is_refused` and
  `another_host_copy_refreshed_behind_a_copy_is_refused` test the new guards.
- `a_fill_behind_a_copy_at_its_place_reads_where_the_copy_does` (older)
  tests ranges and copies in a row.

- `the_safe_guards_leave_nothing_stale` (`VICTORY_PLACED_SAFE`): a model of
  one submission over 60,000 random ones, with flights' bytes on the card that
  are not yet in title memory. It has buffer copies, copies at their place (out
  of upload memory or not), fills and reads, with and without
  `PLACED_READS` and `PLACED_ORDER`. Every read on the CPU or the card, and
  every copy at its place, is checked against the order with every flight
  landed. Without the safe guards it finds wrong reads and wrong copies both
  with `PLACED_READS` (184 fills, 89 reads and 1,297 copies) and without it
  (319, 122 and 1,845). With them it finds none, and it still takes about four
  in five of the submissions it took before (6,505 of 8,286 without
  `PLACED_READS`, 6,166 of 7,378 with it). Run with `--nocapture` for the
  counts.
- `each_safe_guard_closes_its_fault`: #12, #13 (also for a copy at its place
  out of upload memory), #14, and a reader ahead of a copy let through, each
  in its smallest form.
- `place::tests::left_copies_go_when_their_submission_lands`: #17's list.

#1, #4, #11, #15 to #17 depend on host copies and the card, so no test covers
them without a GPU and a title heap. Only a game run can tell whether they
hold.
