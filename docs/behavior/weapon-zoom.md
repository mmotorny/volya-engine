# Weapon zoom and aiming

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of zooming (aiming) with a
weapon held by the player: the actions `wpn_zoom`, `wpn_zoom_inc` and `wpn_zoom_dec` (and the binoculars'
`wpn_fire`), `zoom_enabled`, the zoom factor with and without a scope (`scope_zoom_factor`, `max_zoom_factor`, the
binoculars' zoom steps), zooming in and out and what else zooms a weapon out, the player's aiming flag and the zoom
progress, the first-person model's aim offset (`zoom_offset`, `zoom_rotate_x`, `zoom_rotate_y`, their `grenade_`
and `grenade_normal_` variants, `zoom_rotate_time`), zoomed idle, zoom inertia (`[zoom_inertion_effector]`) and
where `holder_fov_modifier` and `holder_range_modifier` act. It is WP-11 of `docs/behavior/weapons-scope.md`
(section 3) and owns the names section 5 gives WP-11.

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (`WS`): kinds (1), hand states, take out and put away (2), the busy flag and
  idle's entry (4, 4.1), the idle choices (5).
- `docs/behavior/view-projection.md` (`VP`): the camera managers, the smoothing and the camera effects (1), the
  player's field of view from the zoom factor and the zoom progress (3.1), the view matrix (1.1).
- `docs/behavior/active-slot.md` (`AS`): how a press or release reaches the item in the hands (4.1), the mouse
  wheel (5.2).
- `docs/behavior/weapon-reloading.md` (`WR`): the attempt to reload and the empty state's entry (3).
- `docs/behavior/player-movement.md` (`PM`): aiming in the movement rules (4.1, 4.3, 4.4), the display frame time
  `dt_f` (3.2).
- `docs/behavior/creature-vision.md` (`CV`): the item factors (3.3).
- `docs/formats/sav.md` (`sav`): the weapon's zoom byte (7.4); `docs/formats/ltx-config.md`: reading keys
  (booleans, floats, vectors of 3 floats).
- `docs/behavior/zone-idle-effects.md` 6.1: the frame's elapsed milliseconds.

Conventions:

- The **player** is the player's character; **the weapon** is an object of one of the 17 weapon class ids; kinds as
  `WS` 1. Its **hud section** and **first-person model** as `WS` (conventions).
- A **scope is fitted** when the weapon's `scope_status` is 1 (permanent), or 2 (attachable) with a scope attached
  (PS-15).
- Owners of related behaviour: the scope picture HUD 15 and what zooming hides HUD 2 (`hud-scope`), the
  binoculars' target frames HUD 16, the first-person model's placement and inertia HUD 26, the fire dispersion
  WP-4, grenade mode WP-12, the knife's attacks WP-20, addons PS-15, the weapon's saved state PS-14, sounds S19.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe` and the game data); the game was
  not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/weapon-zoom/checks.py` of the dirty workspace
  (`python3 -I checks.py`).

## 1. Zoom state

Every weapon reads `zoom_enabled` from its section as a boolean, without a default (a missing key is a reading
error) [Z1]. 65 of the 66 weapon sections set it true; `wpn_knife` sets it false [Z1b].

A weapon keeps [Z2]:

| Value | At creation | Meaning |
|---|---|---|
| zoomed | false | the weapon is zoomed (aiming) |
| current zoom factor | 67.5 | the factor `VP` 3.1 turns into the field of view (× 0.75) while zoomed |
| zoom progress | 0 | 0 … 1, how far the first-person model has moved into its aim position (section 5) |

## 2. The actions

Every kind but the knife hands each action reaching it (`AS` 4.1) to a common handling first; what that handling
does not take goes on to the kind's own handling (`WS`, `WR`, WP-2) [A1d]. The common handling:

**`wpn_zoom` (33)**, when `zoom_enabled` is true [A1, A1b]:

1. A press while the weapon is not busy (`WS` 4): the weapon **zooms in** (section 4).
2. Otherwise (a release, or a press while busy): if the weapon is zoomed, it **zooms out** (section 4).

