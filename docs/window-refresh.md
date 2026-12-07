# Window refreshes: why they are slow (2026-12-02)

docs/cpu3.md left this as the biggest open lead on the submitting thread. The host copies of **windows**
(title memory outside buffers, `crates/victory-gpu/src/shadow.rs`, `window: true`) take two thirds of the
refresh helpers' time and copy at about a sixth of the speed of the big title buffers. This note says why, adds
a line that tells it in every build, and adds one switch, `VICTORY_WINDOW_LOCK_MB` (off by default).

## What the logs say

From the card-buffers line ("refreshes per frame (thread time, bytes, calls)"), in-world seconds:

| Scene | Windows (`other`): ms, MB, calls a frame | Per call | Rate | Big title buffers on the card |
|---|---|---|---|---|
| Ordinary (`foxhound-20261202-062316.log`) | 6.9 ms, 9.2 MB, 134 | 51 us, 69 KB | 1.3 GB/s | 5.8-7.3 GB/s |
| City (`020137`) | 19.7 ms, 19.4 MB, 236 | 83 us, 82 KB | 1.0 GB/s | the same |
| One dense city second (02:12:00) | 64.4 ms, 58.1 MB, 584 | 110 us, 100 KB | 0.9 GB/s | 4.1 GB/s |

The windows run through the same code as the big buffers: the plan of stale 64 KiB pages, then for each page a
copy of title memory and a compare with the CPU's side (`Shadow::take`, the windows have a card side:
"card room for windows window_card_mb=1011"), or a plain copy without one. So the gap is not in the code path.

What differs is how often a page is touched. A big title buffer's copy is refreshed every frame. A window's CPU
side is written only when a refresh copies into it, and nine refreshes in ten copy nothing. Meanwhile the game ran
with little room in RAM (RAM line, `020137`):

| Minute | Private | Of it in RAM | RAM free |
|---|---|---|---|
| 02:10 | 28.8 GB | 20.2 GB | 0.8 GB |
| 02:12 | 31.0 GB | 20.8 GB | 0.3 GB |
| 02:14 | 30.8 GB | 20.7 GB | 3.4 GB |
| 06:28 (ordinary, `062316`) | 24.6 GB | 18.9 GB | 4.6 GB |

Some 6-10 GB of the process's own memory is out of its working set at any time. Windows takes out the pages not
used lately, and the windows' pages are among the coldest. The windows also come and go: 955-1,437 alive within
minutes in the city, 4-6 GB.

## What a page costs when it is out

Apart from the game: `winrefresh::tests::copy_pattern_with_pages_out_of_the_working_set` (ignored; `cargo test -p
victory-gpu --release --lib winrefresh -- --ignored --nocapture`), plus a throwaway with more cases. The pattern is
`Shadow::take`'s: 64 KiB copied into a scratch page, compared word by word with the CPU's side, the changed words
put in. Pages are taken out of the working set with `VirtualUnlock` of unlocked pages, as the trimming does
(they go to the standby list). Ryzen 7 5700X3D:

| Case | Idle PC, us a 64 KiB page | With builds running | Rate (idle) |
|---|---|---|---|
| Plain copy, warm | 5.3 | 6.8 | 12.5 GB/s |
| Copy and compare, warm | 7.5 | 13-21 | 8.8 GB/s |
| ... the CPU's side out of the working set | 24 | 36-59 | 2.7 GB/s |
| ... title memory out | 25 | 36 | 2.6 GB/s |
| ... both out | 41 | 62-93 | **1.6 GB/s** |
| ... title memory out, the CPU's side locked | | 37-65 | as one side out |
| Title memory a view mapped anew (map, copy, unmap) | 35 | | 1.9 GB/s |
| `GetWriteWatch` with reset, one 64 KiB page; a 4 MiB window | 1.4; 5.5 | | |
| `VirtualProtect` of 64 KiB to read-only and back | 2.2 | | |
| Copy and compare on 4 threads, one lock held around each page | 43-47 (thread time) | | |

