# A/B test: runs your copy of the title several times with different sets of switches, in an interleaved order
# (A B B A, or A B C C B A, repeated), stops each run after a fixed time and keeps every run's log. Then
# scripts\ab-summary.py puts the runs side by side. docs\ab-testing.md walks through a first session.
#
#   .\scripts\ab-test.ps1 -List                                              the presets
#   .\scripts\ab-test.ps1 -Exe 'E:\Game\MyCopy' -Variants base,prep-split     A = base, B = prep-split, A B B A
#   .\scripts\ab-test.ps1 -Exe ... -Variants base,prep-split -Repeat 2 -Seconds 300 -Warmup 30
#   .\scripts\ab-test.ps1 -Exe ... -Variants base,mine -Custom @{ mine = @{ VICTORY_SOMETHING = '1' } }
#   .\scripts\ab-test.ps1 -Exe ... -Variants card-unset,card-64,card-256 -Auto
#
# Every run starts with play-foxhound.ps1's switch set (plus -Dlss, -FrameGen, -Res, -Fps, -Build as given here),
# then the variant's switches on top, plus VICTORY_BENCHMARK=1 so that every frame's time is logged. Before the
# first run, shaders and pipelines are prepared once per variant (play-foxhound.ps1 -PrepareOnly), so no run
# translates while it is measured.
#
# A run: the title starts; you load your save and go to the start of your route; you press Enter in this window;
# the run then lasts -Warmup + -Seconds (the warm-up is left out of the numbers) and the title is closed. With
# -Auto nothing is asked: the clock starts at the first frame shown (for a scene the title reaches by itself).
#
# Logs go to %LOCALAPPDATA%\foxhound\ab-results\<date-time>\, never into the repository. Run from a normal
# window, not as administrator.
param(
    [string]$Exe,
    # Names of presets (below, or -List) or of -Custom entries; the first is the one the others are compared with.
    [string[]]$Variants = @('base', 'prep-split'),
    # Your own variants: @{ name = @{ VICTORY_X = '1'; ... }; ... }. A name equal to a preset's replaces it.
    [hashtable]$Custom = @{},
    # Seconds measured in each run, after the warm-up.
    [ValidateRange(10, 7200)][int]$Seconds = 180,
    # Seconds at the start of each run left out of the numbers (scene still streaming in, caches cold).
    [ValidateRange(0, 600)][int]$Warmup = 20,
    # How many times the whole interleaved block (A B B A) is run.
    [ValidateRange(1, 20)][int]$Repeat = 1,
    # Seconds of rest between runs (the processor and card cool down a little; the disk settles).
    [ValidateRange(0, 600)][int]$Rest = 15,
    # Measuring starts at the first frame shown, without asking for Enter.
    [switch]$Auto,
    # Passed to play-foxhound.ps1 for every run.
    [ValidateSet('diag', 'release')][string]$Build = 'release',
    [ValidateSet('1440', '3440', '1080to1440', '4k')][string]$Res = '1440',
    [ValidateSet('off', 'dlaa', 'quality', 'balanced', 'performance')][string]$Dlss = 'balanced',
    [switch]$FrameGen,
    [switch]$SeriesS,
    [ValidateRange(0, 1000)][int]$Fps = 0,
    # The process priority of the title (the launcher's recommended setting is High).
    [ValidateSet('Normal', 'AboveNormal', 'High')][string]$Priority = 'High',
    # Skips preparing shaders and pipelines before the first run.
    [switch]$NoPrepare,
    # Prints the presets and what they set, and stops.
    [switch]$List
)

