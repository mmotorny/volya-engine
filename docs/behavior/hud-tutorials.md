# HUD: tutorials and scripted sequences

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **sequences**: the
series of pictures, texts, sounds and videos shown over the level (tutorial hints, the trader's PDA tutorial,
dreams, ending movies, the credits and the game-over screen), defined in `config\ui\game_tutorials.xml` and the two
files it includes. It covers how a sequence starts, how its items run, end and take input, how they pause the game
and its sounds, how the current sequence is replaced or discarded, and `game_over`. It is spec 18 (`hud-tutorials`)
of `docs/behavior/hud-scope.md` and covers only what the approved specifications below leave open.

Builds on (not repeated):

- `docs/behavior/startup.md` (`startup`) §6: the sequence format as `intro_logo` uses it, video items (6.3: delay,
  picture placement, timing to the left sound, the left/right sound pair), image items (6.4), input during the logo
  sequence (6.5), video frames as textures and the shader `hud\movie` (6.6). `docs/behavior/level-loading.md`: the
  sequence `intro_game`.
- `docs/behavior/script-api-info-portions-tasks-news-and-map-spots.md` (`P`) 11: `game.start_tutorial`,
  `game.has_active_tutorial`, the item functions `function_on_start` / `function_on_stop`;
  `docs/behavior/script-api-engine-entry-points.md` (`D`): resolution of a script function by name (1.1), a failing
  call is fatal (1.2), the tutorial thresholds (2.4).
- `docs/behavior/pda-window.md` (`pda`) 7: what `pda_section` does to the PDA.
- `docs/behavior/title-menu.md` (`title`) 7: the menu cursor, its position and `cursor_pos`; its render-list
  priorities (2 cursor, 4 menu, drawn in order of falling priority).
- `docs/formats/ui-layout.md` (`UL`): windows, statics, values and defaults (1.4), the 1024 × 768 UI space;
  `docs/behavior/pda-controls.md` 1: an `auto_static` child is named `auto_static_<n>`;
  `docs/formats/text-and-fonts.md` (`TF`): string-table lookup (a missing key gives the key itself, 1.4), complex
  mode (4.3); `docs/formats/colour-animations.md` (`CA`) 4: interface animations, the **interface clock** (4.2).
- `docs/behavior/autosave-timing.md` (`AT`) 4: the engine's **pause** and its clock part (the **world clock**
  stands still; turning it on takes effect only while the game type is none, as on the title screen, or
  single-player); `docs/behavior/sound-positional.md`
  (`SP`): sounds, emitters, the effects and music categories (3.1, 5.4), 2D emitters (7.3), the nested **sound
  pause** (4.5).
- `docs/behavior/options-screens.md` (`OS`) 11.1, 11.2: actions, their primary and secondary key slots, key codes
  (mouse buttons 337–344); `docs/behavior/console-key-bindings.md` (`KB`): the action of a key.
- `docs/behavior/hud-scope.md` spec 2 (`hud-visibility`, not yet specified): the "game paused" text.

Conventions:

- A **sequence** is a root child of `game_tutorials.xml` after `#include` expansion (`UL` 1.4); its **items** are its
  children named `item`, in document order. A **video item** is an item whose `type` attribute is `video`
  (compared ignoring case); every other item, with any other `type` or none, is a **picture item** (`startup`'s
  "image item" is one). An item's **pictures** are the `auto_static` children of its `main_wnd`.
- **now** is the interface clock of `CA` 4.2 in seconds: a real-time millisecond counter read once per frame, times
  the single nearest to 0.001; the engine's pause does not stop it [B9h, B8e].
- **The pause**, **the sound pause** and **single player** are as in `AT` 4 and `SP` 4.5; "pausing the clock" is a
  request to turn the pause on, "resuming the clock" to turn it off; likewise for sounds.
- The **receiver stack**: the program's input receivers form a stack; key and mouse input goes to the top one.
  Capturing puts a receiver on top; releasing removes it from wherever it is in the stack (nothing happens if it is
  not there) [B6d].
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**, with why; what could not be established is marked **unestablished**.
- Checks: [D*n*] in `checks/hud-tutorials/data.py` (data), [B*n*] in `bin.py` beside it (binaries); `run.py` runs
  both (`ALL PASS 94`). `extract.py` extracts the media first.

