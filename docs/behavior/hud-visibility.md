# HUD: composition and visibility

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of which parts of the in-level HUD
exist, the order in which they are drawn each frame, the `_16` file choice, and when each part is shown or hidden:
the HUD flag word and its console settings (`hud_crosshair`, `hud_crosshair_dist`, `hud_info`, `hud_weapon`, and
`hud_draw`, which is not a setting), the indicators switch and the crosshair switch, screens opening over the level,
zoom, death, pause and its text `st_game_paused`, the options check boxes, the action `scores` (Tab), and the names of
`docs/behavior/hud-scope.md` section 5 that this spec owns. It is spec 2 (`hud-visibility`) of that scoping
specification. What each part draws while it is shown is its own spec's (`hud-scope` section 3).

Builds on (cited by the short name given; not repeated here):

- `docs/behavior/hud-scope.md` (`HS`): the parts, their files and their owners.
- `docs/formats/ui-layout.md` (`UL`): layout files and the `_16` rule (1.1), the 1024 × 768 space and its scale
  (3).
- `docs/formats/text-and-fonts.md` (`TF`): fonts, the string table, text output.
- `docs/behavior/script-api-in-game-interface-hud.md` (`G`): the level interface, the game interface, custom statics
  (3), the windows to draw (4), the menu stack and its saving of the two switches (5), `level.show_indicators` and
  `level.hide_indicators` (6).
- `docs/behavior/hud-first-person-model.md` (`FP`): the first-person model's drawing step (5.1).
- `docs/behavior/hud-game-log.md` (`GL`): the messages window (2.1, 2.2).
- `docs/behavior/weapon-zoom.md` (`WZ`): a weapon's zoomed flag (1) and its scope test (5).
- `docs/behavior/autosave-timing.md` (`AT`): the engine's pause and the events that turn it on and off (4).
- `docs/behavior/hud-tutorials.md` (`TU`): sequences, their pauses and the "game paused" text (3.6), `game_over` (6).
- `docs/behavior/console-key-bindings.md` (`KB`): how a key press reaches the in-game interface (5).
- `docs/behavior/talk-window-input.md` (`TW`): the in-game interface's own key handling (3.1).
- `docs/behavior/options-screens.md` (`OS`): the gameplay options page and its check boxes.
- `docs/behavior/console-commands.md` (`CC`): on/off settings, unknown command names.
- `docs/behavior/title-menu.md` (`TM`), `docs/behavior/steering-the-original.md` (`ST`),
  `docs/behavior/light-shadows-projection.md` (`LS`), `docs/behavior/player-hits.md` (`PH`),
  `docs/behavior/pda-scope.md`, `docs/formats/game-tasks-format.md`,
  `docs/behavior/script-api-class-ids-and-the-object-factory.md` (`CI`).
- `player-movement`, `inventory-screen` (`IS`), `script-loading`, `script-environment` as `HS` names them.

Conventions:

- **Single play** is game type 1; a few rules also hold for game type 0 (as in `docs/behavior/active-slot.md`).
- **The level's current object** is the object the level controls (in single play the player); **the current view
  object** is the object the camera views. Setting the current object sets both; the view object can also be set
  alone [D3c]. In single play both are normally the player (when they differ: **unestablished**).
- **The HUD** is the level's HUD; it is **loaded** from the level's HUD load until the level is left (`G` 2).
  **The level interface**, **game interface**, **windows to draw**, **menu stack**, **indicators switch** and
  **crosshair switch** are `G`'s.
- Hexadecimal values are bit masks or constants of the program.
- Every claim is static (read from the shipped `bin\xrGame.dll` and `bin\XR_3DA.exe` and the game data; no binary
  was run) unless marked **believed** (with why) or **unestablished**.
