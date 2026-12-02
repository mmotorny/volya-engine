# Shot effects

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what a weapon's shot shows
besides the bullet: the muzzle flame, the smoke and the ejected shells (`flame_particles`, `smoke_particles`,
`shell_particles`, the silencer's `silencer_flame_particles` and `silencer_smoke_particles`, the launcher's
`grenade_flame_particles`, and the second flame `flame_particles_2`), the points they leave from (the hud section's
`fire_bone`, `fire_point`, `fire_point2`, `shell_point`, and the weapon section's points for a weapon seen from
outside), and the shot light (`light_color`, `light_range`, `light_var_color`, `light_var_range`, `light_time`,
`light_disabled`, and the silencer's `silencer_light_*`). It is WP-9 of `docs/behavior/weapons-scope.md` (section
3) and owns the names section 5 gives WP-9, with `flame_particles_2` and `silencer_flame_particles` (section 5's
note) and the read but unused `shot_particles` (section 2.4). It also defines the **fire point**, **fire point 2**
and the **fire direction** that `weapon-firing.md` and the sound specifications place things at.

Builds on (not repeated):

- `docs/behavior/weapon-firing.md` (cited as `WF`): the shot (4.1), the trace (4.2), firing ends (3.3), the silencer
  case (6.3), the second trigger (7), the holder's fire origin and direction (6.1).
- `docs/behavior/weapon-states.md` (`WS`): the hud section and the first-person model, the client update.
- `docs/behavior/particle-lifecycle.md` (`P2`): placing an effect in world or local mode (5.1), play, deferred stop,
  playing (7); `docs/behavior/particle-groups.md` (`P6`): a group's length and looping (4).
- `docs/behavior/zone-idle-effects.md` 4.5 and `docs/behavior/artefact-idle-effects.md` 4.5, 4.6: the game's **effect
  object** (made from a name, played, updated by its own schedule and when drawn, destroyed).
- `docs/behavior/particle-drawing.md` (`P7`) 7.1: drawing effect objects.
- `docs/behavior/dynamic-lights.md` (`DL`): the light record, its fields and how they are updated (2), drawing (4 –
  6).
- `docs/behavior/autosave-timing.md` 2.3: the engine's scheduler.
- `docs/behavior/original-determinism.md` 2.2: the shared random generator.
- `docs/behavior/light-shadows-projection.md` 3.2: the player in first-person view.
- `docs/behavior/active-slot.md` 3: the player's scheduled update; `docs/behavior/script-api-engine-services.md`:
  the frame time `f_time_delta`; `docs/behavior/object-visual-and-transform.md` (`OV`): an object's transform and
  the row-vector convention; `docs/formats/ltx-config.md`: reading keys.

Conventions:

- Matrices are in the row-vector convention of `OV`: a point **p** is mapped by [**p** 1] · *M* (rows 0 – 2 are the
  axes, row 3 the translation), a direction by [**d** 0] · *M*. × is the cross product, |**a**| the length.
  Arithmetic is IEEE single precision unless stated. `f32(x)` is *x* rounded to single precision.
- The **weapon**, its **hud section**, its **first-person model**, its **holder** and the **client update** are as in
  `WS`. The weapon's **draw step** is the step that runs each time the weapon is drawn; it ends by drawing the
  first-person model when that is due (HUD 26 of `hud-scope`).
- **Frame**: the engine's frame counter; "once per frame" means at most once for each value of it.
- Owners of related behaviour: firing WP-2, the bullet WP-6, tracers WP-8, launchers and their grenades WP-12, the
  knife WP-20, weapons on bodies (the weapon's transform and the weapon section's points) WP-18, the first-person
  model's placement and drawing HUD 26, sounds S19.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCore.dll`,
  `bin\xrRender_R1.dll` and the game data); the game was not run. Inferred statements are marked **believed**; what
  could not be established is marked **unestablished**. Bracketed ids are checks in `checks/shot-effects/checks.py`
  of the dirty workspace (`python3 -I checks.py`).

## 1. Summary

At each shot a weapon may start up to four particle effects and a light: an **ejected shell** at the shell point,
a **muzzle flame** and a **smoke** at the fire point, a **shot effect** at the bullet's origin, and the **shot
light** at the fire point; a launcher's grenade shot starts a **second flame** at fire point 2 instead. The flame
and the second flame follow the muzzle until they end; the smoke and the shot effect stay where they were made;
the shells fly off with the weapon's velocity. The light takes a slightly varied colour and range at each shot and
fades linearly to nothing over `light_time` seconds. Whether the points come from the first-person model (the
player looking through his own eyes) or from the weapon's model in the world decides where all of these appear.

