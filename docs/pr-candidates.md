# Upstream PR candidates behind switches

Open PRs from readmet3xt-lab/foxhound triaged as "needs game testing before deciding", plus #322 (skipped by the
integration only because it was on by default) and #412 (newer than the triage). Each one is ported onto main behind a new switch that is **off by default**, so it can be A/B-tested with the game without a
rebuild. With the switch off, the code does exactly what it did before the port. Each commit names its PR in an
`Upstream:` line and credits the PR's author.

Before porting, each PR's full diff was read. None of them adds network access, downloads, process execution,
registry writes, DLL loads, binaries, encoded data, or changes to build scripts, CI or `.cargo`. #358 patches the
title's code in memory. It is the same kind of runtime patch as the existing 1440p patch: it checks the stock bytes
first, and the image file on disk is not changed.

| PR | Switch | Commit subject |
|---|---|---|
| #404 | `VICTORY_CARD_REC=1` | perf(card_steps): overlap D3D12 command recording onto background thread |
| #287 | `VICTORY_TEXTURE_BLIND_ONCE=1` | GPU: deduplicate unchanged guarded texture blind hashes within a frame |
| #358 | `VICTORY_LEGACY_UI_1440P=1` | Fix HUD and menu scaling in the Series X 1440p profile |
| #337 | `VICTORY_PRELUDES_WIDE=1` | perf(host): record state and upload preludes in parallel across lists |
| #378 | `VICTORY_FACE_KERNELS=1` | Characters: the head blend-shape kernel made at first use, face kernels without LDS bounds |
| #322 | `VICTORY_SWEEP_AHEAD=1` | Sweep behind the flights by default, and log slow sweeps |
| #412 | `VICTORY_SKIP_WARM_BAD=1` | victory-gpu: skip known warm-bad.txt pipelines during live compilation |
| #301 | `VICTORY_EXEC_LANE_GUARD=1` | Keep the empty-EXEC guard on loops that depend on an inactive lane |
| #336 | `VICTORY_NEUTRAL_PENDING=1` | Use neutral views for pending compressed textures |
| #368 | `VICTORY_AMBIENT_MISS_DEPTH=frame` | Reflections stand-in: the frame's depth plane before the miss program's own place |

## #404: card-steps list recorded on a thread of its own (`VICTORY_CARD_REC=1`)

**What it does:** with steps done on the card (`VICTORY_CARD_STEPS` > 0), a submission gets a list of ours in
front of it: copies into a buffer between, then out of it. The switch moves that list's D3D12 recording (copies,
barriers, `Close`) to a new thread, `victory-card-rec`. Everything that decides what the list does still runs on the
submitting thread: the steps, their places, the refreshes and the declared writes. Where the list waits for the
recording:
- a published submission (`VICTORY_SUBMIT_SPLIT`) waits on the sender, after its preludes (`VICTORY_PREP_SPLIT`) and
  slots, just before `ExecuteCommandLists`;
- any other submission waits on the submitting thread, before the heaps' records.

`Taken::landed` and `Drop` also wait, so the list and its buffers are never recycled or freed while being recorded.

**Changes from the PR:**
- **The switch.** The PR was always on in release builds and compiled out of diagnostics builds; the port works in
  both, behind the switch.
- **`HostList::close` bookkeeping.** The PR's background thread called the raw `Close()` and skipped the rest of
  `HostList::close`. The port records a list aside only when `HostList::close_bare` says that close would record
  nothing else: no held indirect executions, twins, texture copy-backs, scratch or budget barriers, coming
  refreshes, or timestamps. Any other list is recorded and closed on the submitting thread, as before, and is
  counted on the frame line.
- **The sender waits, not the submitting thread.** For published submissions, the sender does the waiting.

**Claimed gain:** card_steps 5.2 → 3.3 ms and the submitting thread 41.5 → 37.0 ms p50 (p99 74.3 → 63.8 ms), on a
Ryzen 7 5700X + RTX 3070 at 3440x1440.

**Risk:**
- Every source and destination buffer is AddRef'd per submission, which is reference-count traffic.
- One more busy thread on an 8-core CPU.
- A recording error is reported from the helper thread.
- It does nothing unless `VICTORY_CARD_STEPS` and the relay are on.

