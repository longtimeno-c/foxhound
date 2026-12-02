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

The first play session (2026-12-02, `%LOCALAPPDATA%oxhound\sessions61202-first-play\`) ran at 9-10 GB private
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
