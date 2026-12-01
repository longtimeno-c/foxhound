# The perf bundle (`integration/perf-bundle`)

One branch from main (`94c3c5f`) to play and measure together:

- three local branches;
- 22 of the open upstream PRs, each as one squashed commit that keeps its author.

Each PR was read in full against main before it was applied. After each one, the branch was built
(`cargo build --release --locked -p victory`) and linted (`cargo clippy --workspace --all-targets --locked -- -D warnings`).
The launcher was also compiled after each PR that changes `launcher/Launcher.cs`.

The triage of all open PRs, including those not taken here, is in docs/upstream-pr-triage.md.

## Merged

The three local branches, in this order, with `git merge --no-ff`:

| Branch | What | Switch |
|---|---|---|
| `perf/card-small-buffers` | Small title buffers on the card: counters, a probe, and four fixes (docs/card-buffers.md) | `VICTORY_CARD_BUFFERS_MIN_KB` (the launcher already sets `64`), new `VICTORY_CARD_BUFFERS_SMALL_MB` (not set) |
| `fix/placed-reads-guards` | Guards for moved fills that could read other bytes than the wait (docs/placed-reads.md) | `VICTORY_PLACED_READS` (still off) |
| `perf/split-preparing-thread` | The lists' preludes recorded by the sending thread (docs/split-preparing-thread.md) | `VICTORY_PREP_SPLIT=1` (off) |

Then the upstream PRs. The fixes and small changes came first:

| PR | Title | Author |
|---|---|---|
| #257 | GPU: port X-only mesh indirect-dispatch correction | UncommonDLL |
| #277 | Residency: count what the pagefiles can still grow by as commit left | LuvAbyss (with shawn) |
| #300 | Return preparation errors to callers of Foxhound.exe --prepare | Yoshi-233 |
| #313 | Include texture candidate selection in sweep timing | bannnned |
| #321 | victory warm --waited: the pipelines a run waits for, ahead of it | Kajcsi |
| #323 | Cut the texture sweep's look short after 3 ms | Kajcsi |
| #325 | GameInput: the keyboard is a device for the title only when asked | Kajcsi |
| #333 | shadow: by_address limits the card bytes alive, not all ever placed | Bushyon |
| #380 | build-launcher: pass the layer's flags whole when a path holds a space | erdemcisse |
| #384 | Use one DXGI sample for VRAM budget diagnostics | Excaliburcccc |
| #387 | Speed up compute shader name searches with a reusable byte finder | Excaliburcccc |
| #396 | Logs: drop reasons and card memory by holder, in release | AVD-appezhax |
| #398 | Card awake: left out while Reflex paces frames (the 14 fps lock) | AVD-appezhax |
| #402 | Shaders: atomic subtractions on group memory are loops on NVIDIA | AVD-appezhax |
| #408 | The pre-commit hook is executable | ColorMeBoom |
| #383 | Present on its own thread; Streamline's over-budget warning is not a failure | AVD-appezhax |

Then those behind switches that are off by default:

| PR | Title | Author |
|---|---|---|
| #290 | Opt-in benchmark reporting and 8 GiB investigation | Z2VvZ2Vv |
| #372 | Refreshes: the journal taken per check of a copy known to copy nothing | yagizakkaya01 |
| #373 | Scratch chunks: the spare cap under limited memory tunable | yagizakkaya01 |
| #374 | Threads: three priority tiers | yagizakkaya01 |
| #379 | perf(gpu): add opt-in differential uploads for unwatched buffers | hatefulpineapple |
| #395 | Allow a smaller write-watch gap for submission-wide queries | Fernando-Laydner |

Each upstream commit names its PR in an `Upstream: readmet3xt-lab/foxhound#N` line. Credit for these changes goes to
their authors.

## Skipped

| PR | Why |
|---|---|
| #322 (Sweep behind the flights by default, and log slow sweeps) | It was on the list of opt-in switches, but as submitted `VICTORY_SWEEP_AHEAD` is **on by default**: it removes the settle every 1.5 s on the launcher's default path (`VICTORY_RELAY=2`). This branch takes only opt-in behaviour from that list. Take it again once its default is off. |

No PR was rejected on security grounds. Each diff was checked for:

- network access or downloads;
- running other programs or PowerShell;
- registry writes;
- DLL loading;
- signature checks;
- binaries or encoded data;
- changes to build.rs, `.cargo`, CI or scripts.