## 1. Data

### 1.1 Files and sequences

`config\ui\game_tutorials.xml` (winning copy in `gamedata.dbb`, 31,307 bytes) ends with `#include
"ui\ui_credits.xml"` and `#include "ui\ui_movies.xml"` (both `gamedata.dbb`, 181,980 and 13,247 bytes) [D1]. The
34 sequences, in document order [D1b]:

- in `game_tutorials.xml` (21): `part_1_pda`, `part_2_binocular`, `test`, `part_3_jump`, `part_4_crouch`,
  `part_5_crouch_down`, `part_6_radiation`, `part_7_psy`, `part_8_wound`, `part_9_weapon`, `part_10_sprint`,
  `part_11_weakness`, `part_12_relations`, `part_14_overload`, `part_15_hide_weapon`, `part_pda_diary`,
  `pripyat_tutorial`, `agroprom_tutorial`, `bar_tutorial`, `yantar_tutorial`, `game_over`;
- in `ui_credits.xml`: `credits_seq`;
- in `ui_movies.xml` (12): `intro_logo`, `intro_game`, `x18_dream`, `radar_dream`, `yantar_dream`,
  `mov_desire_1` … `mov_desire_5`, `mov_join_osoznanie`, `mov_refuse_osoznanie`.

Every sequence has a `global_wnd` [D2c]. `play_each_item` is `1` in the 13 sequences of the two included files and
absent in the 21 of `game_tutorials.xml` [D2d]. `part_1_pda` also has a `delme_item` child (not an `item`, so never
read) and a `function_on_stop` directly under the sequence, which is never called (`P` 11.2) [D2c].

### 1.2 Items and their elements

52 items: 36 without `type`, 2 `image` (both in `intro_logo`), 14 `video` [D2]. Their children [D2b]:

| Item kind | Children (number of items that have it) |
|---|---|
| picture, no `type` (36) | `length_sec`, `pause_state`, `guard_key`, `sound`, `cursor_pos`, `grab_input`, `pda_section`, `main_wnd` (36 each); `function_on_stop` (8); `function_on_start`, `disabled_key` (2 each); `pause_sound` (1) |
| picture, `image` (2) | `length_sec`, `pause_state`, `main_wnd` |
| video (14) | `pause_state`, `sound`, `video_wnd` (14 each); `can_be_stopped`, `function_on_stop` (10 each); `delay` (3) |

Values in the 36 picture items without `type` (an empty element counts as absent, `UL` 1.4) [D3, D3c]:

- `pause_state`: `off` 30, `on` 5 (`pripyat_tutorial`, `agroprom_tutorial`, `bar_tutorial`, `yantar_tutorial`,
  `credits_seq`), empty 1 (`part_2_binocular`);
- `guard_key`: empty 31, `use` 4 (the same four `…_tutorial` sequences), `jump` 1 (`game_over`);
- `grab_input`: `1` 16 (the 14 items of `part_1_pda` before its last, `test`, `credits_seq`), `0` 20;
- `pda_section`: as `pda` 7 (21 empty here; the 37th element is in `delme_item`); every `cursor_pos` is empty;
- `length_sec`: `10` ×10, `5` ×7, empty ×4 (the four `…_tutorial` sequences, so 0), `4` ×2, `6` ×2, and 8, 9, 11,
  16, 17, 20, 21, 22, 27, 31, 499 once each;
- `disabled_key`: only the last item of `part_1_pda`, naming `use` and `inventory`; that item has `grab_input` 0
  [D3b];
- `pause_sound`: only `credits_seq` (`on`) [D3e].

The ten video items of the in-game sequences (`x18_dream` … `mov_refuse_osoznanie`) all have `can_be_stopped`
`off`, `pause_state` `on`, no `delay`, a `video_wnd` 1024 × 768 at (0, 0) with `stretch` and no `fullscreen`, and the
picture rectangle x 0, y 1, 512 × 286; no item has `back_show` [D3e]. Each of the 11 sequences of `ui_movies.xml`
after `intro_logo` has, in its `global_wnd`, a full-screen picture `intro\intro_back` whose `window_name` is `back`
[D3f].

