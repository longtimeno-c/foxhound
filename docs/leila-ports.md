# Leila ports

Ports from Leila (tshadofr/Leila, GPL-3.0), a fork of the same lineage as foxhound that carries its engine changes
as 32 `git am` patches. The read-only review that picked them is `leila-patches.md` in the research folder. Each port
is adapted to foxhound's current code and sits behind its own switch, **off by default**, until it has been measured
with the game. None was measured with the game yet.

Ported: 0010, 0029, the sweep cadence of 0007, 0006, 0023, 0024, and 0011 (c, d) with 0013.

Not ported:
- **0011 (b)**, `s_min`/`s_max` setting SCC. `VICTORY_ISA_EXACT` (docs/dropped-draws.md, after ReVIctory 9c99926)
  already does it, with the same strict comparison.
- **0011 (a)**, the legacy multiply-add, needs testing first. It would bypass the exact `VICTORY_HOST_FLOAT` paths of
  `legacy_mul`.
- **TEST-FIRST and SKIP items:** 0001, 0002, 0004, 0008, 0022, 0025 and 0030 need measuring first. The save probes
  (0015, 0016), the mod menu (0017-0019), icons, names and launcher bindings are out of scope.

| Patch | Switch | Where | What it targets |
|---|---|---|---|
| 0010 | `VICTORY_PLACED_TITLE=1` (sub-switch `VICTORY_PLACED_UNDECLARED=0`) | `host/place.rs`; one call site in `host.rs` | CPU: the submitting thread's waits for flights behind small placed copies |
| 0029 | `VICTORY_CLEAN_WORDS=1` | `watch.rs` (`Blocks::all`, `guard`) | CPU: how long the guards' lock is held |
| 0007 (sweep only) | `VICTORY_SWEEP_EVERY_MS` (unset: 1500, as before) | new `host/sweep_every.rs`; one line in `host.rs` | CPU spikes: a settle-everything stall every 1.5 s |
| 0006 | `VICTORY_LIBRARY_PRIMED=1` | `pipeline/samplers.rs`, `pipeline/host.rs` | Boot after the splash, and compiles during play |
| 0023 | `VICTORY_AMBIENT_DEPTH_STATE=1` | `ambient.rs`, `draw.rs` (the stand-in path) | Correctness: D3D12 debug-layer errors 646 and 538 |
| 0024 | `VICTORY_AMBIENT_SCRUB=channel` | `ambient.rs` | Indirect light that goes black when one channel is bad |
| 0011 c | `VICTORY_NULL_VIEW_SIZE=1` | victory-shader `emit/console_ranges.rs`, `lower.rs` (size query) | Wrong size and LOD for textures not yet resident |
| 0011 d + 0013 | `VICTORY_HDR_CLAMP=1` | `console_ranges.rs`, `lower.rs` (`export`) | The black sun, and black glitter on water and bright sky |

Each switch has a preset in `scripts/ab-test.ps1` and a row in docs/ab-testing.md: `placed-title`, `clean-words`,
`sweep-15s`, `library-primed`, `ambient-fixes` and `console-ranges`.

## 0010: small placed copies taken as the title's own

The title copies a few hundred bytes of constants a frame into its ring, inside the heap that the skinning passes
declare written as a whole. In the same submission it fills a constant buffer from those bytes. The copy was left to
the card alone, so the fill waited until every flight had landed. On an RTX 2060 SUPER, Leila measured that wait at
30-52 ms a frame of the submitting thread. With the switch, the copy is taken for the title's own when all of these
hold:
- it is 64 KiB or less;
- no flight in the air declares its destination, or no shader wrote the destination in the last 600 frames;
- its source is undeclared, or is the title's by the fill rule (`VICTORY_FILL_TITLE`).

Title memory then takes the copy at submission, and CPU readers don't wait. The destination's reference is left to
the submission's landing, so a flight ahead of it doesn't put old bytes back.

