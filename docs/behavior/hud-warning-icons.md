# HUD: the warning icons

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **warning column**: the
column of condition icons at the right edge of the in-level HUD (weapon wear, radiation, bleeding, hunger, psy
health, invulnerability, artefact). It covers which condition drives which icon, the thresholds of
`[main_ingame_indicators_thresholds]` and the colour each threshold gives, when an icon appears and disappears,
how the column places its icons, and whether `can_sleep_static` is ever shown. It is spec 7 (`hud-warning-icons`)
of `docs/behavior/hud-scope.md`.

Builds on (cited by the short name given; not repeated here):

- `docs/behavior/hud-scope.md` (`HS`): the parts and their data (1.2, section 3 spec 7).
- `docs/behavior/hud-visibility.md` (`HV`): the main window, its parts and their attach order (2.4), when the
  main window is updated and drawn (2.3, 2.5), the indicators switch (3.1), screens, zoom and the scope picture
  (4), the `_16` choice and the remaking of the main window on a screen-ratio change (2.6).
- `docs/formats/ui-layout.md` (`UL`): the UI space and its mapping (3), windows (4), statics, their pictures, the
  texture colour and `stretch` (5), texture descriptions (6), how UI pictures are drawn (8), the vertical scroll
  list (9.1).
- `docs/behavior/player-state.md` (`PS`): the player's conditions satiety, radiation and psy health (2.3, 4.2).
- `docs/behavior/player-hits.md` (`PH`): wounds and the **total bleeding** (5.1, 5.2).
- `docs/behavior/active-slot.md` (`AS`): the **item in the hands** (the item in the active slot).
- `docs/behavior/weapon-misfires.md` (`WM`): a weapon's **condition** (conventions).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- **Single play** is game type 1; game type 0 is the state before any game (as in `AS`). The **player** is the
  player character; the main window works only while the current view object is the player (`HV` 2.4).
- A **qualifying update** is an update of the main window (`HV` 2.5) that found the current view object to be the
  player and ran when **the device's frame number** (the engine's frame counter, which increases by one per frame)
  is a multiple of 5 (section 3).
- Colours are ARGB, 8 bits per channel, written (alpha, red, green, blue) or as an 8-digit hexadecimal number
  0xAARRGGBB. **f32** arithmetic is 32-bit floating point.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data; the game was not run).
  Inferred statements are marked **derived** (follows from established facts), **believed** (with why), or
  **unestablished**.
- Bracketed ids are checks in `checks/hud-warning-icons/checks.py` of the dirty workspace
  (`python3 -I checks.py` runs them all).

## 1. The elements

### 1.1 The column

The warning column is a vertical scroll list (`UL` 9.1) made from the element `icons_scroll_view` of
`maingame.xml` (or `maingame_16.xml` by the `_16` rule, `HV` 2.6) when the main window is made; it is child 7 of
the main window (`HV` 2.4) [W2, W2b]. The main window covers the whole UI space, (0, 0) to (1024, 768) [W1c], so
the column's coordinates are UI-space coordinates.

