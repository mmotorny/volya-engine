# First-person model

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **first-person model**:
the player's hands and the item in them, drawn in front of the camera. It covers which items have one and what is
read for it (`hud`, and the hud section's `visual`, `position`, `orientation`, `allow_inertion`), the model instance
and the per-item marks that decide whether it is animated and drawn, how it is placed each frame (the inertia step
and the own placement; the aim step is `weapon-zoom.md`'s), how the motions of `weapon-states.md` and
`throwing-hands.md` reach it, how and when it is drawn and lit by the first renderer, and what the script functions
`hide_weapon` and `restore_weapon` do to it. It is specification 26 (`hud-first-person-model`) of
`docs/behavior/hud-scope.md` and owns the names `hud-scope` and `weapons-scope` 5 give HUD 26. The switch
`hud_weapon` is specification 2's; its effect on this model is stated here (5.1).

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): hand states (2), take out and put away (2), the motion lists, playing
  a motion and its end report (3.2), the client update, the model being **active** (3.2).
- `docs/behavior/throwing-hands.md` (`TH`): the hand states of the grenades and the bolt (2) and their motions.
- `docs/behavior/weapon-zoom.md` (`WZ`): the inertia switch (4), the placement update and the aim step (5, 6), the
  scope condition under which the model is not drawn (5).
- `docs/behavior/shot-effects.md` (`SE`): the hud record's `fire_bone`, `fire_point`, `fire_point2`, `shell_point`
  (2.4), the **first-person flag** (3.1), the fire points (3.2).
- `docs/behavior/view-projection.md` (`VPJ`): the camera (1.1), the first-person projection (4), frusta (5).
- `docs/behavior/light-shadows-projection.md` (`LS`): the HUD flags and the HUD's two callbacks of the camera pass
  (3.2), the player in first-person view (3.2).
- `docs/behavior/model-shading.md` (`MS`), `docs/behavior/object-projected-light.md` (`OPL`),
  `docs/behavior/object-detail-level.md` (`ODL`), `docs/behavior/static-shading.md` (`SS`),
  `docs/behavior/dynamic-lights.md` (`DL`), `docs/behavior/frame-presentation.md` (`FP`): how models are drawn and lit.
- `docs/behavior/motion-playback.md` (`MP`): cycles and the update of a model's tracks (4).
- `docs/behavior/active-slot.md` (`AS`): the active slot, the slot block (6);
  `docs/behavior/script-api-movement-sight-and-memory.md` (`X`) 10.4: `hide_weapon`, `restore_weapon`.
- `docs/behavior/character-items.md` (`CI`) 8: attached items; `docs/behavior/weapon-attachment.md` (WP-18): the
  item's own (world) transform.
- `docs/formats/ogf.md`, `docs/formats/skeleton-ogf.md`: model files; `docs/formats/ltx-config.md`: reading keys.

Conventions:

- Matrices are in the row-vector convention: a point **p** is mapped by [**p** 1] · *M*; rows 0 – 2 are the axes, row 3
  the translation. × is the cross product, · between vectors the dot product. Arithmetic is IEEE single precision
  unless stated.
- A **hud item** is an object of the kinds that carry a first-person model: the weapons (the 17 weapon class ids of
  `weapons-scope` 1.1), the grenades and the bolt, and the artefacts [K6]. Other items (food, medicine, devices) are not:
  they answer that they have no hud part, so nothing reads their `hud` key [K6b].
- The **player** is the player's character. **First-person view** is `LS` 3.2's (the player is the level's current
  view object, its first-person camera is active, and it is in no holder or one that allows it).
- **Client update**: the item's update in each frame's pass over the objects (`WS` conventions; **believed** every
  frame).
- **dt_f** is the display frame time of `WZ` 5 (0 while paused).
- An **assertion failure** ends the game with the error report of `console-log.md` (**believed**, as in `WS`).
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\xrRender_R1.dll`, `bin\XR_3DA.exe` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**; **derived** marks a consequence of stated rules. Bracketed ids are checks in
  `checks/hud-first-person-model/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. What is read

### 1.1 The item's `hud` key

When a hud item loads its section [K1]:

1. If the section has `hud` (a string), it names the item's **hud section**. Without it the item has no first-person
   model; if the item's slot is then not "none", that is an assertion failure with the message
   `active slot is set, but hud for food item is not available`.
2. With a hud section the item gets its own **hud state** (1.3) and a reference to the **record** of that hud section
   (1.2), and `allow_inertion` is read from the hud section when the key exists (a boolean; true when absent) [K1, K2].
3. `animation_slot` is read from the item's section (WP-18's).

