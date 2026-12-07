# Committed memory: where it comes from, and what could be cut

The game process commits about 27 GB (README; 40-46 GB private in the longer runs of docs/findings.md item 5)
while only 14-21 GB of the PC's memory is in use. Committed memory is a promise Windows keeps from RAM plus page
file, which is why users need RAM + page file of 52 GB or more. The aim here is a smaller page file, never frame
time: nothing below may add work on the frame path.

This was mapped from the code alone; the game was not run. The figures quoted come from earlier runs' memory lines
(run 30, run 60, docs/findings.md).

## Where the commit comes from

"Private" is what Task Manager's Details tab calls *Commit size* for the process. "Mapped" memory is charged to the
PC's commit (Performance tab, *Committed*) but not to the process's private bytes.

| Source | Size seen | How it is allocated | Commit on first touch? | Pool or trim? | Risk |
|---|---|---|---|---|---|
| The title's heaps: `XMemVirtualAlloc` with `MEM_COMMIT` (`crates/victory-hle/src/modules/xmem.rs`) | 4.6 GB private (run 30) | `VirtualAlloc2` at console addresses, reserved with `MEM_WRITE_WATCH`, committed in the title's call | Possible in principle: reserve, then commit in the access-violation handler. Not done (see below) | No: the title owns it | **High.** Guards make blocks read-only with `VirtualProtect`, which fails over any uncommitted page; in-place heaps (`OpenExistingHeapFromAddress`, `crates/victory-gpu/src/inplace.rs`) need committed memory; the title's own `VirtualQuery`/`VirtualProtect` would see `MEM_RESERVE`; each first touch adds a fault |
| The title's physical pages: `XMemAllocatePhysicalPages` | 6.2 GB mapped (run 30) | One pagefile-backed section per call, `SEC_RESERVE`; pages are committed when first mapped or written | Already done (only pages ever shown or written are committed) | Pages the title frees stay committed while any other page of the same section lives; a section cannot be partly decommitted | Pooling freed pages into later allocations would change which section the GPU side's books see, and hands out non-zeroed pages |
| `XMemAllocDefault` | small (the title has its own allocation hooks) | Rust's global heap | No | No | - |
| Windows of title memory (`crates/victory-gpu/src/shadow.rs`) | 2.7 GB in 707 windows of 4 MiB (run 30); 3.3 GB in 803 (run 60), of which 1.6 GB was ever asked for; "windows 7 GB" in findings | D3D12 buffers in system memory (custom heap, write-back), made by the driver, committed whole | No: the driver commits a resource whole | Smaller grid: `VICTORY_WINDOW_KB` (exists, unmeasured); idle windows are let go already | Low for the grid; more windows for the same memory |
| The lists' command allocators ("lists' allocators 9 GB", findings) | 9 GB | `CreateCommandAllocator` per host list and prelude; the driver grows each allocator to the most ever recorded in it and keeps it | No | Recreate allocators that grew far beyond the usual size, or fewer lists alive | In `victory-gpu` (frame path), creation costs driver time |
| The lists' scratch chunks and other upload buffers ("uploads 4", findings) | 4 GB | Upload heaps, 4 MiB chunks (256 KiB for a list's first), shared between lists; spares capped at 128 MiB (`VICTORY_SPARE_MOST_MB`) | No | Cap exists; lowering it costs driver time making chunks again | Frame time |
| Process heap segments | 2.6 GB in 162 segments (run 30) | Rust's and the driver's heap allocations | No | - | - |
| The pipeline library's file and the driver's shader cache | 0.46 GB private, 2.0 GB mapped | File-backed | - | - | - |

