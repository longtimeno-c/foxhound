# The start-up splash: what the title waits for

Evidence: the two play sessions on the test PC (2026-12-02, Ryzen 7 5700X3D, RTX 4070 12 GB). Their logs and the
5 s PC samples stay on that PC; nothing from the game is in the repo. In both sessions the title spent about four
minutes between its window and loading the world. The question was whether foxhound makes it wait.

**Update 2026-12-07: stage A is loading after all.** The title reads its archives (mostly `shaders.rpf`) in
some 25,000 small unbuffered reads, one at a time, and the test PC's drive answers each in 1-2 ms. With
`VICTORY_FILE_BUFFERED=1` the same reads took 22 us each and stage A took about 10 s instead of 31-51 s. See
"Stage A is the title's reads" below; the sections after it are the first reading of the 2026-12-02 logs, and
their "not loading" and "timed by the title" are wrong for stage A.

## Stage A is the title's reads (2026-12-07)

Evidence: the eight boots logged on the test PC from 2026-12-02 to 2026-12-07 (logs stay on that PC). Stage A runs
from the first frame to the first 5 s "fps" line with more than 3 draws a frame, so each length is good to 5 s.

| Boot | `VICTORY_FILE_BUFFERED` | Stage A | The title's `ReadFile` in stage A ("title ReadFile" lines) |
|---|---|---|---|
| 2026-12-02 21:27 | off | 46-51 s | (not logged yet) |
| 2026-12-03 11:02 | **1** | **6-11 s** | 23,265 calls in 17 s, **22 us** a call |
| 2026-12-03 12:03 | off | 36-41 s | 1,200-2,200 calls per 2 s, 890-1,630 us a call |
| 2026-12-03 12:08 | off | 36-41 s | 1,020-1,980 us a call |
| 2026-12-03 12:20 | off | 41-46 s | 1,170-1,980 us a call |
| 2026-12-03 12:43 | off | 31-36 s | 500-2,060 us a call |
| 2026-12-07 22:17 | off | over 41 s (stopped) | 1,090-1,980 us a call |
| 2026-12-07 22:20 | off | 46-51 s | 1,020-1,590 calls per 2 s, 1,250-1,950 us a call |

What the logs of 2026-12-07 22:20 (with `VICTORY_READ_STATS=1`) show for stage A:

- **The title is reading the whole time.** The archives are opened before the first frame, which is why the first
  reading found "no file opened". In the first 30 s the title made 23,967 reads; 17,240 of them (13,925 under
  28 KiB, 473 MB) were of `shaders.rpf`, 24.4 s of reading in 30 s, 92 % of all its reading time.
- **One read at a time.** Calls multiplied by microseconds a call come to 1.94-1.99 s in every 2 s line, whatever the size of the
  reads: one thread reads back to back and waits for each. 500 reads of 4 KiB a second is the 2 MB/s the first
  reading took for an idle disk.
- **Each read goes to the drive.** The title opens its archives with `FILE_FLAG_NO_BUFFERING` (logged as
  "flags=0x20000000 sent=0x20000000"), so Windows' file cache neither reads ahead nor keeps what was read: it read
  519 MB of the 412 MB file by 60 s after the start. The test PC's E: (a nearly full SATA SSD) answers small
  reads in 1-2 ms (docs/texture-popin.md measured ~450 reads a second under 28 KiB). A console's NVMe drive
  answers in tens of microseconds, so there stage A is a few seconds.
- **Not timed and not a press.** Its length varies with the reads (31-51 s off, 6-11 s buffered), and it ends
  without a press: on 22:20 the 3-draw screen ended at 22:21:06 and the first press came at 22:21:10, 53 s after
  the start ("presses_before=0"). The next screen (about 13 draws a frame) waits for a press, which starts the
  intro movie 1-2 s later on every boot. The player saw black through all of stage A and a start screen that
  waited for a press; the log's other press after a quiet spell is at 22:23:14 (presses within 5 s of another are
  not logged).
- **Nothing pending.** `XUserAddAsync` answered at 22:20:22, the saves opened at 22:20:23; the only `E_PENDING`
  foxhound returns is in DirectStorage's status arrays, and their 25 s line had `waiting=0`.

The 3 draws a frame can't be judged from the logs: three pipelines bound in frames 2-3 and nothing new until
22:21:06. `core_licenses_data.rpf` opens two seconds into stage A, so it may be a legal or loading screen. On a
console it would show for a few seconds, so it isn't worth chasing while the reads make it 40 s.

