# Upstream open PRs: triage record

What was decided about every open pull request of readmet3xt-lab/foxhound on 2026-12-01 (69 PRs, #257 to #408), and
what the branch `integration/perf-bundle` did with them. The triage itself only read the diffs; nothing was built or
run for it. The integration then built, linted and tested each PR it took (docs/integration-perf-bundle.md).

Target PC of the triage: RTX 4070 12 GB, Ryzen 7 5700X3D, 32 GB RAM, 1440p 60 Hz 16:9, launcher defaults.

## Summary

| Bucket | PRs |
|---|---|
| **Merged in this branch** (22) | #257, #277, #290, #300, #313, #321, #323, #325, #333, #372, #373, #374, #379, #380, #383, #384, #387, #395, #396, #398, #402, #408 |
| **Needs game testing before deciding** (26) | **#404**, **#337**, **#287**, **#358**, **#354** (the five worth testing first); then #276, #278, #279, #294, #296, #301, #304, #319, #320, #331, #334, #336, #339, #357, #368, #378, #381, #389, #390, #394, #399 |
| **Rejected for security** (2) | #406 (loads an unsigned, unhashed DLL from a user-writable folder before Streamline's signature check; launcher turns it on by default), #316 (downloads and loads a third-party binary DLL that spoofs the GPU identity) |
| **Skipped** (19) | #322 (on by default; the integration takes only opt-in switches, so it waits for `VICTORY_SWEEP_AHEAD` to default to off), #265, #266, #291, #292, #293, #303, #308, #309, #318, #327, #348, #355, #364, #365, #382, #386, #388, #397 |

The five highlighted for game testing:

- **#404** (card_steps recording on a background thread): -4.5 ms p50 on the submitting thread on a Zen 3 PC, but no switch. Best re-done behind one, or on the sender thread as `VICTORY_PREP_SPLIT` does.
- **#337** (preludes recorded in parallel across lists): it goes head-on with `perf/split-preparing-thread`. Fold its plan/record split into that branch rather than take it as is.
- **#287** (texture blind hashes deduplicated within a frame): -8.5 ms on the submitting thread in its author's run. It could leave a texture one frame stale, so check cutscenes and in-world video screens.
- **#358** (HUD and menu scaling in the Series X 1440p profile): this is exactly the launcher's default profile. It patches the title in memory (hash-checked). Play-test the menus, HUD and DLSS.
- **#354** (`placed_read_on_cpu` checks only the steps behind): it only matters with `VICTORY_PLACED_READS=1`. It relaxes a guard added against skin noise, so re-run the skin and water scenes (docs/placed-reads.md).

#409 was opened after this triage and is not covered.

**Status on main since the triage** (2026-12-02; docs/pr-candidates.md has a section per port). Upstream closed
#301, #336 and #368 on 2026-12-02 and released them in 0.8.3, on by default there. Main takes them behind
switches that are off by default:

- #301: ported, `VICTORY_EXEC_LANE_GUARD=1` (preset `exec-lane-guard`). In the shader cache key.
- #336: ported, `VICTORY_NEUTRAL_PENDING=1` (preset `neutral-pending`; upstream's same-named switch is on unless `=0`).
- #368: ported, `VICTORY_AMBIENT_MISS_DEPTH=frame` (preset `miss-depth-frame`). Upstream's state transition was already
  on main as `VICTORY_AMBIENT_DEPTH_STATE=1` and is applied to the Miss pass with the switch. No overlap with
  `VICTORY_CUBE_ARRAYS` (probe cube arrays in translation, a different path).

The per-PR sections below are the three triage slices as written, apart from their headings. Verdicts there are
the triage's own ("TAKE", "MAYBE", ...), from before the integration. Where they differ from the table above, the table
holds: #322 was "TAKE-BEHIND-SWITCH" provided its switch defaulted to off. As submitted it is on by default, so it was
skipped.

## foxhound open PR triage, slice 1 of 3 (PRs #257 to #318, 23 PRs)

Base: local checkout = upstream main `94c3c5f`. Target PC: RTX 4070 12 GB, Ryzen 7 5700X3D (Zen 3, AVX2, 8C/16T), 32 GB, 1440p 16:9 60 Hz.
Method: `gh pr view` + `gh pr diff` only; nothing built or run. "Maintainer batch" means readmet3xt-lab commented that the PR is on the batch being tested for the next (or the one after) release.

### Summary

| PR | Title (short) | Author | +/- | Category | Default change? | Verdict | One-line reason |
|---|---|---|---|---|---|---|---|
| 257 | X-only mesh indirect-dispatch correction | UncommonDLL | +46/-28 | correctness-fix | yes | TAKE | Small, logical fix (console mesh dispatch is X only, Y/Z=0 gave an empty draw); on maintainer batch |
| 265 | Simplified Chinese localization + precompile controls | H-Bole | +2121/-627 | launcher-UI | text only | SKIP | No benefit for you; touches 24 files incl. build.rs and Launcher.cs; will arrive upstream after the release |
| 266 | "Hardware performance profiles" mega-PR | Cleovage | +2470/-192 | perf | yes (several) | SKIP | Never compiled by author; does not build with `--locked`, E0308 on Windows; hot rings drop to 3-4 fps; rejected by maintainer |
| 276 | VRAM eviction/promotion/hole packing aligned with ROOM_REAL | leixner | +189/-21 | perf/correctness | yes | MAYBE | Relevant to a 12 GB card at 11.7 GB; mixed A/B on 5070 Ti; on maintainer batch |
| 277 | Count pagefile growth as commit left | LuvAbyss | +232/-4 | correctness-fix | yes (`VICTORY_COMMIT_GROWTH=0` reverts) | TAKE | Stops false "host memory pressure" with a system-managed pagefile (you commit ~27 GB on 32 GB); read-only registry |
| 278 | Link mesh+pixel shaders to prune outputs under 32 KiB | Texbirds | +1181/-37 | correctness-fix (translator) | yes (only for >32 KiB mesh) | MAYBE | Makes refused mesh pipelines usable; reviewer found draw-loss cases (fixed); no census or game check |
| 279 | Partial-channel typed and _d16_hi buffer stores | Texbirds | +570/-13 | correctness-fix (translator) | yes | MAYBE | New lowering for shaders that failed; SNORM untouched-channel issue only documented, not fixed |
| 287 | Dedup blind texture hashes within a frame | leixner | +71/-15 | perf | yes | MAYBE | Claims -8.5 ms on the submitting thread (RTX 3070); could leave a texture one frame stale; conflicts with #296 |
| 290 | Opt-in benchmark reporting (`VICTORY_BENCHMARK`) + 8 GiB notes | Z2VvZ2Vv | +243/-18 | tooling | no | TAKE-BEHIND-SWITCH | Logging only, off by default; handy for your own A/B runs |
| 291 | Overlap guard_ahead with card_steps; one copy-span scan | leixner | +101/-45 | perf | only with `VICTORY_ASK_FIRST=1` | SKIP | Superseded: maintainer ported parts 2+3 over #109; heavy host.rs conflict with your submission-split branch |
| 292 | Notify mod DLLs once the title is mapped | Korothi | +131/-9 | feature | no (logs "Mods:" line) | SKIP | Only useful if you run hooking mods; harmless; maintainer will merge after release |
| 293 | `--streamline-dir` in the launcher | Yoshi-233 | +28/-3 | launcher-UI | no | SKIP | Duplicates `--streamline` already in the frozen upstream release |
| 294 | Runtime heap view addresses + lane masks across branches | nativ69 | +656/-55 | correctness-fix (translator) | yes (+16 MiB shared mem per view heap) | MAYBE | +5 shaders translate (mostly ray-tracing paths, which are off); low value for you; on maintainer batch |
| 296 | Single-query write-watch check in texture refresh | leixner | +139/-18 | perf | yes | MAYBE | Claims texture watch 3.7 to 0.8 ms; duplicates `watch::writes_into` logic (drift risk in write detection); conflicts with #287 |
| 300 | `--prepare` returns tool errors as exit codes | Yoshi-233 | +21/-8 | launcher-UI | `--prepare` only | TAKE | Tiny, correct, interactive Play unchanged |
| 301 | Keep empty-EXEC loop guard when exit depends on inactive lane | Yoshi-233 | +131/-78 | correctness-fix (translator) | yes (Wave32 = NVIDIA path) | MAYBE | Prevents watchdog hangs; changes 6 compute shaders' output; maintainer checked translation, not game |
| 303 | Series X 32:9 output presets | invismann | +394/-62 | feature | no (opt-in resolution) | SKIP | 3840x1080 / 5120x1440 only; you are on 16:9 1440p |
| 304 | BCPack CPU decompression 1.5-2x | Texbirds | +1323/-223 | perf | yes (no fallback switch) | MAYBE | Real-stream BC7 mismatch found by maintainer, fix pushed, retest pending |
| 308 | Wide directional shadow tiles for wide scenes | invismann | +675/-64 | visual-fix | no (scene >4096 px only) | SKIP | Stacked on #303; only for 5120-wide native scenes |
| 309 | Opt-in ultrawide HUD and map placement | invismann | +3425/-138 | feature | partly (present path) | SKIP | Stacked on #308/#303; patches title code; touches host.rs/queue.rs present path; irrelevant at 16:9 |
| 313 | Include candidate selection in texture-sweep timing | bannnned | +6/-4 | tooling | log only | TAKE | Trivial log accuracy fix; textual conflict with #276 |
| 316 | MFG Unlocker: DLSS FG on RTX 20/30 | SOGA05 | +5184/-16 | feature | no (off) | SKIP (SECURITY) | Downloads and loads a third-party binary DLL that spoofs the GPU name; RTX 4070 already has DLSS FG |
| 318 | `VICTORY_TEXTURE_MAX` mip cap for 8 GB cards | neversuptou | +93/-5 | perf (low-VRAM) | mostly no; one unswitched change | SKIP | For 8 GB cards; author's own A/B: the cap never engaged; adds an unexplained unswitched `texture.is_none()` condition |

#### Security flags
- **#316 (high):** new `scripts/get-mfg-unlocker.ps1` plus `victory mfg install` download `MFGUnlocker-v1.7.2.zip` from github.com/dashdogy via curl/Invoke-WebRequest, run through `powershell.exe -ExecutionPolicy Bypass`. The DLL is then `LoadLibraryW`'d into the game process before Streamline. The zip and DLL SHA-256 are pinned and it is off by default (`VICTORY_MFG_UNLOCKER=1`). The mod itself spoofs the DXGI adapter name/identity (the PR records the real PCI ID first and turns the mod's name override off), and the PR adds a ~600-line pci.ids table. It reads HKLM `HwSchMode` (read-only). Even off, it adds network-download and in-process third-party-binary paths. No use on an RTX 4070.
- **#265 (low):** modifies `apps/victory/build.rs`. It now reads `locales/*.json` at build time and generates Rust tables, with new build-deps `serde_json 1.0.154`, `itoa` and `zmij` (dtolnay's float formatter, a legitimate serde_json dependency), all from crates.io with checksums. No network access or exec in build.rs. `get-d3d12.ps1` keeps its Microsoft Authenticode check; its messages may now come from the `VICTORY_D3D12_MESSAGES` env var (JSON, used only as format strings). `Play-VIctory.cmd` now runs `powershell.exe -File scripts\locale.ps1` for every message.
- **#309 (medium, by design):** new `victory-loader/src/callhook.rs` patches title code (`VirtualProtect` to `PAGE_EXECUTE_READWRITE`, writes jumps to thunks). This is in-process, in the same spirit as the existing image patches, and only applies with the ultrawide layout.
- **#277:** read-only `RegGetValueW` on HKLM `...\Memory Management\PagingFiles`, `K32EnumPageFilesW`, `GetDiskFreeSpaceExW`. No writes.
- **#292:** calls an exported function in mod DLLs the layer already loads from `%LOCALAPPDATA%\victory\mods` (no new loading).
- None of the 23 PRs touches CI, `.cargo/config`, or adds binary files. No obfuscated or encoded data was found: the hashes in #257 and #316 are plain SHA-256 values.

#### Overlaps with your local in-flight branches
- **Submission thread split / preludes on the sending thread (`host.rs`, `queue/behind.rs`):**
  - #291 heavy: rewrites the ask_first/ask_once block in `Host::submit` and `Batch::copy_spans`.
  - #266: LPT sort in `Batch` refresh paths, plus `host/send.rs` and `host/two_queues.rs`.
  - #309: `present_placed` in host.rs (+88) and queue.rs (+102).
  - #290: small additions in `sweep()`, `frame_times_line` and `Meter`.
  - #313: one log string in `Meter`.
  - None of these touches `queue/behind.rs`.
- **`VICTORY_PLACED_READS` guards:** #266 replaces `card_steps.rs::placed_reads()` with `perf::tuning().placed_reads` and lets its profiles and the launcher turn it on. It would collide with, and could bypass, your guard work.
- **`VICTORY_CARD_BUFFERS_MIN_KB`:** no PR in this slice changes it. #265 only has the `Play-VIctory.cmd` line that sets it as diff context.

#### PR-to-PR conflicts and duplicates
- `texture.rs::Staging::refresh_timed`: #287 and #296, same lines and same author. One must be rebased on the other.
- `resource.rs::let_go_idle`: #276 and #313, both edit the `began` and loop-start lines. #318 is in the same file (`hosted`, `want_level`); #266 touches resource.rs too.
- `watch.rs`: #291, #296 and #266. #291 and #109 (maintainer batch) are alternative designs of the same code.
- `pool.rs` fullest-block packing: #276 and #266 duplicate it (the maintainer noted this).
- `bcpack.rs`: #304 and #266 each add a second BCPack decoder (duplicates).
- `residency.rs`: #277, #290 and #266. #290's memory notes cover the same ground as #276 and #277.
- `emit/lower.rs` and `emit/mod.rs`: #278, #279 and #294, plus #308, #309 and #266 in mod.rs.
- `launcher/Launcher.cs`: #265 (large rewrite) against #266, #277, #293, #300, #303, #308, #309 and #316.
- `apps/victory/src/main.rs` and `run.rs`: #265, #266, #292, #303, #308, #309 and #316.
- #293 duplicates upstream's own `--streamline` argument in the frozen release.

#### Stacked PRs
- #308 depends on #303. #309 depends on #308 and #303 (each carries its parents' commits).
- #291 is to be re-based by its author on the maintainer's #109 batch.
- #265 follows up #119. #278 supersedes #239, #279 supersedes #238, #294 resubmits #139, and #301 replaces part of #70.

---

### Per-PR detail

#### #257: GPU: port X-only mesh indirect-dispatch correction
- **Author / size / files:** UncommonDLL, +46/-28. Files: `crates/victory-gpu/src/indirect.rs`, `indirect/batch.rs`.
- **Category:** correctness-fix.
- **Claim:** the console's mesh indirect records carry only X. When the title's Y/Z words are 0, the old clamp `min(y,1)`, `min(z,1)` produced (X,0,0), an empty draw. The fix writes (X,1,1) and charges X*128. Unfilled slots (X > 65535) stay empty and uncharged. Ported from VIctory-NVIDIA #996.
- **Evidence:** synthetic WARP fixtures only, repeated by Aniseto on an RTX 5070 Ti. No game run and no visual symptom claimed.
- **Relevance:** possibly missing mesh-shaded geometry, on any GPU.
- **Default change:** yes, in both the single and batched clamp shaders.
- **Risk/quality:** low. The HLSL change is clear and matches both paths. Two nits in the tests: the WARP tests now `expect()` (panic) instead of silently skipping when WARP is absent, and an `eprintln!("FH-01 ...")` debug print was left in.
- **Security:** none.
- **Conflicts:** none in this slice.
- **Verdict:** **TAKE**. It is also on the maintainer's release batch, so watch for its result.

#### #265: Add Simplified Chinese localization and precompile controls
- **Author / size / files:** H-Bole, +2121/-627, 24 files. Cargo.lock, `apps/victory/build.rs`, `i18n.rs`, main/run/replay/translate/inspect/census/agility.rs, Launcher.cs plus a new Locale.cs, `locales/en.json` and `zh-CN.json`, and the scripts build-launcher, fullscreen, get-d3d12, play-foxhound, play and the new locale.ps1, plus Play-VIctory.cmd.
- **Category:** launcher-UI / i18n. It also exposes precompile worker count and pipeline scope in the launcher.
- **Evidence:** the author built and ran the tests and clippy. No game numbers (none needed).
- **Relevance:** none for an English user. The precompile-workers control is a minor convenience.
- **Default change:** user-facing text moves to catalogs. The English progress lines that tools parse are kept.
- **Risk/quality:** moderate churn. The launcher now compiles every `launcher/*.cs` and embeds the JSON. `Play-VIctory.cmd` now shells out to PowerShell for every message.
- **Security:** see flags. build.rs gains serde_json, with no network or exec.
- **Conflicts:** the largest conflict surface in the slice (Launcher.cs, main.rs, run.rs, play-foxhound.ps1). The maintainer will merge it after the current release.
- **Verdict:** **SKIP**. Pick it up later from upstream if you want it.

#### #266: feat: introduce hardware performance profiles
- **Author / size / files:** Cleovage, +2470/-192, 25 files. New `victory-core/perf.rs` and `victory-gpu/perf.rs`, plus bcpack.rs, pool.rs, watch.rs, shadow.rs, host.rs, host/send.rs, host/two_queues.rs, host/card_steps.rs, residency.rs, resource.rs, dstorage.rs, shader `opt.rs` and `emit/mod.rs`, the launcher and the play script.
- **Category:** perf (many unrelated things).
- **Evidence:** none. The author states it was never compiled on Windows or run.
- **Third-party findings:**
  - hexgeon1 (RTX 3090, Ryzen 5700X): `VICTORY_HOT_RING_PROMOTE` multiplies uploads about 15x, so gameplay drops to 3-4 fps. With it off, the other switches give no gain and make the submitting thread 10-30 ms slower.
  - The PR has a compile error (E0308 in resource.rs) and a stale Cargo.lock, so `--locked` fails.
  - One test overflows the stack.
  - `merge_ahead` coalescing marks never-asked pages as asked. bannnned reproduced this write-watch regression at default settings.
  - Copilot found 9 unwired switches.
- **Default change:** yes:
  - pool packing on;
  - wide-spin 50 µs by default on 6 or more threads;
  - lock-free completion barrier in `shadow::wide`;
  - LPT ordering of refreshes;
  - FastHasher in the shader optimizer.
- **Risk:** high.
- **Security:** none malicious. It does reroute `VICTORY_PLACED_READS` through profiles.
- **Conflicts:** host.rs and send.rs (your submission split), card_steps.rs `placed_reads()` (your PLACED_READS guards), #276 (pool), #304 (bcpack), #277 and #290 (residency), #291 and #296 (watch).
- **Verdict:** **SKIP**. The maintainer rejected it and asked for one change per PR.

#### #276: GPU: align VRAM eviction, PC promotion, and hole packing with VICTORY_ROOM_REAL
- **Author / size / files:** leixner, +189/-21. Files: `pool.rs`, `resource.rs`.
- **Category:** perf / memory correctness.
- **Claim:** with fragmented free space inside texture blocks, `let_go_idle` used only "credited" usage, so it stopped evicting while real VRAM was over budget. Meanwhile `back_to_card` kept promoting PC textures that spilled straight back. Hole filling also poisoned the 500 ms growth backoff. The fix takes the stricter of credited and real pressure, bounds promotion by real headroom, packs holes fullest-first and never grows when `!grow`.
- **Evidence:**
  - Author on an RTX 3070 8 GB (5700X): a 9-minute run with no OOM, hole hit rate 59 to 79 %.
  - bannnned on an RTX 5070 Ti 16 GB (5700X3D): 16.0 to 16.2 fps at the default budget, and 14.9 to 14.3 fps with a 14 GB cap. Mixed.
  - The follow-up `1ada65c` addresses review points (local-only sweep, promotion allowance) but has no game rerun.
- **Relevance:** real. README shows 11.7 GB used on a 12 GB card, so ROOM_REAL triggers there.
- **Default change:** yes, whenever `VICTORY_ROOM_REAL` is on (the default).
- **Risk/quality:** medium. The code is clean, with 3 unit tests in house style.
- **Security:** none.
- **Conflicts:** #313 (same `let_go_idle` lines), #266 (pool), #318 (resource.rs).
- **Verdict:** **MAYBE**. Wait for the maintainer batch result, or A/B it in your own scene with `VICTORY_ROOM_REAL=0`.

#### #277: Residency: count what the pagefiles can still grow by as commit left
- **Author / size / files:** LuvAbyss, +232/-4. Files: `residency.rs`, the victory-gpu Cargo.toml (adds the windows-sys `Win32_Storage_FileSystem` feature), Launcher.cs (adds the switch to the no-shader-change list).
- **Category:** correctness-fix (memory-pressure heuristic).
- **Claim:** with a system-managed pagefile, the layer declared host memory pressure because it saw only the commit limit of the moment. That cut texture prefetch, spare blocks and scratch while 7-17 GB of RAM sat free. All 58 logs on an RTX 3080 10 GB with 32 GB RAM were affected.
- **Evidence:** a 7-minute game run with no errors. No frame-rate claim: the author's pagefile has since been enlarged.
- **Relevance:** likely. You have 32 GB and the title commits about 27 GB. If your pagefile is system-managed you may hit the same false pressure ("objects that load only when near").
- **Default change:** yes. `VICTORY_COMMIT_GROWTH=0` restores the old behaviour.
- **Risk:** low to medium. It keeps a 512 MiB floor and leaves pressure only above 768 MiB. bannnned suggested keeping texture admission on the current commit.
- **Quality:** good, with 4 unit tests.
- **Security:** read-only registry and volume queries.
- **Conflicts:** #290 and #266 (residency.rs), launcher list (#265 and others).
- **Verdict:** **TAKE**. It is cheap to verify: look for the "pagefiles: commit can grow" log line, and check whether "host memory pressure" lines still appear.

#### #278: shader/gpu: link mesh+pixel shaders to prune outputs under DXIL 32 KiB limit
- **Author / size / files:** Texbirds, +1181/-37. Files: `pipeline.rs`, `pipeline/host.rs`, `emit/container.rs`, `emit/lower.rs`, `emit/mod.rs` (+860, mostly tests).
- **Category:** correctness-fix (translator / pipelines). Port of Marvisak #2398.
- **Claim:** a mesh shader whose outputs exceed 32 KiB even after tightening is re-translated together with its pixel shader, pruning outputs the pixel shader never reads. Otherwise the pipeline is refused cleanly.
- **Evidence:** WARP and RTX 3080 Ti readback tests. bannnned reproduced a lost draw on hardware (mixed-column packing), which `b7f6eef` fixed. No translator census or replay, and no game check.
- **Relevance:** NVIDIA as well. Any mesh pipeline over the limit currently loses its draw.
- **Default change:** yes, but only for pipelines that currently fail.
- **Risk:** medium. The new pipeline cache keying is by (mesh, pixel) hash.
- **Security:** none.
- **Conflicts:** #279 and #294 (lower.rs), #266, #308 and #309 (emit/mod.rs).
- **Verdict:** **MAYBE**. Wait for the maintainer batch result.

#### #279: shader: lower partial-channel typed and _d16_hi buffer stores
- **Author / size / files:** Texbirds, +570/-13. Files: `emit/lower.rs`, plus new `lower/buffer_store.rs` and `buffer_store_tests.rs`.
- **Category:** correctness-fix (translator). Port of Marvisak #3377.
- **Evidence:** 5 tests on an RTX 3080 Ti and WARP. No census, no game.
- **Review:** bannnned found that an untouched channel changes (SNORM -128 to -127 through a float round trip). The PR documents this limitation but does not fix it. He also found that a full-width zero-offset store stopped translating, which is fixed.
- **Default change:** yes, for shaders that use these ops (previously refused).
- **Risk:** medium. It is a read-modify-write on typed UAVs, so it can race with other lanes writing other channels.
- **Verdict:** **MAYBE**. It is on the maintainer batch.

#### #287: GPU: deduplicate unchanged guarded texture blind hashes within a frame
- **Author / size / files:** leixner, +71/-15. File: `texture.rs`.
- **Category:** perf (submitting thread).
- **Claim:** a texture referenced in many submissions of a frame is blind-hashed (`K32QueryWorkingSetEx` plus a full digest) at most once per frame when unchanged.
- **Evidence:** RTX 3070 8 GB with a 5700X, Series X 1440p, DLSS Performance plus FSR3 FG.
  - Texture refreshes: 20.7 to 10.6 ms median.
  - Submitting thread: 56.9 to 48.4 ms.
  - Frame: 63.5 to 57.1 ms.
- **Relevance:** high. Your limit is that same single CPU thread.
- **Default change:** yes.
- **Risk:** medium. Hot textures used to be hashed on every submission. Now a write the guard misses, made between two submissions of the same frame, is not seen until the next frame or hash turn: possible one-frame stale content (ring buffers, videos on screens). The same-frame skip is undone only when a hash actually finds a change.
- **Quality:** fine, with one unit test.
- **Conflicts:** #296 (same function).
- **Verdict:** **MAYBE**. It is a strong perf candidate: test in cutscenes and on in-world video screens.

#### #290: Opt-in benchmark reporting and 8 GiB investigation
- **Author / size / files:** Z2VvZ2Vv, +243/-18. Files: README, TODO.md (+70), host.rs, `pipeline/make.rs`, residency.rs, plus a new `scripts/report-benchmark.ps1`.
- **Category:** tooling.
- **Content:** with `VICTORY_BENCHMARK=1` and the `victory_gpu::benchmark=info` filter it logs:
  - per-frame intervals;
  - submission samples;
  - video-memory samples;
  - the first missed use of each pipeline and its reason.

  The PS1 script aggregates median, p95, p99, frames over 50 and 100 ms, and peak VRAM and commit.
- **Default change:** none. `private_bytes()` loses its `diagnostics` cfg, but it is only called when asked.
- **Risk:** low. The maintainer's lint complaint (`File::try_lock` in prepare.rs) refers to an earlier revision; prepare.rs is not in the current diff.
- **Security:** the script only reads the log.
- **Conflicts:** small host.rs hunks (your submission branch). It is based on `94c3c5f`.
- **Verdict:** **TAKE-BEHIND-SWITCH**. It is useful for measuring every other MAYBE on your PC.

#### #291: perf(watch): overlap guard_ahead with card_steps and deduplicate copy-span scans
- **Author / size / files:** leixner, +101/-45. Files: host.rs, watch.rs.
- **Category:** perf. It applies only with `VICTORY_ASK_FIRST=1` (off by default).
- **Evidence:** RTX 3070 with a 5700X: write watch 7.8 to 6.5 ms, GPU idle p90 26.3 to 18.2 ms.
- **Status:** the maintainer has already ported parts 2 and 3 (one walk of the copy spans, and held ranges checked before `published()`) over #109, with three safety differences. Part 1 is to come later behind a switch.
- **Conflicts:** heavy, on the host.rs submission block that your submission-split branch rewrites, and on watch.rs (#296, #266).
- **Verdict:** **SKIP**. Superseded upstream; take the maintainer's version when it lands.

#### #292: Notify mod DLLs once the title is mapped
- **Author / size / files:** Korothi, +131/-9. Files: README, main.rs, run.rs, `victory-loader/crash.rs`, `victory-loader/lib.rs`.
- **Category:** feature (modding API).
- **Content:** calls an exported `victory_on_title_mapped(&TitleInfo)` in mods that are already loaded. It prints a "Mods: ..." line at log start and a "mods loaded:" line in crash reports, and is marked experimental.
- **Default change:** none without mods, apart from the new log lines.
- **Risk:** low. It uses `transmute` of `GetProcAddress` results, which is unavoidable for this.
- **Verdict:** **SKIP** unless you use hooking mods. It is harmless, and the maintainer plans to accept it after the release.

#### #293: Accept --streamline-dir in the Windows launcher
- **Author / size / files:** Yoshi-233, +28/-3. Files: Launcher.cs, README, launcher README.
- **Verdict:** **SKIP**. The upstream frozen release already has `--streamline <folder>`, and the maintainer asked for a rebase keeping that name.

#### #294: Support runtime heap view addresses and preserve lane masks across branches
- **Author / size / files:** nativ69, +656/-55. Files: `descriptor.rs`, `descriptor/host.rs`, `emit/lower.rs`, `emit/mod.rs`, `emit/shader.rs`, tests, `docs/fork-ray-tracing.md`.
- **Category:** correctness-fix (translator). Adapted from edsuuu/VI-BR-PORT.
- **Evidence:** a census on an RTX 4070 (your card): translation failures 220 to 215, sampled pipelines 68 to 73, 3 shaders with changed DXIL. No visual check; no scene found that uses them.
- **Default change:** yes. It adds 16 MiB of shared memory per view heap, a one-time shader-cache retranslation, and a per-slot 64-bit address write in descriptor bookkeeping (descriptor bookkeeping runs on the submission path).
- **Relevance:** low. The newly translated shaders are mostly the ray-tracing paths, which are off.
- **Verdict:** **MAYBE** (low priority). It is on the maintainer batch.

#### #296: perf(texture): single-query zero-alloc write-watch/guard check in refresh_timed
- **Author / size / files:** leixner, +139/-18. Files: texture.rs, watch.rs.
- **Category:** perf.
- **Claim:** two `watch::writes` calls (one a doomed `GetWriteWatch` on view memory) plus a Vec allocation are replaced by `watch::writes_since`.
- **Evidence:** RTX 3070 with a 5700X: texture watch 3.7 to 0.8 ms, submitting thread 59.4 to 53.4 ms.
- **Default change:** yes.
- **Risk:** medium. `writes_since` is a near-copy of `writes_into` (materialize, ahead, published, hold, kernel, guard, publish), so future fixes to one may miss the other. Semantics looked equivalent to me, except that it now checks `published()` before trying the kernel write watch. This code decides whether a write is seen.
- **Conflicts:** #287 (same function), #291 and #266 (watch.rs).
- **Verdict:** **MAYBE**. It is on the maintainer's batch for the release after next.

#### #300: Return preparation errors to callers of Foxhound.exe --prepare
- **Author / size / files:** Yoshi-233, +21/-8. File: Launcher.cs.
- **Change:** `--prepare` mode now exits with the failing tool's code, and cancel or exception gives 1. Interactive mode is unchanged. Tool exit codes are written to the log.
- **Evidence:** a stand-in child-process matrix.
- **Risk:** very low.
- **Conflicts:** Launcher.cs (#265 rewrites the same strings).
- **Verdict:** **TAKE**.

#### #301: Keep the empty-EXEC guard on loops that depend on an inactive lane
- **Author / size / files:** Yoshi-233, +131/-78. File: `victory-shader/src/ir.rs`.
- **Category:** correctness-fix (translator, Wave32 = the NVIDIA path).
- **Claim:** removing the empty-EXEC skip can send a loop whose exit reads an inactive lane to the watchdog (a GPU hang). This is a narrower replacement for #70, which broke 5 shaders.
- **Evidence:** the 5 shaders give byte-identical output. 6 other compute shaders' output changes; all pass validation and pipeline creation on an RTX 4070 Ti SUPER. Two new tests. The maintainer reproduced the translate results.
- **Risk:** low to medium. Changed shaders are not checked in game.
- **Verdict:** **MAYBE**. It is relevant to NVIDIA, so take it with the maintainer batch.

#### #303: Add Series X 32:9 output presets
- **Author / size / files:** invismann, +394/-62. Files: `native_1440p.rs`, run.rs, a new `superwide_memory.rs` (enlarges the title's render-target heap and scene pool), the launcher, the play script, and the apps/victory Cargo.toml (windows-sys).
- **Evidence:** RTX 4090 at 5120x1440 and 3840x1080. Patched images at 2560x1440 and 3440x1440 are byte-identical to main.
- **Verdict:** **SKIP**. Not your monitor. It is the base of #308 and #309.

#### #304: victory-formats: accelerate BCPack CPU decompression (1.5x-2.0x)
- **Author / size / files:** Texbirds, +1323/-223. File: `bcpack.rs`.
- **Category:** perf (streaming CPU).
- **Evidence:** a synthetic benchmark: 1.66x, 1.50x and 1.97x on a 5900X, about 1.75x, 1.6x and 2.0x on a 12400F.
- **Correctness:** the maintainer ran 4,582 real streams and found 78 of 389 BC7 streams differed: 3.3 % of blocks, modes 4-7, alpha endpoints. The cause was a stale alpha history ring, fixed in `2c00b6b` with a regression test; the real-stream retest is pending.
- **Default change:** yes. It replaces the decoder with no switch back. It uses runtime AVX2 detection with a scalar fallback (your 5700X3D has AVX2).
- **Risk:** medium until the bit-exact real-stream check passes.
- **Conflicts:** #266 duplicates it (a second decoder).
- **Verdict:** **MAYBE**. Take it only after the maintainer's real-stream digest comparison shows 0 differing streams.

#### #308: Use wide directional shadow tiles for wide scenes
- **Author / size / files:** invismann, +675/-64. Includes #303's commits, plus `shader_cache.rs`, `emit/mod.rs` and a new `emit/wide_shadow_tiles.rs`.
- **Verdict:** **SKIP**. Stacked on #303, and only native scenes over 4096 px wide use it.

#### #309: Add opt-in ultrawide HUD and map placement
- **Author / size / files:** invismann, +3425/-138, 27 files. Includes #303 and #308, plus:
  - compose.rs (+823), draw.rs (+446), world_marker.rs (+521);
  - host.rs (+88), queue.rs (+102);
  - victory-hle ultrawide.rs;
  - `victory-loader/callhook.rs` (title code hooks).
- **Default change:** switches `VICTORY_ULTRAWIDE_HUD` and `VICTORY_HUD_POSITION` are off. However, `queue.rs` now reads the title's plane source and destination rects for every present, and host.rs `present` goes through `present_placed`, so the default present path changes structurally.
- **Security:** code patching via `VirtualProtect` RWX (gated).
- **Verdict:** **SKIP**. Irrelevant at 16:9, large, and it conflicts with your host.rs and queue work.

#### #313: Include texture candidate selection in sweep timing
- **Author / size / files:** bannnned, +6/-4. Files: resource.rs, host.rs (log text only).
- **Evidence:** an instrumented build on an RTX 5070 Ti with a 5700X3D. Bounded sweeps really take 11.4 ms, against the 5.9 ms reported before.
- **Default change:** log only.
- **Verdict:** **TAKE**. It textually conflicts with #276; apply after it.

#### #316: MFG Unlocker: optional DLSS Frame Generation on RTX 20 and 30 (experimental)
- **Author / size / files:** SOGA05, +5184/-16. Files:
  - new `apps/victory/src/mfg.rs` (2,987 lines) and `crates/victory-gpu/src/adapter_id.rs` (605, with an embedded pci.ids subset);
  - streamline.rs, main.rs;
  - Launcher.cs (+447) and LauncherTests.cs;
  - `scripts/get-mfg-unlocker.ps1` and `scripts/test-launcher.ps1`;
  - docs.
- **Category:** feature.
- **Security:** see flags. It downloads and in-process loads an external, non-repo binary DLL that spoofs the DXGI GPU identity. The hash is pinned and it is off by default.
- **Relevance:** none. RTX 40 cards have native DLSS FG, and the gate refuses non-RTX 20/30 cards anyway.
- **Review:** no human review. Copilot could not review (no quota).
- **Verdict:** **SKIP**.

#### #318: gpu: add VICTORY_TEXTURE_MAX and VRAM-budget mip cap for 8 GB cards
- **Author / size / files:** neversuptou, +93/-5. File: resource.rs.
- **Status:** after review, the cap applies only when `VICTORY_TEXTURE_MAX` is set; the earlier always-on 1024 px default was removed.
- **Unswitched change:** in `hosted()`, the base-level block gains a new `texture.is_none()` condition, so tiled levels-on-demand textures no longer get a base level. It may be a hidden fix, but the PR does not explain it.
- **Evidence:** the author's own A/B on an RTX 5060 8 GB says the cap never engaged.
- **Conflicts:** the maintainer's in-progress resource.rs level work, #276, #313.
- **Verdict:** **SKIP**. Not needed on 12 GB, and it has an unexplained default-path tweak.

## foxhound open PRs: triage slice 2 (middle third, 23 PRs: #319 to #373)

Upstream: readmet3xt-lab/foxhound. The local main is the same as upstream main (94c3c5f). Done 2026-12-01 by reading the diffs only. No PR code was built or run.
Target PC: RTX 4070 12 GB (NVIDIA), Ryzen 7 5700X3D, 32 GB RAM (so `residency::limited_host_ram()` is **true**), 1440p 60 Hz 16:9, launcher defaults (Series X, `VICTORY_NATIVE_1440P=1`, `VICTORY_RELAY=2`, so late stage 3, `VICTORY_CARD_BUFFERS_MIN_KB=64`, `VICTORY_AMBIENT_SPECULAR=1`).

### Summary

| PR | Title (short) | Author | +/- | Category | Default change? | Verdict | One-line reason |
|---|---|---|---|---|---|---|---|
| #319 | Longest simulation step 250 ms | Kajcsi | +115/-0 | correctness-fix | **yes** (on, 250 ms) | MAYBE | Byte-checked exe patch; it only matters below 15 fps. It changes the physics step size, so default it to off |
| #320 | Pipeline waits end when the driver compile begins | Kajcsi | +253/-5 | perf (stutter) | **yes** | MAYBE | Fewer hard stalls, more dropped draws on first sight. Tested on a 4090 only, with no numbers. Pairs with #321 |
| #321 | `victory warm --waited` | Kajcsi | +52/-3 | tooling | no (CLI flag) | TAKE | Opt-in pre-warm of compute and screen-pass pipelines. Harmless and useful even without #320 |
| #322 | Sweep behind the flights, log slow sweeps | Kajcsi | +139/-7 | perf (stutter) | **yes** (launcher's relay is affected) | TAKE-BEHIND-SWITCH | Removes a forced settle every 1.5 s. Promising, but the switch should default to off until tested |
| #323 | Texture sweep look cut at 3 ms | Kajcsi | +51/-0 | perf | yes (small) | TAKE | Small, bounded and tested. `0` restores the old behaviour. No limit under pressure |
| #325 | Keyboard not a GameInput device unless asked | Kajcsi | +54/-10 | correctness-fix (input) | yes | TAKE | Fixes the controller losing the trigger to keyboard mode. Keys still drive the stand-in pad. Tested |
| #327 | Reduce held VRAM on small cards | Pr-Leonida | +22/-14 | perf/memory | **yes, affects 12 GB** | SKIP (or MAYBE behind a switch) | Retunes 3 thresholds with no switch and no measurement on 12 GB. Third-party data suggests it can hurt |
| #331 | Small device-local buffers placed together | Bushyon | +304/-6 | perf/memory | **yes** (`VICTORY_CARD_POOL=0` turns it off) | MAYBE (default off on NVIDIA) | Measured on AMD only (256 KiB per committed resource). Gain on NVIDIA unknown. Slot reuse relies on refcounts. Overlaps local CARD_BUFFERS work |
| #333 | by_address counts live card bytes | Bushyon | +65/-6 | correctness-fix | only with ray tracing on | TAKE | Clear accounting bug, with a test. Inactive while `VICTORY_BVH_BUILDER` is off |
| #334 | Native geometry shader support | nativ69 | +1213/-67 | feature (translator) | **yes** | MAYBE (low priority) | 195 GS programs now get pipelines, with no visible effect shown. Invalidates shader and pipeline caches. Large |
| #336 | Neutral views for pending compressed textures | Z2VvZ2Vv | +80/-17 | visual-fix | yes | MAYBE | Against green flashes reported on Linux/RADV. Synthetic test only. Low risk |
| #337 | Record preludes in parallel across lists | leixner | +125/-67 | perf | **yes** | MAYBE (conflicts with local branch) | Measured -1.4 ms per frame on a 5700X + 3070. Refactors the same `HostList::prelude` as the local split-thread branch. Breaks a doc comment |
| #339 | Sweep idle PC-memory textures under RAM policy | leixner | +94/-0 | perf/memory | **yes** | MAYBE | Aimed at 8 GB cards, but the user's card sits near its budget too. Can cause re-upload hitches. Measured on a 3070 |
| #348 | GPU MapReduce descriptor-heap sweep | truillo12 | +703/-35 | perf (experimental) | no (`VICTORY_GPU_HEAP_MAP=1`) | SKIP | The GPU shadow can drift from the CPU's last-seen copy (missed changes). Blocking INFINITE wait. No measurements |
| #354 | `placed_read_on_cpu` checks only the steps behind | leixner | +8/-2 | correctness/perf | only with `VICTORY_PLACED_READS=1` | MAYBE (game test) | Directly touches the local PLACED_READS guard work. Plausible, but it relaxes the guard added against skin noise, with no visual check |
| #355 | Size query through its own heap handle (RDNA 4) | alexdeliu | +40/-1 | correctness-fix (AMD) | yes (all GPUs' translations) | SKIP | AMD RDNA 4 only. The maintainer already took an AMD-only alternative. It would recompile NVIDIA shaders for nothing |
| #357 | Idle snapshot release + write-range bookkeeping | zzzz-26 | +483/-53 | perf/memory | yes (`VICTORY_IDLE_TRIM=0` turns it off) | MAYBE (low priority) | Microbenchmarks only, with no gameplay numbers. Style unlike the code. Conflicts with #322 in `sweep()` |
| #358 | HUD/menu scaling, Series X 1440p | Flyander | +116/-53 | visual-fix | **yes** (1440p profile) | MAYBE → likely TAKE | The user's exact profile. Fixes the oversized HUD (issue #137). Hash-checked exe patch. Tested on a 5070 Ti |
| #364 | Black bars for non-16:9 fullscreen | RndmGitUser | +210/-32 | feature/launcher-UI | yes | SKIP | The maintainer is taking it with changes (await upstream). No effect on a 16:9 1440p monitor |
| #365 | FPS counter in fullscreen | RndmGitUser | +346/-0 | feature | **yes** (always on) | SKIP | The maintainer is taking it behind the statistics switch. The PR version draws on screen unconditionally |
| #368 | Reflections stand-in reads the frame's depth plane | MarcyMarbles | +73/-51 | visual-fix | yes (`VICTORY_AMBIENT_MISS_DEPTH=usual` reverts) | MAYBE (prefer upstream's version) | Relevant (AMBIENT_SPECULAR=1). The maintainer took it and added a needed state transition. Wait for that |
| #372 | Journal taken per check (`VICTORY_JOURNAL_SHORT=1`) | yagizakkaya01 | +26/-8 | perf | no (off) | TAKE-BEHIND-SWITCH | Tiny. Lock contention on the refresh path. Also taken upstream behind the switch |
| #373 | Spare scratch cap tunable (`VICTORY_SPARE_MOST_MB`) | yagizakkaya01 | +12/-1 | perf | no (unset = 128) | TAKE-BEHIND-SWITCH | Tiny. Applies to the user (32 GB counts as limited). Also taken upstream |

#### Security

Every diff was checked for network access, downloads, process spawning, registry writes, base64 or hex blobs, GPU vendor/device ID spoofing, binaries, `build.rs`, CI, `.cargo` and launcher scripts. **Nothing suspicious was found.** All files are `.rs`, `.cs`, `.md` or `.txt`. Points worth knowing:
- #319 and #358 patch the title executable in memory, at fixed offsets with byte or hash checks first. This is the same technique as the existing `native_1440p.rs` and `frame_rate.rs`. #358 writes a code cave into int3 padding with a jump back. It is legitimate, but verify the hashes and offsets.
- #348 compiles an HLSL string at runtime through `D3DCompile` (system d3dcompiler). The source is visible inline and is not obfuscated.
- #357 adds `scripts/bench/memory_bookkeeping.rs`. It is a standalone file built only by hand with `rustc` and is not part of the workspace build.
- #364 and #365 change `launcher/Launcher.cs`, but only text and option labels. Nothing is executed.
- Many PR bodies say "Ported from trustno1-coder/VIctory-NVIDIA (GPL-3.0)". The licence is compatible (the repo is GPL), but note the provenance.

#### Stacks and dependencies
- #319, #320, #321, #322 and #323 (Kajcsi) were played together on a 4090. Each claims to build alone. #321 is the companion to #320. #323 was split so it does not depend on #322's slow-sweep logger.
- #364 and #365 come from the same author and both touch the present path in `host.rs` and `streamline.rs`.
- #372 and #373 belong to a series for issue #361 ("PR 1"/"PR 4" refer to sibling PRs outside this slice, for example `PRIORITY_TIERS`). #372's numbers were measured together with those.
- #357 recreates #108. Its follow-up item 4 is #333's bug.

#### Overlaps with the local in-flight work
- **Submission thread split / preludes on the sending thread** (`perf/split-preparing-thread`, `host.rs` `Host::submit` and `HostList::prelude`, `queue/behind.rs`):
  - **#337 conflicts head-on.** It splits `HostList::prelude` into `plan_prelude` plus a parallel `PreludeJob::record` on `wide_each`. The local branch moves the same recording to `victory-send`. Choose one design, or record the jobs in parallel on the sender.
  - #322 edits the sweep/settle block inside `Host::submit` (stage 5 in the local doc).
  - #331 edits `card_make_before`, `make_card_budget` and `batch_place` (the submit path).
  - #372 edits `Batch` refresh filtering.
  - #373 edits scratch chunks.
  - Expect textual conflicts in `host.rs` with all of these.
- **VICTORY_PLACED_READS guards:** #354 changes `placed_read_on_cpu` (`host/card_steps.rs`) directly. Its measured gain (refusals 0.92 → 0.001 per frame) comes from relaxing that guard.
- **VICTORY_CARD_BUFFERS_MIN_KB (small buffers on the card):**
  - #331 changes how those 64 KiB card copies are allocated (`shadow::card_room_for`, `window_room_for`, `ahead.rs`). With `MIN_KB=64` many more copies go to the card, so #331's pool would hold most of them.
  - #333 is in the same file (`shadow.rs` `by_address`) but in another function.

#### Cross-PR conflicts
- `crates/victory-gpu/src/resource.rs`: #323 (in the `let_go_idle` loop), #339 (after `back_to_card` in `let_go_idle`) and #327 (`texture_floor_bytes`, `targets_kept`). #323 and #339 have nearby hunks.
- `host.rs` `sweep()`: #322 rewrites it with timing, and #357 adds `trim_idle_snapshots()` in it. Direct conflict.
- `host.rs` present path: #364 and #365.
- `shadow.rs`: #331, #333 and #357.
- `descriptor/host.rs`: #336 and #348.
- `emit/lower.rs`: #334 and #355 (different hunks).
- `pipeline.rs`: #320 (adds a fn after `mod make`) and #334 (top doc comment, `translate`).
- `run.rs`: #319 (after the frame-rate block) and #358 (the native_1440p block).
- `draw.rs`: #358 (~5090) and #368 (~4103), in different areas.
- `README.md` switch table: #325, #372 and #373 add rows in the same area (trivial conflicts).

---

### Per-PR evaluation

#### #319: Loader: the simulation's longest step is 250 ms
- **Author / size / files:** Kajcsi, +115/-0. `apps/victory/src/run.rs`, `crates/victory-loader/src/frame_rate.rs`.
- **Category:** correctness-fix (game speed at low fps).
- **Claim / evidence:**
  - The title clamps the timer step to 1/15 s, so below 15 fps the game runs slow.
  - The PR redirects one `vmovss` load at +0x2226045 to a float placed in the int3 padding at +0x2226128.
  - Evidence: on an RTX 4090 with frame generation, the log says the patch was applied. There is no fps or physics test.
- **Relevance:**
  - The user plays at a 30 fps cap without frame generation (60 Hz monitor).
  - Sub-15 fps happens mainly during first-run pipeline compiles and scene starts.
  - The benefit is small.
- **Default:** on (250 ms). `VICTORY_MAX_STEP_MS=off` restores the title's step. The range is 67 to 1000.
- **Risk / quality:**
  - The bytes are verified (8 instruction bytes, and 4 bytes of 0xCC).
  - It is build-specific (1.0.2.1) and fails soft. It has unit tests and matches the `frame_rate.rs` style.
  - The real risk is gameplay: a 250 ms physics step may destabilise vehicle physics. The 1/15 cap is likely there for that reason.
- **Security:** an in-memory patch of the title with `VirtualProtect` and RWX restored afterwards. This is the same mechanism the loader already uses. Not suspicious.
- **Conflicts:** `run.rs` with #358 (different blocks).
- **Verdict:** **MAYBE**. Import it with the default flipped to `off`, and test driving at low fps.

#### #320: Pipeline waits end when the driver's compile begins
- **Author / size / files:** Kajcsi, +253/-5. `pipeline.rs`, `pipeline/library.rs`, `pipeline/make.rs`, `shader_cache.rs`.
- **Category:** perf (first-run stutter).
- **Claim:**
  - A driver compile takes 580 to 720 ms on a 4090. A draw waited up to half a second and was then dropped anyway.
  - After this change, draws stop waiting as soon as a real compile or translation starts. Screen passes and dispatches wait at most `VICTORY_PIPELINE_COMPILE_GRACE_MS=50`. Scene-input producers wait as before.
- **Evidence:**
  - Played on a 4090 together with the 4 sibling PRs. There are no before/after frame-time numbers.
  - Two threaded unit tests.
- **Relevance:**
  - On first runs, after a driver update and in new streets: fewer half-second hitches, but more objects missing for longer.
  - It interacts with the README's "first run: objects missing" behaviour.
- **Default:** **changed**. `VICTORY_PIPELINE_WAIT_COMPILES=1` restores the old waits.
- **Risk / quality:**
  - Well written, matches the local style, uses a thread-local raw pointer with an RAII guard, and has good tests.
  - Behaviour risk: screen passes that miss their pipeline for one frame could flash. Passes with history (temporal) may glitch.
- **Security:** none.
- **Conflicts:** `pipeline.rs` with #334.
- **Verdict:** **MAYBE**. Test it on a first run and after clearing the driver cache. Consider landing it together with #321.

#### #321: `victory warm --waited`
- **Author / size / files:** Kajcsi, +52/-3. `apps/victory/src/main.rs`, `warm.rs`, `pipeline/known.rs`.
- **Category:** tooling.
- **Claim:**
  - Pre-compiles compute pipelines and non-mesh screen passes that no earlier run drew with: 3,876 of 83,573 pipelines, about a tenth of a full warm.
  - On later runs about 1 s, because pipelines already made are skipped.
- **Evidence:** the counts above. It uses the existing `screen_pass()`, `walk_pipelines` and `STAGES` (all present on main).
- **Default:** none. It is an opt-in CLI flag and conflicts with `--used`. The launcher does not call it.
- **Risk:** very low.
- **Security:** none. It spawns its own `victory` processes the way `warm` already does.
- **Verdict:** **TAKE**. It is useful on its own. To get the benefit, wire it into the launcher after `warm --used`.

#### #322: Sweep behind the flights by default, and log slow sweeps
- **Author / size / files:** Kajcsi, +139/-7. `crates/victory-gpu/src/host.rs`.
- **Category:** perf (periodic stutter).
- **Claim:**
  - With the present sent ahead (relay, late stage 3), every 1.5 s the submit thread settled every flight so the sweep could run. In play each settle was a stutter.
  - The sweep now runs with flights in the air. Its parts only let go of what no list holds, and drop through `retire`, which waits for running submissions.
  - It also adds slow-sweep logging (25 ms or more, at most one line per 5 s).
- **Evidence:** the claim of "a Series S session at 5 to 17 fps". It was played on a 4090. There are no before/after numbers.
- **Relevance:** high. The launcher sets `VICTORY_RELAY=2`, so `late_stage()` is 3 and `late_free_present()` is true. The user hits this settle path today.
- **Default:** **changed**. `VICTORY_SWEEP_AHEAD=0` restores it. With `VICTORY_UPCOPY_CHECK=1` the settle is kept.
- **Risk:**
  - Correctness depends on every `let_go_idle` (`shadow`, `texture`, `resource`, `pipeline::trim_library`, `pool::room`) being safe with lists in flight.
  - The PR argues this but does not prove it for each part.
  - It came from upstream VIctory (as a switch) and VIctory-NVIDIA (on by default), so it has some field exposure.
- **Quality:** good and in the local style.
- **Conflicts:**
  - #357 also edits `sweep()`.
  - The local split-thread branch edits the same region of `Host::submit`.
- **Verdict:** **TAKE-BEHIND-SWITCH**. Import it with `VICTORY_SWEEP_AHEAD` defaulting to off, and A/B it. The slow-sweep logging is worth having either way.

#### #323: Cut the texture sweep's look short after 3 ms
- **Author / size / files:** Kajcsi, +51/-0. `crates/victory-gpu/src/resource.rs`.
- **Category:** perf.
- **Claim:** walking 8,192 texture entries cost 30 to 40 ms nearly every second in VIctory-NVIDIA. The walk is now capped at `VICTORY_TEXTURE_SWEEP_MS=3` and resumes where it stopped. There is no cap under memory pressure.
- **Evidence:** VIctory-NVIDIA logs (the number is from the other fork). A unit test.
- **Default:** changed (3 ms). `0` gives the old unlimited walk.
- **Risk:**
  - Low. It only delays eviction.
  - The clock is checked every 32 entries.
  - `FROM` is stored correctly so the next look resumes.
- **Conflicts:** `resource.rs` with #339 (nearby `let_go_idle` hunk) and #327.
- **Verdict:** **TAKE**.

#### #325: GameInput: the keyboard is a device only when asked
- **Author / size / files:** Kajcsi, +54/-10. `README.md`, `crates/victory-hle/src/modules/gameinput.rs`.
- **Category:** correctness-fix (input).
- **Claim:** exposing the keyboard as a GameInput device let the title flip to keyboard controls (Alt, Tab and Win count), and the right trigger stopped accelerating.
- **Evidence:**
  - Played with a wired Xbox pad on a 4090.
  - A new unit test that keys still feed the stand-in pad.
  - A third party ran the tests.
- **Default:** changed (keyboard device off). `VICTORY_KEYBOARD_DEVICE=1` restores it. Keyboard and mouse controls through the stand-in pad still work.
- **Risk:** low. Anything that depended on the title's own keyboard UI (text entry?) would lose it.
- **Verdict:** **TAKE**, if the user plays on a controller.

#### #327: Reduce held VRAM on small cards
- **Author / size / files:** Pr-Leonida, +22/-14. `pool.rs`, `resource.rs`.
- **Category:** perf/memory.
- **Claim:** three retunings:
  - The spare texture-block hoard is capped at budget/4.
  - The host texture floor drops from budget/4 to budget/8.
  - The render-target reserve is released at most/4 instead of most/2.
- **Evidence:**
  - "Spill reduction observed on an 8 GiB card", with no numbers.
  - A third party on a 6 GB card saw a related experiment get **worse** (fps 13.0 → 11.4, and a longer texture queue).
- **Relevance:** the 4070 reports about 11.x GiB, which is under 12 GiB, so all three changes apply to the user.
  - The spare hoard goes from 4 GiB to about 2.8 GiB.
  - The floor goes from 2 GiB to about 1.4 GiB.
  - The target reserve is released earlier.
- **Default:** changed, with no switch.
- **Quality:**
  - Minimal. The comment says "8 GiB card" in the 12 GiB path.
  - The existing tests were rewritten to the new values rather than adding coverage.
- **Verdict:** **SKIP**, or re-implement it behind a switch and measure on the 4070. The README's tuned figures (11.7 of 12 GB, flat memory) came from the current thresholds.

#### #331: Small device-local buffers placed together
- **Author / size / files:** Bushyon, +304/-6. New `card_pool.rs`, `ahead.rs`, `host.rs`, `lib.rs`, `shadow.rs`.
- **Category:** perf/memory.
- **Claim:** on AMD each committed resource takes 256 KiB of VRAM. The PR places buffers of 256 KiB or less in shared 4 MiB `ALLOW_ONLY_BUFFERS` heaps at 64 KiB slots.
- **Evidence:**
  - RMV traces on an RX 7800 XT: 2,156 MB → 340 MB of separate allocations, 1 GB less non-texture VRAM, spill 0.12 → 0.02 GB.
  - Good AMD evidence. **Nothing on NVIDIA.**
- **Relevance:**
  - On NVIDIA the gain for 64 KiB buffers is probably small. The 256-byte indirect budgets and the hash buffers might still save something.
  - It touches the 64 KiB card copies that `VICTORY_CARD_BUFFERS_MIN_KB=64` creates in bulk.
- **Default:** on. `VICTORY_CARD_POOL=0` turns it off.
- **Risk:**
  - Slot reuse depends on `host::references(buffer) <= 1`, meaning no COM ref outside the pool.
  - Any path that keeps only a GPU VA (root CBV/SRV, indirect args) without holding a COM ref while work is in flight would be reused under the GPU, causing corruption.
  - There are no aliasing barriers between successive placed buffers in the same slot.
  - The reclaim scan is O(live) under a global mutex, called from the hot allocation paths at most once per second.
  - Tests need a device.
  - The code is clean.
- **Conflicts:**
  - The local CARD_BUFFERS_MIN_KB branch (`shadow::card_room_for`, `window_room_for`, `ahead::fill`).
  - The local split-thread branch (`host.rs` submit helpers).
  - Upstream #290 (the same line in `ahead.rs`, outside this slice).
  - `shadow.rs` with #333 and #357.
- **Verdict:** **MAYBE**. Import it with `VICTORY_CARD_POOL` defaulting to off on NVIDIA, and measure VRAM with `CARD_BUFFERS_MIN_KB=64`.

#### #333: shadow: by_address limits the live card bytes
- **Author / size / files:** Bushyon, +65/-6. `shadow.rs`.
- **Category:** correctness-fix.
- **Claim:** the `static USED` counter only grew, and it counted refused and failed copies. After 4 GiB in total had passed through, every copy went to PC memory.
- **Evidence:**
  - An A/B in game with `VICTORY_BVH_BUILDER=1` and `MEMORY_CARD_MB=64`.
  - The counted figure fell from 1,104 MB to 17 MB, matching reality.
  - A unit test.
- **Relevance:** only with ray tracing on, which is off by default.
- **Default:** unchanged in normal play.
- **Risk:** very low.
- **Quality:**
  - Good, with RAII-style give-back in `Drop`.
  - One typo in a doc link: `[y_address_card]`.
  - The new statics' doc comment is inserted between `by_address`'s doc lines, so part of `by_address`'s doc now sits on `BY_ADDRESS_CARD`. Cosmetic.
- **Verdict:** **TAKE** (low value today, correct).

#### #334: Add native geometry shader support
- **Author / size / files:** nativ69, +1213/-67. 15 files: `victory-shader` (new `geometry.rs` of 536 lines, `emit/*`, `native.rs`, `ir.rs`, `io.rs`, `spill.rs`), `victory-gpu/pipeline*`, `picked.rs`, `apps/victory/translate.rs`.
- **Category:** feature (translator).
- **Claim:** translates 195 previously refused merged ES/GS programs into native D3D12 geometry stages.
- **Evidence:**
  - On an **RTX 4070**, driver 621.24: 195/195 translate, DXIL-validate and create pipelines. The workspace tests pass.
  - 25k non-GS outputs are unchanged (a reused earlier A/B).
  - **No in-game scene shown to use them**, and no visual before/after.
- **Default:** changed. Pipelines refused today get created, so their draws now render.
  - This changes translator sources, so the shader cache and the driver pipeline cache are rebuilt. That is a long first load (16 minutes or more).
- **Risk:**
  - Large surface area in the translator.
  - Unknown visual effect, which could be a fix or new artefacts.
  - The restrictions are conservative (single block, one stream, triangle input only, no EXEC writes).
  - The code is reasonably structured and has tests.
- **Conflicts:** `emit/lower.rs` with #355, and `pipeline.rs` with #320.
- **Verdict:** **MAYBE (low priority)**. Wait until a scene is identified that needs these programs.

#### #336: Neutral views for pending compressed textures
- **Author / size / files:** Z2VvZ2Vv, +80/-17. `descriptor/host.rs`.
- **Category:** visual-fix.
- **Claim:** a slot unmade, or waiting for its first allocation, gave a null SRV, so zero samples showed as green where a material decodes centred chroma. For BC1/2/3/4/5/7 UNORM 2D and 2D-array views it now uses the existing 1×1 neutral texture.
- **Evidence:**
  - A synthetic regression test on an RTX 3070 Ti and a 5070 Ti.
  - The symptom report is from VIctory-xmem on Linux/RADV. There is no in-game Windows capture.
- **Default:** changed, with no switch.
- **Risk:**
  - Low to medium. It touches `unmake` and the main view publication path (`keep` now holds a neutral texture).
  - Interacts with the existing deferred-upload neutral path. It reuses existing helpers.
- **Conflicts:** `descriptor/host.rs` with #348.
- **Verdict:** **MAYBE**. Take it if the user sees green flashes on textures while streaming. Consider adding a switch.

#### #337: Record state and upload preludes in parallel across lists
- **Author / size / files:** leixner, +125/-67. `host.rs`.
- **Category:** perf (submit thread).
- **Claim:**
  - `HostList::prelude` is split into a sequential `plan_prelude`, which updates states in order, and `PreludeJob::record`, run in parallel on `shadow::wide_each`.
  - A duplicate `HostList` in `runs` flushes the earlier jobs first.
- **Evidence:**
  - Gameplay A/B on a **Ryzen 7 5700X + RTX 3070** (close to the user's PC), 3440×1440, `WIDE_THREADS=8`.
  - `list_steps` -1.5 ms median, and the submit thread -1.4 ms median.
- **Default:** changed, with no switch.
- **Risk / quality:**
  - `unsafe impl Send/Sync` on `PreludeJob`.
  - It relies on each prelude's allocator and list being exclusive, which is true with `VICTORY_PRELUDE_POOL`.
  - **It inserts the new struct in the middle of `record_twin_copy`'s doc comment**, so both docs end up garbled. That suggests careless editing.
  - It clones resources for every barrier (refcount traffic).
- **Conflicts:** **head-on with the local `perf/split-preparing-thread`**, which moves this same prelude recording to the sending thread (`VICTORY_PREP_SPLIT`). Two designs for the same cost.
- **Verdict:** **MAYBE**. Do not import as-is. Fold the plan/record split into the local branch: plan on `victory-submit`, then record in parallel on the sender.

#### #339: Sweep idle PC-memory textures under the RAM idle policy
- **Author / size / files:** leixner, +94/-0. `resource.rs`.
- **Category:** perf/memory.
- **Claim:**
  - Overflow textures in system RAM (`IN_PC_LIST`) were never evicted while VRAM stayed near budget.
  - They are now evicted after `ram_idle_ms` (10 s, 2 s under pressure), at most 64 MiB per tick.
- **Evidence:**
  - 8.5 minutes on a 5700X + RTX 3070 8 GB.
  - Sweep time 7.84 → 4.99 ms. Heaps plus sweep 1.3 → 1.0 ms median. RAM "visibly steadier" (no numbers).
- **Relevance:** medium. The README shows the 12 GB card at 11.7 GB, so overflow to PC memory likely happens.
- **Default:** changed, with no switch.
- **Risk:**
  - Evicting textures idle for 10 s means a re-upload hitch when they are needed again.
  - Eviction mirrors `back_to_card` and the `let_go_idle` logic, and checks `strong_count == 1` and `references == 1`.
- **Conflicts:** `let_go_idle` with #323, and `resource.rs` with #327.
- **Verdict:** **MAYBE**. Worth an A/B on a long session.

#### #348: GPU MapReduce descriptor-heap sweep (`VICTORY_GPU_HEAP_MAP=1`)
- **Author / size / files:** truillo12, +703/-35. `descriptor.rs`, `descriptor/host.rs`, new `heapmap.rs` (560 lines), `lib.rs`.
- **Category:** perf (experimental).
- **Claim:** heap-record comparison moves to a compute queue. The cited 38.5 ms per frame comes from a VIctory-NVIDIA log.
- **Evidence:** one synthetic test. **No gameplay measurement.**
- **Default:** off.
- **Risk / correctness problems found:**
  - The CPU still copies every candidate record into an upload buffer, then waits on a fence with `WaitForSingleObject(INFINITE)` on the submitting thread. It is a synchronous GPU round trip, so a gain is unlikely.
  - The GPU shadow and the CPU `Copied` last-seen buffer **can diverge**.
    - Rounds under 4,096 slots take the CPU path and do not update the GPU shadow.
    - An overflow (more than 65,536 dirty) returns `None` after the shader has already updated the GPU shadow, and the CPU path then runs against stale data.
    - The result can be **missed descriptor changes** (A→B on the CPU path, then B→A on the GPU path) and stale views.
  - Shaders are compiled at runtime with `D3DCompile` (FXC, cs_5_1).
- **Security:** none (an inline HLSL string).
- **Verdict:** **SKIP**.

#### #354: `placed_read_on_cpu` checks only the steps behind the Placed copy
- **Author / size / files:** leixner, +8/-2. `host/card_steps.rs`.
- **Category:** correctness/perf (experimental path).
- **Claim:** steps *ahead* of a `Does::Placed` copy were wrongly treated as reading its destination. With `VICTORY_PLACED_READS=1` this refused about 0.92 submissions per frame and stalled 38 to 67 ms.
- **Evidence:**
  - 5700X + 3070, with `PLACED_READS+ORDER`.
  - Refusals per frame 0.92 → 0.001. Wait for flights at p50 38.6 → 0 ms. Submit thread p50 69.8 → 41.5 ms.
  - **No visual check** for the skin-noise and water artefacts this guard was added against (README: "in two of four runs one character's skin was drawn as coloured noise").
- **Logic:**
  - A step ahead of the copy reads title memory before the copy, so excluding it is plausible when only the *source* is written by flights.
  - When the *destination* itself is written by flights, a step ahead also reads stale bytes. That hazard would then rest on other mechanisms.
- **Default:** only matters with `VICTORY_PLACED_READS=1`, which is off.
- **Conflicts:** **directly with the local VICTORY_PLACED_READS guard work.**
- **Verdict:** **MAYBE**. Merge it into the local PLACED_READS branch and re-run the skin and water scenes.

#### #355: Buffer size query through its own heap handle (AMD RDNA 4 compiler crash)
- **Author / size / files:** alexdeliu, +40/-1. `emit/lower.rs`, new `emit/lower/amd.rs`.
- **Category:** correctness-fix (AMD).
- **Evidence:** an RX 9070 with 33 programs crashing, all fixed. NVIDIA was not tested by the author. A third party ran the suite on a 5070 Ti.
- **Relevance:** none for an RTX 4070.
- **Default:** it applies on every adapter, so it changes translations and invalidates the caches.
- **Maintainer comment:** "An alternative that applies only on AMD cards was taken first."
- **Verdict:** **SKIP**.

#### #357: Release idle snapshots and optimize write-range bookkeeping
- **Author / size / files:** zzzz-26, +483/-53. `host.rs`, new `idle_pool.rs`, `lib.rs`, `shadow.rs`, new `write_ranges.rs`, new `scripts/bench/memory_bookkeeping.rs`.
- **Category:** perf/memory.
- **Claim:**
  - O(n) coverage instead of O(n²), and sorted `pending` with binary search.
  - Idle snapshot buffers expire after 30 s (2 s under pressure).
- **Evidence:**
  - Standalone microbenchmarks only: 10 to 285× faster on synthetic 32 to 1,024 range inputs.
  - The PR states "No measured gameplay FPS improvement or RAM reduction is claimed" and "replacement branch has not yet been independently compiled". A third party ran the tests.
- **Default:** changed. `VICTORY_IDLE_TRIM=0` disables the trim. The bookkeeping change has no switch.
- **Risk / quality:**
  - The `pending` sorted invariant must hold everywhere. Main only pushes in `declare` (plus one test), so it is OK.
  - The formatting is unlike the repo (one-line ifs, `{ let stats = ...}`).
  - The PR body is long and AI-generated, with a speculative follow-up list.
- **Conflicts:** `sweep()` with #322, `shadow.rs` with #331 and #333.
- **Verdict:** **MAYBE (low priority)**. The write-range algorithm is sound, but it needs a real profile showing `declare` on the critical path.

#### #358: Fix HUD and menu scaling in the Series X 1440p profile
- **Author / size / files:** Flyander, +116/-53. `apps/victory/src/native_1440p.rs`, `run.rs`, `crates/victory-gpu/src/draw.rs`.
- **Category:** visual-fix.
- **Claim:**
  - At 2560×1440 the UI was laid out for a 3840×2160 canvas, so the HUD was oversized and menus overlapped (issue #137).
  - It now keeps the stock SDR mode, sets the legacy-UI flag and the 4K layout plus 1440p output through a code cave patched into the video-settings copy, and sizes the UI pool for both surfaces.
  - Ultrawide keeps the old path.
- **Evidence:**
  - On an RTX 5070 Ti at 1440p with DLSS Balanced and FG×4, the pause menu fit and "the player confirmed". Display-profile tests against a retail executable.
  - Ported from VIctory-NVIDIA PR #541.
- **Relevance:** **high**. This is exactly the user's profile (Series X, `VICTORY_NATIVE_1440P=1`).
- **Default:** changed for 1440p.
  - `VICTORY_DISPLAY_MODE` is no longer set for 16:9.
  - The run no longer exports `VICTORY_NATIVE_1440P=1`.
  - The frontend viewport fix is now keyed on `VICTORY_NATIVE_ULTRAWIDE`. Checked: nothing else reads `VICTORY_NATIVE_1440P` after startup.
- **Risk:**
  - An executable code-cave patch at fixed offsets, with the original bytes and padding hash-checked first.
  - A larger UI pool (2 extra 4K surfaces, about +64 MB).
  - It could affect DLSS and the HUD-less tagging. Test FG and DLSS paths.
- **Security:** an in-memory patch of the title. It is consistent with the existing approach.
- **Conflicts:** `run.rs` with #319, `draw.rs` with #368 (different hunks), and the ultrawide work (#284, merged; #364).
- **Verdict:** **MAYBE → likely TAKE**. Play-test menus, HUD, Settings preview panels and DLSS at 1440p.

#### #364: Black bars for screens that differ from 16:9
- **Author / size / files:** RndmGitUser, +210/-32. `README.md`, `compose.rs`, `host.rs`, `streamline.rs`, `lifecycle.rs`, `Launcher.cs`, `launcher/README.txt`.
- **Category:** feature/launcher-UI.
- **Relevance:** none for a 16:9 monitor (no bars at 2560×1440).
- **Default:** changed in fullscreen.
- **Maintainer comment:** "Taken with a few changes", including no brightening, no bars close to 16:9, the FG rect, and no bars with FSR FG. Not on main yet.
- **Verdict:** **SKIP**. Wait for the upstream version.

#### #365: FPS counter in fullscreen
- **Author / size / files:** RndmGitUser, +346/-0. `host.rs`, new `host/fps.rs`, `streamline.rs`, `streamline/fsr.rs`, READMEs.
- **Category:** feature.
- **Default:** **always on** in the PR, with no switch.
- **Maintainer comment:** "Taken, behind the launcher's statistics switch and off by default." The upstream version is coming.
- **Verdict:** **SKIP**. Wait for upstream.

#### #368: Reflections stand-in reads the frame's depth plane before the miss program's own place
- **Author / size / files:** MarcyMarbles, +73/-51. `ambient.rs`, `draw.rs`.
- **Category:** visual-fix.
- **Claim:**
  - The miss program's own depth slot held an all-zero texture, so every pixel counted as sky and glossy indoor surfaces got a white-blue grain.
  - The stand-in now takes the depth-stencil target's depth plane from the frame's table first.
  - The existing fallback loop was moved into a closure, unchanged.
- **Evidence:**
  - Capture analysis with `victory replay` on an RTX 5080, **Series S** profile. The grain was gone after the change.
  - The pushed branch was not re-played. The Series X profile was not tested.
- **Relevance:** the user runs `VICTORY_AMBIENT_SPECULAR=1`.
- **Default:** changed. `VICTORY_AMBIENT_MISS_DEPTH=usual` reverts.
- **Maintainer comment:** "Taken and being tested. We added one change: when the depth plane can be read as depth, it is moved into a readable state before the pass reads it." The PR as written may read a depth target in the wrong resource state.
- **Verdict:** **MAYBE**. Prefer upstream's version with the state transition.

#### #372: Journal taken per check (`VICTORY_JOURNAL_SHORT=1`)
- **Author / size / files:** yagizakkaya01, +26/-8. `README.md`, `host.rs`.
- **Category:** perf.
- **Claim:** batch checks held the write-watch journal's read lock while a writer waited, so the std `RwLock` writer preference queued the other readers. The fix takes the lock per check.
- **Evidence:**
  - Measured together with another PR (`PRIORITY_TIERS`): preparing 66 → 54 ms per frame, refreshes 22.2 → 17.2 ms.
  - Not measured on its own.
- **Default:** off.
- **Quality:** the new fn and doc are inserted between `wide_refresh`'s doc comment and its fn, so `wide_refresh`'s doc now attaches to `journal_short`. Cosmetic.
- **Conflicts:** `host.rs` `Batch` refresh code. Minor overlap with the local split-thread branch.
- **Verdict:** **TAKE-BEHIND-SWITCH**. Also taken upstream behind the switch.

#### #373: Spare scratch-chunk cap tunable (`VICTORY_SPARE_MOST_MB`)
- **Author / size / files:** yagizakkaya01, +12/-1. `README.md`, `host.rs`.
- **Category:** perf.
- **Claim:** under limited host RAM the spare cap is 128 MiB, so list threads recreate write-back chunks (about 4% of their CPU in a WPR profile).
- **Evidence:** the profile share only. There is no before/after.
- **Relevance:** the user has 32 GB, so `limited_host_ram()` is true and this cap applies. The author runs 512 on 32 GB.
- **Default:** unchanged unless set (16 to 4096).
- **Verdict:** **TAKE-BEHIND-SWITCH**. Also taken upstream. Try 512.

## PR triage, slice 3 (readmet3xt-lab/foxhound, open PRs, sorted ascending, indices 46-68)

69 open PRs on 2026-12-01; this slice is #374 to #408 (23 PRs). Read-only review: `gh pr view` / `gh pr diff` plus local
files. Nothing was built or run.

Target PC: RTX 4070 12 GB, Ryzen 7 5700X3D (Zen 3), 32 GB, 1440p 60 Hz.

### Summary

| PR | Title (short) | Author | +/- | Category | Default change? | Verdict | One line |
|---|---|---|---|---|---|---|---|
| 374 | Priority tiers (`VICTORY_PRIORITY_TIERS`) | yagizakkaya01 | +22/-1 | perf | no (switch) | TAKE-BEHIND-SWITCH | Tiny, off unless set. The maintainer said it is being taken. No measurement of this switch alone yet |
| 378 | Missing character heads in close-ups | Excaliburcccc | +122/-6 | visual-fix | yes | MAYBE (test) | Fixes the known missing-head issue (#240). Default on; hardcoded hashes for one build; tested on RTX 5080 |
| 379 | Opt-in differential uploads for unwatched buffers | hatefulpineapple | +248/0 | perf | no (switch) | TAKE-BEHIND-SWITCH | Clean and tested, but no frame-time evidence. Touches the host.rs card path the small-buffers branch also edits |
| 380 | build-launcher: flags whole with a space in a path | erdemcisse | +6/-2 | tooling | no | TAKE | Correct fix (`CARGO_ENCODED_RUSTFLAGS`). Your path has no spaces, so low value but harmless |
| 381 | v_bfe / integer min/max/med3 as DXIL intrinsics | HDFreitas | +19/-25 | perf | yes (all shaders) | MAYBE (test) | Semantics check out (Ubfe/Ibfe operand order, IMax/IMin opcodes). Large claimed gain on RTX 3060; retranslates every shader; no switch |
| 382 | Reclaim idle allocations + memory audit | hatefulpineapple | +1468/-117 | perf/feature | partly (yes) | SKIP | Grab-bag of 5+ changes, several always-on (arena decommit, pool give-back, `by_address` API). No gameplay data; conflicts widely |
| 383 | Present on own thread; Streamline over-budget warning is not a failure | AVD-appezhax | +200/-22 | correctness-fix + perf | part 1 yes, part 2 switch | TAKE (part 1), TAKE-BEHIND-SWITCH (part 2) | Code 39 fix matters on a 12 GB card (DLSS stopped for the rest of a run). Present-aside overlaps the submit-split branch |
| 384 | One DXGI sample for VRAM budget diagnostics | Excaliburcccc | +27/-35 | tooling (diagnostics) | no (logs only) | TAKE | Small, makes budget log lines agree. Each budget-change event now makes 2 DXGI calls instead of 4 |
| 386 | Patch SSE4a insertq/extrq on Intel | HDFreitas | +200/-15 | perf (Intel only) | yes, but Intel only | SKIP | Runs only on an illegal-instruction fault; Zen 3 has SSE4a. Rewrites the shared stub pool for no gain on your CPU |
| 387 | memchr Finder for compute-name search | Excaliburcccc | +6/-6 | perf (startup) | no behaviour change | TAKE | Equivalent output, 140 to 15 ms scan; reviewed and approved. One cache refingerprint |
| 388 | Card compare shaders as cs_5_0 + explicit root signatures | kwaadrat | +97/-43 | correctness-fix (Wine/Proton) | yes (code path) | SKIP | Fixes Proton only. Changes a working Windows path (RS 1.1 root-descriptor defaults) for nothing on your PC |
| 389 | Receiver depth for ambient/reflection fallbacks | johnbernathal8 | +330/-18 | visual-fix | yes | MAYBE (test) | Plausible fix to the RT stand-in (0.05 vs 0.1 near plane), synthetic tests only; author says gameplay validation is outstanding. Conflicts with #368 |
| 390 | Sony pad rumble via a separate write handle | hatefulpineapple | +84/-19 | correctness-fix (input) | yes (DS4/DualSense only) | MAYBE | Only if you play on a Sony pad. Sound approach; no hardware rumble test stated |
| 394 | DLSS-only presents through Streamline by default | Excaliburcccc | +24/-23 | correctness-fix | yes | MAYBE (after 383) | Applies to your setup (DLSS, FG off). Depends on #383's code-39 handling; tested on RTX 5080 |
| 395 | Smaller write-watch gap (`VICTORY_SMALL_SUBMIT_GAP`) | Fernando-Laydner | +35/-2 | perf | no (switch) | TAKE-BEHIND-SWITCH | Opt-in, regression test included. One 44 s run per setting on an RTX 4050 laptop |
| 396 | Drop reasons + card memory by holder in release logs | AVD-appezhax | +80/-38 | tooling | log only | TAKE | Useful for the 12 GB memory growth question. Small cost: a global mutex and a String per dropped draw, now in release |
| 397 | Pipeline wait 500 to 100 ms by default | AVD-appezhax | +9/-4 | perf | yes | SKIP (use env) | `VICTORY_PIPELINE_WAIT_MS=100` already exists. Try it through the launcher's extra settings; more one-shot passes may be lost (see #378) |
| 398 | Card-awake job off while Reflex paces | AVD-appezhax | +29/-2 | correctness-fix | yes (with FG) | TAKE | The launcher sets `CARD_AWAKE=1`; with FG on this caused the 14 fps lock. `=always` restores the old behaviour |
| 399 | Dynamic descriptor slots as a u64 bitset | Erwanlg0 | +389/-48 | perf | yes (internal) | MAYBE | Microbenchmarks only; probably a small real gain. Bit tricks with a differential test; a bug here would corrupt descriptors |
| 402 | Atomic subtractions on group memory as CAS loops on NVIDIA | AVD-appezhax | +250/0 | visual-fix (missing weather particles) | yes on NVIDIA | TAKE (test) | NVIDIA compiler bug, so it applies to an RTX 4070. Keyed into the shader cache; picks the vendor from the right adapter; switch to override |
| 404 | card_steps recording on a background thread | leixner | +153/-28 | perf | yes (release builds) | MAYBE (rework behind a switch) | Measured on a 5700X + RTX 3070 (close to your PC): -4.5 ms p50 on the submitting thread. No switch; skips `HostList::close` bookkeeping. Complements, does not duplicate, the prelude split branch |
| 406 | Shader RAM cache + MFG Unlocker (3x FG on RTX 40) | fernandoglatz | +207/-14 | feature + launcher-UI | yes (launcher turns both on) | SKIP | **Security:** loads an unsigned third-party DLL from a user-writable folder. RAM preload never hits (key bug). Personal UI text. Conflicts with #316 |
| 408 | pre-commit hook executable | ColorMeBoom | 0/0 (mode) | tooling | no | TAKE | Mode change only; no effect on Windows |

#### Security flags
- **#406 (high):** `streamline::load_mod` calls `LoadLibraryW` on `%LOCALAPPDATA%\victory\mfg-unlocker\MFGUnlocker.dll` (or any
  path in `VICTORY_MFG_UNLOCKER_DLL`). It checks no signature and no hash, and loads the DLL *before* Streamline's
  Authenticode check (`verify_signature`, unchanged). The launcher's new options default to **on**, so every launcher
  start sets `VICTORY_FORCE_MFG_RTX40=1`. Any DLL placed at that user-writable path then runs inside the game whenever
  frame generation is on. That makes it a persistence/injection point, and code loaded first can hook `WinVerifyTrust`, which
  defeats the Streamline signature check. The PR has no GPU-spoofing code and downloads nothing. The 3x comes entirely
  from the third-party DLL: per #316's description, MFG Unlocker wraps NVIDIA's frame generation and has a "GPU name
  override", which #316 turns off and #406 does not. On the foxhound side the PR only lifts the frame cap past what the
  card reports (`shown.max(most)`) and ignores the card's "not supported" answer for DLSS-G. Compare #316: pinned
  release, SHA-256 of both zip and DLL, checked while held open, signed Streamline required, explicit opt-in.
- Nothing else in this slice adds network access, registry writes, binaries, encoded data, or changes to build.rs/CI/.cargo.
  #380 edits `scripts/build-launcher.ps1` (benign: RUSTFLAGS becomes CARGO_ENCODED_RUSTFLAGS). #387 adds the
  already-pinned `memchr` to victory-gpu's Cargo.toml/Cargo.lock. #408 is a file-mode change.

#### Overlap with local in-flight branches
- **Submission split / preludes on the sending thread** (`perf/split-preparing-thread`, d1a6ca9; host.rs hunks at
  ~1516, 3452, 6526, 7048, 7139, 8282, 8393, 9278, 9418):
  - #404 implements "What could follow, item 1" of `docs/split-preparing-thread.md` (record card_steps' list off the
    submitting thread), but on a new `victory-card-rec` thread instead of `victory-send`. It touches host.rs ~7115,
    next to the branch's 7048/7139 hunks. Complementary; the conflict is small.
  - #383 part 2 (`VICTORY_PRESENT_ASIDE`) adds waits in `wait_sent()` and `sender()`, the same functions the branch's
    sender changes run through. Semantic overlap: the sender will have more to do, and a present waiting there delays it.
  - #379 also touches host.rs (the card path ~5299/5506 and the Meter).
- **VICTORY_CARD_BUFFERS_MIN_KB / small buffers on the card** (`perf/card-small-buffers`, d0cb011; shadow.rs card_limits,
  card_stats, card_room_for; host.rs ~5277, 5343, Meter):
  - #379 hooks `note_unwatched_upload` into host.rs 5299 and 5511 (the same `card_before`/`card_take` region) and adds
    fields to `Shadow`, which will conflict.
  - #396 adds `card_stats_alive()` beside `card_stats()`, which the branch changes. Small textual conflict, and its "copies of
    title buffers" number must count whatever the branch adds.
  - #382 changes `shadow::by_address` (new `Address` enum) and adds a `Shadow` field.
- **VICTORY_PLACED_READS guards:** no PR in this slice touches `placed_read_on_cpu` directly. #404 changes `card_steps.rs`,
  the file that holds the placed-reads logic (and that #354 in another slice edits). Re-check after merging.

#### Cross-PR dependencies / duplicates
- #394 needs #383's `slEvaluateFeature` code-39 handling; the author asks for #383 first. #384, #387 and #394 were tested with #378 applied.
- #406 conflicts with #316 (other slice): both add MFG Unlocker loading to streamline.rs, in different ways. If you ever want
  this, #316's design is far safer.
- #406, #378 and #402 all edit `shader_cache::host_shader`/`build()`. #381, #378 and #402 all edit victory-shader emit.
- #396, #397 and #378 all edit `pipeline/make.rs`. #397 makes #378's problem (one-shot passes lost to the wait budget) more likely.
- #383, #394, #398 and #406 all edit `streamline.rs`.
- #389 overlaps #368 (other slice: reflection stand-in depth) and #387 (ambient.rs).
- #382 overlaps #296 (write-watch zero-alloc check, other slice) through `watch::writes_since`, and #333 (by_address limits).
- #395 overlaps #291/#296 (watch.rs). #374 belongs to the #372/#373 series (same author; `JOURNAL_SHORT` was measured together).
- #383, #396, #397, #398 and #402 are split out of #335 (one change each, independent of each other).

---

### #374 Threads: three priority tiers (VICTORY_PRIORITY_TIERS)
- yagizakkaya01, +22/-1. Files: `README.md`, `crates/victory-gpu/src/cores.rs`.
- Category: perf (thread priorities).
- Claim and evidence: lock holders were "woken, not running yet" behind list translators. Measured together with
  `JOURNAL_SHORT=1` (#372) on "Machine 1" (an 8 GB laptop per the README row): preparing 66 to 54 ms. No run with this switch alone.
- Default: unchanged unless the variable is set; it replaces `HELPER_PRIORITY` where given.
- Code: small and correct. Matches `"victory-submit"` (the name in queue/behind.rs:785) and `from` 1/2/3 from `cores::ask`.
  Clamps to -2..2. Logs at info per thread.
- Security: none. Conflicts: cores.rs only; none with the local branches.
- The maintainer's comment says "Taken behind its switch", but it is not in main yet.
- **Verdict: TAKE-BEHIND-SWITCH.** No cost when unset. Worth an A/B on the 5700X3D (8 cores), where the submit thread competes with 8 translators.

### #378 Fix missing character heads in close-ups
- Excaliburcccc, +122/-6. Files: `pipeline/make.rs`, `shader_cache.rs`, `victory-shader/src/emit/lower.rs`, `emit/mod.rs`.
- Category: visual-fix (#240, missing heads).
- Two changes:
  1. The head blend-shape mapping compute (`61e54e90adccaf6a`) is marked `scene_input` (made early) and, on first use,
     made synchronously (`p.make()`) instead of waiting within the frame budget. Losing that one-shot dispatch
     loses the face for the scene.
  2. For 25 face kernels, identified by BLAKE3 prefix, `VICTORY_LDS_BOUNDS` is turned off for that translation only,
     through a thread-local scope. These kernels address shared memory past their header's size.
- Evidence: player retest on an RTX 5080 16 GB, Series X 1.0.2.1, 1440p DLSS Quality: face, ear, beard and hair correct;
  26/26 PSOs created. Credits a Protonida commit and a VIctory-Neo commit.
- Default: on, no switch. The sync make can stall the frame once if the early queueing has not finished. The
  translator fingerprint (build.rs hashes the sources) invalidates the cached face kernels, so the change takes effect.
- Risk: hardcoded hashes for one title build (as the code base does elsewhere). With LDS bounds off, out-of-range LDS
  accesses on those kernels are undefined on the host (that was the behaviour before `LDS_BOUNDS`). Tests: a scoping unit
  test, a hash-order test, and an ignored hardware test.
- Conflicts: `shader_cache::host_shader` (#402, #406), `make.rs` (#396, #397), `lower.rs` (#381).
- **Verdict: MAYBE (needs game testing).** High value: missing or pixelated faces are a listed known issue. Check that the opening couch scene shows the head on the 4070.

### #379 perf(gpu): opt-in differential uploads for unwatched buffers
- hatefulpineapple, +248/0. Files: `host.rs`, `shadow.rs`, new `shadow/unwatched.rs`.
- Category: perf. With `VICTORY_UNWATCHED_DIFF=1`, unwatched shadows of exactly 16 or 64 MiB, once a full immutable upload
  has set a baseline, are compared page by page and only the changed 4 KiB runs are uploaded (at most 32 runs per 512 KiB
  chunk, else the whole chunk).
- Evidence: a capture on an RTX 5070 Ti showed 24 whole-buffer compares where all 245,760 pages matched. **No frame-time or
  CPU-time result.** It scans 80 MiB on the CPU each time, which may cost more than the upload saves. A log line reports this.
- Default: off.
- Code: careful. The baseline is excluded for anything GPU-written or pending, and kept under the merge lock. Two
  unit tests. CI flake noted by the author (a WARP test crash on the runner).
- Conflicts: host.rs card path (~5299, ~5511) and `Shadow` fields, the same region as `perf/card-small-buffers`.
- **Verdict: TAKE-BEHIND-SWITCH.** Low risk. Measure the `unwatched differential refresh per frame` ms against the MiB skipped.

### #380 build-launcher: pass the layer's flags whole when a path holds a space
- erdemcisse, +6/-2. File: `scripts/build-launcher.ps1`.
- Category: tooling. Replaces `RUSTFLAGS` with `CARGO_ENCODED_RUSTFLAGS` (U+001F separators) so `--remap-path-prefix` with
  a space survives. Verified with a stub cargo and a real rustc probe.
- Security: build script change, benign (same three flags). Relevance: your user profile and checkout have no spaces.
- **Verdict: TAKE.** Correct and harmless; low value for you.

### #381 Lower v_bfe_* and integer min/max/med3 to native DXIL intrinsics
- HDFreitas, +19/-25. File: `victory-shader/src/emit/lower.rs`.
- Category: perf (GPU). `v_bfe_u32/i32` becomes `dx.op.tertiary.i32` Ubfe(52)/Ibfe(51) with operands `[width, offset, value]`;
  `v_min/max_[iu]32`, `min3/max3/med3` become `binary.i32` IMax(37)/IMin(38)/UMax(39)/UMin(40).
- Correctness check:
  - Opcodes and operand order are right. The code base already emits op 39/40 this way.
  - The old code masked the width to 5 bits for v_bfe, so DXIL's own `&31` semantics match. Width 0 gives 0. When offset+width
    exceeds 32, DXIL gives a plain shift, which equals RDNA's result for both signs.
  - `s_bfe` (7-bit width) still uses the old path. The existing `valu_tests` (`bfe_signed_and_unsigned_match_rdna2`,
    `v_min3_max3_med3_integer_forms_match_rdna2`) cover it, and the author ran them on an RTX 3060.
- Evidence: i9-9900K + **RTX 3060 12 GB**, Series S 1080p DLSS Perf: GPU wait 14-20 to 4-6 ms, 59-60 to 50.5-53 ms frames.
  The size of the claim is surprising for integer ops. The v0.8.2 float-op change (same idea) did show this order of
  gain near the memory limit, so it is plausible.
- Default: on for every vendor, with no switch (unlike `VICTORY_HOST_FLOAT`). The shader cache is retranslated once.
- **Verdict: MAYBE (needs game testing).** Probably correct and likely a win on NVIDIA. I would add a switch (as `HOST_FLOAT`) before taking it.

### #382 feat(gpu): reclaim idle allocations and audit memory usage
- hatefulpineapple, +1468/-117. 13 files: `inplace.rs`, `memory.rs`, new `memory_audit.rs` (487), `pool.rs`, `resource.rs`,
  `shadow.rs`, `texture.rs`, `tiles.rs`, `upload.rs`, `watch.rs`, `host.rs`, `lib.rs`, README.
- Category: a mix of perf, memory and tooling. Contents:
  - Mip reclaim (`VICTORY_MIP_RECLAIM=1`, opt-in): unmaps tiles of hidden mips under VRAM pressure.
  - Memory audit (`VICTORY_MEMORY_AUDIT=1`, opt-in).
  - **Always on:**
    - Upload arenas are decommitted when idle under RAM pressure (`upload::trim_idle`, `VirtualFree MEM_DECOMMIT`, recommit on take).
    - `pool::give_back_with` now destroys the texture if `SetPrivateDataInterface` fails, instead of leaking the piece.
    - `memory::Memory` and `shadow::by_address` take ownership of a `Reservation` (released on drop).
    - Texture refresh uses a new `watch::writes_since`.
- Evidence: "25 checks passed incl. WARP mip restore". The body is two lines: no hardware, no gameplay, no memory numbers.
- Risk: high. It is a multi-purpose PR that changes default paths in upload/pool/watch/texture with no measured
  benefit. Decommitting write-watched arenas interacts with the directory-by-address (the arena must keep its address,
  which it does by keeping the reservation).
- Conflicts: watch.rs (#296, #395, #291), `by_address` (#333), shadow.rs (`perf/card-small-buffers`), host.rs `sweep()`.
- **Verdict: SKIP.** Ask for it to be split. `writes_since` alone may be worth comparing with #296.

### #383 Present on its own thread; Streamline's over-budget warning is not a failure
- AVD-appezhax, +200/-22. Files: `host.rs`, new `host/present_aside.rs`, `streamline.rs`, `streamline/abi.rs`.
- Category:
  1. Correctness fix: `eWarnOutOfVRAM` (39) counts as success (`abi::ok`) for DLSS evaluate, set options/constants/tags, and
     DLSS-G get state/set options.
  2. Perf: `VICTORY_PRESENT_ASIDE=1` (off) hands `Present` to a `victory-present` thread. The sender and `wait_sent` wait for
     it, so queue order is kept.
- Evidence: RTX 5070 12 GB, 1440p, DLSS Balanced, FG 4x.
  1. Before the fix, one over-budget moment stopped DLSS for the rest of the run (598 upscalings, then none for 6 min), and
     FG-off was re-asked 5,195 times.
  2. Frame median 55-65 to 40-50 ms with FG 4x.
- Relevance: **high for part 1** on a 12 GB 4070 near its budget (the README tested setup uses 11.7 GB). Part 2 matters
  mainly with frame generation pacing.
- Default: part 1 on, part 2 off.
- Code: careful. Present-aside holds the textures until the call returns and resets tearing on refusal; one unit test.
  Part 1 is small and well argued (Streamline records first, then warns).
- Conflicts: `wait_sent()`/`sender()` in host.rs are the same machinery `perf/split-preparing-thread` extends. Also
  streamline.rs (#394, #398, #406).
- **Verdict: TAKE (part 1), TAKE-BEHIND-SWITCH (part 2).** Part 1 could be taken alone if part 2 conflicts with the split branch.

### #384 Use one DXGI sample for VRAM budget diagnostics
- Excaliburcccc, +27/-35. Files: `copystat.rs`, `host.rs`.
- Category: tooling/diagnostics. `video_memory()` and the budget-change log share one query pair. 2 DXGI calls per event instead of 4.
- Evidence: RTX 5080. Before, 611 of 1,420 paired reports disagreed (by up to 1,298 MiB); after, 1,500/1,500 matched.
- Default: log content only. `video_memory_groups` becomes private and returns raw structs; check for other callers on merge.
- **Verdict: TAKE.** Small and correct; makes memory logs trustworthy.

### #386 Patch immediate-form SSE4a (insertq/extrq) in-place on Intel CPUs
- HDFreitas, +200/-15. File: `victory-loader/src/console_insn.rs`.
- Category: perf, Intel only. On the first illegal-instruction fault it patches a `jmp rel32` to a native stub. It also
  turns `STUBS` into a multi-page pool (shared with the clzero path).
- Evidence: i9-9900K, 524,288 faults in 6 minutes down to 1.
- Relevance: **none.** The Zen 3 5700X3D runs SSE4a natively, so the path never triggers. It still rewrites the shared
  stub pool the clzero patching uses (if clzero ever faults).
- **Verdict: SKIP** (irrelevant for AMD; harmless if taken by upstream).

### #387 Speed up compute shader name searches with a reusable byte finder
- Excaliburcccc, +6/-6. Files: `Cargo.lock`, `victory-gpu/Cargo.toml` (memchr, already a pinned workspace dep), `ambient.rs`.
- Category: perf (startup/pipeline scan). Equivalent results (the prefix `CS_` cannot overlap itself).
- Evidence: 2,734 shaders, 88,579 pipeline entries, identical classification; median scan 139.75 to 14.81 ms. Approved by
  erdemcisse after a build and test run.
- Note: the Cargo.lock change refingerprints the shader cache once (retranslation on update).
- **Verdict: TAKE.**

### #388 Compile card compare shaders as cs_5_0 with explicit root signatures
- kwaadrat, +97/-43. Files: `host.rs`, `indirect.rs`.
- Category: correctness fix for **Wine/Proton** (d3dcompiler_47 fails `cs_5_1` + `[RootSignature]`), which disables card copies there.
- Evidence: RTX 3060 under Proton.
- Relevance: none on Windows. It changes the working Windows path: a root signature 1.1 built in Rust with default
  root-descriptor flags, and `Load4` split into 4 `Load`s. Probably fine, but untested on Windows hardware.
- **Verdict: SKIP** (no gain on your PC; nonzero risk in the hot card-compare path).

### #389 Correct receiver depth for ambient and reflection fallbacks
- johnbernathal8, +330/-18. Files: `ambient.rs`, `draw.rs`.
- Category: visual fix to the no-ray-tracing stand-in.
  - Diffuse: depth is rebuilt from the submitted camera projection (CBV at b1) instead of a fixed 0.1 near plane; the
    observed 0.05 doubled distances.
  - Reflection: linear R32 receiver depth is picked through a strict interface check.
- Evidence: 11 synthetic tests, including GPU readback. The author says "Full workspace CI and gameplay validation ...
  remain outstanding." No screenshots.
- Default: on (falls back to the old path when validation fails). Changes lighting look (dark areas, reflection blur).
- Conflicts: #368 (reflection stand-in depth, other slice), #387 (ambient.rs), and the latest local commits on ray-tracing notes.
- **Verdict: MAYBE (needs game testing).** Compare night/indoor scenes and the launcher's "Dark areas" setting.

### #390 GameInput: Sony pad rumble through a write handle of its own
- hatefulpineapple, +84/-19. File: `victory-hle/src/modules/gameinput/hid.rs`.
- Category: input fix. A second handle opened for writing, reports padded to `OutputReportByteLength` with the BT CRC kept,
  `WriteFile` instead of `HidD_SetOutputReport`.
- Evidence: 14/14 report-logic tests (on macOS); a Windows package passed the 196-test victory-hle suite. No explicit
  statement that rumble was felt on hardware.
- Relevance: only with a DS4 or DualSense.
- **Verdict: MAYBE.** Take it if you use a Sony pad and can feel-test rumble over USB and BT.

### #394 Route DLSS-only presents through Streamline by default
- Excaliburcccc, +24/-23. Files: `host.rs`, `streamline.rs`, `docs/dlss.md`.
- Category: correctness fix. With DLSS on and FG off, the swap chain becomes Streamline's proxy by default, so Streamline's
  common plugin collects retired resources. `VICTORY_STREAMLINE_PRESENT=0` restores the native swap chain.
- Evidence: RTX 5080, three runs, the missing-Present error gone. A longer run hit code 39 after ~4 min, which #383 handles.
- Relevance: **your default setup** (DLSS Quality, FG off). Possible VRAM leak fix over long sessions.
- Dependency: **merge after #383** (code 39); otherwise the proxy path counts warnings as DLSS failures.
- **Verdict: MAYBE (after #383; test a long session).**

### #395 Allow a smaller write-watch gap for submission-wide queries
- Fernando-Laydner, +35/-2. File: `watch.rs`.
- Category: perf. `VICTORY_SMALL_SUBMIT_GAP=1` sets the `ask_once` merge gap to 512 KiB (8 MiB otherwise). Includes a
  regression test that writes inside a skipped gap.
- Evidence: RTX 4050 Laptop 6 GB, i7-13620H. Series S prologue 11.31 to 13.02 fps, frames over 150 ms 4.7% to 2.3%;
  one 44 s run per setting, on a custom fork.
- Default: off. Conflicts: watch.rs (#382, #291, #296).
- **Verdict: TAKE-BEHIND-SWITCH.** Cheap to A/B on the submitting-thread line.

### #396 Logs: drop reasons and card memory by holder, in release
- AVD-appezhax, +80/-38. Files: `draw.rs`, `host.rs`, `pipeline.rs`, `pipeline/make.rs`, `shadow.rs`.
- Category: tooling. Every 5 s, the top 12 drop reasons; every minute, VRAM by holder.
- Cost: `note_why` now runs in release for every dropped draw: a String format (hashes) and a global mutex HashMap
  insert. That is cheap normally, but can be thousands per frame on a first run while pipelines compile.
- Conflicts: `shadow::card_stats` area (`perf/card-small-buffers`), make.rs (#378, #397).
- **Verdict: TAKE.** Good diagnostics for the 12 GB growth issue. Watch the first-run cost.

### #397 Pipelines: wait at most 100 ms a frame for new ones, not 500
- AVD-appezhax, +9/-4. Files: `pipeline/make.rs`, `docs/README-fxceless.md`.
- Category: perf (stutter). Evidence: RTX 5070, 25 min; 490 ms to 2.5 s freezes at the first explosions are gone; drops under 1 per frame.
- Default change only. The switch already exists, so set `VICTORY_PIPELINE_WAIT_MS=100` in the launcher's extra
  variables to try it without code. Trade-off: one-shot passes whose pipeline takes longer are lost for good (the
  module doc says so, and #378 exists because of that).
- **Verdict: SKIP (as code); try it through the environment.**

### #398 Card awake: left out while Reflex paces frames (the 14 fps lock)
- AVD-appezhax, +29/-2. Files: `host/awake.rs`, `streamline.rs`.
- Category: correctness fix. With FG, Reflex counts the endless card-awake job as GPU busy and sleeps the CPU. In about
  half of starts that locked the game at 71.4 ms (14 fps).
- Evidence: RTX 5070, DLSS and FG 4x. 1,196/1,275 five-second windows locked before; never in five runs after. A port of VIctory-NVIDIA#1938.
- Relevance: the launcher sets `VICTORY_CARD_AWAKE=1`, so this applies whenever you turn FG on (2x on a 4070).
- Nit: `REFLEX_ON` is set even if `slReflexSetOptions` returned an error.
- **Verdict: TAKE.** Small, with an escape hatch (`=always`).

### #399 descriptor: pack dynamic slot occupancy into a u64 bitset
- Erwanlg0, +389/-48. File: `descriptor/host.rs`.
- Category: perf (CPU, under the per-heap mutex).
- Evidence: a standalone microbenchmark (1.4x to 51x). No in-game numbers.
- Code: dense bit manipulation (`runs_of_ones` doubling trick, masks at the word edges, padding bits set). It has a
  differential test against the `Vec<bool>` reference across word boundaries. A subtle bug would hand out overlapping
  descriptor slots, which shows as visual corruption or a device loss.
- **Verdict: MAYBE.** Probably a small real gain (the free-slot search runs per table). Measure the submitting thread before taking it.

### #402 Shaders: atomic subtractions on group memory are loops on NVIDIA
- AVD-appezhax, +250/0. Files: `apps/victory/src/translate.rs`, `host.rs`, `shader_cache.rs`, `emit/bitcode.rs`, `emit/mod.rs`, `emit/shader.rs`.
- Category: visual fix. NVIDIA's compiler refuses (E_OUTOFMEMORY) a compute pipeline with an LDS `atomicrmw sub`, or an
  add of a negation, so weather particles were never made.
- Implementation: a bitcode pass rewrites those to load + cmpxchg loops and fixes up the phis. The vendor comes from the
  adapter the device is made on (`hardware_adapter`), not `EnumAdapters1(0)`. `VICTORY_ATOMIC_SUB_LOOP=0/1` overrides
  it, and the setting is part of the shader cache key. `atomicrmw` in DXIL is only used for groupshared, so UAV atomics are untouched.
- Evidence: RTX 5070 12 GB; `7f61193d2c0e5f22` made at the first try. Suites run on a Blackwell card. A port of
  VIctory-NVIDIA#1939 / Marvisak#3619. Unit test of the CFG rewrite.
- Relevance: the NVIDIA compiler is shared across generations, so it very likely applies to an RTX 4070.
- **Verdict: TAKE (verify weather particles in game).** Search the log for the refused pipeline before and after.

### #404 perf(card_steps): overlap D3D12 command recording onto background thread
- leixner, +153/-28. Files: `host.rs` (one wait), `host/card_steps.rs`.
- Category: perf (submitting thread).
- What it does: in release builds only (diagnostics keeps the old sync path), the card-steps list's CopyBufferRegion and
  barriers plus `Close()` run as a job on a persistent `victory-card-rec` thread. `Taken::wait_recorded()` runs before the
  handoff/ExecuteCommandLists, in `landed()` and in `Drop`.
- Evidence: **Ryzen 7 5700X + RTX 3070 8 GB** (the same CPU family as yours), Series X at 3440x1440, `WIDE_THREADS=8`, 179
  windows. card_steps p50 5.2 to 3.3 ms; submitting thread p50 41.5 to 37.0 ms, p99 74.3 to 63.8 ms.
- Concerns:
  - **No switch**, and it is on by default in release, so it cannot be A/B-tested without a rebuild. It also cannot be
    measured in diagnostics builds, where it is compiled out.
  - It sets `left_open[0]` and calls the raw `Close()` instead of `HostList::close()`. That skips `flush_indirect`,
    `twins_to_depth`, `textures_back`, `batches_common`, `card_budget_out` and `take_coming`. These are probably no-ops for
    a copies-only list, but nothing checks that.
  - It clones (AddRef/Release) every source/destination `ID3D12Resource` per submission (thousands).
  - The SAFETY comment ("command lists are free-threaded") overstates it: recording is safe only while one thread at a
    time records, which holds here because nothing else touches `own.list.list` until the wait.
  - `fail()` is called from the helper thread.
- Comparison with the local branch (`perf/split-preparing-thread`, `VICTORY_PREP_SPLIT=1`): that branch moves the
  *prelude* recordings to the existing sender (`victory-send`) through the Handoff, behind an off-by-default switch.
  Its doc's "What could follow, 1" proposes exactly #404's change, also done by the sender "as `card_record` already
  is". #404 instead adds a third thread with its own sync and waits for it on the submitting thread before publishing.
  So the submitting thread still blocks if recording is slower than the overlap (fine at a 25-35 ms overlap). The two
  are complementary (different lists). Small textual conflict in host.rs `submit` (#404 at ~7115, the branch at
  7048/7139). Both add load to "other" cores, and on 8 cores with 8 translators plus WIDE threads that load competes (see #374).
- **Verdict: MAYBE.** The idea is proven on a Zen 3 CPU. I would re-implement it behind a switch, either in the
  local branch style (record on the sender via the Handoff) or put #404 behind `VICTORY_CARD_REC=1`, and use `HostList::close()` semantics.

### #406 Shader RAM cache; MFG Unlocker lets an RTX 40 card run 3x frame generation; launcher offers both
- fernandoglatz, +207/-14. Files: `shader_cache.rs`, `streamline.rs`, `launcher/Launcher.cs`. No comments or reviews.
- Category: feature + launcher-UI.
- **MFG Unlocker part, examined in detail:**
  - How it gets an RTX 40 to 3x: it does not do this itself. It `LoadLibraryW`s a third-party `MFGUnlocker.dll` before
    Streamline initialises. The DLL path comes from `VICTORY_MFG_UNLOCKER_DLL`, or, when `VICTORY_FORCE_MFG_RTX40` is set
    and FG is asked for, from `%LOCALAPPDATA%\victory\mfg-unlocker\MFGUnlocker.dll` if that file exists.
  - Once it is loaded (`MFG_LOADED`), foxhound:
    - ignores the card's "DLSS-G not supported" answer: it still logs it, but FG then depends only on Reflex;
    - lifts the frame cap past `num_frames_to_generate_max` (`max = shown.max(most)`);
    - forces 3 frames when `VICTORY_FORCE_MFG_RTX40` is set.
  - With the DLL loaded there is no range check on `VICTORY_FRAMEGEN_FRAMES`, so `=99` asks for 98 generated frames.
  - GPU spoofing: none in the PR. It all comes from the DLL, which wraps NVIDIA's FG. #316 says MFG Unlocker has a "GPU
    name override" that #316 turns off; #406 leaves the DLL's defaults.
  - NVIDIA DLLs: not patched or replaced by the PR.
  - Downloads: none (the user must place the DLL).
  - Signature checks: `verify_signature` for Streamline is unchanged. But an **unsigned, unhashed DLL from a
    user-writable folder is loaded first** and can hook `WinVerifyTrust`, so the Authenticode check of Streamline becomes moot.
- **Launcher defaults are "on" for both new options.** Every launcher start sets `VICTORY_FORCE_MFG_RTX40=1` and
  `VICTORY_SHADER_RAM_CACHE=1`, including on AMD and RTX 50 PCs. The DLL is loaded on any FG start where the file exists.
  The option text is personal ("your 64 GB", "your RTX 40 card"), and a 22 GB VRAM choice is added.
- Shader RAM cache part:
  - **Bug: the preload never hits.** `Cache::path_for` stores files as `<2 hex>/<62 hex>`. The preload keys the map by
    `file_name()` (62 chars), while the lookup uses the full 64-char hex. Startup reads and decodes the whole shader
    cache folder (the PR says 2-4 GB) into RAM for nothing.
  - The in-process fill on miss does work, but it keeps every translated shader in RAM forever.
  - "No heap alloc on hit" is false: `(*Arc::clone(&arc)).clone()` deep-clones the HostShader on every hit.
  - It adds `unsafe from_utf8_unchecked` (sound but unnecessary). No tests.
- Conflicts: #316 (a competing, much safer MFG Unlocker integration: pinned v1.7.2, SHA-256 of zip and DLL, RTX 20/30 by
  PCI ID, signed Streamline required, opt-in, probe in a separate process), streamline.rs (#383, #394, #398),
  shader_cache.rs (#378, #402), Launcher.cs (launcher PRs in other slices).
- **Verdict: SKIP.** It is a security risk as written (unverified DLL injection point, on by default in the launcher), the
  RAM-cache half is broken, and it has no measurements. If 3x FG on the 4070 is wanted, base it on #316's verified
  loading, opt-in only. Expect artifacts and latency at 30 fps base: 3x of 30 is 90, above your 60 Hz monitor.

### #408 The pre-commit hook is executable
- ColorMeBoom, 0/0 (mode 100644 to 100755). File: `.githooks/pre-commit`.
- Category: tooling. Fixes the asset-policy hook being skipped on Linux and macOS. Tested on CachyOS. No effect on Windows.
- **Verdict: TAKE.**

## PRs opened after #412 (checked 2026-12-02)

Read with `gh pr view` and `gh pr diff`; nothing built or run. Upstream released 0.8.3 the same day and closed the
PRs it took. Numbers missing from the list below are issues.

| PR | Title (short) | Author | +/- | State | Verdict | Reason |
|---|---|---|---|---|---|---|
| #418 | Builder library calls skipped when `VICTORY_BVH_BUILDER` is off | wellisrite | +142/-0 | taken upstream (467bbf6) | **Ported** (`VICTORY_BVH_STUB=1`, off; docs/upstream-083.md) | Interposes `XboxBvhBuilder.dll`'s build, copy and rehydrate calls when ray-tracing builds are off (the default): crashes "Failed to allocate upload buffer" on a 12 GB card at scene load (issue #375). Relevant to this PC, but it changes the default path with no switch; port behind one and test a scene load |
| #420 | Sony pads keep their host slots beside XInput controllers | Yoshi-233 | +60/-11 | taken upstream (5904800) | Skip | Matters only with a Sony pad on raw HID; take it if one is used |
| #421 | Sony pad reader takes reports as long as Windows gives them | retroiffy | +109/-7 | taken upstream (4e8ddc3) | Skip | As #420 (Bluetooth DS4 report length) |
| #422 | 3440x1440 without an upscaler: a 0.7 scene | retroiffy | +42/-19 | taken upstream (1d429a6) | Skip | Not this monitor; touches `native_1440p.rs` (a title patch, stock bytes checked) |
| #425 | English and Simplified Chinese localization | H-Bole | +2328/-742 | open | Skip | Rewrites 725 lines of `Launcher.cs` and every user string into `locales/*.json`; adds `serde_json` as a build dependency and a `build.rs` that reads only `locales/` and writes `OUT_DIR`. Nothing unsafe found (no new network, process or DLL code; `get-d3d12.ps1` keeps its signature check), but no use here and it collides with the launcher work |
| #433 | Host retirement in 64 lock-free shards (`VICTORY_LOCK_TRIM`) | Pototoooo | +427/-228 | open | Test first | Moves `retire`/`bury` out of `host.rs` into `host/retire.rs` with per-thread shards and a watermark. Perf claim on the submitting thread, no game numbers; large move of `host.rs`, so wait for upstream's review |
| #434 | Write watch: 64-stripe `VirtualProtect` outside `GUARDS` (`VICTORY_GUARD_SHARDED`, off) | Pototoooo | +921/-123 | open | Test first (low priority) | Reworks the write watch's locking and the vectored exception handler path (epochs, arming bitmap). Opt-in, but the riskiest code in the layer; nothing unsafe beyond Win32 memory calls (an anonymous section in its tests). Wait for upstream |
| #435 | Repeating DLSS/FSR failure and Streamline warnings rate-limited | Pototoooo | +120/-3 | open | Port later (small) | Log-only: 72,224 identical warning lines in a 97-minute session on a 12 GB card. Clear and small, but it does not apply to main (upstream's FSR path in `streamline.rs` is not on main); redo by hand if the log spam shows here |

No security problems in any of them.

## Upstream's rewritten history (2026-12-02)

Upstream rewrote its main (tip 7dbcdcb, 0.8.3); it shares no commit with ours. Our 94c3c5f matches its 390120a,
and 494 commits follow. Their triage, what we already had and what was ported (#418, `PRESSURE_RELATIVE`,
`QUEUE_SNAPSHOT`, the four `THIN_*` switches, `LOCK_TRIM`, `GPU_RO_SKIP`, #367's refresh half as
`REFRESH_MIN`, `CARD_SETS`; all off by default) are in docs/upstream-083.md. PR numbers above still name the same
PRs; upstream commit hashes quoted before the section on PRs opened after #412 may be of the old history.