Points worth knowing:

- #277 *reads* one registry value: HKLM `...\Memory Management\PagingFiles`, with `RegGetValueW`. It writes nothing.
- #380 changes only `scripts/build-launcher.ps1`, and only to pass the same three compiler flags through
  `CARGO_ENCODED_RUSTFLAGS` instead of `RUSTFLAGS`, so paths with spaces survive.
- #290 adds `scripts/report-benchmark.ps1`. It only reads log files and prints a summary.
- #387 adds `memchr` to victory-gpu. It was already a pinned workspace dependency in Cargo.lock.

## Conflicts resolved

- **The three local branches** merged without textual conflicts. Two places were checked by hand:
  - `shadow.rs`: card-small and placed-reads touch different functions.
  - `host.rs`: card-small adds timers and lines, while split-preparing-thread changes the send path.
- **#277 against `fix/placed-reads-guards`** (`launcher/Launcher.cs`, the list of switches that need no shader
  rebuild): both entries were kept, `VICTORY_PLACED_READS` and `VICTORY_COMMIT_GROWTH`.
- **#323 against #313** (`resource.rs`, `let_go_idle`):
  - #313 moved the sweep's start time earlier, so the sweep statistics include choosing the candidates.
  - #323 used that start time for its 3 ms walk budget.
  - Resolution: the statistics keep #313's earlier start, and the budget gets its own clock (`walk_began`) started
    where #323 had it. The budget still bounds only the walk.
- **#290 against #396** (`pipeline/make.rs`): #290's `failure_reason()` helper is kept, with #396's wording ("refused by
  the driver: ...", "does not translate: ..."), so the benchmark line and the release drop reasons agree.
- **#290 against #277** (`residency.rs`, `refresh()`):
  - #277's commit headroom, `available_commit()`, which counts pagefile growth, is kept.
  - #290's benchmark sample is kept, with one field added: `under_commit_limit_mib` (the limit of the moment).
  - `scripts/report-benchmark.ps1` reads `available_commit_mib`, which now includes the growth.
- **#373 and #374 against #372**: rows added next to each other in the README switch table; all were kept.
- **#383 against `perf/split-preparing-thread`**: no textual conflict, but they share `wait_sent()` and `sender()`.
  - #383 waits for an outstanding present at the top of `wait_sent()`, and in `sender()` before each
    `send_published`.
  - The split branch records the preludes inside `send_published`, so they are still recorded after the present
    returns, and before anything of that submission goes to the queue. Queue order holds with both switches on.
- **#379 against `fix/placed-reads-guards` and `perf/card-small-buffers`**: no textual conflict.
  - #379 drops its baseline in `Shadow::writing`, and its candidate check requires `!written()`.
  - Placed-reads' new `gpu_writes_back` sets `written`, so such a copy is never diffed.
  - #379's host.rs hooks sit beside the card-small timers in the same card path, and do not interact with them.
- **#396 against `perf/card-small-buffers`** (`shadow.rs`, beside `card_stats`): merged cleanly.
  - `card_stats_alive()` reads `CARD_BYTES`, which counts the small copies too.
  - The hash bytes now count as the card holds them: whole 4 KiB pages.

## Switches: new and changed defaults

On by default (fixes):