**What to watch in an A/B run:**
- the `submitting thread` and card-steps parts of the frame line;
- the new line "lists of steps on the card recorded aside, per frame (VICTORY_CARD_REC)". Its second number counts
  lists recorded here because their close had work of its own. It should be 0; if it isn't, the switch gains
  nothing for those lists;
- any device removal or "did not close" failure.

## #287: one blind hash per texture per frame (`VICTORY_TEXTURE_BLIND_ONCE=1`)

**What it does:** a guarded texture the guard saw no write to is checked by a blind hash: a working-set query plus a
whole digest. That hash ran at every submission of a frame that used the texture, while the texture was hot or on its
turn. With the switch it runs at most once per frame while it finds the texture unchanged. A hash that finds a
change ends the skip.
- The texture read through the kernel (`no_wait`) also records the result. With the switch off it records nothing,
  as before.
- The unit test now also covers the switch-off case.

**Claimed gain:** texture refreshes 20.7 → 10.6 ms and the submitting thread 56.9 → 48.4 ms a frame (median), on a
Ryzen 7 5700X + RTX 3070, Series X 1440p.

**Risk:** a write the guard misses, made between two submissions of the same frame, shows one frame late. Examples:
video on in-world screens, ring-buffered video, or textures written through another view of their pages. Triage
also noted it conflicts with #296 (same function), which is not ported.

**What to watch in an A/B run:**
- texture refresh time and the submitting thread on the frame line;
- in-world video screens, the boot logo and loading animations, and cutscenes, for flicker or one-frame-stale
  pictures.

## #358: legacy interface canvas at 2560x1440 (`VICTORY_LEGACY_UI_1440P=1`)

**What it does:** at 2560x1440 the title laid out its interface for a 3840x2160 canvas, so the HUD was oversized and
menus overlapped (upstream issue #137). With the switch and the 2560x1440 output (`VICTORY_NATIVE_1440P=1`, or
`VICTORY_RENDER_1080P=1`):
- **Image patches.** The SDR mode and the Settings viewport load are left stock. The video settings' copy jumps to
  57 bytes of code placed in int3 padding. That code does the copy's own store, sets the legacy interface flag,
  stores the 3840x2160 layout size and the 2560x1440 output size, does the copy's `vzeroupper`, and jumps back.
- **Interface pool.** It holds two 4K surfaces beside the two output surfaces.
- **Runner.** It names no `VICTORY_DISPLAY_MODE`.
- **Frontend viewport fix.** It applies only to the ultrawide output.
- **Image folder.** The patched image goes to `images/native-1440p-legacy-ui-*`, so switching back and forth doesn't
  rewrite the cached image.

3440x1440 is patched as before. Before anything is patched, every place is checked against its stock bytes and the
padding must be all int3, so a different build is refused.

**Claimed gain:** a visual fix. The pause menu fits, confirmed in play on an RTX 5070 Ti at 1440p with DLSS
Balanced and FG. The PR is ported from VIctory-NVIDIA PR #541.

**Risk:**
- It writes code into the title's image. The code uses `rax` as scratch at the patched site; per the PR, the title
  doesn't need `rax` there, but only the PR's play test supports that.
- About 64 MB more interface pool.
- It may affect DLSS and the HUD-less picture tagging for Frame Generation.
- The test against the retail image (`VICTORY_DISPLAY_PROFILE_TEST_IMAGE`) was not run here.

**What to watch in an A/B run:**
- the HUD size, the pause menu and the Settings preview panels;
- text sharpness;
- DLSS and Frame Generation, including HUD ghosting under FG;
- the `display` line at start-up.

## #337: preludes recorded side by side (`VICTORY_PRELUDES_WIDE=1`)

**What it does:** main already splits `HostList::prelude` into two parts for `VICTORY_PREP_SPLIT`. Working out what
each prelude does stays on the submitting thread, in the lists' order. Recording is a `PreludeRecording`. The PR's
own plan/record split would duplicate that, so only its idea of recording in parallel is ported. With the switch,
the recordings are collected and recorded side by side on the helper threads (`shadow::wide_each`):
- by the submitting thread, after the lists' steps;
- or, with `VICTORY_PREP_SPLIT=1`, by the sender.

A prelude named twice in one submission is recorded twice, in order. To keep that order, the recordings go in rounds
in which no allocator stands twice.

**Claimed gain:** list_steps −1.5 ms and the submitting thread −1.4 ms a frame (median), on a Ryzen 7 5700X + RTX
3070 with `VICTORY_WIDE_THREADS=8`.

