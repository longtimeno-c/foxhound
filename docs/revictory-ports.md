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
