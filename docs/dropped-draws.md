# Dropped draws: what "dropped N without a host pipeline" is

Date: 2026-12-02. Evidence: the second play session (`foxhound-20261202-011446.log`, after a full `warm`
of 83,559 pipelines) and the first (`foxhound-20261202-001835.log`, cold), both on the RTX 4070 12 GB with
the launcher's switches. The pipeline book (`known-pipelines.bin`, 88,564 pipelines, 19,102 shaders) was
read offline to see which pipelines hold the shaders that do not translate. Nothing was run with the game.

## Short answer

After the warm-up the frame line said "dropped 200-1,081 without a host pipeline (0 being made)" every 5 s,
and 6,430 in the load frame's window. **Almost all of these are the ray-tracing structure builder's
dispatches, left out on purpose** (`VICTORY_BVH_BUILDER` is off by default). They are compute
dispatches, not draws: nothing they leave out is drawn directly. What they would feed, ray-traced
lighting and shadows, is off anyway. Their reason line said so all along ("dropped N/frame: a stage of
the ray-tracing structure builder, which is off"), but the frame line counted them as "without a host
pipeline".

None of the shaders that do not translate was drawn with in either session. So **the dropped draws do
not explain the missing half of the characters' hair.** See "What else to look at" below.

## The classes, with counts

Per frame, averaged over each 5-second line. In the second session, the drop reasons add up to the frame
line's count exactly: 6,391 + 38 + 1 = 6,430 in the load window.

| Class | Second session (warm) | First session (cold) | What it is | Fixable? |
|---|---|---|---|---|
| Structure-builder stages, builder off | 204-1,080 a frame in play; 6,391 in the load window | 15,806 summed over 54 lines | The BVH builder's compute stages. They run all or none (`pipeline::builder_runs`) | By design. `VICTORY_BVH_BUILDER=1` turns ray tracing on: about 3 fps on this PC (docs/fork-ray-tracing.md, `D:\research\reports\revictory-gpu.md` §5) |
| Ray-tracing hit resolves, left out (indirect) | 527-789 a frame, all of the indirect drops (0-4 others) | 135-813 a frame | About 1,000 hit-resolve programs that shade no hits without a BVH (`make::left_out`, `VICTORY_RT_RESOLVE=1` to make them). They are counted in the "indirect" figure, not "without a host pipeline" | By design |
| `VICTORY_LEAVE_OUT` | 1.0 a frame | 1.0 a frame | The launcher leaves out the decal heap's defragmentation (`02384a60`, `CS_DefragHeap_ComputeRelocations`, 11.85 ms of the card a frame) and the heat-haze pass (`731a3917`, smears with DLSS) | By design (launcher) |
| Being made | 38 a frame in the load window, 11.6 once, else under 1 | 17,646 summed over 30 lines, plus up to 3,600 indirect a frame | Pipelines still compiling. In the second session these are new ones: the title created about 5,000 pipelines the book did not hold yet ("title pipelines written down") | `warm` again after this session: it now knows them |
| Shaders that do not translate | **0** | **0** (one bind of `6b82bc7d`, see below) | See next section | Mostly no need |
| Pipeline-creation methods not implemented (29 warnings) | **0** | **0** | Device methods 0x218 (2,048+ calls) and 0x1c8 (16,384+ calls), all in the first 2 s, before any frame. Per `device.rs`, the title then makes nearly all of them the usual way; no draw went without a pipeline ("no pipeline set" never appears) | No need |

## The shaders that do not translate (prepare.log: 220 of 25,765)

Names come from the containers' own strings. Each failing compute shader sits in exactly one pipeline of
the book; the 17 wave64 plus 5 descriptor programs are the 22 pipelines `warm` found "no host pipeline"
for. That is inferred from the counts. From now on `warm` names them (below).

- **198 "a container without a vertex, pixel, compute or mesh program".** None of them is in any of the
  88,564 pipelines the title created in foxhound's runs. ReVIctory `d9c46a8` identifies 195 of the
  title's as `GS_VoxelizeGeneric` geometry programs (the second half of the console's merged ES+GS stage)
  and translates them as DXIL geometry shaders, about 1,000 lines. **Not ported:** the title does not make
  those pipelines here, so they drop nothing. If a later log shows a pipeline with a `geometry` stage
  in the book, revisit it (ReVIctory report, item 8).