**Risk:**
- On the sender, the helper threads may be busy with the next submission's refreshes, so the rounds wait for them.
- More threads calling into the driver at once.

**What to watch in an A/B run:**
- "the lists' preludes per frame". Its ms is summed CPU time.
- The new line "the lists' preludes side by side per frame (VICTORY_PRELUDES_WIDE)". Its ms is wall time.
- The submitting thread, and the sender's time.
- Test it both with and without `VICTORY_PREP_SPLIT=1`.

## #378: faces in close-ups (`VICTORY_FACE_KERNELS=1`)

Ported later than the four above, after a session showed the fault: characters with no face textures and only half
their hair. The log had the head blend-shape mapping (compute `61e54e90adccaf6a`) first bound at one frame and its
host pipeline made about a minute later. The title dispatches that mapping only once per head, so the dispatch was
dropped. The PR's diff touches four Rust sources only; no build scripts, network access or DLL loads.

**What it does:**
- **The mapping.** Its pipeline is marked a scene input, so it is queued early even on a cold cache. If it is still
  missing at its first dispatch, the submitting thread makes it there and then (`Pending::make`, which joins a build
  already under way) instead of waiting within the frame's budget and skipping the dispatch.
- **The face kernels.** 25 programs, the face network and the head normals (`shader_cache::face_lds`, by the first
  eight BLAKE3 bytes of their containers, Series X 1.0.2.1), address shared memory past the size in their headers.
  `VICTORY_LDS_BOUNDS` reads such places as 0 and drops writes to them. These programs are translated as if
  `VICTORY_LDS_BOUNDS=0`, through a thread-local scope (`emit::with_face_lds`) that lasts for that one
  translation.

**Changes from the PR:**
- **The switch.** The PR was on for everyone. The port does both behind `VICTORY_FACE_KERNELS=1`, read once.
- **The cache.** With the switch, the 25 face kernels are cached under the build fingerprint plus
  `VICTORY_FACE_KERNELS=1`. Their translations with the bounds stay cached for runs without the switch, and no
  other program is translated again. The pipeline library names pipelines by their DXIL, so it needs nothing.
- **No container hash without the switch.** The PR hashed every container to look it up; the port does so only with
  the switch on.
- **One test left out.** The PR's ignored test needs a local copy of the mapping's container and a GPU; it isn't
  ported. Its unit tests for the hash list and the thread-local scope are.

**Claimed gain:** a visual fix for upstream issue #240 (missing heads in close-ups), tested by the author on an RTX
5080.

**Risk:**
- A first dispatch of the mapping on a cold cache stalls the submitting thread for the pipeline's compile, once.
- The hash list is for one build of the title; another build matches none of it and is left as before.
- Without the bounds, a face kernel's reads past its shared memory see whatever the host holds there, not 0.

**What to watch in an A/B run:** faces and hair in cutscene close-ups, by eye. The first run with the switch
translates the 25 face kernels again.

## #322: the sweep behind the flights (`VICTORY_SWEEP_AHEAD=1`)

By Kajcsi, from upstream VIctory c202260d (the switch) and VIctory-NVIDIA e90c7c88 (on by default, the slow-sweep
line). The triage marked it "take behind a switch" and the integration skipped it only because the PR turned it on
for everyone. The diff touches `host.rs` alone; no build scripts, network access or DLL loads.

**What it does:** with the present sent ahead (`late_free_present`, stage 3 of the late wait, which the launcher's
`VICTORY_RELAY=2` turns on), nothing else makes a moment with nothing in the air, so every 1.5 s a submission
settled all flights for the once-a-second sweep of idle host objects. That settle stands the submitting thread until
the card has run everything it was given. With the switch the sweep runs behind the flights instead. With
`VICTORY_UPCOPY_CHECK=1` the settle stays, because that check needs the card at rest.

**Why it should hold:** each part of the sweep lets go only of what no list holds, and drops it through `retire`,
which waits for the submissions running. Since the PR was written, the sweep gained the idle chunk, list and prelude
trims (`VICTORY_SCRATCH_IDLE_S`, `VICTORY_LIST_IDLE_S`); they take only what was given back after its submission
ran, and retire it too.