## 2. Keys

### 2.1 Weapon section

Every weapon class's load reaches one common weapon load, which reads, from the weapon section and with the empty
prefix, in this order [R1, R1b]:

1. `light_disabled` (a boolean; when absent the light is **enabled**, otherwise enabled = not the value);
2. the shot parameters (`WF` 6.3);
3. the **shot light** keys (2.2);
4. the **shell** keys: `shell_particles` when present, and then `shell_point` (three numbers) [R3];
5. the **effect names**, each when present: `flame_particles`, `smoke_particles`, `shot_particles`; then the
   **current flame** is set to the flame name and the **current smoke** to the smoke name [R4].

Then [R5]: `flame_particles_2`, when present, becomes the **second-flame name**; `fire_point` (required) and
`fire_point2` (when absent: `fire_point`) are the weapon's **world points**, with `shell_point` of step 4 the world
shell point. A weapon with the magazine (every class but the knife) reads, only when its `silencer_status` is 2,
`silencer_flame_particles` and `silencer_smoke_particles`, each when present; a name not read is none [R6, R8b].
The launcher kinds (`WP_AK74`, `WP_GROZA`) read `grenade_flame_particles` (required), which becomes the second-flame
name [R7].

A three-number key is read as up to three comma-separated numbers; the missing ones are 0 [R2b].

### 2.2 The shot light keys

Read only while the light is enabled, each key name with a prefix (the empty one at load) [R2]: `light_color` (three
numbers; alpha 1), `light_range`, `light_var_color`, `light_var_range`, `light_time` (seconds). The light's
**remaining time** is set to −1 (unlit).

### 2.3 The silencer case

When the weapon's addon state is applied (`WF` 6.3), in the silencer case the current flame becomes the silencer
flame name, the current smoke the silencer smoke name, and the shot light keys are read again with the prefix
`silencer_`; otherwise the current flame and smoke become the plain names again and the light keys are read with the
empty prefix [R8]. No weapon section has `silencer_flame_particles`, so a weapon in the silencer case shows no
muzzle flame (D1).

### 2.4 Hud section

The hud section of a weapon gives its **hud record**, one per hud section (made when a weapon first loads it,
**believed** kept for the run) [R9]: the first-person model (`visual`); `fire_bone`, the model's bone the points
hang on (a fatal error, `There is no '%s' bone for weapon '%s'.`, when the model lacks it); `fire_point` (three
numbers); `fire_point2` (when absent: `fire_point`); and `shell_point`, read only when the weapon section has
`shell_particles`, else (0, 0, 0). `shot_particles` is read but no section has it (D1), so the shot effect never
appears.

## 3. Points, direction and the effect transform

### 3.1 The first-person flag

A weapon has a **first-person flag**. In each scheduled update of the player (`active-slot` 3), the item in the
player's active slot gets the flag set to whether the player is in first-person view (`light-shadows-projection`
3.2: the player is the level's current view object, its active camera is the first-person camera, and it is in no
holder or its holder passes two tests of its own) [F2b]. The flag is cleared when the weapon goes offline (8) and at
some steps of the first-person model's own handling [F2c] (**believed**: whenever the weapon leaves the player's
hands; the steps are HUD 26's). A weapon held by anyone else never has it set (**believed**: the player's update is
the only place that sets it).

### 3.2 Bringing the points up to date

The **fire point**, **fire point 2**, **shell point**, **fire direction** and **effect transform** *E* are computed
at most once per frame, when one of them is needed and the frame has changed; the weapon's own transform is brought
up to date first (WP-18, **believed**) [F1, F4]:

- **First person** (the first-person flag is set and the weapon has a holder) [F1, F1b]: the first-person model's
  bones are computed; with *B* the fire bone's matrix in the model's space and *H* the transform the first-person
  model is drawn with (HUD 26), the fire point is [**f** 1] · *B* mapped by *H*, where **f** is the hud record's
  fire point; likewise fire point 2 (the hud `fire_point2`) and the shell point (the hud `shell_point`). The fire
  direction **d** = [0 0 1 0] · *H* (row 2 of *H*). *E* is the identity with row 2 replaced by **d** and then rows
  0 – 2 rebuilt from **d** as the basis of 3.3; row 3 stays (0, 0, 0, 1).
