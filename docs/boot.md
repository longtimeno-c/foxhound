# The first boot: pipelines, the warm-up, and quitting

Evidence: the first play session on the test PC (2026-12-02, Ryzen 7 5700X3D, RTX 4070 12 GB, 32 GB). Its log and
the launcher's `prepare.log` stay on that PC; nothing from the game is in the repo.

## What happened on the first boot

1. **`victory shaders`** translated the title's 25,765 shaders in 105 s. This runs again only when victory.exe or a
   switch that changes translations changes, and then it finds them cached (23 s).
2. **`victory warm`** reported "0 pipelines known ... 0 to make". On a first run nothing is known yet.
3. **The title** creates about 84,000 pipelines while it loads and draws with about 2,000–3,000 of them. foxhound
   makes a host pipeline when a draw first asks for it, unless an earlier run's *early list* names it. After the
   settings menu (00:22:47), 670–830 pipelines were queued at once:
   - `VICTORY_FIRST_HOLD` held the last picture (black) for 98 s, from 00:23:08 to 00:24:46 (305 frames);
   - frames took 400–590 ms, because the pipeline wait budget is 500 ms a frame;
   - about 13 cores were at 92 % in the NVIDIA driver's compiler, while the GPU and the disk were idle;
   - the 8 pipeline workers made about 1,440 pipelines in 2 minutes, about 12 a second.

   So the boot is bound by the driver's compiler (CPU), not by foxhound's waiting.
4. **Memory pressure** began at 00:23:35 (2.8 GB of RAM free). Under pressure, the pipeline library and the early
   list are saved at most every 600 s (`library::save`). The process was then ended from the Task Manager at
   00:28:42, with no save at exit. So the cache kept the state of 00:22:48:
   - an early list of **23** pipelines (about 2,000 were drawn with);
   - a 136 KB library.

   Only `known-pipelines.bin` (all 83,559 the title created, flushed every 2 s) was complete.

## What the second boot does

Measured live on 2026-12-02 from 00:31, with the Series S profile:

- **`shaders`:** 23 s. victory.exe had been rebuilt, so the launcher's stamp changed, but every translation was
  cached.
- **`warm`:** "83559 pipelines known, 0 made before, 0 bad; 83559 to make, 10 processes".
  - The 23 on the early list go first. The rest go in key order, which is effectively random.
  - Rate: 1,000 after 25 s, 15,000 after 322 s, 21,000 after 457 s, so 40–60 a second (it rises as the driver's
    cache warms). **About 30 minutes in all.**
  - The CPU was at 90–94 % on 16 threads.
  - The NVIDIA driver cache grows by about 0.13 GB per 1,000 pipelines: about 11 GB for all of them, on C:.
- **The game:** after a full warm-up, every pipeline the title creates is in the driver's cache. The ~2,000 the
  first scene needs are still made at first draw, because the early list lost them, but each is now a
  driver-cache hit of milliseconds. Expect seconds instead of the first boot's 2½ minutes. The black hold does not
  come back: it acts only when the early list is empty, and it now holds 23.
- **Later boots:** `warm` skips every pipeline in `warm-done.txt` under the same fingerprint, so it takes seconds.

### The questions asked

- **Is an interrupted warm-up's work kept?** Yes. `warm-done.txt` gets a line for each pipeline as it is made:
  21,934 lines at 00:40, with 21,000 reported. Skip, Cancel and the new time limit lose nothing, and the driver
  keeps what it compiled. The next warm-up goes on where this one stopped.