### 1.2 The record of a hud section

There is one record per hud section name for the whole game: it is looked up by name and made only when none exists;
every item naming that hud section shares it (a counted reference) [K4]. When the record is made it reads from the hud
section, each required (a missing key is a reading error, `ltx-config`) [K4b]:

- `position`, three floats **t**;
- `orientation`, three floats in degrees; each is multiplied by f32(π / 180) = 0.017453292, giving *a*, *b*, *c*;
- `visual`, the model file (`meshes\<visual>.ogf`); the record creates **one model instance** of it and keeps it;
- the points of `SE` 2.4.

From **t** and *a*, *b*, *c* (with s*x* = sin *x*, c*x* = cos *x*) the record keeps the **offset matrix** *O* [K5]:

    row 0 = (cc·ca − sc·sa·sb,   −sc·cb,   sc·ca·sb + cc·sa,   0)
    row 1 = (cc·sa·sb + sc·ca,    cc·cb,   sc·sa − cc·ca·sb,   0)
    row 2 = (−cb·sa,              sb,      cb·ca,              0)
    row 3 = (t.x, t.y, t.z, 1)

Its rotation is Rz(−*c*) · Rx(−*b*) · Ry(−*a*) with Rx, Ry of `WZ` 6 and Rz(θ) with rows (cos θ, sin θ, 0),
(−sin θ, cos θ, 0), (0, 0, 1) [K5b].

The model instance is the record's: every item with the same hud section plays its motions on, advances and draws
**the same model instance** [K4c]. (**Unestablished**: what that sharing shows when two items of one hud section are
active at the same time; and whether and when a record no item refers to any more is dropped.)

### 1.3 The per-item hud state

Each hud item with a hud section has, at creation [K2, K3]:

| State | Initial | Meaning |
|---|---|---|
| hidden mark | set | the model is not drawn while it is set (5.2) |
| active mark | clear | motions are started and advanced only while set (`WS` 3.2: "active") |
| transform *H* | identity | where the model is drawn (4) |
| end report | none | `WS` 3.2 |
| first-person flag | clear | `SE` 3.1; the placement and the drawing need it |
| draw flag | set | weapons only change it (5.2) |
| inertia switch | on | `WZ` 4 |

### 1.4 The data

148 sections (inheritance included) have `hud`, naming 39 hud sections [D1]. Every hud section has `visual`,
`position` and `orientation`; `allow_inertion` appears only in `wpn_abakan_hud`, `wpn_ak74_hud` and `wpn_groza_hud`,
each `true`, so the inertia step (4.2) is allowed for every model [D1b]. Offsets other than zero [D1c]:

| Hud section | `position` | `orientation` |
|---|---|---|
| `wpn_binoc_hud` | 0.18, 0, 0 | 10, 0, −2 |
| `grenade_f1_hud`, `grenade_gd-05_hud` | 0, 0, 0.1 | 0, 0, 0 |
| `wpn_fort_hud` | 0, 0, 0 | −0.05, −0.27, 0.25 |

The food and medicine sections all name `wpn_vodka_hud`, which no hud item names; it is never read [D1d, K6b]. The 30
artefact sections with `hud` (all `artefact_hud`) have no `slot` key except the multiplayer `mp_af_electra_flash`
[D1e]; **believed** (from `AS`): an artefact is never in the hands in single play, so its model is made but never
drawn.

Every first-person model is an animated skeleton model (type 3); its meshes use the shaders `models\weapons`,
`models\model`, `models\model_aref`, `models\selflight` and `models\artefact2`, none of them strict-sorted [D2, D2b].

## 2. The marks

| Event | First-person flag | Active mark | Hidden mark |
|---|---|---|---|
| taken by a holder | cleared | set when the holder is the level's current view object and is the player; else cleared [M1] | (`WS` 2, `TH`: take out clears it) |
| put away, hidden entry (`WS` 2, 4.5; `TH`) | | | set |
| a motion played with its end report (`WS` 3.2) | | | cleared first, whether or not active [M1d] |
| leaving the holder (`WS` 2) | cleared | cleared | set (weapons) [M1b] |
| going offline | cleared | cleared; the end report disarmed [M1c] | |
| placement (4.1) while the item is in its hidden state | cleared | | |
| the player's scheduled update (`SE` 3.1) | set to "the player is in first-person view", for the item in the active slot | | |