Risk: a flight whose shader writes those bytes for the first time in 600 frames lands after the copy was taken. That
is the same class as the skin and dark-water noise seen with `VICTORY_PLACED_READS`. Run it 8 or more times, also with
`VICTORY_FILL_TITLE=1`. The log line "a copy at its place taken for the title's own ..." counts takes, at
power-of-two counts.

## 0029: the clean check a word at a time

`guard()` checks under the guards' lock that every block of a range is clean. It counted them one at a time, and a
frame's ranges come to some 150,000 blocks. `Blocks::all` tests 64 blocks per word instead. The answer is the same:
`watch::blocks_all_tests` compares the two on random sets across words and pieces. Leila has no switch for it;
`VICTORY_CLEAN_WORDS=1` exists here for the A/B.

## 0007: the sweep cadence

`VICTORY_RELAY=2` (the play profile) sends the present ahead, so every 1.5 s the submitting thread settles
everything in the air to make room for a sweep. Leila measured those frames at 36-82 ms instead of about 31. With
`VICTORY_SWEEP_EVERY_MS` set above 1500, sweeps come that often while memory isn't pressed. They come every 1.5 s
while it is: when the PC is under the residency thresholds, or when the card's use (less the texture pool's free part)
reaches the line textures are made up to. Memory is checked twice a second, and the log says when the state changes
("sweeps behind flights"). Leila's default is 15000; foxhound keeps 1500 until it is measured.

On a 12 GB card in long play the card is often pressed, so the gain is in the first 10-20 minutes and in lighter
scenes. `VICTORY_SWEEP_AHEAD=1` (#322) sweeps behind the flights without the settle and keeps 1.5 s. It is the
alternative to A/B against.

## 0006: primed samplers in the pipeline library

foxhound's samplers list (`VICTORY_SAMPLER_ORDER`, on by default) makes every listed static sampler in a fixed order
when the device is created. A pipeline whose static samplers were all among those is stored in and loaded from the
pipeline library again, because its samplers' places in the driver's table are the same in every process that primed
the same list. Samplers added later don't count.

Leila saw 1,463 of 2,842 early pipelines compiled during the run without this, the last one nine minutes in.

Risk: posterized colour grading if a process primed a different list. Check the cutscene grading after a `warm`, and
the second start's time to the first world frame.

## 0023 and 0024: the ambient stand-ins

- **`VICTORY_AMBIENT_DEPTH_STATE=1`:** the stand-ins' SRV range becomes `DESCRIPTORS_VOLATILE`. The keep and mean
  programs are given the image's UAV table there (debug-layer message 646). Before the Resolve and Miss stand-ins run,
  the depth they read is moved to `DEPTH_READ | SHADER_RESOURCE`, or to `SHADER_RESOURCE` alone when it is no depth
  target (message 538 otherwise).
- **`VICTORY_AMBIENT_SCRUB=channel`:** the reflection and indirect-light passes clear NaN, infinite and negative light
  per channel, not per vector. The passes are compiled with FXC (`cs_5_1`), where `?:` on a vector condition is
  per component.

## 0011 (c, d) and 0013: the console's ranges

- **`VICTORY_NULL_VIEW_SIZE=1`:** the size query takes each count as at least 1 before subtracting 1. A null view then
  reads as one texel and one level, as the console's empty descriptor does, not 65,536 texels and sixteen levels.
- **`VICTORY_HDR_CLAMP=1`:** the float colours a pixel program writes are held to [-65024, 65024], R11G11B10's top
  and the smallest of the console's HDR formats. The host stands in a 16-bit float target for R9G9B9E5, where a value
  past 65504 is stored as infinity, and the title's tonemap makes black of an infinity. A NaN is written as it is.
  Leila's first form (0011 d) set a NaN to the maximum and blacked out cutscenes through the exposure average; 0013
  fixed that, and only the fixed form is ported.

Both are in the shader cache key's list of switches (`shader_cache.rs`). A combination is a new translation, so run
`victory shaders` and `warm` with it set before timing. Tests: `emit::console_ranges_tests`. They check that each
switch changes the translation, that the result validates with `dxil.dll`, and that a present view still reads its
own size.
