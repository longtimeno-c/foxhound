# Small title buffers on the card (`VICTORY_CARD_BUFFERS_MIN_KB`)

docs/findings.md, "What is next", item 2: "The card: small buffers' copies in its own memory
(`VICTORY_CARD_BUFFERS_MIN_KB=64`, after fxceless c36971b2; not measured here yet)". This is
what the switch does, what was wrong around it, how it is counted now, what a synthetic probe
on an RTX 4070 says, and how to measure it with the title.

## What it does

Every title buffer the card reads gets a host copy (`crate::shadow::lookup`), its size rounded
up to 64 KiB. A copy is one of two kinds:

- **One side, in the PC's memory.** A buffer in write-back system memory
  (`Host::shared_buffer`, `D3D12_HEAP_TYPE_CUSTOM`, L0) that the CPU maps and the card reads and
  writes over PCIe. Before each submission the changed title bytes are copied into it
  (`Shadow::update`); what shaders write is found on the CPU by comparing with a snapshot
  taken before the submission and copied back into title memory.
- **Two sides, the shaders' in the card's memory** (`VICTORY_CARD_BUFFERS`, on by default).
  The CPU side is the same buffer as above and is refreshed the same way (`Shadow::update`
  costs the same); the ranges that changed are noted (`Card::dirty`) and, before each
  submission, copied up to the card side (`Host::card_take` / `card_record`: copy commands,
  or word pairs in one dispatch for runs of 256 bytes or less, `host/send.rs`). Shaders then
  read and write VRAM. What shaders wrote is found on the card: a compute pass of ours hashes
  each declared range by 64 KiB piece against hashes from before (`Card::before`, a small
  buffer per copy), and only pieces that differ are fetched and merged back into title memory
  (`Host::card_back`; with `VICTORY_RELAY=2` / `VICTORY_RELAY_COPY=1` that fetch does not hold
  up the submitting thread).

Which kind a copy is depends on its size (`card_limits`):

| Size | Without the switch | `VICTORY_CARD_BUFFERS_MIN_KB=64` |
|---|---|---|
| below the least size (16 MiB on a card of 12 GB or less, 4 on 16 GB, 1 from 20 GB; or `VICTORY_CARD_BUFFERS_MIN_MB`) | PC memory | card (the "small" copies) |
| the least size or more, up to 1 GiB | card | card |
| any, once the copies hold `VICTORY_CARD_BUFFERS_MB` (18 % of the budget, 512 to 2048 MB, on 12 GB cards) or the card is past 97 % of its budget | PC memory | PC memory |

`VICTORY_CARD_BUFFERS_MIN_KB` sets the least size in KiB (so it can go below the 1 MiB floor of
`VICTORY_CARD_BUFFERS_MIN_MB`, and it wins over it); 64 or less means every title buffer, as
sizes are rounded to 64 KiB. 0 or not a number counts as unset. `VICTORY_CARD_ALL=1` makes every
copy two-sided whatever the size (the card side in PC memory when the card has no room).

### What each way costs

| | One side (PC memory) | Two sides (card) |
|---|---|---|
| Making a copy | one committed buffer (0.22 ms on the probe) | two (0.22 + 0.27 ms); 64 KiB ones are made ahead by `victory-ahead` (`VICTORY_BUFFERS_AHEAD`, 4096 first, 1024 kept) |
| CPU per submission | refresh of changed bytes (same) | refresh (same) + noting dirty runs + taking them + recording the copies up (about 0.4 µs a copy command on the probe) |
| Shader writes | snapshot on the CPU before, compare and copy back after | hashes on the card, fetch only differing pieces; the first declared write makes the copy's hash buffer |
| Bus | every shader load, store and atomic crosses PCIe | only the changed runs go up, the differing pieces come back |
| VRAM | none | the copy's size, plus a page or so of hashes once shaders write it |
| GPU | loads at bus speed and latency | loads at VRAM speed, plus the copies up and the hash pass |

### Related switches the launcher sets

`VICTORY_WIDE_THREADS` (threads that do the refreshes, both kinds), `VICTORY_JOIN_COPIES=1`
(title buffer copies done on the CPU joined where they continue each other),
`VICTORY_RELAY=2` and `VICTORY_RELAY_COPY=1` (fetches of what shaders wrote on card sides run
beside later submissions), `VICTORY_CARD_REHASH_RUNS`, `VICTORY_CARD_STEPS`, `VICTORY_CARD_AWAKE`
(card-side compare and steps). `VICTORY_UPLOAD_AHEAD=1` is about textures, not these buffers.
`VICTORY_INPLACE` (title memory read in place) is never used for a copy at the card's least size
or above, so with `MIN_KB=64` it applies to no title buffer.

## Current defaults