An item is **in its hidden state** when its hand state is the hidden one: 6 for weapons (`WS` 2), 0 for grenades and
the bolt (`TH` 2) [M1g]. The knife's routine that starts a motion without an end report (`knife.md` U1) starts it
only when active and leaves the hidden mark alone [M1e].

The first-person flag is the "first-person drawing mode" of `WZ` 5 [P1b]: what switches it on, unestablished there,
is the player's scheduled update of `SE` 3.1.

## 3. Animation

Motions are started on the model instance only while the item's active mark is set (`WS` 3.2, [M1d]). In each client
update of a weapon, grenade or bolt that has a hud state, in this order [M1f]:

1. the end-report check of `WS` 3.2;
2. if the active mark is set, the model's tracks advance (`MP` 4);
3. the placement (section 4).

The bones are computed when the model is submitted for drawing (5.3) [R3b], and when the fire points need them
(`SE` 3.2). So an item that is not active (held by anyone but the player, or taken while the player was not the
current view object) never moves its first-person model.

## 4. Placement

### 4.1 The placement update

In each client update (3, step 3) of an item with a hud state and with its first-person flag set [P1]:

1. If the item is in its hidden state, its first-person flag is cleared (this update still goes on).
2. If the item's holder is the player: *C* := the player's camera matrix (rows right **r**₀, up **r**₁, direction
   **d**, position **c**; `WZ` 5, `VPJ` 1.1); the **inertia step** (4.2) changes *C*; for weapons the **aim step**
   of `WZ` 5 – 6 changes it (grenades and the bolt have none); then *H* := *O* · *C* [P2].

So *H* maps a point of the model first by the record's offset, then into the (moved) camera frame; the item's model is
drawn with *H* (5.2). An item without the flag keeps its last *H*.

### 4.2 The inertia step

Only when the item has a hud state, its `allow_inertion` is true and its inertia switch is on (off while zoomed,
`WZ` 4) [P3]. It uses one **trailing direction** **L**, a single value for the whole program shared by every item,
(0, 0, 0) at the start of the program [P3b]. With **d**, **c**, **r**₀, **r**₁ the rows of *C*:

1. If |**L**|² > 1.1754944e−38 and normalize(**L**) · **d** < 10⁻⁵: **L** := **d** × (**L** × **d**) [P3c]. (When
   |**L**|² is not above that limit the test reads a value the program has not set; **L** is then **believed** always
   exactly zero, for which either outcome gives the same result.)
2. **e** := **d** − **L**; **L** := **L** + **e** · (dt_f · 5); **c** := **c** − 0.05 · **e** [P3d].
3. The pitch *p* of **d** [P3e]: if |*d*ₓ| ≥ 10⁻⁷ or |*d*_z| ≥ 10⁻⁷, with *h* = √(*d*ₓ² + *d*_z²): if *h* ≥ 10⁻⁷,
   *p* = atan(*d*ᵧ / *h*); otherwise (and also when |*d*ₓ|, |*d*_z| < 10⁻⁷ but |*d*ᵧ| ≥ 10⁻⁷) *p* = −π/2 when
   *d*ᵧ ≤ 0, else π/2; when all three are below 10⁻⁷, *p* = 0.
4. **c** := **c** + *p* · (−0.017 · **r**₀ − 0.012 · **r**₁ − 0.02 · **d**) [P3f].

The rows **r**₀, **r**₁, **d** are not changed. So the model lags behind turns of the view (it is pushed against the
turn by 0.05 times the difference between the view direction and the trailing direction, which follows the view at a
rate of 5 per second), and it moves down, left and back as the player looks up (the opposite looking down).

### 4.3 Examples

- From the start of the program, looking along +z at 60 frames per second without turning: **e** = (0, 0, 1) and the
  model sits 0.05 back along the view; then 0.045833, 0.042014, … (factor 11/12 per frame) [P4].
- Looking 30° up: *p* = 0.5236; the offset of step 4 is −0.00890 **r**₀ − 0.00628 **r**₁ − 0.01047 **d** [P4b].
- `wpn_binoc_hud`: *O* has rows (0.9842, 0.0349, 0.1735), (−0.0344, 0.9994, −0.0061), (−0.1736, 0, 0.9848) and
  translation (0.18, 0, 0) [P4c].

## 5. Drawing

### 5.1 The first-person step