- **Otherwise** (world) [F1c]: with *X* the weapon's transform (`OV`), the fire point, fire point 2 and shell point
  are the weapon's world points (2.1) mapped by *X*; the fire direction is row 2 of *X*; *E* = *X*.

### 3.3 The basis

From a direction **d** [F2]: **k** = **d** scaled by sqrt(1 / (**d** · **d**)). If |*k*ᵧ − 1| < 0.00001 (straight up):
**i** = (−*k*ᵧ, *k*ₓ, 0) / |(*k*ₓ, *k*ᵧ)|; otherwise **i** = (*k*_z, 0, −*k*ₓ) / |(*k*ₓ, *k*_z)|. Then **j** = **k** ×
**i**. Rows 0, 1, 2 are **i**, **j**, **k**. Test vectors [X1c]: **d** = (0, 0, 1) gives the identity axes; (0, 1, 0)
gives **i** = (−1, 0, 0), **j** = (0, 0, 1); (0.6, 0, 0.8) gives **i** = (0.8, 0, −0.6), **j** = (0, 1, 0).

### 3.4 The holder transform

At one step of the shot (5.1) a weapon without the first-person flag and with a holder replaces *E* by a transform
built from the holder's fire direction **d** (`WF` 6.1: for the player its camera's direction) [F3, F3b]: row 0 =
(*d*_z, 0, −*d*ₓ), row 1 = **d** × row 0, row 2 = **d** (none of them normalised: for a direction pitched by *a*,
rows 0 and 1 have length cos *a*), row 3 = the weapon's position (row 3 of *X*). The matrix's fourth column is taken
from values the program does not set (**unestablished**; **believed** without effect, placement using the rows'
first three entries). Example: **d** = (0, −0.6, 0.8) gives rows 0, 1 = (0.8, 0, 0), (0, 0.64, 0.48) [X1c]. *E*
keeps this value for the rest of the frame (3.2 recomputes it only in a later frame).

## 4. Effect objects

### 4.1 Making, placing and ending

