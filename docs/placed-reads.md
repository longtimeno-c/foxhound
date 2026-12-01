# Fills read where a copy at its place takes its bytes from (`VICTORY_PLACED_READS`)

`VICTORY_PLACED_READS=1` is still off by default. This note covers what it does,
what can make it read other bytes than the wait it replaces would have read,
which of those cases are guarded, and how to test it with the game. The guards
came from reading the code. They have not been run with the game.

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
submissions it moves fills in.

## What it costs

- #1 adds a compare of the copied bytes (a few hundred bytes to 20 KiB) at the
  landing, and a declared range that later submissions reading it wait for,
  or do on the card. It does not take back the wait the switch saves.
- #2 to #5 refuse the submission. If one of them fires on most of the
  cutscene's submissions, the gain is gone, and the counters say which one.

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

#1 and #4 depend on host copies and the card, so no test covers them without a
GPU and a title heap. Only a game run can tell whether they hold.
