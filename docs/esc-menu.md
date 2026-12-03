# The Esc menu as foxhound's menu (2026-12-02)

The user's goal: the title's Esc (pause) menu becomes a foxhound menu with **Quit game**, **Chapter select** (jump to
a chapter or mission) and later **teleport / free roam**. Stage 1 is a foxhound panel beside the title's menu
(implemented, off by default, not yet tried with the game). Stage 2 is entries inside the title's own menu and a
real chapter select: the research is below, and its recommended route, a **chapter library** played through a
profile of its own, is implemented (launcher always; the panel's page behind `VICTORY_CHAPTERS=1`, off by
default; not yet tried with the game; see "The chapter library" at the end).

## Stage 1: foxhound's panel (`VICTORY_ESC_PANEL`, off by default)

| Value | What |
|---|---|
| unset, `0` | nothing: no input is read for it, nothing drawn |
| `1` | F6, or View and Menu pressed together on a pad, opens and closes the panel. A one-line hint ("FOXHOUND MENU: F6 OR VIEW+MENU") shows while foxhound guesses that the title's pause menu is open |
| `key` | the keys only, no hint. The guess still writes its log lines |

**The panel** is white text on a black box at the right edge of the picture, a fifth of the way down. It's drawn by
the presenter after the title's picture is copied to the swap chain, with the same 5x7 characters as the
diagnostics panel (F3), which now share `crates/victory-gpu/src/host/textbox.rs`. The frame recorder and saved
frames don't see it.

- **Back to the game** closes the panel.
- **Chapter select (saves)** lists the save containers in the profile's saves folder, newest first, by the name the
  title gave them (from the plain header blob, e.g. "(Autosave) Prologue") and the time of their last write. Only
  story saves (`SARC…`) are shown when there are any. A folder in the old flat layout, such as one copied in by hand,
  is listed with a `+`, because the title sees it only after it opens its saves again. The folder is written to the
  log when the list opens. The listing only reads: it converts nothing, removes nothing and takes no lock.
  Choosing a save says what to do: **foxhound can't load a save itself**. Close the panel, open the title's own load
  menu and pick that name there.
- **Quit game** asks first (No is preselected), then ends the title through `lifecycle::end_title`. That's the clean
  path the close button, Alt+F4 and the launcher's F1 → Quit take: the suspend routines run, a save in progress
  finishes, and the pipelines are saved.

**Input.** While the panel is open, it takes the controller, the keyboard and the mouse. The title still sees its
pads, with nothing held, so its pause menu stays as it was. Up/Down (D-pad, left stick, arrows, W/S) move, A (Enter,
Space) chooses, B (Backspace) or Menu (Esc) goes back, and F6 or View+Menu closes. Input held while the panel closes
stays hidden from the title until it is released, so the B that closed the panel doesn't also close the title's
menu. The panel reads the same merged pad the title gets (`gameinput::Hub::poll`), so no new key polling or
`GetAsyncKeyState` was added.

**Code:**
- `crates/victory-hle/src/modules/esc_panel.rs`: switch, pages, input, the pause guess and its tests;
- `crates/victory-hle/src/modules/xgamesave.rs`: `listed()`, which reads the listing, plus a test;
- `crates/victory-hle/src/modules/gameinput.rs`: one hunk in `Hub::poll`;
- `crates/victory-gpu/src/overlay.rs`: the lines to show, plus presents and draws for the guess;
- `crates/victory-gpu/src/host/textbox.rs`: the box.

### The pause signal, and how reliable it is

No XAPI call marks the title's pause. foxhound's logs record no pause either: none of the six sessions in
`%LOCALAPPDATA%\foxhound\logs` logs a key, and nothing in them shows when the menu was opened. So no candidate
signal could be checked against a known pause. What the logs do show is the size of the gap between a menu and play.
The `frame presented` lines (`victory_gpu::queue`, at power-of-two frames) of `foxhound-20261202-062316.log` give:

| Frames | Draws a frame | What was on screen |
|---|---|---|
| 1-1,024 | 1.5 | splash and front end |
| 1,024-2,048 | 7.5 | front-end menus |
| 2,048-4,096 | 11 | front-end menus, loading |
| 4,096-8,192 | 706 (470 run on the host) | play |