Item functions: `function_on_start` `mob_trader.on_start_tutorial_item_1` ×2; `function_on_stop`
`xr_effects.game_credits` ×7, `xr_effects.presentation_task` ×4, `mob_trader.on_stop_tutorial_item` ×2, and
`xr_effects.after_credits`, `end_radar_dream`, `end_x18_dream`, `end_yantar_dream`, `on_tutor_gameover_stop` once
each [D3d].

### 1.3 Pictures and texts

The items have 742 pictures, 701 of them in `credits_seq` [D4]. Their texts are string-table keys (`TF` 1.4); all
exist except `tutorial_for_pripyat`, `tutorial_for_agroprom`, `tutorial_for_bar`, `tutorial_for_yantar` and
`tutorial_skip` (in the four `…_tutorial` sequences), which are therefore shown as written [D4c].

### 1.4 Media

Sounds: a picture item's `sound` S is the file `sounds\S.ogg`; a video item's is the pair `sounds\S_l.ogg`,
`sounds\S_r.ogg` (`startup` 6.2). All present item sounds are mono 44.1 kHz [D5]. Three are absent from every
archive: `characters_voice\scenario\presentation\start_agr`, `start_bar`, `start_yan` (the sounds of
`agroprom_tutorial`, `bar_tutorial`, `yantar_tutorial`) [D5]. Durations (`SP` 2): the 15 voices of `part_1_pda`
3.020 s … 29.908 s, each at least 0.5 s shorter than its item's `length_sec` [D5b, D5f];
`radar\rad_barman_message` (`pripyat_tutorial`) 38.568 s; `Music\credits` (`credits_seq`) 433.516 s [D5b].

The ten in-game videos (`textures\intro\<name>.ogm`) are Ogg Theora, video only, coded frame and picture 512 × 288,
picture offset (0, 0), 1000000/33333 frames per second, 4:2:0 [D5c]; with `startup` 6.6 their texture is 512 × 512.
Each sound pair has two equally long files [D5b].

| Sequence | Video (archive, bytes) | Frames | Video length | Left sound | Last frame held |
|---|---|---|---|---|---|
| `x18_dream` | `dream_rats` (db5, 27,936,201) | 1012 | 33.733 s | 33.746 s | 0.013 s |
| `radar_dream` | `dream_sarcofag` (db6, 15,973,599) | 1135 | 37.833 s | 39.533 s | 1.700 s |
| `yantar_dream` | `dream_doctor` (db5, 15,849,696) | 2416 | 80.533 s | 80.533 s | 0 |
| `mov_desire_1` | `final_blind` (db6, 25,477,673) | 1750 | 58.333 s | 58.366 s | 0.033 s |
| `mov_desire_2` | `final_gold` (db6, 30,027,302) | 2282 | 76.066 s | 76.066 s | 0 |
| `mov_desire_3` | `final_to_monolith` (db6, 27,650,358) | 1501 | 50.033 s | 50.033 s | 0 |
| `mov_desire_4` | `final_apocal` (db6, 41,276,717) | 2268 | 75.599 s | 75.599 s | 0 |
| `mov_desire_5` | `final_immortal` (db6, 36,244,201) | 1631 | 54.366 s | 54.366 s | 0 |
| `mov_join_osoznanie` | `dream_doctor_2` (db5, 11,077,328) | 1761 | 58.699 s | 58.699 s | 0 |
| `mov_refuse_osoznanie` | `final_peace` (db6, 55,249,352) | 3176 | 105.866 s | 105.866 s | 0 |

[D5d, D5e]. By `startup` 6.3 each of these items lasts as long as its left sound (no delay), and its picture
(rows 1–286 of the frame) is 1024 units wide and 572 units tall in a 4:3 window, 759.6 in a wider one, centred
[D5e].

## 2. Sequences

### 2.1 Starting

A sequence is started by `game.start_tutorial(name)` (`P` 11.1), by the player's death (`game_over`, 2.6), and
by the game itself for `intro_logo` and `intro_game` (`startup`, `level-loading`) [B13]. Starting it [B1b, B2, B2b, B2c,
B2d]:

1. puts it in the device's **frame list** with priority 0x1110ea01 and in its **render list** with priority 3;
2. reads the root child `name` of `game_tutorials.xml`: `play_each_item` (an integer; non-zero is on; absent: off)
   and `global_wnd`, read as a window (`UL` 4) — the **sequence window**;
