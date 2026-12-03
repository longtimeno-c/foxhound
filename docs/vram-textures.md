# The card's memory and textures picked by index (2026-12-02)

The first play session on an RTX 4070 12 GB (1440p, DLSS Balanced, Frame Generation on) showed faces without
their textures, hair half drawn, and textures that took minutes to fill in. The log seemed to blame the card's
memory: "textures picked by index: the card has no room for more; they wait", a "N waiting" count of 4,000 to
16,000 for minutes, and 10.5 GB of the card in use against a budget of 11.0-11.2 GB. This note reads that log
against the code. In short, **the card's memory did not hold textures back in this session**, and the "waiting"
count is mostly something else. Two small switches follow from what the log does show.

The faces themselves are upstream #378 (the head blend-shape kernel made late), ported behind
`VICTORY_FACE_KERNELS=1` by another change. It is not covered here.

## What decides "no room"

`resource::room` (resource.rs) weighs, every pass:

    in use (the system's number) - free space in our texture blocks
      + room kept for card copies of title buffers not made yet
      + room kept for render targets (3,072 MB until the world's targets settle for 20 s, then 0)
    against the line: the budget less max(768 MB, 5 %), never under 90 %   (VICTORY_TEXTURE_ROOM_PERCENT)

It also says no room while what is in use is within 256 MB of the budget (`VICTORY_ROOM_REAL`), and always says
room under a floor of min(2 GB, budget / 4) of textures. The 10-second "the texture queue's room" lines of the
session give the terms, for example at 00:28:24: 10,432 MB in use - 795 free in blocks + 0 + 0 = 9,637 MB
against a line of 10,258 MB of a budget of 11,026: room.

**What happens without room** is not waiting. In `draw.rs` `heap_textures`:

- a slot whose host texture already exists is brought up to date anyway (`VICTORY_REUPLOAD_WHEN_FULL`): 8,500
  times in this session;
- a new texture is made in the PC's memory while that has room (`VICTORY_TEXTURES_IN_PC`, on): 2,000 textures,
  360 MB, sampled over the bus. `back_to_card` moves them back once the card is under its line (1,069 so far);
- only if neither applies is the slot held back. **"held back for room" was 0 in every one of the 110
  five-second lines.** The warning is printed once, the first time a pass finds no room (00:23:52).

## What fills the card

The "card's memory by what holds it" line, at 00:28:24 (10,432 MB in use of 11,026):

| What | MB |
|---|---|
| host copies of textures the title fills (streamed textures) | 3,643 |
| render targets and their twins | 2,076 |
| copies of title buffers and windows in the card's memory | 2,012 |
| of which the small ones (`VICTORY_CARD_BUFFERS_MIN_KB=64`) | 660 |
| free space inside our texture blocks (795 MB, 590 of it resting before reuse) | 795 |
| not counted by the layer: DLSS and Frame Generation, pipelines, heaps, the swap chain | 1,892 |

Copies of title buffers sit at their own limit (`card_buffers_max_mb=2023`), and none was turned down. The
textures are a third of the card.

## Are unused textures let go?

Yes, within one rule. `resource::let_go_idle` (the sweep, before each submission) lets go of a host copy the
title fills when nothing has used it for a while and nothing holds it: no list not yet reset and **no descriptor
slot**. Near the line it takes the longest idle first (`host::vram_keep_below`: nothing below line - 2 %, 5 s
idle down to line - 5 %, 1.5 s idle above line + 5 %). In this session: 535 sweeps, 0.63 ms each.

What it cannot let go is a texture a slot still views. For textures picked by index the layer cannot tell
whether a shader still samples one; it knows only that the title keeps its view in the heap. Letting such a
texture go and putting it back when it is next picked would need the card to say what it sampled (feedback
from the shaders), which the layer does not have. Since nothing was held back for room, this was not built.

## In what order waiting textures are uploaded

`TextureQueue` (descriptor/host.rs), `Due::ordered`: first the slots looked at before (memory not mapped, or
mapped in part, and **the looks again at textures uploaded whole**), then the others, newest write and oldest in
turns. A pass stops at its time (`VICTORY_TEXTURE_STAGE_MS=16`, and `VICTORY_TEXSPK_PASS_MS=8` a frame for all
passes; both set by play-foxhound.ps1 and the launcher) or its bytes. Lower levels first is already the rule:
a streaming texture's small levels lie at the start of its memory and arrive first, it is uploaded with what
is there and again as more arrives, and a host copy holds only the levels its views show
(`VICTORY_HELD_LEVELS`: 109,515 such copies in this session).

## What the "N waiting" count is

It is every slot in the queue, and most of them are **textures already uploaded whole, waiting for a look
again** (`RECHECK_FRAMES`, 4 to 400 frames later, in case the title wrote them with nothing to tell of it). The
queue line every 10 s splits it:

| Time | In the queue | of them uploaded whole, to be looked at again | due and not uploaded yet: the oldest written |
|---|---|---|---|
| 00:23:12 | 17,319 | 15,593 | 3 frames ago |
| 00:24:22 | 15,878 | 14,267 | 8 frames ago |
| 00:25:07 | 10,481 | 8,735 | 27 frames ago |
| 00:27:26 | 13,565 | 9,803 | 8 frames ago |
| 00:28:09 | 9,276 | 9,079 | 0 frames ago |

"Served for the first time" lines say the same: 13,000-19,700 textures in five seconds, 1.2-3 frames after they
were due, 18 at most. Textures picked by index were not starved.

## Why textures took minutes, then

From 00:23:10 to 00:25:00 the title ran at **0.5 to 3.6 fps** with **300 to 876 pipelines being made** and up
to 3,472 draws a frame dropped for a pipeline not made yet. This was the first launch (CLAUDE.md: the first
launch translates shaders, and every scene stutters the first time). The title streams by its frames, and at
3 fps a stream of a few seconds takes a minute. A draw without its pipeline draws nothing: hair and other
parts missing in those minutes are that, not memory. Pipelines being made fell to 0 by 00:25:00; frames
reached 28-30 fps by 00:26:18. Judge textures from a second launch, or after `victory warm`.

Two things in the log are real but small:

- The pass stops at its time, never at its bytes: 3,313 passes stopped at their time, 0 at their bytes. Of
  56,000 slots it took in the five seconds to 00:27:43, 30,500 were looks again that found the texture unchanged
  and 2,500 were uploads. The looks again come first in each pass.
- 170 textures were found changed after their upload with nothing to tell of it. Their pages are shown by the
  title at other addresses too (`blocks_shown_elsewhere` 1 to 127), where it writes them. 9 of them were found at
  the fifth and last look, 576 frames after the upload: such a texture changed later than that is never found.

## The view heap's cap

"host view heap capped at 1000000; views past it read a null slot count=1245184": the title's heap has 1,245,184
slots. NVIDIA's driver makes no shader-visible view heap over 1,000,000 (`probe_view_limit` tries 2^21 and falls
back), so it **cannot be raised** there. Of the 1,000,000, 393,216 are kept for tables made per draw
(`capped_dynamic`; 262,144 ran out in play), which leaves the title 606,784 slots. A title slot past that is
reported once per new highest by "title slot past the host heap" (`descriptor/host.rs` `mirror_inner`). **There
was none in this session**; the highest slot the log names is 593,253. On an AMD card (no cap) the highest seen
was about 720,000, so some scene may reach past 606,784: look for that warning. Then `VICTORY_DYNAMIC_SLOTS` gives
the title more slots at the cost of tables per draw.

## The switches (both off by default, `=1` turns on)

| Switch | What | Counters |
|---|---|---|
| `VICTORY_FRESH_FIRST` | the pass takes the due slots never uploaded before the looks again at textures uploaded whole, within each pass (draw.rs `fresh_first`) | passes reordered, slots moved ahead |
| `VICTORY_RECHECK_SHOWN` | a texture whose pages the title shows elsewhere is looked at again every 400 frames for as long as its slot holds it, instead of no more after the fifth look (draw.rs `recheck_shown`) | last looks that kept looking, changes found by those later looks |

While either is on, draw.rs logs one line every 5 s: "textures picked by index, since the start: N passes took
fresh slots first, M slots moved ahead of looks again (...); K last looks kept looking as the pages are shown
elsewhere, F changes found by those later looks (...)". With `VICTORY_RECHECK_SHOWN=1` the warning "a texture
picked by index changed after its upload" shows `looks=5` for a change found by a later look.

What to expect, and to check:

- `fresh-first`: "served for the first time ... frames after they were due" should fall, most in scenes with
  many looks again (a new area). The pass's time and the frame time should not change. If "moved ahead" stays
  near 0, the looks again were not in the way.
- `recheck-shown`: F > 0 proves textures went stale past the fifth look. K grows with the textures shown
  elsewhere; the queue's "uploaded whole and waiting to be looked at again" grows by about K. Each costs a 48 KiB
  read every 400 frames: the pass's "looking again at slots uploaded whole" ms should stay small.

Not built, and why:

- **Letting go of slot-held textures (LRU) under pressure**: nothing was held back for room, and without
  feedback from the shaders a texture let go would be picked and made again at once.
- **Lower levels first**: already the rule (above).
- **A smaller share for card buffer copies when the card is tight**: the copies are at their own limit, none
  turned down, and moving them to the PC's memory slows the card (docs/card-buffers.md). The `card-unset`
  preset (docs/ab-testing.md) already measures dropping the 660 MB of small ones.
- **A larger view heap**: the driver refuses one (above).

## The session of 21:27 (2026-12-02)

VRAM was not what delayed textures. "No room" stood in 7 of 285 five-second windows, mostly at scene changes, when
1.1-1.75 GB is kept back for render targets. A typical moment (21:46:35): 10,621 MB in use of a budget of 11,048:

| What | MB |
|---|---|
| the title's textures | 4,321 |
| render targets and their twins | 1,865 |
| copies of buffers and windows (limit 2,023) | 1,657 |
| not counted by the layer: DLSS, Frame Generation, pipelines, swap chain | 1,512 |
| free space in texture blocks (128-3,600 over the session; "no room" does not count it as used) | 1,252 |

The launcher's "VRAM limit" only lowers the budget the layer plans with (`VICTORY_VRAM_BUDGET_MB`); Auto is the most.
The most comes back from Frame Generation off (about 1.4 GB), then from fewer small buffer copies (about 0.6 GB,
preset `card-unset`). The slow load-in and the flicker of that session are in docs/texture-popin.md.

## Presets (scripts/ab-test.ps1)

| Preset | Switches |
|---|---|
| `fresh-first` | `VICTORY_FRESH_FIRST=1` |
| `recheck-shown` | `VICTORY_RECHECK_SHOWN=1` |
| `vram-fit` | both, plus `VICTORY_DLSS_MODE=performance` (smaller scene targets) |

`vram-fit` changes the picture's resolution: compare its VRAM and its look, and its frame times only against a
base run with `-Dlss performance`.

## A launcher setting for 12 GB cards

DLSS **Performance** at 1440p renders the scene at 1280x720 in place of Balanced's 1484x835, a quarter fewer
pixels in every target the scene draws at its own size. The 2,076 MB of render targets are partly such targets,
so a few hundred MB come back. Frame Generation's own buffers are about 1.4 GB (CLAUDE.md step 8); on a 12 GB card
it is the largest single thing to turn off when the card is at its budget. The session does not show the card's
memory holding textures back, so neither is needed for textures; both are worth it when the "card's memory by
what holds it" line stands within 300 MB of the budget for minutes. Not measured yet.
