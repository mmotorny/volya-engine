# Bullet impacts and hits

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what a bullet does at a
contact: the impact response that pierces, ricochets or stops it by material (`k_pierce`, `collision_energy_min`,
`collision_energy_max`), the hit it makes on an object (power from the shot's power and the bullet's speed,
impulse, type, armour piercing), explosive rounds (`explosive`, the `[bullet_manager]` `explode_particles`), the
mark (`wm_size` with the material pair's marks) and the pair's sounds and particles. It is WP-7 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-7.

Builds on (not repeated):

- `docs/behavior/bullet-flight.md` (cited as `BF`): bullets and their makers (1), the settings' reading (1.3), the
  update and the hand-over (2.1), the step, its contacts and the ricochet mark (3), contacts with level triangles
  and objects, factor 0 and what a contact records (5), aimed bullets (6).
- `docs/behavior/weapon-firing.md` (`WF`): the bullet's parameters (6.2), among them its power (`k_hit` ×
  `hit_power` for the difficulty) and impulse (`k_impulse` × `hit_impulse`), and the silencer's factors (6.3).
- `docs/formats/material-pairs.md` (`MP`): a pair's collide sound, particle and mark lists (2 – 4) and finding
  the pair of two materials (5).
- `docs/formats/level-cform.md` (`LC`): materials, their flags (3.2: **dynamic** 0x100) and a level triangle's
  material and bit 15 after loading (3.3).
- `docs/behavior/particle-collision.md` (`PC`): the bone elements of an object's collision form (3.3).
- `docs/behavior/particle-lifecycle.md` (`PL`): the normal deviate g(σ) (2.2).
- `docs/behavior/original-determinism.md` (`OD`): the shared generator (2.2).
- `docs/behavior/environment-hits.md` (`env`): the hit event and how it reaches its target (2).
- `docs/behavior/player-hits.md`: what a hit does to the player.
- `docs/behavior/sound-positional.md` (`S2`): playing a sound at a position (3.2).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- A **bullet**, its **holder**, **weapon**, **position**, **direction** *d* (a unit vector), **speed**, **start
  speed**, **power** and **impulse** are those of `BF` 1.2 and `WF` 6.2. A **contact** is one of `BF` 5: with a
  level triangle or with a bone element of an object, at the **contact point** of `BF` 5.1, with the contact's
  **material**. **Factor 0** of a material is that of `BF` 5.2.
- A **draw** is one draw *k* (0 … 32767) of the shared generator (`OD` 2.2). "draw mod *c*" picks item *k* mod *c*
  of a list of *c* items (0 based).
- **Single play** is game type 1. Arithmetic is in single precision unless said otherwise; x · y is the dot product,
  x × y the cross product of vectors.
- Owners of related behaviour: the flight and the contact test `BF`; tracers WP-8; the knife's strike WP-20;
  explosions and their fragments WP-16; what a hit does to the player `player-hits`, to other creatures CH-21, to
  physics bodies PH-9; the sounds' volume and other playing details S20 (`level-sound-scope`).
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrRender_R1.dll`,
  `bin\xrRender_R2.dll`, `bin\xrSound.dll` and the game data); the game was not run. Inferred statements are
  marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are checks in
  `checks/bullet-impacts/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. What a bullet carries to a contact

### 1.1 Settings

`[bullet_manager]` is read with the other settings of `BF` 1.3 [C1]:

| Key | Read as | Value |
|---|---|---|
| `collision_energy_min` | float | 0.80 |
| `collision_energy_max` | float | 0.5 |
| `explode_particles` | a comma-separated list, each item kept as a particle effect name | `explosions\expl_bullet`, `explosions\expl_bullet_00`, `explosions\expl_bullet_01` |

Despite their names, `collision_energy_min` is a factor and `collision_energy_max` an upper limit of the ricochet's
energy (2.5).

### 1.2 The bullet's values

Besides the values of `BF` 1.2, a bullet carries [C2, C2b]:

| Value | A shot (`WF` 6.2) | The knife's strike (WP-20) | An explosion's fragment (WP-16) |
|---|---|---|---|
| piercing factor | the round's `k_pierce` | 1 | (WP-16) |
| armour piercing | the round's `k_ap` (0 when absent) | 0 | (WP-16) |
| mark size | the round's `wm_size` | the knife section's `wm_size` | (WP-16) |
| bullet material | `objects\bullet` | `objects\knife` | `objects\bullet` |
| may ricochet | always | never | always |
| explosive | the round's `explosive` (off when absent) | no | no |
| hit flag | `WF` 6.2's further flag (5.1) | (WP-20) | as a shot in single play (5.1) |