Each 4 KiB page out of the working set costs a soft fault of 1-1.5 us: 16 of them per 64 KiB page and side. With
both sides out, the copy runs at 1.0-1.6 GB/s, which is the windows' rate in the game. A page written out to the
page file costs a hard fault on top. On this PC the page file is on a hard disk, so that is milliseconds a page.
`VirtualLock` and `PrefetchVirtualMemory` ahead of the copy saved little or nothing (34 and 47 us against 41): the
faults can't be batched away; only pages kept in the working set avoid them.

The other candidates are smaller per page. A kernel asking costs 1.4-5.5 us; windows of view memory are guarded
ahead and read from the journal's bits. A protection change costs 2.2 us. Lock contention would cost as much as the
faults, but it would hit the big buffers too, and they run at 6 GB/s.

**Cause, as far as it can be told without the game:** the windows' pages are out of the working set when a
refresh touches them, on our side, title memory's side, or both. That accounts for 4-6 of the 6.9 ms in ordinary
scenes and 14-16 of the 19.7 ms in the city. At the big buffers' rate the same bytes would take 1.5-2 and 3.5-5 ms.
The new line confirms or refutes this.

## What was built

1. **A line, every build**, after the card-buffers line, every five seconds: "window refreshes per frame (title
   memory outside buffers)". It gives:
   - the pieces (refreshes, more where shaders write around them);
   - the ms asking the watch and planning, and the ms taking;
   - the runs and their average size;
   - the ms and MB of unwatched memory copied whole;
   - from one refresh in four: the share of the pages about to be copied that are out of the working set, on the
     copy's side and on title memory's, and the ms of faults that makes at 1 us a page;
   - the MB locked, pages locked a frame, and locks refused.

   The cost is one `Instant` pair per piece, and one `QueryWorkingSetEx` of up to 32 pages per four window
   refreshes (about 1.5 us).
   - Title memory that the host has not mapped (a view kept in the runtime's books alone, `VICTORY_SOFT_VIEWS`)
     counts as out. That share is then an upper bound.
   - Since 2026-12-07 (docs/memory-commit.md "Fifth round") the title's pages out are split: views in the books
     alone (read from their pages, no fault, and left out of the fault estimate), section views, the title's
     private heaps, and the share in runs taken for the first time.
2. **`VICTORY_WINDOW_LOCK_MB=<n>`** (off by default; preset `window-lock` = 512).
   - After a window's refresh, the 64 KiB pages of its CPU side that the refresh copied into are locked in the
     working set with `VirtualLock`, up to n MB in all. A bit per page in the window marks what is locked, so a
     page is locked once.
   - Pages are unlocked when the window goes, in `Drop`, while its buffer is still mapped.
   - The working-set minimum is raised by n MB once, as locking needs.
   - Only the host's own copy is locked, never title memory. A page over the budget, or one the kernel refuses,
     is counted and left as it was.
   - Mapped windows (`VICTORY_WINDOWS_BAR_MB`, card memory) and windows in place are left out.
   - What it changes is only which pages Windows trims, so correctness can't change. The cost is n MB of RAM
     that Windows can no longer take for anything else.

## Expected gain

The switch removes the faults on the CPU's side. Title memory's side stays: it is the title's memory, and its
pages are usually warm because the title just wrote them.

- If the line shows the CPU's side mostly out, the gain is about half of the excess over the big buffers' rate.
  That is **2-3 ms of helper time in ordinary scenes and 5-8 ms in the city**. On the submitting thread, which
  waits on the helpers, that is about a third: **1 ms and 2-3 ms**.
- If it shows both sides in, the cause is elsewhere. Read the line's split then:
  - "asking the watch and planning" large: the guards or the asking;
  - "taking" large with pages in: locks.
- 512 MB covers the pages the windows copy into for some 25-50 frames of city refreshes. The line's "MB now"
  shows when the budget runs out. Then try 1024 if RAM allows. With under 1 GB free, as in the city, locking
  more can push the title's own pages out instead. Compare the RAM line's "of it in RAM" between the variants.

## How to test

`.\scripts\ab-test.ps1 -Exe <game> -Variants base,window-lock`, A-B-B-A. Run it once in an ordinary scene and once
in the city drive of docs/city-drops.md.

- In `base`, read the new line first: the shares out of the working set decide whether the switch can help.
- Compare the card-buffers line's "other ... ms", the preparing line's refreshes, and the frame times. Under 5 % is
  noise.