| What | Default now | Back to before |
|---|---|---|
| Mesh indirect dispatches with Y/Z 0 run as (X,1,1) (#257) | on | none (it is a fix) |
| Commit headroom counts what pagefiles can grow by (#277) | on | `VICTORY_COMMIT_GROWTH=0` |
| Texture sweep walk capped per look (#323) | 3 ms (none under memory pressure) | `VICTORY_TEXTURE_SWEEP_MS=0` |
| The title does not see the keyboard as a device (#325) | keyboard hidden; keys still drive the stand-in pad | `VICTORY_KEYBOARD_DEVICE=1` |
| Streamline's "out of VRAM" warning (39) is success (#383) | on | none |
| Drop reasons every 5 s and card memory by holder every minute, in release (#396) | on (log lines) | none |
| Card-awake job left out while Reflex paces frames (#398) | on (matters with frame generation; the launcher sets `VICTORY_CARD_AWAKE=1`) | `VICTORY_CARD_AWAKE=always` |
| Atomic subtractions on group memory as compare-exchange loops (#402) | on NVIDIA, off elsewhere | `VICTORY_ATOMIC_SUB_LOOP=0` (or `=1` to force) |

Off by default (opt-in):

| Switch | What |
|---|---|
| `VICTORY_PREP_SPLIT=1` | Preludes recorded by the sending thread (needs `VICTORY_SUBMIT_SPLIT=1`, which the launcher sets) |
| `VICTORY_PLACED_READS=1` | Moved fills read where the copy takes its bytes from, with the new guards |
| `VICTORY_CARD_BUFFERS_MIN_KB` | Unchanged meaning; the launcher's `64` stays. New counters "small title buffers on the card" |
| `VICTORY_CARD_BUFFERS_SMALL_MB` | A limit of their own for the small copies (unset: they share `VICTORY_CARD_BUFFERS_MB`) |
| `VICTORY_PRESENT_ASIDE=1` | Present called on a thread of its own (needs the split sender) (#383) |
| `VICTORY_BENCHMARK=1` | Benchmark lines (with `victory_gpu::benchmark=info` in `VICTORY_LOG`) (#290) |
| `VICTORY_JOURNAL_SHORT=1` | Write-watch journal taken per check (#372) |
| `VICTORY_SPARE_MOST_MB=<16..4096>` | Spare scratch cap under limited memory (unset: 128) (#373) |
| `VICTORY_PRIORITY_TIERS=<submit>,<helpers>,<many>` | Thread priorities in three tiers (#374) |
| `VICTORY_UNWATCHED_DIFF=1` | Differential uploads for unwatched 16/64 MiB copies (#379) |
| `VICTORY_SMALL_SUBMIT_GAP=1` | 512 KiB write-watch merge gap for `ask_once` (#395) |
| `victory warm --waited` | CLI only: pre-make the pipelines a run waits for (#321) |

Two of these changes rebuild the shader cache once on the first start:

- #402 changes the shader-cache key on NVIDIA.
- #387 changes Cargo.lock, which is part of the translator's fingerprint.

The launcher's preparation does the rebuild, so expect it to take longer that time.

## Testing with the game

Build the package with `scripts\build-launcher.ps1 -Package`, then run `target\foxhound-windows-x64\Foxhound.exe`.
For every run, use the same save and route, keep a full log, and alternate the order of runs (A B B A).

1. **Baseline with everything opt-in off.** Let the first start finish preparing: the shader cache is rebuilt.
   Then play a few minutes, and check:
   - "pagefiles: commit can grow ..." appears once, and "host memory pressure" lines are rarer (#277);
   - "dropped N/frame: ..." and "the card's memory by what holds it" lines appear (#396);
   - weather particles show where they were missing (#402);
   - a controller's right trigger keeps accelerating (#325);
   - with frame generation on, no 14 fps lock (#398);
   - DLSS keeps running after a moment over the VRAM budget (#383).
2. **Small buffers on the card:** follow "Testing with the game" in docs/card-buffers.md. Compare
   `VICTORY_CARD_BUFFERS_MIN_KB` unset or `0` with the launcher's `64`, then try `VICTORY_CARD_BUFFERS_SMALL_MB=256`.
   Read the "small title buffers on the card" line.
3. **Preludes on the sending thread:** follow "Testing with the game" in docs/split-preparing-thread.md, with
   `VICTORY_PREP_SPLIT=1` against off. Read "the lists' preludes per frame" and the sender's lines. Watch textures,
   shadows and faces across scene cuts.
4. **Placed reads:** follow "Testing with the game" in docs/placed-reads.md, with `VICTORY_PLACED_READS=1`. Make at
   least 8 runs of the early cutscene, looking for skin noise, dark blocks on water and constant flicker.
5. **The other switches, one at a time, against step 1:**
   - `VICTORY_PRESENT_ASIDE=1` (with frame generation);
   - `VICTORY_JOURNAL_SHORT=1` with `VICTORY_PRIORITY_TIERS=2,1,0`;
   - `VICTORY_SPARE_MOST_MB=512`;
   - `VICTORY_SMALL_SUBMIT_GAP=1`;
   - `VICTORY_UNWATCHED_DIFF=1` (read "unwatched differential refresh per frame").

   With `VICTORY_BENCHMARK=1`, `scripts\report-benchmark.ps1 -Log <log> -FirstFrame <a> -LastFrame <b>` summarizes
   one stretch of frames.
6. If anything breaks, say which switches were on. A device loss names its lists in the log.