3. reads every item, in document order, into a queue: a video item or a picture item by its `type` (1, conventions)
   [B1]. Each item reads all its elements now (sections 3, 4), including its sounds and its functions, which are
   resolved now (`P` 11.2) [B7b];
4. starts the first item (3.2, section 4);
5. remembers the receiver at the top of the receiver stack (the **remembered receiver**), puts the sequence on top
   of the stack, and becomes **active**.

### 2.2 Each frame

The device's frame list runs the sequence's frame step, after the level's own frame step (the level is in the list
with priority 0x22222222) [B2d, B3] (believed: the frame list is run in order of falling priority, as the render
list is, `title` 7; and every frame, paused or not, since nothing in the sequence's steps tests the pause). While
the sequence is active [B4]:

1. If the current item is not **playing** (3.4, section 4), the sequence **advances** (2.3).
2. If an item remains, the current item's frame step runs (3.3; for video items `startup` 6.3), then the sequence window is updated (which
   updates its shown elements' animations, `CA` 4.2).
3. If no item remains, the sequence **ends** (2.4), in this same frame.

The render list draws the sequence window (and, attached to it, the current item's window) if it is shown, then
runs the current item's render step (video items only, `startup` 6.6) [B4e]. The render list is drawn in order of
falling priority (`title` 7): the level with the HUD (priority 0x22222222) [B3], then the menu (4), then the
sequence (3), then the menu cursor (2) [B3b]. So sequences are drawn over the level, the HUD and the main menu, and
under the cursor.

### 2.3 Advancing

The current item is asked to stop without force (3.5, section 4). If it refuses, nothing changes (the next frame asks
again). If it stops, it is removed from the front of the queue and discarded (2.5), and the next item, if any,
starts [B4b].

### 2.4 Stop requests and ending

A **stop request** (from the quit key, 5.2) [B4c]:

- with items left and `play_each_item` on: the sequence advances (2.3) — the current item may refuse;
- with items left and `play_each_item` off: the current item is stopped **with force** (it cannot refuse, so its
  pauses are undone and its stop functions are called), and the sequence ends at once, discarding the items after it
  unstarted;
- with no item left: the sequence ends.

**Ending** a sequence [B4d]: it leaves the frame and render lists; every item still in the queue is discarded
without being stopped (2.5); the sequence window is deleted; the sequence is released from the receiver stack and
becomes inactive.

### 2.5 Discarding an item

Discarding an item without stopping it hides its pictures and stops its sounds; it calls no stop function and
changes no pause, so a pause the item made stays on [B4f].

### 2.6 The current sequence, replacement and `game_over`

`P` 11.1 states the current and previous sequence and `game.has_active_tutorial()` [B5, B5f]. In addition:

- Starting a sequence while there is a current one makes that one the previous one; the new sequence's remembered
  receiver is set to the one the previous sequence remembered, not to the previous sequence itself (which is the top
  of the stack when the new one starts) [B5]. An earlier previous sequence not yet discarded (two starts within one
  frame) is no longer referred to and so is never ended (believed: it stays in the frame and render lists and on the
  receiver stack) [B5, B5c].
- At the start of the next frame of the game, the previous sequence is ended (2.4) — its current item is discarded
  unstopped (2.5): its stop functions are not called and its pauses stay — and then deleted; a current sequence that
  is no longer active is deleted then too [B5b]. **Disputed in review:** "at the start" is unbacked: the checks show
  that the game's own per-frame step does this once per frame, not that this step runs before the sequence's frame
  step in that frame; the order of the two is unestablished.
- A stop function may start a sequence: the in-game movies' `xr_effects.game_credits` starts `credits_seq` [D3d,
  D6d]. The ending sequence becomes the previous one, completes its advance (2.3), finds no item left and ends in the
  same frame (2.2); at the next frame it is ended again, which finds nothing to remove, and deleted [B4, B5b, B9n,
  B6d].
- At the end of the player character's death handling, in game types 0 and 1 (type 1 is the single-player game, `docs/behavior/console-misc-settings.md`), `game_over` is
  started exactly as `game.start_tutorial("game_over")` does [B5d].
- When the in-game interface is reset, both the current and the previous sequence are ended and deleted the same
  way [B5e]. The occasions on which that reset happens were not traced: **unestablished**.
- Nothing else refers to the current or previous sequence: in particular no saved game contains it [B5c].

## 3. Picture items

### 3.1 Elements

Read when the sequence starts (2.1), relative to the `item` element; absent and empty values take the default
(`UL` 1.4) [B7, B8, B8b, B8c, B8d]:

| Element | Default | Meaning |
|---|---|---|
| `length_sec` | 0 | seconds the item plays (3.4) |
| `sound` | none | one sound file (1.4), created in the **effects** category (`SP` 3.1) [B11b] |
| `cursor_pos` attributes `x`, `y` | 1024, 768 | menu cursor position at start (3.2) |
| `pda_section` | empty | PDA tab or close (`pda` 7) |
| `pause_state` | `ignore` | `on`, `off` or anything else (= no effect), compared ignoring case (3.6) |
| `pause_sound` | `ignore` | `on` (compared ignoring case) or anything else (3.6) |
| `guard_key` | none | key that must be pressed before the item may stop (3.5) |
| `grab_input` | 1 | exactly 1: the item keeps the input it gets (section 5) |
| `disabled_key` (any number) | none | actions whose keys are dropped (5.2) |
| `function_on_start`, `function_on_stop` (any number) | none | script functions (`P` 11.2) |
| `main_wnd` | — | read as a window (`UL` 4) with its `auto_static` children: the item's **window** and its pictures |
| each picture: `start_time`, `length_sec` | 0, 0 | when the picture is visible (3.3) |

- `guard_key`: the value `any` (compared ignoring case) means any key. Otherwise it names an action (`OS` 11.1,
  ignoring case); the guard is the key code then bound to that action's primary slot, or if that slot is empty its
  secondary slot, or 0 if both are empty (no key has code 0). An unknown action name writes the log line `! cant
  find corresponding [id] for action_name` and is taken as action 0x4e (no action) [B8c, B6e]. Rebinding keys while
  the sequence runs does not change a guard already read. Without `guard_key` the item may stop at any time.
- `disabled_key`: each value names an action the same way; an unknown name gives action 0x4e, which is also the
  action of a key bound to nothing, so such an entry would drop every unbound key (5.2) [B7, B6e]. An empty
  `disabled_key` element is read as no text: **unestablished** what follows (no shipped item has one).
- Every picture of `main_wnd` is found by its name `auto_static_<n>` (`pda-controls` 1), so a `window_name` child of
  a picture has no effect here. Each picture's text is switched to complex mode (`TF` 4.3), as if it had
  `complex_mode="1"`, whether or not it has a text; and each picture starts hidden [B8d].

### 3.2 Start

When a picture item starts, in this order [B7c, B9, B9b, B9c, B9d, B9k]:

1. its start functions are called (`P` 11.2);
2. it notes whether the clock is paused now, and applies `pause_state` and `pause_sound` (3.6);
3. the menu cursor is placed at (`x` / 512 − 1, `y` / 384 − 1), each clamped to −1 … +1 (`title` 7; with the
   defaults the bottom-right corner, (+1, +1));
4. its **start time** is now;
5. its window is attached to the sequence window (so it is drawn as part of it);
6. its sound, if it has one, is played as a 2D emitter at the listener (`SP` 3.2, 7.3: a new emitter's position
   is (0, 0, 0)), not looped, with no delay;
7. if a level exists, `pda_section` is applied as `pda` 7 says.

### 3.3 Each frame

The item's frame step [B9e, B9f, B8e, B9g]:

1. Each picture is visible while start time + `start_time` < now < start time + `start_time` + `length_sec`
   (strict on both sides), and hidden otherwise; it is shown or hidden only when this changes. Each time a picture is
   shown, its colour animation restarts (its colour start becomes now, as `CA` 4.2 says of the logo sequence); its
   transform animation is not restarted (`CA` 4.4).
2. If a level with the single-player in-game interface exists and the item's `pda_section` is empty, the item's
   window is shown when none of these five windows is open: the inventory screen, the PDA, the dialogue window, the
   body-search window, the level-change window; while any of them is open it is hidden. An item with a non-empty
   `pda_section` leaves its window as it is.

### 3.4 Playing

A picture item is playing while now < start time + `length_sec` [B9h]. Its sound does not count: the item does not
end when the sound ends, and the sound is cut off if the item stops first. With `length_sec` 0 (or absent) the item
is never playing, so it stops at the first frame on which it may stop (3.5).

### 3.5 Stopping

A picture item refuses a stop without force until it **may stop**. An item without `guard_key` may stop from the
start. An item with one may stop from the first key press, after its start, whose key code equals the guard (for
`any`: from the first key press); key presses before that are not remembered [B9i, B9j, B8c]. Key presses are
those of 5.2: keyboard keys and mouse buttons 4 to 8 (codes 340 to 344); mouse buttons 1 to 3 arrive as mouse
presses and never satisfy a guard, even if the guard's action is bound to one of them [B6c].

So an item with a guard lasts until both its time has run out and its guard key has been pressed (in either
order), unless it is stopped with force (2.4).

Stopping, in this order [B9i, B9l, B7d]:

1. the item's window is detached from the sequence window;
2. its sound stops;
3. the pauses its start made are undone (3.6);
4. if a level with the single-player in-game interface exists and the PDA is open, the PDA is closed (`pda` 7);
5. its stop functions are called (`P` 11.2).

### 3.6 Pauses

With *paused* = whether the clock was paused when the item started (3.2) [B9, B9i, B11]:

| Element | At start | At stop |
|---|---|---|
| `pause_state` `on` | if not *paused*: pause the clock, and switch the "game paused" text off | if not *paused*: resume the clock |
| `pause_state` `off` | if *paused*: resume the clock | if *paused*: pause the clock |
| `pause_sound` `on` | pause sounds (`SP` 4.5: sounds playing now are paused; the item's own sound starts later, step 6 of 3.2, and plays) | resume sounds |

Pausing the clock takes effect only while the game type is none, as on the title screen, or single-player, not in
a multiplayer game (`AT` 4) [PZ-1, PZ-2]. Any pause request made while the clock is
running switches the "game paused" text on, including a request for sounds only; only the `pause_state` `on` step
switches it off again [B11]. In `credits_seq`, which has both, the text therefore ends up on only if the clock could
not be paused (a multiplayer game); whether it is then drawn is `hud-visibility`'s.

## 4. Video items

`startup` 6.3 and 6.6 apply to every video item. In addition [B10, B10b, B10c, B10d, B9m, B7c, B7d]:

- Elements: `pause_state`, `pause_sound` (as 3.1), `can_be_stopped` (default `on`; `on` compared ignoring case),
  `back_show` (default `on`), `delay`, `sound`, `video_wnd`, `disabled_key`, `function_on_start`, `function_on_stop`.
  Both sounds of the pair (at x −0.5 and +0.5, `startup` 6.3) [B11c] are in the effects category (`SP` 3.1), so their
  volume follows `snd_volume_eff` [B11b].
  A video item always grabs input (section 5); it has no guard and does not move the cursor.
- Start: its start functions are called first; then the pauses as in 3.6, except that `pause_state` `on` / `off`
  pause and resume the clock **and** sounds together (and `on` switches the "game paused" text off); `pause_sound`
  as in 3.6. The video's own sounds start after this (`startup` 6.3), so they play.
- Playing: from its start until it ends as `startup` 6.3 says.
- Stopping: a stop without force is refused while the item is playing if `can_be_stopped` is not `on`; with
  `can_be_stopped` `on`, or once the item has ended, it stops. Stopping hides and detaches its window, stops both
  sounds, undoes its pauses and then calls its stop functions. It does not touch the PDA.
- `back_show`: at the start, and when the video starts after its delay, the item looks for a window named `back` in
  the sequence window and, if found, shows it (`back_show` on) or hides it (off, at the video's start). The shipped
  pictures with `window_name` `back` are `auto_static` children of `global_wnd`, whose names are replaced by
  `auto_static_<n>` (`pda-controls` 1), so no window named `back` exists and `back_show` has no effect with the
  shipped data [B10d, D3f].

## 5. Input

### 5.1 Capture

While a sequence is active it is on the receiver stack (2.1), so while it is the top receiver it gets all key and
mouse input. What it does not keep it passes directly to its remembered receiver (normally the level, so the press
then has its usual effect, e.g. `KB`, `AT` 5) [B2c, B6, B6b].

### 5.2 A key press

In this order [B6, B9j, B6e]:

1. If an item is current, it is offered the key: a picture item notes a press of its guard key (3.5).
2. If an item is current and the action bound to the key (`KB`; 0x4e when none) is one of the item's
   `disabled_key` actions, the press is dropped.
3. If the key is bound to `quit` (action 0x2F, either slot; `Esc` by default), the press makes a stop request (2.4)
   and goes no further.
4. If the current item grabs input, the press is kept.
5. Otherwise it is passed to the remembered receiver.

Key releases and holds, and mouse presses, releases, holds, movement, wheel and the mouse's stop event, are kept
when the current item grabs input and otherwise passed to the remembered receiver; the disabled actions and the quit
key play no part for them [B6b].

Consequences (from the rules and the data of section 1): while a tutorial hint (`part_2_binocular` … `part_pda_diary`,
`grab_input` 0) is shown the player keeps full control, but the quit key ends the hint instead of opening the main
menu; during the first 14 items of `part_1_pda` (`grab_input` 1) no key or mouse input reaches the game, and the quit
key ends the whole sequence (`play_each_item` off: the current item is stopped with force, so its stop functions
run, and the rest is skipped); during its last item the keys bound to `use` and `inventory` are dropped and all
others reach the game. In the movies and dreams (`play_each_item` 1, `can_be_stopped` off) the quit key does
nothing until the video has ended.

## 6. `game_over`

Started at the player's death in game types 0 and 1 (2.6). Its one picture item (`length_sec` 4, `pause_state` `off`,
`guard_key` `jump`, `grab_input` 0, no sound, stop function `xr_effects.on_tutor_gameover_stop`) shows `st_game_over`
at (350, 360) 300 × 60 from 0 s, and `st_game_over_press_jump` at (350, 660) with the colour animation
`ui_pda_contacts` from 3 s, both for 10,000 s [D4b]. By 3.5 it ends once 4 s have passed and the key bound to `jump`
(primary slot, else secondary, when the sequence started) has been pressed, in either order; the quit key ends it at
once (`play_each_item` off, 2.4). Either way its stop function runs; the shipped one executes the console command
`main_menu on` [D6d]. Keys pass to the level meanwhile (`grab_input` 0).

## 7. The shipped sequences (measured)

| Sequence | Items | Ends | `pause_state` | Input | Started by |
|---|---|---|---|---|---|
| `part_1_pda` | 15 picture | each after `length_sec` (4–31 s, 1.2); the trader's voice in each | `off` | grab (last item: no grab, `use` and `inventory` dropped) | `escape_dialog.run_tutorial_pda` (dialog), `test`, `_test` |
| `part_2_binocular` … `part_pda_diary` (except `part_5_crouch_down`, `part_7_psy`) | 1 picture | after 5 or 10 s | `off` (`part_2_binocular`: none) | pass on | level logic (`run_tutorial`, `run_tutorial_if_newbie`), `_g` (thresholds, `D` 2.4), `xr_meet` |
| `pripyat_tutorial`, `agroprom_tutorial`, `bar_tutorial`, `yantar_tutorial` | 1 picture | when `use`'s key is pressed (or quit) | `on` (clock) | pass on | nothing |
| `game_over` | 1 picture | section 6 | `off` | pass on | the player's death |
| `credits_seq` | 1 picture, 701 texts | after 499 s, or quit | `on` (clock), and `pause_sound` `on` | grab | `ui_main_menu` (menu button), `xr_effects.game_credits` (after the endings) |
| dreams, `mov_…` | 1 video | when the left sound ends; quit does nothing | `on` (clock and sounds) | grab | `xr_effects`, `dialogs_aes` |

[D2, D3, D3b, D3e, D6, D6b, D6e]. Level logic: `config\scripts\esc_tutorial.ltx` starts `part_pda_diary`,
`part_3_jump`, `part_4_crouch`, `part_10_sprint`, `part_2_binocular`, `part_12_relations` only under the condition
`can_send_tutorial`, which is false while `game.has_active_tutorial()` is true; `config\misc\gulag_escape.ltx`
starts `part_12_relations` through `run_tutorial_if_newbie` [D6b, D6c]. No script, level logic or dialog starts
`part_5_crouch_down`, `part_7_psy`, `test`, `pripyat_tutorial`, `agroprom_tutorial`, `bar_tutorial` or
`yantar_tutorial` [D6e]. The shipped stop functions: `xr_effects.presentation_task` does nothing;
`xr_effects.game_credits` starts `credits_seq`; `xr_effects.after_credits` executes `disconnect` when the credits
followed an ending [D6d].

## 8. Tutorial string ids and thresholds

- The keys `crouch`, `jump`, `sprint`, `hide_weapon`, `radiation`, `relation`, `weapon`, `wound` are strings of
  `config\text\rus\string_table_tutorial.xml` and the `name` attributes of articles of
  `config\gameplay\encyclopedia_tutorial.xml` (the PDA encyclopedia's data) [D7]. The program never looks them up in
  the string table: every reference to these texts in `xrGame.dll` uses them as a configuration key, a script
  binding name, an entry of the key-action table (`jump`, `crouch`), an entry of another name table, a comparison or
  an indicator key, and none is followed by the string-table lookup [B12].
- `[tutorial_conditions_thresholds]` (`max_power` 0.75, `power` 0.1, `bleeding` 0.4, `satiety` 0.5, `radiation`
  0.1, `weapon_jammed` 0.9, `psy_health` 0.5) and the script calls it drives are `D` 2.4 [D7b]; the functions of
  `_g.script` it calls start `part_11_weakness`, `part_8_wound`, `part_6_radiation`, `part_9_weapon` and
  `part_14_overload` when the information portion `esc_trader_newbie` is held [D6, D6f].

## 9. Unestablished

- When the in-game interface reset that discards sequences happens (2.6).
- That the device's frame list runs in order of falling priority and while the game is paused (2.2; believed).
- What an empty `disabled_key` element does (3.1); none is shipped.
- What playing an absent sound file does (the sounds of `agroprom_tutorial`, `bar_tutorial`, `yantar_tutorial`, 1.4);
  no script starts these sequences.
- Whether the "game paused" text switched on by `credits_seq` in a multiplayer game is drawn (3.6).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrSound.dll`.
- Data examined: `config\ui\game_tutorials.xml`, `ui_credits.xml`, `ui_movies.xml`; the string tables of
  `config\text\rus\`; `config\gameplay\encyclopedia_tutorial.xml`; `config\system.ltx`; the level logic of
  `config\` (`.ltx`); the shipped scripts; the sequences' sound files and videos (Ogg Vorbis and Theora headers and
  page granule positions, read with a reader of the public Ogg, Vorbis I and Theora I formats).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  vtables from its run-time type information): the sequence's start, frame, drawing, advance, stop and end; both
  item kinds' reading, start, frame, render, key, playing and stop steps; the script functions `start_tutorial` and
  `has_active_tutorial`; the per-frame step of the game that discards sequences; the player's death handling; the
  interface reset; the key-to-action and action-name lookups; the references to the eight tutorial string ids. Of
  `bin\XR_3DA.exe`: the device's pause, its timers and the level's list registrations, the input device's mouse
  handling, the receiver stack. Of `bin\xrSound.dll`: sound creation (the category argument; one function decompiled
  headless with `TfDecompAt.java` on the `snd` project into `checks/hud-tutorials/out/snd_create.c`). Constants read
  from the binaries. No execution or debugging; the game was not run.
- Checks: `checks/hud-tutorials/` (`extract.py`, `run.py` → `data.py`, `bin.py`; helpers `tl.py`, `media.py`); all
  pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
- Revised 2026-12-02 (the game types in which pausing the clock takes effect, 3.6 and its gap): static analysis
  with Ghidra (headless) of `xrGame.dll` (the game type and its test) and `XR_3DA.exe` (the device pause).
  Checks PZ-1 and PZ-2 of the dirty workspace's `checks/conflicts-1950-1980/checks.py`.

## Gaps found in review

- Ending a sequence (2.4) also forgets its remembered receiver; a sequence started while an ended sequence is still
  the current one (before the per-frame step of 2.6 deletes it) therefore carries over no remembered receiver (2.6),
  and the input it does not keep goes nowhere (section 5).
- Section 7 gives no row for `test`, `part_5_crouch_down` and `part_7_psy` (items, how they end, `pause_state`,
  input).
