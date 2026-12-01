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