The round's values come from its ammunition section when the weapon loads a round of that type; the rounds that
follow copy the section's values but keep the "may ricochet" and "explosive" flags of that load [C2]. The bullet's
power and impulse are `WF` 6.2's (`k_hit` × `hit_power` for the difficulty, `k_impulse` × `hit_impulse`, with the
silencer's factors of `WF` 6.3) [N1].

Data [D1]: the 28 ammunition sections (24 rounds and the 4 launcher rounds):

- no section has `k_ap`, so every shot's armour piercing is 0;
- `wm_size` is 0.05 in 27 sections and 0.1 in `ammo_og-7b`; `wpn_knife`'s `wm_size` is 0.10;
- `explosive` is on in 7 (`ammo_12x76_dart`, `ammo_12x76_zhekan`, `ammo_12x76_zhekan_heli`, `ammo_7.62x54_7h1`,
  `ammo_7.62x54_7h14`, `ammo_7.62x54_ap`, `ammo_gauss`) and absent in the others;
- `k_pierce` is above 1 in 18 (e.g. `ammo_5.45x39_ap` 1.75, `ammo_7.62x54_ap`, `ammo_9x39_ap` and
  `ammo_12x76_dart` 2.25, `ammo_gauss` 2.5, `ammo_9x18_pmm` 1.1, the four launcher rounds 1.25), 1 in 9 (e.g.
  `ammo_5.45x39_fmj`) and 0.8 in `ammo_12x70_buck`.

### 1.3 The contact's material

A contact's material gives factor 0 and whether it is **dynamic** (flag 0x100, `LC` 3.2) [C3]. Every
`creatures\*` material is dynamic and no `materials\*` one is; level triangles never have a dynamic material
(`LC` 3.3).

Data [D2] (`BF` 5.2 gives more): factor 0 is 0.25 in every `creatures\*` material but `creatures\phantom` (0.5); among others
`objects\barrel` 0.6, `objects\metal_box` 0.3, `objects\glass` 0.98, `objects\dead_body` 0, `materials\gravel`
0.5, `materials\metal_plate` 0.9, `materials\metal_pipe` 0.8, `materials\shifer` 0.975.

## 2. The impact response

Each recorded contact (`BF` 5.4) first copies the bullet into the record, then applies the response below to the
bullet itself, at once, within the step; the record also keeps the response's surface normal, hit power and impulse
[R0]. (Contacts with level triangles of factor 0 equal to 1 are ignored before this, `BF` 5.2.)

### 2.1 The surface normal *n*

- **Level triangle** [R1]: with its three vertices *v*₀, *v*₁, *v*₂ in stored order, *n* = (*v*₁ − *v*₀) ×
  (*v*₂ − *v*₁), made a unit vector when its squared length is above 1.1754944 × 10⁻³⁸ (otherwise kept as is).
- **Object** [R2]: *n* = the contact point − the centre of the bone element's shape as currently placed (`PC` 3.3;
  **believed**: what the program computes from the element's placed shape is its centre), made a unit vector. If its squared length is below 10⁻⁷ (also when the element cannot be found, which leaves
  *n* = 0), *n* = −*d* instead.

### 2.2 The values of the contact

With the bullet as it reaches the contact (earlier contacts of the step may have changed it) [R3]:

    r = speed / start speed
    H = power × r                       (the hit power, 5.2)
    P = piercing factor × factor 0 × r  (the piercing value)

If |factor 0 − 1| < 10⁻⁵, the response ends here: the bullet is unchanged and the contact's impulse is 0. Otherwise
2.3 to 2.6 follow.

### 2.3 The ricochet test

[R4]

1. The reflection **R** = *d* + *n* × ((*d* · *n*) × (−2)).
2. **R′** = **R** turned at random within the cone of 2.7, with the half-angle *A* = π/18 (10°; π in single
   precision).
3. One draw *k*: the bullet **ricochets** when it may ricochet (1.2) and *d* · **R′** > *k* × 1.5259255 × 10⁻⁵ +
   0.5 + *P* (strictly; *k* × 1.5259255 × 10⁻⁵ runs from 0 to 0.5).

Otherwise it pierces when *P* ≥ 1 (2.5) and stops when *P* < 1 (2.6).

### 2.4 Ricochet

[R5]

1. *e* = 1 − |*d* · *n*| × `collision_energy_min` (formed on the x87 unit, then stored); *e* = 0 when below 0,
   `collision_energy_max` when above it.
2. The direction becomes **R′**; the position becomes the contact point; the ricochet mark is set (so the step ends
   without moving, `BF` 3.4).
