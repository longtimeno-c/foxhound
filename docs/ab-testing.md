# A/B testing switch sets

Does a switch make the game faster? One run can't tell you: scenes, heat and caches change from run to run.
The A/B kit runs the game several times, switching between two (or more) sets of switches in an interleaved
order (A B B A), stops each run after a fixed time, and puts the results side by side in one table.

- `scripts\ab-test.ps1` starts and stops the runs and keeps their logs.
- `scripts\ab-summary.py` reads the logs and prints the table. `ab-test.ps1` runs it for you at the end.

Logs go to `%LOCALAPPDATA%\foxhound\ab-results\<date-time>\`, never into the repository.

## Before the first session

1. Build foxhound (README, "Build"): `cargo build --release --locked -p victory`.
2. Start the game once the normal way (`.\scripts\play-foxhound.ps1 -Exe <your game folder>`), load your save,
   and quit. That first start translates shaders and fills the caches. Never judge a first start.
3. Pick a **route**: a place you can reach from your save in a minute, and something you can repeat for three
   minutes. A heavy street, a drive along the same road, or a cutscene you can replay. **Every run must play
   the same route**, or the numbers compare scenes, not switches.
4. Close heavy background programs (browser with video, game launchers, downloads).

## Your first session (copy and paste)

Open PowerShell in the foxhound folder (not as administrator). Replace `E:\Game\MyCopy` with your game folder.

See the presets:

```powershell
.\scripts\ab-test.ps1 -List
```

Compare today's settings (`base`) with the split preparing thread (`prep-split`), three minutes each, A B B A:

```powershell
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,prep-split
```

What happens:

1. Shaders and pipelines are prepared once for each variant (a few minutes the first time, seconds after).
2. Run 1 starts the game. **Load your save, go to the start of your route, then click this PowerShell window
   and press Enter.** (Alt+Tab gets you there.)
3. Go back to the game and play your route. The first 20 seconds are a warm-up and are not counted. After
   20 + 180 seconds the game is closed for you.
4. After 15 seconds of rest the next run starts. Same thing again, 4 runs in all (about 20 minutes).
5. At the end the table is printed and saved as `summary.txt` beside the logs.

More runs give a surer answer. `-Repeat 2` runs A B B A A B B A:

```powershell
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,prep-split -Repeat 2
```

Other comparisons:

```powershell
# Three card-buffer sizes: card-unset, card-64, card-256, then back (A B C C B A)
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants card-64,card-unset,card-256
# Placed reads: run it at least 8 times, the picture fault showed in 2 runs of 4. Watch skin and dark water.
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,placed-reads -Repeat 4
# Your own switch set
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,mine -Custom @{ mine = @{ VICTORY_SOMETHING = '1' } }
# Longer runs, longer warm-up
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,prep-split -Seconds 300 -Warmup 30
# No Enter key: measuring starts as soon as a frame is shown (only for something the game reaches on its own)
.\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,prep-split -Auto
```

The script also takes play-foxhound's `-Dlss`, `-FrameGen`, `-Res`, `-SeriesS`, `-Fps` and `-Build`, and
`-Priority` (`High` by default, as the launcher recommends). They apply to every run, so they never differ
between A and B.

To summarise a results folder again (with another warm-up, or another noise level):

```powershell
python -I scripts\ab-summary.py "$env:LOCALAPPDATA\foxhound\ab-results\20261201-200000" --warmup 30 --noise 5
```

It also reads normal foxhound logs (`%LOCALAPPDATA%\victory\logs\*.log`). Each file is then its own column,
and measuring starts at its first frame line plus `--warmup`.

## Presets

| Preset | Switches on top of play-foxhound.ps1's | About |
|---|---|---|
| `base` | none | today's settings, the one to compare with |
| `prep-split` | `VICTORY_PREP_SPLIT=1` | docs/split-preparing-thread.md |
| `placed-reads` | `VICTORY_PLACED_READS=1` | docs/placed-reads.md. Look for noise on skin and water too |
| `placed-reads-safe` | `VICTORY_PLACED_READS=1`, `VICTORY_PLACED_SAFE=1` | docs/placed-reads.md, "Faults left after the first guards" and "Game test plan": the remaining stale-read faults closed (most also exist without `PLACED_READS`). Run `base,placed-reads-safe` 8 or more times each, watch skin and dark water, and read the "placed safe" rows: refusals near zero keep the cutscene gain |
| `placed-title` | `VICTORY_PLACED_TITLE=1` | docs/leila-ports.md, after Leila 0010: small placed copies under flights' declared writes taken as the title's own, so CPU readers don't wait for flights. Read the submitting thread's time and the "title memory read" waits. Run 8 or more times each and look for the skin and dark-water noise of `VICTORY_PLACED_READS`; also try it with `VICTORY_FILL_TITLE=1` (`-Custom`) |
| `clean-words` | `VICTORY_CLEAN_WORDS=1` | docs/leila-ports.md, after Leila 0029: the write watch's clean check reads 64 blocks a word. The same answer (a randomized test proves it); only the guards' lock hold shrinks. Expect well under 1 ms; read the diagnostics build's guards-lock numbers |
| `sweep-15s` | `VICTORY_SWEEP_EVERY_MS=15000` | docs/leila-ports.md, after Leila 0007: the settle-everything sweep behind flights every 15 s while neither PC nor card memory is pressed (1.5 s while it is). Compare the p99, the count over 50 ms and the "a slow sweep" line, not the median; the gain is in the first 10-20 minutes |
| `library-primed` | `VICTORY_LIBRARY_PRIMED=1` | docs/leila-ports.md, after Leila 0006: pipelines whose static samplers were all primed at device creation are stored in and loaded from the pipeline library. Boot: the second start's time to the first world frame and the in-run compile count. Look at the cutscene colour grading (posterized means wrong samplers) |
| `ambient-fixes` | `VICTORY_AMBIENT_DEPTH_STATE=1` + `VICTORY_AMBIENT_SCRUB=channel` | docs/leila-ports.md, after Leila 0023 and 0024: the indirect-light and reflection stand-ins read their depth in a valid state, and clear bad light a channel at a time. A picture and debug-layer check, not a speed one |
| `console-ranges` | `VICTORY_NULL_VIEW_SIZE=1` + `VICTORY_HDR_CLAMP=1` | docs/leila-ports.md, after Leila 0011 (c, d) and 0013: a null view's size reads as one texel and one level, pixel colours held to [-65024, 65024]. Aimed at the black sun and black glitter on water. Part of the shader cache key: run `victory shaders` and `warm` with them set first. Look, don't time |
| `card-unset` / `card-64` / `card-256` | `VICTORY_CARD_BUFFERS_MIN_KB=0` / `64` / `256` | docs/card-buffers.md. 64 is what base has |
| `memory-map` | `VICTORY_MEMORY_MAP=1` | the title's commit books each minute (any build, see docs/memory-commit.md); the memory map line too in a diagnostics build |
| `ram-line` / `list-idle` / `scratch-idle` / `alloc-match` / `ram-keep` / `window-1m` | `VICTORY_RAM_LINE=1`, plus `VICTORY_LIST_IDLE_S=30` / `VICTORY_SCRATCH_IDLE_S=30` / `VICTORY_ALLOCATOR_MATCH=1` / `VICTORY_RAM_KEEP_S=30` / `VICTORY_WINDOW_KB=1024` | host memory cuts, one at a time (docs/memory-commit.md, "Host-side cuts"). Compare process commit with `base`, and frame times: they should not move |
| `window-tails` | `VICTORY_RAM_LINE=1`, `VICTORY_WINDOW_KB=1024`, `VICTORY_WINDOW_TAILS=1` | windows of title memory on a 1 MiB grid, and root views' windows only from their ask on (docs/memory-commit.md, "Second session"). Watch for wrong vertices or flicker in the interface |
| `ram-lean` | all the cuts above together (`window-tails` for the windows), with the line | the combined RAM saving; run it against `base` first |
| `alloc-most` / `heap-purge` / `ram-lean2` | `VICTORY_RAM_LINE=1`, plus `VICTORY_ALLOCATOR_MOST=2048` / `VICTORY_HEAP_PURGE_S=10` / both on top of `ram-lean` | docs/memory-commit.md, "Fourth round": allocators grown for 2,048 title calls or more let go after their run; our heap purged every 10 s. Read the split line's "left" and "private in memory" against `ram-lean` at the same minute of play, the first line's let-go counts, and the p99 (lists made again). Run 15 minutes or more: the allocators' growth shows late |
| `card-rec` | `VICTORY_CARD_REC=1` | upstream PR #404, the card's steps recorded on a thread of their own |
| `blind-once` | `VICTORY_TEXTURE_BLIND_ONCE=1` | upstream PR #287. A texture may be one frame stale: look for it |
| `preludes-wide` | `VICTORY_PRELUDES_WIDE=1` | upstream PR #337, the lists' preludes recorded in parallel |
| `split-wide` | `VICTORY_PREP_SPLIT=1` + `VICTORY_PRELUDES_WIDE=1` | the two together: preludes in parallel on the sending thread |
| `ui-1440p` | `VICTORY_LEGACY_UI_1440P=1` | upstream PR #358, the HUD and menus at their size at 1440p. A picture fix: compare by eye, not by frame time |
| `faces` | `VICTORY_FACE_KERNELS=1` | upstream PR #378, faces with their textures and full hair in close-ups. A picture fix: compare by eye. The first run translates the 25 face kernels again |
| `sweep-ahead` | `VICTORY_SWEEP_AHEAD=1` | upstream PR #322, the once-a-second sweep goes on with flights in the air: no settle every 1.5 s on the relay's path. Compare p99 and frames over 50 ms; base's "a slow sweep" lines show what each settle cost |
| `skip-warm-bad` | `VICTORY_SKIP_WARM_BAD=1` | upstream PR #412, pipelines that hung or crashed a `warm` worker are left out in play instead of compiled. Only acts if `warm-bad.txt` in the cache folder names some (the run logs how many); a crash check, not a speed one. Look for what goes missing on screen |
| `fresh-first` / `recheck-shown` | `VICTORY_FRESH_FIRST=1` / `VICTORY_RECHECK_SHOWN=1` | docs/vram-textures.md: textures never uploaded go before looks again; textures the title shows elsewhere are looked at for good. Read the draw.rs line every 5 s |
| `vram-fit` | both, plus `VICTORY_DLSS_MODE=performance` | docs/vram-textures.md. A smaller scene: compare VRAM and the picture, frame times only with a base run at `-Dlss performance` |
| `skip-intro` | `VICTORY_SKIP_INTRO=1` | docs/splash.md: the 4K startup intro movie skipped. Boot time, not frame time: compare when the first world frame comes, from the log. `VICTORY_SKIP_INTRO=log` (with `-Custom`) only logs each movie |
| `ask-near` / `copy-unlocked` / `found-wide` / `wide-latch` | `VICTORY_ASK_NEAR=1` / `VICTORY_COPY_OUTSIDE_LOCK=1` / `VICTORY_FOUND_WIDE=1` / `VICTORY_WIDE_LATCH=1` | docs/revictory-ports.md, after ReVIctory 9548f07 and 3e5cb1d: CPU-side, read the submitting thread's time. Each is small (under 1 ms expected); run each against `base` several times |
| `cube-arrays` | `VICTORY_CUBE_ARRAYS=1` | docs/revictory-ports.md, after ReVIctory f60e7a7: reflection probes' cube arrays read at the right cube and face. A picture fix: compare reflections by eye. The first run translates the programs that read cube arrays again |
| `isa-exact` | `VICTORY_ISA_EXACT=1` | docs/dropped-draws.md, after ReVIctory a892756 and 9c99926: float-to-integer conversions saturate in the translation, `s_min`/`s_max`/`s_lshlN_add` set SCC as the ISA does. A picture check (things culled that should show), not a speed one. It is part of the shader cache key: run `victory shaders` and `warm` with it set first, or the first run compiles in play |
| `submit-merge` / `plan-ahead` | `VICTORY_TITLE_SUBMIT_MERGE=1` / `VICTORY_PLAN_AHEAD=1` | docs/revictory-ports.md, after ReVIctory 59143e2 and 193c2f3: the submitting thread's time. `submit-merge` should also cut the title's submissions a frame (the queue line); watch compute-driven effects for flicker. `plan-ahead` logs a "folded per copy beside" line; expect 1-3 ms |
| `sections-64` / `ds-order` / `bcpack-simd` | `VICTORY_SECTION_MB=64` / `VICTORY_DSTORAGE_ORDER=oldest` + `VICTORY_DSTORAGE_WAKE=one` / `VICTORY_BCPACK_SIMD=1` | docs/revictory-ports.md (io), after ReVIctory PR #3, f49e421 and 89a8e2b: streaming and scene loads, not the steady frame. Compare the longest frames and the count over 100 ms in a drive into a new area or a scene cut, not the median |
| `pipe-wait-100` / `city-cpu` | `VICTORY_PIPELINE_WAIT_MS=100` / `VICTORY_ASK_NEAR=1` + `VICTORY_FOUND_WIDE=1` + `VICTORY_WIDE_LATCH=1` + `VICTORY_COPY_OUTSIDE_LOCK=1` + `VICTORY_PLAN_AHEAD=1` + `VICTORY_CARD_REC=1` | docs/city-drops.md: a dense city drive. `pipe-wait-100`: frames of 150 ms or more and the "pipelines waited for by the title's threads" line; draws may pop in a frame or two later. `city-cpu`: the submitting thread's ms against draws a frame, at 8,000 draws or more. Before either, finish `victory warm`, or pipelines made in play swamp both |
| `looks-last` / `tex-burst` / `popin` | `VICTORY_LOOKS_LAST=1` / `VICTORY_TEXTURE_BURST_MS=24` / both + `ds-order` + `bcpack-simd` | docs/texture-popin.md: textures blurry after a scene change. Drive or cut into a new area several times per run. Read the queue line's "the oldest not uploaded yet written N frames ago", the "served for the first time" line's frames, and the draw.rs line of cuts and bursts; `tex-burst` costs frame time for up to 3 s after each scene change: compare frames over 50 ms, not the median. The dstorage line every 10 s gives the title's own streaming waits |
| `keep-shown-2` / `ws-title` | `VICTORY_KEEP_SHOWN=2` / `VICTORY_WORKING_SET=title` | docs/texture-popin.md. `keep-shown-2`: flicker as detail loads in; compare by eye, and read the SHOW_AFTER line's "in place of a texture shown" counts. `ws-title`: only if the "the title asks how much memory it uses" line shows askings in play |
| `keep-shown-3` / `textures-land` | `VICTORY_KEEP_SHOWN=3` / the same + `VICTORY_TEXTURES_LAND_US=2000` | docs/texture-popin.md, "The session of 21:27": flicker. Compare with `keep-shown-2` by eye while driving fast, or by `VICTORY_POP_WATCH` in a diagnostics build. Read "texture slots hurried" (ms a pass) and "submissions that waited for textures on their way" (ms each); the frame time may rise by up to 2 ms |
| `dstorage-widen` | `VICTORY_DSTORAGE_WIDEN_KB=32` | docs/texture-popin.md: scenes that load slowly from a SATA SSD. Load the same save in each run and compare `queued_ms`, `reading_workers` and `file_reads` of the 10 s dstorage lines from the first 90 s of the world. If `file_reads` shows few reads under 28 KiB, it can't help |
| `dstorage-join` | `VICTORY_DSTORAGE_JOIN_KB=128` + `VICTORY_DSTORAGE_WIDEN_KB=32` | docs/texture-popin.md: after `dstorage-widen`, on the same load. `joined` in the dstorage lines says how many reads came along; near 0 it can't help |
| `copied-keep` / `writes-elsewhere` / `bcpack-check` | `VICTORY_COPIED_KEEP=1` / `VICTORY_WRITES_ELSEWHERE=1` / `VICTORY_BCPACK_SIMD=check` | docs/texture-popin.md, "The clip of 11:12": lasting coloured blocks on clothes. Read the log lines first, then the picture; `bcpack-check` is slower on purpose |
| `first-use` | `VICTORY_FIRST_USE=1` | docs/city-drops.md, "A frame of 5.2 seconds": not a fix, it tells what long frames with many new pipelines wait for |
| `written-neutral` / `written-ready` / `slots-written` | `VICTORY_WRITTEN_NEUTRAL=1` / `=2` / `=2` with `VICTORY_STALE_TEXTURES=apart`, `VICTORY_STALE_LATER=8` and `textures-prompt` | docs/texture-popin.md, "After the first sessions with SLOT_WATCH": black materials for a frame. Add `VICTORY_SLOT_WATCH=20` and compare "showed nothing" and "the title's null view" |
| `slot-watch` | `VICTORY_SLOT_WATCH=20` | docs/texture-popin.md, "The clip of 11:33": one material of a character wrong for a frame or two. Not a fix: record the screen, then look in the log at the picture's time |
| `show-ready` / `textures-prompt` | `VICTORY_SHOW_READY=1` / the same + `VICTORY_KEEP_SHOWN=3` + `VICTORY_TEXTURES_LAND_US=2000` | docs/texture-popin.md, "The session of 11:02": flicker on clothes, foliage and background. Stand on the same spot in each run and judge by eye; the line "slots new to a texture that draws read through tables too" should move from its first number to its second |
| `ask-wide` | `VICTORY_ASK_WIDE=4` | docs/cpu3.md: the submitting thread's "asking the write watch". Read the new "the write watch's asking per frame" line first, in `base`: the switch can only cut its "the kernel ... ms". Expect 0.5-1 ms in ordinary scenes, 1-2 in the city; run it in both |
| `ask-walls` | `VICTORY_ASK_WALLS=1` | docs/macbox-ports.md: the asking line's "refused" calls should fall toward 0 and its "runs cut at a known wall" rise; the submitting thread's wait for the asking begun beside the first steps, 0.3-1 ms less in the city |
| `window-lock` | `VICTORY_WINDOW_LOCK_MB=512` | docs/window-refresh.md: the windows' refreshes (the card-buffers line's "other"). Read the "window refreshes per frame" line in `base` first: the switch only helps if its "% of the copy's pages ... out of the working set" is well above 0. Expect 2-5 ms of helper time in ordinary scenes and 5-10 in the city, about a third of that on the submitting thread; the city, where RAM runs short, matters most. Watch the PC's free RAM: 512 MB fewer for everything else |
| `refresh-sieve` | `VICTORY_REFRESH_SIEVE=1` | docs/cpu3.md "Refreshes known to copy nothing": the preparing line's "refreshes" and the new "refresh flushes on several threads per frame" line, whose "after the last piece was handed out" should fall toward "spread evenly". Expect 2-6 ms of the submitting thread in the city, under 1 ms in ordinary scenes. `=verify` once: "pieces not done exactly once" must be 0 |
| `exec-lane-guard` | `VICTORY_EXEC_LANE_GUARD=1` | docs/pr-candidates.md, upstream #301: the translator keeps the empty-EXEC skip in front of a loop that tests a value from an inactive lane (a possible GPU hang on NVIDIA). Six compute programs translate differently: look at a busy street scene for anything that changed, and watch for device removals or hangs. Part of the shader cache key: run `victory shaders` and `warm` with it set first. Not a speed check |
| `neutral-pending` | `VICTORY_NEUTRAL_PENDING=1` | docs/pr-candidates.md, upstream #336: a BC1-7 texture slot whose memory is not there yet (or let go) shows the 1x1 neutral texture rather than zeros. Aimed at green flashes on textures while a scene streams in. Drive or cut into new areas and look; no shader changes, and frame times should not move |
| `miss-depth-frame` | `VICTORY_AMBIENT_MISS_DEPTH=frame` | docs/pr-candidates.md, upstream #368: the reflections' stand-in (on with play-foxhound.ps1's `VICTORY_AMBIENT_SPECULAR=1`) reads the depth-stencil target's depth plane from the frame's table before the miss program's own place, and puts it in a readable state. Aimed at a white-blue grain on glossy floors, table tops and glass indoors. Look, don't time; also try it with `cube-arrays`, which fixes the reflection probes, a different path |
| `bvh-stub` | `VICTORY_BVH_STUB=1` | docs/upstream-083.md, upstream 467bbf6 (#418): the title's calls of the platform's structure-builder library (builds, copies, rehydrations, validations) do nothing while the builder's programs are off (the default). Aimed at "Failed to allocate upload buffer" at a scene load on a 12 GB card. Load a save and a busy scene several times; look for the once-a-run warnings (post-build information asked, a copy of a skipped build) and any missing shadows or reflections; frame times may drop a little (fewer dropped builder dispatches) |
| `pressure-relative` | `VICTORY_PRESSURE_RELATIVE=1` | docs/upstream-083.md, upstream 804431e + 5a1f779: memory pressure entered at max(3 GB, 8 % of the commit limit) of commit left or 6 % of RAM free, left at 1.5 times / 10 %; under it the texture pass gets half its budget, not a flat 64 MB. The fixed rule keeps a 32 GB PC under pressure for all of play. Upstream 0.8.3's launcher sets it on PCs over 16 GB. Compare the new once-a-minute "host memory pressure in the last 60 s" line, pop-in after scene changes, fps and the slowest tenth (more uploads with little RAM free could page) |
| `queue-snapshot` | `VICTORY_QUEUE_SNAPSHOT=1` | docs/upstream-083.md, upstream e10d6b4: the pass over textures picked by index copies the queue's entries (32 bytes each) under its lock and scans the copy without it, so the title's recording threads that queue slots wait less. Upstream 0.8.3's launcher turns it on for everyone (with KEEP_SHOWN=2, TEXTURE_STAGE_MS=24 and PRESSURE_RELATIVE: 19.9 / 17.1 to 25.1 / 18.9 fps median / slowest tenth). Compare the QUEUE_LOCK DUE hold and wait in the 5-second line, and frame times; also try `upstream-four` |
| `thin-locks` | `VICTORY_THIN_SEEN_FIRST=1`, `VICTORY_THIN_LOOKUPS=1`, `VICTORY_THIN_VIEWS=1`, `VICTORY_THIN_QUIET_WRITES=1` | docs/upstream-083.md, upstream d24e009, a53a646, 16f8d72 + 3932299, f56d6bf (all on by default upstream, no numbers given): the 8 list translators stop taking HOST_WRITTEN's lock for a texture the list has handled, answer placed-texture and alias lookups and table views from per-thread tables while nothing changed, and read per-draw flags before writing them. Aimed at THIN's 450-620 ms of CPU a frame in the city (docs/city-drops.md). Compare the THIN time and the submitting thread's waits for the lists in a busy scene; look for wrong or missing textures |
| `lock-trim` | `VICTORY_LOCK_TRIM=1` | docs/upstream-083.md, upstream 618da3c (on by default upstream, after procotos-art's RFC #413 patch 09): a DirectStorage write into title memory takes the guards' lock only when a block of its range has its PROTECTED bit, so streaming stops queueing behind the faults' and refreshes' lock. Compare the submitting thread's guard waits and frame times while a scene streams in |
| `ro-skip` | `VICTORY_GPU_RO_SKIP=1`, `VICTORY_GPU_RO_GUARD=1` | docs/upstream-083.md, upstream a22f620 + 70abcab + 20ee694 + 1cbf91b (on by default upstream since d060d17, measured there: a copy at its place refused for the card's steps about once a frame indoors, each a 13-18 ms wait for flights, gone with the skip, 0.2 ms left). Title memory the title asked for with a read-only GPU protection is cut out of what shaders are declared to write; the guard keeps one such range in 64 whole and turns the skip off for the run if the compare finds it changed (one warning). Compare the frame-rate line's "MB per frame ... left out", the submitting thread's waits for flights indoors, and look for any guard warning. `VICTORY_GPU_RO_CHECK=1` alone keeps every range whole and warns for each change |
| `refresh-min` | `VICTORY_REFRESH_MIN=1` | docs/upstream-083.md, upstream 1902202 (the refresh half of PR #367 by HDFreitas) + ffba3b7, both unswitched upstream: a copy whose pages were all copied keeps a lock-free lower bound of their stamps, so a refresh confirms "nothing new" without the copy's lock or a walk of its pages; the journal's per-page look covers 8 pages; wide refresh chunks of 128, not 32; refreshes before a write span sifted with one journal take. The author measured the submitting thread's refreshes 14-16 to 10.5-12 ms a frame (with an SSE4a change not ported). Refreshes are the submitting thread's largest cost here (docs/cpu3.md: 9.4 ms ordinary, 19.9 ms city): compare the fps line's refresh figures |
| `card-sets` | `VICTORY_CARD_SETS=1` | docs/upstream-083.md, upstream 4b1b8da (unswitched upstream): card_take and card_record test a submission's copies against the declared, made-whole and dirty lists with address sets, one look each, instead of scans (some thousands against some thousands, about 48 submissions a frame). Same lists recorded; compare the submitting thread's "card-steps planning" and card copies figures, most in the city (docs/cpu3.md: 3.8 / 6.5 ms) |
| `upstream-four` | `VICTORY_KEEP_SHOWN=2`, `VICTORY_QUEUE_SNAPSHOT=1`, `VICTORY_TEXTURE_STAGE_MS=24`, `VICTORY_PRESSURE_RELATIVE=1` | docs/upstream-083.md, upstream 2f1fb79: what upstream 0.8.3's launcher sets for everyone (PRESSURE_RELATIVE above 16 GB of RAM). Upstream, short drives on a 12 GB RTX card with 32 GB: 19.9 / 17.1 fps median / slowest tenth without, 25.1 / 18.9 with all four. Run against `base`, then against `keep-shown-2`; decide on the launcher.ini set from fps, the slowest tenth, hard faults and pop-in |
| `sweep-aside` | `VICTORY_SWEEP_ASIDE=1` | docs/upstream-083.md, "The slow minutes": the spare chunks and recycled exact copies that the once-a-second sweep drops under memory pressure go to the bury thread, and idle windows are looked for under the shared lock. Compare the "a slow sweep" lines (parts "trims under pressure", "recycled exact copies", "idle copies of title memory": 25-99 ms on the submitting thread in the log of 2026-12-02), p99 and frames over 50 ms; only worth testing with the RAM short, as it was there |
| `pressure-keep` | `VICTORY_SPARE_WARM_MB=128`, `VICTORY_LIST_UPLOAD_FLOOR=1` | docs/upstream-083.md, upstream 0c552fd and 4197d4d (on there): under memory pressure 128 MB of spare scratch chunks and the whole 64 MB pool of list upload buffers are kept instead of none and 16 MB, so they are not made anew each second. Up to 176 MB more RAM. Read the "memory pressure's trims" line (buffers made, chunks let go) in both, and frame times |
| `pressure-all` | the two above and `VICTORY_PRESSURE_RELATIVE=1` | docs/upstream-083.md: all of the memory-pressure switches together. `PRESSURE_RELATIVE` alone does not end the pressure of this PC's slow minutes (it enters under 1.9 GB free, and they had 1.0-2.5) |
| `partly-clamp` | `VICTORY_PARTLY_CLAMP=1` | docs/upstream-083.md, upstream 8c21d06 + c39afc2 (on there): while a placed texture's detailed levels have not streamed in, its views begin at the first level that is all there: blurred, then sharp, instead of black or garbage, then right. A picture fix: drive fast into a new area and look at near surfaces. The line "textures not all mapped yet that were shown from their first whole level" says whether it acts |
| `stale-apart` | `VICTORY_STALE_TEXTURES=apart` | docs/upstream-083.md, upstream 6cc71c6 (the default there): a new view of a small texture makes another's slot null only where the two overlap, not where they merely share a 4 KiB block. Read base's line "slots with a newer view written beside theirs" first: at 0 the switch does nothing. Else look for flat wrong colours, and at "slots made stale" and the texture pass's time |
| `flip-requeue` | `VICTORY_FLIP_REQUEUE=1` | docs/upstream-083.md, upstream 771655c (on there): a texture slot whose memory was unmapped just as its upload ended is queued again, instead of keeping the gray stand-in until the title writes it again. Read base's "slots whose memory was away when their upload had run" first: at 0 it does nothing. Else look for objects that stay gray |
| `neutral-alpha` | `VICTORY_NEUTRAL_ALPHA=127` | docs/upstream-083.md, upstream 710c7f3 (on there): leaves, fences and wires whose texture is not there yet are discarded by their alpha test, not drawn as gray or stippled sheets. A picture fix with no cost: look at foliage while driving |
| `neutral-kinds` | the above, `VICTORY_NEUTRAL_ALL_KINDS=1`, `VICTORY_GONE_NEUTRAL=1` | docs/upstream-083.md, upstream f50668f (on there): 1D, 3D and cube textures that are not there yet read gray instead of black, and so does a slot whose memory was streamed out, which is also served first when it comes back. Look for black flashes in reflections and on surfaces you return to; the "gray stand-ins" line counts each |
| `streaming-fixes` | the five texture fixes above together | docs/upstream-083.md: `partly-clamp`, `stale-apart`, `flip-requeue` and `neutral-kinds` at once, which is how upstream 0.8.3 runs. Test this first; split it only if something looks wrong |
| `file-buffered` | `VICTORY_FILE_BUFFERED=1` | docs/upstream-083.md, upstream 9bdf3f9 (on there): the title's small unbuffered reads at loading served by the file cache. Compare the time from start to the world (not the frame times), and the "title ReadFile" lines' microseconds a call. Restart the PC or alternate the order: the second run finds the files cached either way. It is also the black start screen (docs/splash.md, stage A): 31-51 s off, 6-11 s in the one run with it |
| `dstorage-same` | `VICTORY_DSTORAGE_SAME=1` | docs/upstream-083.md, upstream 0433dc9, ad49c2d, d406463 (off there too): the "repeats into a destination" line says how many reads and MB were skipped and what the hashing cost; `busy_workers`, window refreshes and texture uploads should fall. Watch for a texture or model with wrong contents, which would mean a skip that should not have been |
| `read-stats` | `VICTORY_READ_STATS=1` | docs/macbox-ports.md, after macbox-gdk's `MACBOX_READ_STATS`: not a speed-up but the list of the files the drive's time goes to ("read stats:" lines every 30 s). One run of a load is enough; its cost is a lock per read |
| `ds-scratch` | `VICTORY_DSTORAGE_SCRATCH_MB=128` | docs/macbox-ports.md, after macbox-gdk's request buffers: compare `busy_workers` minus `reading_workers` and `bcpack_workers` of the 10 s dstorage lines in a load; the "request buffers" line says how many were reused and how many MB were made new. Under 5 % is noise |
| `ds-workers-32` | `VICTORY_DSTORAGE_WORKERS=32` | docs/macbox-ports.md: twice the reads in flight (a SATA drive queues 32). Compare `queued_ms`, `reading_workers` and `file_reads` of a load with `base`; both with `VICTORY_DSTORAGE_WIDEN_KB=32` as the launcher has it |

Every run also gets `VICTORY_BENCHMARK=1`, so every frame's time is logged. To add a preset, add one line to
the `$presets` table at the top of `scripts\ab-test.ps1`.

## Reading the table

The first variant is the one compared with. Each other column shows its value and the change against the
first: **better**, **WORSE**, or **noise** when the change is under 5 %. A change with no "better" or "worse"
is a counter to read, not to rank.

| Row | What it means |
|---|---|
| frames measured, minutes measured | How much was counted, warm-up left out. Under a minute per variant is too little |
| frame time median, ms | The typical frame. 33.3 ms is the game's 30 fps target. **The main number** |
| frame time mean, ms | The average. Higher than the median when there are hitches |
| frame time p95 / p99, ms | The slowest 5 % / 1 % of frames start here. These are what you feel as stutter |
| frames over 50 / 100 ms per minute | Visible hitches, and bad ones, per minute |
| fps (frame-rate line) | Frames a second, from the log line every 5 seconds |
| draws per frame | How heavy the scenes were. Very different numbers mean the runs played different scenes |
| submitting thread, ms/frame | The time of the one thread that limits the frame rate (README). The split and #404 aim at it |
| preparing / copies / on the GPU | The frame line's split: CPU preparing, of it copies, and waiting for the card |
| submit cpu (benchmark) | The same thread's time as the benchmark line counts it |
| preludes by submitting / sending thread | `VICTORY_PREP_SPLIT`: the work should move from the first to the second |
| sending thread worked; waits for the sending thread | The second thread's load. If the waits grow by what the first thread lost, nothing was won |
| VRAM in use (mean, peak); VRAM budget | The card's memory. Close to the budget means textures can start to wait |
| shared memory, process commit, commit left | PC memory. "Commit left" near zero means a crash is near (page file, CLAUDE.md step 4) |
| placed reads rows | `VICTORY_PLACED_READS` counters (docs/placed-reads.md, "Reading the counters") |
| placed safe rows | `VICTORY_PLACED_SAFE`: submissions refused by its guards and waits for another host copy, per frame (docs/placed-reads.md, "Reading the counters") |
| small card copies; card sides taken+recorded; MB sent up | `VICTORY_CARD_BUFFERS_MIN_KB` counters (docs/card-buffers.md, "Counters") |
| run-to-run spread of median, % | How much one variant's runs differed from each other. If it's bigger than the difference between variants, run more |

Under the table, one line per variant lists what changed beyond noise.

## Keep or drop

Keep a switch (it's worth turning on) when **all** of these hold:

1. The **median** or the **p99** frame time is better beyond noise, and neither one is WORSE.
2. Frames over 50 ms per minute aren't WORSE.
3. The run-to-run spread is smaller than the gain. If it isn't, run `-Repeat 2` again before you decide.
4. You saw nothing wrong on screen: textures, shadows, skin, water, flicker, no crash ("ENDED EARLY" in the run
   list means the game closed by itself).

Drop it when the frame times are WORSE, or when anything looks wrong on screen, whatever the numbers say.
When everything is noise, the switch doesn't matter on your PC: leave it at its default.

Write the result down (date, PC, route, the table) in docs/findings.md or the switch's own doc, so the next person
doesn't have to measure it again.

## Limits

- The kit can't load your save or play the route. You do that, and how alike your runs are decides how much
  the table is worth.
- The game is closed by ending its process (as the launcher does), not through its menu. Don't let a run end in
  the middle of a save.
- Changing switches can make the first start of a variant translate shaders. The preparing step before the first
  run handles that. If a run still stutters at the start, raise `-Warmup`.
- `memory-map` is for reading memory, not frame times: its books and walks cost time themselves. Run it on its
  own and read the "commit books" lines (docs/memory-commit.md).
- For switch pairs that can change while the game runs, a diagnostics build also has `VICTORY_AB` (crates/victory-gpu/src/ab.rs): it
  flips switches every few seconds within one run, which removes the run-to-run scene differences.
