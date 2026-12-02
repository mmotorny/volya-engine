# HUD: the binoculars' target frames

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **target frames**: the
frames the binoculars draw, while the player looks through them, around the creatures the player sees, and the
sound played when a new one is found. It is spec 16 (`hud-binocular-frames`) of `docs/behavior/hud-scope.md`
(section 3) and owns the names section 5 gives spec 16: `vision_present`, `vis_frame_speed`, `vis_frame_color`,
`found_snd` of `config\weapons\w_binoc.ltx` and the picture `ui\ui_enemy_frame`.

Builds on (not repeated):

- `docs/behavior/weapon-zoom.md` (`WZ`): the binoculars' zoom in and zoom out, which make and remove the frames (4),
  the zoomed flag and the zoom progress *k* (1, 5).
- `docs/behavior/hud-zoom.md` (`HZ`, spec 15): when the binoculars' interface is drawn (2) and the zoom picture
  drawn over the frames.
- `docs/behavior/creature-vision.md` (`CV`): the player's sight watcher and its seen records (5.1, 7), `see(obj)`
  (6), living entities (4.4).
- `docs/behavior/script-api-relations-community-and-ranking.md` (`Q`): the attitude of a character towards another
  (4.4) and `[game_relations]`'s thresholds (4.1).
- `docs/behavior/view-projection.md` (`VP`): the view-projection matrix **VP** and row-vector convention (1);
  `docs/behavior/explosion-damage.md` (conventions): an object's **transform** and **model box**.
- `docs/behavior/player-movement.md` (`PM`): the display frame time `dt_f` (3.2).
- `docs/behavior/sound-positional.md` (`SP`): sounds, emitters, play at a position with the 2D flag (3, 7.3).
- `docs/formats/ui-layout.md` (`UL`): the UI space and scale (3), picture geometry (5.3), texture ids and paths
  (5.2, 6), `hud\default` (8).
- `docs/behavior/hud-first-person-model.md` (`HF`): the item's **client update** (conventions).

Conventions:

- The **binoculars** are an object of class id `WP_BINOC` (single player: `wpn_binoc` only [K1b]). **Held**: the
  binoculars have a holder (`WZ` 4's "when held").
- The **player** is the player's character. **Single play** is the game type of the single-player game (types 0
  and 1); other game types are network games, outside this edition's single-player game.
- A **living kind** is an object that has health of its own: the player, stalkers, the trader and every monster
  class; crows and physics objects are not [S2c]. **Alive**: its health is above 0. **Monster**: a living kind of a
  monster class; stalkers, the trader and the player are not. **Character**: a living kind that is not a monster
  (each has an inventory) [S2c].