- **Does a change of profile (1440p ↔ 1080p) start it over?** No. The "made before" fingerprint is:
  - the translator (a hash of victory-shader's sources, `shader_cache.rs`, `Cargo.lock` and the toolchain) and its
    settings;
  - the switches that change translations;
  - the driver version;
  - the order of the static samplers.

  `VICTORY_NATIVE_1440P` and the console profile are not part of it. The 30 minutes of the second boot came from
  nothing having been warmed on the first one. Things that *do* start the list over: a change to the translator's
  sources (for example the `VICTORY_FACE_KERNELS` work in victory-shader), a driver update, or a shader switch.
  Even then, unchanged translations hit the driver's cache, so the rerun is much faster than a cold one.
- **Why 10 processes on 16 threads, and would more help?** `warm` starts two thirds of the logical processors (16 ×
  2/3 = 10), at idle priority. The driver compiles with threads of its own, and the CPU was already at 90–94 %.
  The driver does not run one compile at a time; the processor is simply full. More processes would gain a few
  percent at most. `victory warm --jobs N` is there to try it. Each child process makes 40 pipelines and then
  exits (to free the compiler's memory). Restarting one re-reads the 50 MB pipeline list and opens a device, which
  costs an estimated 5 % in all.

## What was changed

| Change | Where | Default |
|---|---|---|
| Progress every 250 pipelines with the rate (1,000 before, which was every 25 s) | `warm.rs` | always |
| `warm --seconds N`: no new pipelines after N seconds; the rest on later starts | `warm.rs` | CLI flag |
| Launcher setting **Pipeline warm-up**: all (as before), up to 5 or 2 minutes, or only those earlier sessions drew with. Those drawn with go first in every case | Launcher | "all" |
| The loading screen shows the count to make at once, then done/total, the rate, the time left, and that Skip keeps what is made | Launcher | always |
| `VICTORY_WARM_WAITED_FIRST=1`: after the early list, the pipelines a run *waits* for (compute and passes over the screen, `--waited`'s set) go before the rest | `warm.rs` | off |
| `VICTORY_EARLY_LIST_SAVE=1`: under memory pressure the early and slow lists (a few KB) are still written every 20 s while the library's save waits its 600 s | `pipeline/library.rs` | off |

`VICTORY_WARM_WAITED_FIRST` and the time limit matter most when the early list is short (a first run, or a run
ended from outside). With a full early list, the pipelines drawn with come first anyway.

### Not changed, proposed

- **No pipeline wait while the picture is held.** During `VICTORY_FIRST_HOLD` the frame is not shown, yet each one
  still waits up to 500 ms for pipelines. A budget of 0 while holding would let the title's own loading run at
  full rate. It needs `make.rs` (pr-378's while its port runs) and an A/B, because the title's threads would then
  compete with the compiler for the CPU. Until then, `VICTORY_PIPELINE_WAIT_MS=100` can be tried in the
  launcher's further switches.
- **Seed the early list from the known list's creation order.** The order in which the title creates pipelines is
  not known to match what it draws first, so this was not done.
- **ReVIctory's "plan ahead"** (`VICTORY_PLAN_AHEAD`) is about the submitting thread's refresh plans, not about the
  boot, so it doesn't help here. Its intro-movie skip (`VICTORY_SKIP_BINK=intro`, 626 lines) would save the
  intro's length on every boot; that is a port for later. Its kill-on-close Job Object for child processes would
  stop a closed launcher from leaving a `victory.exe` behind.
- **Driver cache on C:.** About 11 GB for a full warm-up. On a small C:, move `%LOCALAPPDATA%\NVIDIA\DXCache` with
  a junction (CLAUDE.md step 5).

## Quitting

The title has no quit option, as on the console. The ways out:

- **Alt+F4** in the game window. The window procedure now takes it itself (`lifecycle.rs`), so it works whatever
  the title does with its keys. It goes the way of the close button:
  1. the title's constrained-change and suspend routines run (a second to save);
  2. a game save being written is let finish (up to 10 s), and none starts after it;
  3. the compiled pipelines and the early list are saved;
  4. the process ends.

  `VICTORY_ALT_F4=0` turns this off.
- **`VICTORY_QUIT_KEY`**: one more key that does the same, such as `F12`, `End`, `ctrl+shift+q`, or a virtual-key
  number like `0x7B`. Unset by default.
- **The launcher:**
  - F1 → "Quit the game" (as before);
  - new: the launcher window stays in the taskbar, minimized, while the game runs, and its Play button reads
    **"Stop the game"**.

  Both now post the close button's message (`WM_SYSCOMMAND SC_CLOSE`) and wait up to 30 s before ending the
  process. Before, they sent a plain `WM_CLOSE`, which the title's own window procedure got and which reached none
  of the steps above, and they ended the process after 2.5 s.
- **The Task Manager** loses the session's pipeline lists when the run was under memory pressure (see above).

### A "Quit" entry in the title's own pause menu

Not done. It would have to be a runtime patch of the title's menu code and data: a new menu item, its string, and a
handler that calls into foxhound, all behind stock-byte checks. foxhound has no map of the title's menus
(nothing in the repo locates their code or data), so there is no small, checkable site to patch. The value over Alt+F4, F1 → Quit and the launcher button is small, and the risk (a
broken pause menu on a build that differs slightly) is not. So it isn't worth it.