- Bracketed ids are checks in `checks/hud-visibility/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. The HUD flag word

One 32-bit word of the engine, **the HUD flag word**, holds the HUD's settings and conditions. Its bits [F1, F1b,
F1c, F2, F2b, S1, Z1, Z1b, D6b]:

| Bit | Meaning | Set | Cleared |
|---|---|---|---|
| 0x01 | the setting `hud_crosshair` | console / options | console / options |
| 0x02 | the setting `hud_crosshair_dist` | console / options | console / options |
| 0x04 | the setting `hud_weapon` | console / options, camera track end (`ST` 4.2) | console / options, camera track start |
| 0x08 | the setting `hud_info` | console / options | console / options |
| 0x10 | **HUD drawn** | when the game registers its console settings | never (but see the capture case below) |
| 0x20 | the **crosshair switch** (`G` 6.1) | section 3.2 | section 3.2 |
| 0x40 | first-person drawing allowed (`FP` 5.1) | initially; when the player object is made | never |
| 0x80 | the setting `cl_dynamiccrosshair` (crosshair spec's) | console / options | console / options |
| 0x200 | **not zoomed** | section 4.3 | section 4.3 |
| 0x400 | **no scope picture** | section 4.3 | section 4.3 |

- The word starts as 0x6E0 (0x20, 0x40, 0x80, 0x200, 0x400). When the game registers its console settings it sets
  0x01, 0x04, 0x10 and 0x08; then the configuration file (`CC`) sets the five settings to their saved values
  [F1b, F1c]. The default `user.ltx` has `cl_dynamiccrosshair on`, `hud_crosshair on`, `hud_crosshair_dist off`,
  `hud_info on`, `hud_weapon on` [O1].
- After registration the game itself changes only 0x20, 0x40, 0x200 and 0x400 (the settings' bits change through
  the console and the options); 0x10 is only ever set [F2b]. The engine overwrites the whole
  word only in three routines of the camera recorder (`ST` 4.3, 5.1: its capture of a screenshot, a level map and
  a cube-map face), which save it, set it to 0 for the captured frame and restore it [F2c]. So during play 0x10 is
  always set and 0x40 is set from the moment the player object exists.
- No other binary of `bin\` uses the word [F2d].

**`hud_draw` is not a setting.** No binary registers a console setting or command named `hud_draw`; the text occurs
only in the console lines `hud_draw 0` and `hud_draw 1`, which camera-track play executes at its start and end in
benchmark mode only (`ST` 4.2, 6) [F3]. Typed or executed, `hud_draw` is an unknown command (`CC`: the console
prints `! Unknown command:  hud_draw`) and changes nothing [F3b]. Nothing in the game switches the whole HUD off
during play.

**The options check boxes.** The gameplay options page edits five of the settings (`OS`): `check_crosshair` →
`hud_crosshair`, `check_dyn_crosshair` → `cl_dynamiccrosshair`, `check_show_weapon` → `hud_weapon`, `check_dist` →
`hud_crosshair_dist`, `check_tips` → `hud_info`; there is no check box for `hud_draw` [O1b, O1c]. Changing a box
changes the setting (when: `OS`), which changes the bit above; the HUD reads the bits each frame (section 2), so the
change shows from the next frame drawn.

**Where each setting acts** [O1d, O1e, D1, D6]:

- `hud_crosshair` (0x01): the crosshair is drawn only while it is on (2.2 step 4).
- `hud_crosshair_dist` (0x02) and `hud_info` (0x08): tested only inside the crosshair's drawing (the target
  information and the crosshair colour: `HS` specs 6 and 14); they hide nothing else.
- `hud_weapon` (0x04): the first-person model's steps (`FP` 5.1, `LS` 3.2) run only while it and 0x40 are on.
- `cl_dynamiccrosshair` (0x80): the crosshair's radius only (`HS` spec 6).

## 2. What is drawn each frame, in order

### 2.1 In the camera pass

The first-person model is drawn by the HUD's two camera-pass steps (`FP` 5.1, `LS` 3.2), each only while the flag word
has 0x04 and 0x40 [D6, D6b]. These draw into the 3D scene, before any part below.

### 2.2 The HUD's interface drawing

The level's interface drawing calls the HUD's (**believed** once per frame, after the 3D scene: it is the level's
interface step). The HUD then does, in this order [D1, D1b, D1c, D1d, D1e]:

1. Nothing at all unless the HUD is loaded.
2. The **hit marks** (`HS` spec 17; the part the HUD makes with `[hud_hitmark]` `hit_mark_texture`). No flag or switch
   is tested here.
3. If the level interface exists: the **level interface drawing** (2.3).
4. Every font of the font manager outputs the text queued in it (`TF`); text the parts above wrote appears here.
5. The **crosshair** (`HS` spec 6, with spec 14's target information), only when the flag word has all of 0x01
   (`hud_crosshair`), 0x20 (crosshair switch) and 0x200 (not zoomed), and the level interface exists. Its other
   conditions are spec 6's.
6. A list of debugging rectangles drawn with the picture `ui\ui_pop_up_active_back` and emptied; nothing in the
   program adds to that list, so nothing is ever drawn here (**derived**) [D1e].
7. The **pause text** (section 5), when the game is paused and the pause-text switch is on.

### 2.3 The level interface drawing

In this order [D2, D2b, D3b]:

1. If the indicators switch is on and the game interface exists: the **game interface** (`G` 3.4, 7: the
   custom-messages window, then the custom statics). The custom-messages window itself draws only when the flag word
   has 0x10 and 0x400 [D3b].
2. If the level has a current object that is an entity (`GL` 2.2):
   1. If it is the player, the player has an item in its active slot, the player is in first-person view (`LS` 3.2)
      and the item has a hud part (`FP`): that item's **interface picture** — the zoom picture of `HS` spec 15, and
      for the binoculars first their target frames of spec 16 [D2]. Neither the indicators switch nor any HUD flag is
      tested for this step: the zoom picture shows also while the indicators are hidden. When the item draws
      anything is specs 15's and 16's.
      **Disputed in review:** the list of what this step draws is incomplete: for a thrown item (grenades and the
      bolt) the same step draws the throw-force indicator of `HS` spec 23 (`grenade.xml`), under that spec's
      conditions; the step is the item's own interface drawing whatever the item.
   2. If the indicators switch is on and the flag word has 0x10 and 0x400: the **main window** (2.4), then the
      **messages window** (`GL` 2.2).
   3. Otherwise: the messages window alone, except that in single play it is not drawn while the PDA window (the
      window of the actions `active_jobs`, `map`, `contacts`) is shown [D2b].
3. If the level has no such object: the messages window alone (`GL` 2.2, **believed** not to occur during play).
4. The **windows to draw** (`G` 4), in their list order: the screens opened over the level (inventory, PDA, talk,
   trade, body search, code panel) and script windows.

So the parts drawn last lie over the earlier ones: the windows to draw over the main window and the log, the
crosshair over all of the level interface, the pause text over everything the HUD draws.

### 2.4 The main window and its parts

The main window is the window built from `maingame.xml` (`UL` 1.1, `_16` rule). It draws its parts only when its last
update (2.5) found the current view object to be the player; otherwise it draws nothing [D3]. Its drawing is
[D4d, D4e]: first the disk-activity icon's shown state and fade (spec 24) are set, whatever the view object; then,
only for the player: a value of the motion icon (spec 4) is set, its children are drawn in the order they were
attached (below), three parts of the minimap (spec 10) are drawn, and last the hint line's visibility and text are set
from the player's current hint (spec 13), so they take effect from the next drawing.

The children, in attach order (each child draws its own children after itself) [D4, D4b, D4c]:

| # | Part (element of `maingame.xml` unless stated) | Spec | Attached |
|---|---|---|---|
| 1 | `static_health`, with child `progress_bar_health` | 3 | always |
| 2 | `static_armor`, with child `progress_bar_armor` | 3 | always |
| 3 | `static_weapon`, with children `static_ammo`, `static_wpn_icon` | 5 | always |
| 4 | `pick_up_item` | 13 | always |
| 5 | `minimap` of `zone_map.xml`; its frame has the child `static_pda_online` | 10, 12 | always; the contact counter only in game types 0 and 1 |
| 6 | `quick_info` (the hint line) | 13 | always |
| 7 | `icons_scroll_view` (the warning column) | 7 | always |
| 8 | `flashing_icons` | 12 | always |
| 9 | `car_panel` (with `car_panel.xml`) | 25 | always |
| 10 | the motion icon (`motion_icon.xml`) | 4 | always |
| 11 | `artefact_panel` | 22 | game types 0 and 1 |
| 12 | the disk-activity icon (`ui\ui_disk_io`) | 24 | always |

The warning statics (`weapon_jammed_static`, `radiation_static`, `wound_static`, `invincible_static`, and in game
types 0 and 1 `starvation_static` and `psy_health_static`; `artefact_static` only in game type 7, never in single
play) are read but not attached: they appear only through the warning column (spec 7) [D4c]. `speech_menu` and
`can_sleep_static`, `new_contact_snd` are not read by the main window (`speech_menu`: section 8; the other two:
`HS` 1.2). Whether a child is shown while the main window draws is its own spec's (each part spec owns its
visibility within the window, e.g. the vehicle panel only while driving).

### 2.5 Update

Each HUD update (**believed** once per frame), the level interface [D2d]:

- with a current object that is an entity: if the indicators switch is off, only the messages window is updated
  (not the main window, not the game interface); if it is on, the main window is updated when the flag word has 0x10
  and 0x400, then the game interface, then the messages window;
- otherwise: the game interface when the indicators switch is on, then the messages window.

The main window's update first records whether the current view object is the player (2.4) [D3]. So while the
indicators are hidden or a scope picture is up, the main window's parts are neither updated nor drawn, and resume
from their last state.

### 2.6 Layout files and the `_16` choice

The HUD's layout files are read by these parts, each through the `_16` rule of `UL` 1.1 (which applies to every file
of `config\ui\`, evaluated when the file is read) [D5, D5d]:

| File | Read by | When |
|---|---|---|
| `maingame.xml`, `zone_map.xml`, `motion_icon.xml`, `car_panel.xml` | the main window and its minimap, motion icon and vehicle panel | when the level interface is made (HUD load), and again on a screen-ratio change (below) |
| `messages_window.xml`, `maingame_pda_msg.xml` | the messages window and its log lines (`GL`) | when the messages window is made, per log line |
| `ui_custom_msgs.xml` | the game interface (`G` 2) | when the game interface is made, and again on a screen-ratio change |
| `grenade.xml` | a thrown item's force indicator (spec 23) | when that indicator is made |
| `map_spots.xml` and its includes | map spots (spec 11) | when a spot is made |
| `game_tutorials.xml` and its includes | sequences (`TU`) | when a sequence starts |

Of these only `maingame`, `zone_map`, `motion_icon` and `car_panel` have `_16` variants (`HS` 1.1).

**Screen-ratio change.** When the device is reset (resolution or mode change) and whether *W*/*H* is greater than
1.3433334 differs before and after the reset, and a level with a HUD exists, the HUD remakes the main window (so its
four files are read again with the new choice) and has the game interface destroyed and made again (`G` 2) [D5b,
D5c]. The messages window is not remade. (The engine computes the two ratios here in the processor's extended
precision, `UL` 1.1 in single precision; the results differ only for a ratio within rounding of 1.3433334.)

## 3. The two switches

### 3.1 The indicators switch

On when the level interface is made [D2c]. What it gates: 2.3 steps 1 and 2.2 (the game interface's custom statics and
messages, the main window), and their updates (2.5). It does not gate the hit marks, the item's interface picture, the
messages window, the windows to draw, the crosshair or the pause text.

It is changed by [S1, S1b, S1c, S1e, K1, K1b, K1c]:

- `level.show_indicators()` (on) and `level.hide_indicators()` (off, after the single-player game interface closes its
  inventory, PDA, talk or body-search window) (`G` 6.1); in the shipped scripts by `bind_stalker` (on, when the player
  is spawned) and `xr_effects` (both, with `disable_input` / `enable_input`, `AT` 5.3) (`HS` 1.7);
- starting a menu with `hide` true saves it and turns it off; stopping restores it (`G` 5.2, 5.3). The single-player
  screens opened over the level do so: the inventory (`IS` 1.3), PDA, talk, body search, and the code panel
  (`ph_code.script`, `start_stop_menu(…, true)`);
- the in-game interface's own key handling (`TW` 3.1): when a key press reaches the in-game interface (`KB` 5 rule 3)
  and the topmost window (if any) does not take it, then with neither Shift key (`kLSHIFT` 42, `kRSHIFT` 54) held,
  numpad minus (`kSUBTRACT`, 74) turns the indicators switch off and numpad plus (`kADD`, 78) turns it on, the press
  being taken; with a Shift key held both are taken and do nothing. These keys act by key code, whatever is bound to
  them, and before the level tests the pause. They change only the indicators switch, not the crosshair switch, so
  numpad minus hides the main window, the custom statics and messages but leaves the crosshair. The interface's
  adjustment mode that would otherwise take these keys is never on (its value is never written) [K1c];
- in multiplayer game types, the client game's phases (not in single play) [S1e].

Nothing else writes it [S1e].

### 3.2 The crosshair switch (flag 0x20)

The crosshair switch of `G` 6.1 is bit 0x20 of the HUD flag word [S1, D2c]. It is on initially (0x6E0) and when the
level interface is made, and is changed by [S1, S1b, S1d, F2b]:

- `level.show_indicators()` (on) and `level.hide_indicators()` (off);
- starting a menu with `hide` true (saved, then off) and stopping it (restored) (`G` 5.2, 5.3). This is the "further
  HUD display flag" that `IS` 1.3 leaves unestablished: while the inventory screen (or any screen opened this way) is
  open, the crosshair is not drawn;
- a bloodsucker's control of the player's view (the script function `set_alien_control`): turning it on remembers
  whether the switch was on and turns it off; turning it off turns the switch on again if it was on.

The numpad keys of 3.1 do not change it.

## 4. Events

### 4.1 Screens over the level

A screen opened over the level as a menu with `hide` true (3.1) hides, until it closes: the main window and its parts,
the custom statics and messages, and the crosshair; the hit marks, the messages window (except under the PDA window,
2.3), the item's interface picture, the screen itself and other windows to draw, and the pause text stay. So under
the inventory, talk, trade or body-search screen the game log is still drawn, and under the PDA it is not (`GL` 2.2).
Opening also releases `wpn_zoom` and `wpn_fire` (`G` 5.2), which ends zooming (`WZ`).

The title menu opened over a game is different: the level is removed from drawing while it is open (`TM` 1), so no
part of the HUD is drawn (**believed**: the HUD's interface drawing is part of the level's drawing, 2.2) [P1g]; the
menu also saves and clears the pause-text switch (section 5).

### 4.2 Scripts

`level.hide_indicators()` / `show_indicators()`: 3.1 and 3.2 together. Script windows added with
`AddDialogToRender` are drawn with the windows to draw whatever the switches (`G` 4).

### 4.3 Zoom and the scope picture

Each update of the player, while the player is the level's current object, sets 0x200 and 0x400; later in the same
update, when the item in the active slot is a weapon [Z1, Z1b, Z1c]:

- 0x200 (**not zoomed**) is cleared while the weapon is zoomed (`WZ` 1), set otherwise;
- 0x400 (**no scope picture**) is cleared while the weapon is zoomed **and** it has a scope picture in use in the
  current mode and present (`WZ` 5's test), set otherwise.

With no weapon in the active slot both stay set. Nothing else changes them [F2b]. So:

- **zoomed** (any weapon, the binoculars included, scope or not, whatever the zoom progress): the crosshair is not
  drawn (2.2 step 5);
- **zoomed with a scope picture**: also the main window, its update, and the custom-messages window are hidden
  (2.3, 2.5); the custom statics still draw (their list is not tested against 0x400; only the custom-messages window
  is, `G` 6.2); the messages window (game log) still draws (2.3 step 2.3). The zoom picture itself is drawn by the
  weapon (2.3 step 2.1; spec 15) only once the zoom progress reaches 1 (`WZ` 5), so for the progress's first 0.25 s
  the HUD is already hidden while the picture is not yet drawn.

`zoom_hide_crosshair` is read from the weapon sections in one routine and has no effect on what the HUD shows (its
only use is in the scope test's condition, where it cannot change the outcome: the crosshair spec, `HS` spec 6)
[Z1d] (**believed** here from that spec's analysis; this spec found no other reader).

### 4.4 Death

The player's death handling changes no HUD flag and neither switch [X1]. It switches the player's camera to camera 2
(`actor_free_cam`, `LS` 3.2), so the player is no longer in first-person view: from then on the first-person model
(`FP` 5.1) and the item's interface picture (2.3) are not drawn. In game types 0 and 1 it starts the sequence
`game_over` (`TU` 6). Everything else keeps its rules; what the parts show for a dead player (empty health bar and
the like) is the part specs'.

### 4.5 Camera tracks and captures

Camera-track play clears `hud_weapon` at its start and sets it at its end (`ST` 4.2), hiding the first-person model
meanwhile. The camera recorder's captures draw their frame with the whole flag word 0 (section 1): such a frame
shows no first-person model, no main window, no crosshair and no custom-messages window [F2c].

## 5. Pause and the text `st_game_paused`

**The pause-text switch** is an engine switch [P1, P1b, P1c, P1d, P1e, P1f]:

- every pause request (clock, sound or both; `AT` 4) made while the clock pause is off switches it on (not in
  benchmark mode, where pause requests do nothing); among them the action `pause` in single play (`AT` 4), the loss of
  focus, sequences' pause requests (`TU` 3.6);
- it is switched off right after their own pause by: the level-change window being shown, and sequence picture items
  and video items whose `pause_state` is `on` (`TU` 3.6);
- the title menu, opening over a game, saves it and switches it off before pausing; closing restores the saved value;
- the camera recorder's own pause key also switches it on (`ST` 4.3).

**Drawing** (2.2 step 7) [D7, D7b, D7c]: when the HUD is loaded, the game is paused (the clock pause of `AT` 4) and
the switch is on, the text of the string `st_game_paused` (`TF` string table; Russian edition `Пауза`, in
`config\text\rus\ui_st_other.xml`) is written with the font `ui_font_graff_50` (`config\fonts.ltx`), colour 0x80FF0000
(red at alpha 128), centred (alignment 2, `TF`), at the pixel position (512 × *W*/1024, 384 × *H*/768), i.e. the
screen's centre, and output at once. Pausing hides nothing else: every part keeps its rules, and those that move with
time stand still (their own specs).

So the text appears when the player presses `pause`, and not during the level-change window or a sequence that
pauses the game; after the title menu closes it is shown again only if it was shown when the menu opened.

## 6. The action `scores` (Tab)

In single play `scores` opens no screen. The single-player game interface acts on it only while the game is not paused
and a living player is the current object [T1, T1b]:

- pressing a key bound to `scores` adds the custom static `main_task` (single instance, `G` 3.5) with the active task's
  title or `st_no_active_task` (what it shows: `HS` spec 8);
- releasing one of the two keys bound to `scores` removes `main_task` (this is the further case `G` 3.5 leaves
  unestablished). So `main_task` is shown while Tab is held, or until its own end time.
  **Disputed in review:** the conditions above (not paused, a living player as the current object) are tested only
  for the press; the release removes `main_task` without either test, whenever the release reaches the game
  interface (the topmost window, if any, does not take it).

The layout files `scores` might be thought to open are not single-play screens [T1c, T1d]: `stats.xml` is read only
by the multiplayer game interfaces and their statistics window; `statisticwnd.xml` only by that statistics window;
`actor_statistic.xml` is the PDA's statistics tab (`pda-scope`), a screen (`HS` 2, `B-screen`).

## 7. Names of `HS` section 5 owned by this spec

Each name, who uses it, and its owner [N1, N1b, N1c, N2, N2b, N2c, N2d, N2e, N2f, N2g, N2h, N2i, N2j, D1e, D7]:

| Name | Used by | Drawn over the level? | Owner |
|---|---|---|---|
| `st_game_paused` | the pause text | yes (section 5) | this spec |
| `maingame.xml` | the main window | yes (2.4) | this spec (composition); parts their specs |
| `hud\fog_of_war` | the item cell lists of the inventory, talk/trade, body-search and multiplayer trade screens | no, only inside those screens | `B-screen` |
| `ui\ui_icons_task` | task objectives' icons | not by the HUD itself | `game-tasks-format` (the icon); the PDA (`B-screen`) |
| `ui\ui_pda_over_list` | the PDA's tree lists (diary, encyclopedia) | no | `B-screen` |
| `ui\ui_pop_up_active_back` | the debugging rectangles of 2.2 step 6 | never (nothing fills the list) | `B-unused` |
| `st_detail_list_for_%s`, `st_detail_list_for_community_relations` | the PDA statistics window | no | `B-screen` |
| animation `ui_slow_blinking` | the multiplayer skin selector | no | `B-mp` |
| `Clear` | a method name scripts call on `CUIScrollView`, not a string-table lookup | no | script API (windows) |
| `Name` | the multiplayer statistics window | no | `B-mp` |
| `ui_inv_health`, `ui_inv_radiation`, `ui_inv_satiety`, `ui_inv_power`, `ui_inv_bleeding` | the item description of the inventory and other item screens (one table read by one routine) | no | `B-screen` |
| `ui_st_days`, `ui_st_hours`, `ui_st_mins`, `ui_st_months`, `ui_st_secs` | the PDA task item's remaining-time text | no | `B-screen` |
| `ui_st_opponent_items` | the trade part of the talk screen | no | `B-screen` |
| `ui_st_preset_stored_to` | the multiplayer trade screen | no | `B-mp` |

`hud_draw`, `zoom_hide_crosshair`, `hud_crosshair`, `hud_info`, `hud_weapon`, `pause` and `scores`: sections 1, 4.3,
5 and 6.

## 8. Multiplayer parts in single play

`HS` 2 (`B-mp`) asks whether a single-player level ever shows them [N3, N3b, N3c, N3d, N3e, N3f, N3g, N3h]:

- `messages_window.xml` `chat_prefix`, `chat_edit_box`, `chat_log_list`, `mp_log_list`: the messages window reads them
  only outside game types 0 and 1 (`GL` 2.1); `reinforcement`: only the artefact-hunt game interface. Not shown.
- `ui_custom_msgs.xml` `max_ping_warn_1` … `_4`: only the multiplayer client game. Not shown.
- `maingame.xml` `speech_menu`: the speech menu is made only by the multiplayer client game. Not shown.
- `UIGame_custom_script`, `game_last_cl`, `game_last_ui`: never in single play (`G` 8.1). Not shown.
- `map_spots_mp.xml`: `map_spots.xml` includes it, so its spot types are defined in single play too. They are added by
  the multiplayer client games, by team base zones (class `Z_TEAMBS`, `CI`; `all.spawn` holds none and no
  configuration file has the section `team_base_zone`), and — with no game-type test — **`mp_hit_sector_location`**:
  when the player, as the current view object, takes a `fire_wound` hit (`PH`, type 8) from another object, the
  player's hit handling adds a spot of that type for the attacker (outside dedicated servers; conditions in detail:
  `HS` spec 11). So `mp_hit_sector_location` and its minimap spot `mp_hit_sector_mini_spot` **can be shown in single
  play**; they join spec 11 (`hud-map-spots`). The artefact spot types, and with them the animations
  `ui_mp_minimap_af_enemy`, `_friend`, `_neutral` (named only by those types), are added only in the artefact-hunt
  game: not shown.

## 9. Layout files never loaded

Besides those of `HS` 1.1, `follower_panel.xml`, `sleep_dialog.xml`, `sleep_dialog_new.xml` and `map_spots_rostok.xml`
are in `config\ui\` but no binary of `bin\`, no script and no other configuration file names them, and
`map_spots.xml` does not include `map_spots_rostok.xml` [G1, G1b]. They are never loaded (**derived**) and are not
covered.

## 10. Summary

| Part | Hidden by indicators off | Hidden by crosshair switch off | Hidden while zoomed | Hidden while zoomed with scope picture | Setting |
|---|---|---|---|---|---|
| first-person model | no | no | no (`WZ` 5 hides it at full progress with a scope picture) | see left | `hud_weapon` |
| hit marks | no | no | no | no | — |
| custom statics | yes | no | no | no | — |
| custom messages | yes | no | no | yes | — |
| item interface picture (zoom picture, binocular frames) | no | no | — | — | — |
| main window and parts (specs 3–5, 7, 10, 12, 13, 22, 24, 25, 4) | yes | no | no | yes | — |
| messages window (game log) | no | no | no | no | — (hidden under the PDA) |
| windows to draw (screens) | no | no | no | no | — |
| crosshair (and target information) | no | yes | yes | yes | `hud_crosshair` (`hud_info`, `hud_crosshair_dist` inside) |
| pause text | no | no | no | no | — |

All are drawn only while the HUD is loaded and not while the title menu is open (4.1).

## 11. Unestablished and believed

- That the HUD's interface drawing and update run once per frame (2.2, 2.5): **believed**, as the level's per-frame
  interface step.
- When the current object and the current view object differ in single play (e.g. while driving), and so whether
  the main window's parts draw then (2.4).
- What the main window's last drawing step draws (2.4; believed the pick-up icon). **Disputed in review:** 2.4
  already establishes that step (it sets the hint line's visibility and text, [D4e]); this item is stale.
- That the HUD is not drawn while the title menu is open (4.1): believed from `TM` 1.
- The text position's exact meaning (top or baseline of the line) is `TF`'s output rule.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); `bin\xrGame.dll`,
  `bin\XR_3DA.exe` and the other binaries of `bin\`; the winning copies of `config\` and `scripts\`,
  `spawns\all.spawn`, and the default `__support\userdocs\user.ltx`.
- Analysis: static analysis with Ghidra in headless read-only mode (whole-binary decompilation and instruction
  listings, virtual tables by run-time type information), reading of binary bytes, string scans of every binary of
  `bin\`, searches of the configuration, layout, string-table and script files. No binary was executed.
- Checks: `checks/hud-visibility/checks.py` (with `vtl.py`, `ctx.py`), all passing.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.

## Gaps found in review

- The order within a frame of the objects' updates (the player's update setting 0x200 and 0x400 and the crosshair's
  values, the weapon's zoom progress, the binoculars' frame update) and the HUD's drawing is not stated, nor marked
  unestablished, though `hud-crosshair` 8, `hud-zoom` 6 and `hud-binocular-frames` 7 leave it to this spec.
- The summary (10) has no row for the throw-force indicator (`HS` spec 23), drawn by the item's interface step
  (2.3 step 2.1) and so hidden by neither switch.
- `hud-crosshair` 3 condition 1 names the game interface; the HUD's test is that the level interface exists
  (2.2 step 5), and the two specs should agree.