# The presets. Each is a set of switches put on top of play-foxhound.ps1's; '0' switches off what that script
# sets. Add your own here (one line each) or pass -Custom.
$presets = [ordered]@{
    'base'          = @{}
    # docs/split-preparing-thread.md: the lists' preludes recorded by the sending thread
    'prep-split'    = @{ VICTORY_PREP_SPLIT = '1' }
    # docs/placed-reads.md: fills that read a copy's destination done on the card (run 8 times or more: the
    # picture fault showed in 2 runs of 4)
    'placed-reads'  = @{ VICTORY_PLACED_READS = '1' }
    # docs/placed-reads.md: the same with the faults left after its first guards closed (VICTORY_PLACED_SAFE; 8+ runs, skin and dark water)
    'placed-reads-safe' = @{ VICTORY_PLACED_READS = '1'; VICTORY_PLACED_SAFE = '1' }
    # docs/leila-ports.md (leila): small placed copies taken as the title's own under flights (Leila 0010; run 8+ times, watch skin and dark water)
    'placed-title'  = @{ VICTORY_PLACED_TITLE = '1' }
    # docs/leila-ports.md: the write watch's clean check a word of 64 blocks at a time (Leila 0029)
    'clean-words'   = @{ VICTORY_CLEAN_WORDS = '1' }
    # docs/leila-ports.md: sweeps behind flights every 15 s while memory is not pressed (Leila 0007; compare p99 and frames over 50 ms)
    'sweep-15s'     = @{ VICTORY_SWEEP_EVERY_MS = '15000' }
    # docs/leila-ports.md: pipelines whose static samplers were all primed kept in the library (Leila 0006; boot, and look at the cutscene grading)
    'library-primed' = @{ VICTORY_LIBRARY_PRIMED = '1' }
    # docs/leila-ports.md: the indirect-light stand-ins' depth state and per-channel scrub (Leila 0023, 0024; a picture check)
    'ambient-fixes' = @{ VICTORY_AMBIENT_DEPTH_STATE = '1'; VICTORY_AMBIENT_SCRUB = 'channel' }
    # docs/leila-ports.md: null views one texel, pixel colours held to the HDR range (Leila 0011 c, d + 0013; retranslates; look at the sun and water)
    'console-ranges' = @{ VICTORY_NULL_VIEW_SIZE = '1'; VICTORY_HDR_CLAMP = '1' }
    # docs/card-buffers.md: which title buffers get their copy in the card's memory (play-foxhound sets 64;
    # 0 counts as unset)
    'card-unset'    = @{ VICTORY_CARD_BUFFERS_MIN_KB = '0' }
    'card-64'       = @{ VICTORY_CARD_BUFFERS_MIN_KB = '64' }
    'card-256'      = @{ VICTORY_CARD_BUFFERS_MIN_KB = '256' }
    # The title's commit books, a line each minute (any build; docs/memory-commit.md), and in diagnostics
    # builds also the address-space walk behind the memory map line. Both cost time themselves: read memory
    # with it, never frame times
    'memory-map'    = @{ VICTORY_MEMORY_MAP = '1' }
    # Host memory (docs/memory-commit.md), each with the cheap host memory line a minute (VICTORY_RAM_LINE):
    # what the process holds and what each switch let go. Compare process commit and frame times with base
    'ram-line'      = @{ VICTORY_RAM_LINE = '1' }
    'list-idle'     = @{ VICTORY_RAM_LINE = '1'; VICTORY_LIST_IDLE_S = '30' }
    'scratch-idle'  = @{ VICTORY_RAM_LINE = '1'; VICTORY_SCRATCH_IDLE_S = '30' }
    'alloc-match'   = @{ VICTORY_RAM_LINE = '1'; VICTORY_ALLOCATOR_MATCH = '1' }
    'ram-keep'      = @{ VICTORY_RAM_LINE = '1'; VICTORY_RAM_KEEP_S = '30' }
    'window-1m'     = @{ VICTORY_RAM_LINE = '1'; VICTORY_WINDOW_KB = '1024' }
    'window-tails'  = @{ VICTORY_RAM_LINE = '1'; VICTORY_WINDOW_KB = '1024'; VICTORY_WINDOW_TAILS = '1' }
    'ram-lean'      = @{ VICTORY_RAM_LINE = '1'; VICTORY_LIST_IDLE_S = '30'; VICTORY_SCRATCH_IDLE_S = '30'; VICTORY_ALLOCATOR_MATCH = '1'; VICTORY_RAM_KEEP_S = '30'; VICTORY_WINDOW_KB = '1024'; VICTORY_WINDOW_TAILS = '1' }
    # Round 4 (docs/memory-commit.md, "Fourth round"): allocators grown past 2,048 title calls let go after their
    # run; our heap purged every 10 s; and both on top of ram-lean
    'alloc-most'    = @{ VICTORY_RAM_LINE = '1'; VICTORY_ALLOCATOR_MOST = '2048' }
    'heap-purge'    = @{ VICTORY_RAM_LINE = '1'; VICTORY_HEAP_PURGE_S = '10' }
    'ram-lean2'     = @{ VICTORY_RAM_LINE = '1'; VICTORY_LIST_IDLE_S = '30'; VICTORY_SCRATCH_IDLE_S = '30'; VICTORY_ALLOCATOR_MATCH = '1'; VICTORY_RAM_KEEP_S = '30'; VICTORY_WINDOW_KB = '1024'; VICTORY_WINDOW_TAILS = '1'; VICTORY_ALLOCATOR_MOST = '2048'; VICTORY_HEAP_PURGE_S = '10' }
    # Round 5 (docs/memory-commit.md, "Fifth round"): a soft floor under the process's working set, so Windows
    # trims other programs and its caches first; 18 GB for a 32 GB PC (in play the working set was 14.7-21.4 GB),
    # 20 GB to see whether more pays
    'ws-floor'      = @{ VICTORY_RAM_LINE = '1'; VICTORY_WS_FLOOR_MB = '18432' }
    'ws-floor-20'   = @{ VICTORY_RAM_LINE = '1'; VICTORY_WS_FLOOR_MB = '20480' }
    # Upstream PR candidates (docs/pr-candidates.md), off by default until measured:
    # #404, the list of steps done on the card recorded on a thread of its own
    'card-rec'      = @{ VICTORY_CARD_REC = '1' }
    # #287, a texture's blind hash done once a frame while it finds the texture unchanged (may be a frame stale)
    'blind-once'    = @{ VICTORY_TEXTURE_BLIND_ONCE = '1' }
    # #337, the lists' preludes recorded in parallel (pairs with VICTORY_PREP_SPLIT)
    'preludes-wide' = @{ VICTORY_PRELUDES_WIDE = '1' }
    'split-wide'    = @{ VICTORY_PREP_SPLIT = '1'; VICTORY_PRELUDES_WIDE = '1' }
    # #358, the HUD and menus at their size on the Series X 1440p profile (a picture fix: look, don't time)
    'ui-1440p'      = @{ VICTORY_LEGACY_UI_1440P = '1' }
    # #378, the head blend-shape mapping made at first use and face kernels without LDS bounds (a picture fix)
    'faces'         = @{ VICTORY_FACE_KERNELS = '1' }
    # #322, the sweep behind the flights: no settle every 1.5 s with the relay (read the slow-sweep line and p99)
    'sweep-ahead'   = @{ VICTORY_SWEEP_AHEAD = '1' }
    # #412, pipelines named in warm-bad.txt left out in play (their draws dropped) instead of compiled
    'skip-warm-bad' = @{ VICTORY_SKIP_WARM_BAD = '1' }
    # docs/vram-textures.md: never-uploaded textures before looks again; textures shown elsewhere looked at for good
    'fresh-first'   = @{ VICTORY_FRESH_FIRST = '1' }
    'recheck-shown' = @{ VICTORY_RECHECK_SHOWN = '1' }
    # both, plus DLSS Performance's smaller scene targets (a different picture: compare with base at -Dlss performance)
    'vram-fit'      = @{ VICTORY_FRESH_FIRST = '1'; VICTORY_RECHECK_SHOWN = '1'; VICTORY_DLSS_MODE = 'performance' }
    # docs/splash.md: the startup intro movie skipped (a boot-time change: compare the time to the first world frame)
    'skip-intro'    = @{ VICTORY_SKIP_INTRO = '1' }
    # docs/revictory-ports.md (ports2): write-watch ranges joined only under 512 KiB apart, on every asking
    'ask-near'      = @{ VICTORY_ASK_NEAR = '1' }
    # docs/revictory-ports.md: a title buffer's first copy made outside the buffer map's lock
    'copy-unlocked' = @{ VICTORY_COPY_OUTSIDE_LOCK = '1' }
    # docs/revictory-ports.md: 4096 remembered buffer lookups a thread, not 1024
    'found-wide'    = @{ VICTORY_FOUND_WIDE = '1' }
    # docs/revictory-ports.md: the refresh helpers' jobs counted done on an atomic, not a lock
    'wide-latch'    = @{ VICTORY_WIDE_LATCH = '1' }
    # docs/revictory-ports.md: cube array reads as cube arrays (a picture fix in reflections: look, don't time; retranslates)
    'cube-arrays'   = @{ VICTORY_CUBE_ARRAYS = '1' }
    # docs/dropped-draws.md: conversions and SCC as the console's ISA has them (ReVIctory a892756, 9c99926; translates every shader again once)
    'isa-exact'     = @{ VICTORY_ISA_EXACT = '1' }
    # docs/revictory-ports.md (submit): the title's cache-flush list in the call of the lists around it (ReVIctory 59143e2)
    'submit-merge'  = @{ VICTORY_TITLE_SUBMIT_MERGE = '1' }
    # docs/revictory-ports.md (submit): the lists folded on the helpers while the submitting thread waits (ReVIctory 193c2f3)
    'plan-ahead'    = @{ VICTORY_PLAN_AHEAD = '1' }
    # docs/revictory-ports.md (io): the title's physical pages in 64 MB sections (ReVIctory PR #3)
    'sections-64'   = @{ VICTORY_SECTION_MB = '64' }
    # docs/revictory-ports.md (io): DirectStorage oldest batch first, one wake per read (ReVIctory f49e421)
    'ds-order'      = @{ VICTORY_DSTORAGE_ORDER = 'oldest'; VICTORY_DSTORAGE_WAKE = 'one' }
    # docs/revictory-ports.md (io): BCPack unpacked 16 lanes at a time with AVX2 (ReVIctory 89a8e2b)
    'bcpack-simd'   = @{ VICTORY_BCPACK_SIMD = '1' }
    # docs/city-drops.md: the title's threads wait at most 100 ms a frame for pipelines made in play, not 500
    'pipe-wait-100' = @{ VICTORY_PIPELINE_WAIT_MS = '100' }
    # docs/city-drops.md: the submitting thread's parts that grow with a city's draws (write-watch asks, refreshes, card steps)
    'city-cpu'      = @{ VICTORY_ASK_NEAR = '1'; VICTORY_FOUND_WIDE = '1'; VICTORY_WIDE_LATCH = '1'; VICTORY_COPY_OUTSIDE_LOCK = '1'; VICTORY_PLAN_AHEAD = '1'; VICTORY_CARD_REC = '1' }
    # docs/texture-popin.md: looks again at whole uploads after the fresh slots in the queue's cut of 4,096
    'looks-last'    = @{ VICTORY_LOOKS_LAST = '1' }
    # docs/texture-popin.md: 24 ms a frame for the texture pass in the first 3 s of a scene's backlog (costs frame time then)
    'tex-burst'     = @{ VICTORY_TEXTURE_BURST_MS = '24' }
    # docs/texture-popin.md: both, plus the title's streaming switches (DirectStorage order and wake, AVX2 BCPack)
    'popin'         = @{ VICTORY_LOOKS_LAST = '1'; VICTORY_TEXTURE_BURST_MS = '24'; VICTORY_DSTORAGE_ORDER = 'oldest'; VICTORY_DSTORAGE_WAKE = 'one'; VICTORY_BCPACK_SIMD = '1' }
    # docs/texture-popin.md: a slot keeps its old texture of the same dimension, not gray, while the new one uploads (flicker)
    'keep-shown-2'  = @{ VICTORY_KEEP_SHOWN = '2' }
    # docs/texture-popin.md, 'The session of 21:27': flicker while a scene streams in, and the drive's small reads.
    'keep-shown-3'  = @{ VICTORY_KEEP_SHOWN = '3' }
    'textures-land' = @{ VICTORY_KEEP_SHOWN = '3'; VICTORY_TEXTURES_LAND_US = '2000' }
    'dstorage-widen' = @{ VICTORY_DSTORAGE_WIDEN_KB = '32' }
    'dstorage-join' = @{ VICTORY_DSTORAGE_JOIN_KB = '128'; VICTORY_DSTORAGE_WIDEN_KB = '32' }
    'show-ready'    = @{ VICTORY_SHOW_READY = '1' }
    'copied-keep'   = @{ VICTORY_COPIED_KEEP = '1' }
    'writes-elsewhere' = @{ VICTORY_WRITES_ELSEWHERE = '1' }
    'bcpack-check'  = @{ VICTORY_BCPACK_SIMD = 'check' }
    # docs/city-drops.md ("A frame of 5.2 seconds"): long frames' first uses of pipelines, and hard faults
    'first-use'     = @{ VICTORY_FIRST_USE = '1' }
    'written-neutral' = @{ VICTORY_WRITTEN_NEUTRAL = '1' }
    'written-ready' = @{ VICTORY_WRITTEN_NEUTRAL = '2' }
    'slots-written' = @{ VICTORY_WRITTEN_NEUTRAL = '2'; VICTORY_STALE_TEXTURES = 'apart'; VICTORY_STALE_LATER = '8'; VICTORY_SHOW_READY = '1'; VICTORY_KEEP_SHOWN = '3'; VICTORY_TEXTURES_LAND_US = '2000' }
    'slot-watch'    = @{ VICTORY_SLOT_WATCH = '20' }
    'textures-prompt' = @{ VICTORY_SHOW_READY = '1'; VICTORY_KEEP_SHOWN = '3'; VICTORY_TEXTURES_LAND_US = '2000' }
    # docs/texture-popin.md: the title told its own heaps as its memory use, not the process's commit
    'ws-title'      = @{ VICTORY_WORKING_SET = 'title' }
    # docs/cpu3.md: a submission's write-watch asking made on 4 threads, a run of pages to each
    'ask-wide'      = @{ VICTORY_ASK_WIDE = '4' }
    # docs/macbox-ports.md: write-watch runs cut where the kernel is known to refuse them (after macbox-gdk)
    'ask-walls'     = @{ VICTORY_ASK_WALLS = '1' }
    # docs/window-refresh.md: the windows' CPU-side pages a refresh copied into kept in the working set, up to 512 MB
    'window-lock'   = @{ VICTORY_WINDOW_LOCK_MB = '512' }
    # docs/cpu3.md: a flush's refreshes that copy something taken one at a time by whichever thread is free, not by slices of 128
    'refresh-sieve' = @{ VICTORY_REFRESH_SIEVE = '1' }
    # docs/pr-candidates.md (#301): empty-EXEC skips kept in front of loops that test an inactive lane (a hang fix; retranslates)
    'exec-lane-guard' = @{ VICTORY_EXEC_LANE_GUARD = '1' }
    # docs/pr-candidates.md (#336): compressed textures not there yet show the neutral texture, not zeros (green flashes)
    'neutral-pending' = @{ VICTORY_NEUTRAL_PENDING = '1' }
    # docs/pr-candidates.md (#368): the reflections stand-in reads the frame's depth plane first (white-blue grain indoors)
    'miss-depth-frame' = @{ VICTORY_AMBIENT_MISS_DEPTH = 'frame' }
    # docs/upstream-083.md (upstream 467bbf6, #418): the structure-builder library's builds, copies and rehydrations skipped ("Failed to allocate upload buffer" at load)
    'bvh-stub'      = @{ VICTORY_BVH_STUB = '1' }
    # docs/upstream-083.md (upstream 804431e): host memory pressure by the PC's own sizes; a graded texture cut (one of upstream 0.8.3's four launcher defaults)
    'pressure-relative' = @{ VICTORY_PRESSURE_RELATIVE = '1' }
    # docs/upstream-083.md (upstream e10d6b4): the texture pass scans a copy of the queue without its lock (one of upstream 0.8.3's four launcher defaults)
    'queue-snapshot' = @{ VICTORY_QUEUE_SNAPSHOT = '1' }
    # docs/upstream-083.md (upstream d24e009, a53a646, 16f8d72, f56d6bf): the list translators' global locks and shared writes per draw left out (on by default upstream)
    'thin-locks'    = @{ VICTORY_THIN_SEEN_FIRST = '1'; VICTORY_THIN_LOOKUPS = '1'; VICTORY_THIN_VIEWS = '1'; VICTORY_THIN_QUIET_WRITES = '1' }
    # docs/upstream-083.md (upstream 618da3c): DirectStorage's writes skip the guards' lock where nothing is guarded (on by default upstream)
    'lock-trim'     = @{ VICTORY_LOCK_TRIM = '1' }
    # docs/upstream-083.md (upstream a22f620, 70abcab, 20ee694, 1cbf91b): shader writes leave out GPU read-only title memory, with the guard (on by default upstream since d060d17)
    'ro-skip'       = @{ VICTORY_GPU_RO_SKIP = '1'; VICTORY_GPU_RO_GUARD = '1' }
    # docs/upstream-083.md (upstream 1902202, #367 refresh half, + ffba3b7): refreshes confirm unchanged copies without their lock
    'refresh-min'   = @{ VICTORY_REFRESH_MIN = '1' }
    # docs/upstream-083.md (upstream 4b1b8da): a submission's copies in card memory matched by address sets, not scans
    'card-sets'     = @{ VICTORY_CARD_SETS = '1' }
    # docs/upstream-083.md (upstream 2f1fb79): 0.8.3's four texture and memory settings that its launcher sets for everyone
    'upstream-four' = @{ VICTORY_KEEP_SHOWN = '2'; VICTORY_QUEUE_SNAPSHOT = '1'; VICTORY_TEXTURE_STAGE_MS = '24'; VICTORY_PRESSURE_RELATIVE = '1' }
    # docs/upstream-083.md (ours): what the sweep lets go of under memory pressure dropped by the bury thread
    'sweep-aside'   = @{ VICTORY_SWEEP_ASIDE = '1' }
    # docs/upstream-083.md (upstream 0c552fd, 4197d4d): pools of buffers in use kept through memory pressure
    'pressure-keep' = @{ VICTORY_SPARE_WARM_MB = '128'; VICTORY_LIST_UPLOAD_FLOOR = '1' }
    # the three above with pressure by the PC's own size: what a 32 GB PC would run with
    'pressure-all'  = @{ VICTORY_SWEEP_ASIDE = '1'; VICTORY_SPARE_WARM_MB = '128'; VICTORY_LIST_UPLOAD_FLOOR = '1'; VICTORY_PRESSURE_RELATIVE = '1' }
    # docs/upstream-083.md (upstream 8c21d06, c39afc2): a texture not all mapped yet shown from its first whole level (a picture fix: look)
    'partly-clamp'  = @{ VICTORY_PARTLY_CLAMP = '1' }
    # docs/upstream-083.md (upstream 6cc71c6): small textures packed in one 4 KiB block no longer make each other's slots null (a picture fix)
    'stale-apart'   = @{ VICTORY_STALE_TEXTURES = 'apart' }
    # docs/upstream-083.md (upstream 771655c): a slot whose memory was away the moment its upload ended goes back into the texture queue (a picture fix)
    'flip-requeue'  = @{ VICTORY_FLIP_REQUEUE = '1' }
    # docs/upstream-083.md (upstream 710c7f3): the gray stand-in's alpha just under a half, so cut-out surfaces are not drawn while they stream (a picture fix)
    'neutral-alpha' = @{ VICTORY_NEUTRAL_ALPHA = '127' }
    # docs/upstream-083.md (upstream 710c7f3, f50668f): gray stand-ins for volumes and cubes too, and for slots streamed out (a picture fix)
    'neutral-kinds' = @{ VICTORY_NEUTRAL_ALPHA = '127'; VICTORY_NEUTRAL_ALL_KINDS = '1'; VICTORY_GONE_NEUTRAL = '1' }
    # docs/upstream-083.md: upstream's texture-streaming picture fixes together, as upstream 0.8.3 runs with them
    'streaming-fixes' = @{ VICTORY_PARTLY_CLAMP = '1'; VICTORY_STALE_TEXTURES = 'apart'; VICTORY_FLIP_REQUEUE = '1'; VICTORY_NEUTRAL_ALPHA = '127'; VICTORY_NEUTRAL_ALL_KINDS = '1'; VICTORY_GONE_NEUTRAL = '1' }
    # docs/upstream-083.md (upstream 9bdf3f9): the title's read-only files read through Windows' file cache (loading time)
    'file-buffered' = @{ VICTORY_FILE_BUFFERED = '1' }
    # docs/splash.md "Reading ahead": the pieces of files the last boot read in its first 60 s read ahead into the file cache (run scripts\cold-cache.ps1 before each run for a cold boot)
    'prefetch'      = @{ VICTORY_FILE_BUFFERED = '1'; VICTORY_PREFETCH = 'auto'; VICTORY_READ_STATS = '1' }
    # docs/upstream-083.md (upstream 0433dc9, ad49c2d, d406463): file pieces read again into memory that still holds them complete at once
    'dstorage-same' = @{ VICTORY_DSTORAGE_SAME = '1' }
    # docs/macbox-ports.md (macbox-gdk table_memo.rs, 6dc67af): table entries a list prepared already skipped while nothing they depend on changed
    'table-memo'    = @{ VICTORY_TABLE_MEMO = '1' }
    # the same switch counting and timing only (every entry prepared; the would-be skips checked): the A side for 'table-memo'
    'table-memo-verify' = @{ VICTORY_TABLE_MEMO = 'verify' }
    # docs/macbox-ports.md (macbox-gdk MACBOX_READ_STATS): the title's file reads by file, every 30 s (no speed-up: which files to move)
    'read-stats'    = @{ VICTORY_READ_STATS = '1' }
    # docs/macbox-ports.md (macbox-gdk's request buffers): DirectStorage buffers kept for the next requests
    'ds-scratch'    = @{ VICTORY_DSTORAGE_SCRATCH_MB = '128' }
    # docs/macbox-ports.md: 32 DirectStorage workers, twice the reads in flight to the drive
    'ds-workers-32' = @{ VICTORY_DSTORAGE_WORKERS = '32' }
}