| Where | `VICTORY_CARD_BUFFERS_MIN_KB` |
|---|---|
| The code (switch unset) | not set: least size from the budget, 16 MiB on this PC's RTX 4070 12 GB |
| `launcher/Launcher.cs` (`Base`) | `64` |
| `scripts/play-foxhound.ps1` | `64` |
| `Play-VIctory.cmd` | `64` (unless already set) |
| `scripts/play.ps1` (the older diag-build script) | not set (it does not agree with the other three) |

So every launch through the launcher has run with it, without a measurement of what it gives.

## Bugs found and fixed

1. **256 MB of VRAM made ahead and never used without the switch.** `card_room_for` told the
   `victory-ahead` thread that card buffers of 64 KiB were wanted whenever a copy of any size
   was about to go to the card. With the least size at 16 MiB no 64 KiB copy ever goes there, so
   4,096 card buffers (256 MB of a 12 GB card) were made at the first big copy and held for the
   whole run. Now they are wanted only when the least size is 64 KiB or less; the thread still
   starts there and still makes the CPU-mapped ones (same count kept as before). With
   `MIN_KB=64` nothing changes.
2. **`send_copied` went over every card copy at every title buffer copy done on the CPU.**
   With `VICTORY_SEND_OWN` (on), each title `CopyBufferRegion` run on the CPU took a strong
   reference to every copy on the card (thousands with `MIN_KB=64`; the code notes 3,900 in the
   first gameplay area) to find the few it touched. The list of card copies now keeps each
   copy's title range, and only overlapping ones are taken. Same result, without O(copies) atomic
   operations and an allocation per CPU copy.
