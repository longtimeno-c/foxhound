# Textures blurry after a scene change (2026-12-02)

On the RTX 4070 12 GB / Ryzen 7 5700X3D / 32 GB PC (game on a SATA SSD, page file on a hard disk), every new
scene first shows coarse textures, which then sharpen. All 88,576 pipelines were compiled before the launch
(`prepare.log`), so pipelines are not the cause. This note follows a texture's detail from the title asking for
it to the picture. It uses two logs: the run of 06:13:42 (the world from 06:17:50, DLSS Performance) and the run
of 02:01:37 (12 minutes of play). Both used the launcher's switches.

In short: **the layer's own queue adds about 2 frames on average, and up to 45 frames (about 2 s) while a scene
streams in.** Most of that comes from two limits in the pass over textures picked by index. Both are addressed
below by switches. The title's own streaming (DirectStorage reads and BCPack unpacking) could not be timed from
these logs: its summary line was at debug level. It is now an info line, and the session of 21:27 the same day gave
those numbers: **while a scene loads, the game's drive is the limit** ("The session of 21:27" below).

## The path a texture's detail takes

1. **The title streams the texture in.** It asks DirectStorage for the higher mip levels. Our workers
   (`victory-hle` `dstorage.rs`, 16 threads below normal priority) read the file and unpack BCPack or zlib into
   the title's physical pages, then write the status entry the title polls once a frame. The title then writes a
   new view, or the runtime reports pages mapped or written under an existing view.
2. **Our queue makes the slot due** (`descriptor/host.rs` `TextureQueue`).
3. **The pass over textures picked by index** (`draw.rs` `heap_textures`) takes up to 4,096 due slots, uploads
   the new ones (to the copy queue ahead, `VICTORY_UPLOAD_AHEAD`) and looks again at old ones. It stops at its
   time.
4. **The slot shows the new texture** once its upload has run (`VICTORY_SHOW_AFTER`).

## What the logs show, step by step

### Steps 3-4: our queue and pass

| | 06:13 run (world 2.5 min) | 02:01 run (world 11 min) |
|---|---|---|
| textures served for the first time | 378,351 | 1,420,733 |
| frames after they were due, mean / most | 2.2 / 45 | 1.9 / 46 |
| textures in 5-second windows averaging 3 frames late or more | 106,557 (28 %) | 258,157 (18 %) |
| "the oldest not uploaded yet written N frames ago", p50 / p90 / most | 0 / 9 / 363 | 1 / 10 / 11,017 (one stale slot) |
| passes stopped at their time / at their bytes | 2,463 / 0 | 8,895 / 1 |
| slots held back for room | 0 | 0 |
| pass time, frame + early runs, per 5 s | 0.99 s | 0.86 s |
| of the slots the pass took: looks again that found the texture unchanged | 37 % | 41 % |
| uploads ahead of the lists: from asking to there | 0.4-1.9 ms | |
| slots shown after their upload: frames after asking | 0.35-0.82 (3 at most) | |

When a scene streams in, the pass hits its time limit almost every frame. The launcher sets
`VICTORY_TEXSPK_PASS_MS=8`, so a frame's runs share 8 ms. In those stretches the 5-second lines show 100-230
passes stopped at their time, and the first-served lateness climbs from under 1 frame to 6-9 frames on average
(06:18:48-06:19:20: 6.6, 3.6, 3.6, 8.6, 6.3, 5.5, 6.1; at most 45). The upload itself is quick (under 2 ms), and so
is showing the slot afterwards (under 1 frame).

**The cut at 4,096 slots works against `VICTORY_FRESH_FIRST`.** `Due::ordered` puts every slot looked at before
ahead of the fresh ones, then cuts the list. After a scene change the queue held 5,082-8,784 slots due at once
(06:18:59, 06:19:04, 06:19:14; 02:06:24, 02:10:45, 02:11:28-02:11:49, 02:15:35), next to 4,000-17,000 looks
again waiting. A take could then be all looks again with no fresh slot in it. The pass spent its 8 ms on 48 KiB
fingerprints of unchanged textures, and `VICTORY_FRESH_FIRST`, which only reorders within the cut, did nothing.
The queue line's "oldest not uploaded yet" reached 363 frames (06:19:04, about 17 s at 21 fps) during such a
stretch.

### "Prefetch limited by host memory pressure"

The layer declared host memory pressure at 06:19:02 (2,983 MB of RAM free) and stayed under it to the end of
the run. The 02:01 run was under pressure from 02:06:01 to 02:13:31 and again from 02:15:13. The rule is 3 GB of
RAM free or less (`residency::next_pressure`); commit was not short (8.9-17 GB left). Pressure:

- caps the pass's bytes at 64 MB a frame (`residency::prefetch_limit`). This **never bound**: 0 and 1 passes
  stopped at their bytes, against 20-46 MB a frame actually uploaded;
- keeps the frame's time cap from growing (`texspk_cap_ms`). On a 12 GB card it would not grow anyway, and the
  catch-up is off (`VICTORY_TEXTURE_CATCHUP=0`);
- keeps only one spare staging block.

So throttling under pressure is not what delays textures. The low RAM itself may be: 20 GB of the process was in
memory and the page file is on a hard disk. The third session's samples show 0.5-1.5 GB of RAM available for
minutes (`sessions\20261202-third-play\samples.csv`).

### "A texture already on the card brought up to date although no room"