Each effect is an effect object (zone-idle-effects 4.5) made from a name with an **auto-remove** switch [E1]. At
creation, with *L* the length of its effect or group (P2 7; a group's length is its time limit, P6 4) [E1b]:

- *L* ≤ 0 without auto-remove: the object's **life** is 0 and it is marked **looped**;
- *L* ≤ 0 with auto-remove: an assertion failure (`Can't set auto-remove flag for looped particle system.`);
- otherwise its life is trunc(f32(*L* × 1000)) milliseconds.

Each scheduled update of the object lowers its life by the elapsed time the scheduler gives it (the world-clock
milliseconds since its previous run, at least 1 and at most 1000; **believed**: counted from its registration for
the first run); an auto-remove object whose life is then below 1 is destroyed (artefact-idle-effects 4.6) [E1c].

Two placements are used [E1d]:

- **fixed placement** with a matrix *M*: the instance is placed in local mode (P2 5.1) by *M* with velocity (0, 0,
  0), and the object keeps *M* as its own transform; its particles stay in the effect's own space and are drawn by
  *M*, so the effect moves only when it is placed again;
- **moving placement** with *M* and a velocity **w**: the instance is placed in world mode by *M* and **w** (P2 5.1,
  5.2); particles already made stay where they are.

**Stop** means the deferred stop of P2 7; **destroy** as artefact-idle-effects 4.6. The weapon's effect objects are
drawn as other effect objects (P7 7.1) (**believed**: no step of the weapon draws them in the first-person view's own
lists).

### 4.2 The plain effect start

Starting a plain effect with a name, a point **p**, a velocity and an auto-remove switch, into a holding place
[E2, E2b]:

1. no name: nothing;
2. the holding place already holds an object: it is only placed (step 3's placement); nothing else;
3. otherwise an object is made from the name, **placed**: fixed placement by *E* with row 3 replaced by **p** (the
   velocity is not used); then played.

Placing such an object also ends it when it is not auto-remove, not looped and its life is 0 or less: it is then
stopped and destroyed at once.

## 5. The effects of a shot

### 5.1 The shot

The shot of `WF` 4.1 (every kind but the pistols) does, after the shoot motion, in this order [S1]:

1. **V** = the weapon's own velocity: its physics body's linear velocity, (0, 0, 0) when it has no physics body
   (**believed**: the case while it is held, `item-physics`);
2. the **shell start** (5.4) at the shell point with **V**;
3. the **flame start** (5.2);
4. the holder transform (3.4);
5. the **smoke start** (5.3) at the fire point.

The pistols' shot (`WP_PM`, `WP_HPSA`, `WP_USP45`, `WP_WALTH`) does the same without step 4; after step 3 it checks
that the flame is not looped (an assertion failure, `can't set looped particles system for shoting with pistol`)
[S2]. The trace (`WF` 4.2 step 6) then starts the **shot effect** (`shot_particles`, none in the data) as a plain
effect (4.2) with auto-remove at the last bullet's origin, and, when the light is enabled, the **light start** (6.1)
[S3, E4b].

### 5.2 The muzzle flame

The weapon holds at most one flame [E3, E3b, E3c]:

- **Flame start**: with no current flame name or an empty one, nothing. If the held flame is looped and playing, it
  is only placed (flame placement). Otherwise the held flame, if any, is let go (**flame stop**), and a new flame is
  made from the current flame name without auto-remove, given the flame placement, and played.
- **Flame stop**: the held flame gets auto-remove, is stopped and is no longer held (so it is destroyed by its life,
  4.1; a looped one, whose life is 0, at its next scheduled update).
- **Flame placement**, at each client update of the weapon and at the start: fixed placement by *E* with row 3
  replaced by the fire point; then a held flame that is not looped, not playing and has life 0 or less is stopped and
  destroyed.

So a flame follows the muzzle; it ends when its effect has stopped playing and its life (its length) has run out,
and a later shot replaces a flame still held. Firing ends (`WF` 3.3) stops a looped flame [U4].

### 5.3 The smoke

**Smoke start** at a point **p**: a plain effect (4.2) of the current smoke name, with auto-remove, at **p**; a new
object each time, never placed again [E4b]. In first person *E* is the basis of the hud fire direction; otherwise it
is the holder transform of 3.4 (step 4 of 5.1 runs just before; a shot always has a holder, `WF` 3.2).
**Disputed in review:** "otherwise it is the holder transform" holds only for the shot of 5.1. The pistols' shot
(no step 4) and the double-barrel's second fire (5.5, which builds no holder transform) place their smoke by *E* as it
stands: outside first person the weapon's transform *X* of 3.2, unless a holder transform was already built earlier in
the same frame.

### 5.4 The ejected shells

**Shell start** at a point **p** with a velocity **w** [E4]: when the weapon has a shell name and **p** is within 2 m
of the camera (squared distance to the camera position 4 or less), an object is made from the shell name with
auto-remove, given the moving placement by *E* with row 3 replaced by **p** and the velocity **w**, and played.
Shells beyond 2 m are not shown.

### 5.5 The second flame

**Second-flame start** [E5]: a plain effect (4.2) of the second-flame name without auto-remove at fire point 2,
held by the weapon (a held one is only placed again). At each client update a held second flame is placed again at
fire point 2 (4.2), which also ends it once its life has run out. Releasing the second trigger (`WF` 7) removes a
looped second flame (stopped and destroyed at once) [E5b]. It is started:

- by the launcher kinds' shot in grenade mode (WP-12): the sound at fire point 2 (S19), the holder told, the second
  flame (no shell, smoke or flame) [S4];
- by the double-barrel's second fire (`WF` 7) with a full magazine: shell start at the shell point (with **V**),
  flame start, second-flame start, then smoke starts at the fire point and at fire point 2 [S5].

## 6. The shot light

### 6.1 Light start

At the light start [L1, L1b]:

1. If the weapon has no light record, the renderer makes one (a point light by default, `DL` 2.1). Its shadow
   setting is on only with a renderer that reports itself as 0x5a; the first renderer reports 0x51, so it is off.
2. If the light was already started in this frame, nothing more. Otherwise the remaining time becomes
   `light_time`, and the current colour and range are drawn: with *v* = `light_var_color`, each colour component *c*
   becomes *c* + (−*v* + *r* · 2*v* · (1 / 32767)), each *r* a draw of the shared generator (`original-determinism`
   2.2), drawn for blue, then green, then red; the alpha is 1; the range becomes `light_range` + (−*v*′ + *r* · 2*v*′
   · (1 / 32767)) with *v*′ = `light_var_range`, a fourth draw. (Each step rounds to single precision; −*v* is
   computed as −0 − *v*.)

The light record is kept until the weapon goes offline (8).

### 6.2 Each draw step and each client update

At each draw step of the weapon, while the light record exists and the remaining time *t* is above 0 [U2, L2]: with
*f* = *t* / `light_time`, the record's position becomes the fire point, its colour (*R*, *G*, *B*) the current
colour × *f* (alpha 1), its range the current range × *f*; it is switched on if it is off (`DL` 2.2 applies its
thresholds to the position and range).

At each client update of the weapon, while the record exists and *t* > 0 [U1, L3]: *t* ← *t* − `f_time_delta`;
when *t* ≤ 0 the record is switched off.

The client update runs before the weapon's state step (`WF` 3.2), so the light started by a shot is first drawn
with *f* = 1 (**believed**: drawing follows the updates within a frame). Example (`wpn_ak74`, `light_time` 0.2, a steady frame time f32(1/60)): the light is drawn with
*f* = 1, 0.9167, 0.8333, …; the 12th update after the shot leaves *t* = 1.1 × 10⁻⁸, the 13th switches it off [X1b].
Its red component is 0.55, 0.600002 or 0.65 for draws 0, 16384 or 32767, its range 4.5 to 5.5 [X1].

## 7. Each client update

Each client update of a weapon does, after the steps of `WS`: the light's time (6.2), the flame placement (5.2), the
second flame's placement (5.5) [U1].

## 8. Going offline

When the weapon goes offline: the first-person flag is cleared; the flame is let go (flame stop); the second flame is
removed (stopped and destroyed at once); the light record is switched off and released [U3].

## 9. Data

- 66 weapon sections [D1]: `flame_particles` `weapons\generic_weapon05` in 40, `weapons\generic_weapon03` in 11,
  `weapons\generic_weapon06` in 2, `weapons\generic_weapon_gauss` in 1, empty in 6 (`wpn_ak74u_m1`, `wpn_colt_m1`,
  `wpn_knife`, `wpn_l85_m2`, `wpn_lr300_m1`, `wpn_mp5_m2`), absent in 6 (`wpn_pb`, `wpn_rpg7`, `wpn_val`,
  `wpn_val_arena`, `wpn_val_m1`, `wpn_vintorez`). `smoke_particles` `weapons\generic_shoot_00` in 63,
  `weapons\generic_weapon07` in `wpn_gauss`, `weapons\generic_weapon02` in `wpn_rpg7`, absent in `wpn_knife`.
  `shell_particles` `weapons\generic_shells` in 51; absent in the shotguns and double-barrels, the RG-6s, the RPG-7,
  the knife and `wpn_gauss`. No section has `shot_particles`, `flame_particles_2` or `silencer_flame_particles`.
- Every named effect is a group of `particles.xr` with a time limit [D2, D2b]: `generic_weapon05`, `03`, `06` 0.2 s
  (life 200 ms), `generic_weapon_gauss` 0.5 s (500), `generic_weapon01`, `generic_shoot_00`, `generic_weapon02`,
  `generic_shells` 1 s (1000), `generic_weapon07` 1.55 s (1550). None is looped, so no flame is ever looped and no
  auto-remove effect fails.
- `light_disabled` is `true` in 12 sections (the six with an empty flame, `wpn_pb`, `wpn_svu`, `wpn_val`,
  `wpn_val_arena`, `wpn_val_m1`, `wpn_vintorez`) and absent elsewhere; every other section has the five light keys
  [D3]. `light_color` is 0.6, 0.5, 0.3 in 52, 1.3, 1.5, 2 in `wpn_gauss` (`light_time` 0.5), 0.95, 0.95, 0.3 in
  `wpn_rpg7` (`light_range` 20, `light_time` 0.75). `wpn_ak74`: range 5, colour variation 0.05, range variation
  0.5, time 0.2.
- `silencer_status` 2 in 11 sections (`wpn_beretta`, `wpn_desert_eagle`, `wpn_eagle_m1`, `wpn_fort`, `wpn_fort_m1`,
  `wpn_lr300`, `wpn_mp5`, `wpn_mp5_arena`, `wpn_mp5_m1`, `wpn_sig220`, `wpn_usp`); all of them have
  `silencer_smoke_particles` `weapons\generic_shoot_00` and the silencer light keys (range 0.01, colour variation
  0.05, range variation 0.5, time 0.2; colour 0.6, 0.5, 0.3 except `wpn_lr300`'s single number 0.58, read as 0.58,
  0, 0) [D3b].
- `grenade_flame_particles` is `weapons\generic_weapon01` in all 21 launcher-kind sections (24 sections have it)
  [D3c].
- 33 hud sections [D4]: `fire_bone` `wpn_body` in 28, `wpn_barrel_0` in 2, `binoculars`, `wpn_knife_0`, `grenade_0`
  (`wpn_rpg7_hud`) in one each; every first-person model has its fire bone. Every hud section has `fire_point` and
  `shell_point`; 10 have `fire_point2`. No hud section is shared by weapons that differ in having `shell_particles`
  [D4b]. `wpn_ak74_hud`: fire point 0.09, 0.02, −0.06, fire point 2 0.30, 0, 0.05, shell point −0.065, 0, −0.045;
  `wpn_ak74` world points: fire point 0, 0.216, 0.638, fire point 2 0, 0.216, 0.730, shell point 0, 0.216, 0.174
  [D4c].

## 10. Example

The player fires `wpn_ak74` (no silencer, launcher off) in first-person view:

1. The shot brings the points up to date: the hud fire point (0.09, 0.02, −0.06) on bone `wpn_body`, mapped by the
   bone and the first-person model's transform; *E* is the basis of the model's forward axis.
2. **V** = (0, 0, 0) (believed: no physics body while held). The shell point (−0.065, 0, −0.045 on the bone) is
   within 2 m of the camera, so a `weapons\generic_shells` object (life 1000 ms) is made, placed in world mode by
   *E* at the shell point, and played.
3. A `weapons\generic_weapon05` flame (life 200 ms, not auto-remove) replaces any held one and is placed at the fire
   point; it follows the muzzle at each client update until its group has stopped and drained and 200 ms of its life
   have passed.
4. No holder transform (first person). A `weapons\generic_shoot_00` smoke (life 1000 ms, auto-remove) is placed once
   at the fire point and stays there.
5. After the bullet, the light starts: colour 0.6, 0.5, 0.3 each varied within ±0.05, range 5 ± 0.5, fading over
   0.2 s at the fire point.

Seen from outside (another character's `wpn_ak74`, or the player in another camera), the same happens at the world
points (0, 0.216, 0.638) and (0, 0.216, 0.174) mapped by the weapon's transform, and the smoke takes the holder
transform built from the holder's fire direction.

## 11. Unestablished and believed

- Which steps clear the first-person flag besides going offline, and that only the player's update sets it
  (believed: it is on only for the player's item in first-person view).
- That a held weapon has no physics body, so **V** = (0, 0, 0) for its shells (believed).
- The fourth column of the holder transform (3.4): taken from unset values (unestablished); believed without effect.
- That the weapon's effect objects are drawn with the world, not in the first-person view's lists (believed).
- The first elapsed time an effect object's schedule gives it (believed: from its registration).
- That a hud record, made by the first weapon that loads its hud section, is kept for the run (believed).
- That the weapon's own transform is brought up to date before the points (believed WP-18's step).

## Gaps found in review

- The basis of 3.3 for a direction pointing straight down (*k*ᵧ close to −1): the second case then divides by
  |(*k*ₓ, *k*_z)| = 0; what the effects placed by such a transform show is not stated.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCore.dll`,
  `bin\xrRender_R1.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections' effect, light and point keys, their 33
  hud sections), the hud first-person models' bone lists (decoded after `skeletal-motions.md`), `particles.xr`
  (effect and group records, after `particles-xr.md`).
- Analysis: static analysis (headless decompilation and instruction listings with Ghidra; tables of virtual
  functions from run-time type information) of the weapons' loads and the shooting keys' readers, the hud record
  reader, the addon-state step, the fire-point update and the basis routine, the holder transform, the shot per kind,
  the trace, the flame, smoke, shell, shot-effect and second-flame steps, the light start, draw and update, the
  client update, the draw step, going offline, the player's scheduled update and its first-person test, the effect
  object's creation, placement, stop and schedule, the engine's scheduler step, the core library's three-number key
  reader and name store, the first renderer's light record and generation value. Constants read from the binaries.
  No execution or debugging; the game was not run.
- The checks in `checks/shot-effects/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
