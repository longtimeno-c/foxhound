# The start-up splash: what the title waits for

Evidence: the two play sessions on the test PC (2026-12-02, Ryzen 7 5700X3D, RTX 4070 12 GB). Their logs and the
5 s PC samples stay on that PC; nothing from the game is in the repo. In both sessions the title spent about four
minutes between its window and loading the world. The question was whether foxhound makes it wait.

## The timeline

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
  load.

So the title spends the time in its own front end: a splash of a fixed length, then menus.

- **Stage A** is the same length on both boots (53 and 51 s), opens no file and draws a few quads. It is most
  likely timed by the title (logos, legal screens and the startup movie), but a press-any-button screen can't be
  ruled out from these logs.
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