The two sources this agent owns (the title's heaps and physical pages, `victory-hle`) are the ones where commit and
use can differ without the driver in between. The big host-side sources (windows, allocators, uploads) are D3D12
objects the driver commits whole; cutting them means fewer or smaller objects, in `victory-gpu`, on the frame path.

## Why nothing is committed lazily yet

Reserving the title's heaps and committing pages on first touch is the change that could save the most in
`victory-hle`, but it interacts with code that assumes committed memory:

- **Guards** (`crates/victory-gpu/src/watch.rs`) protect 64 KiB blocks of title memory read-only to see writes.
  `VirtualProtect` fails for the whole call if any page in the range is reserved only, so a block the GPU side
  copied part of could stay unguarded and later fills would read old bytes: the noise-on-skin class of bug.
- **In-place heaps** open title memory as D3D12 heaps, which need it committed.
- **The title's own calls**: `VirtualQuery`, `VirtualProtect` and `XMemVirtualQuery` would see reserved pages where
  the console has committed ones (they are only wrapped while `VICTORY_SOFT_VIEWS` is on).
- **Faults**: one per first touch of each page (or chunk), on the title's threads, in the handler the guards already
  use.

All of this can be worked around (commit a whole guard block before protecting it; commit before opening a heap;
wrap the title's queries as `VICTORY_SOFT_VIEWS` does), but none of it can be checked without the game, and the
saving is unknown: if the title touches most of what it commits, there is nothing to win. So this change adds the
measurement first.

## What was changed

`VICTORY_MEMORY_MAP=1` (off by default; any build, release too) makes the title's memory calls keep books, and a
thread logs one line a minute:

```
commit books (VICTORY_MEMORY_MAP=1): process private P MB, the PC's commit C MB of L MB;
the title's XMemVirtualAlloc memory: N allocations reserving R MB, M MB committed, T MB of it in memory
(U MB committed and not in memory: never touched, or paged out) [32-bit ..; write-combined ..; uncached ..; cached ..];
asked to commit since the start: A MB in K calls;
physical pages: S sections of B MB, Q MB committed, of it F MB in pages the title freed whose section lives on,
and H MB of pages the title holds not committed yet; XMemAllocDefault's host heap: D MB
```

- **U** is the most that committing the title's heaps on first touch could save (with 32 GB of RAM and 14-21 GB in
  use, pages are rarely paged out, so "not in memory" is close to "never touched").
- **F** is what pooling freed physical pages could save.
- **H** is what the section's own lazy commit already saves.
- Each class tells which kind of heap to start with.

Without the switch nothing changes: no books, no thread, no extra calls. In a diagnostics build, the GPU side's own
memory map line runs unless `VICTORY_MEMORY_MAP=0`; the books need the `=1` spelling.

Cost while on: a walk of the title's own allocations (not its page views) and one working-set question per 64 KiB
committed, once a minute, on its own thread; well under a second for 5 GB. The walk takes the address-space lock
for each query, so a frame may wait briefly once a minute. Don't measure frame times with the switch on.

Limits: memory the title reserves through the host's `VirtualAlloc` directly (not `XMemVirtualAlloc`) is not in the
books; with `VICTORY_SECTION_WINDOW=0` pages written through a temporary view are not counted as committed.

## Expected saving

Unknown until the line has been read in a session. Upper bounds from what is known:

- the title's heaps: at most their committed size, 4.6 GB in run 30, and realistically the "not in memory" part only;
- freed physical pages: at most the pool's 6.2 GB, and realistically a fraction (the title allocates its pool once,
  at 6.1 GiB, and gives pages back rarely).

The host-side sources (windows, allocators, uploads, about 20 GB together in findings) are larger, but every cut
there costs driver work on the frame path. `VICTORY_WINDOW_KB=1024` is the cheapest test among them (run 60: 3.3 GB
of windows, 1.6 GB of it ever asked for).

## Host-side cuts (round 2, after the first play session)