3. **Hash buffers counted at 48 bytes.** The hashes of a 64 KiB copy are 48 bytes in a committed
   buffer of their own; the "their bytes from before" count summed 48 bytes where the card's
   usage grows by a page (4 KiB measured on the RTX 4070; D3D12's allocation info says 64 KiB).
   Counted in whole pages now. Only log numbers change.
4. **One info line per card copy.** "a buffer's host copy is in the card's memory" was logged
   at info level for each copy; with `MIN_KB=64` that is thousands of lines, most in the frame a
   scene starts (the frame that already waits on buffer creation). Small copies now log it at
   debug level and are counted on the new line; big ones as before.
5. **Silent refusals for the limit.** A copy turned down because the copies already held
   `VICTORY_CARD_BUFFERS_MB` was not counted anywhere. With small copies on the card that is how
   a big, hot buffer ends up in PC memory, so it is counted now (small and big apart).
6. `VICTORY_CARD_BUFFERS_MIN_KB` values above 2^54 wrapped; the multiplication saturates now.

Checked and not changed: buffers that change size (a new title buffer at an address is a new
entry with its own copy; the old one's card bytes are given back when it is dropped); aliasing
title buffers (each has its own copy; `send_copied` still reaches all that overlap a CPU copy);
shader writes read by the CPU (declared ranges are compared on the card, undeclared writes are
not found, as for big copies: documented at `shadow::cards`); VRAM near the budget (no card copy
past 97 % of the budget with `VICTORY_CARD_ROOM_FOR_BUFFERS`, on; the texture queue keeps room
for copies not made yet, at most 1 GiB). Small and big copies share `VICTORY_CARD_BUFFERS_MB`
(about 2 GB on a 12 GB card) and the room the texture queue keeps for them.

## New: `VICTORY_CARD_BUFFERS_SMALL_MB`

The most MB of small copies (below the least size there would be without `MIN_KB`) on the card.
Unset (the default) changes nothing: small and big share `VICTORY_CARD_BUFFERS_MB`. Set, a small
copy past it stays in PC memory, so that the burst of thousands of small buffers when the world
loads cannot take the room of the big ones. The check is not atomic with the making of a copy,
so threads making copies at the same moment can pass it by a few buffers.

## Counters

Every five seconds, after "host copies in the card's memory", one line (`crate::card_small`):

```
small title buffers on the card (below 16384 KiB; VICTORY_CARD_BUFFERS_MIN_KB=64): 3900 copies, 255.6 MB,
their hashes 2.1 MB; turned down for the limits since the start 0 small (0.0 MB) and 0 big (0.0 MB);
refreshes per frame (thread time, bytes, calls): small on the card 2.00 ms 0.30 MB 600 calls, big on the
card ..., small in PC memory ..., big in PC memory ..., other ...; taking and recording what goes up to
card sides 0.50 ms in 28.0 calls a frame
```

- copies / MB / hashes: small copies alive on the card and their VRAM (count, bytes, hash pages).
  With `VICTORY_CARD_ALL=1` this includes two-sided copies whose card side had to be in PC memory.
- turned down: small copies refused by `VICTORY_CARD_BUFFERS_SMALL_MB` or the shared limit, and
  big ones refused by the shared limit, since the start.
- refreshes by kind: summed thread time (`VICTORY_WIDE_THREADS` run them in parallel, so it can
  exceed wall time), bytes copied and calls of `Shadow::update`, per frame over the five seconds.
  "small" is relative to the least size without `MIN_KB`, so the unset run counts the same
  buffers as "small in PC memory". "other" is windows outside buffers, in-place and mapped copies.
  With `VICTORY_CARD_BUFFERS=0` nothing is classed small.
- taking and recording: the submitting side's time in `Host::card_take` and `Host::card_record`
  (all card copies, small and big): the CPU price of the card side beyond the refresh.

The existing line "host copies in the card's memory: N copies M MB ..." still gives all copies
(windows included), MB sent up, pieces compared and fetched, and the waits for the card.

## Synthetic numbers (no title)

`cargo run --release -p victory-gpu --example card_small_probe -- <buffers> <frames> <% changed> <runs> <bytes per run>`
makes N buffers of 64 KiB each way and, per frame, writes the changed runs on the CPU, records one
copy per run up to the card side, and has the card read every buffer whole from each side (copies
into VRAM: a best case for the bus; shaders' scattered loads over PCIe do worse). RTX 4070 12 GB,
Ryzen 7 5700X3D, release, 60 frames:

| Buffers, % changed a frame, runs x bytes | CPU writing (both) | recording copies up | card's time for them | card reads all from PC memory | from VRAM |
|---|---|---|---|---|---|
| 4096 (256 MB), 1 %, 8 x 256 B | 0.02 ms | 320 copies, 0.14 ms | 0.03 ms | 12.2 ms (22 GB/s) | 2.5 ms |
| 4096, 10 %, 8 x 256 B | 0.15 ms | 3,272 copies, 1.3 ms | 0.25 ms | 10.3 ms (26 GB/s) | 1.55 ms (173 GB/s) |
| 4096, 10 %, 2 x 4 KiB | 0.33 ms | 818 copies, 0.6 ms | 0.29 ms | 10.4 ms | 1.54 ms |
| 4096, 50 %, 8 x 256 B | 0.77 ms | 16,384 copies, 6.9 ms | 1.35 ms | 10.3 ms | 1.55 ms |
| 1024 (64 MB), 10 %, 8 x 256 B | 0.04 ms | 816 copies, 0.33 ms | 0.07 ms | 2.6 ms | 0.30 ms |

Making a buffer: 0.22 ms in PC memory, 0.27-0.33 ms in VRAM (4,096 small copies: about 1.1 s more
when the world loads, unless `victory-ahead` made them). VRAM: 64 KiB per small copy, 4 KiB per
hash buffer (D3D12's allocation info says 64 KiB for both).

Reading: per byte the card reads small buffers 6 to 8 times faster from its own memory. Cost: the
CPU records about 0.4 µs per run sent up (runs of 256 bytes or less go as word pairs in one
dispatch in the layer, so this is an upper bound for them), which lands on the submitting thread,
the thread README.md names as the limit. The trade is good when the card reads the small buffers
often and the title changes few runs of them per frame; it is poor when thousands of runs change
each frame and the card reads them once.

## Testing with the game

Same save, same route, Series X profile, DLSS Quality, pipelines warmed (`victory warm` or a second
start), full log. Three to five minutes each, at least one heavy scene (the README's 8,000-draw
scenes) and one cutscene. Alternate the order (A B B A) to spread out heat and caching.

1. **A**: launcher with `VICTORY_CARD_BUFFERS_MIN_KB` removed (play-foxhound.ps1 `-More
   @{VICTORY_CARD_BUFFERS_MIN_KB='0'}`; 0 counts as unset).
2. **B**: `64` (today's launcher).
3. Then `256` and `1024` (only copies of 256 KiB / 1 MiB or more go), and `64` with
   `VICTORY_CARD_BUFFERS_SMALL_MB=256` / `512`.

Compare, per run:

- the frame line: ms/frame, "preparing: copies ... ms", "on the GPU", the card's idle share;
- "small title buffers on the card": copies and MB (VRAM), refreshes "small on the card" in B
  against "small in PC memory" in A (bytes should match; time should too, as the refresh is the
  same work), "taking and recording what goes up to card sides" (B's extra CPU), and "turned down
  ... big": if B turns big ones down that A put on the card, the switch costs where it matters;
- "host copies in the card's memory": MB sent up per frame, pieces fetched, waits for the card;
- "card buffer limits" at start (least size, `card_buffers_min_kb_without_min_kb`, limit, small
  limit);
- "buffers of 64 KiB made ahead": with A it should now say 0 on the card;
- "no card copy for a title buffer of ..." lines (refused near the budget).

VRAM on a 12 GB card (budget about 11 GB): watch "the texture queue's room" line and the memory
line. B adds up to the count x 64 KiB (3,900 copies are 250 MB) plus hashes, within the 2 GB the
copies may take. If textures start waiting ("no room, new textures wait") or the room line shows
more than about 10.5 GB in use in B but not in A, the small copies are pushing textures out: try
`VICTORY_CARD_BUFFERS_SMALL_MB=256`. Keep the result (frame time, preparing copies ms, GPU ms,
VRAM) in docs/findings.md, item 2.