The HUD's first-person step runs in the camera pass (the second of `LS` 3.2's callbacks, after the shadow one) and
again in a dynamic-light pass whose frustum meets the sphere of radius 2 around the camera (5.4) [R5]. It acts only
when all hold [R1]:

- the HUD flags 0x04 (`hud_weapon`, `LS` 3.2) and 0x40 are set, and the HUD is loaded;
- the level's current entity exists, and it is either the player in first-person view or not the player;
- the entity's class id is neither `C_NIVA` nor `SPECT`.

Then the renderer is put in **first-person mode**, the entity's root object is made the **drawn object** (lighting,
5.4), the entity draws its first-person part, and first-person mode is left. Only the player draws anything there;
other entities draw nothing [R1b]. So with `hud_weapon` off nothing of this section is drawn (the placement and the
animation still run; **derived**).

The player draws the item in its active slot when it is a hud item with a hud state and its first-person flag is set
[R1c]; otherwise nothing. **Disputed in review:** the player's step tests only that the item answers a hud part
and that its first-person flag is set; it does not test that the item has a hud state (an item with the flag and no
hud state goes on to the item's draw, which reads the absent state; what follows is unestablished).

### 5.2 Drawing the item

A weapon first brings its own transform up to date (WP-18) and its fire points (`SE` 3.2), then sets its draw flag:
clear while it is zoomed with zoom progress ≥ 1 and a scope picture in use and present (`WZ` 5), else set [R2].
Grenades and the bolt never change the draw flag (set from creation).

Then, in first-person mode with the first-person flag set [R2b]:

- hidden mark clear and not in its hidden state: with the draw flag set, the model instance is submitted (5.3) with
  the item's transform *H*; with it clear, nothing is drawn;
- otherwise the item's world model is drawn instead, but only if the item is in its holder's list of attached items
  (`CI` 8.4) [R2c]. No section with a `hud` key is in the player's `attachable_items` (`device_torch`,
  `attachable_item`, `hand_radio`), so for the player nothing is drawn [D2c].

This settles `WS` 10's "believed": the hidden mark keeps the model from being drawn.

### 5.3 The renderer's first-person list

Submitting the model in first-person mode [R3b, R3c, R3d]:

1. The model's bones are computed.
2. Each mesh is submitted with the transform *H* and the drawn object. It passes the small-part test of `ODL` 3
   (computed from the camera and the mesh's centre mapped by *H*) and its detail window is chosen as `ODL` 4; it is
   at most once per traversal. No frustum test is made (this settles `VPJ` 5.2's open question for the camera pass).
3. A mesh whose element is strict-sorted (the definition's `Strict sorting`) goes to the frame's strict-sorted list
   and is drawn there with the frame's own projection; every other mesh goes to the **first-person list**. No
   first-person model has a strict-sorted mesh (1.4), so in the shipped data every mesh is in the first-person list.

The first-person list is drawn **first in the frame**, before every pass of `SS` 10.3 and after the frame's depth
clear (`FP` 3.1) [R4, R4c]:

1. the projection becomes the first-person projection of `VPJ` 4;
2. the viewport's depth range becomes [0, 0.02] [R4b];
3. the list is drawn in increasing order of its meshes' projected-size measures, then emptied;
4. the depth range goes back to [0, 1] and the projection is restored.

Each mesh is drawn with its shader as `MS` 4 – 7 describe, with the transform *H*. The depth values of the
first-person models lie in [0, 0.02]; the world drawn afterwards passes the depth test in front of them only nearer
than the depth 0.02 of the world's projection: with near 0.2 and far 100, nearer than 0.20408 m [R4d] (**derived**).

### 5.4 Lighting

The drawn object is the player (5.1), so the first-person model is lit as an object at the player [R5b, R5c, R5d]:

- **Element**: when the drawn object is set in the first-person step of the camera pass, the player is put through
  the projected-light receiver test of `OPL` 3.1 (the shadow callback before it sets the player in invisible mode,
  where no test is made); the meshes use element 0 if the player is taken as a receiver then, else element 1
  (`MS` 5). The player taken here counts as the frame's one taking of the player (`OPL` 3.1).
- **Per-object constant**: `L_dynamic_props` = (0.5 *s*, 0.5 *s*, 0.5 *s*, 0.5 *h*) with the player's sky and sun
  visibility (`MS` 6, `OPL` 5); with element 0 the projected light of the player's cell (`OPL` 6).
- **Dynamic lights**: in each point or spot light pass whose frustum meets the sphere of radius 2 around the camera
  (`DL` 5.5, `VPJ` 5.2), the first-person step (5.1) runs again, the light's passes are drawn, then the first-person
  list as in 5.3. This settles `DL`'s open point: the projection is `VPJ` 4's, and the models are those of 5.1 – 5.2.

The first-person models cast no shadow (`LS` 3.2).

## 6. `hide_weapon` and `restore_weapon`

`hide_weapon()` and `restore_weapon()` (`X` 10.4) block and unblock all slots through the player (`AS` 6): the item in
the hands is put away (`WS` 2: the hidden mark is set at once, so the model is not drawn, 5.2), and taken out again
when unblocked (`WS` 2: the hidden mark is cleared; the showing motion plays) [S1]. The shipped callers are
`bind_stalker`, `sr_no_weapon`, `xr_effects` and `zone_no_weapon` (`hud-scope` 1.7).

## 7. Example

At a New Game the player holds `wpn_binoc` (`WS` 9); its hud section `wpn_binoc_hud` has a record whose model is
`weapons\binoculars\wpn_binoculars_hud.ogf` and offset *O* of 4.3. In each scheduled update of the player in
first-person view its first-person flag is set. In each client update: the end report is checked, the tracks advance,
then *C* is the player's camera matrix, the inertia step moves its position (the trailing direction catching up with
the view), the aim step applies (`WZ` 6, nothing while not aiming), and *H* = *O* · *C*. In the camera pass, with
`hud_weapon` on, the first-person step submits the model with *H*; it is drawn first in the frame with the
first-person projection (fov 30.375 at fov 67.5) in the depth range [0, 0.02], lit with the player's values. Zoomed
fully with a scope picture in use and present (`WZ` 5), the draw flag is clear and the model is not drawn.
Put away (`wpn_5`): the hidden mark is set and the hand state becomes 6 at once (`WS` 2), so nothing is drawn and
the next placement clears the first-person flag (**derived**). When the hiding event comes back the hiding motion
plays on the model and clears the hidden mark; whether it is then seen depends on whether the binoculars are still
the active slot's item and get the first-person flag again (`AS` 3, `SE` 3.1), which this specification leaves
**unestablished** (the order of the events involved was not established).

## 8. Unestablished and believed

- Whether the client update runs every frame for the item in the player's hands (believed, `WS`).
- What sharing one model instance shows when two items of the same hud section are active together, and whether
  records without users are dropped (1.2).
- That the trailing direction is exactly zero whenever |**L**|² ≤ 1.1754944e−38 (believed; only at the start).
- That artefacts are never in the hands in single play (believed, 1.4).
- That an assertion failure ends the game (believed).
- Whether the first-person model's own model file can be missing and what happens then.
- Whether the hiding motion of an item being put away is seen (7): the order of the hiding event, the change of the
  active slot and the player's scheduled update.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\xrRender_R1.dll`, `bin\XR_3DA.exe`.
- Data examined: the `system.ltx` tree (every section with `hud`, the hud sections' `visual`, `position`,
  `orientation`, `allow_inertion`, the sections' `class` and `slot`, the player's `attachable_items`), the
  first-person models' meshes and shader names (after `ogf.md`), `shaders.xr` (`Strict sorting`) and
  `shaders\r1\models_selflight.s`.
- Analysis: static analysis of the shipped binaries (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information; constants read from the binaries): the hud item's
  load, creation and per-item state, the shared record and its reading, the marks' changes (taken, leaving the holder,
  offline, playing a motion), the client updates, the placement and inertia steps, the player's first-person drawing,
  the item's draw steps, the HUD's first-person callback, the renderer's first-person mode, model submission, list
  routing and ordering, the first-person list's drawing (projection, depth range), the receiver test and the
  per-object constant, the light passes. The Direct3D 9 viewport call was identified by its place in a public
  interface header. No execution or debugging; the game was not run.
- The checks in `checks/hud-first-person-model/` reproduce every fact (`checks.py`; `cfg.py`, `meshes.py`, `pex.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- A first-person mesh is also queued to the frame's distortion list (`DL` 7) when the frame draws distortion and its
  shader's element 4 is a distortion element, whatever the first-person mode, with the transform *H*; how it is then
  drawn, and whether any first-person model's shader has such an element, is not stated.
- In a dynamic-light pass (5.4) the element a first-person mesh is drawn with (the light elements by the pass's
  kind, `DL` 5.5) is not stated, nor that the per-object constant and the projected light are set only outside the
  light passes.