The action is taken in both cases. With `zoom_enabled` false the action is not taken (the knife's second attack,
WP-20). So the weapon is zoomed while the button is held; a press while busy zooms out instead of being ignored.
The default key is the right mouse button (`weapons-scope` 1.2).

**`wpn_zoom_inc` (34) and `wpn_zoom_dec` (35)**: taken by a weapon with `zoom_enabled` true while it is zoomed,
press and release alike, each running its **zoom step**; otherwise not taken [A2]. The steps do nothing except in
the binoculars (section 3.2) [A2b]. The mouse wheel offers `wpn_zoom_dec` for a positive total and
`wpn_zoom_inc` for a negative one, as a press (`AS` 5.2) [A2c]; so while any zoom-enabled weapon is zoomed the
wheel never changes slots.

**Binoculars**: `wpn_fire` (32) acts exactly as `wpn_zoom` above (were `zoom_enabled` false, it would not be taken); every other action, `wpn_zoom` included, as for a magazine weapon [A3].

**The zoom seed**: whenever `wpn_zoom` (press or release) reaches the player's inventory, the player records the
level's asynchronous server time, a millisecond count (section 7 uses it) [A4].

## 3. The zoom factor

### 3.1 Factors and their setup

The weapon's **zoom factor** is `VP` 3.1's: the **scope factor** when a scope is fitted, otherwise the **sight
factor**; a launcher-capable rifle in grenade mode with a launcher fitted uses the sight factor [F1]. The two are set
up [F1b]:

- sight factor: `ironsight_zoom_factor` of the weapon's section, 50 when absent; but when no scope is fitted and
  `zoom_enabled` is true, the weapon's `scope_zoom_factor`;
- scope factor: with `scope_status` 2 and a scope attached, `scope_zoom_factor` of the attached scope's section
  (`scope_name`); with `scope_status` 1, the weapon's own `scope_zoom_factor`.

The setup runs when the weapon's section is read, when it comes online and whenever event 22 changes its addon
state (PS-15) [F1c]. No section has `ironsight_zoom_factor` [F2]. Of the 65 zoom-enabled sections [F2, F2b]:

| `scope_status` | Sections | Zoom factor (fov while zoomed, `VP` 3.1) |
|---|---|---|
| 0 | 41 | own `scope_zoom_factor`: 55 in 27 (fov 41.25), 50 in 14 (fov 37.5) |
| 1 | 17 | own `scope_zoom_factor`: `wpn_binoc` 7.5; `wpn_svd_m1` 10; `wpn_gauss`, `wpn_svd`, `wpn_svu`, `wpn_vintorez` 15; `wpn_abakan_m1`, `wpn_sig_m2` 20; `wpn_l85`, `wpn_l85_m1`, `wpn_l85_m2`, `wpn_rpg7` 30; `wpn_fn2000`, `wpn_fn2000_arena`, `wpn_g36`, `wpn_g36_arena` 33.3; `wpn_lr300_m1` 50 |
| 2 | 7 (`wpn_abakan`, `wpn_abakan_m2`, `wpn_ak74`, `wpn_ak74_arena`, `wpn_ak74_m1`, `wpn_lr300`, `wpn_val_m1`) | 50 without a scope (fov 37.5); 30 with either scope addon (fov 22.5) |