The guess uses that gap.
1. **Opens:** a Menu press (Esc, or a pad's Menu) while the title draws at least 60 a frame (over the last second),
   then a fall below a quarter of that level within 2.5 s.
2. **Closes:** draws back above 60 % of the earlier level, in two readings in a row (readings every 250 ms).
3. **Every press is logged** at info level, whether the menu opened or not. Each line carries `draws_before` and
   `draws_now`:
   - "a Menu press, then the title's draws a frame fell: its pause menu looks open";
   - "... did not fall: no pause menu seen";
   - "... came back: its pause menu looks closed".

**Reliability: unknown until one session.** ReVIctory's ambient code (`ambient.rs`, `CS_ApplyProbeIrradiance`)
lists "pause menu, wardrobe, mirrors" as secondary 3D views, so the pause menu may keep drawing a scene, such as the
map or a character. In that case the draws might not fall below a quarter, and the guess would never fire. That's
why the panel never depends on it:
- the keys always work;
- the guess only shows a hint;
- a wrong guess shows one line and changes nothing else (it never takes input).

### What needs a game test

1. **Panel and quit.** With `VICTORY_ESC_PANEL=key`:
   - F6 and View+Menu open the panel;
   - the box is readable at 1440p with DLSS and Frame Generation on;
   - the title gets no input while the panel is open;
   - Quit game ends the game cleanly: the log shows "the Esc panel's Quit game: suspending the title", then "title
     suspended".
2. **Chapter select.** The list shows "(Autosave) Prologue" and its time. Copy in a donor save as free-roam.md
   describes, in Profile 2, and check that it shows with a `+` until the next start.
3. **The guess.** With `VICTORY_ESC_PANEL=1`:
   - open and close the pause menu five times in play, and once in a cutscene;
   - read the "Esc panel:" lines;
   - if `draws_now` stays above a quarter of `draws_before` while the menu is open, the guess doesn't work for this
     title. Retune `DROP`, or look for the secondary view's pipeline instead (stage 1b below).
4. **Frame Generation.** Check that the box doesn't smear while the picture moves behind it.

### Stage 1b, if the guess fails (not done)

- The secondary view's compute program (`CS_ApplyProbeIrradiance`), bound in the pause menu and not in play, would
  be a sharper signal. But it is bound in wardrobes and mirrors too.
- A per-frame count of a pipeline's binds is cheap in `victory_gpu::draw`. Half a day, plus a session to confirm.

## Stage 2: entries inside the title's own menu, and a real chapter select (research)

Sources:
- ReVIctory `docs/title-menus.md` (static analysis of build 1.0.2.1);
- `D:\research\reports\free-roam.md` (saves, Leila 0015-0019, upstream issues);
- Leila's patches 0017-0019 (`D:\research\Leila\engine\patches`), read for their approach only.

Nothing below was run.

### How the title's menus are made

- **Data-driven UI.** The settings menu is made of RBF files in `data.rpf`:
  - a flow, `settings_menu/flow/settings_flow` (apply, save, restore defaults, calibration, warnings);
  - a screen, `settings_menu/screens/settings_main`;
  - list-item prefabs, `settings_menu/controls/list_items/` (stepper, slider, toggle, dropdown, button, ...).

  The screen binds its tabs and list to a **data provider in code** (`settings_menu.DataProvider.Categories`,
  `.ItemSource`). **Which items appear is decided in code**, not by a flag in the data. The pause menu is almost
  certainly built the same way: a flow and a screen in data, and the list from a code-side provider.
- **Texts** are label hashes looked up in the text databases (data.rpf, story000.rpf). A label with no text shows
  as nothing, which is why the console's hidden Graphics page can't simply be shown (title-menus.md section 5).
- **Conditions:** the UI has its own condition store (`platform:/data/ui/loose/uiConditionStore.zmt`). It has no
  "is PC" flag to flip.
- **No developer menus.** RAG banks, debug menus and console commands are compiled out. The cheat table is
  empty, and its "cheat used" byte is saved.
- **Not found:** the data provider objects. Their binding names aren't joaat hashes anywhere in the executable, so
  ReVIctory couldn't find even the settings provider by name.

### Ways to put a foxhound entry into the pause menu

| Route | How | Effort | Risks |
|---|---|---|---|
| A. Code-side provider hook | Find the pause screen's item provider (trace at run time which function fills the list when Menu opens the pause menu), hook it as `settings_hook` hooks the settings update (stock bytes checked by length + shortened BLAKE3, as `submit_merge.rs`), append an item of an existing kind (button) with a new label hash, and answer that hash in a hooked text lookup with "Quit game" / "Chapter select". Its press goes to foxhound (another hook on the item's action dispatch) | **2-4 weeks** of reverse engineering, then 3-5 days of code; one build only | The provider and the action dispatch are unknown; a wrong guess at an item's layout crashes the UI; text lookup hooks run on every string the UI draws; every hook is game-code patching with a moment of RWX |
| B. Data-side | Change the pause screen's RBF in memory when it's inflated (foxhound inflates every zlib stream itself in `dstorage.rs`), adding a button bound to an existing action | 1-2 weeks to learn RBF and the bindings; brittle | The RBF format isn't documented; an existing action can only do what the title does already (no Quit: a console title has none); changing data as it streams is a runtime patch of game data, allowed only with a stock-hash check of the stream |
| C. Keep foxhound's panel (stage 1) | As now; optionally anchored to the title's menu once the signal is good | done; 0.5 day for the anchor | None for the title. It's beside the menu, not in it |

