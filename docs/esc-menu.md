# The Esc menu as foxhound's menu (2026-12-02)

The user's goal: the title's Esc (pause) menu becomes a foxhound menu with **Quit game**, **Chapter select** (jump to
a chapter or mission) and later **teleport / free roam**. Stage 1 is a foxhound panel beside the title's menu
(implemented, off by default, not yet tried with the game). Stage 2 is entries inside the title's own menu and a
real chapter select (research and plan only, below).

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
| 1. Chapter-save library + restart (**recommended next**) | The user keeps whole, unedited saves made at chapter starts (their own, or one from a person they trust, build 1.0.2.1) in `%LOCALAPPDATA%\foxhound\chapters\<label>\`. The panel's Chapter select lists the labels. Choosing one asks the launcher to stop the game, copy that container into a dedicated launcher profile's saves folder (never Profile 1), and start again; the user then loads it from the title's menu. The launcher already has profiles (`Launcher.cs` 711-716) and a clean stop | **2-3 days**: the panel page, a launcher message (the `victory-key` stdout channel works the other way already), the copy with a backup, tests | Low: whole files copied, never edited, and nothing written while the title runs. A donor save is title-parsed data from someone else (free-roam.md). The "cheat used" byte and the title's own integrity checks are untouched |
| 2. Newest-save nudge | Have `xgamesave::report` tell the title that the chosen container is the newest (its `last_modified`), so a "Continue" or "load latest" entry, if the title has one, takes it. Nothing is written | **1 day**, plus one session to see how the title picks its latest save | It may not use the time at all. It changes what the title is told about saves, behind a switch |
| 3. Mission jump through script globals | Find the mission flow's globals in the script VM and set them | weeks of reverse engineering, with no source to start from | High: broken progress, saved with the next autosave; scripts that expect state that was never set up. Not recommended |

Teleport / free roam is planned in free-roam.md option 3 (`VICTORY_TELEPORT`, position only, 2-4 days). The panel
gives it a home: one more page, with the hook gated on `RETAIL_BUILD` and per-site hashes.

### First thing to look at in the game

Open the title's pause menu once past the prologue and write down its entries. A mission replay, "Load game" or a
chapter list there would change the plan: route 2 or a short how-to may be all that's needed.