$repo = Split-Path $PSScriptRoot -Parent
$play = Join-Path $PSScriptRoot 'play-foxhound.ps1'
foreach ($k in $Custom.Keys) { $presets[$k] = $Custom[$k] }

if ($List) {
    foreach ($name in $presets.Keys) {
        $set = $presets[$name]
        $text = if ($set.Count) { ($set.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' ' } else { '(play-foxhound.ps1''s switches only)' }
        '{0,-14} {1}' -f $name, $text
    }
    return
}
if (-not $Exe) { Write-Host 'Give the title: -Exe <folder or .exe>. -List shows the presets.'; return }
$unknown = @($Variants | Where-Object { -not $presets.Contains($_) })
if ($unknown.Count) { Write-Host "Unknown variant(s): $($unknown -join ', '). -List shows the presets; -Custom adds your own."; return }
if (@($Variants | Select-Object -Unique).Count -ne $Variants.Count) { Write-Host 'A variant is named twice.'; return }
if ($Variants.Count -lt 2) { Write-Host 'Give two variants or more (the first is the one compared with).'; return }
$victory = Join-Path $repo "target\$Build\victory.exe"
if (-not (Test-Path $victory)) { Write-Host "No $victory. Build it first (README)."; return }
if (-not (Test-Path -LiteralPath $Exe)) { Write-Host "No $Exe."; return }
# A folder in place of the executable: the one .exe in it (as play-foxhound.ps1 picks it).
if (Test-Path -LiteralPath $Exe -PathType Container) {
    $found = @(Get-ChildItem -LiteralPath $Exe -Filter *.exe -File)
    if ($found.Count -gt 1) { $found = @($found | Where-Object Name -like 'game*') }
    if ($found.Count -ne 1) { Write-Host "$Exe is a folder without one clear executable: give the title's .exe."; return }
    $Exe = $found[0].FullName
}

# The order: A B, then B A (A B C C B A for three), the whole block -Repeat times.
$block = @($Variants) + @($Variants[($Variants.Count - 1)..0])
$order = @(); for ($r = 0; $r -lt $Repeat; $r++) { $order += $block }
$perRun = $Warmup + $Seconds
$out = Join-Path $env:LOCALAPPDATA ('foxhound\ab-results\{0:yyyyMMdd-HHmmss}' -f (Get-Date))
New-Item -ItemType Directory -Force $out | Out-Null

# What every run is started with, passed through to play-foxhound.ps1.
function Play-Args([hashtable]$more) {
    $a = @{ Exe = $Exe; Build = $Build; Res = $Res; Dlss = $Dlss; More = $more }
    if ($FrameGen) { $a.FrameGen = $true }
    if ($SeriesS) { $a.SeriesS = $true }
    if ($Fps -gt 0) { $a.Fps = $Fps }
    $a
}
function Variant-Switches([string]$name) {
    $more = @{ VICTORY_BENCHMARK = '1' }
    foreach ($e in $presets[$name].GetEnumerator()) { $more[$e.Name] = [string]$e.Value }
    $more
}
# Sets this window's VICTORY_* variables to the run's (play-foxhound.ps1 clears the old ones and sets its own;
# with -PrepareOnly -NoPrepare it does only that).
function Set-Switches([string]$name) {
    $a = Play-Args (Variant-Switches $name)
    & $play @a -PrepareOnly -NoPrepare | Out-Null
}
# Whether the run's output so far has a frame-time line (read without blocking the run's writing).
function Test-Shown([string]$file) {
    try {
        $s = [IO.File]::Open($file, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
        try { return ([IO.StreamReader]::new($s)).ReadToEnd().Contains('frame times:') } finally { $s.Dispose() }
    } catch { return $false }
}
function Switch-Text {
    (Get-ChildItem Env:VICTORY_* | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '
}

$minutes = [math]::Ceiling(($order.Count * ($perRun + 60 + $Rest)) / 60)
Write-Host "A/B test: $($order.Count) runs in the order $($order -join ' '), each $Warmup s warm-up + $Seconds s measured."
Write-Host "About $minutes minutes plus loading. Results: $out"
$plan = @(
    "# ab-test $(Get-Date -Format s); exe=$Exe build=$Build res=$Res dlss=$Dlss framegen=$FrameGen seriess=$SeriesS fps=$Fps priority=$Priority"
    "# warmup=$Warmup seconds=$Seconds repeat=$Repeat auto=$Auto order: $($order -join ' ')"
)
foreach ($name in $Variants) {
    $set = $presets[$name]
    $plan += "variant $name : " + (($set.GetEnumerator() | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' ')
}
[IO.File]::WriteAllLines((Join-Path $out 'plan.txt'), $plan)

# Saved so that the window's own switches come back at the end.
$saved = @(Get-ChildItem Env:VICTORY_* -ErrorAction SilentlyContinue | ForEach-Object { [pscustomobject]@{ Name = $_.Name; Value = $_.Value } })
try {
    if (-not $NoPrepare) {
        foreach ($name in $Variants) {
            Write-Host "Preparing shaders and pipelines for '$name'..."
            $a = Play-Args (Variant-Switches $name)
            & $play @a -PrepareOnly
        }
    }
    $n = 0
    foreach ($name in $order) {
        $n++
        Set-Switches $name
        $switches = Switch-Text
        $log = Join-Path $out ('{0:D2}-{1}.log' -f $n, $name)
        $errFile = "$log.stderr"; $outFile = "$log.stdout"
        Write-Host ''
        Write-Host "=== Run $n of $($order.Count): $name ==="
        $p = Start-Process -FilePath $victory -ArgumentList @('run', "`"$Exe`"", '--console', $(if ($SeriesS) { 'series-s' } else { 'series-x' }), '--execute') `
            -WorkingDirectory $repo -RedirectStandardError $errFile -RedirectStandardOutput $outFile -NoNewWindow -PassThru
        $started = [DateTime]::UtcNow
        Start-Sleep -Milliseconds 500
        try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::$Priority } catch { }
        $from = $null
        if ($Auto) {
            # The clock starts at the first frame-time line (a frame was shown).
            while (-not $p.HasExited) {
                if (Test-Shown $errFile) { break }
                Start-Sleep -Seconds 1
            }
            $from = [DateTime]::UtcNow
        } else {
            Write-Host 'Load your save and go to the start of your route. Then come back to this window and press Enter'
            Write-Host '(the same place and the same route in every run).'
            [void](Read-Host)
            $from = [DateTime]::UtcNow
        }
        if (-not $p.HasExited) {
            Write-Host "Measuring: $Warmup s warm-up, then $Seconds s. Play your route; the title is closed at the end."
            $end = $from.AddSeconds($perRun)
            while (-not $p.HasExited -and [DateTime]::UtcNow -lt $end) {
                $left = [int]($end - [DateTime]::UtcNow).TotalSeconds
                Write-Progress -Activity "Run $n of $($order.Count): $name" -Status "$left s left" -PercentComplete ([math]::Min(100, 100 * ($perRun - $left) / $perRun))
                Start-Sleep -Seconds 1
            }
            Write-Progress -Activity "Run $n" -Completed
        }
        $stopped = [DateTime]::UtcNow
        $crashed = $p.HasExited
        if (-not $crashed) {
            # The launcher ends the title the same way (Process.Kill); /T also ends what it started.
            & taskkill.exe /PID $p.Id /T /F 2>&1 | Out-Null
            $p.WaitForExit(15000) | Out-Null
        } else {
            Write-Host "The title ended by itself after $([int]($stopped - $started).TotalSeconds) s (exit code $($p.ExitCode)): this run is marked as ended early."
        }
        # One log per run: what was run, when measuring began and ended, then everything the run wrote.
        $writer = [IO.StreamWriter]::new($log, $false, [Text.UTF8Encoding]::new($false))
        try {
            $writer.WriteLine("# ab-test variant=$name run=$n warmup=$Warmup seconds=$Seconds measure_from=$($from.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')) stopped=$($stopped.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')) ended_early=$crashed")
            $writer.WriteLine("# switches: $switches")
            foreach ($f in $errFile, $outFile) {
                if (Test-Path $f) { foreach ($line in [IO.File]::ReadLines($f)) { $writer.WriteLine($line) } }
            }
        } finally { $writer.Dispose() }
        Remove-Item $errFile, $outFile -ErrorAction SilentlyContinue
        Write-Host "Log: $log"
        if ($n -lt $order.Count -and $Rest -gt 0) { Write-Host "Resting $Rest s..."; Start-Sleep -Seconds $Rest }
    }
} finally {
    Get-ChildItem Env:VICTORY_* -ErrorAction SilentlyContinue | ForEach-Object { Remove-Item "Env:$($_.Name)" }
    foreach ($s in $saved) { Set-Item "Env:$($s.Name)" $s.Value }
}

Write-Host ''
$python = Get-Command python, py -ErrorAction SilentlyContinue | Select-Object -First 1
if ($python) {
    $summary = Join-Path $out 'summary.txt'
    & $python.Source -I (Join-Path $PSScriptRoot 'ab-summary.py') $out | Tee-Object -FilePath $summary
    Write-Host "Summary saved: $summary"
} else {
    Write-Host "No Python found. Summarise later with: python -I scripts\ab-summary.py `"$out`""
}