The first play session (2026-12-02, `%LOCALAPPDATA%\foxhound\sessions\20261202-first-play\`) ran at 9-10 GB private
in the menus and 26-30 GB once play began (20 GB of it in memory), with the PC at 49 GB of its 56 GB commit limit
and 0.5 GB of RAM free. Its one pressure line said `buffer_mirror_span_mib=2116`, `spare_scratch_mib=127`,
`texture_staging_mib=83`. The release build said nothing else about host memory, so the code was read for what
holds memory:

- **Command allocators.** Every title list holds a host list (an allocator and a list; 632 at the title's start),
  each submission swaps in another from an idle pool of up to 512 (`crate::list`'s `IDLE`, about 184 swaps a
  frame in that session), and preludes (a second allocator and list) are pooled up to 256. One stack serves every
  list, and the driver keeps an allocator's command memory at the most ever recorded into it, so over minutes
  every pooled allocator grows to the size of the biggest pass. A pair costs 0.7-2.9 MB when made (runs 69 and
  leak3), more once grown: some 1,400 to 1,900 allocators alive.
- **Scratch chunks.** Spares are kept up to 1 GiB (`SPARE_KEPT`) for the run while RAM is not short; the
  pressure check drops them all at once, then they are made again.
- **Windows of title memory and staging buffers** are let go after five minutes unused while 12 GiB of RAM is
  free (`keep_freed`), after 2-10 s when it is short. The window grid stays 4 MiB (`VICTORY_WINDOW_KB`).

Each cut is its own switch, off by default, documented where it is read (`crates/victory-gpu/src/lean.rs`). What
is let go goes through `retire`, so the bury thread releases it, not the submitting thread.

| Switch | What it does | Expected saving | Cost |
|---|---|---|---|
| `VICTORY_LIST_IDLE_S=N` | idle host lists and kept preludes nobody took for N s are let go (from the bottoms of the LIFO stacks) | 0.3-1.5 GB: up to 768 allocator pairs sit in the pools, of which a calm scene uses a fraction | a scene busier than the last N s makes lists again (~30 us each, on the detaching thread) |
| `VICTORY_SCRATCH_IDLE_S=N` | spare scratch chunks nobody took for N s are let go | 0.2-0.9 GB of the 1 GiB kept | chunks made again in a busier scene |
| `VICTORY_ALLOCATOR_MATCH=1` (or N calls) | idle lists in two stacks by their allocator's peak (512 title calls); a title list that recorded big last time gets a big one, a small one a small one | unknown until the line is read; 1-4 GB if most pooled allocators grew to the biggest pass | none: a stack picked by a flag |
| `VICTORY_RAM_KEEP_S=N` | the five-minute keep of let-go windows, staging buffers and pipeline library pages is capped at N s | 0.5-2 GB while RAM is plentiful (early in a session); little once RAM is short, as it already falls to 2-10 s | a window or staging buffer used again after N s is made again |
| `VICTORY_WINDOW_KB=1024` (exists) | windows cut on a 1 MiB grid | up to 1.5 GB (run 60: 3.3 GB of windows over 1.6 GB ever asked for) | more windows; the same memory may lie in two |

Together (`ram-lean` preset): about 2-6 GB of the 26-30 GB, not the 13 GB gap to the title's own 13.5 GB. Whatever
the line shows as "private beyond what this line counts" is the title's heaps, the allocators' command memory and
the driver's heaps; the commit books split the title's part.

**The host memory line** (`VICTORY_RAM_LINE=1`, or `VICTORY_MEMORY_MAP=1`; any build) logs once a minute, on its
own thread, from counters kept anyway:

```
host memory (VICTORY_RAM_LINE): process private P MB (W MB in memory); the PC's commit C MB of L MB, F MB of RAM free;
command allocators: H host lists alive (I idle, B of them big; R never reset), Q preludes alive (K kept), grown for
T title calls in all (T/H a list); the lists' scratch chunks: ... of them S spare; their other upload buffers: ...;
host copies of title memory: ... of them N windows outside buffers M MB; staging buffers of textures ...;
private beyond what this line counts ... X MB; let go since the start: ... (per switch)
```

Host lists and preludes alive are the allocator count; "grown for T title calls" is a proxy for their command
memory (the driver doesn't say). Its cost: atomics, two system queries, and one read of the windows' table a
minute. Shadow buffers carded to the card's memory count in "host copies" too, so X is a lower bound.

### What the next game session must read

1. Play the usual route with `ab-test.ps1 -Variants base,ram-lean` (A-B-B-A), then `ram-line` once alone.
2. In the `ram-line` run, read the host memory line at 5 and 15 minutes: H, I, Q (allocators), T/H, S, M and X.
   Many idle lists (I near 512) and a high T/H mean the allocator switches pay; X is what is left for the title's
   heaps (compare with the commit books at `memory-map`).
3. In the A/B table: process commit (mean, peak) should fall in `ram-lean`; frame time median and p99 must not
   move by more than the noise (5 %). If p99 rises, try the cuts one at a time to find which.
4. Each switch's "let go since the start" count should keep rising slowly; if it climbs by hundreds a minute,
   the scene keeps needing what is let go: raise N.

## Second session: where the 22 GB sits (round 3)

The second play session (2026-12-02, `%LOCALAPPDATA%\foxhound\sessions\20261202-second-play\`, about six minutes
of play with `VICTORY_RAM_LINE=1`) read, once a minute in play:

| Figure | Menu | Play |
|---|---|---|
| process private (in memory) | 9.7 GB (4.9) | 26.9-27.5 GB (21.4-22.1) |
| the PC's commit of its limit; RAM free | 31.3 of 57.3 GB; 16.6 GB | 48.3-49.4 of 57.3 GB; 1.1-1.9 GB |
| host lists alive (idle); preludes (kept) | 687 (1-25); 13 (4) | 1,438-1,501 (106-252); 159-185 (32-84) |
| allocators grown for, title calls a list | 4-6 | 710 rising to 1,728 |
| scratch chunks; texture staging | 128-148 MB; 7-36 MB | 78-257 MB; 47-54 MB |
| host copies (windows outside buffers) | 178 MB (1 window, 4 MB) | 4.3-4.9 GB (801-932 windows, 3.3-3.9 GB) |
| private beyond what the line names | 9.3-10.7 GB | 21.8-22.8 GB |

- Private went from 12.5 to 22.2 GB in the seven seconds the world was first drawn (`samples.csv`, 01:19:03 to
  01:19:10), and the PC's commit by 12 GB: one event, not a slow leak. From then on it stayed flat at 26-27.5 GB.
- When the process ended, the PC's commit fell by 33 GB against 26.5 GB of private: some 6.5 GB of the process's
  commit is not private. That is the title's physical pages (pagefile-backed sections, about 6.1 GiB): they are
  in the PC's commit but not in the process's private bytes, and so not in the 21.8 GB.
- Per frame in play, 210 lists were recorded with 24,000-77,000 title calls between them (`VICTORY_THIN`'s line):
  115-350 calls a recording on average, against allocators grown for 1,728 on average. That is the single
  stack's doing: every allocator ends up holding the biggest recording it ever took.
- "0 of them big" only says that `VICTORY_ALLOCATOR_MATCH` was off: without it nothing goes to the big stack. It
  does not say the 512-call line is wrong. The split line below counts recordings and allocators by size, so
  the next session can place the line; 512 stays the default until then (a lower line makes the small
  allocators smaller but more of them big, and which wins depends on that count).
- The title is told it uses the whole process's private bytes (`XMemGetWorkingSetStatistics`: `used_mb=8576`
  of `limit_mb=13824` at start, so some 27 GB of 13.8 in play). If it trims its streaming by that figure, our
  own host memory makes it think it is over budget. Not changed here (io's file); worth a look.

**Measured on this PC without the game** (`lean::tests::where_buffers_are_charged`, RTX 4070): 1 GiB of
write-back custom buffers (windows, host copies), written, added 1,033 MB of private and 1,030 MB of DXGI's
non-local use; 1 GiB of upload buffers the same. So every system-memory buffer counts one for one in both.
256 empty host lists added 214 MB private (0.84 MB each), only 51 MB of it non-local: an allocator's own memory
is mostly driver heap, outside DXGI's count. One allocator holding 200,000 small copies grew by 19 MB private (11 MB of it non-local), about 100 bytes a
command, and gave none of it back on its reset, nor when it was released (the driver keeps it). At a few host
commands a title call, 1,500 allocators grown for 1,728 calls hold some 1.3-2.6 GB.

The old line's 9.7 GB at the menu shows that most of the "beyond" is there before play: the title's heaps,
the driver's heaps and ours. Play adds some 12.5 GB: the title's world heaps, 800 more host lists and their
grown allocators, 1,900 pipelines in the driver, and DXGI's other non-local use (6.4-7.7 GB in play against the
5 GB the line names, at 01:19).

### The split line

With `VICTORY_RAM_LINE=1` (or `VICTORY_MEMORY_MAP=1`) a second line follows the first each minute:

```
host memory split (VICTORY_RAM_LINE): process private P MB (W MB of it in memory), shared commit S MB;
the first line named N MB; the title: A XMemVirtualAlloc allocations reserving R MB, H MB committed (private);
its physical pages G MB committed (sections: the PC's commit, not private); XMemAllocDefault D MB (in our heap);
our heap (mimalloc, our Rust code) M MB committed of .. MB reserved; the driver's buffers in the PC's memory
beyond those named (DXGI non-local use U MB, less the named): B MB; host lists and preludes L at 0.84 MB empty:
F MB; left (the allocators' grown command memory, the driver's and runtime's own heaps, pipelines, other code's
heaps): X MB. Recordings in the last minute by title calls: <64 .., <256 .., <512 .., <2048 .., <8192 .., 8192+ ..;
host lists by their allocator's peak: (same classes). Windows of title memory: C MB ever copied into; .. shown
by a descriptor slot (.. MB), .. held by a list or pass (.. MB), .. asked for without a length (.. MB, root
views: 4 MiB grid whatever VICTORY_WINDOW_KB says); grid .. KiB
```

So P = N + H + M + B + F + X: the title's heaps (H), our Rust heap (M, which holds `XMemAllocDefault` and the
pipeline and shader books), the driver's other system-memory buffers (B), the host lists' floor (F) and what is
left (X: chiefly the allocators' growth, the driver's own heaps and pipelines). G and S are outside P.

How each is had, all off the frame path, on the line's thread:
- H: a `VirtualQuery` per stretch of each of the title's `XMemVirtualAlloc` reservations (no working-set questions,
  unlike the commit books). The reservations are noted at the title's calls while the line or the books are on
  (`victory-hle` xmem `books_kept`), so the line must be on from the start.
- G: a counter kept always, an atomic where a physical page is first committed, taken off when its section goes.
- M: `mi_stats_get` (mimalloc keeps its OS commit in every build; the layout is checked by a test).
- U: `IDXGIAdapter3::QueryVideoMemoryInfo(NON_LOCAL).CurrentUsage`.
- P, W, S: `PROCESS_MEMORY_COUNTERS_EX2`.
- The size classes: three atomics at each host list's reset.
- The windows: the table under its read lock once (it was a diagnostics-only count).

### What the code shows, and what to cut

| Holder | Size in play | Cut | Expected saving |
|---|---|---|---|
| Windows of title memory | 3.3-3.9 GB in 800-930 windows of 4 MiB | `VICTORY_WINDOW_KB=1024` cuts windows asked with a length to a 1 MiB grid; `VICTORY_WINDOW_TAILS=1` starts root views' windows at their ask (they keep the 4 MiB grid otherwise: 513 of 782 windows, 63 % of the bytes, in run 65) | 0.6-0.8 GB from the grid (run 60: 1.6 of 3.3 GB ever asked for), 0.5-1 GB more from tails (run 65: 1,988 of 3,236 MB ever copied); 1.1-1.7 GB together |
| Idle windows | let go after 2 s unused already, since RAM was under 2 GiB free (`ram_idle_ms`) | none: what stays is shown by a descriptor slot or held by a list; the split line counts those | - |
| Idle host lists and kept preludes | 106-252 lists and 32-84 preludes idle, each an allocator grown to some 1,700 title calls | `VICTORY_LIST_IDLE_S=30` | 0.3-1 GB (0.84 MB each empty, plus their growth) |
| Allocators grown to the biggest recording | 1,500 lists x 1,728 calls a list, against 115-350 a recording | `VICTORY_ALLOCATOR_MATCH=1` (512) | 1-3 GB if command memory is some 1 KB a call; the split line's classes say how many are big |
| Spare scratch chunks | 0-126 MB | `VICTORY_SCRATCH_IDLE_S=30` | under 0.1 GB in play |
| Five-minute keep of let-go memory | none in play (RAM short: 2 s already) | `VICTORY_RAM_KEEP_S=30` | up to 1-2 GB in the menu and early in a session only |
| known-shaders.bin read whole, descriptor heaps' CPU copies (1M views x 32 bytes), texture staging | 0.2 GB, 32 MB a heap, 50 MB | none: each under 0.3 GB | - |
| The title's heaps, the driver's own heaps and pipelines | most of the 22 GB, by the menu's 9.3 GB | the split line names them first; the commit books' "not in memory" says what lazy commit could save | - |

No new switch was added in this round: the evidence points at the windows and the allocators, which have their
switches already. What was missing was the count to choose between them.

### Next session

Run `ab-test.ps1 -Variants base,ram-lean` (A-B-B-A), with `ram-lean` now:

`VICTORY_RAM_LINE=1 VICTORY_LIST_IDLE_S=30 VICTORY_SCRATCH_IDLE_S=30 VICTORY_ALLOCATOR_MATCH=1 VICTORY_RAM_KEEP_S=30
VICTORY_WINDOW_KB=1024 VICTORY_WINDOW_TAILS=1`

Expected: 2.5-5 GB less private in play (windows 1.1-1.7, allocators 1.3-3), so the PC at some 44-46 GB of its
57 GB commit and 4-6 GB of RAM free instead of 1-2. Read in `base`'s split line: H, M, B and X at 5 and 15
minutes, and the allocator classes. If most recordings are under 256 calls and few allocators are big, try
`VICTORY_ALLOCATOR_MATCH=256`. If the interface shows wrong vertices or flickers, drop `VICTORY_WINDOW_TAILS`
first (`window-1m` and `window-tails` presets).

## Fourth round: what the cuts saved, and the card's memory in the private bytes

Third session (2026-12-02, logs `foxhound-20261202-061342.log`, `ram-lean`, and `-062316.log`, short) against
the second (`-020137.log`, no cuts). The two `ram-lean` logs carry the same switches in their launcher line,
`VICTORY_WINDOW_TAILS=1` included. The first is about four minutes in play; the old one ran ten. So the figures
below compare the same minute of play. The routes and the DLSS mode (performance against balanced) differ.

| Minute of play 1 to 4 | no cuts (020137) | `ram-lean` (061342) |
|---|---|---|
| process private | 25.8-26.3 GB | 25.5-25.8 GB |
| working set (private and shared) | 20.6-21.2 GB | 19.8-20.4 GB |
| RAM free; the PC's commit | 0.85-1.15 GB; 51.0-51.4 of 57.3 GB | 3.3-3.9 GB; 47.7-48.0 of 57.3 GB |
| windows outside buffers; all host copies | 3.34-3.47 GB; 4.3-4.4 GB | 2.17-2.34 GB; 3.1-3.5 GB |
| allocators grown for, title calls (a list) | 0.99 M (699) rising to 1.9 M (1,295) | 0.81 M (584) to 0.96 M (677) |
| let go by the idle switches | - | 105 lists, 14 preludes, 57 chunks (171 MB) |

- **Windows** (`VICTORY_WINDOW_KB=1024` + `VICTORY_WINDOW_TAILS=1`): about 1.1 GB less, the one cut that shows
  clearly. Without them the windows went on growing, to 4.8-6.1 GB at minutes 5 to 7 (private 28.8-31.0 GB, the
  PC at 58.1 of 59.3 GB).
- **Allocators** (`VICTORY_ALLOCATOR_MATCH`): their growth stays flat (calls a list 584 to 677, against 699 to
  1,457 and rising without it). The private bytes don't show it by minute 4. The saving should come later, as the
  old run's allocators kept growing.
- **Idle lists, scratch, keep** (`VICTORY_LIST_IDLE_S`, `VICTORY_SCRATCH_IDLE_S`, `VICTORY_RAM_KEEP_S`): about
  0.1 GB each. That is small, as round 3 expected.
- Process private fell by only 0.0-0.8 GB at the same minute (0.3 on average), not the 2.5-5 GB round 3 expected. RAM free was
  2-3 GB higher, but the PC's commit was already 3.4 GB lower in the menu, so most of that gap is other programs.

### The card's memory is in the private bytes

Measured on this PC (`lean::tests::where_card_memory_is_charged`, RTX 4070): 1 GiB of committed default-heap
buffers added 1,026 MB of private and 0 MB of private working set; 1 GiB of textures, the same. So **everything
the process holds in the card's own memory is in its private commit one for one, and none of it is in RAM**.

That explains most of round 3's "left" figure, and the 9.7 GB jump:

- in play, DXGI's local use was 6.5 GB at the first world frame and 8.1 GB twelve seconds later;
- the private working set rose only 5.3 → 9.9 → 12.6 GB over the same two minutes in which private rose
  11.1 → 21.4 → 25.8 GB.

So the jump is mostly the world's textures and render targets made on the card. They cost page-file room, not
RAM. The split line now names the card's memory, takes it out of "left", and prints the private bytes not in
memory.

Where the 25.8 GB private sat at minute 2 of play (061342, 06:19:50), with 12.6 GB of it in RAM:

| Holder | GB | In RAM? |
|---|---|---|
| the card's own memory (DXGI local use) | about 8 | no |
| the title's `XMemVirtualAlloc` heaps (9, all committed at the call) | 4.6 | the part it touched |
| host copies of title memory (windows 2.3) | 3.2 | yes |
| our heap (mimalloc; 1.5 in the menu) | 2.9 | yes |
| the driver's other system-memory buffers | 1.9 | yes |
| host lists and preludes, empty (1,651) | 1.4 | mostly |
| scratch chunks, texture staging | 0.2 | yes |
| left: allocators' growth, driver heaps, 2,800-5,700 pipelines (the library line) | about 3.6 | mostly |

Outside the private bytes, the title's physical pages (6.8 GB of pagefile-backed sections) are in RAM and in the
PC's commit; the working set's shared 7.8 GB is them plus mapped files.

So, for RAM:

- **The title's own memory** is the largest part: 6.8 GB of physical pages, all touched, plus up to 4.6 GB of
  heaps.
- **Ours** is next: copies 3.2, heap 2.9, driver buffers 1.9, lists and allocators 3-5 GB.
- **Lazy commit of the title's heaps** would cut commit, not RAM, since untouched pages aren't in RAM. It is still
  not done (the risks above); `VICTORY_MEMORY_MAP=1`'s "not in memory" figure would size it.

### New switches (round 4, all off by default, unmeasured; `crates/victory-gpu/src/lean.rs`)

| Switch | What it does | Expected | Cost |
|---|---|---|---|
| `VICTORY_ALLOCATOR_MOST=N` (title calls, 64 or more) | a host list whose allocator ever held a recording of N calls or more is let go after its run (to the bury thread), not pooled; a new list takes its place when one is needed. The driver keeps an allocator's command memory at its peak and gives none back on a reset | 2048: 0.1-0.4 GB (36 lists at 2,048 or more with `ALLOCATOR_MATCH` in 061342; more without it). 1024 or 512: 0.3-1.8 GB, as 650 lists held 512-2,047 | a list made (about 30 us) and its command memory grown again per recording of N or more: under 1 a second at 2048, about 70 at 512 (061342's counts) |
| `VICTORY_HEAP_PURGE_S=N` | every N s, a thread of its own calls mimalloc's `mi_collect(true)`: every arena range waiting out its 1 s purge delay is decommitted now. The line counts the MB each purge gave back | unknown: 0-0.5 GB of the 2.9 GB; the counter says | a moment of Windows' address-space lock on that thread; memory freed and asked again is committed again |

The first host memory line now also says "N lists with allocators grown past VICTORY_ALLOCATOR_MOST" and "M MB of
our heap in K purges".

**Recommended set:** `ram-lean2` = `ram-lean` + `VICTORY_ALLOCATOR_MOST=2048` + `VICTORY_HEAP_PURGE_S=10`. Run it
against `ram-lean` for 15 minutes or more in the same route (A-B-B-A). The allocators' and windows' growth shows
after minute 5. Read the split line's "left" and "private not in memory", and both new counters.

- If the p99 holds, try `VICTORY_ALLOCATOR_MOST=1024`, then `512`.
- If the heap counter stays near 0 MB, drop `VICTORY_HEAP_PURGE_S`: our heap is then live data, not free pages.
- The biggest RAM lever left on our side is the host copies (3.2 GB). `VICTORY_PLACED_READS` (docs/placed-reads.md)
  reads title memory in place instead of copying it, once its noise is solved.

## Fifth round: keeping our pages in RAM (2026-12-07)

The aim changed from commit to frame time: keep the title's hot pages in RAM so that the window refreshes
(docs/window-refresh.md) stop faulting. Read from the logs of 2026-12-07 (`foxhound-20261207-222013.log` and
`-223314.log`, both with `ram-lean2`'s cuts and `VICTORY_RAM_LINE=1`), the code, and no new game run.

### What holds the RAM in play

The split line at minute 4-5 of play, the two sessions side by side:

| Holder | 222013 | 223314 | In RAM? |
|---|---|---|---|
| process private (of it in RAM) | 27.6-28.5 GB (8.2-8.9) | 27.4-28.1 GB (13.6-14.4) | |
| working set, private and shared | 14.7 GB | 21.4-21.7 GB | |
| the card's own memory (DXGI local) | 8.6-8.9 | 8.3-8.6 | no: private commit only |
| so private that lives in RAM, and of it out of the working set | 19.7, **10.8 out** | 19.5, **5.0-5.9 out** | |
| the title's physical pages (sections, outside private) | 6.8 | 6.8 | mostly, as shared |
| the title's `XMemVirtualAlloc` heaps (9, committed at the call) | 4.6 | 4.6 | the part touched |
| host copies of title memory (windows 3.3-4.6) | 4.3-5.5 | 5.4-5.6 | the CPU sides refreshed are 0 % out |
| our heap (mimalloc) | 3.1-3.2 | 2.9-3.2 | |
| the driver's other system-memory buffers | 2.3 | 1.9 | |
| host lists and preludes, empty (1,600) | 1.4 | 1.4 | |
| left: allocators' growth, driver heaps, pipelines | 2.5-2.8 | 2.5-2.8 | |

RAM free was 0.4-1.9 GB and the pressure rule held for all 60 s of each minute. In 222013 the hard faults of the
process came in bursts of up to 1,241 in one frame (`VICTORY_FIRST_USE` lines, 2,672 in 252 slow frames); in
223314, with 5 GB more of the process in RAM, nearly none.

What is cold cannot be told holder by holder from these lines: Windows trims by age within the process, and
the lines name sizes, not ages. Two things are known:

- **Our copies' pages are warm.** The window refreshes found 0 % of the CPU sides they wrote out of the working
  set in every five-second line of both sessions. `VICTORY_WINDOW_LOCK_MB` locks only those, so it cannot help.
- **The 49-82 % of title memory "out" is partly no fault at all.** The sample asks Windows about the title's
  address; with `VICTORY_SOFT_VIEWS=copies` (on in both sessions) some 26,000 views of the page-mapping copies are
  placeholders that the host reads from their pages (`soft_read`, 9-11 GB in 10 s), never through that address.
  They count as out. The share rose with the megabytes taken (49 % at 12 MB a frame, 82 % at 60 MB), as the
  big texture-like runs of the tiled heap would. Section views (the physical pages) can also read as out when
  the page is in RAM but was written through another view (DirectStorage writes through the section's own).
  So the line's "about N ms of faults" was an upper bound by an unknown factor.

### What was built

1. **The window refresh line splits title memory's pages out** (every build; `crate::winrefresh::sample`): views in
   the runtime's books alone (read from their pages, no fault), section views (the `Shared` bit of
   `QueryWorkingSetEx`, valid or not: the physical pages), the title's private heaps (the rest: trimmed, or never
   touched), and the share in runs taken for the first time (a window new, or let go and made again: the pressure
   sweep let 3.8 GB of windows go in the first minute of 223314). The fault estimate no longer counts the views in
   the books. Cost: one soft-view question per page out, in one sample of 16 pages per four refreshes.
2. **`VICTORY_WS_FLOOR_MB=<n>`** (off by default; `crate::wsfloor`; n from 1024): when the layer starts, the
   process's minimum working set is raised to n MB as a **soft** limit (`SetProcessWorkingSetSizeEx` with
   `QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE`). Windows' working-set manager trims working
   sets above their minimum first and goes under a soft minimum only when memory is critically short, so other
   programs, the file cache and the standby list give way before our pages do. Nothing is locked or read ahead,
   and no byte changes. A user has the privilege it needs (`SeIncreaseWorkingSetPrivilege`, granted to Users;
   the test `wsfloor::tests::a_soft_floor_is_set_and_read_back` sets one).
   - The floor is capped at the PC's RAM less 6 GiB (26 GiB on 32 GB). If Windows refuses it (the minimum is
     charged against the memory it can keep resident for everyone), it is asked again 1 GiB lower, down to 1 GiB;
     the result and the refusals are logged once. It never lowers a minimum already higher
     (`VICTORY_WINDOW_LOCK_MB`'s). It ends with the process.
   - **A line every 10 s** with the switch or `VICTORY_RAM_LINE=1`: "working set (VICTORY_WS_FLOOR_MB=..): floor ..
     MB (.. refused), the process's minimum .. MB (soft); working set .. MB, .. MB of it private; page faults of the
     process a frame: N, H of them hard; RAM free .. MB". N counts every fault, soft ones included (a trimmed page
     faulted back, a page touched first), so it is the figure the floor should lower.

Why the floor and not the other levers:

| Lever | Verdict |
|---|---|
| `VirtualLock` of title memory | rejected: the title frees, remaps and protects its memory (guards, soft views, `XMemMapPhysicalPages`); locked pages would need the same minimum, and a lock the title's unmap drops silently leaves the budget wrong |
| `SetProcessInformation(ProcessMemoryPriority)` | no use: normal (5) is the highest a process may ask, and ours is normal already; page priority orders the standby list, not trimming |
| A hard minimum (`QUOTA_LIMITS_HARDWS_MIN_ENABLE`) | rejected: Windows could not trim us even when the PC is out of memory, and the driver's own locked pages compete with it |
| More cuts of our own memory | the round 2-4 cuts saved 0.3-1.1 GB; the next big holders (host copies 5.4 GB, the title's heaps) are needed or the title's |

Risks of the floor: other programs (the browser, Discord, the shell) lose RAM first and are slow when next used;
the file cache shrinks, which the title's buffered reads (`VICTORY_FILE_BUFFERED=1`) may feel as slower loading; on
a PC where the floor plus the others' needs pass the RAM, everyone pages, the game too. A soft floor keeps Windows'
last resort: under critical shortage it trims under it.

### Expected

- In a session like 223314 (21.4 GB in RAM): little, as the floor of 18 GB sits under the working set; the
  `ws-floor-20` preset (20 GB) is the one that binds there.
- In a session like 222013 (14.7 GB in RAM, 10.8 GB of private out, hard-fault bursts): 3-5 GB more of the process
  in RAM, and the bursts of hard faults should go, with the multi-hundred-ms frames they made.
- Frame time: the window refreshes' faults on the title's private heaps and the copies' first runs, from the new
  split. If the split shows most of the "out" as views in the books, the floor cannot help the refreshes, and the
  1-3 ms hoped for on the submitting thread is not there; it can still help the hard-fault frames.

### Next session

Run `ab-test.ps1 -Variants base,ws-floor` (A-B-B-A), then `ws-floor-20` once, 10 minutes or more each, same route.
Read, per variant:

1. The new split in the window refresh line: if "views in the books alone" is most of the title memory out, the
   refreshes were not faulting, and the floor is for the hard-fault frames only.
2. The working-set line: page faults a frame (all, hard) and the working set against the floor. The floor works
   if the working set stays at or over it and the faults a frame fall.
3. The RAM line's "(.. MB in memory)" and the frame times' median and p99 (under 5 % is noise).
4. Other programs: Task Manager's memory column for the browser and Discord before and after; whether the
   launcher or the shell stall when switched to.

## Testing with the game

1. Run the usual save and route twice, once with `VICTORY_MEMORY_MAP=1` and once without. Watch for a difference
   in behaviour; there should be none.
2. In the log, read the `commit books` lines after about 5 and 15 minutes, in a heavy scene. Note U, F and H, and
   the classes.
3. Compare with Task Manager:
   - Performance → Memory → **Committed** is the whole PC's commit (the C/L figures of the line);
   - Details → right-click the columns → **Commit size** is the process's private bytes (P).

   The title's physical pages are in *Committed* but not in *Commit size*.
4. In a diagnostics build, the GPU side's `memory map` line (on by default there) gives the host-side kinds
   alongside; together they cover the whole process.
5. Decide:
   - **U large** (gigabytes): implement reserve-and-commit-on-touch for that class first (likely the cached heaps),
     behind its own switch, with the guard and in-place fixes listed above;
   - **F large**: pool freed physical pages;
   - **both small**: the commit is in the host-side sources, so try `VICTORY_WINDOW_KB` and an allocator size cap.

What breakage would look like: the books only read, so none is expected. If it happens, it would be a stall
once a minute (the walk) or, at worst, a crash in the `victory-commit-books` thread. Turn the switch off and
report the log.
