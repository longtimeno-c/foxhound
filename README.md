# foxhound

A fork of an open-source compatibility layer (see *Credits*) that runs an Xbox Series title
natively on Windows from files **you** supply. foxhound is tuned for **NVIDIA RTX** GPUs: DLSS Super Resolution and
DLSS Frame Generation in place of the title's own upscaling, the Series X profile at a native 2560x1440, and fewer
stalls at scene cuts.

> **This repository contains no game files, code or assets.** You need your own legally obtained copy of the
> title. foxhound is not affiliated with or endorsed by the title's developer or publisher, Microsoft/Xbox,
> NVIDIA or AMD. Official downloads come only from this repository's
> [Releases](https://github.com/readmet3xt-lab/foxhound/releases); bundles elsewhere that include game files are
> not ours. See [What is and is not here](#what-is-and-is-not-here) and [docs/asset-policy.md](docs/asset-policy.md).

## What you need

- **Windows 10 or 11** (x64), a CPU with **AVX2**, **32 GB of RAM**. One thread of foxhound prepares every frame,
  so fast single cores and a large cache matter more than the GPU (see *What frame rate will I get?*).
- **RAM and page file together at least 52 GB.** With 32 GB of RAM, a page file of 20 to 32 GB of a fixed size, on
  any drive with room.
- An **NVIDIA RTX** card for DLSS (RTX 40 or later for Frame Generation, with hardware-accelerated GPU scheduling
  on). Other Direct3D 12 cards with shader model 6.6 and mesh shaders run without DLSS.
- **Your own copy** of the title's supported Xbox Series build, on an **SSD** (it streams while you play).
- Free space: about 10 GB for the build, several GB for foxhound's caches, and about 11 GB on C: for the NVIDIA
  driver's shader cache.

Everything else (tools, NVIDIA's Streamline for DLSS) `scripts\setup.ps1` fetches or checks; see *Install*. The
long version is *Requirements in detail*.

## Install

### With one script

Ready-made release downloads may not exist for this fork, so the surest way is to build it. One script takes a fresh
Windows PC to a working `Foxhound.exe`. In a PowerShell window:

```powershell
git clone https://github.com/readmet3xt-lab/foxhound
cd foxhound
powershell -ExecutionPolicy Bypass -File scripts\setup.ps1
```

(No Git yet? `winget install Git.Git` first, or download the repository's .zip from GitHub and run the last line
in its folder.) The script looks before each step and skips what is already done, so it is safe to run again:

1. installs Git, rustup with the Rust version this repository names, and Visual Studio 2022 Build Tools with the
   C++ workload (winget; accept the UAC prompt). An install whose UAC prompt was declined or timed out leaves files
   that Visual Studio never registered; the script finds that and offers a fresh install into a new folder with
   Microsoft's signed bootstrapper;
2. builds the release folder `target\foxhound-windows-x64` (`scripts\build-launcher.ps1 -Package`, 10-15 minutes
   the first time);
3. asks for your copy's folder (or `-GameDir <folder>`) and tells you whether it is the build foxhound patches;
4. optionally downloads NVIDIA's Streamline SDK for DLSS and Frame Generation, only after you accept NVIDIA's
   licence, checks the zip's SHA-256 and that every DLL is signed by NVIDIA, sets `VICTORY_STREAMLINE_DIR` for
   your user and runs DLSS once on the card;
5. checks the PC and prints the exact fix for anything amiss, changing nothing: AVX2, RAM + page file of at least
   52 GB, hardware-accelerated GPU scheduling, the NVIDIA driver, free space on the game, cache and system drives;
6. offers a desktop shortcut and to start the game, then lists what was done and what still needs you.

`-Check` (or `-WhatIf`) only reports. `-Yes` answers every question with yes, except NVIDIA's licence
(`-AcceptNvidiaLicense`) and starting the game (`-Play`). `Get-Help .\scripts\setup.ps1 -Full` lists the rest.

### From a release download

Ready-made downloads may not exist; if the [Releases](https://github.com/readmet3xt-lab/foxhound/releases) page
has one, this needs no tools and no build, only your own copy of the title and about 10 minutes:

1. Download `foxhound-windows-x64.zip` from the [latest release](https://github.com/readmet3xt-lab/foxhound/releases)
   and unpack it anywhere. It holds `Foxhound.exe` (the launcher), `victory.exe` (the layer), a README and the
   licence. Nothing of the title and nothing of NVIDIA's is in it.
2. Start `Foxhound.exe`. Windows may warn about an unknown publisher (the programs are not signed): "More info",
   then "Run anyway". The release notes give each file's SHA-256, and you can build both programs yourself
   (below).

Then go on with *First launch*.

### By hand

You need about 30 minutes and 10 GB of free disk space. `scripts\setup.ps1` (above) does these steps for you;
here they are by hand.

1. **Install the tools** (once). In a PowerShell window:

   ```powershell
   winget install Git.Git
   winget install Rustlang.Rustup
   winget install Microsoft.VisualStudio.2022.BuildTools --override "--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --passive"
   ```

   Close the window and open a new one, so that `git` and `cargo` are found.

2. **Get foxhound and build the release folder** (10-15 minutes the first time):

   ```powershell
   git clone https://github.com/readmet3xt-lab/foxhound
   cd foxhound
   .\scripts\build-launcher.ps1 -Package
   ```

   If PowerShell answers that running scripts is disabled, allow your own scripts once with
   `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` and start again. The folder
   `target\foxhound-windows-x64` is what the release's .zip holds: start `Foxhound.exe` in it.

Without the launcher: `cargo build --release --locked -p victory`, then `scripts\play-foxhound.ps1 -Exe <your
copy's folder or .exe>` (see *Run*).

## First launch

1. Start `Foxhound.exe`. The first start asks once for **the folder that holds your copy of the title**
   (the folder with its `.exe`; the folder above it is found too) and puts a shortcut "Foxhound" on the desktop.
2. Choose your settings and press **Play**:

   | Setting | Choices |
   |---|---|
   | Resolution | 1080p class (Series S profile: lightest), 1440p (Series X profile, the tested one), 3440x1440 ultrawide (Series X profile, one display), 4K (Series X profile) |
   | DLSS | Off, DLAA, Quality, Balanced, Performance (NVIDIA; needs the Streamline folder, see *Set up*) |
   | Frame Generation | Off / On (RTX 40 or later, with DLSS) |
   | Display | Fullscreen (borderless), borderless window, window with a title bar |
   | VRAM limit | Auto (what Windows reports for your card), 6 to 24 GB |
   | Texture loading | Auto, all detail loaded (12 GB or more), detail on demand (less VRAM, can blur) |
   | Dark areas | how much of the indirect-light estimate is used (ray tracing is off) |
   | Frame rate | 30 fps (the title's own), 40, 60 (see *What frame rate will I get?*) |
   | Pipeline wait | up to 500 ms a frame (default) or 100 ms for pipelines still compiling in play: shorter hitches, a draw can show a frame or a few late; untested (`VICTORY_PIPELINE_WAIT_MS`) |
   | Process priority, Log, further switches | as named |
   | Layer build | Release, or Diagnostics if you built `victory-diag.exe` and put it beside the launcher: F2 then saves the frame being drawn for a bug hunt |

   **DLSS and Frame Generation are greyed out** until the launcher knows where NVIDIA's Streamline SDK is.
   NVIDIA's licence does not let us ship it, so it is downloaded once from NVIDIA: in the launcher window press
   **Download from NVIDIA...** in the **Streamline folder** row, read NVIDIA's licence (linked there), tick
   "I accept NVIDIA's licence" and press Download. The launcher fetches `streamline-sdk-v2.14.16.zip` (about
   280 MB) from NVIDIA's GitHub release, with a progress bar and Cancel, checks that its SHA-256 is the release's
   (starts with `32041e51db0c`) and that every DLL in its `bin\x64` is validly signed by NVIDIA Corporation, then
   unpacks it to `%LOCALAPPDATA%\foxhound\streamline-sdk-v2.14.16` and sets the folder. On any failure the
   partial files are deleted, and nothing downloaded is run. That button is the only time the launcher goes
   online. If you have the SDK already, press **Change...** and choose its folder (or its `bin\x64`, which holds
   `sl.interposer.dll`). A folder named `streamline` beside `Foxhound.exe` is found without asking. No other
   DLL is needed.

   Before the game starts, **Play** goes through a checklist of this PC and shows anything amiss in one
   window, each with what it means for playing and its fix, and says whether the game can be started anyway: AVX2, Microsoft's C++ runtime, free space on the game, cache and system drives, hardware-accelerated
   GPU scheduling (for Frame Generation), the graphics driver's age, the page file (RAM and page file at least
   52 GB, and whether it has a fixed size) and the RAM free now, naming the big programs to close (browsers,
   Discord, a Rust build). **Check this PC** (top right) shows the whole list at any time. **Fix page file...**
   appears when the page file is too small (Troubleshooting 1). **Safe settings**
   puts every list back to its tested choice and clears the further switches, after copying `launcher.ini` to
   `launcher-<time>.ini.bak` beside it. `launcher.ini` may be edited while the launcher is open (by hand or by
   `scripts/ab-test.ps1`): Play reads the edit, uses it, says so in the status line and the run's log, and keeps
   it when the launcher writes the file.

3. Behind a loading screen the launcher translates the title's shaders (2 to 5 minutes, once per version of
   foxhound) and compiles the pipelines earlier runs asked for (seconds; minutes after an update of foxhound or
   of the graphics driver). Then the game starts. The screen's picture is yours if you choose one ("Loading
   picture"; PNG, JPEG or BMP), else the splash picture in your own game folder, read from there each time and
   never copied, else one foxhound draws. It can be dragged and minimised; its motion follows Windows' "Animation
   effects" setting. `scripts	est-launcher.ps1 -ShowLoading` plays it through without the game.
4. While playing, **F1** opens the settings. Each one says whether it takes effect "at once" or "after restart";
   "Restart the game" and "Quit the game" are in the same menu.
5. **Chapters** (bottom row) plays a chapter from your own library of saves: put a chapter's whole save folders
   (`SARC00NN~<hash>`) into a folder of its own under `%LOCALAPPDATA%\foxhound\chapters` ("Open chapters folder"),
   optionally with a `chapter.txt` (`name = ...`, `order = 2`). "Play this chapter" backs up the separate
   **Chapters** profile's saves to `%LOCALAPPDATA%\foxhound\save-backups`, copies the chapter in, checks it, and
   starts the game on that profile; load it from the game's own load menu. Profiles 1-4 are never touched. Not
   tried with the game yet ([docs/esc-menu.md](docs/esc-menu.md), "The chapter library").

What to expect, once:

- **Shader translation**, 2 to 5 minutes behind the launcher's loading screen, once per version of foxhound.
- **The pipeline warm-up.** The launcher compiles the pipelines earlier runs asked for. The first full one is about
  10 to 30 minutes (83,559 pipelines, about 11 GB of NVIDIA's shader cache on C:); the launcher's "Pipeline
  warm-up" setting limits it, Skip starts the game with what is made, and later starts go on where it stopped
  ([docs/boot.md](docs/boot.md)).
- **The splash and menus.** The title's own front end shows a splash of about 52 s (the same length every boot),
  loads its front-end data, then waits in its menus. That is not foxhound hanging ([docs/splash.md](docs/splash.md)).
- **A dark screen at a few frames a second** on the very first boot, about 2.5 minutes here, while the graphics
  driver compiles pipelines.

**The very first run is slow, once.** A scene shown for the first time on your PC compiles its pipelines while
you play: for about a minute each the picture runs at a few frames a second and objects (faces too) are missing.
Every pipeline is written down; from the second start on the launcher compiles them all on the loading screen.
The list cannot be shipped: it is made from your copy of the title.

## Playing tips

From playing on a 32 GB PC:

- **Leave RAM free.** The game process holds about 25–27 GB. Close browsers, Discord, and compilers or other big
  programs before you play. With under about 1 GB of RAM free, Windows pages the game's memory out. Buildings
  then vanish, textures stay blurry or flicker, and the frame rate drops by about a fifth; that was measured with
  0.85 GB free against 5 GB free.
- **Quit with Alt+F4, F1 → Quit, or the launcher's "Stop the game".** These save the pipeline list. Ending the
  process from Task Manager loses most of it, and the next start compiles again.
- **DLSS Performance** stops the card from running short of VRAM on 12 GB; Balanced looks sharper. Choose by eye.

## Logs and saves

- **Logs:** the launcher's and the game's, `%LOCALAPPDATA%\foxhound\logs` (launcher: "Logs"); the layer's own when
  started without the launcher, `%LOCALAPPDATA%\victory\logs`. Attach the newest one to a bug report.
- **Settings:** `%LOCALAPPDATA%\foxhound\launcher.ini`. **Caches** (translated shaders, pipeline lists):
  `%LOCALAPPDATA%\victory\cache`, or the launcher's "Cache folder".
- **Saves** are in `%LOCALAPPDATA%\victory\data\<title id>\saves\`, and launcher Profile 2 keeps its own in
  `data-profile2`. Back the folder up before you try anything. A save is encrypted and must be copied whole, never
  edited. It isn't tied to a user: every install files saves under the same user id, so a whole container folder
  (`SARC00NN~<hash>`) from the same game build can be copied into Profile 2's matching folder and loaded from the
  game's own menu.

## Troubleshooting

1. **"Failed to allocate ..." and the game stops**, often as the world loads: Windows ran out of committed memory.
   Make RAM and page file together at least 52 GB: in the launcher press **Check this PC**, then **Fix page
   file...**, and restart Windows. By hand: Start, type "View advanced system settings", Performance: Settings,
   Advanced, Virtual memory: Change; untick "Automatically manage", then a custom size on a drive with room,
   24,576 to 32,768 MB with 32 GB of RAM (20,480 MB is the least); restart Windows.

   **What the warning "Page file" means.** The launcher and `scripts\setup.ps1 -Check` warn when RAM and page file
   (disk space Windows uses as extra memory) come to less than 52 GB. It is a Windows setting, not a mistake in
   Foxhound's setup, and the game can still be started. The test PC used up to 49 GB while playing: 1 to 3 GB under
   the line may run fine, further under it the game will probably close with "Failed to allocate".

   **Fix page file...** first shows the drive, the sizes now and after, and how to undo it; nothing changes before
   you agree there and in Windows' own administrator prompt (for its "Registry Console Tool", which writes this one
   setting). It picks a fixed size, 32 GB on a 32 GB PC, on an internal drive that keeps room for the caches, and
   leaves other drives' page files alone. The settings before are saved as
   `%LOCALAPPDATA%\foxhound\page-file-before-<time>.txt` with the steps to go back. The change counts after you
   choose **Restart** (Shut down may not apply it); until then the check says that it waits for a restart.
2. **DLSS and Frame Generation are greyed out:** the launcher does not know where NVIDIA's Streamline SDK is. Run
   `scripts\setup.ps1 -SkipBuild` or press **Download from NVIDIA...** in the launcher (both download and check it
   after you accept NVIDIA's licence), or point the
   launcher's **Streamline folder** row at the unpacked `bin\x64`. Frame Generation also needs an RTX 40 or later and
   hardware-accelerated GPU scheduling. `victory.exe upscaler-check --device` tests DLSS without the game.
3. **Buildings vanish, textures stay blurry, the frame rate drops by a fifth after a while:** too little RAM free,
   so Windows pages the game out. Close browsers, Discord, compilers and other big programs; keep a few GB free.
4. **Textures pop in and every new place stutters:** the first visit to a scene compiles its pipelines and
   streams its textures. It is once per scene: judge the second start. Leave the pipeline warm-up to finish, quit
   with Alt+F4 or F1 → Quit so the list is saved, and keep the game on an SSD. On a 12 GB card DLSS Performance
   leaves more VRAM for textures.
5. **A black or dark screen on the first boot:** the graphics driver is compiling pipelines (a few minutes the very
   first time), then the title's splash and menus follow. Wait; ending it from Task Manager loses the pipeline
   list, and the next start compiles again.

More in *Questions people asked*. If it is still wrong, open an issue with the newest log (see *Logs and saves*).

## For developers

What follows is for people who build, measure or change foxhound: the state of the work, the questions players
asked, the build without the launcher, and every switch.

### Where it stands

Tested on one PC: Windows 11, Ryzen 7 7800X3D, 32 GB RAM, **RTX 4070 SUPER 12 GB**, NVMe SSD; the supported Xbox
Series build of the title, Series X profile, 2560x1440 output, DLSS Quality, no Frame Generation. The
numbers are one scripted run through the launcher from the menu through the first scenes and 20 minutes of
driving (26 minutes in all), the window's frame time read once a second, with every pipeline compiled before
the run (a second start, not a first). 30 fps (33.3 ms) is the title's own limit.

| | Measured (2026-11-28) |
|---|---|
| 20 minutes of driving | median 33.3 ms, mean 34.4 ms; 97 of 1,175 seconds at 40 ms or more, the worst 50 ms (before this release, minutes 18 to 24: 47 to 51 ms) |
| First cutscenes | median 33.4 ms, mean 36.4 ms; 47 of 256 seconds at 40 ms or more |
| First 40 s of a new game | mean 36.8 ms (pre.1: 171 ms, objects missing, on every start) |
| Start of a scene | its first seconds at 40-55 ms while it streams in; the first scene's first second up to 0.4 s a frame |
| Heavier scenes later on | one played session: four minutes at 16 to 21 fps with 8,000 draws a frame (before this release) |
| Memory | flat for 25 minutes: 27 GB committed (keep the page file on), 14 to 21 GB of RAM in use, 11.7 GB of VRAM on the 12 GB card. Before this release: 25 GB growing to 34 GB in 20 minutes |

These are pre.3's. pre.4 was measured in shorter runs only (9 minutes through the launcher, three 7-minute
diagnostics runs): first cutscenes 36.0 ms mean (pre.3: 36.3), the first minute of driving 38.7 ms (40.2),
committed memory about 0.8 GB lower at the same point, no difference in the pictures. pre.5 was tested in
short runs (6 to 10 minutes): no change in frame time on the Series X profile; on the Series S profile with a 6 GB
limit, DLSS Quality and Frame Generation, median 27.9 fps with dips to 16 to 22 in the heaviest early shots.
v0.8 (the release after 0.2.0-pre.5) was tested in 80-second runs from the same early point (Series X, DLSS Quality), with a new line
that logs every frame's time: before the first scene cut every frame at 33.3 ms (p95 under 34 ms); from the cut on,
150 of 2,487 frames over 50 ms and 18 over 100 ms, the cut itself one frame of 3.3 s. Frame time over the whole
run matched pre.5's within the runs' scatter.

DLSS mode against cutscene frame time (same run, before the last fix; gameplay is 33.3 ms in all three):

| Mode | Mean | Seconds at 40 ms or more (of 256) |
|---|---|---|
| Quality | 36.8 ms | 61 |
| Balanced | 36.5 ms | 39 |
| Performance | 35.3 ms | 32 |

**It is not a stable 30 fps yet.** Where the frame rate falls, the card is idle a third of the time: one thread
of the layer (it prepares and submits every frame's work) is the limit, and in heavy scenes most of its time
goes to copying the title's changed buffers (17 to 25 ms a frame at 8,000 draws). That is the work ahead; 60 fps
needs the same thread at half of what it costs in the lightest gameplay today (26 ms).

What is known to be wrong:

- **No ray tracing.** The title traces its indirect light, reflections and lamp shadows in its own compute
  shaders. They are off (`VICTORY_BVH_BUILDER=1` turns them on: about 3 fps and a broken picture today). An
  estimate stands in for indirect light and for reflections on opaque surfaces and glass: rooms are lit,
  reflections are blurry, dark places can be too dark (launcher: "Dark areas"). **Water reflects the sky only**,
  not the objects on or above it.
- **First run:** every scene compiles its pipelines the first time it is shown on your PC: for about a minute the
  picture runs at a few frames a second and objects, faces among them, are missing. Once per scene. After an
  update of foxhound or of the graphics driver, or from a new folder, the driver compiles them all again on the
  loading screen (16 minutes for 88,604 pipelines here; "Skip" starts the game without waiting).
- **Start of a new game:** the picture stands still for 1 to 2 s at the first 3D picture (4 s before this
  release), a few frames of another scene show after it, and the first shot is too dark for about 4 s.
- **Reported, not reproduced here:** an all-white picture with only the HUD at 10 fps, and a bright white glare
  at night (both may have been the memory leak fixed below; tell us if they still show); objects that show or
  vanish for an instant; pixelated faces in some cutscenes; black patches on water around floating objects
  (first public build).
- **Small in-world screens are black or very dark** where the title shows a video on them in bright scenes
  (players report them working in other scenes). Traced in a captured frame: the screen's draw samples the right
  picture, and the brightness the title itself gives it (video x the material's 1.0 x the object's 2.0) reaches
  the lighting unchanged, but it is about 70 times weaker than the light around it in that bright place, so the
  glass's reflection covers it. Which input differs from the console is not found yet.
- **Left out:** the heat-haze / in-scattering pass (it smears blocks of pixels, also on water) and the decal
  heap's defragmentation (5.6 ms of GPU a frame). `VICTORY_LEAVE_OUT` names them.
- **Frame rate:** see above. The launcher's 40 and 60 fps settings tell the title to run faster; the layer does
  not reach them. DLSS Frame Generation shows twice the frames the title renders.
- **Reported in play past the first scenes:** water's surface texture too soft; flicker at the draw distance;
  objects that load only when near (with under 3 GB of RAM free the layer throttles its texture prefetch: close
  other programs).
- Nothing past the first scenes is tested by us. Frame-generation tools that work on the window from outside
  (Lossless Scaling) see uneven frame times and look unstable.

Still open: black patches on some ground and building walls; 8 GB cards run short of memory (see issue #68);
in dense places the frame rate still drops into the mid 20s on the test PC.

What changed in each release, and what was fixed since the first public build: [docs/changes.md](docs/changes.md).

### Questions people asked

**Is ray tracing on or off?** Off. The title does its ray tracing (indirect light, reflections, lamp shadows) in
its own compute shaders, which this layer cannot run fast enough yet. An estimate stands in for indirect light and
for reflections on opaque surfaces and glass. Water reflects the sky only; it does not mirror objects yet.

**Is DLSS on?** With Streamline set up, DLSS Super Resolution (Balanced by default) replaces the title's own upscaler by
default; the launcher has the other modes (Balanced and Performance take load off the card: fewer slow seconds
in cutscenes, see the table above). Frame Generation is off unless you turn it on. DLSS gets the title's own
motion vectors and depth: the layer answers the title's FidelityFX upscaler call with DLSS.

**I built the shaders and it still stutters at every new scene.** Two causes, both fixed in the launcher now.
(1) A translation is only found again by a run with the same switches; the older instructions translated with
other switches than the launcher sets, so the run translated everything again while playing. (2) The GPU driver
compiles a pipeline the first time it is drawn; the launcher now compiles every pipeline earlier sessions used
before the game starts. A scene you enter for the first time ever can still stutter once.

**It gets smoother after a few launches. Why?** That is (2) above: each session writes down the pipelines it
needed, and the next start compiles them ahead.

**Can it do 60 fps?** Not yet as rendered frames: the layer needs 26 ms a frame in the lightest gameplay. What
works today is DLSS Frame Generation (launcher: on), which shows 60 from 30 rendered, with NVIDIA Reflex on. The
launcher's 40 and 60 fps settings change what the title asks for; they help only where the layer is faster than
33 ms.

**The game looks like slow motion.** The title advances its world by a fixed step per frame and expects 30 frames
a second. Below 30 fps everything, sound aside, runs slower than real time.

**What frame rate will I get?** One CPU thread of the layer limits the frame rate in most scenes, so a CPU with
fast cores and a large cache matters more than the GPU. Reports from the first public build (not measured by us):

| GPU | CPU | RAM | Reported |
|---|---|---|---|
| RTX 4070 Ti | Ryzen 7 9800X3D | 48 GB | "nice frames", playable |
| RTX 4070 SUPER | Ryzen 7 7800X3D | 32 GB | 30 fps (this is the PC it is tuned on) |
| RTX 4070 SUPER | Ryzen 7 5800X3D | 32 GB DDR4 | about 30 fps, frequent stutter |
| RTX 4070 SUPER | Core i5-12600KF | 32 GB DDR4 | 10-15 fps in the first scene, 30 later |
| RTX 4090 | not given | 64 GB | below 30 half of the time, some stutter |
| RTX 3080 12 GB | Ryzen 7 5700X | 32 GB DDR4 | about 15 fps |
| RTX 2080 SUPER | Ryzen 5 2600 | not given | about 12 fps |
| RX 9060 XT 16 GB | Ryzen 5 7500F | 32 GB DDR5 | 10-25 fps |

**I have an AMD card.** It runs, but this fork's choices are made for NVIDIA cards. Try
[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD), which is tuned on AMD cards.

**Does the game save?** Yes. Saves are in `%LOCALAPPDATA%\victory\data` and are kept between builds.

**Is this safe to run?** The release's two programs are built from this source by `scripts\build-launcher.ps1
-Package`; the release notes give their SHA-256, and you can build them yourself and compare what they do. They
are not signed, so Windows SmartScreen warns once. Neither goes online. They read your copy of the title and
write caches, logs and saves under `%LOCALAPPDATA%\victory` and settings and logs under
`%LOCALAPPDATA%\foxhound`; the launcher also makes one desktop shortcut. Nothing else.

**"My antivirus flags Foxhound.exe."** The launcher of 0.2.0-pre.2 was flagged by 3 of 68 engines on
VirusTotal (Symantec ML.Attribute.HighConfidence, Bkav and SecureAge: machine-learning and generic verdicts). It
did things malware also does: it read F1 and F2 while another program was in front, forced its menu to the front,
changed another program's window, made the desktop shortcut through the Windows Script Host and ended processes
with `taskkill`. Since 0.2.0-pre.3 the game's own window handles F1, F2 and its display mode, and the launcher does
none of those things. Neither program is signed (a code-signing certificate costs money every year). The release
lists the SHA-256 of every file, and the source builds both programs with one script, so you can compare.

**"Error: reading ...: Access is denied. (os error 5)".** `victory run` was given a folder where it wanted the
title's `.exe` (Windows answers a read of a folder that way). Since 2026-11-27 a folder is accepted and the
executable in it is used; the launcher asks for the folder only.

**I get 10 to 15 fps on a card like yours.** Three things to check. (1) The first run compiles pipelines while
you play (see *First launch*): judge the second run. (2) The switch set matters: started with plain `victory run`
or another fork's script, most of what makes this fork fast is off. The launcher sets all of it. (3) Under 32 GB
of RAM or under 12 GB of VRAM the Series X profile swaps: choose "1080p class". If it is still slow, open an
issue with the newest file of `%LOCALAPPDATA%\foxhound\logs` (launcher: "Logs").

**Where do I get the title?** From your own console and your own purchase. No game files are here, none are
linked, and requests for them are closed without an answer.

### Requirements in detail

- **Windows 11 or Windows 10** (x64), a CPU with AVX2, 32 GB of RAM or more, an SSD. Windows 10's own Direct3D 12
  lacks the Shader Model 6.6 descriptor heaps that every translated shader uses. There `victory.exe` loads
  Microsoft's newer runtime (the D3D12 Agility SDK) from a `D3D12` folder beside it: `scripts\get-d3d12.ps1 -Dir
  <the folder of victory.exe>` fetches it from nuget.org and keeps it only when Microsoft signed it
  (`build-launcher.ps1 -Package` puts `agility\D3D12` into the release folder). On Windows 10 without it the
  launcher offers to fetch it before the first start; without the folder the program says so and stops. Tested on
  Windows 10 22H2.
- **RAM and page file together at least 52 GB**, or a page file whose size Windows manages (the default). While
  the game runs the test PC commits about 48 GB in all; past Windows' limit the title stops ("Failed to
  allocate ..."). The launcher's checklist warns before Play when the page file is off or too small, and can fix it
  (Troubleshooting 1).
- An NVIDIA GeForce RTX GPU with a recent driver for DLSS (RTX 40 or later for Frame Generation, with
  hardware-accelerated GPU scheduling on). Any Direct3D 12 GPU with shader model 6.6 and mesh shaders runs the
  layer without DLSS.
- **Your own copy** of the title's supported Xbox Series build (its folder).
  Other builds may start, but the image patches (1440p output, FidelityFX path, frame rate) check every byte
  they change and leave a differing build alone.
- [Rust](https://rustup.rs) (the toolchain is pinned in `rust-toolchain.toml`; rustup fetches it), and the
  **Visual Studio Build Tools** with "Desktop development with C++" (MSVC and a Windows SDK).
- For DLSS: NVIDIA's **Streamline SDK** (below). You download it yourself; nothing of NVIDIA's is in this
  repository.

### Build

```powershell
git clone https://github.com/readmet3xt-lab/foxhound
cd foxhound
cargo build --release --locked -p victory
```

The diagnostics build (frame timelines, captures, GPU timing) is optional:
`cargo build --locked --profile diag -p victory --features diagnostics`.

### Set up

1. **Point it at your copy.** Copy `victory.example.toml` to `victory.toml` (git-ignored) and set `game_dir` to
   your copy's folder. Keep your files **outside** this repository; the tools refuse otherwise.

   ```toml
   [paths]
   game_dir = 'D:\Games\MyCopy'
   ```

2. **DLSS (optional, recommended on RTX).** Download the Streamline SDK release from
   <https://github.com/NVIDIA-RTX/Streamline/releases> (tested: `streamline-sdk-v2.14.16.zip`; it comes under
   NVIDIA's RTX SDK license, which you accept yourself), unpack it **outside** the repository, and point foxhound
   at its `bin\x64` folder:

   ```powershell
   [Environment]::SetEnvironmentVariable('VICTORY_STREAMLINE_DIR', 'D:\sdk\streamline-sdk-v2.14.16\bin\x64', 'User')
   ```

   Check it without the title: `target\release\victory.exe upscaler-check --device` (and `--present` for Frame
   Generation). Details: [docs/dlss.md](docs/dlss.md). Without Streamline the launcher runs without DLSS.

3. **Nothing else.** The launcher translates the shaders and compiles the pipelines before each start
   (`-PrepareOnly` does only that; `-NoPrepare` skips it).

### Run

`Foxhound.exe` (see *Install*) is the way meant for playing. `Foxhound.exe --play` starts at once with the
saved settings; `--game <folder>` sets the game folder. The script below does the same from PowerShell, for
development:

```powershell
.\scripts\play-foxhound.ps1 -Exe 'D:\Games\MyCopy'
```

| Option | What |
|---|---|
| *(none)* | Series X profile, 2560x1440, DLSS Balanced (if Streamline is set up), all fixes on |
| `-Dlss off` / `dlaa` / `balanced` / `performance` | the title's own upscaling, or another DLSS mode |
| `-FrameGen` | DLSS Frame Generation (about +1.4 GB of VRAM) |
| `-SeriesS` | the Series S profile: 1280x720 inside, faster, softer |
| `-Res 1080to1440` / `4k` | scene at 1080p upscaled by the title / the stock 3840x2160 output |
| `-Build diag` | the diagnostics build |
| `-More @{VICTORY_X='1'}` | add or override any switch |
| `-PrepareOnly` / `-NoPrepare` | only translate shaders and compile pipelines / start without doing so |

Full screen: start the game, then run `.\scripts\fullscreen.ps1` in another window (borderless, the size of the
monitor the game is on).

Logs go to `%LOCALAPPDATA%\victory\logs`, saves to `%LOCALAPPDATA%\victory\data`. Quit with Alt+F4 (or close the game
window, or F1 → Quit): the clean path saves the pipeline list.

#### Shaders and pipelines

Before the game window opens the launcher runs `victory.exe shaders` (the title's shaders translated, once per
build of foxhound and per set of switches: 2-4 minutes) and `victory.exe warm` (every pipeline that earlier sessions
asked for, compiled by the GPU driver: seconds, or minutes after a new build or driver). It runs both with the
switches of the run itself; translations made with other switches are not found by the run. Runs write down every
pipeline the title makes (`VICTORY_PIPELINE_BOOK=1`), so a scene stutters at most the first time it is ever seen.
The first full warm-up takes about 30 minutes on an 8-core processor; the launcher's "Pipeline warm-up" setting
limits it, Skip keeps what is made, and later starts go on where it stopped ([docs/boot.md](docs/boot.md)). Quit with
Alt+F4 or F1's Quit, not the Task Manager: the lists of pipelines drawn with are saved at exit.

The NVIDIA driver keeps its compiled pipelines **per program path**: a build run from another folder starts cold.

#### Benchmark logs

Set `VICTORY_BENCHMARK=1` and include `victory_gpu::benchmark=info` in `VICTORY_LOG` when reproducing a performance issue. The trace records presentation intervals, draw counts, CPU submission timings, DXGI local and shared memory, Windows commit headroom, and the first missing host-pipeline requests.

Run `scripts\report-benchmark.ps1 -Log <log> -FirstFrame <first> -LastFrame <last>` to summarize samples from the same scene. The bounds select samples by their ending frame. Use the same visual landmarks in each run and keep loading screens out of the selected range. [8 GiB measurements and roadmap](TODO.md)

### Switches worth knowing

Every `VICTORY_...` switch is described in a comment where the code reads it. The launcher's full set is in
`scripts/play-foxhound.ps1`; these are the ones foxhound added or changed:

| Switch | Launcher | What |
|---|---|---|
| `VICTORY_DLSS`, `VICTORY_DLSS_MODE` | `quality` | DLSS Super Resolution through the title's FidelityFX dispatch |
| `VICTORY_FRAMEGEN` | off (`-FrameGen`) | DLSS Frame Generation, with the picture before the HUD tagged |
| `VICTORY_NATIVE_1440P` | on | Series X renders and outputs 2560x1440 (image patched) |
| `VICTORY_NATIVE_ULTRAWIDE` | off (launcher: Resolution 3440) | Series X renders and outputs 3440x1440 (image patched; same 1440p-tall profile, wider) |
| `VICTORY_LEGACY_UI_1440P` | off | `1` with the 2560x1440 output: the title keeps its 3840x2160 interface canvas and names a separate 1440p output (code patched into the video settings' copy, stock bytes checked first), against the oversized HUD and overlapping menus. Ultrawide is patched as before. Upstream PR #358, not tested here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_FACE_KERNELS` | off | `1`: the head blend-shape mapping, which the title dispatches once per head, is made early and, if still missing at that dispatch, made there instead of being skipped; the 25 face network and head normals kernels are translated without shared-memory bounds. Against faces drawn without textures and with half their hair. Upstream PR #378, not tested here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_SWEEP_AHEAD` | off | `1`: with the present sent ahead (the launcher's relay), the once-a-second sweep of idle host objects runs with flights in the air instead of settling them first every 1.5 s. A slow sweep (25 ms or more, settle included) is logged in any case. Upstream PR #322, not tested here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_SKIP_WARM_BAD` | off | `1`: pipelines named in the cache folder's `warm-bad.txt` (their compile hung or crashed a `victory warm` worker) are left out in play, their draws dropped, instead of compiled in the running game. Upstream PR #412, not tested here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_SOFT_VIEWS` | `copies` | the title's tiled-heap page mappings kept without Windows views: no freezes at scene cuts |
| `VICTORY_WC_NO_BACK`, `_MIN_KB` | `1`, `1024` | shader writes into big write-combined copies are not copied back |
| `VICTORY_AMBIENT`, `VICTORY_AMBIENT_SPECULAR` | `0.8`, `1` | estimates of indirect light and of reflections (no ray tracing) |
| `VICTORY_EARLY_DEPTH` | on | pixel programs keep the console's early depth test |
| `VICTORY_LOOPS_WAVE` | `1` (in the code) | compute programs that depend on the GPU's waves keep each wave together through their loops (`2`: every compute program, `0`: off); fixes water tiles dropped on NVIDIA |
| `VICTORY_LDS_FIRST_INIT` | on (in the code) | a thread group's first thread always sets up its shared memory (`0`: only if its lane runs, as the console); fixes dark water tiles at edges |
| `VICTORY_DSTORAGE_PRIORITY`, `VICTORY_DSTORAGE_WORKERS` | `-1`, all processors (in the code) | the threads that unpack streamed assets run below normal priority, so the frame's threads get the processors first (`0`: normal, as before) |
| `VICTORY_DSTORAGE_WIDEN_KB` | off | `32`: file reads smaller than 32 KiB read whole 32 KiB blocks, for SATA SSDs that answer small reads slowly (docs/texture-popin.md) |
| `VICTORY_DSTORAGE_JOIN_KB` | off | `128`: waiting reads that lie beside a started one in the same file are read with it, up to so many KiB (docs/texture-popin.md) |
| `VICTORY_READ_STATS` | off | `1`: every 30 s, the title's file reads (DirectStorage and `ReadFile`) by file: reads, those under 28 KiB, MB, time reading and the file's size, the 20 slowest first; which files are worth a faster drive (docs/macbox-ports.md) |
| `VICTORY_DSTORAGE_SCRATCH_MB` | off | `128`: DirectStorage's buffers of 64 KiB and up are kept for the next requests, up to so many MiB, instead of fresh allocations (docs/macbox-ports.md) |
| `VICTORY_COPIED_KEEP` | off | `1`: what a list copied into a texture on the card (baked clothes and skin) is not covered by an upload of title memory that was asked for before and comes later. Both cases are counted in the log either way |
| `VICTORY_WRITES_ELSEWHERE` | off | `1`: a file or DirectStorage write into title memory is told to the texture pass at every address the title shows those pages at, not only where it was written |
| `VICTORY_FIRST_USE` | off | `1` (or ms): a frame of 100 ms (or so many) or more gets a line with what the first uses of pipelines cost in it and the hard faults of the process (docs/city-drops.md, "A frame of 5.2 seconds") |
| `VICTORY_WRITTEN_NEUTRAL` | off | `1`: a slot just written with a texture shows the gray texture, not black, until the texture pass gets to it. `2`: and the texture itself if the card has its bytes already (docs/texture-popin.md) |
| `VICTORY_STALE_LATER` | off | `8`: a texture slot whose memory another texture was placed over keeps its picture for so many frames, unless the title writes it, where it went black at once |
| `VICTORY_SLOT_WATCH` | off | `20`: texture slots that showed something else than their texture are counted (nothing, gray, or the texture before), and so many a second of the large ones that were on the card are named in the log (docs/texture-popin.md, "The clip of 11:33") |
| `VICTORY_SHOW_READY` | off | `1`: a slot given a texture that is on the card already shows it at once, not after the texture pass's list |
| `VICTORY_KEEP_SHOWN=3`, `VICTORY_HURRY_PASSES` | `1` in the code, `4` | texture slots written after the frame's texture pass are uploaded before the next draw that picks from them, at most so many passes a frame (docs/texture-popin.md) |
| `VICTORY_TEXTURES_LAND_US` | `0` | microseconds a frame that submissions wait for texture uploads on their way, against one-frame flicker while a scene streams in |
| `VICTORY_PLACED_READS` | off | experimental: a fill of constants that reads what a buffer copy earlier in the same submission wrote is done on the card out of that copy's source, instead of waiting about 30 ms for the card. It takes 9 to 14 ms off every frame of an early cutscene (slow seconds 61 to 28 of 256), but in two of four runs one character's skin was drawn as coloured noise and dark blocks showed on water around objects. Guards for the causes found by reading the code are in, each counted on the frame-rate line; they are not tested with the game yet ([docs/placed-reads.md](docs/placed-reads.md)) |
| `VICTORY_PLACED_SAFE` | off | `1`: closes the stale-read faults of buffer copies done at their place on the card that a second review found. Most of them exist without `VICTORY_PLACED_READS` too, in submissions prepared while the card is still busy. Copies into write-combined memory are declared written, so title memory gets them. Submissions where a step on the CPU would read a copy's bytes before title memory has them are refused, or wait for them. So are submissions where another host copy would read those bytes before title memory has them. Each case is counted on its own frame-rate line. Test it with `VICTORY_PLACED_READS=1` (A/B preset `placed-reads-safe`). Not tested with the game yet ([docs/placed-reads.md](docs/placed-reads.md)) |
| `VICTORY_CARD_REC` | off | `1`: the list of steps done on the card (`VICTORY_CARD_STEPS`) is recorded and closed by a thread of its own while the submitting thread goes on; waited for before the lists are sent. Upstream PR #404, not measured here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_TEXTURE_BLIND_ONCE` | off | `1`: a guarded texture the guard saw no write to is hashed at most once a frame while the hash finds it unchanged, not at every submission that uses it; a write the guard misses may then show one frame late. Upstream PR #287, not measured here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_PRELUDES_WIDE` | off | `1`: a submission's preludes (the small lists in front of the title's) are recorded side by side on the helper threads once all are worked out, by the submitting thread or, with `VICTORY_PREP_SPLIT=1`, by the sender. Upstream PR #337 adapted, not measured here yet ([docs/pr-candidates.md](docs/pr-candidates.md)) |
| `VICTORY_QUIT_KEY`, `VICTORY_ALT_F4` | unset, on | Alt+F4 in the game window, and the key `VICTORY_QUIT_KEY` names (`F12`, `ctrl+shift+q`, `0x7B`), end the title as its close button does: suspend routines, a game save under way let finish, pipelines saved ([docs/boot.md](docs/boot.md)) |
| `VICTORY_ESC_PANEL` | off | `1`: F6, or View and Menu together on a pad, opens foxhound's own small panel on the picture: **Quit game** (the clean path, as Alt+F4), and **Chapter select**, the profile's saves by name and date (copied-in ones too) with how to load one from the title's own load menu. While open it has the controller and keyboard. With `1` a one-line hint also shows when a Menu press is followed by a fall in the title's draws (its pause menu, guessed); `key`: the keys only. Not tested with the game yet ([docs/esc-menu.md](docs/esc-menu.md)) |
| `VICTORY_SAVE_HISTORY` | off; the launcher sets 50 | A number, e.g. `50`: each story save the title makes is also copied whole, checked, into `%LOCALAPPDATA%\foxhound\chapters` as a chapter named by the save and the time, and the newest that many copies stay (the title's autosave replaces itself, so earlier ones are lost without this). The launcher's Chapters button plays them. Only untouched copies made by this switch are ever removed: rename one's folder to keep it for good. Used with the game on 2026-12-03: every save was copied; playing a copy from the Chapters button is untested ([docs/esc-menu.md](docs/esc-menu.md)) |
| `VICTORY_CHAPTERS` | off | `1`, with `VICTORY_ESC_PANEL`: the panel's **Play a chapter (library)** lists the chapters in `%LOCALAPPDATA%\foxhound\chapters` (`VICTORY_CHAPTERS_DIR`), and picking one (after a Yes) quits the game cleanly and has the launcher back up the Chapters profile's saves, copy the chapter in and start again on that profile. The launcher's Chapters button works without it. Not tested with the game yet ([docs/esc-menu.md](docs/esc-menu.md), "The chapter library") |
| `VICTORY_WARM_WAITED_FIRST` | off | `1`: `victory warm` makes the pipelines a run waits for (compute, passes over the screen) right after those earlier runs drew with. Not measured yet ([docs/boot.md](docs/boot.md)) |
| `VICTORY_EARLY_LIST_SAVE` | off | `1`: under memory pressure the list of pipelines drawn with is still saved every 20 s while the library's save waits 600 s, so a run ended from outside keeps it. Not measured yet ([docs/boot.md](docs/boot.md)) |
| `VICTORY_SKIP_INTRO` | off | `1`: the title's 4K startup intro movie is skipped (its first frame shown, then its end), once a run and only with the stock Bink DLL; cutscenes, TVs and menu backgrounds play. `log`: every movie logged, none skipped. After ReVIctory. Not measured yet ([docs/splash.md](docs/splash.md)) |
| `VICTORY_TITLE_SUBMIT_MERGE` | off | `1`: the title's submission thread puts its queue's cache-flush list in the same ExecuteCommandListsX call as the lists around it, one call where it made three; a runtime patch that checks the stock bytes first and leaves another build alone. After ReVIctory 59143e2 (29.0 against 27.8 fps there), not measured here yet ([docs/revictory-ports.md](docs/revictory-ports.md)) |
| `VICTORY_PLAN_AHEAD` | off | `1`: a submission's lists are folded per copy on the helper threads while the submitting thread plans the card's steps and waits for flights; the asking's ranges and the refreshes in front come from the folds, not two walks over all the steps. Only with the refreshes in front (`VICTORY_JOIN_PARTS`). After ReVIctory 193c2f3, not measured here yet ([docs/revictory-ports.md](docs/revictory-ports.md)) |
| `VICTORY_LOOKS_LAST` | off | `1`: when more than 4,096 texture slots are due at once (a scene change), the looks again at textures already uploaded whole go after the textures never uploaded, so the pass reaches the new ones first. Not measured yet ([docs/texture-popin.md](docs/texture-popin.md)) |
| `VICTORY_TEXTURE_BURST_MS`, `VICTORY_TEXTURE_BURST_S` | off, 3 | `24`: for up to 3 s after a scene change (256 or more new textures due), a frame's texture passes get 24 ms instead of `VICTORY_TEXSPK_PASS_MS`; sharper sooner, slower frames meanwhile. Not measured yet ([docs/texture-popin.md](docs/texture-popin.md)) |
| `VICTORY_BUFFERS_AHEAD` | 4096 (in the code) | buffers of 64 KiB made by a background thread before the title asks for thousands of them in one frame (`0`: each made when asked for) |
| `VICTORY_VRAM_BUDGET_MB` | launcher: "VRAM limit" | the most video memory the layer plans with (not given: what Windows reports) |
| `VICTORY_LDS_BOUNDS` | on (in the code) | compute programs' reads outside their shared memory give 0 and writes are dropped, as on the console (`0`: as before) |
| `VICTORY_RAW_VIEW_CLAMP` | on (in the code) | raw buffer views stay inside their buffer (from fxceless/victory-fork) |
| `VICTORY_LDS_LOOP_ATOMICS` | on (in the code) | shared-memory atomics in loops do not wait for the whole thread group (`0`: they do, as before): the cloud tiles' sort keeps all its tiles |
| `VICTORY_ACTIVATE_RAYS` | on (in the code) | the screen probes' ray activation pass runs (`0`: left out, as before: magenta and violet casts) |
| `VICTORY_SAMPLER_ORDER` | on (in the code) | static samplers are given to the driver in one fixed order in every process (list in the cache folder), so its shader cache finds the title's pipelines again (`0`: in the order each run makes them, as before) |
| `VICTORY_ADAPTER` | not set | the graphics card to run on, by a part of its name (not given: the card with the most memory of its own; the launcher shows the same one) |
| `VICTORY_TEXSPK_PASS_MS` | launcher: `8` | a frame's runs of the pass over textures picked by index take at most this many ms together; the rest waits a frame (`0`: each run 16 ms on its own). By Dastano (PR #13) |
| `VICTORY_PASSES_HOT` | launcher: `1` | the helper threads are woken at each submission's start (µs they wait awake; `0`: off). By Dastano (PR #13) |
| `VICTORY_PRELUDE_POOL` | on (in the code) | the small lists that run before a list's work come from a shared pool while that work runs (`0`: each list keeps its own: about 1,100 alive instead of about 190) |
| `VICTORY_WIDE_THREADS` | three eighths of the logical processors, 2 to 8 | the threads that copy changed title buffers for a submission (it was a quarter, 2 to 6) |
| `VICTORY_CARD_BUFFERS_MIN_KB` | `64` (unset in the code: 16 MiB on a 12 GB card) | title buffers this big or bigger get their shaders' copy in the card's memory; 64 is all of them. Not measured with the title yet: docs/card-buffers.md |
| `VICTORY_CARD_BUFFERS_SMALL_MB` | not set | the most MB of those copies below the size there would be without `VICTORY_CARD_BUFFERS_MIN_KB`, so that they leave the big ones room (unset: they share `VICTORY_CARD_BUFFERS_MB`) |
| `VICTORY_HELPER_PRIORITY` | `1` | the layer's threads that a frame waits for run above normal priority (`0`: normal) |
| `VICTORY_JOURNAL_SHORT` | off | `1`: the checks of copies known to copy nothing take the write watch's journal one copy at a time, not for a batch of 32 (helpers) or 256 (the submitting thread); a batch held it while a writer waited and every other reader waited behind that writer |
| `VICTORY_SPARE_MOST_MB` | 128 | the most spare scratch chunks kept while no list holds them when the PC's memory is limited (16 to 4096); under the default the list threads made new write-back chunks again |
| `VICTORY_PRIORITY_TIERS` | not set | `<submit>,<helpers>,<many>` (each -2 to 2): the submitting thread, the threads that work for it or that a frame waits for, and those whose work is ahead of the frame (list translators, some landing threads) run at those priorities; takes the place of `VICTORY_HELPER_PRIORITY` where given. `2,1,0` on an 8 GB laptop |
| `VICTORY_PRELUDE_UPLOADS`, `VICTORY_SHOW_NEW_LATER`, `VICTORY_TABLED_REREAD` | on | texture upload order and slot changes (flicker, device losses) |
| `VICTORY_SYNC_IN_PLACE`, `VICTORY_SPANS_QUICK`, `VICTORY_HEAP_SYNC_AT_SUBMIT` | on | cheaper descriptor-heap bookkeeping |
| `VICTORY_PORT_CONSTANTS` | off | the title's constants heap read in place: less CPU, but on a 12 GB card the GPU then waits (slower overall; measured again 2026-11-28: constant fills 4,693 to 68 a frame, the submitting thread 31.5 to 27.5 ms, the frame 34.3 to 37.2 ms) |
| `VICTORY_BURY_ASIDE` | on (in the code) | objects the layer let go are released by a thread of their own, not by the thread that tells the title the card is done (`0`: as before) |
| `VICTORY_PLANE_SAME` | on (in the code) | single-channel one-level textures are uploaded again only when their bytes changed (`0`: by every list, every frame) |
| `VICTORY_FAULT_ASK` | off | `1`: a write fault on a block another thread is opening asks Windows whether it is writable, as before (slow in cutscenes) |
| `VICTORY_PLANE_PIN` | off | `1`: uploads of CPU-written planes always take the runtime's mapping lock, as before |
| `VICTORY_STORE_BESIDE`, `VICTORY_GUARD_HOT` | launcher: `1`, `50` | the title's single stores into guarded memory are done beside the guard; a block written again and again is left open for that many ms |
| `VICTORY_TEXTURES_BACK` | on (in the code) | textures made in the PC's memory are made in the card's again once it has room (`0`: they stay) |
| `VICTORY_ALLOCATOR` | mimalloc (in the code) | the allocator of the layer's own code (`system`: the Windows heap, as before); the title's and the driver's memory are not touched |
| `VICTORY_ROOM_REAL` | on (in the code) | no room for new textures while the card's memory in use is within 256 MB of its budget, whatever lies free inside texture blocks (`0`: as before) |
| `VICTORY_DSP_CONVOLVE`, `VICTORY_DSP_GAIN` | on, `2` | the audio DSP's mono convolutions (in-world speakers, reverb); `0` turns them off, the gain sets their level |
| `VICTORY_SPLIT_SUBMIT` | off | `N`: a submission goes to the card as one call per N runs instead of one call; against device losses near a full card on AMD RDNA2 (PR #30, by Ingenioeren, after Belobug) |
| `VICTORY_RESIDENCY_LIMITED` | RAM test | `1`: the memory budgets of a PC with 32 GB or less, whatever the RAM (`0`: never); against device losses as the world streams in on AMD RDNA2 (PR #31, by Ingenioeren, after Belobug) |
| `VICTORY_FSR_RESET` | off | `1`: the title's own FidelityFX upscaling runs with its history reset every frame, against trails behind moving people on that path (PR #32, by Ingenioeren) |
| `VICTORY_HID_PADS` | on | `0`: gamepads from XInput only; on, DualShock 4, DualSense and DualSense Edge are also read over raw HID (USB and Bluetooth) in the slots XInput leaves free (PR #59, by hatefulpineapple) |
| `VICTORY_KEYBOARD_DEVICE` | off | `1`: the title also sees the keyboard as a device of its own, as before. The keys drive the stand-in pad either way (the launcher's keyboard and mouse controls). With the keyboard shown, a key read (Alt, Tab and the Windows key included) can switch the title to its own keyboard controls with a controller in hand: in a run, the right trigger stopped accelerating the car |
| `VICTORY_KEEP_AWAKE` | on | `0`: Windows may sleep while the game runs (a gamepad does not reset its idle timer) |
| `VICTORY_HDR_INFO`, `VICTORY_HDR_ENABLED` | off | tests only: fill the title's HDR display information, or answer that HDR is on (the picture is still SDR) |
| `VICTORY_ASK_HOLD_ALL` | off | `1`: a write-watch asking holds all memory, as before |
| `VICTORY_SCRATCH_WB` | on (in the code) | the lists' scratch memory is write-back memory the card reads (`0`: write-combined, as before) |
| `VICTORY_EXACT_POOL_MB` | 256-320 | buffers for card compares kept for reuse (`0`: none) |
| `VICTORY_LIBRARY_SAVE_BUSY_S` | `180` | how often the pipeline library may be saved while new pipelines keep coming (20: as before) |
| `VICTORY_PIPELINE_WAIT_MS` | 500 (in the code); launcher "Pipeline wait" | the most a title frame waits, over all threads, for host pipelines still being compiled; a draw whose pipeline is not ready then is left out until it is. `100` caps the hitches of pipelines made in play (upstream #397, preset `pipe-wait-100`); not measured yet ([docs/city-drops.md](docs/city-drops.md)) |
| `VICTORY_SETTINGS_DUMP`, `VICTORY_SETTINGS_SET` | not set | diagnostics: the title's graphics settings written to a file when they change; single fields of them set (hex `offset:value`) |
| `VICTORY_DUMP`, `VICTORY_HANG_DUMP`, `VICTORY_DUMP_DIR` | off; 20 s; launcher: `logs\dumps` | `1`: a minidump (every thread's stack, the images' data sections, some hundred MB) on a crash, and when no frame begins for 20 s (`VICTORY_HANG_DUMP`, `0` off; at most 3 a run), before the title's own watchdog crashes on purpose; written by a second run of `victory.exe` (one in-process could hang), the newest 5 kept. `full` adds all memory (about 27 GB). Into the launcher's logs folder, else beside `crashes.log`. Dumps hold the title's data: keep them out of the repository and public issues. After ReVIctory 2260c1d |
| `VICTORY_WC_BAR`, `VICTORY_COPY_BESIDE` | off | measured 2026-11-28 and left off: the first flickers and breaks faces, the second makes textures load late |
| `VICTORY_FRAME_INTERVAL_MS` | off | experimental: the title's own 30 fps setting patched to a higher rate |
| `VICTORY_BVH_BUILDER` | off | the title's ray tracing (slow, broken) |

### How it works, and the findings

- [docs/architecture.md](docs/architecture.md): the layer's parts.
- [docs/findings.md](docs/findings.md): measurements behind the choices.
- [docs/dlss.md](docs/dlss.md): DLSS and Frame Generation.
- [docs/fork-ray-tracing.md](docs/fork-ray-tracing.md): the title's ray tracing and the light estimate.
- [docs/replay.md](docs/replay.md): recording a frame and replaying it.
- [docs/asset-policy.md](docs/asset-policy.md): what may and may not be in this repository.

### Contributing

Issues and pull requests are welcome. Never attach or commit anything from the game: files, shader dumps or
extracted data. Describe faults technically. `cargo xtask policy` (also the pre-commit hook in `.githooks/`)
checks the asset policy.

## Mods

Every `.dll` in `%LOCALAPPDATA%\victory\mods` is loaded, in name order, just before the title starts (PR #37, by
openragee). Each is named in the log, loaded or not. A mod runs inside the game's process with full access: only
put DLLs there that you trust, and say so when you report a crash.

## Credits

A tree of other people's work with more on top. This repository starts from one commit; the history of the work
before it is in the projects named here, whose authors wrote most of this code.

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its contributors: the loader, the runtime
  services, the Direct3D 12 back end and the shader recompiler.
- **[fxceless/victory-fork](https://github.com/fxceless/victory-fork)** and the people whose pull requests it carries.
- **[avatarmanz/VIctory-7900XTX](https://github.com/avatarmanz/VIctory-7900XTX)**: the submission line, write
  guards, relay and much of the speed work this fork starts from.
- **[codec-d/cool_fox](https://github.com/codec-d/cool_fox)**: the base this fork was taken from.
- **[DexNom/VIctory](https://github.com/DexNom/VIctory)**: native 1440p output, the FidelityFX path on Series X,
  ray tracing fixes.
- **[Belobug/VIctory-Belobug-AMD](https://github.com/Belobug/VIctory-Belobug-AMD)**: the light estimate, renderer
  ports (constants heap in place, heap records), texture upload order, the frame rate switch; ported commits name
  their source.
- Fixes taken as source patches, each read line by line: the BC7 rotation fix (fxceless), violet probe leftovers
  dropped from the light estimate (Ahyildiz, after Belobug), raw buffer views kept inside their buffer
  (lichenlang89, by way of CuteBooty/victory-8gb), dynamic descriptor slots given back only to their own heap
  (fxceless/victory-fork#1324), statistics kept out of release builds (LucaruluDev).
- **[trustno1-coder/VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)** and the authors of the
  commits ported from it in v0.8, named in each commit: Yve (audio DSP convolution), qlfu, Ethan Anderson,
  Wiktorxd-1, 0xkn0wh3r3, harrisotiropoulos-jpg, mint17, BE29ZZ (with ToolxMaster, Miquella135, adrianmjim and
  Robotniq), Capt-Speed, henriazz10 and shawn.
- **[FQY55kai/ZJOU-VICTORY](https://github.com/FQY55kai/ZJOU-VICTORY)**, **[myokex/victory-amd](https://github.com/myokex/victory-amd)**
  (with Spexivus, joroyt and tightfall), Joshua Odom, **Geckomacabre** and **cxy0072019-sketch**.
- **[XCL](https://github.com/ivall/xcl)** (GPL-2.0-only) was read for how the same title behaves under another
  layer; no code of it is here.
- **[Microsoft silicon-rans](https://github.com/microsoft/silicon-rans)** (MIT): the rANS probability models of the
  BCPack decoder (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
- NVIDIA Streamline, DLSS and Reflex are NVIDIA's; they are loaded at run time from a folder you supply.
- Much of this fork's code was written with [Claude Code](https://claude.com/claude-code).

## What is and is not here

- **No part of the title is in this repository or its releases**: no files, code, shaders, textures, audio,
  screenshots or footage, and no links to any of them. The places the image patches change are checked against
  the length and BLAKE3 hash of the stock bytes, not against copies of them; shader identifiers in the code are
  hashes and short names the layer looks for in your copy at run time.
- foxhound is a compatibility layer: it reads the files of **your own, legally obtained copy**, translates its
  graphics commands and shaders on your PC while it runs, and keeps the translations in a cache folder on your PC.
  Nothing it makes from your copy is uploaded or shared; neither program goes online.
- It is meant only for a copy of the title that you own and may run. It contains no game files, keys or
  decryption, and no tools or instructions to obtain, decrypt or extract a copy. Requests for game files, or posts
  that link to them, are deleted.
- **Official downloads come only from this repository's
  [Releases](https://github.com/readmet3xt-lab/foxhound/releases).** Repacks or bundles distributed elsewhere,
  especially ones that include game files, are not made, checked or endorsed by this project.
- foxhound is not affiliated with or endorsed by the title's developer or publisher, Microsoft/Xbox, NVIDIA or AMD.
  Names and trademarks belong to their owners.
- It is provided as is, without warranty of any kind (see [LICENSE](LICENSE)). Nothing here is legal advice.

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE); the one file that is not covered is named in
[docs/asset-policy.md](docs/asset-policy.md).