| Attribute | `maingame.xml` | `maingame_16.xml` |
|---|---|---|
| `x`, `y` | 955, 100 | 955, 100 |
| `width`, `height` | 65, 455 | 48, 455 |
| `right_ident` (the items' x, `UL` 9.1) | 2 | 2 |
| `vert_interval` | 18 | 18 |
| `inverse_dir` | 1 (items aligned to the bottom) | 1 |
| `flip_vert` | 0 | 0 |
| `always_show_scroll` | 0 | 0 |
| `top_indent`, `bottom_indent`, `left_ident`, `scroll_profile`, `can_select` | absent: 0, 0, 0, `default`, 0 | same |

[W11]

### 1.2 The icons

Each icon is a static (`UL` 5) of `maingame.xml` / `maingame_16.xml`, read when the main window is made and hidden
at once; it is not attached to the main window but only enters the column while shown (section 4) [W1]. Which
statics the main window reads depends on the game type [W1]:

| Icon | Static | Read in | Picture (`ui_hud.xml`, texture `ui\ui_hud`) | Pixel rectangle (x, y, w, h) |
|---|---|---|---|---|
| weapon | `weapon_jammed_static` | every game type | `ui_hud_icon_weapon` | 289, 290, 64, 64 |
| radiation | `radiation_static` | every game type | `ui_hud_icon_radiation` | 97, 290, 64, 64 |
| bleeding | `wound_static` | every game type | `ui_hud_icon_drop` | 225, 290, 64, 64 |
| hunger | `starvation_static` | game types 0 and 1 | `ui_hud_icon_eat` | 161, 226, 64, 64 |
| psy health | `psy_health_static` | game types 0 and 1 | `ui_hud_icon_psycho` | 225, 226, 64, 64 |
| invulnerability | `invincible_static` | every game type | `ui_hud_icon_goodmode` | 161, 290, 64, 64 |
| artefact | `artefact_static` | game type 7 only (never in single play) | `ui_hud_icon_artefact` | 289, 226, 64, 64 |

[W1, W11, W11b]

In `maingame.xml` every icon is `x="0" y="0" width="64" height="64"` without `stretch`, so its picture is drawn at
its pixel size, 64 × 64 units (`UL` 5.3). In `maingame_16.xml` every icon is `width="48" height="64"
stretch="1"`, so it is drawn 48 × 64 units (narrowed). No icon has a texture rectangle, texture offset or
texture colour in the files, so the picture's texture colour starts white (`UL` 5.1) [W11, W11c]. The icons' own
`x` and `y` are replaced by the column's layout while they are in it (section 5).

**`can_sleep_static`** (`ui_hud_icon_sleep`, 97, 226, 64, 64; `stretch="1"` in both files) is never shown: the
main window does not read it (`HV` 2.4), and no binary of `bin\` and no script names it [W1b, W11, W11b].

## 2. The thresholds

When the main window is made it reads, from `config\system.ltx` (the only file that has the section),
`[main_ingame_indicators_thresholds]`: five keys, one per measured icon. Each value is split at commas, each item
is trimmed and read as a number (C `%f`), and the numbers are kept as a list in the file's order [W3, W3b, W3c]:

| Key | Icon | Shipped value |
|---|---|---|
| `jammed` | weapon | 0.5, 0.6, 0.7, 0.8, 0.9 |
| `radiation` | radiation | 0.1, 0.25, 0.4, 0.55, 0.7 |
| `wounds` | bleeding | 0.01, 0.2, 0.4, 0.6, 0.8 |
| `starvation` | hunger | 0.5, 0.6, 0.7, 0.8, 0.9 |
| `fatigue` | psy health | 0.3, 0.6, 0.7, 0.8, 0.9 |

A missing key is a configuration read error (`ltx-config`). The program also registers the name `invincible` with
these but never reads it from the section; the invulnerability icon has no thresholds (section 4.3) [W3].
`[tutorial_conditions_thresholds]` (`HS` 1.5) is not read by the warning column; the player's condition tests read
it for the condition tutorials [W3, W4d].

## 3. When the icons are updated

Each update of the main window (`HV` 2.5) first records whether the current view object is the player; only if
it is, and only when the device's frame number is a multiple of 5, does it do the warning work, in this order
[W4, W4b]:

1. when the frame number is also a multiple of 30: the invulnerability icon (4.3);
2. in game type 7, when the frame number is a multiple of 30: the artefact icon (4.4);
3. the weapon the column tracks (4.1) is refreshed;
4. the five measured icons in the order weapon, radiation, bleeding, hunger, psy health (4.1, 4.2).

So the measured icons change at most every fifth frame and the invulnerability icon at most every thirtieth.
Whenever the main window is not updated (indicators switch off, a scope picture up, a screen opened over the level:
`HV` 2.5, 3.1, 4) the icons keep their last state; whenever it is not drawn, neither is the column (`HV` 2.3, 2.4).
When the main window is remade (screen-ratio change, `HV` 2.6) all icons start hidden again and return at the next
qualifying update (**derived**) [W1].

## 4. Each icon

### 4.1 The measured value

At each qualifying update each measured icon takes a value *v* (an f32) [W4c, W4d, W4e, W5, W5b, W5c]:

| Icon | *v* |
|---|---|
| weapon | 1 − the condition (`WM`) of the **tracked weapon**; 0 when there is none |
| radiation | the player's radiation (`PS`) |
| bleeding | the player's total bleeding (`PH` 5.2: the mean size of the wounds, 0 without wounds) |
| hunger | 1 − the player's satiety (`PS`) |
| psy health | 1 − the player's psy health (`PS`) |

The **tracked weapon** is set at step 3 of section 3: the item in the hands (`AS`) if it is a weapon, otherwise
none. Every weapon class counts, the knife and the binoculars included; grenades, the bolt and every other item do
not [W5, W5b]. So the weapon icon describes the condition of the weapon in the hands, not whether it is jammed
(the jam is `WM`'s), and it disappears when the hands hold no weapon.

### 4.2 Threshold, colour, show and hide

For a measured icon with value *v* and its threshold list *L* (section 2), at each qualifying update [W6, W6b, W7,
W7b]:

1. **Choose a threshold *t*.** Going from the last item of *L* to the first, *t* is the first item equal to *v*; if
   none is equal, going again from the last item to the first, *t* is the first item below *v*. If neither search
   finds one, the icon has no threshold. (For the shipped lists, which ascend, *t* is the greatest threshold not
   above *v*.)
2. **No threshold:** the colour is 0x00FFFFFF (alpha 0). If the icon is shown, it is removed from the column and
   hidden; otherwise nothing changes.
3. **A threshold:** with *first* and *last* the first and last items of *L*, compute in f32
   *f* = ((*t* − *first*) / (*last* − *first*)) × 2. Then **green** = the integer part of 255 × (2 − *f*) and
   **red** = the integer part of 255 × *f* (each truncated toward zero, then capped at 255), and the colour is
   (255, red, green, 0). The icon's texture colour is set to it (it multiplies the picture, `UL` 5.1, 8); if the
   icon is hidden, it is appended at the end of the column and shown.
   **Disputed in review:** "capped at 255" is incomplete: the cap compares the truncated value as an unsigned
   32-bit integer, so a negative result (possible only for a list whose chosen threshold lies below *first*, or
   when *last* is below *first*, i.e. not for the shipped lists) also becomes 255, not its low 8 bits.

The colour thus runs from green (0, 255) at the first threshold through yellow (255, 255) at the middle of the
range to red (255, 0) at the last, and only changes at the thresholds (it depends on *t*, not on *v*). Blue is
always 0, so the picture's blue is removed. 255 × (2 − *f*) and 255 × *f* are computed on the x87 unit; for the
shipped lists every result below is the same with 24-bit and with extended precision [W12].

Colours (red, green) by threshold reached, for the shipped data [W12]:

| Icon | 1st | 2nd | 3rd | 4th | 5th |
|---|---|---|---|---|---|
| weapon (`jammed`) | 0, 255 | 127, 255 | 255, 255 | 255, 127 | 255, 0 |
| radiation | 0, 255 | 127, 255 | 255, 254 | 255, 127 | 255, 0 |
| bleeding (`wounds`) | 0, 255 | 122, 255 | 251, 255 | 255, 129 | 255, 0 |
| hunger (`starvation`) | 0, 255 | 127, 255 | 255, 255 | 255, 127 | 255, 0 |
| psy health (`fatigue`) | 0, 255 | 255, 254 | 255, 169 | 255, 84 | 255, 0 |

So, with the shipped data, an icon shows when [W12b]:

- weapon: the tracked weapon's condition is 0.5 or below (1 − condition ≥ 0.5);
- radiation: radiation is 0.1 or more (0.0999 hidden, 0.1 green, 0.3 → (127, 255), 1.0 red);
- bleeding: total bleeding is 0.01 or more;
- hunger: satiety is 0.5 or below;
- psy health: psy health is 0.7 or below.

(Each "or more / or below" is exact in f32: *v* is compared with the f32 of the listed number.)

### 4.3 The invulnerability icon

At step 1 of section 3 the icon is **on** when any of these holds; otherwise it is **off** [W8]:

- the game type is 1 and bit 0x1 of the player's flag word (the word holding the console settings
  `g_always_run` 0x4, `g_backrun` 0x10, `g_autopickup` 0x20) is set;
- the client game holds no **local player state** (below);
- the local player state carries the **invulnerability flag**.

On: its texture colour is set to 0xFFFFFFFF (white, opaque) and, if hidden, it is appended at the end of the column
and shown. Off: if shown, it is removed from the column and hidden.

In single play [W8b, W8c, W8d, W8e, W8f]:

- bit 0x1 of the player's flag word is never set: the word starts at 0, the program changes only its bits 0x4 and
  0x40 itself, and the only console settings on it are the three masks above. No console setting turns
  invulnerability on in this edition.
- The invulnerability flag of a player state is set only by the multiplayer servers (deathmatch, team deathmatch,
  artefact hunt) and by the script method `setFlag`, which only the multiplayer scripts `game_last`,
  `game_last_sv` use (and `lua_help` lists); a new player state starts with no flags.
- The **local player state** is none when the client game is made; the client game's import of the server's game
  state sets it to the imported state that carries the "local" flag, and the single-play server's export marks
  the receiving client's state as local.

So during single play the icon is off (**derived**) once the client game has imported the server's game state; it
would be on (white) at a qualifying update before that import. Whether a qualifying update can run before the
first import in single play is **unestablished** (believed not: the HUD's main window needs the player object,
which the level gets from the server after the game configuration).

### 4.4 The artefact icon

Only in game type 7 (artefact hunt), every 30th frame: on (white, as 4.3) while the client game holds an
artefact-hunt value of its own, off otherwise [W9]. It is never read or shown in single play (section 1.2); the
multiplayer rule is not specified further here.

## 5. The column's layout and drawing

The column is the scroll list of `UL` 9.1. Shown icons are its items, in the order in which they were appended
(section 4): an icon that appears goes to the end; one that disappears is taken out and the others close up
[W7b, W7d]. Every change marks the layout for recalculation, which happens before the column is next updated or
drawn [W7b, W10, W10b]:

- item *j* (0-based, in list order) is placed at x = `right_ident` = 2 and
  y = `top_indent` + `vert_interval` + Σ over earlier items (height + `vert_interval`) within the item block;
- the item block is `top_indent` + `bottom_indent` + Σ (height + `vert_interval`) high; with `inverse_dir` = 1 it
  is placed so that its bottom is the column's bottom: block top = column height − block height.

With *n* icons shown (each 64 high, `vert_interval` 18, column height 455), item *j* has its top at
y = 100 + 455 − 82*n* + 18 + 82*j* and its left at x = 955 + 2 = 957 in UI space; the last item's bottom is at 555,
the column's bottom (**derived**) [W12c]. So the column fills from the bottom up: the icon shown longest is at the
top, the newest at the bottom. Examples [W12c]:

| *n* | Tops of the icons (y), first appended first |
|---|---|
| 1 | 491 |
| 2 | 409, 491 |
| 5 | 163, 245, 327, 409, 491 |

Drawing (`UL` 9.1) [W10b, W10c]: items that intersect the column's rectangle are drawn, clipped to it. The pictures
are 64 wide from x = 957 in `maingame.xml` (the column ends at 1020, so the icons' rightmost unit column is clipped)
and 48 wide in `maingame_16.xml` (the column ends at 1003: 2 units clipped) (**derived**). The scroll bar (scroll
profile `default`, not specified here) is drawn only when the item block is taller than the column, i.e. with six or
more icons (6 × 82 = 492 > 455); then the block's top is above the column (y = 63), the first icon's top at 81 is
clipped at the column's top (100), and the scroll bar only follows the block (it does not move it). In single play
at most five icons are shown (section 4.3), so no scroll bar appears there (**derived**).
**Disputed in review:** this holds only once the client game has imported the server's game state; before that
the invulnerability icon can be on (4.3, left unestablished), so the bound of five is unestablished for that case.

## 6. Worked example

The player holds a pistol of condition 0.45, has radiation 0.3, no wounds, satiety 0.6 and psy health 1.0. At the
first qualifying update (none shown before): the invulnerability icon stays off; the weapon icon (*v* = 0.55, so
*t* = 0.5, the first threshold) is appended with (0, 255), green; radiation (*t* = 0.25) is appended with
(127, 255); bleeding (*v* = 0) stays hidden; hunger (*v* = 0.4) stays hidden; psy health (*v* = 0) stays hidden. The column holds weapon (top 409) above radiation (top 491) [W12b, W12c]. When the player
later puts the pistol away (once the active slot is none, `AS` 3), the next qualifying update finds no tracked weapon (*v* = 0), removes the weapon icon,
and the radiation icon moves down to the single-icon place (top 491).

## 7. Unestablished and believed

- Whether a qualifying update can run before the client game's first import of the server's game state in single
  play, which would show the invulnerability icon (white) until the next 30th-frame test (4.3): **unestablished**.
- A threshold list with a single item gives *f* = 0/0 (not a number); the truncations then yield the x87 "integer
  indefinite" value, whose low 8 bits are 0, so the colour would be (255, 0, 0, 0), opaque black (**believed**, from
  the processor's documented handling of an invalid conversion with the default masked exceptions). No shipped list
  has one item.
- The artefact icon's multiplayer condition (4.4) is not specified.
- The look of the scroll bar (profile `default`) is `UL`'s and not specified here.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binary `bin\xrGame.dll`; for the frame counter `bin\XR_3DA.exe`; every binary of `bin\` for the
  name scan.
- Data examined: `config\ui\maingame.xml`, `maingame_16.xml`, `ui_hud.xml`; `config\system.ltx`
  (`[main_ingame_indicators_thresholds]`) and every `.ltx` of `config\` for the section; the shipped scripts (name
  scans for `can_sleep_static`, `setFlag`, `resetFlag`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  vtables from its run-time type information; constants and instruction bytes read from the binary): the main
  window's set-up and update, its warning-icon colour routine, the scroll list's set-up, layout and drawing, the
  static's colour setters, the player's condition object and its total bleeding, the item in the active slot and
  the weapon cast, the item condition getter, the player flag word and its writers, the player states' flags and
  their writers, the client game's state import and the server's export, the client's game-state message. No
  execution or debugging; the game was not run.
- The checks in `checks/hud-warning-icons/checks.py` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The order within a frame of the player's condition update (`PS` 4.1), the item-in-the-hands update (`AS` 3) and
  the main window's update is not stated, so whether the icons reflect this frame's or the previous frame's values is
  neither established nor marked unestablished.
