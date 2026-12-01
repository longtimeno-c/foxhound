# Splitting the preparing thread

The frame rate in heavy scenes (6,000 to 10,000 draws) is held by one thread of the layer: the one that prepares
each submission and gives it to the card. It needs 32 to 37 ms a frame where the title asks for 33.3
(docs/findings.md, RTX 4070 SUPER, 2026-11-28). "What is next" item 1 there: split what one submission does over two
threads in a row, and ask for the next submission while this one is sent.

This note maps that thread, says what of the split is done already, what this branch adds
(`VICTORY_PREP_SPLIT=1`, off by default), and what could follow.

## Where the thread is

With `VICTORY_THIN=1` (the launcher's) or `VICTORY_ASYNC_SUBMIT=1`, the title's submit calls only put their lists in
a line (`crates/victory-gpu/src/queue/behind.rs`, `submit` at 841). One thread of ours, `victory-submit`
(`started` at 774, `Lane::serve` at 267), takes from that line whatever is free to run, oldest first, and does it
(`Job::go` at 620). A submission becomes `Host::execute_late` / `execute_parts` (host.rs 6503), then
`Host::send_late` (6527), which calls `Host::submit` (6944) with `late = true`.

With `VICTORY_SUBMIT_SPLIT=1`, `VICTORY_RELAY=2`, `VICTORY_RELAY_COPY=1` (all three set by the launcher) a
submission is *published* (`split_send` at 3525): `submit` returns before anything goes to the queue, and a second
thread, `victory-send` (`sender` at 3626, `Host::send_published` at 6638), does the rest. That is PR #80 (Grein's
port of Biskwit's work), and with it `VICTORY_ASK_FIRST=1` (the write-watch asking begun on a thread of its own as
soon as the submission holds its lock) and `VICTORY_OFF_LINE=1` (the slots that steps done on the card fill are
written by the sender). The profile in docs/findings.md was taken before PR #80: its "driver and runtime, about
25 %" still had the sends in it.

## What one submission goes through

On `victory-submit`, all under the submission lock (`Host::submitted`), in this order (host.rs, `Host::submit`):

| # | Stage | Where | Frame-line part |
|---|---|---|---|
| 1 | The submission lock; with a submission that is not published, the wait until every published one was sent (`wait_sent`) | 6956 | `SPLIT[11]` "waiting for the submission lock" |
| 2 | The heaps' records begun (`VICTORY_HEAP_SYNC_FIRST`), the write-watch asking begun beside (`VICTORY_ASK_FIRST`: `copy_spans`, `watch::ask_first`) | 6983-6997 | `SPLIT[8]`, `[0]` |
| 3 | Steps done on the card planned (`card_steps`, host/card_steps.rs 949): reads of what flights may still write, done by a list of ours in front | 7000 | `SPLIT[12]` |
| 4 | The wait for flights it reads from (`relay_wait` / `settle`), if 3 did not take it | 7007 | `SPLIT[13]` |
| 5 | The heaps' records begun (again, after a wait), the sweep of retired objects | 7030-7085 | `SPLIT[14]` |
| 6 | The write watch asked for everything the submission refreshes (`ask_once`, or the end of 2), the refreshed view memory guarded in one go (`guard_ahead`) | 7110-7138 | `SPLIT[0]` |
| 7 | Title bytes under flights' writes: settles if a refresh would read what a flight may write | 7140-7161 | `SPLIT[1]` |
| 8 | Refreshes ahead of writes, then each list's steps (`run_deferred` at 9198: copies, fills, placed copies, refreshes gathered into a batch, our host steps, texture checks) and its prelude (`HostList::prelude` at 8413: the textures' states moved on, the prelude list recorded) | 7165-7185 | `SPLIT[2]` (refreshes `[6]`, copies `[7]`) |
| 9 | The last refreshes (`batch.flush`, spread over helpers) | 7186 | in `SPLIT[2]` |
| 10 | Snapshots of what shaders may write (`take_snapshots`) | 7190 | `SPLIT[3]` |
| 11 | What goes up to copies in the card's memory taken (`picked::declare`, `card_take`), placed copies' references | 7202-7240 | `SPLIT[4]` |
| 12 | Published: its fence value, the handoff | 7240-7277 | |

Then, still on `victory-submit`, `send_late`: the flight goes into the line (`LINE`), the handoff to the sender
(`publish` at 3585), and the decision whether to wait (too many lists in the air, bottom-of-pipe writes, sizes the
title asks about). That part is `AFTER_SEND`.