3. The new speed = (1 − factor 0) × speed × *e*.
4. The contact's impulse = (1 − new speed / old speed) × impulse × *r*.

### 2.5 Piercing (*P* ≥ 1)

[R6]

1. The new speed = factor 0 × speed; *q* = 1 − new speed / old speed.
2. The contact's impulse = impulse × *q* × *r*.
3. The position moves 10⁻⁵ m along *d*; then the direction becomes *d* deviated at random within the angle *q* ×
   π/36 (5° when *q* = 1), as 2.8 says.

### 2.6 Stopping (*P* < 1)

The speed becomes 0 (`BF` 3.2 then takes no further contact and 3.5 ends the bullet); the contact's impulse =
impulse × *r* [R6].

In every case the contact's hit power is *H* of 2.2.

### 2.7 The cone

**R′** from **R** and the half-angle *A* [R8]:

1. The angle *a* = g(*A*/3), the normal deviate of `PL` 2.2, its uniforms *U* = *k* × (1/32767) from draws and its
   sign from the C runtime's `rand` (not the shared generator); then clamped to −*A* … *A*.
2. One draw *k*: φ = *k* × 9.5876727 × 10⁻⁵ (π/32767, so 0 … π).
3. *t* = tan *a* (on the x87 unit, stored as single precision).
4. A basis of **R** = (*x*, *y*, *z*): if |*x*| < |*y*|, **u** = (0, *z*, −*y*) / √(*y*² + *z*²); otherwise
   **u** = (−*z*, 0, *x*) / √(*z*² + *x*²); **v** = **u** × **R**.
5. **R′** = **R** + **u** × (sin φ × *t*) + **v** × (cos φ × *t*), made a unit vector.

### 2.8 The deviation

The pierced direction from *d* and the angle *b* = *q* × π/36 [R9]:

1. Two draws *k*₁, *k*₂: *z* = cos(*k*₁ × π/32767), *s* = √(1 − *z*²), φ = *k*₂ × 1.9175345 × 10⁻⁴ (2π/32767);
   **w** = (cos φ × *s*, sin φ × *s*, *z*).
2. One draw *k*₃: *t* = tan *b* × *k*₃ × 3.0518509 × 10⁻⁵ (on the x87 unit; the *x* and *y* sums below use it
   unrounded, the *z* sum its single-precision value).
3. The direction = *d* + **w** × *t*, made a unit vector.

So **w** is a random unit vector, not one at right angles to *d*, scaled by up to tan *b*.

### 2.9 Draws

A response whose factor 0 is not 1 draws, in this order: the cone's (two draws per try of the normal deviate, one
C runtime `rand`, then φ), the ricochet test's one, and when the bullet pierces three more (*k*₁, *k*₂, *k*₃)
[R10]. The response runs where the bullet update runs (`BF` 2.1), so its draws interleave with the other users of
the shared generator (`OD` 2.2).

### 2.10 Objects in single play

After an object contact in single play the bullet remembers that object's id; the record's mark "same object as
the bullet's previous object contact" is cleared when the record is handed over, so in single play every object
contact makes its own hit (5) [R11]. (In other game types the mark suppresses repeated hits; not specified here.)

## 3. Handing contacts over

At the hand-over of `BF` 2.1 the recorded contacts are taken in the order recorded [V1]:

- a contact with a level triangle makes the **effects** of section 4 and nothing else (no hit);
- a contact with an object makes the effects of section 4, then the **hit** of section 5.

Each uses the record: the copy of the bullet as it reached the contact, the contact point, material, surface normal,
hit power and impulse (section 2).

## 4. Effects

### 4.1 The pair

The pair of the bullet's material (1.2) and the contact's material is looked up as `MP` 5 says [E1]. With no pair
there is no mark, sound or pair particle effect (4.3 – 4.6); the explosive round's effect (4.7) does not need one.

### 4.2 Exceptions for objects

- If the object is the one the level is controlled through (the player, in normal play: **believed**), the contact
  makes no effects at all and nothing is drawn [E2].
- If the object is of class `O_ACTOR` (the class of `[actor]`) and the game's record of that player has a certain flag (meaning
  **unestablished**; **believed** never set in single play), the effects of 4.3 – 4.6 are made with "show" off:
  their draws are still made but nothing is shown; the explosive round's effect still is [E8].

### 4.3 The mark on a level triangle