There were 13,000 such updates in the 06:13 run and 279,000 in the 02:01 run. This line is not a delay. With
`VICTORY_REUPLOAD_WHEN_FULL` on (the default), a texture that already has its host copy is still updated while
the card is past its line. The card had no room in 2 of 75 ten-second windows (06:18:18-06:18:28) and in 31 of
177 (02:01 run). In those windows new textures went to the PC's memory (10,000, 1 GB), where they show at full
detail but are sampled over the bus. "Held back for room" was 0 in every line.

### The launcher's "Texture loading" setting

It applies. "Auto (all detail)" passes `VICTORY_LEVELS_ON_DEMAND=0`, and the log's switch line shows it. With
that, every level a view shows is uploaded (`VICTORY_HELD_LEVELS` whole). "Detail on demand" would make the
picture blurrier, not sharper.

### Steps 1-2: the title's own streaming

This part is not in the logs. The DirectStorage summary (requests, MB/s, busy workers, BCPack MB and
worker-seconds, reads waiting) was a `debug!` line, and the launcher logs at `info`. What the logs do show:

- **BCPack.** About 200 million BCPack block references a minute while the world streams (06:19:45:
  94 M + 107 M). At 16 bytes a block that is about 50 MB/s of unpacked texture. ReVIctory measured one thread
  at 141-244 MB/s, so that is about a third of one worker.
- **The disk.** This note first said it was not the limit, because E: (the SATA SSD) read 0-100 MB/s, mostly under
  10 MB/s, in the third session's samples. That was wrong: a drive can be fully busy at a few MB/s when the reads are
  small ("The session of 21:27" below).
- **The CPU.** It is busy: 10-11 of the 16 threads in the third session. The workers run below normal priority,
  so a read waits for a free core.
- **Frame rate.** The title polls its status entries once a frame. In the stretches that stream it ran at 10-22
  fps, which slows its streaming to a third or two thirds of the console's pace.
- **Settings in this run.** It did not use the io port's switches (`VICTORY_DSTORAGE_ORDER=oldest`,
  `VICTORY_DSTORAGE_WAKE=one`, `VICTORY_BCPACK_SIMD=1`, docs/revictory-ports.md). launcher.ini gained them at
  06:19:53, after the launch.

**New, in every build:** the dstorage summary is now an `info` line every 10 s while reads complete. It gives
requests, MB/s, busy and reading workers, BCPack MB and worker share, reads waiting, and two new figures:
`queued_ms` (from the title's submit to a worker starting the read, mean and most) and `done_ms` (to the read's
end). If `queued_ms` runs to tens of milliseconds while a scene loads, the workers' priority or count is the next
thing to try (`VICTORY_DSTORAGE_PRIORITY=0`, which already exists). If both stay small, the wait is the title's
own pacing, which the layer cannot change.

## Flicker while detail arrives (session 5, 06:23:16)

In session 5 the user saw a lot of texture flicker as things loaded in. That run had
`VICTORY_TITLE_SUBMIT_MERGE` and `VICTORY_WINDOW_TAILS` removed and the io port's streaming switches added. The log
was checked against each suspect:

- **`VICTORY_SHOW_AFTER` / `VICTORY_SHOW_NEW_LATER`: the neutral stand-in.** A slot written with a new texture
  shows a 1x1 gray texture until the new texture's upload has run. The one exception is when the old texture can
  be kept (`VICTORY_KEEP_SHOWN`, default 1: the same kind placed elsewhere, or the same texture in another size).
  It happened **235,158 times** in session 5's two minutes of world, for 1.06 frames on average and 3 at most
  (06:13 run: 199,385). The "written with another" line gives the kinds of rewrite. Of the slots that showed a
  texture, 514,620 were rewritten with a view of another dimension, 8,845 with another texture of the same
  dimension (`Kin::Other`, kept only at `VICTORY_KEEP_SHOWN=2`), and 56,535 kept what they showed. A texture
  that turns gray for a frame and back is flicker. **This is the likeliest cause.** The line does not yet say
  how many stand-ins replaced a texture the slot was showing rather than an empty slot. The SHOW_AFTER line now
  adds that, and how many of those `VICTORY_KEEP_SHOWN=2` would have kept.
- **`VICTORY_TEXTURE_NO_WAIT=1`.** Its risk is an upload filled from pages that are not all there. Its line
  shows 6.7 reads a frame through the kernel and **0.0** left for the next refresh or filled from part of the
  pages. Every such read had all its pages, so it is not the flicker.
- **`VICTORY_FRESH_FIRST=1`.** It only reorders the slots within a pass. Nothing is shown before its upload, so
  it cannot flicker. It delays the looks again, so a texture the title changes after its upload changes later.
  That is a one-time pop, not a flicker.
- **Slots made stale by a newer view of the same memory.** 54,000 in the 06:13 run. They are correct: the
  memory now holds another texture.

Preset `keep-shown-2` (`VICTORY_KEEP_SHOWN=2`, an existing switch) keeps showing the old texture of the same
dimension instead of gray until the new one is uploaded. Read the new counts first. If most stand-ins replace a
texture shown and the same-dimension share is large, it removes most of the flicker. If they replace views of
another dimension, keeping is not safe (a shader would read the wrong kind of view), and the remaining fix is a
stand-in per dimension, not gray.

## What the title is told of its memory

`XMemGetWorkingSetStatistics` tells the title the whole process's commit as its own use. The title asked once
in each of the three runs, 10 s after the start (9.1-9.2 GB against a limit of 13.8 GB, so under it). The line
was printed only at the 1st and every 1,024th asking, so up to 1,023 later askings would not show. If the title
asks again in play, it is told 21-27 GB against 13.8 GB, which a streaming budget would read as far over the
limit. Two changes:

- The line is now printed at the 1st, 2nd, 4th, 8th and so on asking, so a run shows whether the title asks in
  play.
- `VICTORY_WORKING_SET=title` (off) tells the title its own memory: what its `XMemVirtualAlloc` allocations
  commit, its physical pages, and `XMemAllocDefault`'s heap (the books the RAM line already keeps). Preset
  `ws-title`.

Turn it on only if the line shows the title asking in play: an asking at boot alone cannot hold detail back.

## The session of 21:27 (2026-12-02): slow load-in and flicker, separately

Log `foxhound-20261202-212754.log`, 25 minutes, with `KEEP_SHOWN=2`, `SHOW_AFTER=1`, `SHOW_NEW_LATER=1`,
`UPLOAD_AHEAD=1`, `LOOKS_LAST=1`, DLSS Performance and Frame Generation. "Very poor textures and a lot of flicker.
Every new scene looks awful, then loads in."

### Slow load-in: the drive (proven)

While the world loaded (21:31:49-21:32:59) 14-16 of the 16 DirectStorage workers were inside file reads at any
moment. They completed 863-1,832 reads a second, so a read took 9-18 ms, and a request waited 0.6-2.1 s on average
(6.4 s at most) for a worker. Unpacking used 0.05-1.6 workers, and no read waited for staging memory. The later
scene changes look the same on a smaller scale (21:33:51, 21:39:42, 21:49:45, 21:52:26). Between them `queued_ms` was
1-50 with 1-3 workers busy, and our own queue served a slot 0.3-1.3 frames after it was due.

E: is a WD Green 240 GB, a SATA drive without memory of its own. Measured read-only over the title's own files, 16
readers at random places (other work ran on the PC, so take the numbers as +-10 %):

| Read size | Reads/s | MB/s | Average ms |
|---|---|---|---|
| 4 KiB | 470-500 | 2 | 32 |
| 16 KiB | 430-440 | 7 | 36 |
| 24 KiB | 409 | 10 | 39 |
| 28 KiB | 3,823 | 110 | 4.2 |
| 32 KiB | 3,450-3,500 | 115 | 4.5 |
| 64 KiB | 2,200-2,240 | 145 | 7.1 |
| 128 KiB | 1,620-1,640 | 213 | 9.8 |
| 256 KiB | 700-740 | 184-193 | 22 |
| 1 MiB, 4 readers | 281 | 295 | 14 |

Reads through the file cache, with the random-access hint and past the cache gave the same speeds. The fall under
28 KiB shows when small reads are most of them. Mixed with 64 KiB reads, 8 KiB ones cost nothing up to 85 % of the
mix, 16 KiB ones halve it at 75 %, and 24 KiB ones cut it to a third:

| Mix (the rest 64 KiB) | Reads/s as they are | The small ones widened to whole 32 KiB |
|---|---|---|
| 8 KiB, 20 % | 2,569 | 2,388 |
| 8 KiB, 45 % | 3,187-3,316 | 2,652 |
| 8 KiB, 95 % | 1,063 | 3,492 |
| 16 KiB, 75 % | 1,558 | 3,193 |
| 12 KiB, all | 467 | 3,590 |

So `VICTORY_DSTORAGE_WIDEN_KB=32` can give 2-8 times the reads where small ones dominate, and costs 7-17 % where they
don't. Which of the two the title's loads are is **not known**: the log had no read sizes. A request gave about
60-75 KB after unpacking, so it read less than that from the file, and the drive gives 2,200 and more reads a second of
64 KiB. 863-1,832 points to many small ones. The 10 s dstorage line now ends with `file_reads`: reads, MB and ms each, under 28 KiB / under 128 KiB /
larger. The times count from a worker's start of the read, so with all workers busy they include the drive's queue.

No switch makes this drive a fast one. The certain fix is another drive for the game's files: an NVMe drive, or a SATA
one with memory of its own.

### Flicker: slots written after the frame's pass (strongly supported, not proven by a picture)

The pass that uploads picked textures runs once a frame, at the first list that needs the heap. A slot written after
it shows something else until the next frame's. Over 20 minutes about 750,000 slots were shown late, 0.97-1.24 frames
on average and 3 at most. Meanwhile 815,000 showed the gray texture. With `KEEP_SHOWN=2`, 176,000 went on showing an
*unrelated* texture of the same dimension, and 459,000 one of the same kind from elsewhere. So 2 trades gray flashes
for wrong-picture flashes. The upload itself takes only 1.0-2.2 ms. At 14-27 rendered fps one late frame lasts
40-70 ms, and Frame Generation blends it into its neighbour.

Other things in the same log that can flicker:

- 308,000 slots made stale by a newer view of the same memory (`VICTORY_STALE_TEXTURES=apart`, docs/upstream-083.md).
- 112 textures whose bytes changed after their upload (`VICTORY_RECHECK_SHOWN=1`, docs/vram-textures.md).
- Frame Generation at 14-27 rendered fps: 458 "Frame rate over 100.00ms" warnings from Streamline, and 14 frames
  without depth or motion tags between 21:48:21 and 21:51:11.

Cleared: partial fills by `TEXTURE_NO_WAIT` (none), dropped draws, DLSS itself (no failures), DirectStorage writes
under uploaded textures (none).

**New:**

- `VICTORY_KEEP_SHOWN=3` (after SandBar 77d3cbc3f by trustno1-coder): keeps what 2 keeps, and the next draw that picks
  from the heap runs the pass again for slots written since, at most `VICTORY_HURRY_PASSES` (4) times a frame.