[X1b] **RPG-7**: reading its section sets the scope factor to `max_zoom_factor` (5, `wpn_rpg7` only) after the
common setup; but an object is created and its section read before it comes online, and coming online runs the
setup again, so in play the RPG-7 aims with its `scope_zoom_factor` 30 (fov 22.5) [F1d, F1e]. (This settles
`VP` 3.1's open question.)

### 3.2 The binoculars' zoom steps

With *s* the scope factor (7.5 for `wpn_binoc` [I3d]) [A2d]:

- `wpn_zoom_inc`: current factor − (67.5 − *s*) · 0.7 · (1/3); `wpn_zoom_dec`: current factor + the same amount
  (float arithmetic, the constants f32(0.7) and f32(1/3));
- then kept within *s* … 67.5 − (67.5 − *s*) · 0.3: below *s* becomes *s*, above the upper bound becomes it.

For `wpn_binoc`: steps of 14, between 7.5 and 49.5; from 7.5, wheel turns giving positive totals reach 21.5, 35.5
and 49.5 (fov 16.125, 26.625, 37.125), negative totals step back down [A2e]. So the wheel turned to a positive total
(**believed**: away from the user, `AS` 5.2) widens the view. (This settles `VP` 3.1's "which input gives which
step".)

## 4. Zooming in and out

**Common** (the knife's; no action reaches it, its zoom not being enabled, but loading a saved knife does, below) [I1, I1b]: zoom in makes the weapon zoomed, sets
the current factor to the zoom factor (3.1) and switches the first-person model's inertia off (the switch HUD 26's
inertia step tests besides `allow_inertion`); zoom out, unconditionally, makes it not zoomed, sets the current
factor to 67.5 and switches the inertia on.

**Every kind but the knife and the binoculars** [A1c, I2, I2b, I2c, I2d]:

- Zoom in: as the common one; then, if the hand state is idle (0), idle's entry runs again (`WS` 4.1); then, if the
  holder is the player: unless the player's camera manager (`VP` 1, the player's own) already has a camera effect of
  kind 5, a new **zoom inertia** effect (section 7) is added to it and reads the weapon's keys; the kind-5 effect
  then gets the zoom seed (2).
- Zoom out, only when the weapon is zoomed: not zoomed, current factor 67.5, inertia on; idle again when the hand
  state is idle; if the holder is the player, the kind-5 effect is removed from the player's camera manager.

**Binoculars** [I3, I3b, I3c]:

- Zoom in: when held and not yet zoomed: `snd_zoomout` is stopped, `snd_zoomin` played (S19) and, when
  `vision_present` is true, the target frames are created (HUD 16) unless they exist; then the zoom in above; then
  the current factor becomes the **remembered factor**.
- Zoom out: when held, zoomed and the zoom progress is at least 1: `snd_zoomin` is stopped, `snd_zoomout` played,
  the target frames removed and the current factor remembered; then the zoom out above (which acts whatever the
  progress). So zooming out earlier keeps the previous remembered factor, plays no sound and leaves the target
  frames.
- The remembered factor becomes the scope factor when the binoculars come online; a saved game carries it in the
  binoculars' record (`sav` 7.4). `wpn_binoc`: `snd_zoomin` `weapons\binoculars_zoomin`,
  `snd_zoomout` `weapons\binoculars_zoomout`, `scope_status` 1, `scope_zoom_factor` 7.5 [I3d].

**What else zooms out** [O1, O1b, O1c, O1d]:

| Occasion | |
|---|---|
| put away (`WS` 2) | zoom out |
| every attempt to reload and the empty state's entry (`WR` 3) | zoom out |
| being taken by a holder | zoom out |
| leaving the holder (`WS` 2) | only the zoomed flag is cleared: the current factor, the inertia switch and the player's kind-5 effect stay (until a later zoom out of a zoomed weapon) |
| loading a saved weapon (`sav` 7.4) | the zoom byte becomes the zoomed flag; then 0 runs zoom out (for every kind but the knife a no-op, the flag being clear already), any other value zoom in |

## 5. The aiming flag and the zoom progress

**Aiming flag.** Each update of the player clears the player's aiming flag, runs the camera step of `VP` 3.1
(field of view and camera update), and then, when the item in the active slot is a weapon and is zoomed, updates
the zoom inertia effect (section 7) and sets the flag [P1]. The movement tests read this flag (**believed**: it is
the "aiming" of `PM` 4.1, 4.3 and 4.4) [P1b].

**Placement update.** In each client update of a weapon (`WS` 3.2), after the end-report check, the first-person
model's placement runs when the weapon has a first-person model and its first-person drawing mode is on; it takes
the player's camera matrix (rows: right, up, direction, position, `VP` 1.1), applies the model's inertia step (HUD
26), then the **aim step** below, then the model's own placement (HUD 26) [P2e, M2c]. What switches the drawing
mode on is **unestablished** (no write of it was found in the weapon code; **believed**: on while the player holds
the weapon in the first-person view) [P2f].

**Aim step** [P2, P2b, P2c, P2d]: only when the weapon's holder is the player; with *k* the zoom progress and *T*
the **rotate time** (0.25 s, or the hud section's `zoom_rotate_time` when present, read with the aim offset; no
section has it):

1. If the aiming flag is set, or *k* > 0: the aim offset (section 6) is applied with the current *k*; otherwise
   nothing happens (and *k* stays 0).
2. Then *k* += `dt_f` / *T* when the flag is set, *k* −= `dt_f` / *T* when it is clear, and *k* is kept within 0 …
   1. `dt_f` is the display frame time of `PM` 3.2 (0 while paused).

So the model moves into its aim position over 0.25 s after zooming in and back over 0.25 s after zooming out; at a
steady 60 frames per second *k* grows by 1/15 per update and reaches 1 at the 15th [X1]. (This settles `VP` 3.1's
"how the zoom progress advances".) Whether the aim step of a frame sees that frame's aiming flag or the previous
frame's depends on the order of the player's update and the weapon's client update, **unestablished**.

**Uses of the progress** besides the aim step:

- the field of view with a scope picture: 67.5 until *k* reaches 1 (`VP` 3.1);
- the scope picture is drawn (HUD 15) only while the weapon is zoomed with *k* ≥ 1 [P3b];
- while zoomed with *k* ≥ 1, a scope picture in use in the current mode and present, the first-person model is not
  drawn; otherwise it is drawn as HUD 26 decides [P3];
- the binoculars' zoom out (section 4).

## 6. The aim offset of the first-person model

**Keys** [M1, M1b, M1c, M1d]. From the hud section, with a **prefix**: *prefix*`zoom_offset` (a vector of 3
floats), *prefix*`zoom_rotate_x`, *prefix*`zoom_rotate_y` (floats, radians), each without a default (missing:
a reading error). They are read:

- with no prefix, when the weapon's section is read, if `zoom_enabled` is true and the weapon has a first-person
  model;
- by the launcher-capable rifles (`WP_AK74`, `WP_GROZA`), again at each setup of section 3.1 when
  `grenade_launcher_status` is 2: prefix `grenade_` in grenade mode, else `grenade_normal_` when the launcher is
  attached, else none;
- by them again whenever grenade mode is switched (WP-12): prefix `grenade_` in grenade mode, else
  `grenade_normal_` when `grenade_launcher_status` is 2, else none.

So with `grenade_launcher_status` 1 the rifle uses the unprefixed keys in normal mode and `grenade_` in grenade
mode. The data has every needed key: the 32 hud sections of the zoom-enabled weapons have the unprefixed three; the
7 sections with launcher status 2 (`wpn_ak74`, `wpn_ak74_arena`, `wpn_ak74_m1`, `wpn_lr300`, `wpn_lr300_m1`,
`wpn_sig550`, `wpn_sig_m2`) also both prefixed sets; the 6 with status 1 (`wpn_abakan_m2`, `wpn_fn2000`,
`wpn_fn2000_arena`, `wpn_groza`, `wpn_groza_arena`, `wpn_groza_m1`) the `grenade_` set [M3].

**Applying it** with progress *k* to the matrix of the placement update (rows *r*₀ right, *r*₁ up, *r*₂ direction,
*p* position), with *o* = `zoom_offset`, *a* = `zoom_rotate_x` · *k*, *b* = `zoom_rotate_y` · *k* [M2, M2b]:

    Rx(a) = [[1, 0, 0], [0, cos a, sin a], [0, −sin a, cos a]]
    Ry(b) = [[cos b, 0, −sin b], [0, 1, 0], [sin b, 0, cos b]]
    [r₀'; r₁'; r₂'] = Rx(a) · Ry(b) · [r₀; r₁; r₂]       (rows as a 3 × 3 matrix)
    p' = p + k·o.x · r₀ + k·o.y · r₁ + k·o.z · r₂       (the rows before rotating)

The fourth column stays 0, 0, 0, 1. The model's own placement (HUD 26) is then applied in this frame.

Examples [M3b, X1c]: `wpn_ak74_hud` `zoom_offset` −0.1124, 0.0168, −0.115, `zoom_rotate_x` 0.0002,
`zoom_rotate_y` 0.0175 (1.003°); `grenade_zoom_offset` −0.0396, −0.4331, 0; `grenade_normal_zoom_offset` −0.1125,
0.014, 0. `wpn_binoc_hud` −0.2386, 0.1536, 0 with `zoom_rotate_y` 0.324 (18.56°). `wpn_svd_hud` −0.02, −0.03, 0.03.

## 7. Zoom inertia

A camera effect of kind 5 in the player's camera manager (section 4) that sways the view while aiming; it changes
only the direction (`VP` 1, step 3: it gets position, direction, up, fov, far and aspect, and the direction is
renormalised after the effects) and never finishes [E3, E3d].

**Keys** [E1, E1b]. When made, the effect reads six keys from `[zoom_inertion_effector]`; when added by a zoom in
(section 4) it reads them again from the weapon's section with the prefix `ezi_`. Each key is read as *prefix* +
key from the given section when present there, else as the key from `[zoom_inertion_effector]`:
`camera_move_epsilon` *ε*, `disp_min`, `speed_min`, `zoom_aim_disp_k`, `zoom_aim_speed_k` (floats) and
`delta_time` *Δ* (milliseconds, unsigned integer). When made, its radius *R* is `disp_min` and its speed
`speed_min` (of `[zoom_inertion_effector]`), its offsets and timer 0.

**Parameters** [E2, E2b]: in each player update with the active weapon zoomed (section 5), *R* = max(`zoom_aim_disp_k`
· *D*, `disp_min`) and the speed = max(`zoom_aim_speed_k` · *D*, `speed_min`), *D* the weapon's current fire
dispersion (WP-4). The speed has no effect: only a value the effect never reads depends on it.

**Processing**, each time the player's camera manager runs its effects, with *d* the direction given to the effect
[E3, E3b, E3c]:

1. *moved*: some component of *d* differs by at least *ε* from the direction recorded the previous time.
2. If the timer is 0: start = current offset, and a new target is chosen. Otherwise, while the timer is above *Δ*:
   timer −= *Δ*, start = target, a new target is chosen.
3. *f* = timer / *Δ*; current offset = start · (1 − *f*) + target · *f*.
4. *d* is recorded; unless *moved*, *d* += current offset.
5. timer += the frame's elapsed milliseconds (`zone-idle-effects` 6.1).

A new target: x, then y = *n* · (*R*/2 − (−*R*/2)) · f32(1/32767) − *R*/2, *n* drawn from the effect's own
generator (seed ← seed · 214013 + 2531011 modulo 2³², *n* = bits 16 … 30 of the seed); z stays 0. At each zoom in
the seed becomes the zoom seed (section 2). The offsets are in world coordinates. The recorded direction of a new
effect is not set before its first processing (**unestablished**: whether the first frame counts as moved).

**Data** [E1c, E3e]: `[zoom_inertion_effector]` `camera_move_epsilon` 0.03, `disp_min` 0, `speed_min` 0,
`zoom_aim_disp_k` 0, `zoom_aim_speed_k` 0, `delta_time` 2000; no section has an `ezi_` key. So *R* is always 0,
every target and offset is 0, and zoom inertia has no visible effect in the shipped game.

## 8. Zoomed idle

The idle choice while zoomed is `WS` 5 (`anim_idle_aim`; the double-barrel by rounds `anim_idle_aim`,
`anim_zoomed_idle_1`, `anim_zoomedidle_2`); zooming in or out while idle plays it again (section 4). Only the
double-barrel reads `anim_zoomed_idle_1` and `anim_zoomedidle_2` [Q1]. Data [Q1b]: `wpn_bm16_hud` `idle_aim`,
`idle_cock_aim`, `idle_cocks_aim` (each stops at end: 1834, 1668, 1668 ms; idle reports nothing, `WS` 3.2);
`wpn_shotgun_hud` names the looping `idle_aim` for all three. No other section has the two keys.

## 9. `holder_fov_modifier` and `holder_range_modifier`

They are read and used as `CV` 3.3 specifies (each 1.0 when absent; a fitted scope's factors with `scope_status`
2, the weapon's own with 1) [Q2, Q2b]. They scale a character's eye range and field of view in its sight step
(`CV`); no step of the player's zoom uses them [Q2c]. Data: 64 weapon sections set both (`wpn_svd` 0.3 and 2.15,
`wpn_gauss` 0.3 and 2.85, `wpn_ak74` 0.7 and 1.0, `wpn_pm` 1.0 and 1.0); `wpn_binoc` and `wpn_knife` neither [Q2d].

## 10. Example

An AK-74 (`wpn_ak74`, no scope attached) idling in the hands. Right mouse button pressed: not busy, so it zooms in:
zoomed, current factor 50, model inertia off, idle played again (`anim_idle_aim`), a zoom inertia effect added to
the player's camera manager (no effect, section 7). The player's next update sets the aiming flag; the field of
view's target is 50 × 0.75 = 37.5 at once (no scope picture, `VP` 3.1), reached by `VP`'s smoothing. Over the next
0.25 s the aim step moves the model by *k* · (−0.1124, 0.0168, −0.115) along the camera's right, up and direction
and turns it by up to 0.0002 rad about x and 0.0175 rad about y. Button released: zoom out: factor 67.5, idle
again, the effect removed; the flag is clear from the next player update and *k* falls back to 0 over 0.25 s.

With a scope attached the factor is 30: the field of view stays 67.5 until *k* reaches 1, then aims at 22.5, the
scope picture is drawn and the first-person model is not.

## 11. Unestablished and believed

- What switches on the first-person drawing mode the placement update (and so the aim step and the zoom
  progress) requires (believed: on while the player holds the weapon in the first-person view).
- The order of the player's update and the weapon's client update in a frame, so whether the aim step uses that
  frame's aiming flag.
- That the aiming flag is `PM`'s "aiming" (believed: the movement tests read it).
- Which direction of the wheel gives a positive total (believed: away from the user, `AS` 5.2).
- The value of the level's asynchronous server time used as the zoom seed; whether a new zoom inertia effect's
  first processing counts as moved (no effect with the shipped data).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections and their hud sections:
  `zoom_enabled`, `scope_status`, `scope_name`, `scope_zoom_factor`, `max_zoom_factor`, `grenade_launcher_status`,
  the aim-offset keys and their prefixed variants, `zoom_rotate_time`, `holder_fov_modifier`,
  `holder_range_modifier`, `snd_zoomin`, `snd_zoomout`, `anim_zoomed_idle_1`, `anim_zoomedidle_2`; the scope
  addons; `[zoom_inertion_effector]`; every section for `ironsight_zoom_factor` and `ezi_` keys), the double-barrel
  hud models' motions, decoded after `skeletal-motions.md`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information; a numeric emulation of the aim step's instructions):
  the weapons' action handling for the zoom actions, the binoculars' actions, zoom in and out per kind, the zoom
  factor setup and its occasions, the RPG-7's and the binoculars' readings, the zoom-step functions, the other
  callers of zoom out, the saved state's load, the player's update (aiming flag, zoom inertia parameters), the
  inventory's action entry (zoom seed), the first-person placement and the aim step, the scope picture and model
  drawing tests, the aim-offset reader and its callers with prefixes, the zoom inertia effect (reading,
  processing, generator), the holder factors' reading and use; of `bin\XR_3DA.exe` (earlier decompilations): object
  creation, the camera manager's effect processing and camera matrix, the device's frame times. Constants read from
  the binaries. No execution or debugging; the game was not run.
- The checks in `checks/weapon-zoom/` reproduce every fact (`checks.py`; `aim.py` emulates the aim step).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The zoom factor in grenade mode is not given per section: with a launcher fitted every launcher-capable rifle
  of the shipped data aims in grenade mode with the sight factor 50 (fov 37.5), the ones with a permanent or an
  attached scope included (their sight factor stays at the default 50 when a scope is fitted).
- `active-slot.md` 5.2 says a weapon takes the wheel's zoom step "while it is zoomed with a zoom that can change";
  section 2 here has every zoomed weapon with `zoom_enabled` true take it; the two statements are not reconciled.
- Whether the binoculars' remembered factor read from a saved game is kept or replaced by the scope factor when
  they come online (section 4) is not stated.