- Colours are 32-bit **a r g b** values (alpha in the top byte).
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/hud-binocular-frames/checks.py` of the dirty workspace (`python3 -I checks.py`; it reads the
  files `checks/hud-zoom/extract.py` extracts).

## 1. Keys

| Key (binoculars' section) | Read | Meaning | `wpn_binoc` [K1b, K2b] |
|---|---|---|---|
| `vision_present` | boolean, required; when the section is read (after the magazine weapon's keys) [K1] | whether the binoculars have target frames | `true` |
| `vis_frame_speed` | float, required; when the frame set is made [K2] | homing speed *s* (section 4.3) | 4 |
| `vis_frame_color` | colour (r, g, b, a floats), required; when the set is made [K2] | the frames' colour (sections 3, 4.4) | 0.7, 0.7, 0.7, 1.0 |
| `found_snd` | sound name, required; when the set is made [K2] | the **found sound** (section 2) | `detectors\DA-2_beep1` (`sounds\detectors\da-2_beep1.ogg`, `gamedata.db5`) |

Only `wpn_binoc` and the multiplayer `mp_wpn_binoc` have `vision_present` [K1b].

## 2. The frame set

The binoculars keep at most one **frame set**: a list of **frames** (empty when made) and the found sound, a sound
made from `found_snd` (`SP`) [K2].

- **Made** at the binoculars' zoom in, when they are held, not yet zoomed, `vision_present` is true and they have
  no set (`WZ` 4) [L1].
- **Removed** at the binoculars' zoom out with *k* ≥ 1 (`WZ` 4), when the binoculars go offline (**believed**: the
  weapon's clean-up step that also releases its light and hud state, which the binoculars extend), and when they
  are deleted [L1, L1b]. Removing it discards the found sound and deletes every frame [L1c]. A zoom out with *k* < 1
  keeps the set (`WZ` 4), so it is reused at the next zoom in with its frames as they were.

## 3. A frame

A frame belongs to one creature and holds [F1, F1b, S3]:

- the creature;
- a **rectangle** (left *l*, top *t*, right *r*, bottom *b*) in UI units, at first (0, 0, 1024, 768): the whole
  screen;
- a **lost** mark and a **locked** mark, both clear at first;
- its speed *s* (`vis_frame_speed`);
- four **corner pictures**, each a UI picture of the file `textures\ui\ui_enemy_frame.dds` (32 × 32, DXT3; the name
  `ui\ui_enemy_frame` is not a texture id, so it is a path, `UL` 5.2; the texture description `ui_enemy_frame` of
  `ui_old_textures.xml` is not used) with shader `hud\default`, 16 × 16 units, no stretch [F1, F1c, F1d, F1e]:

| Corner picture | Texture rectangle (pixels) | Placed at (section 4.5) |
|---|---|---|
| 1st, top-left | (0, 0)–(16, 16) | (*l* + 2, *t* + 2) |
| 2nd, bottom-left | (0, 16)–(16, 32) | (*l* + 2, *b* − 14) |
| 3rd, top-right | (16, 0)–(32, 16) | (*r* − 14, *t* + 2) |
| 4th, bottom-right | (16, 16)–(32, 32) | (*r* − 14, *b* − 14) |

**Colour when made** [S3, S3b, F1b]: each component of `vis_frame_color` × 255 (single precision), rounded down and
kept within 0 … 255, packed a r g b; then the alpha is replaced by 0x80. All four pictures get it. `wpn_binoc`:
0.7 × 255 = 178.49998 → 178, so 0x80B2B2B2 (grey, half transparent).

## 4. The update

### 4.1 When

In each client update of the binoculars (`HF`): first the client update common to the magazine weapons; then, when they are
held, zoomed, *k* ≥ 1 and the frame set exists, the set's update [S1]. It needs the player (in single play the
player's character; in network games the level's current entity as a player); without one nothing happens [S1b].

### 4.2 The set's update [S2, S2b, S3, S4]

1. Every frame is marked lost.
2. For each seen record of the **player's sight watcher** (`CV` 5.1, 7), in the list's order: if the watcher sees
   its object now (`CV` 6, `see(obj)` on the player) and the object is a living kind and alive [S2, S2b]:
   - if a frame of that creature exists, its lost mark is cleared;
   - otherwise a **new frame** is appended for it (section 3), and the found sound is played at position (0, 0, 0)
     with the 2D flag, no owner and no delay (`SP` 3, 7.3) — only when the sound has no emitter (`SP`: it is not
     playing), so a found sound already playing is not restarted [S3].
3. The list is sorted by an order of no meaning to the game (the frames' own identities; in the original their
   memory addresses) [S4].
4. While the list's last frame is marked lost, it is deleted [S4].
5. Every remaining frame is updated (4.3), in list order [S4].

So a frame whose creature is no longer seen is deleted only when every frame after it in that order is lost too;
otherwise it stays, and its update (4.3) clears its lost mark when its box is drawable, so it keeps following its
creature and is drawn (**unestablished** in effect: the order depends on memory addresses). A creature seen again
while its frame still exists keeps that frame (no found sound).

### 4.3 A frame's update [F2, F2b, F2c, F2d, F3, F3b, F3c]

1. The frame is marked **not drawn** (the lost mark, section 4.2, doubles as this mark).
2. The 8 corners of the creature's model box (local frame) are mapped with *M* = *X* · **VP** (*X* the creature's
   transform, **VP** the view-projection the device holds when the update runs): (*x*, *y*, *z*, *w*) = (*p*, 1) ·
   *M*, then *x* / *w*, *y* / *w*. Their minimum and maximum give *x*₀ … *x*₁ and *y*₀ … *y*₁ (single precision; no
   special case for corners behind the eye, *w* ≤ 0).
3. If the box lies wholly off the screen square (*x*₁ < −1, or *x*₀ > 1, or *y*₁ < −1, or *y*₀ > 1) or covers all
   of it (*x*₀ ≤ −1, *x*₁ ≥ 1, *y*₀ ≤ −1 and *y*₁ ≥ 1), the update ends: the frame stays not drawn and nothing else
   changes.
4. The **target** in UI units: left (*x*₀ + 1) · 512, right (*x*₁ + 1) · 512, top (1 − *y*₁) · 384, bottom (1 −
   *y*₀) · 384.
5. If the frame is locked, its rectangle becomes the target. Otherwise each side moves toward its target:
   *v* ← (*target* − *v*) · `dt_f` · *s* + *v* (in this order, single precision; `dt_f` of `PM` 3.2, 0 while paused);
   then, when every side is within 2 units of its target (|*target* − *v*| < 2, compared after the move), the frame
   becomes **locked** and its **lock colour** is set (4.4).
6. The corner pictures are placed (section 3) from the rectangle, and the frame is marked drawn.

There is no upper bound on `dt_f` · *s* here (with *s* = 4 and `dt_f` ≤ 0.1, at most 0.4 of the distance per
update).

### 4.4 The lock colour [F3c, F4, F4b, F4c]

Once, when the frame locks: the first corner picture's colour with its alpha made 0xFF (with `wpn_binoc`:
0xFFB2B2B2, opaque grey); but when the player exists and the creature is a character (not a monster):

- single play: by the creature's relation to the player, from the attitude of the creature towards the player
  (`Q` 4.4) with `[game_relations] attitude_neutal_threshold` −400 and `attitude_friend_threshold` 500 (`Q` 4.1's
  thresholds, read once): attitude exactly −2,147,483,647 → neutral; below −400 → enemy; below 500 → neutral;
  otherwise friend.

| Relation | Colour |
|---|---|
| friend | 0xFF00FF00 (green) |
| neutral | 0xFFFFFF80 (pale yellow) |
| enemy | 0xFFFF0000 (red) |

- network games: 0xFFFF0000 when the game type's own test of the two answers true, else 0xFF00FF00 (that test is
  **unestablished** here; outside the single-player game).

The colour goes to all four pictures. So a monster's frame ends opaque `vis_frame_color`, a character's in its
relation colour; before locking every frame is the half-transparent `vis_frame_color`.

## 5. Drawing

In the binoculars' interface drawing (`HZ` 2: the item in the player's active slot, in first-person view), when the
binoculars are held, zoomed, *k* ≥ 1 and the frame set exists: every frame marked drawn draws its four corner
pictures, 1st to 4th, frames in list order; then the zoom picture is drawn (`HZ` 3), over them [G1]. Each corner
picture is drawn as a `UL` 5.3 picture of 16 × 16 units at its position with its texture rectangle (texture
coordinates = rectangle / 32) and its colour as vertex colour (`UL` 8) [F1, F1e].

Updating (section 4) and drawing are separate: whether a frame's drawing sees that frame's update or the previous
one's is the order of the client updates and the HUD's drawing in a frame (**unestablished** here, spec 2, issue
#169).

## 6. Worked example

A creature whose box projects to the target (480, 300)–(544, 460), steady 60 frames per second (`dt_f` = 1/60),
`wpn_binoc` (*s* = 4) [X1, X1b]: the new frame starts at (0, 0)–(1024, 768), half-transparent grey, with the found
sound; after the first update its rectangle is (32, 20)–(992, 747.467) (each side moves 4/60 of its distance);
it locks at the 80th update (about 1.33 s), taking its lock colour (green for a friend); then its corner pictures
sit at (482, 302), (482, 446), (530, 302) and (530, 446), each 16 × 16 units.

## 7. Unestablished and believed

- The order of the frames after sorting (memory addresses), and so how long a frame of a creature no longer seen
  stays (section 4.2).
- What a frame does when its creature is destroyed while the frame exists (the frame keeps the creature).
- Whether a creature's model box follows its animation (`explosion-damage.md` conventions).
- Whether **VP** at the update is the current frame's or the previous frame's, and whether a frame's drawing sees
  that frame's update (spec 2, issue #169).
- Whether the HUD switches or open screens hide the frames (spec 2, issue #169).
- The network games' colour test (section 4.4).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (`wpn_binoc`, `mp_wpn_binoc`: `vision_present`, `vis_frame_speed`,
  `vis_frame_color`, `found_snd`; `[game_relations]` thresholds), `textures\ui\ui_enemy_frame.dds` (header),
  `config\ui\*.xml` (texture description ids), `sounds\detectors\da-2_beep1.ogg` (presence).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information; a numeric emulation of the colour conversion and the
  homing): the binoculars' reading, zoom in and out, client update, interface drawing, going offline; the frame
  set's making, update, sort and removal; a frame's making, update, lock colour and placement; the UI picture's
  set-up and drawing; the player's sight watcher and its `see` test; the creature kind tests; the relation from the
  attitude. No execution or debugging; the game was not run.
- The checks in `checks/hud-binocular-frames/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
