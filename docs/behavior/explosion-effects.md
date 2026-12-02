# Explosion effects

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what an explosion shows
besides its sound and its damage: the particle effect (`explode_particles`, `dynamic_explosion_particles`), the
light (`light_color`, `light_range`, `light_time` of the explosives), the marks left on the level
(`[explosion_marks]`: `wallmarks`, `dist`, `size`, `max_count`; the explosives' `wm_size`), the camera effect
(`[explode_effector]` `effect_sect_name` and the section it names), and the hiding of the exploded object
(`hide_in_explosion`, `explode_hide_duration`). It is WP-17 of `docs/behavior/weapons-scope.md` (section 3) and
owns the names section 5 gives WP-17. What makes an explosive explode is WP-15's (`explosion-triggers`); the blast,
the fragments and how long the explosion lasts are WP-16's (`explosion-damage`); the explosion's sound
(`snd_explode`) is S18's (`level-sound-scope`); how the renderer places and draws a surface mark, and what a screen
effect does to the picture (HUD 20, `hud-scope`), are outside.

Builds on (not repeated):

- `docs/behavior/explosion-damage.md` (cited as `ED`): the start of an explosion (2.1), its update and its end
  (2.2), the centre's placement (2.3), the explosive's client update, local explosives.
- `docs/behavior/explosion-triggers.md` (`ET`) 2.2: the centre and the normal stored when the explode event arrives.
- `docs/behavior/shot-effects.md` (`SE`) 4.1: the game's **effect object** made from a name with an auto-remove
  switch, its life, the **moving placement**, stop and destroy.
- `docs/behavior/particle-lifecycle.md` (`P2`) 5.1, 7: placing an effect instance in world mode, play, the deferred
  stop, playing; `docs/behavior/particle-groups.md` (`P6`) 4: a group's length is its time limit.
- `docs/behavior/dynamic-lights.md` (`DL`) 2: the light record, its defaults and how its fields are updated.
- `docs/behavior/script-api-effects-and-weather.md` (`EW`): camera effects (6.1: finding, loading and playing the
  motion, its length; 6.2: the player's manager, validity, the relative change of the camera); animated screen
  effects (4).
- `docs/behavior/glows.md` (`GL`) 5.1: the static part of the ray (the triangles of `level.cform`, either side), and
  that a disabled object is not collidable.
- `docs/behavior/collision-damage.md` (`CD`) 2.2: handing a **surface mark** (a shader, a point on a level triangle,
  a size) to the renderer.
- `docs/formats/level-cform.md` (`LC`): the vertices and triangles of the level's collision mesh.
- `docs/behavior/original-determinism.md` (`OD`) 2.2: the shared random generator.
- `docs/behavior/player-movement.md` 3.2: the display frame time `dt_f`; `docs/behavior/object-visual-and-transform.md`
  (`OV`) 4: an object's transform and the row-vector convention; `docs/behavior/physics-shells.md` (`SH`): a physics
  shell and its elements; `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **explosive** is the exploding object (`ET` 1: a grenade, an explosive object or a rocket); the car and the
  helicopter, which share the explosion with their own steps, are outside (as in `ED` 1). The **start**, each
  **update** and the **finish** are those of `ED` 2.1 and 2.2. *T* is the explosive's `explode_duration` and *R* the
  explosion's remaining time (`ED` 2.2), in seconds.
- The **centre** *p* is the position stored at the explode event's arrival (`ET` 2.2: 0.1 above the trigger's
  position) before `ED` 2.3 moves it, unless said otherwise; the **normal** **n** is the normal stored with it.
- Matrices are in the row-vector convention of `OV` (rows 0 – 2 the axes, row 3 the translation); *m*ᵣ꜀ is the entry
  of row *r*, column *c*. × is the cross product. Arithmetic is IEEE single precision unless said; f32(*x*) is *x*
  rounded to single precision; "x87" marks a step done in the x87 unit, whose exact rounding is **unestablished**.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/explosion-effects/checks.py` of the dirty workspace
  (`python3 -I checks.py`).

## 1. Summary

When an explosion starts, the explosive is usually hidden at once; a particle effect is played at the centre, turned
by the normal; a light comes on at the centre and fades linearly to nothing over `light_time` seconds; up to five
marks are put on the level's triangles within half a metre of the centre; and, for an explosion within 30 m of the
player, the camera plays a short shaking motion, the weaker the farther the explosion. The smoke grenade keeps its
grenade visible for 10 s and its smoke follows the grenade.

## 2. The data

### 2.1 Keys read when an explosive is loaded

Every explosive reads, with its other explosion keys (`ED` 1) [L1, L1b, L1c, L1d]:

- `wm_size`, without default; a value not above 0 is an assertion failure. The explosion uses it only as its
  fragments' mark size (`ED` 3).
- `explode_particles` (a name), without default.
- `light_color`, without default, scanned once as three comma-separated numbers (red, green, blue); components the
  text does not supply are left as they were, which nothing sets (**unestablished** values; every section supplies
  three).
- `light_range` and `light_time` (seconds), without default.
- `effect_sect_name` of the section `[explode_effector]` (the same for every explosive), without default.
- `hide_in_explosion`, a boolean, optional: absent means **on**. `explode_hide_duration` (seconds) is read only when
  `hide_in_explosion` is present, optional; otherwise the hide time is 0.
- `dynamic_explosion_particles`, a boolean, optional: absent means **off**. When on the effect is **moving** (5.3).

### 2.2 The values

The 14 single-player explosives [D1, D1b, D1c]:

| Section | `explode_particles` | `light_color` | `light_range` | `light_time` | `wm_size` |
|---|---|---|---|---|---|
| `grenade_f1` | `explosions\explosion_01` | 1.9, 1.4, 0.5 | 25 | 0.85 | 0.1 |
| `grenade_rgd5` | `explosions\explosion_01` | 1.9, 1.4, 0.5 | 14 | 0.85 | 0.1 |
| `grenade_gd-05` | `explosions\explosion_dym` | 0.9, 0.6, 0.5 | 2 | 2.85 | 0.1 |
| `explosive_barrel`, `explosive_barrel_low` | `explosions\explosion_barrel` | 1.9, 1.4, 0.5 | 14 | 0.85 | 0.1 |
| `explosive_dinamit` | `explosions\explosion_dynamite` | 1.9, 1.3, 0.5 | 30 | 1.5 | 0.1 |
| `explosive_fuelcan` | `explosions\explosion_fuelcan` | 1.9, 1.3, 0.5 | 30 | 1.5 | 0.1 |
| `explosive_mobiltank` | `explosions\explosion_mobiltank` | 1.9, 1.2, 0.5 | 30 | 1 | 0.1 |
| `explosive_tank` | `explosions\explosion_mobiltank` | 1.9, 1.3, 0.5 | 30 | 1 | 0.1 |
| `wpn_rpg7_missile` | `explosions\explosion_04` | 1.9, 1.4, 0.5 | 24 | 1.28 | 0.1 |
| `helicopter_missile` | `explosions\explosion_heli_rocket_01` | 1.9, 1.6, 0.5 | 30 | 0.5 | 0.3 |
| `wpn_fake_missile` | `explosions\explosion_01` | 1.9, 1.2, 0.5 | 25 | 0.5 | 0.05 |
| `wpn_fake_missile1` | `explosions\explosion_01` | 1.9, 1.4, 0.5 | 14 | 0.85 | 0.05 |
| `wpn_fake_missile2` | `explosions\explosion_01` | 1.9, 1.4, 0.5 | 14 | 0.85 | 0.1 |

Only `grenade_gd-05` has `hide_in_explosion` (`false`), `explode_hide_duration` (10) and
`dynamic_explosion_particles` (`true`); every other explosive is hidden at its explosion's start and its effect is
not moving [D1c].

Every `explode_particles` name is a group of `particles.xr` with a time limit (`P6` 4) [D3]: `explosion_01` 6 s;
`explosion_04`, `explosion_barrel`, `explosion_dynamite`, `explosion_fuelcan`, `explosion_mobiltank` 5 s;
`explosion_heli_rocket_01` 3 s; `explosion_dym` 12 s. The two member effects of `explosion_dym` have sources with
parent motion 0 [D3b].

`[explosion_marks]` (in `system.ltx`) [D2]: `wallmarks` `wm\wm_grenade`, `dist` 0.5, `size` 0.6, `max_count` 5.
`shaders.xr` defines the engine shader `effects\wallmark` [D2c].

`[explode_effector]` (in `config\misc\effectors.ltx`) has `effect_sect_name` = `effector_explode_hit`; that section
(in `config\misc\postprocess.ltx`) has only `cam_eff_name` = `camera_effects\shell_shock.anm` and `cam_eff_cyclic` =
`0`, no `pp_eff_name` [D2b]. `anims\camera_effects\shell_shock.anm` holds one motion, `shell_shock`, frames 0 to 30
at 30 frames per second, whose length (`EW` 6.1 step 3) is 1 s [D4, D4b].

## 3. When each effect runs

**Start.** Step 2 of `ED` 2.1 is, in this order [S1, S1b]:

1. the hiding (4.1);
2. the sound at the centre (S18);
3. the marks (7);
4. the particle effect (5.1, 5.2);
5. the light (6.1).

Then `ED` makes the fragments and, for a local explosive only, gathers the targets and places the centre (`ED` 2.3);
after that placement the camera effect starts (8.1). The marks, the effect and the light are thus made at the centre
before its placement; the camera effect measures from the placed centre.

**Each update** (`ED` 2.2 step 3), after *R* has been lowered by `dt_f` [H1c, G1c]: the late hiding (4.2), the moving
effect (5.3), then `ED`'s targets, then the light (6.2).

**Finished** (`ED` 2.2 step 2): the light is switched off and released (6.3). **Finish** (`ED` 2.2 step 1): a held
moving effect is removed (5.3), before the explosive asks for its destruction.

Grenades, explosive objects and rockets share all these steps [S1b]. The explode event's arrival stores the centre
(0.1 higher than given) and the normal these steps use [S1c].

## 4. Hiding the exploded object

### 4.1 At the start

The explosive's **hidden** mark is cleared; then, with `hide_in_explosion` on, it is **hidden** at once [H1]. Hiding
[H1b]:

1. the object is made invisible (it is no longer drawn) and disabled (so it is no longer collidable, `GL` 5.1, and
   no later query of collidable objects finds it);
2. if it has a physics shell (`SH`): a step over the shell's elements (**unestablished**; **believed**: their
   collision is switched off), and the shell is taken out of the physics' spatial index;
3. it is marked hidden.

### 4.2 Late hiding

With `hide_in_explosion` off, at each update, when the explosive is not yet hidden and *T* − *R* ≥ the hide time
(`explode_hide_duration`), it is hidden as in 4.1 [H1c]. So `grenade_gd-05` (*T* 12, hide time 10) stays visible
for 10 s of frame time and is then hidden. Nothing in the explosion makes a hidden explosive visible again; the
explosive is destroyed after the finish (`ED` 2.2).

## 5. The particle effect

### 5.1 The effect matrix

The matrix *M* has [P1b]: row 1 = the normal **n**; rows 0 and 2 = the vectors **i** and **k** of the basis below;
row 3 = the centre *p*; its fourth column (0, 0, 0, 1).

The basis from **n** = (*n*ₓ, *n*ᵧ, *n*_z) [P1]:

- if |*n*ₓ| < |*n*ᵧ|: *l* = √(*n*ᵧ² + *n*_z²), **i** = (0, *n*_z · (1/*l*), −((1/*l*) · *n*ᵧ));
- otherwise: *l* = √(*n*_z² + *n*ₓ²), **i** = (−(*n*_z · (1/*l*)), 0, (1/*l*) · *n*ₓ);

(1/*l* in x87, each component then rounded to single precision); then **k** = **i** × **n**, each component
computed in single precision. Test vectors [X1]: **n** = (0, 1, 0) gives **i** = (0, 0, −1), **k** = (1, 0, 0);
(0, 0, 1) gives (−1, 0, 0), (0, 1, 0); (0.6, 0.8, 0) gives (0, 0, −1), (0.8, −0.6, 0); (1, 0, 0) gives (0, 0, 1),
(0, 1, 0).

### 5.2 Making and placing the effect

An effect object (`SE` 4.1) is made from `explode_particles`, with **auto-remove** on unless the effect is moving,
and with its destroy-on-load mark set (**believed**: such an object is removed when a game is loaded) [P1c]. Its life follows `SE` 4.1: for the data, 3 to 12 s; no
effect is looped, so no auto-remove effect fails (2.2). It is given the **moving placement** of `SE` 4.1 by *M* and
the velocity **w**, then played (`P2` 7) [P1d]. **w** is the explosive's velocity: the linear velocity its physics
shell reports (asked of the shell's first element; **believed**: the body's velocity at that moment), or (0, 0, 0)
when it has no physics shell [P1e]. The moving placement places the instance in world mode (`P2` 5.1) and leaves the
effect object's own transform as it was: the identity, as made [P1d, P1f].

An auto-remove effect is not held by the explosive: it plays out and is destroyed by its life (`SE` 4.1). Only a
moving effect is held (5.3).

### 5.3 The moving effect

At each update, when the explosive holds a moving effect that is playing (`P2` 7), the effect is given the moving
placement again [P2, P2b], by:

- the matrix *M*′ = the effect object's own transform with row 3 replaced by the explosive's position (`OV` 4);
- the velocity **w**′ = the explosive's position − row 3 of the effect object's own transform.

The own transform is the identity throughout (5.2), so *M*′ has the world axes as rows 0 – 2 (the turn of 5.1 is lost
from the first update on) and **w**′ is the explosive's position itself (**believed**: no other step changes the own
transform). In the data the only moving effect is `grenade_gd-05`'s `explosions\explosion_dym`, whose sources have
parent motion 0 (2.2), so **w**′ changes nothing (`P2` 5.1: the sources' parent velocity is **w**′ times their parent
motion); its smoke is born where the grenade is.

At the finish a held moving effect is **removed**: stopped (the deferred stop of `P2` 7) and destroyed at once, and no
longer held [P2c]. The explosive part's destroy step (believed: when the explosive goes offline) does not touch a
held effect [G1e]; what then becomes of it is **unestablished**.

## 6. The light

### 6.1 Start

Only when `light_time` > 0 (all sections) [G1, G1b]:

1. the renderer makes a new light record (`DL` 2.1; no type is set, so a point light, **believed**), replacing any
   the explosive holds; its shadow setting is set on (without effect, `DL` 2.5);
2. its colour becomes (*r*, *g*, *b*) of `light_color`, alpha 1 (`DL` 2.2);
3. its range becomes `light_range`;
4. its position becomes the centre *p*;
5. it is switched on.

The light's position is never updated afterwards: it stays at *p* when `ED` 2.3 moves the centre or the explosive
moves.

### 6.2 Each update

After the targets, while the explosive holds the record, the record is on and `light_time` > 0 [G1c]: with
*L* = `light_time` and *R* already lowered,

- if *R* > *T* − *L*: *f* = (*R* − (*T* − *L*)) / *L*; the colour becomes (*r* · *f*, *g* · *f*, *b* · *f*) and the range
  `light_range` · *f* (`DL` 2.2: a range change below a tenth of the stored range is ignored);
- otherwise the record is switched off and released (6.3).

So the light fades linearly over *L* seconds of frame time after the start; the first update already lowers it by
`dt_f` / *L*.

### 6.3 Switching off

Switching off: the record is switched off and released [G1d]. Besides 6.2 it happens when the explosion becomes
finished (`ED` 2.2 step 2) and at the explosive part's destroy step [G1e].

## 7. The marks

### 7.1 Mark shaders

At each start, for each item of the comma-separated list `[explosion_marks]` `wallmarks` (read then), a mark shader
is made from the engine shader `effects\wallmark` with the item as its texture and appended to the explosive's list of
mark shaders [M1]. With the data the list holds one shader, texture `wm\wm_grenade` (**believed**: an explosive
explodes once, so the list is made once).

### 7.2 Candidate triangles

`dist`, `size` and `max_count` are read from `[explosion_marks]` at each start [M1b]. The level's collision mesh
(`level.cform`, `LC`) is queried with the box centred at *p* with half size `dist` on each axis [M1b, M3, M3b]. The
query returns every triangle whose extent on each axis overlaps the box (bounds included) and whose plane passes
through the box (bounds included): every triangle that reaches into the box, and some that only come near it. They
come in the order of a depth-first walk of the mesh's collision tree, first child before second
(**unestablished**: how the tree is built, hence the order).

### 7.3 Choosing and making marks

The candidates are taken in that order while fewer than `max_count` marks have been made; for each, with its
vertices **v**₀, **v**₁, **v**₂ in the order its three vertex indices give (`LC`) [M1c, M2, M2b]:

1. **q** = the point of the triangle nearest to *p*, as **q** = **v**₀ + *s* (**v**₁ − **v**₀) + *t* (**v**₂ − **v**₀)
   with *s*, *t* ≥ 0 and *s* + *t* ≤ 1 (the region method: with **e**₀ = **v**₁ − **v**₀, **e**₁ = **v**₂ − **v**₀,
   **d** = **v**₀ − *p*, *a* = **e**₀ · **e**₀, *b* = **e**₀ · **e**₁, *c* = **e**₁ · **e**₁, *d* = **e**₀ · **d**,
   *e* = **e**₁ · **d**: inside the triangle's region when (*be* − *cd*) + (*bd* − *ae*) ≤ |*ac* − *b*²| with both
   terms ≥ 0, then *s* = (*be* − *cd*)/|*ac* − *b*²|, *t* = (*bd* − *ae*)/|*ac* − *b*²|; otherwise the nearest point of
   the edge or vertex region the parameters fall in). *δ* = the distance, the square root (x87) of the absolute
   value of the squared distance the method gives; **u** = **q** − *p*, normalised when its squared length exceeds
   2⁻¹²⁶.
2. If *δ* − 0.001 > 0: a ray from *p* along **u** of length *δ* − 0.001 is tested against the static mesh only (`GL`
   5.1's static part: any triangle, either side, at 0 < distance ≤ the length; no objects) [M4]; if it hits, no mark.
3. No mark when |*s*| < 10⁻⁷, |*t*| < 10⁻⁷, |*s* − 1| < 10⁻⁵ or |*t* − 1| < 10⁻⁵: when **q** lies on the edge
   **v**₀**v**₁ or **v**₀**v**₂ or at a vertex. A point on the edge **v**₁**v**₂ between its ends is kept.
4. No mark when *δ* > `dist`.
5. Otherwise a shader is chosen: index *R* mod (the number of mark shaders), *R* one draw of the shared generator
   (`OD` 2.2) [M1d]; the surface mark of that shader at **q** on that triangle with size `size` is handed to the
   renderer, as `CD` 2.2 does [M1e]; one more mark is made.

How the renderer places and draws a surface mark is **unestablished** here (no approved specification of surface
marks). With the data an explosion makes at most 5 marks of size 0.6, on triangles within 0.5 m of the centre not
shadowed from it by other triangles, and draws the generator once per mark made.

## 8. The camera effect

### 8.1 When it starts

For a local explosive only, after the centre's placement (`ED` 2.3) [C1, C1b]: if the level's current entity is the
player (**believed**: always while playing), *d* = the distance from the player's position to the placed centre
(square root in x87). If *d* < 30 (compared in x87), the **effect start** (8.2) runs with the section
`effect_sect_name` (2.1), the number 54 and the factor *φ* = f32(30 − *d*) × f32(1/30) (the single-precision
constant 0x3D088889) <!-- spec-lint: constant -->, with *d* rounded to single precision. Examples [X3]: *d* 0 gives 1,
5 gives 0.8333334, 15 gives 0.5, 29.99 gives 0.00033333 (raised to 0.001 in 8.2).

### 8.2 Effect start

With a section, a number and a factor *φ* [C2]:

1. *φ* is clamped to [0.001, 1.5].
2. If the section has `pp_eff_name`: `pp_eff_cyclic` is read as a boolean and an animated screen effect (`EW` 4) of
   that number, cyclic as read, with the factor *φ*, from the file `pp_eff_name` names, is added to the player's
   manager. `effector_explode_hit` has no `pp_eff_name` (2.2), so an explosion adds no screen effect. What the
   factor does to a screen effect is HUD 20's (**unestablished** here).
3. If the section has `cam_eff_name`: `cam_eff_cyclic` is read as a boolean; a **blended camera effect** is made
   with the **strength** *c* = *φ* clamped to [0, 1], the number, cyclic as read; the motion file `cam_eff_name`
   names is loaded and its first motion played, looped when cyclic (`EW` 6.1 steps 1 and 2); its remaining life is
   the motion's length (`EW` 6.1 step 3); it is added to the player's manager (`EW` 6.2: an effect of the same
   number already there is replaced one update later).

With the data: a non-cyclic blended camera effect of `camera_effects\shell_shock.anm`, life 1 s, number 54, strength
min(1, max(0.001, *φ*)) [D2b, D4]. A second explosion within the second replaces the first one's effect.

### 8.3 What the blended camera effect does

The player's manager keeps and applies it as `EW` 6.2 states; its validity (cyclic, or remaining life above 0) and
the lowering of its life are those of `EW` 6.2 [C2b, C2c]. When processed, after the life is lowered and the motion
advanced by `dt_f`, the camera (position **c**, direction **d**, up **n**) is changed as follows instead of `EW`
6.2's relative change [C3, C3b, C3c, C3e]:

1. *C* = the camera's matrix with rows **n** × **d**, **n**, **d**, **c** (fourth column 0, 0, 0, 1); *A* = the
   motion's current matrix (the one `EW` 6.2's relative change uses); *M* = *A* · *C* (4 × 4, row-vector
   convention). Rows 1, 2 and 3 of *M* are the up, the direction and the position the relative change would give.
2. *q*꜀ and *q*ₘ = the quaternions of the rotation parts of *C* and *M* (8.4).
3. *c* is clamped to [0, 1] again. *δ* = *q*ₘ · *q*꜀ (summed in the order *z*, *y*, *w*, *x*). If *δ* < 0: *δ* = −*δ*
   and the sign *σ* = −1; otherwise *σ* = 1.
4. If 1 − *δ* > 10⁻⁵: *θ* = π/2 − *δ* · (0.892399 + *δ*² · (1.693204 + *δ*² · (−3.853735 + 2.838933 · *δ*²))) (the
   single-precision constants 0x3F647443, 0x3FD8BAE9, 0x4076A398, 0x4035B114, and π/2 as 0x3FC90FDB; evaluated
   innermost first, as written) <!-- spec-lint: constant -->; *w*꜀ = sin(*θ* − *θ* · *c*) · (1 / sin *θ*), *w*ₘ = sin(*θ* · *c*) · (1 / sin *θ*)
   (sines and the reciprocal in x87, each product rounded to single precision). Otherwise *w*꜀ = 1 − *c*,
   *w*ₘ = *c*.
5. *q* = *q*꜀ · *w*꜀ + *q*ₘ · (*σ* · *w*ₘ), component by component (not normalised); *Q* = the matrix of *q* (8.4).
6. The new direction is row 2 of *Q*, the new up row 1 of *Q*, the new position *M*'s row 3 · *c* + **c** · (1 − *c*),
   component by component. Nothing else of the camera changes.

*θ* is a rough stand-in for the arc cosine of *δ* (1.0112 at *δ* = 0.5, where the arc cosine is 1.0472; exact at 0
and 1) [X5]. So strength 1 gives the relative change of `EW` 6.2, strength 0 leaves the camera as it was, and a
strength between turns the view part of the way and moves it the same part of the way. Example [X5]: a camera at the
origin looking along +*z* with up +*y*, and a motion pose turned 10° about the up axis and raised 0.1: strength 0.5
turns the view by 4.991° and raises it by 0.05; strength 1 by 10° and 0.1.

### 8.4 Quaternions

A quaternion is (*x*, *y*, *z*, *w*). From a matrix *m* (its upper 3 × 3 part) [C3d]: *T* = *m*₀₀ + (*m*₁₁ + *m*₂₂).

- If *T* > 0: *r* = √(*T* + 1) (x87), *w* = *r* · 0.5, *s* = 0.5 / *r*, *x* = (*m*₂₁ − *m*₁₂) · *s*, *y* = (*m*₀₂ −
  *m*₂₀) · *s*, *z* = (*m*₁₀ − *m*₀₁) · *s*.
- Otherwise a first component is chosen: if *m*₀₀ ≤ *m*₁₁, *y* when *m*₂₂ ≤ *m*₀₀, else *z*; if *m*₀₀ > *m*₁₁, *x*
  when *m*₂₂ ≤ *m*₀₀, else *z*. Its root is *r*ₓ = √((*m*₀₀ − (*m*₁₁ + *m*₂₂)) + 1), *r*ᵧ = √((*m*₁₁ − (*m*₀₀ + *m*₂₂))
  + 1) or *r*_z = √((*m*₂₂ − (*m*₀₀ + *m*₁₁)) + 1) (x87); it is used when above 0.1; otherwise the next component in
  the order *x* → *z* → *y*, *y* → *z* → *x*, *z* → *x* → *y* is tried. With the root *r* of the used component and
  *s* = 0.5 / *r*:
  - *x*: *x* = *r* · 0.5, *w* = (*m*₂₁ − *m*₁₂) · *s*, *y* = (*m*₁₀ + *m*₀₁) · *s*, *z* = (*m*₂₀ + *m*₀₂) · *s*;
  - *y*: *y* = *r* · 0.5, *w* = (*m*₀₂ − *m*₂₀) · *s*, *z* = (*m*₂₁ + *m*₁₂) · *s*, *x* = (*m*₁₀ + *m*₀₁) · *s*;
  - *z*: *z* = *r* · 0.5, *w* = (*m*₁₀ − *m*₀₁) · *s*, *x* = (*m*₂₀ + *m*₀₂) · *s*, *y* = (*m*₂₁ + *m*₁₂) · *s*.

  When no root is above 0.1 the quaternion is not set (**unestablished**: which value is then used).

The matrix of a quaternion: *m*₀₀ = 1 − (*z*² + *y*²) · 2, *m*₀₁ = (*yx* − *wz*) · 2, *m*₀₂ = (*wy* + *zx*) · 2,
*m*₁₀ = (*wz* + *yx*) · 2, *m*₁₁ = 1 − (*z*² + *x*²) · 2, *m*₁₂ = (*zy* − *wx*) · 2, *m*₂₀ = (*zx* − *wy*) · 2,
*m*₂₁ = (*wx* + *zy*) · 2, *m*₂₂ = 1 − (*y*² + *x*²) · 2 (row 3 (0, 0, 0, 1)).

## 9. Examples

**A thrown F1** on flat ground, the player 5 m away, frames of `dt_f` = 1/60 s:

1. At the start the grenade is hidden (4.1). The marks: with the centre 0.1 above the middle of a 2 m square floor
   made of two triangles that share a diagonal through the middle, both triangles' nearest point is the middle,
   on their shared edge (*s* = *t* = 0.5), at *δ* = 0.1: two marks of size 0.6 at the middle; a triangle whose nearest
   point is one of its corners gets none [X4]. **Disputed in review:** this holds only when the shared diagonal is
   each triangle's edge **v**₁**v**₂ (its first vertex a corner of the square); where the diagonal is a triangle's
   edge **v**₀**v**₁ or **v**₀**v**₂, *s* or *t* is 0 there and that triangle gets no mark (7.3 step 3).
2. `explosions\explosion_01` (life 6000 ms, auto-remove) is placed with row 1 = the normal (up on flat ground:
   rows 0 and 2 (0, 0, −1) and (1, 0, 0)) and the grenade's velocity, and played.
3. The light: colour (1.9, 1.4, 0.5), range 25 at the centre; after the first update *f* = 0.980392 (range 24.51),
   after 30 updates 0.411765; it is switched off at the 52nd update [X2] (with the F1's `explode_duration` 3).
   **Disputed in review:** 24.51 is the range handed to the light record, not its range: the change is below a tenth
   of the stored 25 and is ignored (`DL` 2.2), so the light's range stays 25 until the handed range falls below 22.5,
   and then steps down by at least a tenth at a time.
4. The camera: *φ* = 0.8333334, so a 1 s `shell_shock` motion applied at strength 0.833 [X3].

**The smoke grenade** (`grenade_gd-05`): it is not hidden at the start; `explosions\explosion_dym` (12 s, not
auto-remove) is held and re-placed at the grenade's position at each update; the light (0.9, 0.6, 0.5), range 2,
fades over 2.85 s; at 10 s the grenade is hidden; when the explosion finishes (at least 12 s, `ED` 2.2) the smoke
effect is removed at once.

## 10. Relation to other specifications

- `ED` 2.1 step 2 ("WP-17's sound, marks, light and particles start") and step 4 (the camera effect with
  (30 − *d*)/30) are section 3 and 8.1; the factor is f32(30 − *d*) × f32(1/30) [R1].
- `ET` 4.5's fuse effect (`set_timer_particles`) is WP-15's; nothing here applies to it.
- `hud-scope` 20 lists `[explode_effector]` among the screen effects' data: the section it names holds only a camera
  effect (2.2), which `hud-scope` 2 leaves outside HUD 20 and this specification covers (8).
- `weapons-scope` 5 gives `wm_size` of the explosives to WP-17: it is read here (2.1) and used only by the fragments
  (`ED` 3; what a fragment's mark is, WP-7).

## 11. Unestablished and believed

- The values of `light_color` components not supplied by the text (2.1; none in the data).
- The step over a hidden explosive's shell elements (4.1; believed: their collision switched off).
- That an effect object's own transform stays the identity, so that a moving effect is placed with the world axes and
  the explosive's position as velocity (5.3; believed).
- What becomes of a held moving effect when the explosive part's destroy step runs first (5.3).
- That the light record is a point light (6.1; believed, no type set).
- That an explosive explodes once, so its mark shader list is made once (7.1; believed).
- The order of the collision tree's walk, which decides which marks are made when more than `max_count` qualify
  (7.2).
- How the renderer places and draws a surface mark (7.3).
- That the level's current entity is the player while playing (8.1; believed).
- What the factor does to a screen effect (8.2; HUD 20's), and the quaternion used when no root is above 0.1 (8.4).
- The exact rounding of the x87 steps (conventions).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll`.
- Data examined: the `system.ltx` tree (the explosive sections, `[explosion_marks]`, `[explode_effector]`,
  `effector_explode_hit`), `particles.xr` (the groups' time limits and member sources), `shaders.xr`,
  `anims\camera_effects\shell_shock.anm` (its motion header).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra,
  disassembly with objdump; tables of virtual functions from run-time type information): the explosion's loader and
  constructor, its start, update, finish and destroy steps, the hiding steps, the effect basis, the effect object's
  creation and placement, the velocity query, the light start, update and switch-off, the mark shaders and the mark
  placement with its nearest-point routine, the effect start routine and the blended camera effect with its
  quaternion routines; of `bin\XR_3DA.exe` (decompilation): the ray test, the renderable's construction, the motion
  loader and length, the camera effect's base processing; of `bin\xrCDB.dll` (decompilation): the box query and its
  triangle test. Constants read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/explosion-effects/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
