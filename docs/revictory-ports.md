# Ports from ReVIctory

ReVIctory (GPL-3.0) starts from the same code as foxhound and has some 490 commits of its own since. The
analysis behind these ports ranks its GPU-side work for a CPU-bound PC (RTX 4070, Ryzen 7 5700X3D). Every port
here is behind its own switch, **off by default** until it is measured with the game, and is credited "after
ReVIctory <commit> (<author>)". ReVIctory's own figures come from one AMD PC (Ryzen 9 9950X3D, RX 9070 XT), and
most are profile figures, not frame-rate A/Bs.

Each section says what the port does, what ReVIctory measured, and how to test it (`scripts\ab-test.ps1`
presets, docs/ab-testing.md).

## Buffer lookups and the refresh helpers (ports2)

Four small CPU-side changes from ReVIctory `9548f07` and `3e5cb1d` (zeex64). None of them changes what is
drawn; each only changes how threads wait for each other or for the kernel.

| Switch | Preset | After | What it does |
|---|---|---|---|
| `VICTORY_ASK_NEAR=1` | `ask-near` | `9548f07` | Every write-watch asking of a submission joins ranges only when 512 KiB or less lie between them, not 8 MiB: `ask_ahead` (the per-range path) as well as `ask_once`. `VICTORY_SMALL_SUBMIT_GAP=1` (#395) already did it for `ask_once` alone |
| `VICTORY_COPY_OUTSIDE_LOCK=1` | `copy-unlocked` | `3e5cb1d` | A title buffer's first copy (a D3D12 buffer, a card side, or title memory opened in place) is made with the buffer map's lock (`BUFFERS`) not held; the map is taken only to put the copy in |
| `VICTORY_FOUND_WIDE=1` | `found-wide` | `3e5cb1d` | Each thread remembers 4,096 lookup answers, not 1,024 (128 KiB a thread in place of 32) |
| `VICTORY_WIDE_LATCH=1` | `wide-latch` | `3e5cb1d` | The jobs of one refresh pass (`wide`) count themselves done on an atomic; only the last takes a lock, to wake the waiting thread |

### What ReVIctory measured

- **ASK_NEAR:** outside the game on a 9950X3D, a kernel call costs about 0.3 µs and each MiB it walks 0.5 to
  1.1 µs. So walking 8 MiB that nobody refreshes costs 4 to 9 µs to save one 0.3 µs call. ReVIctory believed it
  saves 0.1 to 0.4 ms of 3.5 ms a frame of askings, but didn't measure it in the game.
- **COPY_OUTSIDE_LOCK, FOUND_WIDE, WIDE_LATCH:** together with other changes in the same commit, the waits for
  the buffer map's lock went from 7.48 ms a frame (summed over all threads, longest 2.2 ms) to 0. Those figures
  come from profiles, not a frame-rate A/B, and ReVIctory has no figure for each change alone.

### How it was adapted

- **ASK_NEAR:** foxhound's `ask_ahead_with_gap` already takes the gap as an argument, so the switch only picks
  512 KiB for both callers. ReVIctory's other change in that commit (ranges inside another found in order)
  wasn't ported, because foxhound's pieces are already sorted and joined.
- **COPY_OUTSIDE_LOCK:**
  - The copy-making code moved, unchanged, out of `lookup` into `made_copy`, which both paths use. That code
    covers the in-place, port, write-combined (`VICTORY_WC_BAR`) and card-side cases.
  - With the switch, the entry's start and end are read under the read lock. The copy is made, then the write
    lock is taken and the entry is checked again: it must still be there with the same end. ReVIctory doesn't
    make that check, and the analysis asked for it.
  - If another thread put a copy in first, that copy is returned and this one is dropped outside the lock. It
    was never handed out.
  - If the entry went or changed its end, the copy is dropped and the old locked path runs.
  - `carded` runs before the copy is in the map, so nobody finds a card side that isn't listed yet. A copy
    dropped unused counts itself out again when it goes.
  - Copies made for nothing are logged at each power of two ("title buffer copies made outside the lock for
    nothing").
  - The cost: two threads that ask for the same new buffer at the same moment may both make one, briefly
    holding twice its memory.
- **FOUND_WIDE:** the table index takes as many top hash bits as the size needs. A thread's table is made again
  if `VICTORY_AB` flips the switch while the game runs.
- **WIDE_LATCH:** foxhound's `wide` already wakes only as many helpers as there are jobs, which ReVIctory added
  in the same commit. ReVIctory also changed the queue's item type to drop a box. foxhound keeps its queue as is
  and boxes the job with the latch, so nothing else that uses the queue changes. Unit test:
  `wide_tests::latch_waits_for_every_job`.

### How to test

These are CPU-side changes, so read the submitting thread's time and the frame-times line. Each is expected to
save under 1 ms, so run each one against `base` several times in A-B-B-A order. With `copy-unlocked`, also look
for the "made outside the lock for nothing" line; a few are expected while a scene streams in.

## Cube arrays read as cube arrays (ports2)

`VICTORY_CUBE_ARRAYS=1` (off by default; preset `cube-arrays`), after ReVIctory `f60e7a7` (zeex64). This is a
picture fix, not a speed-up.

### The fault

The console compiler writes every access to a `TextureCubeArray` (sample, gather, level query, size) as a
2D-array access through the cube array's descriptor. Its face operand is `v_cubeid` plus 8 times the rounded
slice. ReVIctory checked this against the GDK's Scarlett compiler. foxhound declares such an access as a
`Texture2DArray` but reads it through the cube array view the host makes from the descriptor. So a reflection
probe's cube k > 0 reads cube 0, and the face it reads is wrong too (`lower.rs`'s old note said so: "the view is
taken as a cube, not a cube array"). Reflections lit from the wrong probe, or from the wrong side of one, are a
likely source of the "global texture elements" that look off. That is not confirmed in the game yet.

### What the switch does

- **When an access is a cube array's** (`emit/cube.rs`, `Lower::cube_array`), either of two things says so:
  - the compiler's note for the descriptor load says `TextureCubeArray`;
  - the access's face operand is made by `v_cubeid`, alone, copied, or plus 8 times something.

  A note of any other kind overrules the code: the access stays a 2D array.
- **How it is lowered:** as DXIL resource kind 9. The face and the cube index are taken apart, the direction is
  rebuilt as for a cube, and the gradients are handled as for a cube.
- **Level queries:** a cube's level query (`CalculateLevelOfDetail` on a `TextureCube`) now translates instead
  of being refused, as it was before.
- **The compiler's notes:** `native::program_notes` reads what a program record keeps besides the code: the
  float mode, the DX10 clamp and IEEE bits, and the noted descriptor loads with their DXIL resource kinds.
  `emit_program` reads them only while the switch is on.
- **The shader cache:** the cache key includes the switch only while it is on, as with `VICTORY_ISA_EXACT`.
  Without the switch the translation is byte for byte what it was, so `TRANSLATOR_VERSION` is unchanged and
  nobody's cache is invalidated. The first run with the switch translates everything again.

### How it was adapted

- ReVIctory's switch is on by default (`=0` turns it off). Here it's off by default.
- There is a test-only override, `with_cube_arrays`, so the tests run the code with the switch on.
- `cube_direction` moved, unchanged, from `lower.rs` into `cube.rs`.
- foxhound reads all three coordinates for a level query already, so ReVIctory's change to the coordinate count
  was not needed.
- The test host has a `View::CubeArray`. `gfx10::valu_opcode` (test only) is ported for the tests that write
  programs.
- ReVIctory's differential case against the PC compiler (`diff_tests`) was left out: it would need the switch
  on for the whole differential run. ReVIctory's `--disasm` printout of the notes was left out too.

### Tests

- `native::tests::reads_program_notes`.
- `cube_array_tests`: samples and sizes on the card through a cube array view, on WARP and the hardware. They
  cover the code-only case and the noted case. A note of a 2D array keeps an access a 2D array. With the switch
  off, the translation ignores both the code and the notes.

### How to test with the game

Compare reflections by eye with and without the preset, in the same place: water, glass, car paint, and
interiors lit by probes. The frame time shouldn't move. Expect a longer first launch, because the programs are
translated again.

## The submitting thread (submit)

Two changes aimed at the one thread that prepares and submits each frame, the bottleneck on a CPU-bound PC. In
the session of 2026-12-02 (RTX 4070, Ryzen 7 5700X3D) it took a median 34 ms and a p90 of 41 ms a frame against
the title's 33.3 ms.

| Switch | Preset | After | What it does |
|---|---|---|---|
| `VICTORY_TITLE_SUBMIT_MERGE=1` | `submit-merge` | `59143e2`, `caaa135` (zeex64) | A runtime patch of the title: its submission thread puts its queue's cache-flush list in the same `ExecuteCommandListsX` call as the lists around it, one call where it made three |
| `VICTORY_PLAN_AHEAD=1` | `plan-ahead` | `193c2f3` (zeex64) | A submission's lists are folded per copy on the helper threads while the submitting thread plans the card's steps, waits for flights and sweeps; the two walks over all the steps after that come from the folds |

### What ReVIctory measured

- **SUBMIT_MERGE:** on the same build of the title (1.0.2.1), a same-place A/B: the median went from 27.8 to
  29.0 fps, the submitting thread from 32-33 to 29-30 ms a frame, and the title made 8-12 fewer submissions a
  frame. ReVIctory turned it on in its `-Fast` launcher after that (`caaa135`).
- **PLAN_AHEAD:** from a profile on a 9950X3D, about 2.7 ms a frame of walks moved off the submitting thread
  (0.4-0.5 ms finding what to ask, 0.7 ms the copies under flights' writes, 1.6 ms planning the refreshes in
  front). The "about 5 ms" often quoted with it includes `VICTORY_LONGEST_FIRST` (2.4 ms less waiting at the
  ends of flushes), which isn't ported here (see below).

### How it was adapted

- **SUBMIT_MERGE** (`crates/victory-loader/src/submit_merge.rs`, applied in `run.rs` beside the other title
  patches):
  - The stub, the jump and the layout are ReVIctory's. ReVIctory keeps the title's 184 bytes around the site and
    the flush function's first 25 bytes as literals; here they are kept as their length and the first 16 hex
    digits of their BLAKE3 hash, so no bytes of the title are in the repository.
  - Once the hashes match, the layout is checked against the live bytes: the 7 bytes replaced must be
    `jnz flush ; test dil, dil ; jz add` with the branches the layout names, the window must end with a call of
    the flush function, and that function must read the flush lists where the layout says. A differing build
    is left alone and said so on the console and in the log.
  - The unit test runs the stub in a harness that sets the title loop's registers and stack, over a fake image
    of our own bytes (hashed in the test).
  - **Risk:** the flush list's sync now runs inside a joined part. A lost wait would show as flicker in
    compute-driven effects.
- **PLAN_AHEAD** (`crates/victory-gpu/src/host/plan.rs`; `wide_spawn` in `shadow.rs`):
  - foxhound already walks the steps once for both the asking and the look under flights' writes
    (`Batch::copy_spans`), and walks them again for the refreshes in front (`Batch::refresh_front`,
    `front_spans`). ReVIctory's per-list fold (`list_front`, `join_fronts`) isn't in foxhound, so the fold here
    is written for foxhound's two answers: each list's per-copy spans (joined into `Batch::spans`) and each list's
    per-copy span before its first write by shaders and whether it writes (joined into what `front_spans` finds,
    part by part). A unit test checks the join against `front_spans` for several parts.
  - The folds start right after the submission lock, longest list first, and are taken where the walks were.
    A fold is checked against its list's steps (their number and where they lie) and made again if they
    changed; a job never waits for a list's lock; the card's own list, which joins the submission later, is
    folded where taken. Submissions under 4,096 steps, or of one list, are walked as before.
  - Only with the refreshes in front (`VICTORY_JOIN_PARTS` above 1, as play-foxhound.ps1 sets, or
    `VICTORY_REFRESH_FRONT=1`).
  - Not moved: with `VICTORY_ASK_FIRST=1` (play-foxhound.ps1 sets it) the first `copy_spans` walk still runs
    on the submitting thread at the start, because the early asking needs its ranges at once. The second one,
    after the card's steps, and the refresh walk are what move.
  - Not ported: `VICTORY_LONGEST_FIRST` and `VICTORY_SNAP_PIECES`. foxhound hands a flush's refreshes to the
    helpers in chunks of 32 (`wide_chunks`), so sorting them longest first would put the longest in one chunk
    on one thread; that needs its own design. With the diagnostics build the `GAPS` counters are counted on
    the walked path only.
  - **Risk:** the helpers take the fold jobs before other queued work, so a pass the submitting thread starts
    meanwhile may wait for them. The log's "folded per copy beside" line says how many folds were taken from
    the helpers, how many were made where taken, and how long the submitting thread waited for them.

### How to test

`.\scripts\ab-test.ps1 -Exe <game> -Variants base,submit-merge,plan-ahead`, in A-B-B-A order. Read the
submitting thread's time ("preparing per frame, the submitting thread") and the frame times. With
`submit-merge`, the console says whether the title was patched; also expect fewer of the title's submissions
a frame, and look at compute-driven effects (particles, water, skin) for flicker. With `plan-ahead`, expect 1-3
ms less on the submitting thread in heavy scenes; most of it is the refresh walk, which was 1.6 ms in
ReVIctory's profile.

## Title memory, streaming and the launcher (io)

Four ports from ReVIctory's non-GPU side. None changes what is drawn. The first three are about loads and
scene cuts, not the steady frame: the second session of 2026-12-02 had a 3.7 s frame while the world loaded
and a 1.07 s one before it, and the first session a 4.1 s one. The logs don't say where those went (no
DirectStorage summary is logged at info, and the commit books were off), so these are candidates, not proven
fixes. The game in those sessions read its files from `G:`.

| Switch | Preset | After | What it does |
|---|---|---|---|
| `VICTORY_SECTION_MB=<MB>` (0 or unset: off) | `sections-64` | ReVIctory PR #3 (FeelsGoodMan2) | The title's physical pages in sections of at most that many MB, not one section per allocation. Allocations of 256 MB or less stay whole (the 185 MB 32-bit heap must be one section), and so does every allocation under Wine |
| `VICTORY_DSTORAGE_ORDER=oldest` | `ds-order` | ReVIctory `f49e421` (zeex64) | The DirectStorage workers start the oldest submitted batch first, and in a batch its costliest reads first, instead of sharing the workers fairly between queues. The round robin between priorities stays |
| `VICTORY_DSTORAGE_WAKE=one` | `ds-order` | ReVIctory `f49e421` (zeex64) | A submit wakes one worker per read it adds instead of all 16 |
| `VICTORY_BCPACK_SIMD=1` | `bcpack-simd` | ReVIctory `89a8e2b` (zeex64) | BCPack streams unpacked by a second decoder that steps the 16 lanes of a round at once with AVX2 and makes the blocks 64 at a time |
| `VICTORY_KILL_ON_CLOSE=0` turns it off (**on** by default) | none | ReVIctory `3e5cb1d` (zeex64), re-written in C# | The launcher puts the processes it starts in a kill-on-close Windows job |

### What ReVIctory measured

- **Sections.** In a trace, gaps of 90-367 ms on the submitting thread were 89-93 % a title thread waiting in
  `MapViewOfFile3`/`UnmapViewOfFile2`. The kernel was rebuilding large pages and, under the section's lock,
  walking all ~100,000 views of the title's one 6.1 GB section. One run waited 225 times in a row, 342 ms of
  367. A 64 MB section has some thousand views at most. foxhound's `VICTORY_SOFT_VIEWS` (on in these sessions)
  already keeps the page-mapping copies' views in the books alone, but the title's own `XMemMapPhysicalPages`
  calls still map host views, so the lock is still there to wait on. Side effect: a section whose pages the
  title has all freed gives back its commit, which the commit books (`VICTORY_MEMORY_MAP=1`) count as "freed".
- **Order and wake.** The title retires its batch ring in order, once or twice a frame, and the next texture job
  list waits on a batch not seen done. Status entries were written 8-11 ms after enqueue but seen done 30-76 ms
  later. Of the 32 workers' 44.7 s of CPU, 8.4 s went on waking for a submit and finding nothing to do.
- **BCPack.** One thread's MB out per second on 794 of the title's requests: BC1 97 → 243, BC3 98 → 256, BC5
  87 → 224, BC6H 46 → 152, BC7 39 → 149. The 16 workers decode on the same 8 cores as the frame's threads while
  a scene streams in, so time saved there is time given back to them.

### How it was adapted

- **Sections** (`crates/victory-hle/src/modules/xmem.rs`): PR #3's `section_lengths`/`make_sections`, with the
  default changed from 64 to 0 (one section, as before). Every section goes to the GPU side's in-place census
  and to the commit books. `runs`, `runs_of` and the page-mapping copies already split runs at a section edge.
  The GPU side keeps its books of the title's views per view and section (`inplace.rs`), so more sections
  only mean more entries; in-place heaps (`VICTORY_INPLACE`) turn view memory down already.
  Tests: the PR's two, with the section size passed in rather than read from the switch.
- **Order and wake** (`dstorage.rs`): `order_oldest`, `wake_one`, `wake` and `cost` as in ReVIctory, read only
  from the two switches (ReVIctory also turns them on with its soft pages). The cost table's per-codec rates are
  from a 9950X3D; only their order is used. ReVIctory counted idle workers to cap the wakes; here they are capped
  at the worker count. A worker always looks for the next read before it sleeps, so a wake that reaches nobody
  loses nothing. ReVIctory's `read_ms_mean`/`longest_request` fields were not ported. Tests: the three scheduler
  tests (oldest first, costliest first within a batch with the status entry still in queue order, priorities
  kept).
- **BCPack** (`crates/victory-formats/src/bcpack/fast.rs`, `bcpack/fast/avx2.rs`): ReVIctory's new
  `bcpack.rs` and `avx2.rs`. foxhound's `bcpack.rs` stays the default decoder and doubles as the tests'
  reference, in place of ReVIctory's `reference.rs`. The new decoder was changed in three ways to keep it equal to
  foxhound's: BC7's rotation field is read only in modes 4 and 5 (foxhound's fix, which ReVIctory lacks); block
  references are counted for the once-a-minute dictionary line; the error type is shared. The tables are parsed
  for both decoders once (a few hundred KB more); if the new one can't read them, `decode_simd` falls back to the
  default. The tests run both lane paths (one step at a time, and AVX2 where the CPU has it) against the default
  decoder on noise, on valid streams of every format, and on the format's own tables.
- **Job Object** (`launcher/Launcher.cs`, `KillOnClose`): only the launcher's children (victory.exe for the
  game and for preparing) go in the job, not the launcher, so an Explorer window opened from Logs is left alone.
  What they start from then on (the warm helpers) is in it too. The launcher's own ways out still end the game
  politely and let a save finish. The job is the net for the launcher being closed while preparing, ended in
  Task Manager, or crashing. Before, a victory.exe left behind kept ~27 GB committed.

### How to test

- `.\scripts\ab-test.ps1 -Exe <game> -Variants base,sections-64` (and `ds-order`, `bcpack-simd`) on a route
  that loads: a fast drive into a new area, a scene cut, a fresh load of the save. Compare the longest frames and
  the count over 100 ms, not the median, which these shouldn't move. With `sections-64` the log says "title pages
  in several sections"; add `VICTORY_MEMORY_MAP=1` to see whether "freed" commit falls.
- BCPack on your own streams, before trusting it in play: run the game once with
  `VICTORY_BCPACK_SAMPLES=<folder outside the repo>`, then
  `$env:VICTORY_BCPACK_SAMPLES='<folder>'; cargo test --release -p victory-formats real_samples -- --ignored --nocapture`.
  It checks every sample byte for byte against the default decoder on both lane paths and prints MB/s for each.
  The samples are game data: keep them out of the repo.
- Job Object: start Prepare, then end Foxhound.exe in Task Manager. No victory.exe should be left in the
  Details tab.