- **17 "no wave32 lowering for this wave64 program".** Those named so far:
  - `6b82bc7d` `CS_CollectTriangles_Meshlets`. Bound once in the first session (frame 8,162); no drop was
    ever counted against it after its translation failed, so it was dispatched at most in the 4.5 s it
    was "being made".
  - `a40ae275` `CS_EmitCounts_Dynamic_Edge`, GPU particles emitted from model edges.
  - Probably also these three, which Leila's patch 0008 lists as refused on its base and as dropped in an
    RTX 2060 SUPER run: `9fe71156` `CS_Emit_Dynamic_Model_Edge`, `3b02415f`
    `CS_BuildProjDecalTrailProjectionBoxInstances` (decal trails) and `6871d6e4`
    `CS_TransmissionVolumetrics` (water). foxhound already widens `926c46ba` and `ae0deeaf` from that
    list.

  None of them was bound in the second session. **Not ported:** Leila 0008 ("paired wave64", about 3,100
  lines in lower.rs, from the DMCA'd VIctory-NVIDIA base; see `D:\research\reports\leila-patches.md`
  item 13) translates 23 such programs. It is a large translator change for programs these sessions never
  ran. Revisit it if the new "dropped by pipeline" line names one of them.
- **5 "a descriptor read only as data".** They are `CS_TraceShadowRays_Full`, `_FullAdaptive`, `_Half`,
  `_Quarter` and `_Eighth`: ray-traced shadows. Without the structure builder they would trace an empty
  structure. Not worth a fix while ray tracing is off.

## What changed (this commit series)

- **The drops by pipeline, every 5 s, in every build.** `pipeline::make::tally` counts each dropped draw
  or dispatch by its pipeline. That covers direct ones (`pipeline::note_drop`), the builder's stages, and
  indirect executions without a host pipeline, which release builds did not attribute before. After the
  reason lines, up to 8 lines read

  `dropped by pipeline 412.3/frame: <shader hashes> (<why>)`

  most first. The frame line now also says how many of all drops were builder stages: "dropped N without
  a host pipeline (B of all the drops stages of the ray-tracing structure builder, which is off; M being
  made)". Its "dropped" count means what it did before.
- **`warm` names the pipelines that get no host pipeline.** After its summary it prints "without a host
  pipeline: stage:hash+..., ..." and writes `warm-refused.txt` beside `warm-done.txt` (fingerprint, key,
  shaders). Before this it printed only the count.
- **`VICTORY_ISA_EXACT=1` (off by default).** Ported from ReVIctory `a892756` and `9c99926`, credited to
  their author (zeex64):
  - `v_cvt_u32_f32`, `v_cvt_i32_f32`, `v_cvt_flr_i32_f32` and `v_cvt_rpi_i32_f32` saturate in the DXIL
    (NaN to 0, past the range to its top, as RDNA2 does). DXIL leaves an out-of-range conversion
    undefined, and the title's culling programs feed `ceil(log2(x))` through it to pick the depth pyramid
    level they read. A wrong level culls things that should show.
  - `s_min_*`/`s_max_*` set SCC to whether src0 was picked.
  - `s_lshl1..4_add_u32` set SCC to the sum's carry out.

  It is part of the shader cache key only while it is on, so caches made without it stay valid.
  `victory shaders` and `warm` need the switch set too, or the first run compiles in play. Tests:
  `exact_float_to_integer_conversions_saturate_to_the_range_top` and
  `exact_scalar_min_and_shift_add_set_scc_as_the_isa` (valu_tests.rs). A/B preset `isa-exact`.
  Unmeasured with the game: compare the picture, especially distant and partly hidden objects.

## What else to look at for the half hair

Not drops, by the evidence above. Candidates for a by-eye A/B, same save and spot:

- `VICTORY_EARLY_DEPTH=1` is on in the launcher. Its own comment (emit/mod.rs) concerns hair: glass
  behind hair used to take the hair's place. A pixel program that discards (alpha-tested hair) and runs
  after an early depth write can leave holes if the console's flags are read wrong for it. Try one run with
  `VICTORY_EARLY_DEPTH=0`.
- `VICTORY_FACE_KERNELS=1` (#378) is on: faces and hair in close-ups.
- `VICTORY_ISA_EXACT=1`, for culling.
- In the second session, textures picked by index were "uploaded again" about 80 times (draw.rs warnings,
  slots 28810-32814). That is the vram agent's area.

The next session's "dropped by pipeline" lines settle whether anything hair-related is ever dropped: the
title's hair passes are `CS_HairTileClassify`, `CS_HairTileArgSetup` and the `..._SampleHairScreenSpace`
shadow-mask programs.
