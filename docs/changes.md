# Changes

What changed in the releases up to v0.8.2, and what was fixed since the first public build. Moved
here from the README; the README's *Where it stands* has the current state.

## New in v0.8.2

- **Heavy lighting runs much faster on NVIDIA cards.** Four kinds of the console's float instructions (max, min,
  median of three, and its "0 times anything is 0" multiply) are now written as the card's own instructions where
  they give the console's results to the bit (checked on the card, underflows and NaNs included). In replays of
  a night frame the title's GPU work took 8 to 10 ms less (the volumetric light pass 5.0 to 1.2 ms, the
  tiled lighting 4.1 to 0.2 ms) when the card was near its memory limit, as 8 and 12 GB cards are.
  `VICTORY_HOST_FLOAT=0` turns it off.
- **Less GPU time for our own change checks:** the card compares changed memory in one pass per resource instead
  of one per range (port of VIctory-NVIDIA 330d1c27).
- **Water without dark blocks** on NVIDIA cards (the tiled water lighting lit every tile).
- **Ground next to water** drawn from the right terrain pages (the terrain page table gets its host copy).
- **GPU particle emitters** that were dropped now translate.
- **CPU side:** the next submission is prepared while one is sent, the write watch is asked beside the first
  steps, and the memory a submission refreshes is guarded in one go (PR #80, by Grein). On by default in the launcher.
- **Launcher:** DLSS **Balanced** and a steady **30 fps** by default (60 can be chosen: more frames in light scenes, uneven in busy ones);
  AMD FSR 3 frame generation also with FidelityFX SDK 2.3.0's DLLs (PR #77, by kc01-8); Sony pads over raw HID and
  Windows kept awake while playing (PR #59); Windows 10 through a D3D12 runtime folder (PR #26); Wine/Proton keeps
  pipelines between starts (PR #66); DLSS works when the NVIDIA app overrides its mode (issue #10).
- **A water height map** is read back for the title's CPU on both consoles' layouts (PR #71, DoubleGhosty's
  code via kibagami-nc).
- Shaders are translated once more on the first start of v0.8.2 (several minutes; once).

## Fixed since the first public build

- **Text cut off in the launcher and the F1 menu above 100 % display scaling** (issue #38): the windows are laid
  out for 96 DPI and now scale with the display (checked at 150 % and 175 %; a window taller than the screen
  scrolls).
- **A call to the system's async API could be seen as still running after it had failed** (PR #23, by
  Jineggegg): its status is now published before a waiter can miss it.
- **Shader cache mixed up two water switches** (PR #25, by tv7): `VICTORY_LOOPS_WAVE` and `VICTORY_LDS_FIRST_INIT`
  are part of the cache's key, so a cache made with them is not served to a run without them. Shaders are
  translated once more on the first start of v0.8.1.
- **Pipeline names hashed with fewer copies** (PR #22, by Jineggegg); libraries on disk still load.
- **Less work per frame on the submitting and refresh threads** (PR #36, by Dilim0n): textures kept in the
  PC's memory come from a pool of 16 MiB blocks, upload buffers are reused, large copies to the card use AVX2
  streaming stores, and the refresh and descriptor paths take fewer locks and allocations. In the first scene on
  the test PC: median frame time 33.5 against 36.8 ms, frames over 50 ms 87 against 102 in 80 s.

- **Some in-world speaker sound was silent, reverb dry** (issue #24): the title sends that sound
  through the console's audio DSP, whose convolution streams gave zeros. Mono 1024-frame convolutions are
  computed now (port of Yve's work in [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA) `eca45ac`;
  `VICTORY_DSP_CONVOLVE=0` turns it off, `VICTORY_DSP_GAIN` sets the level, 2 by default). Stereo and 512-frame
  streams still give zeros. Not yet heard in a long session here.
- **Device hangs and "out of VRAM" near the card's budget** (issues #27, #29): the texture queue counted free
  space inside its texture blocks as room, so it kept making textures with the card at 99-100 % of its budget.
  Now there is no room while the memory in use is within 256 MB of the budget (`VICTORY_ROOM_REAL=0`: as before).
  On the 12 GB test card frame times did not change; whether it ends the hangs on the reporters' PCs is not known.
- **Crashes with "Failed to allocate upload buffer" as the world loads** (issue #9): the launcher warned only for
  a page file of a fixed size. It now also warns when a page file that Windows manages cannot grow far enough
  (free space on its drive, or Windows' own cap of three times the RAM), and says what to change.
- **Speed work from [VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)** and its contributors,
  each built, tested and run here: the refresh compares on AVX2, a lock-free check for pending card writes, the
  write watch's askings holding only their own pages, a shorter hold of the texture queue's lock, fewer
  allocations per draw, a pool for card-compare buffers, the pipeline library not saved again in the middle of a
  burst of new pipelines (a stutter on PCs with 32 GB), and NaN-safe light probes. On the test PC the frame time
  did not measurably change; their own measurements were on 6- and 8-core CPUs.
- **A frame-time line in the log** (`victory_gpu::frame_times`): median, p95, p99, longest frame and frames over
  50 and 100 ms each second, so a report can show stutter that an average hides (port of shawn's change).

- **Single long frames while the card's work comes back**: the thread that tells the title the card is done also
  released every object the layer had let go (a million slot references a second, and at a scene's start some
  4,700 objects whose memory is freed with them). A thread of its own does that now (`VICTORY_BURY_ASIDE=0`: as
  before). In the same 60 frames of a scene's start that stage went from 533 ms with twelve stalls of 10 to 27 ms
  to about 100 ms with none or one; frames over 60 ms from 6 to 3 and from 4 to 1.
- **Slow heavy scenes: textures uploaded again every frame**: single-channel textures of one level (what a video's
  frames are, but also masks and tables of the world) were uploaded again by every draw list, every frame, changed
  or not. They are uploaded when their bytes changed (`VICTORY_PLANE_SAME=0`: as before; a video still goes up
  every frame). In a heavy world cutscene that work fell from 21 % to 2 % of the submitting thread, and the
  frames there from about 48-69 ms to about 33-43 ms.
- **Cutscene stutter: the title's threads in the write-fault handler**: a write to a block that another thread
  was opening asked Windows whether the address was writable yet (`VirtualQuery`), 35 to 46 times a frame at 0.3
  to 0.4 ms each on the title's threads. The opening thread now says so with a bit and the write is made again
  (`VICTORY_FAULT_ASK=1`: as before). In a cutscene the handler's time fell from 29-30 ms to 7 ms a frame (summed
  over the title's threads), and frames over 40 ms in 60 frames from 3-14 to 1.
- **Cutscene stutter: plane uploads waiting for the title's remapping**: uploads of textures the CPU writes took
  the lock the runtime holds while the title remaps memory (85 to 375 times a frame while a scene streams in),
  19 waits and 4.9 ms a frame of the submitting thread. They read without it first (`VICTORY_PLANE_PIN=1`: as
  before); that wait is gone.
- **Stores into guarded memory** (`VICTORY_STORE_BESIDE=1`, `VICTORY_GUARD_HOT=50`, on in the launcher): waits for
  the guards 8.7 to 2.5 ms a frame, changes of page protection 14.3 to 8.7 ms (34 phases switched in one run).
- **Frame Generation 3x / 4x chosen while it was off gave 2x** (user report): the number of generated frames is
  asked for again once Frame Generation runs and says it can make more. Not verified here (needs an RTX 50).
- **Textures in the PC's memory stay there**: they are let go once the card has room again and made in the
  card's memory at their next use (`VICTORY_TEXTURES_BACK=0`: they stay). Seen to move a few hundred in a
  20-minute session; on a card that stays full nothing moves.
- **Launcher**: a "Cache folder" row (the caches are several GB; `VICTORY_CACHE_DIR`), and the 40 and 60 fps
  settings are named experimental (60 can stall: issue #20). A "Recommended settings" button looks at the PC
  (graphics card and its memory, monitor resolution and refresh rate, RAM, processor threads, Windows' GPU
  scheduling), shows what it would set and sets it after a yes; it is offered once at the first start. Measured on
  one PC only (RTX 4070 SUPER 12 GB, 1440p): for other hardware its choices are rules, not test results.

- **8 GB cards: black faces and black or missing textures** (issues #5, #15, #19): the launcher's "Auto" texture
  loading took detail levels on demand under 11 GB; on a full card those stayed blurry or missing (a test with a
  6 GB limit: 19,600 textures waiting, the first scene's models missing). Auto now loads every level. And a texture
  the card has no room for is made in the PC's memory, which the card reads over the bus, instead of staying
  black until room comes (`VICTORY_TEXTURES_IN_PC=0`: as before). In the same test the faces kept their colour
  and the frame rate matched the run without it (median 27.9 fps, Series S profile, DLSS Quality and Frame
  Generation).
- **DLSS and Frame Generation on the Series S profile** (the setting for cards under 12 GB), and 3x / 4x Multi
  Frame Generation on RTX 50 cards (untested here). Frame Generation now gets the title's real frame timing
  (latency markers where the title starts and ends a frame).
- **Profiles** (issue #11): up to four players on one PC, each with saves and settings of their own (launcher:
  "Profile").
- **Cutscene black on a first start** (issue #19): the scene's last whole picture stays while its pipelines are
  compiled (at most two minutes; `VICTORY_FIRST_HOLD=0` turns it off).
- **Wrong colours baked into clothes or faces** with `VICTORY_THIN=1` (issue #17; edsuuu and MrEjecutor):
  bake draws are translated at the title's call (`VICTORY_THIN_BAKE=2`).
- **Underwater transmission on wave32 cards** (PR #16 by JokerAttack).
- **Frame recorder** (issue #18): a capture is given up after `VICTORY_RECORD_LIMIT_S` (20 s) and the game goes on.
- **Guards lock** (issue #8): write faults no longer take it (`VICTORY_FAULT_UNLOCKED=1`).
- **Refused memory** (issue #9): the log names every resource or heap the title could not get.

- **DLSS greyed out on a PC with integrated graphics** (issue #14): the launcher took the card with the largest
  memory figure in the registry, which an integrated GPU can inflate, and the game made its device on Windows'
  first adapter, which can be the integrated one. The launcher, the warm-up, the game and DLSS now all take the card
  with the most memory of its own (`VICTORY_ADAPTER` names another).
- **Slower and slower over a long session on cards under 12 GB** (issue #12): each look for textures to let go
  went again through every texture already let go: 3 ms a look after a minute, 14 ms after 30 on a 10 GB card.
  Those are passed by now.
- **Crashes from Windows running out of memory**: the launcher warns before Play when RAM and page file are
  under 52 GB together, and the helper lists of the graphics driver's command lists are pooled (about 190 alive
  instead of about 1,100).
- **Memory leak in long play** (reports: 5 fps after 10 minutes, lag and stuttering sound): the title leaves
  leftover bytes in unused fields of the views it places in memory, so the layer took most of them for new ones
  and kept them all: about 3 GB more every 20 minutes, frame time past 45 ms. The unused fields are cleared now;
  in a 25-minute run memory stays flat and the frame time stays at 33 to 34 ms.
- **Squares of clear sky in clouds** for a second or two after a cut: the cloud pass's sort of its tiles lost
  about one tile in eleven (a group-wide wait stood in loops that each wave of the card takes on its own).
- **Violet vegetation**: distant trees and shore plants were tinted violet (whole canopies in some reports). The
  light estimate took violet leftovers of the title's probes for light; they are dropped now (Ahyildiz's fix,
  after Belobug). Green again in the shots tested here; tell us where it still shows.
- **The stand-still at the first 3D frame** is shorter: the 3,600 small buffers it asks for are made ahead.
- Dark rectangles on water beside objects and people; dark slabs along the horizon and where rocks,
  plants or objects meet the water; single dark tiles that flickered along the horizon (three faults in how
  64-lane compute programs are run on NVIDIA's 32-lane waves).
- Bright sky-coloured reflections in dark rooms, also on glass and spectacles.
- Shader stutter after "building the shaders": the launcher prepares them itself, with the run's own switches.
- **Magenta or violet casts** on surfaces lit mostly by the screen probes (papers on a wall, irises): the probes' ray activation pass was left out, so the probes kept stale values. It runs
  now (`VICTORY_ACTIVATE_RAYS`); found and measured by a tester (issue #2).
- **A crash a few seconds after start on Windows 10** (RTX 2080 Ti, RTX 2070 reports) is now a plain message
  (see the README's *Requirements in detail*).
- **"The title ended before its window appeared (code 1)"** with a changed executable (an FPS patch): the
  launcher now shows why, and names the unchanged copy beside it (`.bak`) when there is one (issue #6).
- **Slow scene starts on every run** (3 to 9 fps for the first 30 s of a new game, objects missing), also after
  the loading screen had compiled everything: the driver stores a compiled pipeline under the order in which the
  process made its static samplers, and that order differed from run to run, so the driver compiled the same
  pipelines again each time. The samplers are now made in one fixed order in every process
  (`VICTORY_SAMPLER_ORDER`). After this update the loading screen compiles every pipeline once more.
- "Access is denied (os error 5)" when the title's folder was given in place of its executable.
- Ported from other forks (see *Credits*): BC7 textures with rotation bits decoded right, raw buffer views kept
  inside their buffers, descriptor slots given back to the right heap.