### The fix: `VICTORY_FILE_BUFFERED=1`

The switch exists (`crates/victory-hle/src/modules/files.rs`, `title_io`; upstream 9bdf3f9, on there; the author
measured start to world 129-139 s -> 47-48 s on a SATA SSD). A read-only open of a title file loses
`FILE_FLAG_NO_BUFFERING` and `FILE_FLAG_RANDOM_ACCESS`; the bytes are the same, opens for writing keep their flags,
and the cache is standby memory, which Windows takes back first. It does not change shaders.

- **Measured once:** the 11:02 boot of 2026-12-03, as part of `pressure-all` (the other switches of that run are
  about textures and memory pressure, none about files). Stage A 6-11 s against 31-51 s in the seven boots without
  it.
- **Not known:** how much of that 22 us a call came from the cache already holding `shaders.rpf`. foxhound's
  DirectStorage reads go through the cache and may have read parts of it before. The first boot after a restart
  has only Windows' read-ahead, which the switch turns back on for these files.
- **Proposed:** the launcher sets it for everyone, as with `VICTORY_SAVE_HISTORY` (`FILE_BUFFERED=0` in
  "Further switches" turns it off), once one boot confirms it. That change is its own commit on branch `splash`
  (`launcher/Launcher.cs`, `Base`, and `NotOfShaders` so that it doesn't send the shaders through again).

**The confirming boot:** restart the PC, then one boot with `VICTORY_FILE_BUFFERED=1 VICTORY_READ_STATS=1`
(A/B kit: preset `file-buffered`), press nothing until the press-a-button screen. Read in its log:

1. the first `frame presented ... frame=1` line and the first 5 s "fps" line with more than 3 draws a frame
   (stage A: under 15 s is a pass);
2. the "title ReadFile" lines: tens of microseconds a call, not 1,000-2,000;
3. the 30 s "read stats" line for `shaders.rpf`: the milliseconds in all, against 24,350 ms here.

A second boot without a restart shows the cached case. If the restart boot still has a long stage A, the read-ahead
does not reach the title's reads and the next step is to read `shaders.rpf` ahead ourselves (a thread that reads it
once, sequentially, at start, so the cache holds it; about 1 s at the drive's sequential rate).

## The timeline (first reading, 2026-12-02)

Both boots go through the same three stages. Times are from the logs (UTC, as logged).

| Stage | First boot | Second boot | What the log shows |
|---|---|---|---|
| Window, first frame | 00:18:40, 00:18:44 | 01:14:50, 01:14:53 | |
| **A. Splash** | 00:18:44 → 00:19:37, **53 s** | 01:14:53 → 01:15:44, **51 s** | 3 draws a frame (1 dispatch a frame from the 8th second), 30 fps, no file opened. CPU about 19 % of one core, disk 0–2 MB/s |
| B. Front-end data | 00:19:37 → 00:20:27, 50 s | 01:15:44 → 01:16:01, 17 s | `core_restofworld` opened and read (33 MB/s, 150 % CPU for a few seconds), then `shared_minigame000` and `story000` opened. About 8 draws a frame |
| **C. Menus** | 00:20:27 → 00:22:47, **140 s** | 01:16:01 → 01:18:35, **154 s** | About 14 draws a frame at 33.3 ms, CPU 13–23 % of one core, GPU 17 %, disk a steady 1.5–3.5 MB/s (a stream: music or a menu background), no file opened |
| The world loads | 00:22:47 | 01:18:35 | disk 131 MB/s, then the pipelines (docs/boot.md) |

Stage C ended at 00:22:47 on the first boot right after the settings menu (docs/boot.md), so the player was going
through the first-boot screens then.

## What it is not

- **Not something foxhound answers slowly.** Every call the title made in this time was answered at once:
  - the blocked network name lookup ("network name lookup blocked destination=<the PC's name>", `net.rs`) fails
    with `WSAHOST_NOT_FOUND` immediately, and the title's next call is logged 2 ms later;
  - `XUserAddAsync` gets the offline local user at once (00:18:48);
  - the store's asynchronous calls report "no network" from their result slots without waiting (`xstore.rs`), and
    XNetworking reports the stack up but reaching nothing, as an offline console does (`xnetworking.rs`);
  - nothing is logged as pending or timed out, and no warning comes in stage C.
- **Not foxhound's frame path.** Frames came on time (30 fps, 33.3 ms median), with almost nothing to draw. The CPU was
  idle, the GPU at 17 %.
- **Not loading.** Apart from stage B's few seconds, the disk read 0–3.5 MB/s against the 131 MB/s of the real
  load. (Wrong for stage A, found 2026-12-07: those MB/s were 500 small reads a second, each waiting for the drive.)

So the title spends the time in its own front end: a splash of a fixed length, then menus.

- **Stage A** is the same length on both boots (53 and 51 s), opens no file and draws a few quads. It is most
  likely timed by the title (logos, legal screens and the startup movie), but a press-any-button screen can't be
  ruled out from these logs. (Neither, found 2026-12-07: it is the title's reads, see above.)
- **Stage C** is most likely the player in the menus. On the first boot these were the first-boot screens; on the
  second boot the start screen and the menu. The title shows no different picture while it waits for nothing.

The logs could not tell when the player pressed anything, because input was not logged. That is now logged (below).

## What was changed

| Change | Where | Default |
|---|---|---|
| A press that comes after 5 s without one is logged: "input: a press reached the title's devices after a quiet spell", with the quiet seconds and the presses before it. The title moving on with no press before it means it was timed; a press just before means it waited for the player | `modules/gameinput.rs` | always (a few lines a session) |
| `VICTORY_SKIP_INTRO=1`: the startup intro movie skipped | `victory-hle/src/bink.rs`, `apps/victory/src/skip_intro.rs` | off |
| `VICTORY_SKIP_INTRO=log`: every Bink movie logged when the title first plays it (size, frames, length, looping) and when it closes it (seconds open, frame reached); none skipped | the same | off |

### The intro skip

Ported after ReVIctory 925ac0a (zeex64), `crates/victory-hle/src/bink.rs` (GPL-3.0, as foxhound).

- **How:** the title's Bink imports (`BinkWait`, `BinkDoFrameAsyncMulti`, `BinkDoFrameAsyncWait`, `BinkNextFrame`,
  `BinkGoto`, `BinkShouldSkip`, `BinkClose` and two the title does not import) are bound to wrappers. The title's
  own Bink DLL still opens and decodes. The first full-screen (3840 wide) movie that does not loop has its first
  frame decoded by the title's own call and is then put on its last frame, so the title's end-of-movie check ends it
  at once. Once a run.
- **What plays:** in-game cutscenes (2560x1440), the world's TVs and phone calls (1920x1080) and looping menu
  backgrounds.
- **Not a byte patch:** no game file is changed and no code of the title is rewritten. The wrappers read the start
  of the DLL's movie structure, so they act only with the stock `Bink2Scarlett.dll`. foxhound checks its length
  and the start of its BLAKE3 hash, the same 16 characters the image cache names it by. Any other DLL is left
  alone, with a warning.
- **Left out of ReVIctory's version:** the modes that skip every 4K movie or the looping ones too, the width, count
  and time-window switches, and the movie sound log.
- **Expected saving:** at most the intro's length, about 15 s (ReVIctory: 450 frames of 3840x2160 at 30 fps), and
  only on boots where the title plays it. The user saw the intro cutscene only on the first boot. It does **not**
  shorten stage A's other screens or stage C. Not measured with the game yet.
- **Risk:** ReVIctory saw green noise under the title's opening credits when the first frame was not decoded. The
  port keeps the decode of the first frame, ReVIctory's fix. A skipped movie whose decode never comes is settled
  after 120 of the title's calls (2 s).

## Testing it

1. Run once with `VICTORY_SKIP_INTRO=log` (A/B kit: `-Custom @{ log = @{ VICTORY_SKIP_INTRO = 'log' } }`) and
   don't touch the input until the start screen asks for it. The log then shows:
   - which movies stage A plays and for how long ("Bink movie", "Bink movie closed");
   - when you pressed ("input: a press reached ...");
   - whether stage A or C ended without a press.
2. Then `VICTORY_SKIP_INTRO=1` (preset `skip-intro`). Compare the time from the window to `core_restofworld`
   ("file opened path=...core_restofworld.rpf") with a `base` run, pressing nothing in between. Look at the
   opening credits for noise.

If stage A turns out to be a press-any-button screen, the wait is the player's, and the input lines will say so.
If it's a timed chain of screens beyond the movie, those screens are the title's own: shortening them would take
a patch of the title's code, which would need its own stock-bytes check (as `native_1440p.rs`).