- `VICTORY_TEXTURES_LAND_US=2000` (after ReVIctory 0a8f734c3 by zeex64): before a submission goes to the card, uploads
  on their way are waited for, 2 ms a frame at most.

Together a slot written before a draw is recorded should show its texture in the same frame, if its upload went
ahead on the copy queue; see the next section for how many that are. Cost: up to 2 ms of the
sending thread, and the passes' time on the recording threads ("texture slots hurried" and "submissions that waited
for textures" lines, every 1,000). A picture-level proof needs the diagnostics build: `VICTORY_POP_WATCH=<from>-<to>`
(seconds) counts one-frame changes; compare `keep-shown-2` with `textures-land`.

Looked at and left: ReVIctory's `VICTORY_SHOW_KNOWN` (needs its streamed-page stamps) and `VICTORY_TEXTURES_AT_ONCE`
(needs its texture pass on a thread of its own); upstream #500 (a partial upload forgets the whole upload's
fingerprint: right, but this log has no such uploads).

## The session of 11:02 (2026-12-03): flicker with the drive nearly idle

Log `foxhound-20261203-110241.log`, build b74ef8b, Frame Generation off (the log says so). Clothes, foliage and
background textures flickered at about 11:06:30-11:06:50, with 0.7-0.9 workers reading, requests waiting 12-20 ms and
1.4 GB of room on the card. So the drive does not explain it.

**Found in the code and the counters: textures that are ready are hidden too.** A slot given a texture that has a
staging buffer (draws read it through tables) is shown only after the pass's list has run, though nothing is uploaded.
The gray texture, or the one shown before, stands there for about a frame. In 5 s:

| | 11:05:13-18 (30 fps) | 11:06:35-40 (25 fps) |
|---|---|---|
| slots the pass found with such a texture | 16,170 | 11,988 |
| uploaded ahead / in the pass's list | 150 / 478 | 1,248 / 1,611 |
| the same as their host copy | 192 | 1,912 |
| slots shown after the list | 11,191 | 6,209 |

In the first window at most 670 of the 11,191 can belong to the other rows, so about 70 slots a frame were hidden for
nothing. **Not known:** whether a shader picks these slots by their index. If only draws read them through tables, the
gray was never seen, as those take their views from slots of their own.