If the pair's mark list is not empty: mark = draw mod count; a static surface mark of that mark (`MP` 4) is placed at
the contact point on the contact triangle, with the bullet's mark size (1.2) [E3]. Both renderers make no mark on a
triangle with bit 15 (`LC` 3.3). In the shipped data every material that sets bit 15 has factor 0 equal to 1, so
bullets never record contacts with such triangles (`BF` 5.2) and the rule never applies [D4]. How a renderer keeps,
fades and draws marks (and any limit of distance or count) is **unestablished** here.

### 4.4 The mark on an object

If the pair's mark list is not empty: mark = draw mod count; a mark of that mark is added to the object's skeletal
model at the point *p* + *d* × (the contact's distance − 0.01), with *p* and *d* the position and direction of the
bullet as it reached the contact (so 1 cm short of the contact point along the ray), facing along *d*, with the
bullet's mark size [E4]. How the renderer applies it to the model is **unestablished** here.

### 4.5 The sound

If the pair's collide sound list is not empty: sound = draw mod count; that sound of the pair (the pair's own sound,
not a copy, `MP` 4) is played at the contact point (`S2` 3.2 "play at position", not looped, no delay), with the
bullet's holder as its owner (none when the holder no longer exists) [E5]. Since the sound is the pair's own, a
second impact that picks the same sound while it still plays restarts it at the new point (`S2` 3.2). Its volume and
the rest of playing are S20's.

### 4.6 The particle effect

If the pair's particle list is not empty: effect = draw mod count [E6]. The effect of that name is made with the
placement:

- **n** = the record's surface normal (2.1) for a level triangle, −*d* (*d* as the bullet reached the contact) for
  an object; made a unit vector;
- the axes **i** = **u** × **n**, **j** = **u**, **k** = **n**, with **u** from **n** as in 2.7 step 4; the origin
  the contact point; no velocity.