**Recommendation:** stay with C. A is the only route that really puts entries into the title's menu, and it costs
weeks for one build. B can't add a new action. Revisit A only if foxhound later needs a code-side UI hook for
another reason.

### Chapters and missions: saves or script state?

- **The story has chapters and named missions:** Leila issue #11 mentions "a save in chapter 2", and upstream issue
  #27 mentions the "Feng Shui" mission. The title has **no chapter or mission select** that the research found, and
  six named arguments, none of which skips story. `-skipToIIS` is untraced.
- **Progress is script state inside the save.** A story save (`SARC00NN`) is an `ASAV` blob: a plain header (name,
  completion), then an encrypted body with a keyed hash. Per Leila 0015's description, that body is LZ4 blocks of
  JSON, `CodeSaveBlocks` and `ScriptSaveBlocks`. So a chapter isn't a file or a level: it's where the mission
  scripts' saved variables stand. Only the title's own scripts can put the world into "start of chapter N".
- **So chapters map to saves made at chapter starts, not to anything foxhound can set.** Writing the script state
  would mean decrypting, editing and re-signing saves. That's out: never write decrypted saves, and the keyed hash
  belongs to the title.

### A real chapter select, three ways

| Route | How | Effort | Risks |
|---|---|---|---|
| 1. Chapter-save library + restart (**done**, see "The chapter library" below) | The user keeps whole, unedited saves made at chapter starts (their own, or one from a person they trust, build 1.0.2.1) in `%LOCALAPPDATA%\foxhound\chapters\<label>\`. The panel's Chapter select lists the labels. Choosing one asks the launcher to stop the game, copy that container into a dedicated launcher profile's saves folder (never Profile 1), and start again; the user then loads it from the title's menu. The launcher already has profiles (`Launcher.cs` 711-716) and a clean stop | **2-3 days**: the panel page, a launcher message (the `victory-key` stdout channel works the other way already), the copy with a backup, tests | Low: whole files copied, never edited, and nothing written while the title runs. A donor save is title-parsed data from someone else (free-roam.md). The "cheat used" byte and the title's own integrity checks are untouched |
| 2. Newest-save nudge | Have `xgamesave::report` tell the title that the chosen container is the newest (its `last_modified`), so a "Continue" or "load latest" entry, if the title has one, takes it. Nothing is written | **1 day**, plus one session to see how the title picks its latest save | It may not use the time at all. It changes what the title is told about saves, behind a switch |
| 3. Mission jump through script globals | Find the mission flow's globals in the script VM and set them | weeks of reverse engineering, with no source to start from | High: broken progress, saved with the next autosave; scripts that expect state that was never set up. Not recommended |

Teleport / free roam is planned in free-roam.md option 3 (`VICTORY_TELEPORT`, position only, 2-4 days). The panel
gives it a home: one more page, with the hook gated on `RETAIL_BUILD` and per-site hashes.

### First thing to look at in the game

Open the title's pause menu once past the prologue and write down its entries. A mission replay, "Load game" or a
chapter list there would change the plan: route 2 or a short how-to may be all that's needed.

## The chapter library (stage 2, route 1; implemented, not yet tried with the game)

A chapter is a folder of whole, unedited save containers. foxhound never makes, edits or decrypts a save: it only
lists them by their plain header and copies them byte for byte, always after a checked backup, and only into a
profile of their own.

### Adding chapters

1. Close the game. Open the launcher's **Chapters** window and press **Open chapters folder**
   (`%LOCALAPPDATA%\foxhound\chapters`; `VICTORY_CHAPTERS_DIR` names another).
2. Make a folder for the chapter, e.g. `chapters\02 the house\`.
3. Copy the save's container folder into it whole: a `SARC00NN~<16 hex digits>` folder with `v<N>\0`, `v<N>\1` and
   `v<N>\manifest` inside, from a saves folder
   (`%LOCALAPPDATA%\victory\data<-profileN>\<title id>\saves\0009000000000001\<config>\`). The old flat layout
   (a `SARC00NN` folder of blob files) works too. A `Player~...` container may go with it; settings containers
   are better left out. Your own saves made at chapter starts are the safe source. A save from someone else must
   be from build 1.0.2.1 and a person you trust (free-roam.md: a save is data the title parses).
4. Optionally put a `chapter.txt` beside them:

   ```text
   name = Chapter 2: the house
   order = 2
   ```

   Without one, the folder's name is shown, and chapters are sorted by name after those with an order. A
   container put straight into `chapters\` is a chapter of its own, named by its save.

### Playing one

- **Launcher, Chapters button** (always there; it acts only on a click): the list shows each chapter's name, its
  saves' names (from their headers) and the time of the newest. **Play this chapter** asks, then:
  1. `victory.exe chapter-swap` copies the Chapters profile's whole saves folder to
     `%LOCALAPPDATA%\foxhound\save-backups\<yyyyMMdd-HHmmss>\saves\` and compares every file byte for byte, with
     a `from.txt` saying where it came from and how to restore. If that fails, nothing else happens;
  2. the chapter's containers are copied beside the saves folder (`<config>.chapter-swap\new`) and compared;
  3. the Chapters profile's story saves (`SARC…`) and any container named as one of the chapter's are moved out,
     the chapter's moved in, and compared again where they now are. A failed step puts back what the steps
     before it moved. The moved-out ones are deleted only at the end, when they're in the checked backup;
  4. the launcher sets **Profile** to "Chapters" (`%LOCALAPPDATA%\victory\data-chapters`) and presses Play. Load
     the chapter from the game's own load menu.

  Every swap is appended to `save-backups\chapters.log`. Profiles 1-4 are never written: the launcher refuses
  when the Chapters profile's data folder would be one of theirs (a `VICTORY_DATA_DIR` among the further
  switches). Before the Chapters profile has started once, its saves folder is placed like another profile's
  (`<title id>\saves\0009000000000001\<config>`); if no profile has started yet, it asks for one start first.
  Choose Profile 1 again in the Profile list to go back to your own saves.
- **In the game, the Esc panel** (`VICTORY_ESC_PANEL=1` or `key`, plus `VICTORY_CHAPTERS=1`): **Play a chapter
  (library)** lists the same chapters. A chapter asks first (No preselected), then writes `victory-chapter
  <folder>` on standard output (`%XX` for anything outside printable ASCII) and ends the title through
  `lifecycle::end_title`, the same clean path as Quit game. The launcher, which reads that output as it reads
  `victory-key F1`, does steps 1-4 once the game has ended. Started without the launcher
  (`VICTORY_LAUNCHER_KEYS` unset), the page says it needs the launcher and offers no Yes.

**Restoring:** close the game, then copy the folders in `save-backups\<time>\saves\` back over the Chapters
profile's saves folder named in `from.txt`.

**Code:**
- `crates/victory-hle/src/chapters.rs`: the library, the saves folder's place, the swap with its backup and
  checks, and their tests (made-up containers of our own bytes in temp folders);
- `crates/victory-hle/src/modules/xgamesave.rs`: `listed_dirs()` (the listing with each container's folder);
- `crates/victory-hle/src/modules/esc_panel.rs`: the panel's chapter pages;
- `apps/victory/src/main.rs`: `victory chapters` (tab-separated list) and `victory chapter-swap`;
- `launcher/Launcher.cs`: the Chapters profile, the Chapters window (`ChaptersForm`, `ChapterLibrary`), the
  `victory-chapter` line and the play after the game ended.

### The saves the title makes, kept (`VICTORY_SAVE_HISTORY=<n>`, off by default; the launcher sets 50)

A container holds its newest version only: each commit removes the one before. The title writes its autosave into
one container again and again, so playing on never adds up to a list of chapters by itself. With
`VICTORY_SAVE_HISTORY=50` (the launcher's default since 2026-12-03, after a session in which every save was copied;
playing a copy from the Chapters window is still untested), each story save (`SARC...`) that was committed is also copied whole into the chapter
library, and the newest 50 copies stay:

```text
chapters\save 20261203-101955 SARC0015 (Autosave) <title>\
    chapter.txt         name = (Autosave) <title>, 2026-12-03 10:19:55
    save-history.txt    which files foxhound wrote here, with sizes and hashes
    SARC0015~<hash>\v7\0, 1, manifest