`VICTORY_SHOW_READY=1` (ours, off) shows them at once. A line every 5 s counts both kinds in every build ("slots new to
a texture that draws read through tables too").

The candidates, with what speaks for and against each:

| Candidate | For | Against | So |
|---|---|---|---|
| slots shown late (gray, or another texture with `KEEP_SHOWN=2`) | 70 hidden slots a frame; 13 a frame go on showing another texture; foliage loses its leaves under an alpha of a half; scattered over the picture | the window flickered no more by these counts than 11:05:13-18, of which nothing was said | likely, unproven |
| fine shimmer of DLSS Performance (1280x720 to 2560x1440) | foliage, clothes and far textures are where it shows; frames of 40-70 ms give it little history | no counter speaks for it. The 3 % of upscalings without jitter are the one zero entry of a 32-entry sequence, not a fault; no upscaling failed. DLSS gets no reactive mask (`reactive=false`) | open, cheap to tell apart |
| textures changed after their upload | 88 lines in 5 minutes | 35 of them one slot; far too few | a small fault of its own |
| stale small textures (`STALE_TEXTURES=apart`) | 308,000 the night before | 54 in all in this run | fixed, and not the cause |
| `GPU_RO_SKIP`, `REFRESH_MIN`, `CARD_SETS`, `THIN_*` | new in this run | it flickered the night before without them; stale buffers move geometry rather than swap textures | unlikely; not excluded |

**What `KEEP_SHOWN=3` and `TEXTURES_LAND_US` would cover:** only slots whose upload goes ahead, 1,248 of the 2,859
uploads above (44 %), and none of the ready ones. Uploads in the pass's list still show a frame late. Run them together
with `SHOW_READY` (preset `textures-prompt`).

**Telling them apart, cheapest first:**

1. With the installed build: stand still where it flickers and change only DLSS in the launcher (off, or Quality).
   Gone or clearly finer: the upscaler. The same: the texture path. No risk, two launches.
2. With a new build: `base` against `show-ready` on the same spot, then `textures-prompt`.

`VICTORY_SHOW_AFTER=0` would also test the late slots without a new build, but it is there against losses of the
device (page faults in textures shown while they were made), so don't.

### The clip of 11:12: two faults, neither of them shimmer

A clip of the same run (11:12:41-11:13:28, about 20 fps, a dock seen through binoculars) shows two faults. Only
selected frames were looked at, and no fix below has been compiled or run yet.

**A. Foliage gone for one frame** (11:12:55). Trees at the left vanish for exactly one recorded frame and the bright
background shows; the frames 50 ms before and after are normal.

| Candidate | For | Against |
|---|---|---|
| the gray stand-in, cut out by its alpha (best supported, not proven) | `VICTORY_NEUTRAL_ALPHA=127` was on: an alpha test at a half discards such a surface, so leaves vanish rather than turn gray. A slot shown late is wrong for one frame, then right. 4,610 and 4,060 slots were given gray in the two 5 s around it, with 610 and 3,332 textures uploaded: in the first, most hid textures on the card already | nothing ties one of those slots to these trees; about 40 a frame go gray all the time and most are probably seen by no shader |
| a draw left out | would look the same | the log's only drops then are those left out on purpose, 0 for a pipeline being made. These are averages of 5 s: a single draw would not show |
| a level of detail or instance data wrong for a frame | would look the same; the camera was panning | no counter speaks for it. `GPU_RO_GUARD` checked 2,566 ranges and never tripped |

To tell them apart in the installed build: take `VICTORY_NEUTRAL_ALPHA=127` out (the stand-in's alpha is then 128 and
passes a test at a half) and pan over the same trees. **Gray or stippled sheets for a frame:** the stand-in. **Still a
hole:** a draw, or its data. The fix if it is the stand-in is `VICTORY_SHOW_READY=1` (preset `show-ready`), with
`KEEP_SHOWN=3` and `TEXTURES_LAND_US` for slots whose upload is still on its way (`textures-prompt`).
`VICTORY_POP_WATCH` finds such frames by itself, but only in a diagnostics build.

**B. Coloured blocks on one character's trousers, for as long as they were looked at.** They stick to the cloth, denim
shows between them, and the other clothes are right. So the texture's bytes are wrong, not late.

| Candidate | For | Against |
|---|---|---|
| title memory uploaded over a baked texture (best supported, not proven) | The title bakes clothes on the card and copies the result into a block-compressed texture, whose title memory holds other textures' bytes. An upload after that copy leaves exactly this, for good. The code allows it: lists are translated side by side (`THIN`), so one translated before the copy was known of and submitted after it carries an upload of the old bytes (`PRELUDE_UPLOADS`), and one on the copy queue waits for no list (`UPLOAD_AHEAD`). Bakes ran at 11:12:32-34, as the scene began, and at 11:12:45 and :47. Others describe blocks of coloured noise baked into clothes in some launches only (issues #17 and #362) | nothing counted it in this build. `THIN_BAKE=2`, which is on, closes the race of the bake's *sources*, not this one of its result |
| a source of the bake was wrong | at 11:12:32 one bake of 13 sources found 4 slots showing another view, the most of any bake | they were brought up to date before the bake, and no source failed in the whole run |
| title memory written unnoticed | all 167 textures found changed "with nothing to tell of it" had pages shown at other addresses. Writes of the runtime's are told at one address only. One of 352,256 bytes was found changed 14 times from 11:12:34 to 11:12:50. After the fifth look again nothing finds a change | whether one of them is the trousers is not known; those found were uploaded again |
| the AVX2 BCPack decoder (`BCPACK_SIMD=1`) | a wrong block decodes to such colours; it was compared with the default decoder on made-up streams only | would hit the same textures in every run, and many of them |
| `STALE_TEXTURES=apart`, `PARTLY_CLAMP=1`, `TEXTURE_NO_WAIT=1` | change which bytes a slot shows | 222 textures clamped in the whole run, no fill of one in part. `apart` left 45,036 slots alone that the default rule makes stale, but only where the newer view does not lie over them |

To tell them apart in the installed build, one step at a time, at the same scene:

1. Start it again with nothing changed. The same trousers again point to the decoder, a format or the shader; clean
   ones to a race, and then every test below needs several launches (3 in 18 were bad in issue #17).
2. If the same: without `VICTORY_BCPACK_SIMD`.
3. If not the same: `VICTORY_THIN=0` (slow) translates lists at the title's calls and closes the race of the first row.
   Cheaper and nearly as telling: without `VICTORY_PRELUDE_UPLOADS` and `VICTORY_UPLOAD_AHEAD`.
4. `VICTORY_RECHECK_SHOWN=1` for the third row: blocks that go away after up to 400 frames were a change found late.

What the new code adds (all off by default):

- `VICTORY_COPIED_KEEP=1`: an upload of a texture another list copied into before is left out, and a copy waits for an
  upload on the copy queue. Every build warns when either case comes up ("an upload of title memory comes after ...",
  "a list copies into a texture on the card whose first upload is still on its way"). **No such line in a run with the
  blocks clears this candidate.**
- `VICTORY_WRITES_ELSEWHERE=1`: the runtime's writes are told at every address that shows the pages.
- `VICTORY_BCPACK_SIMD=check`: both decoders, compared; the title gets the default one's bytes.

### The clip of 11:33: one material of a character wrong for one or two pictures

A second clip of the same run (11:33:12-56, 18 fps). The character stands fully shown, then at 11:33:53-55 hard-edged
dark patches lie on his neck, shoulder and arm for one or two pictures, are gone, come back twice, and once the white
vest is solid black inside its trim for two. Everything else is right. The three times the patches have the same
shape. Nothing in the log belongs to these pictures: no warning, no bake, no "changed after its upload".

**What the code can show in such a slot** (read in `descriptor/host.rs`; which of it happened is not known):

| A slot written with a texture shows until that one is made | When |
|---|---|
| **nothing, so black** (a null view reads as zeros) | from the write until the next texture pass, if it showed nothing that stays: nothing, gray, a buffer, or a texture of another dimension. Also a slot found stale, as another texture was placed over its memory (1,259 in this run, see "After the first sessions"), and a slot that keeps the title's own null view (`KEEP_SHOWN=2` and 3) |
| **gray** | from that pass until the upload has run |
| **the texture it showed before** | all that time, with `KEEP_SHOWN=2` for any texture of the same dimension, with 1 for one of the same description elsewhere or another size |

So black does not come from the gray stand-in, and `NEUTRAL_ALPHA` and `NEUTRAL_ALL_KINDS` do not touch it.
`VICTORY_NEUTRAL_PENDING=1`, which was off, makes it gray for block-compressed textures in stale slots and for texture
objects that wait, but **not** for a placed texture just written, which nearly all of these are.

The texture shown before can also change under the slot. A host copy belongs to a place in title memory and a
description, not to a texture. When the title puts another texture of the same size and format there, that copy is
filled anew, and every slot that still keeps it shows the newcomer. That holds for 1 and 2, and 1,050,000 of this run's
rewrites were of this kind ("of the same kind elsewhere").

| Candidate | For | Against |
|---|---|---|
| a slot keeping an unrelated texture (best supported for the patches) | `KEEP_SHOWN=2` kept 1.6 million; a frame or two long, as here; hard edges that follow the body's surface, as another texture on its coordinates gives | the same shape three times wants the same old texture three times, or a slot of few users |
| a slot showing nothing (best supported for the vest) | solid black, for as long; the trim is another material | a null normal or roughness map would look black too, so which texture is open |
| slots rewritten for a texture that is on the card (`SHOW_READY`'s case) | this is *why* a texture long shown can be away: the title writes it into another slot | this build did not count them apart; the line "slots new to a texture" does since `SHOW_READY` |
| buffers or constants of the material | one material at a time, and the right picture after. The ignored test `each_submission_reads_its_own_copy_in_pc_memory` shows that of three submissions prepared ahead the first two read the third's bytes, where the host copy is in the PC's memory. It fails the same on b74ef8b, before these changes | with `CARD_BUFFERS_MIN_KB=64` nearly all copies are on the card, where the same test passes. Nothing was counted |

**Is `KEEP_SHOWN=2` worse than 0 or 1?** Not more often wrong, but wrong in another way. The same slots are away for the
same time with each. With 0 all of them are black and then gray; with 1 the unrelated ones are. With 2 they show a
picture that is another's: less visible where the two are alike (the same cloth in another size), worse where they
are not, and it is the only one of the three that puts an unrelated texture on a body. `KEEP_SHOWN=1` would turn such
patches black or gray, not away.

**Would the new switches cover it?** `SHOW_READY=1` closes the part after the pass for textures with a staging buffer
that are on the card. It does not close the part between the write and the pass, where the slot is black or keeps the
old. `KEEP_SHOWN=3` runs the pass again before the next draw, which closes that part for both. Together they cover a
texture that is on the card; `TEXTURES_LAND_US` covers one whose upload is on its way, as far as it lands in time. The
cases left: the new texture needs a list's upload (not its first), the fifth hurried pass of a frame, a texture made
in the last second, and anything from buffers. See the next section for what to run.

**To name the slot:** `VICTORY_SLOT_WATCH=20` (off; preset `slot-watch`). Every 5 s it counts the slots away, apart by
whether their texture was on the card, and what they showed: nothing, gray, the texture before, and how often that one
was filled anew. Up to 20 a second of 256 texels and more get a line with both textures' sizes, formats and
addresses. Record the screen with the clock visible and compare. A wrong picture without a line near it speaks for
buffers, unless the second had all its lines. Which slots a draw picked stays unknown.

### After the first sessions with SLOT_WATCH (2026-12-03, 12:08 and 12:20)

Run 1 (120840): `KEEP_SHOWN=2`. Run 2 (122021): `SHOW_READY=1`, `KEEP_SHOWN=3`, `TEXTURES_LAND_US=2000`,
`NEUTRAL_PENDING=1`. Other routes, `STALE_TEXTURES=apart` off in both. Gray for textures with a filled copy fell by
three quarters; slots that showed nothing did not fall. Why, from the code and the named lines:

1. **The write itself makes the null view** (`HostHeap::mirror`): a slot written with a placed texture, with nothing in
   it worth keeping, gets `null_for`, and the pass replaces that by gray or by the texture. None of run 2's switches
   changes this. They only make the pass come sooner.
2. **The title's own null is kept.** The title writes a view without an object, or a texture at address 0, into slots
   it has no texture for. With `KEEP_SHOWN=2` and 3 that counted as "another texture of the same dimension" and stayed,
   black, until the upload had run; a texture at address 0 stays with 1 too if the description is the same. Of 1,974
   slots named as keeping an unrelated view, 1,959 kept the title's null and 11 another texture. **So what 2 adds to 1
   is nearly all black, not foreign pictures**, against what was guessed above for the skin.
3. **Slots are made null on the way.** By the default rule all views at address 0 clash with one another: 132,985
   slots in run 1 and 160,243 in run 2 were made stale, and all 96 that the logs name were views at address 0. A slot
   given such a view goes on showing its old texture until the next one in another slot takes it. The run of 11:02 with
   `apart` had 1,259 in 31 minutes. How many of the slots that showed nothing come from this is not known: the counts of
   5 s hardly move together (correlation 0.44 and 0.28). **Run 3 (124258: run 2's switches with `apart` and
   `DSTORAGE_WIDEN_KB=32`) answers it: few.** It had 926 stale slots, against 160,243, and as many that showed nothing:
   2,385 in 5 s on average, against 2,352 in run 2. So the first two are what is left to fix.

**How long:** of 1,041 and 1,813 named slots that showed nothing, most also showed gray. Those that did not were back
after 0 to 1 frames at the median; those that did after 3 frames, most of that gray. The lines do not split the
time. **"On the card" said too much:** it meant a filled host copy, which can hold what lay at the address before. Most
slots that went on to gray needed an upload. The lines now tell the two apart ("held the right bytes all along").

**Can shaders pick them?** Yes: they are slots of the heap that shaders index, live from the write on, and a null view
reads as zeros there. Whether a draw did is known to the card alone. The title's own null in a slot says that it expects
nothing to be drawn with it, or black, until it writes the texture; after that the black is ours.

Written for this, off by default, **not run with the game yet**:

| Switch | What |
|---|---|
| `VICTORY_WRITTEN_NEUTRAL=1` | gray from the write on, and the title's null is never kept |
| `VICTORY_WRITTEN_NEUTRAL=2` | and a texture whose copy was filled from the very bytes there now is shown at the write. Cost: up to 8 MB a frame read to tell. Risk: a texture shown sooner than any list was sent after the write; those made in the last second are left out, as `SHOW_AFTER` wants |
| `VICTORY_STALE_LATER=8` | a stale slot keeps its picture for 8 frames unless the title writes it. The older host copy lives that much longer |

Gray is not right either: where black means "adds nothing" (light given off, dirt) a gray frame is more visible. That is
why 1 stays a test and 2 is the one hoped for. `VICTORY_STALE_TEXTURES=apart` ends nearly
all of 3 (run 3), but not the black slots. Preset for all: `slots-written`.

**The vest, again:** in the run of 11:02 the count of stale slots stood still for most of the last 80 s (1,184 to 1,259
in all): 2 and 33 before 11:33:39, and 40 between 11:33:49.2 and 11:33:54.5, the five seconds of the black vest and of the
first patches. Those named earlier in that run are textures of another size put at the same address. A stale slot is black
until the title writes it, which fits a vest black for two pictures and right again. It is the best lead so far, and one
coincidence in time, not a proof. The brown patches are not black and stay open.

**Which of the ten switches of that morning could do it** (by the code and that log's counters):

| Switch | Black or dark? |
|---|---|
| `STALE_TEXTURES=apart` | makes fewer slots black; the 40 above would be stale by the default rule too |
| `PARTLY_CLAMP` | can change which levels are read, so a blurred or wrong level; its count stood at 479 from 11:32:41 on. Showing more levels again is not counted |
| `FLIP_REQUEUE` | no: its case came up 0 times |
| `NEUTRAL_ALPHA=127` | gray stand-ins cut out by alpha vanish; nothing turns black |
| `NEUTRAL_ALL_KINDS` | gray instead of black for 1D, 3D and cube views: brighter, not darker. A lookup table or a light volume in gray would look wrong on one material |
| `GONE_NEUTRAL` | gray instead of black, for slots away for 3 s |
| `SWEEP_ASIDE` | lets go of the same things under the same conditions, asked again under the lock; no way to a wrong picture found |
| `LIST_UPLOAD_FLOOR`, `SPARE_WARM_MB` | keep spare memory; the PC was not short of it then |
| `FILE_BUFFERED` | the same bytes by another way |

None makes black of its own. Two take black away (`apart`, `NEUTRAL_ALL_KINDS`), so a picture without them is darker, if
anything.

**Darker shadows and more contrast in the clips of 12:08 and 12:20:** nothing that differs touches the title's exposure,
tone mapping or our ambient light: those switches are equal in the three logs, and no commit up to e619f7f is in that
code. Frame Generation copies finished pictures; the recorder may take them another way. Two switches that were on at
11:33 could lighten a picture indirectly, as slots that stay empty read gray or right instead of black:
`STALE_TEXTURES=apart` (small textures packed in one 4 KiB block made each other null "for good": 40,994 and 35,645
such cases in the two later runs) and `NEUTRAL_ALL_KINDS` (sky cubes and light volumes while they wait). Not shown. To
tell: the same save and time of day with and without `apart`.

### The drive: what can be done in software

Ranked by what is expected for E:, with no spare RAM. Only the first was measured, and only by the benchmark above.

| Rank | What | Expected | Cost | State |
|---|---|---|---|---|
| 1 | `VICTORY_DSTORAGE_WIDEN_KB=32` | 2-8 times the reads if small ones dominate, -7 to -17 % if not | 64 KiB a worker, a copy | written |
| 2 | `VICTORY_DSTORAGE_JOIN_KB=128`: waiting reads beside a started one in its file are read with it | up to the share of joinable reads; 0 if neighbours don't wait together | 128 KiB a worker (2 MB in all), a look through the queue at each start | written |
| 3 | audio.rpf and movies.rpf on another disk by links | small: only what they take of E: while it is full, not known | a hard disk head; the user's own step | `dstorage-reads.py` gives their share |
| 4 | `VICTORY_DSTORAGE_SAME=1` | the share of repeated reads | hashing on the workers | written before; the script's "MB again" bounds it |
| 5 | order by offset | nothing known for an SSD; joining is the part that counts | later batches finish out of turn | not written |
| 6 | another number of workers | none: 16 and 32 readers gave the same at 64 KiB; under 8 the drive idles | | keep 16 |
| 7 | what is visible first | unknown to us; the title's own priorities and batch order are followed (`ORDER=oldest`) | | nothing to do |
| 8 | `VICTORY_FILE_BUFFERED=1` | none for this: it is for the title's own file calls, and DirectStorage reads went through Windows' cache already | cache pages Windows takes back when short | on in this run, harmless |
| 9 | a cache of often read blocks on C: | the share of reads that repeat between sessions | 8 GB free on C: is too little | not now |

`ORDER=oldest` starts a batch's large reads first and so leaves its small ones for the end, all at once: the mix this
drive is worst at. That is a guess from the code; `ds-order` against `base` on a load would tell.

**First get the sizes.** The installed build can write them: `VICTORY_DSTORAGE_LOG=F:\dstorage.log` (a line a request,
about 150 KB/s while loading; not on E: or the page file's disk), then
`python -I scripts/dstorage-reads.py F:\dstorage.log 0 150`. It gives each file's reads, the share under 28 KiB, what is
read again, and an upper bound of what joining can take.

## The switches (all off by default)

| Switch | What | Expected |
|---|---|---|
| `VICTORY_LOOKS_LAST=1` | `Due::ordered` keeps the slots looked at for their memory first, then the fresh slots, then the looks again at whole uploads, and cuts after that. Before, every look again went ahead of the fresh slots | No pass without fresh slots while a backlog lasts. The queue line's "oldest not uploaded yet" and the first-served frames fall in scene changes. Cost: a look again waits longer, so a texture the title changes after its upload with nothing to tell of it (43 in the 06:13 run) is found later |
| `VICTORY_WORKING_SET=title` | The title is told its own heaps and pages as its memory use, not the process's commit | Only matters if the title asks in play (see above) |
| `VICTORY_TEXTURE_BURST_MS=<ms>` (`VICTORY_TEXTURE_BURST_S`, default 3) | While 256 or more fresh slots are due, a frame's runs of the pass get at least `<ms>`, for at most the burst's seconds. Then they go back to `VICTORY_TEXSPK_PASS_MS` until the backlog clears and a new one starts. Host memory pressure does not stop it; the bytes cap stays | New textures sharp a few frames sooner. Frame time grows by up to `<ms> - 8` in those seconds: with 24, up to 16 ms a frame for 3 s per scene change |

A new line every 5 s, in every build, when anything changed: "textures picked by index, since the start: N takes
of the slots due cut fresh slots out, M fresh slots left for a later pass in all, K fresh slots due at most at
once (VICTORY_LOOKS_LAST=…); B bursts after a scene change, R runs of the pass given … ms". In a base run it shows
how often the cut starves fresh slots. With `looks-last` it should stay near 0 while the queue has fewer than
4,096 fresh slots due.

Not built:

- **A bigger byte budget.** Bytes never stopped a pass.
- **Less throttling under pressure.** The throttle never bound.
- **Turning the catch-up on.** It triples each run's 16 ms to 48 ms and the frame's cap to 24 ms for as long as
  1,024 slots are due, looks again included, with no end. On this title that would be most of every streaming
  stretch. The burst counts fresh slots only and ends after its seconds.
- **Textures in view first.** The layer cannot tell which slots the shaders sample. Slots read through tables are
  already taken out as their draws upload them.

## Presets (scripts/ab-test.ps1)

| Preset | Switches |
|---|---|
| `looks-last` | `VICTORY_LOOKS_LAST=1` |
| `tex-burst` | `VICTORY_TEXTURE_BURST_MS=24` |
| `popin` | both, plus `VICTORY_DSTORAGE_ORDER=oldest`, `VICTORY_DSTORAGE_WAKE=one`, `VICTORY_BCPACK_SIMD=1` |
| `keep-shown-2` | `VICTORY_KEEP_SHOWN=2` (flicker: the old texture instead of gray while the new one uploads) |
| `keep-shown-3` | `VICTORY_KEEP_SHOWN=3` |
| `textures-land` | `VICTORY_KEEP_SHOWN=3`, `VICTORY_TEXTURES_LAND_US=2000` |
| `dstorage-widen` | `VICTORY_DSTORAGE_WIDEN_KB=32` |
| `dstorage-join` | `VICTORY_DSTORAGE_JOIN_KB=128`, `VICTORY_DSTORAGE_WIDEN_KB=32` |
| `show-ready` | `VICTORY_SHOW_READY=1` |
| `copied-keep` | `VICTORY_COPIED_KEEP=1` |
| `slot-watch` | `VICTORY_SLOT_WATCH=20` |
| `written-neutral` / `written-ready` | `VICTORY_WRITTEN_NEUTRAL=1` / `=2` |
| `slots-written` | `textures-prompt` + `VICTORY_WRITTEN_NEUTRAL=2`, `VICTORY_STALE_TEXTURES=apart`, `VICTORY_STALE_LATER=8` |
| `writes-elsewhere` | `VICTORY_WRITES_ELSEWHERE=1` |
| `bcpack-check` | `VICTORY_BCPACK_SIMD=check` |
| `textures-prompt` | `VICTORY_SHOW_READY=1`, `VICTORY_KEEP_SHOWN=3`, `VICTORY_TEXTURES_LAND_US=2000` |
| `ws-title` | `VICTORY_WORKING_SET=title` |

Measure on a route that changes scene several times: a drive into a new area, a cutscene cut, a fast travel. Run
A-B-B-A. Compare:

- the queue line's "oldest not uploaded yet written N frames ago" and the "served for the first time" frames;
- the new cut-and-burst line;
- the dstorage line's `queued_ms` and `done_ms`;
- for `tex-burst`, frames over 50 ms per minute, not the median.

## Recommended launcher settings

- **Texture loading:** "Auto (all detail)". It applies, and on-demand would be blurrier.
- **Further switches:** keep `VICTORY_DSTORAGE_ORDER=oldest`, `VICTORY_DSTORAGE_WAKE=one` and
  `VICTORY_BCPACK_SIMD=1` (now in launcher.ini). Once `looks-last` has been looked at, add `VICTORY_LOOKS_LAST=1`;
  it costs no frame time. Add `VICTORY_TEXTURE_BURST_MS=24` only if the slower frames for 3 s after a scene change
  are acceptable.
- **RAM:** close other programs while playing. Both runs fell to 3 GB of RAM free or less within a minute of the
  world loading, with the page file on a hard disk.
- **DLSS Performance:** keep it. The card had room in 73 of 75 windows of the 06:13 run.