**Changes from the PR:**
- **The switch** is off by default (the PR had it on, `=0` to turn off).
- **The slow-sweep line** is in every build, switch or not: a sweep and its settle of 25 ms or more are logged, at
  most one line in five seconds (the slowest since the last). It only reads the clock, and in a base run it shows
  what each settle costs. Its parts include the newer trims.

**Claimed gain:** no hard stutter every 1.5 s (a Series S session at 5 to 17 fps while the card's memory was
short), played on a 4090; no before/after numbers.

**Risk:** a part of the sweep that frees something a list in the air still uses. The PR argues each part, but does
not prove it.

**What to watch in an A/B run:** p99 and the frames over 50 ms a minute against `base`, and base's "a slow sweep"
lines. Look for corruption or a device removal.

## #412: pipelines that hung `warm` left out in play (`VICTORY_SKIP_WARM_BAD=1`)

By kwaadrat. The diff touches `pipeline/library.rs` and `pipeline/make.rs` only (+18/-2): it reads `warm-bad.txt`
from the cache folder. No build scripts, network access, process execution or DLL loads.

**What it does:** `victory warm` makes pipelines in worker processes and names each one whose compile hung or ended
its worker in `warm-bad.txt` beside the library. In the running game such a pipeline was still handed to the
driver's compiler when a draw first asked for it, where the same hang or crash ends the game. With the switch it is
left out on purpose (`Pending`'s `left_out`, as the ray-tracing hit shaders are): never queued, its draws dropped and
counted with the others left out.

**Changes from the PR:**
- **The switch** (the PR was on for everyone).
- **The file is not read before the cache folder is known.** The PR read it at the first pipeline and kept the
  result, so a pipeline made before the folder was set left the list empty for the run.
- **One log line** with how many pipelines the file names.

**Claimed gain:** none measured; it is a crash guard.

**Risk:**
- A pipeline listed for a cause that has since gone (a driver update, a translator fix) stays left out until the
  file is emptied, because the file has no fingerprint. `warm` skips those lines too.
- Whatever it draws is missing on screen.

**What to watch in an A/B run:** the log's count; if it is 0, the switch does nothing. With some named: crashes or
hangs on first sight of new places, and what goes missing.

## #301: empty-EXEC skips kept in front of loops that test an inactive lane (`VICTORY_EXEC_LANE_GUARD=1`)

By Yoshi-233. The diff touches `victory-shader/src/ir.rs` only (+131/-78): an analysis in `without_skips` plus two
tests. No build scripts, network access, process execution, DLL loads or file access. Upstream took it as is in
0.8.3 (34550bd), on for everyone and without a switch; the PR is closed.

**What it does:** the translator drops a console `s_cbranch_execz` skip when the region it jumps over is safe to run
with no lane active (on a 32-lane host the region then runs with EXEC empty). It already kept the skip in front of a
loop whose exit is decided by the empty mask itself. The PR also follows a scalar read from an inactive vector lane
(`v_readfirstlane`/`v_readlane` with EXEC empty) through scalar operations and phis: a loop whose exit depends on it
can turn until the translated loop bound or the watchdog ends it, a GPU hang. Such a skip now stays. VCC branches
are decided too, where a vector comparison with EXEC empty cleared the mask. An ordinary undecided branch starts a
fresh search on either side, so ordinary scalar loops still lose their skip. It is the narrower form of upstream
#70, which broke five programs.

**Changes from the PR:** the switch. The old analysis is kept beside the new one, and `without_skips` asks
`exec_lane_guard()` which to use. The switch is in the shader cache key (`shader_cache.rs`'s list of names). The two
tests run with the switch on, and the first also checks that with it off the skip goes as before.

**Evidence (upstream):** the five programs #70 broke translate byte for byte as without #70. Six other compute
programs translate differently; all pass validation and pipeline creation on an RTX 4070 Ti SUPER and two RTX 5070
cards. The maintainer's `translate --warm` with `VICTORY_HOST_WAVE=32`: "6 hashes asked, 6 found: 5 translated now, 1
do not translate", as without #70. Not looked at in play.

**Risk:** low. Only the six programs change; a skip kept where none was needed only costs a branch.

**What to watch in an A/B run:** run `victory shaders` and `warm` with the switch set first (it retranslates).
Then a busy street scene: anything that looks different, and device removals or hangs. The dropped-draws lines
should not change.

## #336: compressed textures not there yet shown as neutral (`VICTORY_NEUTRAL_PENDING=1`)

By Z2VvZ2Vv. The diff touches `victory-gpu/src/descriptor/host.rs` only (+80/-17) plus a test. No build scripts,
network access, process execution, DLL loads or file access. Upstream took it in 0.8.3 (fcd1fdf), on by default
there, with `VICTORY_NEUTRAL_PENDING=0` to turn it off (9fec307); the PR is closed.

**What it does:** a texture slot whose view cannot be made yet (its memory waits for its first allocation) or is
unmade (its memory was let go) got a typed null view. A null reads as zeros, and a material that decodes centred
chroma turns zeros green. With the switch, BC1/2/3/4/5/7 UNORM (and sRGB) 2D and 2D-array views show the existing
1x1 neutral texture instead, the one a deferred upload already shows. Other formats keep their typed nulls.

**Changes from the PR:** the switch, off by default here, so it is `=1` to turn on (upstream's is on unless `=0`).
With it off, both paths call `null_for` and keep nothing, as before. The PR's test runs with the switch on and also
checks the null with it off. Upstream's later counters of neutral slots (1296d0c, c4afcfa) are not ported; main's
own `NEUTRAL_OVER` counts (docs/texture-popin.md) cover the deferred-upload side.

**Evidence (upstream):** a synthetic test on an RTX 3070 Ti and 5070 Ti. The symptom was reported on Linux/RADV
(VIctory-xmem); there is no in-game capture on Windows.

**Risk:** low. It touches `unmake` and the main view publication path, and reuses existing helpers. A gray patch
instead of a green one is the worst visible change.

**What to watch in an A/B run:** green flashes on textures while new areas stream in, in `base` first. If `base`
shows none, the switch has nothing to fix on this PC. Frame times should not change.

## #368: the reflections stand-in reads the frame's depth plane first (`VICTORY_AMBIENT_MISS_DEPTH=frame`)

By MarcyMarbles. The diff touches `victory-gpu/src/ambient.rs` (a switch) and `draw.rs` (+73/-51). No build
scripts, network access, process execution, DLL loads or file access. Upstream took it in 0.8.3 (f7d88a9), on by
default there unless `VICTORY_AMBIENT_MISS_DEPTH=usual`, and added a state transition in its review (1799b4c,
b706437); the PR is closed.

**What it does:** the reflections' stand-in (the Miss pass, which runs with `VICTORY_AMBIENT_SPECULAR=1`) needs the
picture's depth. In a Series S capture (an interior by day, RTX 5080) the place the miss program names held a
depth-stencil texture nothing in the frame wrote: all zeros, so every point counted as sky and glossy floors, table
tops and glass reflected the sky's light as a white-blue grain. The depth-stencil target's depth plane is in the
frame's table (place 752), where main's fallback for the first cutscenes already looks. With the switch it is
looked for first; the program's own place and the other fallbacks follow as before.

**Changes from the PR:**
- **The switch**, off by default: `=frame` turns it on (upstream: on unless `=usual`).
- **The state transition** upstream added: the depth plane may still be in its depth-write state when the compute
  pass reads it. Main already had it as `VICTORY_AMBIENT_DEPTH_STATE=1` (Leila 0023, docs/leila-ports.md), with
  the same rule (depth read plus shader resource for a depth target, shader resource alone otherwise). With
  `MISS_DEPTH=frame` it is done for the Miss pass even when `AMBIENT_DEPTH_STATE` is off.
- The fallback scan moved into a closure `frame_depth`, unchanged, as in the PR; it still records what it finds for
  `AMBIENT_DEPTH_STATE`.

**Overlap with `VICTORY_CUBE_ARRAYS`:** none in code. `CUBE_ARRAYS` (ReVIctory f60e7a7) fixes how translated shaders
read the reflection probes' cube arrays; #368 picks the depth the ray-traced reflections' stand-in reads. Both
change reflections, so judge each against `base` alone before running them together.

**Evidence (upstream):** `victory replay` of a capture, Series S profile: the grain was gone. The Series X profile
and the pushed branch were not re-played.

**Risk:** low. If the frame's depth plane is not the picture's in some scene, the stand-in reflects the wrong depth
there.

**What to watch in an A/B run:** indoor glossy surfaces by day (floors, table tops, glass) for the white-blue grain,
and the "reflections stand-in" log lines. Run on the Series X profile, which upstream did not test.