```

The Chapters window and the Esc panel list them like any chapter, and play them the same way.

- **The save comes first.** The title's commit is done before anything else happens. Its files are read into memory
  as part of the call (about 250 KB, just written). A thread of its own writes the copy into a `...new` folder, which
  the list leaves out, reads every file back and compares it, then renames the folder. Any failure is one line in the
  log, and the title gets the same answer as without the switch. Quitting waits up to 5 s for a copy under way.
- **Only foxhound's own copies are ever removed**, and only while they're untouched. To keep one for good, rename its
  folder or change the name in its `chapter.txt`: it no longer matches its `save-history.txt`, so it's neither counted
  nor removed. Chapters you made are never looked into further than that file.
- No copy is made when the chapters folder is inside the title's saves folder, when the disk has less than 256 MB
  left besides the copy, or for a container over 64 MB.

**Code:** `crates/victory-hle/src/save_history.rs` with its tests (made-up containers in temp folders), and
`Update::submit` in `xgamesave.rs`.

### What the log says about saves (every build, no switch)

| Line | Meaning |
|---|---|
| `game saves opened` | the title opened its saves: the containers there, the quota it's told is left (256 MB less what is used, or what the disk has free if that is less) |
| `game save written` | an update the title submitted is on the disk: container, the save's title from its plain header, version, bytes, time taken |
| `game save refused` | a save call got an error: which call, the container, the reason (quota, full disk, too big, a bad name, a file error) and the code the title was given |
| `game save deleted by the title` | the title deleted a container |

No line holds a save's contents. **A session with `game saves opened` and neither of the next two is one in which the
title never tried to save**, which logs before 2026-12-03 could not show: successful saves and some refusals had no
line.

### Why there may be only one story save

- **Proven:** story saves do work here. The autosave was written and later replaced by a newer version of itself, which
  removed the older one (see above).
- **Proven:** in seven sessions' logs the title called no save, user or storage method that foxhound lacks
  (`runtime method not implemented` never appears), and no file error was logged for a save.
- **Reported by others:** the title opens saving only after a point early in the story, when the player first reaches
  a certain house (upstream issue #46: a player, and the maintainer, who closed it as the title's own behaviour).
- **Not proven:** that the sessions without a new save had no refusal. The log had no line for some of them. The
  sizes speak against it (a 250 KB save against 16 MB an update, 256 MB of quota and gigabytes of free disk), and the
  lines above settle it in the next session.

### What needs a game test

0. With `VICTORY_SAVE_HISTORY=50`: play past the next autosave. The log shows `game save written`, then `save
   history: a copy kept`, and the Chapters window lists the copy.
1. A chapter made from your own "(Autosave) Prologue" container: Chapters → Play this chapter. Check the
   backup folder and `chapters.log`, that the game starts on the Chapters profile, and that its load menu lists
   the save and loads it.
2. The same from the Esc panel with `VICTORY_ESC_PANEL=key` and `VICTORY_CHAPTERS=1`: the game quits cleanly
   ("the Esc panel's Play a chapter: suspending the title" in the log), the launcher puts the chapter in and
   starts again.
3. Whether the title's load menu or "Continue" picks the newest save by time: if not, which one it takes when
   the Chapters profile holds a `Player` container from another profile.