On `victory-send` (`send_published`): what goes up to copies in the card's memory recorded (`card_record`), the wait
for the heaps' records, the slots that wait for textures, the slots of steps on the card, `ExecuteCommandLists`, the
fence's signal.

## What depends on what

The order inside one submission is mostly forced:

- 6 must come after 3-5. A wait for flights (4, 7) lands what they wrote into title memory; the asking must see
  that, which is why `VICTORY_ASK_FIRST` asks again whole after one.
- 8 depends on 6 (refreshes copy only what the watch says was written) and on itself in order: a step of ours may
  write title memory (`Step::Copy`, `Step::Run`), and a later refresh of the same submission must read that.
  `Step::Run` ends the one asking (`watch::ask_once_end`).
- 10 after 9: the snapshots are of the refreshed bytes. 11 after 10: what goes up is the copies' CPU sides as the
  refreshes left them, taken before the next submission's refreshes write them (`send::take`).

Between submissions:

- Submission N+1's asking (its 6) must come after N's steps (N's 8): those write title memory, and the guards and
  the journal learn it (`watch::wrote`). Begun earlier, it would miss them.
- N+1's 3, 4 and 7 look at the line of flights, which N joins in `send_late`.
- The textures' states (`HostTexture::state`) move on in the lists' order, in 8 (`prelude`): N+1's preludes start
  from where N's left them. Twins' sides the same.
- The heaps' records: a round begun for N+1 must not be older than what N's steps wrote into a heap
  (`heap_marks::prep_wrote`).
- Fence values are given under the submission lock in the order of publishing; the sender sends in that order
  (`SENDS`), and a submission that is not published first waits for all published ones (`wait_sent`).
- The title's memory: only the landings (relay threads) and our steps write it; the guards and the write watch are
  behind their own locks, and the title's threads go on writing meanwhile.

So stages 1-11 of one submission cannot simply run beside stages of the next: each depends on the one before it,
and N+1's early stages depend on N's late ones. What can move to another thread without changing any order is work
whose *result* nothing on `victory-submit` reads: the sends (done, PR #80), and the recording of lists whose
content is already decided.

## The split

Two threads in a row, as PR #80 made them:

```
victory-submit: [1..11 of N][publish N][1..11 of N+1][publish N+1] ...
victory-send:                [send N: record, wait heaps, execute]  [send N+1] ...
```

The hand-off is `Handoff` (host.rs, beside `split_send`): the lists, their cut points, the fence value, what was
taken for copies in the card's memory, the heaps' round, the slots. The invariants are those listed at
`split_send`: a published submission counts as in the air for everything the next one asks; its CPU work is done;
nothing of ours goes to the queue ahead of it; the sender never takes the submission lock.

**This branch moves one more thing to the sender: the recording of the lists' preludes** (`VICTORY_PREP_SPLIT=1`,
read in `prep_split`, host.rs 1548, documented there).

A prelude is a small list that runs in front of each of the title's lists that moves a texture's state, copies a
depth plane's twin, or uploads a texture decided at submission. Each is an allocator reset, a list reset, barriers,
copies and a close: driver calls, on `victory-submit`, in stage 8, for every such list of every submission.

With the switch, `HostList::prelude` still does everything that decides what the prelude does, on
`victory-submit`, in the lists' order: the textures' real states moved on to those the list leaves them in, the
twins' sides, the uploads claimed (`finish_refresh`). Only the recording is put in the handoff
(`PreludeRecording`); the sender records them first, before anything of the submission goes to the queue. The list
object stands in the submission's lists from the start, as before (it is the same object recorded or not), so the
lists' order and cut points do not change.

Why that keeps every invariant:

- Nothing on `victory-submit` reads what is recorded. What later submissions read (states, twins, uploads) is
  decided where it was.
- Nothing but the sender touches a prelude until its submission has landed: the list gives it back at its reset
  (`HostList::reset`, `list::recycle`), after the card ran it, which is after it was sent. A list named twice in
  one submission is recorded twice, in order, as before.
- Every resource a recording names is held: the twins and depth planes and the uploads (staging buffer and host
  copy) by the recording itself, those whose states it moves by the list (`HostList::states`, until its reset).
  The allocator and the list are held by the recording, too.
- A failed recording ends the run (`fail`) as before; a panic on the sender ends it as any other there.
- Not published (switch `VICTORY_SUBMIT_SPLIT` off, a submission that is waited for, the present's copy): recorded
  where it was, exactly as before. With `VICTORY_PREP_SPLIT` unset the only change is a clock read around each
  recording, for the new log line.

## Expected gain

Not measured. The upper bound is the submitting thread's prelude recording time, which the frame line now gives
("the lists' preludes per frame: N recorded by the submitting thread in X ms"). Estimate: a few hundred preludes a
frame in a heavy scene at roughly 5-20 µs each (two resets, a close, some barriers; more with uploads), so about
1-4 ms of the 32-37 ms. It is worth having only if:

- X is a millisecond or more in heavy scenes (the line with the switch off says so), and
- the sender has room: its own line ("the thread that sends prepared submissions, per frame ... it worked N ms")
  must stay well under the frame, or the time comes back as "other submissions waited N ms for it" (the present's
  copy and any submission that is waited for wait for every published one first).

## Risks

- A prelude recorded later than before is still recorded before its submission goes to the queue, but a driver
  that tracks resource states (the debug layer) now sees the recording on another thread. D3D12 lists are free-
  threaded so long as one thread records a list at a time, which holds.
- The sender gets more work. If it becomes the wall, `victory-submit` waits for it at the present's copy
  (`wait_sent`), and nothing is won.
- A path that resets or reuses a prelude before its submission was sent would record into a list in use. Today the
  only givers are the reset after landing and `list::recycle` after landing; a new giver must keep to that.
- Device-removed reports (`removal_data`) read lists as they are; for a published submission they are recorded by
  the time it can fault.

## What could follow

1. Record more of what `victory-submit` records into lists it does not read again: the list of steps done on the
   card (`card_steps::take_steps`, its copies and barriers) after its plan, as `card_record` already is for copies
   in the card's memory.
2. Ask for N+1 while N is sent, properly: N's last write of title memory is in stage 8 (9 does not write title
   memory). If `victory-submit` looked into the line for N+1 at that point and began its write-watch asking (`ask_first`)
   after N's stage 9, the asking would overlap N's 10-12 and the sender. It must be made again whole if N+1 then
   waits for flights (as `VICTORY_ASK_FIRST` does now), and N+1's lists must be known (translated) by then.
3. Work out what is pure of N+1's lists (the spans to ask about, `guarded_refreshes`, the shape of
   `does_and_fills` without the flights' ranges) on a helper while N refreshes. Small, by the frame line's "of them
   finding what to ask".

Each of these needs the frame line of a heavy scene first: what is left on `victory-submit` after PR #80 has not
been profiled.

## Testing with the game

Build: `cargo build --release --locked -p victory`. Start through the launcher (it sets `VICTORY_SUBMIT_SPLIT=1`,
`VICTORY_RELAY=2`, `VICTORY_RELAY_COPY=1`, without which the new switch does nothing):

```powershell
# Off (as before)
.\scripts\play-foxhound.ps1 -Exe <game.exe>
# On
.\scripts\play-foxhound.ps1 -Exe <game.exe> -More @{ VICTORY_PREP_SPLIT = '1' }
```

Use the same save and the same heavy scenes in both: a cutscene with 6,000 or more draws a frame (the frame line's
draw count says), a street chase, and the dense windows where earlier runs fell to 18-25 fps. Two or three runs
each; scenes differ from run to run, so read differences under about 5 % as nothing.

In the log (`%LOCALAPPDATA%\victory\logs`), every few seconds:

- `victory_gpu::frame_times`: "frame times: N frames, median, p95, p99, longest; over 50 ms, over 100 ms". The
  result.
- "preparing per frame, the submitting thread: N ms in its submissions ...": the thread this is about. With the
  switch on its total should fall by about the prelude time.
- "the lists' preludes per frame: N recorded by the submitting thread in X ms, M by the thread that sends in Y ms
  (VICTORY_PREP_SPLIT is on/off)": off, X is the most there is to win; on, the first pair should be near 0 and the
  second take it (the present's copy and submissions that are waited for still record their own).
- "the sending thread's part of the preparing per frame (VICTORY_SUBMIT_SPLIT): N ms recording the lists'
  preludes ...", and "the thread that sends prepared submissions, per frame ... it worked N ms ...; other
  submissions waited N ms for it": the sender's load. If the wait grows by what the preparing lost, nothing is won.

What to watch for visually: anything a prelude does wrong would show as textures with wrong content or
none (uploads), depth-tested decals or shadows out of place (twins), flicker where a texture's state is wrong, or a
device loss. Look at texture streaming as a scene starts (new textures uploaded through preludes with
`VICTORY_PRELUDE_UPLOADS=1`), at characters' faces and clothes, at shadows, and play long enough to cross a few
scene cuts. A device loss names its lists in the log; say whether the switch was on.