It is handed to the game to start (**believed**: started at the game's next frame and removed when it ends) [E6].

### 4.7 Explosive rounds

When the bullet is explosive (1.2) and the contact's material is not dynamic (1.3): effect = draw mod count of
`[bullet_manager]` `explode_particles`; that effect is made and started with the placement of 4.6 [E7]. This is all
the explosive flag does: it adds no damage or other hit (nothing else reads it) [E7]. Since creatures' materials are
dynamic, an explosive round shows this effect on level geometry and on objects whose bone material is not dynamic,
not on creatures.

The draws of the effects of one contact come in the order of 4.3 or 4.4, 4.5, 4.6, 4.7, each only when its list is
not empty.

### 4.8 Data

[D3] `objects\bullet` has a pair with each of the 57 materials. Examples (marks, sounds, particle effects):
`materials\concrete` 4, 4, 1 (`hit_fx\hit_concrete_01`); `materials\wood` 3, 4, 2; `creatures\human` 4, 3, 3 (marks
`wm\wm_blood_1` …); `creatures\human_head` 4, 3, 1 (`hit_fx\hit_flesh_headshot`); `materials\water` 0, 1, 1. All
three lists are empty in the pairs with `objects\fuel_can`, `creatures\phantom`, `materials\fake`,
`materials\fake_ladders`, `materials\death`, `materials\earth_death` and `objects\bullet`. `objects\knife` (the
knife's bullets) also has a pair with every material.

## 5. The hit

### 5.1 When

An object contact makes a hit when the bullet's hit flag is set (and, outside single play, the record is not a
repeat on the same object, 2.10) [H1]. For a shot in single play the flag (`WF` 6.2's further flag) is set when the
game runs a local server with a client, which single play always does (`env` 2); an explosion's fragments take the
same test [H4]. The knife's flag is WP-20's.

### 5.2 What it carries

The hit is the **hit event** of `env` 2 (event 5 in single play), sent to the object through the game's client and
applied when it arrives (`env` 2), with [H2, H3]:

| Value | |
|---|---|
| target | the object |
| power | *H* (2.2) |
| direction | *d* as the bullet reached the contact |
| hitter, weapon | the bullet's holder and weapon ids |
| bone | the bone of the element hit |
| position | the contact point in the hit bone's frame: taken into the object's frame by the inverse of the object's transform, then (an object with a skeletal model, which every object with a contact has, `BF` 5.3) into the bone's frame by the inverse of that bone's transform in the model |
| impulse | the contact's impulse (section 2) |
| type | the bullet's hit type (8, `fire_wound`, for shots, `WF` 6.2) |
| armour piercing | the bullet's (1.2; 0 for every shipped round); sent only with type 8 |
| aimed | the bullet's aimed flag (`BF` 6) |

What the target does with it: the player `player-hits` (type, power, bone, armour piercing) and `BF` 6 (the aimed
flag); other creatures CH-21; physics bodies PH-9 (impulse, direction, position) [H5].

So a hit's power falls in proportion to the bullet's speed: power × speed / start speed, whatever the material.

## 6. Names of the area

[N1, N2]

- `hit_power` (weapon) with `k_hit`, `hit_impulse` (weapon) with `k_impulse`, and the silencer's `bullet_hit_power_k`
  make the bullet's power and impulse (`WF` 6.2, 6.3).
- `hit_type` (weapon) is not read by the firearms: their bullets' type is 8 (`WF` 6.2). Data: `fire_wound` in 64
  weapon sections, `wound` in `wpn_knife`, `explosion` in `wpn_rpg7`.
- `silencer_hit_power` and `silencer_hit_impulse` (each in 40 weapon sections) are never read.
- `k_pierce`, `k_ap`, `wm_size` (ammunition, launcher ammunition; the weapon's for the knife), `explosive`,
  `collision_energy_min`, `collision_energy_max` and `[bullet_manager]` `explode_particles`: sections 1 – 4.

## 7. Examples

- **Piercing** [X1]: with *r* = 1, *P* = `k_pierce` × factor 0. A round with `k_pierce` 1 pierces nothing (every
  factor 0 below 1 gives *P* < 1). `ammo_5.45x39_ap` (1.75) pierces `materials\wood` (0.7) while speed / start
  speed ≥ 0.816; a round with 2.25 pierces `materials\tree_trunk` (0.6) down to 0.741 and `materials\gravel` (0.5)
  down to 0.889. No shipped round pierces a creature (2.5 × 0.25 < 1).
  **Disputed in review:** true only for the `creatures\*` materials with factor 0 0.25: with `creatures\phantom`
  (0.5), `ammo_12x76_dart`, `ammo_7.62x54_ap` and `ammo_9x39_ap` (2.25) pierce down to 0.889 and `ammo_gauss` (2.5)
  down to 0.8.
- **Ricochet** [X2]: *d* · **R** = 1 − 2 (*d* · *n*)², so a ricochet needs |*d* · *n*| below about 0.5 (the bullet
  within about 30° of the surface, less as *P* and the draw grow), where *e* = 0.5: a ricochet keeps (1 − factor 0)
  × 0.5 of the speed, half on concrete (factor 0 = 0).
- **Power** [X3]: `wpn_ak74` with `ammo_5.45x39_fmj` fired by the player at `gd_novice` (power 0.45, start speed
  900 m/s) reaching a stalker at 700 m/s hits with power 0.35.

## 8. Unestablished and believed

- How the renderers keep and draw marks on level triangles and on models (lifetime, count, distance limits,
  projection).
- When a particle effect handed to the game starts (believed: at the game's next frame).
- The game player record's flag of 4.2 (believed: never set in single play), and that the object the level is
  controlled through is the player.
- How many frames the hit event takes to arrive (`env` 2).
- The rounding of the x87 parts (logarithm, exponential, tangent, sine, cosine) and the precision on the secondary
  thread (`BF` 9).
- Which models give their bones a material with factor 0 equal to 1 (the case of 2.2 that leaves the bullet
  unchanged); the models' bone materials were not examined.
- Other game types (the repeat mark of 2.10, the hit statistics event).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrRender_R1.dll`,
  `bin\xrRender_R2.dll`, `bin\xrSound.dll`.
- Data examined: the `system.ltx` tree (`[bullet_manager]`; the 28 ammunition sections' `k_pierce`, `k_ap`,
  `k_hit`, `wm_size`, `explosive`; the weapon sections' `hit_type`, `hit_power`, `silencer_hit_power`,
  `silencer_hit_impulse`, `wm_size` of `wpn_knife`; `[actor]`), `gamemtl.xr` (the 57 materials' factor 0 and flags;
  the pairs of `objects\bullet` and `objects\knife`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information): the round's reading and copying, making a bullet, the
  contact handler, the contact record, the impact response with its random directions, the hand-over, the effects of
  a contact, the object hit and its event, the explosive rounds' effect, the knife's and the explosion's bullets, the
  hit flag; of `bin\XR_3DA.exe`: the skeleton form's element centre, the level's current object; of the two renderers:
  the static and skeletal mark requests; of `bin\xrSound.dll`: its table of virtual functions. Constants read from
  the binaries; the examples computed from the rules in single precision. No execution or debugging; the game was not
  run.
- The checks in `checks/bullet-impacts/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Which C runtime generator state the cone's sign draw (2.7) uses: that of the thread running the bullet update (`BF` 2.1, `OD` 4) is not stated.
- What the effects and the hit do when the contact's object no longer exists at the hand-over (section 3).
