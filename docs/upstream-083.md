# Upstream 0.8.3 after the history rewrite: what is new, and what we took

Upstream (github.com/readmet3xt-lab/foxhound) rewrote its history on 2026-12-02. Its main, fetched here as
`refs/tmp/upstream-real` (tip 7dbcdcb, "Merge pull request #439", version 0.8.3), shares no commit with ours.
This page finds where our fork left it, sorts what came after, and records what was ported (2026-12-02,
agent upstream083). Nothing here was measured with the game.

## The match point

Our last original upstream commit is 94c3c5f (2026-12-01, "Ray-tracing notes and four comments name programs by
role and no place"). No upstream tree has the same hash. Diffing every upstream commit against 94c3c5f, the
closest are:

| Upstream | Ours | Lines different | Subject |
|---|---|---|---|
| **390120a** | ca686ed | 1,378 | The light stand-in: a comment names no scene |
| c9c23fb | 643c6aa | 1,378 | A 3440x1440 output profile for Series X (PR #284) |
| dd172be | 87d1da3 | 1,493 | Precompile: files that cannot hold shaders are not read (PR #262) |

390120a is the match point. Its 1,378 lines are the rewrite's scrubbing (below), not code. Our 94c3c5f
reappears upstream later as e258b97, rewritten. After 390120a upstream has **494 commits** (one merge), 448 of
them by readmet3xt-lab; the rest are PRs from about 30 authors.

## What the rewrite removed or renamed (context only; none of it adopted)

The user suspects a DMCA motive. What the trees show:

- **Files dropped at the match point:** `apps/victory/src/native_1440p.rs` (the 1440p, upscaler and frame-rate
  patch of the title with its `RETAIL_BUILD` hash), `crates/victory-formats/src/bcpack-tables.bin` (the
  format's decoding tables) and `docs/README-fxceless.md` (the fork lineage's README).
- **Title data moved out of the tree** into "title profiles" the player loads (5c2a370 to 5b56f6e, ac0c9ad):
  shader digests and roles, code patches of shaders, the native output, upscaler route and frame-rate patches,
  and the BCPack tables, read at run time. Without a profile those features are off, said once. The asset policy
  (abea5ad) now refuses profiles in the tree, and the repository caps a file at 768 KiB (a29a48a).
- **Words scrubbed** at the match point and in later passes (6f9b673, f1acda1, b5db10a, c7b98fa, 824ca88):
  "your own copy" became "the installed copy"; "cutscene" and "city" became "heavy scene" and "busy scene";
  log, capture and timeline names, test-PC models and scene descriptions are gone from comments; pipeline
  hashes in the launcher became placeholders (`a5a5000000000002`); `.gitignore` no longer names `*.rpf` and
  `*.awc`, the title's archive and audio extensions. The README was reframed as a generic layer, "not framed
  around one title" (dcb12ae, 3d95434, cecd73f).
- **The VIctory lineage is still named**: `Play-VIctory.cmd` stays, and ports still credit VIctory-NVIDIA,
  VIctory-SandBar and ReVIctory commits (182 "VIctory" mentions at the tip; 282 on our main).
- **A licence fix, not DMCA:** the console-instruction decoder, a GPL-2.0-only port, was rewritten clean-room
  (a33fac4, after a revert pair).
- Every commit's date falls between 2026-11-28 and 12-02, and 447 of the 494 carry readmet3xt-lab's noreply address.

Our main still has what upstream took out: the title's archive names in `.gitignore`, `files.rs` tests,
`docs/esc-menu.md`, `docs/splash.md` and `scripts/setup.ps1`, the in-tree title patch and the BCPack table.
That is a takedown surface of our public fork if upstream's reason was a notice. Not changed here.

## Summary

Status against our main (d634f1c): **have** = already on our main (often ported earlier under another name),
**ported** = taken by this work, off by default, **test first** = useful but large or risky, **next** = useful and
small, not taken yet, **skip** = not relevant here.

| Theme | Upstream commits | Our status | Verdict | Switch (ours) |
|---|---|---|---|---|
| "Failed to allocate upload buffer" at load (#418) | 467bbf6 | ported (76df57e) | **test now** | `VICTORY_BVH_STUB=1`, preset `bvh-stub` |
| Memory pressure by the PC's own size | 804431e, 5a1f779 | ported (ac64660) | **test now**: the fixed rule holds a 32 GB PC under pressure for all of play | `VICTORY_PRESSURE_RELATIVE=1`, `pressure-relative` |
| Texture queue scanned from a copy | e10d6b4 | ported (9d5c42a) | test | `VICTORY_QUEUE_SNAPSHOT=1`, `queue-snapshot` |
| Thin list translation locks | d24e009, a53a646, 16f8d72, 3932299, f56d6bf | ported (834a726); on by default upstream | test (THIN 450-620 ms CPU a frame in the city) | `VICTORY_THIN_SEEN_FIRST`, `_LOOKUPS`, `_VIEWS`, `_QUIET_WRITES` =1, `thin-locks` |
| DirectStorage writes skip the guards' lock | 618da3c | ported (a6cc393); on by default upstream | test | `VICTORY_LOCK_TRIM=1`, `lock-trim` |
| GPU read-only memory out of shader writes | a22f620, 70abcab, 20ee694, 1cbf91b; d060d17 turned it on | ported (0c31541) | **test now**: upstream measured 13-18 ms a frame of flight waits indoors gone | `VICTORY_GPU_RO_SKIP=1` + `_GUARD=1`, `ro-skip` |
| Refreshes without the copy's lock (#367 refresh half) | 1902202, ffba3b7 | ported (ebe6b48); unswitched upstream | **test now**: refreshes are the submitting thread's largest cost | `VICTORY_REFRESH_MIN=1`, `refresh-min` |
| Card copies matched by address sets | 4b1b8da | ported (ff13e7a); unswitched upstream | test | `VICTORY_CARD_SETS=1`, `card-sets` |
| 0.8.3's four launcher defaults | 2f1fb79 | KEEP_SHOWN and TEXTURE_STAGE_MS were here; the other two ported above | **test as a set** (below) | preset `upstream-four` |
| Write watch asking joined within 512 KiB | d435205 | have (`VICTORY_ASK_NEAR`, ReVIctory 9548f07) | - | - |
| Frame generation 14 fps lock, 100 ms pipeline wait, page-file growth as commit, mesh X-only dispatch, neutral pending (#336), EXEC lane guard (#301), miss depth (#368), by-address alive (#333), differential uploads, Present aside, NVIDIA group atomics (#402), card steps aside (#404), warm-bad (#412) | b36cd3e, 03a5791, 89574ee, fcd1fdf, 34550bd, f7d88a9, c96ee2c, d0ec58b, a46a66e, 8713051, e922ac0, 59ce361 | have (ported earlier; #404 as `VICTORY_CARD_REC`, #412 as `VICTORY_SKIP_WARM_BAD`, #287 as `VICTORY_TEXTURE_BLIND_ONCE`, faces as `VICTORY_FACE_KERNELS`, working set as `VICTORY_WORKING_SET=title`) | - | - |
| Journal short, priority tiers, spare cap | 3fc2a34, 1de09ec, 43c3149 | have (same names) | - | - |
| Guards by the 4 KiB page | 1940d6e, b1e11f8, 23a6057 | not taken | **test first**: 570 lines in the write watch's fault path, off upstream; a first drive had 2,900 one-page faults a frame and needed a "hot" follow-up; no frame times given. SandBar port (38 MB a frame copied again, 11 MB of it on changed pages) | upstream `VICTORY_GUARD_PAGES`, `_MOST` (8), `_HOT_MS` |
| Texture streaming fixes | a97c971, 5a76c68 (slots left waiting; they build on d17f181, a texture that could not be made for want of memory tried again, not here; the log of 2026-12-02 has no such texture), 1b2678b (`TEXTURE_BURST`, ours is a different `TEXTURE_BURST_MS`) | not here | **next**, picture: the likeliest upstream help for pop-in and flicker | - |
| Partly streamed textures shown from their first whole level | 8c21d06 + c39afc2; on upstream | ported by perf083, off; differs in two places (docs note below) | test, picture: less black or garbage on near surfaces while streaming | `VICTORY_PARTLY_CLAMP=1`, `partly-clamp` |
| Small packed textures make each other stale | 6cc71c6; the default upstream | ported by perf083, off | test, picture: flat wrong colours on small textures. A new line counts the slots it is about, with the switch off too; the log of 2026-12-02 had 223,569 slots made stale in 19 minutes by every cause | `VICTORY_STALE_TEXTURES=apart`, `stale-apart` |
| A slot whose memory was away as its upload ended | 771655c (+ 1d3c8d7); on upstream | ported by perf083, off | test, picture: objects that stay gray. The new line counts them with the switch off too | `VICTORY_FLIP_REQUEUE=1`, `flip-requeue` |
| Gray stand-ins | 710c7f3 (alpha just under a half: cut-out surfaces are not drawn as sheets), f50668f (1D, 3D and cube views get one; a slot streamed out shows one and goes first when it comes back); on upstream | ported by perf083, off | test, picture: in the log of 2026-12-02 the stand-in was shown 590,869 times in 17 minutes | `VICTORY_NEUTRAL_ALPHA=127`, `VICTORY_NEUTRAL_ALL_KINDS=1`, `VICTORY_GONE_NEUTRAL=1`, `neutral-alpha`, `neutral-kinds` |
| Unbuffered reads at loading | 9bdf3f9: read-only opens go through the host's file cache; on upstream | ported by perf083, off | test for loading time: the author measured start to world 129-139 s -> 47-48 s (7800X3D, 32 GB, SATA SSD). A "title ReadFile" line counts the bursts with the switch off too. The cache is standby memory, which Windows gives back first | `VICTORY_FILE_BUFFERED=1`, `file-buffered` |
| Repeat reads of the title's streaming | 0433dc9, ad49c2d, d406463, and the page counts of ae3dfb3 (a piece read again into a destination that still holds its bytes completes at once); off on upstream | ported by perf083, off | test: on upstream's street drive 9 GB of 36 GB read were distinct. Saves reading and inflating, and the writes that make textures and copies be looked at again. How much repeats here is not known: the line's first number says | `VICTORY_DSTORAGE_SAME=1`, `dstorage-same` |
| Memory pressure side effects | 4197d4d (the list upload pool kept at 64 MB under pressure), 0c552fd (128 MB of scratch chunks kept); on upstream | ported by perf083, off | **test now** on a PC under pressure all play | `VICTORY_LIST_UPLOAD_FLOOR=1`, `VICTORY_SPARE_WARM_MB=128`, `pressure-keep`; with ours, `VICTORY_SWEEP_ASIDE=1`, `sweep-aside`, `pressure-all` |
| Idle card memory let go sooner | 6462865 (`TEXTURES_GONE_MS`, `CARD_WINDOW_IDLE_MS`) | not here | skip: no fps gain given, and `VICTORY_RAM_KEEP_S` bounds the windows | - |
| Pipeline caches growing every launch (#164) | c909a69 (early list forgets keys no run asked for in five runs), 56ee495 (library rebuilt from what a run uses), 8b610ce (warm: at most 8 processes) | not here | later: nothing to trim on this PC yet. On 2026-12-02 the early list held 2,926 of at most 100,000 pipelines and the library was 36 MB. A rebuilt library also drops what a full `warm` made for places not visited | - |
| Descriptor and mapping locks | 6e4cff9 (`VIEWS_SPLIT`, on, and unconditional hash maps), ab22657 (`SHAPE_CACHE`), 9d16e4d (`MAP_ONCE`, worst streaming frame 300-555 to 170-210 ms in VIctory-NVIDIA), 40dc11b (`JOIN_COPIES` across lists) | not here (our `VICTORY_JOIN_COPIES` is another change) | test first: each touches hot shared tables | - |
| Read-only/WC card memory | 9ab484a ... 8e4e1c7 (`CARD_WORDS_KEPT`, turned on and then off again for a kernel-page fault) | not here | skip until upstream settles it | - |
| VRAM savers for small cards | 0aab0c5 (`STREAM_BOUND`), c9d1c41 (`LOOSE_READ`), ee2cc1f... (`WINDOWS_TILED`), abc9aeb | not here | skip on 12 GB (README: about 280 MB less) | - |
| Lock sharding PRs | #433 (host retirement in 64 shards, also named `VICTORY_LOCK_TRIM`), #434 (`VICTORY_GUARD_SHARDED`) | open upstream, not on its main | **test first**, wait for upstream; note #433's switch name collides with 618da3c's | - |
| Launcher | 4114bdc (windows scroll so Play is reachable), 297b05b (two columns on wide screens), 82ce104 ("Clear old" shaders of other builds), a1e44f2, c7fa031 (asks before changing DLSS), 116546b (DLSS Ultra Performance), 5088700 (No limit), 80a880a (mouse curve), 8ccc225 (#293 Streamline folder checked) | partly (Ultra Performance, mouse) | next: 4114bdc and 82ce104 are small and useful; the rest conflicts with our launcher work | - |
| Logging | 786c63c, e341893, 55e804c, 063b07f (#414 long sessions), 36cc08b (`VICTORY_PROFILE` card time by pass) | not here | next, cheap: they would make our A/B rows sharper | - |
| Picture (other) | 3ea0bbe + 7829d3b (`NAN_GUARD`), 9255946 (neon-green probes as garbage), fb2e4ab (`AMBIENT_FLOOR`), 2569b70, bcba355 (`QUERIES` from the card) | not here | test first | - |
| Hardware ray tracing | 07843fd ... 9280e07 (census, P1-P3, `HW_RT`, `HW_RT_LIFT`), hwrt.rs | not here | risky, large; skip | - |
| Title profiles | 5c2a370 ... 5b56f6e | not here | skip (a restructuring for the rewrite; we keep the in-tree patch) | - |
| AMD and other outputs | f18a7a8 ... cb488d7 (FSR on PC, FSR frame generation), d9ee842 + 8da12c0 (black bars), 1d429a6 (#422 3440x1440), 297b05b's 1920x1200, 1a473b4 (FG 5x/6x on RTX 50) | - | skip: not this card or monitor | - |
| Input | d11c239, 5904800 (#420), 4e8ddc3 (#421) | - | skip: Sony pads | - |
| Docs | 4caeda2 (recommended settings by card memory), a015e5a (#151 saves), ddc4e17 (#82 frame generation unlockers) | - | read; the settings table is below | - |

Security read of everything ported: no network, process start, DLL load or file access was added; no build
script changed. 467bbf6 binds the title's imports of the console's `XboxBvhBuilder.dll` to functions of ours that
do nothing and reads the title's pointers only through `ReadProcessMemory`. The GPU read-only skip changes how
the title's own `VirtualProtect` is forwarded (only the CPU bits, with the switch on). The rest are in-process
locks and tables. a22f620 is a port of VIctory-NVIDIA code (GPL-3.0-or-later), 618da3c of MIT-0 code, 1940d6e (not
taken) of SandBar GPL-3.0: all compatible with this repo's GPL-3.0-or-later.

## The slow minutes of 2026-12-02 (agent perf083)

Log `foxhound-20261202-212754.log` (package 590887c, none of the ports above on). From 21:40 to 21:48 the median
frame was 47-71 ms with 390-810 frames a minute over 50 ms. The thread that prepares submissions worked as long as the
frame took, so it is the limit; the card was 64-78 % busy. Its time, averages per frame in ms:

| Minute | Frame (median) | Draws | Asking the watch | Refreshes | Rest of the lists' steps | Planning card steps | Copies on the card | Bytes under flights | Waiting for flights | Free RAM, MB |
|---|---|---|---|---|---|---|---|---|---|---|
| 21:33 (good) | 33.4 | 1,200 | 4.7 | 6.4 | 3.6 | 0.9 | 2.5 | 1.0 | 0.3 | 5,600 |
| 21:36 | 45.6 | 4,600 | 6.9 | 11.5 | 6.8 | 3.9 | 4.3 | 2.1 | 0.3 | 3,600 |
| 21:42 | 52.7 | 6,600 | 8.1 | 13.3 | 7.1 | 5.7 | 4.4 | 2.5 | 2.4 | 3,300 |
| 21:44 | 58.7 | 8,100 | 10.3 | 16.5 | 7.9 | 5.5 | 4.6 | 2.1 | 1.8 | 2,100 |
| 21:47 (worst) | 71.3 | 10,200 | 12.3 | 19.6 | 10.0 | 6.8 | 5.0 | 2.3 | 4.8 | 1,060 |
| 21:49 (over) | 37.7 | 3,700 | 6.0 | 9.3 | 5.9 | 2.9 | 3.1 | 1.7 | 1.2 | 3,800 |

What this says:

- **The median is draws, not memory.** The time follows the draw count (1,200 to 10,200) in every part. 21:36 was slow
  at 4,600 draws before the pressure began.
- **Refreshes and asking are half of it,** and the windows of title memory are the part that grows fastest: their
  asking and planning went from 2.7 to 20.1 ms a frame of thread time, the taking from 1.9 to 12.6 ms for 5.6 to 35 MB.
  Their share of title memory pages out of the working set rose from 33 % to 68 %; the copies' own pages were 0 % out,
  so `VICTORY_WINDOW_LOCK_MB` (docs/window-refresh.md) has **nothing to lock here**.
- **The sweep makes hitches, not the median.** 45 "a slow sweep" lines, 25-99 ms each, settle mostly 0, at most one
  sweep in 1.5 s: under 3 % of the time, but each lands whole on one frame. The long parts are "trims under pressure"
  (2-60 ms) and "idle copies of title memory" (14-78 ms), which was the recycled exact copies freed at once plus the
  windows' table searched under its exclusive lock. `VICTORY_SWEEP_AHEAD` removes only the settle, and nothing upstream
  moves these two off the thread, so `VICTORY_SWEEP_ASIDE=1` here does. The slow-sweep line now tells the two apart.
- **The relative pressure rule would not have ended the pressure.** It enters at 1.9 GB free and leaves at 3.2; the
  slow minutes had 1.0-2.5. It would have kept 21:36 to 21:43 out of it.
- The views' and the texture queue's locks cost little: 89 ms and 14 ms in 5 s over all threads.

What was done about it is in the table above and the presets of docs/ab-testing.md. For the median, the switches that
touch the largest parts are ones ported before: `REFRESH_MIN`, `GPU_RO_SKIP` + `_GUARD`, `ASK_NEAR`, `CARD_SETS`,
`CLEAN_WORDS`.

## Where the ports of perf083 differ from upstream

- **PARTLY_CLAMP.** A view of a texture's small levels alone, all there, does not bring the detailed levels back
  (upstream shows them all then, so two slots with different views could leave the detailed one black). And a texture
  that a draw's table uploaded whole since is given its levels back too (upstream leaves it coarse). A texture whose
  levels move is never uploaded on the copy queue ahead of the lists. Upstream's `partly_watch` statistics were not taken.

- **FLIP_REQUEUE, NEUTRAL_*, GONE_NEUTRAL, FILE_BUFFERED** are off here unless set, and on upstream; their counters and
  log lines are there with the switches off too. FILE_BUFFERED does not read a null path for its log line.
- **DSTORAGE_SAME** takes only the page counts of ae3dfb3, not its `READS_AGAIN` lines. It asks whether the card may have
  written the destination in a *copy* of title memory. It was not tried together with `VICTORY_PLACED_READS=1`: test
  the two apart first.

## The four "texture and memory settings on for everyone" (2f1fb79)

Upstream 0.8.3's launcher sets, for everyone (the code's defaults stay off):

| Setting | What | Here before this work | Now |
|---|---|---|---|
| `VICTORY_KEEP_SHOWN=2` | a slot written with another texture keeps showing the old one until the new one is up, not grey | have (preset `keep-shown-2`, unmeasured) | - |
| `VICTORY_QUEUE_SNAPSHOT=1` | the texture pass scans a copy of its queue | missing | ported, off |
| `VICTORY_TEXTURE_STAGE_MS=24` | texture passes may take 24 ms, not 16 | have (our launcher sets 16) | - |
| `VICTORY_PRESSURE_RELATIVE=1` (over 16 GB of RAM) | pressure by the PC's own size | missing | ported, off |

Upstream's measurement, short drives at Recommended on a 12 GB RTX card with 32 GB (this PC's class), median /
slowest tenth: **19.9 / 17.1 fps** without them, 22.9 / 20.2 with KEEP_SHOWN=2 alone, **25.1 / 18.9** with all four.
That is evidence, but from short drives on one PC, and the slowest tenth fell from KEEP_SHOWN alone to all four.

**Recommendation:** do not put them in launcher.ini's set yet. Run `.\scripts\ab-test.ps1 -Variants
base,upstream-four` (A-B-B-A) first, then `keep-shown-2` alone against `upstream-four`; if all four hold their fps
gain without a worse slowest tenth or more hard faults here, add them to the launcher's base switches (as upstream
did) with `PRESSURE_RELATIVE` only above 16 GB. TEXTURE_STAGE_MS=24 gives the texture pass more of a CPU-bound
frame; upstream itself says to try 16 on a CPU-limited PC if streaming feels heavier.

## Upstream's recommended settings by card memory (4caeda2)

For 12 GB with 32 GB of RAM, the one row upstream tested: Series X at 2560x1440, DLSS Balanced, VRAM limit Auto,
**Frame Generation off unless 30 fps are rendered steadily without it** (the statistics panel, F3), frame rate 30;
about 25 fps median, slowest tenth about 19, indoors about 31. This PC runs Frame Generation on at 23-24 rendered
fps; upstream's advice is to turn it off there. 16 GB of RAM: Series S, `WINDOW_KB=1024`, `WINDOW_TAILS=1`, and a
page file of at least 40 GB on an SSD. Small cards (6-8 GB): under 30 fps at any mode; Ultra Performance is not
picked (it saves under 1 ms of the card's fixed work and makes thin detail flicker).

## Testing

Each preset is in `scripts/ab-test.ps1` and `docs/ab-testing.md`. In order of value for this PC: `bvh-stub` (load a
save and a busy scene several times: does "Failed to allocate upload buffer" go?), `ro-skip`, `refresh-min`,
`pressure-relative`, `upstream-four`, `thin-locks`, `card-sets`, `queue-snapshot`, `lock-trim`. None changes a shader's
translation, so none prepares the shaders again.
