# Explosion damage

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what an explosion does once
it has started: the blast (`blast`, `blast_r`, `blast_impulse`, `hit_type_blast`, `up_throw_factor`), which objects
it hits, by how much and what shelters them; the fragments (`frags`, `frags_r`, `frag_hit`, `frag_hit_impulse`,
`fragment_speed`, `hit_type_frag`); and how long the explosion lasts (`explode_duration`). It is WP-16 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-16. What makes an explosive
explode is WP-15's (`explosion-triggers`); the particles, light, marks, camera effect and the hiding of the exploded
object are WP-17's (`explosion-effects`); how a hit's impulse moves bodies is PH-18's (`physics-scope`); a
fragment's flight is `bullet-flight`'s and what it does at a contact WP-7's (`bullet-impacts`).

Builds on (not repeated):

- `docs/behavior/explosion-triggers.md` (cited as `ET`): the explosives (1), the explode event and its arrival (2.2),
  the initiator, local objects, chains (5).
- `docs/behavior/environment-hits.md` (`env`) 2: the hit event, its fields and its round trip.
- `docs/behavior/player-hits.md` (`PH`) 2: hit types and their numbers.
- `docs/behavior/bullet-flight.md` (`BF`) and `docs/behavior/weapon-firing.md` (`WF`) 6.2: bullets, what a maker
  hands a bullet, the round's values.
- `docs/behavior/particle-collision.md` (`PC`) 3.2, 3.3: the front-side triangle test, objects' skeleton forms and
  their bone elements.
- `docs/behavior/creature-vision.md` (`CV`) 4.6, 4.7: a ray query that collects every hit, sorted, and multiplies a
  transparency per hit (the same query, with another material factor).
- `docs/behavior/glows.md` (`GL`) 5.1: collidable objects; `docs/behavior/object-visibility.md` (`VS`) 2.2, 2.3:
  the spatial index, its entries' spheres and its tree.
- `docs/behavior/physics-shells.md` (`SH`): a shell, active shells, its elements and their geometries;
  `docs/formats/bone-physics.md` (`bone`) 2.3: the shape volumes.
- `docs/behavior/original-determinism.md` (`OD`) 2.2: the shared random generator.
- `docs/behavior/rockets.md` 3: a rocket coming online.
- `docs/behavior/artefact-idle-effects.md` (`AI`) 6.1: an object's client update; `docs/behavior/player-movement.md`
  (`movement`) 3.2: the display frame time `dt_f`.
- `docs/formats/level-cform.md` (`LC`) 3: game materials, their chunk 0x1003 and the triangles' material index;
  `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **explosive** is the exploding object, one of `ET` 1's grenades, explosive objects and rockets. Its
  **explosion** starts when the explode event arrives (`ET` 2.2). The **centre** *p* is the position `ET` 2.2 stores
  (0.1 above the trigger's position), as later changed by 2.3.
- The **initiator** handed to hits and fragments is the initiator the explosive has recorded (`ET` 2), or the
  explosive's own id when none is recorded [B1e].
- A **draw** *R* is one value 0 … 32,767 of the shared generator (`OD` 2.2) [F2b]. *K* is the single-precision
  value 1/32,767 (the `f32` 0x38000100) [X1c]. A **random offset** for a half size *g* is −*g* + *R* · 2*g* · *K*
  (the product taken left to right, then the sum), which lies in [−*g*, *g*] [X1c, P1].
- An object's **transform** *X* maps its local frame to the world: *X*(*q*) = *q*.x · **i** + *q*.y · **j** + *q*.z ·
  **k** + **c**, with **i**, **j**, **k** its axis vectors and **c** its position. An object's **model box** and
  **model sphere** are the bounding box and sphere its model reports, in its local frame [B1b] (believed: the model
  file's header values, `ogf.md` 2; whether an animated model updates them is **unestablished**). Its **centre**
  is *X* (model sphere centre) [B1b].
- Arithmetic is single precision unless said; parts of 4.3 run in the x87 unit (their exact rounding is
  **unestablished**).
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/explosion-damage/checks.py` of the dirty workspace
  (`python3 -I checks.py`; L1d and L1e in `fix1955.py`).

## 1. The data

Every explosive reads, when it is loaded, all of these keys without a default (a missing key is an error); `frags`
is read as an integer, the two hit types by name (numbered as `PH` 2) [L1, L1b]. The single-player values [D1, D1b]:

| Section | `blast` | `blast_r` | `blast_impulse` | `frags` | `frags_r` | `frag_hit` | `frag_hit_impulse` | `fragment_speed` | `hit_type_blast` | `hit_type_frag` | `up_throw_factor` | `explode_duration` | `wm_size` |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `grenade_f1` | 2 | 8 | 350 | 12 | 20 | 1.5 | 240 | 50 | `explosion` | `fire_wound` | 1.2 | 3 | 0.1 |
| `grenade_rgd5` | 1.5 | 8 | 250 | 12 | 15 | 1.5 | 240 | 200 | `explosion` | `fire_wound` | 1.2 | 5 | 0.1 |
| `grenade_gd-05` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 50 | `strike` | `fire_wound` | 0 | 12 | 0.1 |
| `explosive_barrel`, `explosive_barrel_low`, `explosive_fuelcan`, `explosive_mobiltank`, `explosive_tank` | 1.5 | 8 | 250 | 5 | 15 | 0.75 | 150 | 100 | `explosion` | `burn` | 1 | 5 | 0.1 |
| `explosive_dinamit` | 2 | 5 | 250 | 5 | 8 | 0.55 | 150 | 100 | `chemical_burn` | `burn` | 1 | 5 | 0.1 |
| `wpn_rpg7_missile` | 5 | 10 | 350 | 8 | 25 | 1.5 | 275 | 100 | `explosion` | `fire_wound` | 0.25 | 5 | 0.1 |
| `helicopter_missile` | 5 | 10 | 350 | 0 | 15 | 100 | 400 | 100 | `explosion` | `fire_wound` | 1.5 | 2 | 0.3 |
| `wpn_fake_missile` | 2 | 5 | 250 | 3 | 20 | 1.5 | 200 | 100 | `explosion` | `fire_wound` | 0.7 | 5 | 0.05 |
| `wpn_fake_missile1` | 2 | 6 | 350 | 4 | 20 | 1.5 | 200 | 100 | `explosion` | `fire_wound` | 0.7 | 5 | 0.05 |
| `wpn_fake_missile2` | 2 | 6 | 250 | 3 | 25 | 1.5 | 200 | 100 | `explosion` | `fire_wound` | 0.7 | 5 | 0.1 |

`explode_duration` is in seconds; `wm_size` is used here only as the fragments' mark size (3). The explosion also
has a **size**, 0.001 on each axis when the explosive is made [L1c]. When a rocket (`rockets` 3) or a hand grenade
(`G_F1`, `G_RGD5`) comes online, its size is set to 3 × the largest of the three extents of the object's model box,
the same on all three axes [L1d]. Nothing else changes it but 2.3 [L1e]; so for an explosive object it stays 0.001.

The car and the helicopter have the same explosion with their own source point (4.4), no centre placement (2.3) and
their own end; they are outside this specification (`physics-scope` PH-21) [C1, C1b].

## 2. The course of an explosion

### 2.1 The start

When the explode event arrives (`ET` 2.2, step 3) [E1]:

1. the explosion is marked **exploding**, and the explosive is made **processed**, so that its client update (`AI`
   6.1) runs every frame;
2. WP-17's sound, marks, light and particles start [E1e];
3. the `frags` fragments are made (3);
4. only if the explosive is local (`ET` conventions): the **targets** are gathered (4.1); then, for grenades and
   rockets, the centre is placed (2.3); then, if the player is within 30 m of the centre, WP-17's camera effect
   starts with the factor (30 − *d*)/30, *d* the distance [E1d];
5. then (`ET` 2.2, step 4) the **remaining time** is set to `explode_duration` [E1].

So the fragments start from the centre before it is placed, and an explosion of an object that is not local makes
fragments but hits no target with its blast (believed: every explosive is local in single play).

### 2.2 Each update

While exploding, the explosive's client update runs the explosion's update: an explosive object before its item
work, a grenade after its thrown object's work, a rocket while it is in its state 3 (WP-13; believed: once it has
exploded) [E2]. The update [U1, U1b, U1c]:

1. If the explosion is **finished**: the explosive is no longer processed, it is no longer exploding, WP-17's
   moving particles are stopped and, if the explosive is local, it asks for its own destruction [U1d]. Nothing
   else.
2. Else, if the remaining time is below 0 and no target is left: the explosion becomes finished and WP-17's light
   is switched off [U1f]; nothing else in this update.
3. Else the remaining time decreases by the display frame time `dt_f` (`movement` 3.2); WP-17's hiding and moving particles
   are updated [U1f]; then the targets are **processed** (WP-17's light is updated after them): first every target marked for destruction is removed
   from the list; then, up to three times while the list is not empty, the last target of the list is taken off and
   hit (4.2).

So the explosion lasts at least `explode_duration` seconds of frame time and until every target has been hit; it
ends one update after that. With *N* targets the blast takes ceil(*N*/3) updates [M1f]; the blast hits each
target once, whatever `explode_duration` is.

When any object leaves the game (believed: the notice the explosive gets when another object goes away) it is
taken out of the target list; in single play (game type 1), if it is the
recorded initiator, the recorded initiator becomes none [U1e].

### 2.3 The centre's placement (grenades and rockets)

A box of the explosion's size (1: for a grenade or a rocket, as set when it came online) is placed at the centre as a body of the physics and moved free
of what it overlaps by the physics' placement of an activation shape, while the explosive's own physics shell, if
active, is taken out of collision; afterwards the centre becomes the box's final position and the size its final
lengths [P2]. How the physics moves the box is **unestablished** here (believed: a free centre stays, the lengths
stay as they were). An explosive object's placement does nothing: its centre stays as stored [C1c].

## 3. The fragments

At the start (2.1, step 3) the explosive makes `frags` bullets (`BF` 1.1: an explosion is one of the bullet makers),
one after another [F1]. For each:

1. a **direction**: *z* = cos(*R*₁ · π/32,767), *b* = *R*₂ · 2π/32,767, *x* = cos *b* · √(1 − *z*²), *y* = sin *b* ·
   √(1 − *z*²) (π/32,767 and 2π/32,767 are the `f32` 0x38C9116D and 0x3949116D; *R*₁ then *R*₂ are two draws); the
   vector is then normalised (multiplied by 1/√(*x*² + *y*² + *z*²)) [F2]. **Disputed in review:** the factor is
   computed as √(1/(*x*² + *y*² + *z*²)) (the sum of squares in the order *x*, *y*, *z*), not as 1/√(…); the
   rounding differs. The polar angle is uniform, so the
   directions crowd towards the poles (*z* = ±1);
2. the bullet is handed, in the places `WF` 6.2 hands a shot's values [F1, F1b]:

| Parameter | Value |
|---|---|
| origin | the centre *p* (before 2.3) |
| direction | the direction of item 1 |
| speed | `fragment_speed` |
| power | `k_hit` × `frag_hit` = `frag_hit` |
| impulse | `k_impulse` × `frag_hit_impulse` = `frag_hit_impulse` |
| greatest distance | `k_dist` × `frags_r` = `frags_r` |
| hit type | `hit_type_frag` (not fixed at 8 as for a firearm) |
| holder, weapon | the initiator; the explosive |
| the round | `k_dist`, `k_disp`, `k_hit`, `k_impulse`, `k_pierce` 1; `k_ap` 0; air resistance 0; `buck_shot` 1; `impair` 1; tracer colour 0 (**Disputed in review:** the maker does not set the tracer colour; its value is unestablished, unused while the tracer is off); tracer off; `wm_size` the explosive's; the material `objects\bullet` (found by name, as for ammunition) |
| aimed | no |
| the further flag of `WF` 6.2 | set when the game runs a local server with at least one client (the test of `env` 2; believed always in single play) |

[F1c, F1d, F1e, F1f]. From then on a fragment is a bullet like any other: it flies by `bullet-flight` and what it
hits and with what effect at a contact is WP-7's. So the fragments' power does not depend on the distance from the
explosion except as the bullet rules make it; they are not sheltered by the blast's rules of 4.

## 4. The blast

### 4.1 The targets

At the start (2.1, step 4) the list of targets is emptied and the level's spatial index (`VS` 2.3) is queried with
the box *p* ± `blast_r` on each axis and the kind mask 4 (collidable, `GL` 5.1) [E1b, Q1]: an entry is returned when
its kind word has the bit and the box of its sphere (centre ± radius, `VS` 2.2) overlaps the query box, bounds
included (believed: the index's tree only skips nodes no such entry can be in). Every returned entry that is a game
object other than the explosive is appended to the list, in the order the query returns them (**unestablished**:
the order of the tree's walk) [E1c]. So there is no distance limit beyond the box: objects up to about √3 ·
`blast_r` plus their radius away can be targets, and 4.3 makes their share small.

### 4.2 The hit of one target

A target *O* without a model is skipped. Otherwise, with *c* its centre [B1, B1b]:

1. *E* = the **exposure** of *O* to the centre *p* (4.3), with *r* = `blast_r`;
2. impulse *I* = `blast_impulse` × *E*, power *P* = `blast` × *E*;
3. if *I* > 0.001 or *P* > 0.001 (the latter compared in double precision): a hit event (`env` 2) is sent to *O*
   with [B1c, B1d]:

| Field | Value |
|---|---|
| type | `hit_type_blast` |
| power | *P* |
| bone | 0 |
| direction | (*c* − *p* + (0, *u*, 0)) / √((2 (*c*.y − *p*.y) + *u*) · *u* + 1), *u* = `up_throw_factor` (sent compressed, `env` 2) |
| position | *c* |
| impulse | *I* |
| armour piercing | 0 |
| hitter | the initiator |
| weapon | the explosive |

The direction's divisor is the length of (*c* − *p*)/|*c* − *p*| + (0, *u*, 0) only when |*c* − *p*| = 1: the vector is
not a unit vector otherwise (example in 5) [M1e]. What the hit does: `PH` for the player, `ET` 4.2 and 5 for
explosive objects, CH-21 for characters, PH-18 for the impulse on bodies.

### 4.3 The exposure

Given the centre *p*, the target *O* (transform *X*, model box with corners **b**₀ ≤ **b**₁) and *r* [X1, X1b,
X1c, X1d, X2]:

1. If *X*⁻¹(*p*) lies in the box (**b**₀ ≤ *X*⁻¹(*p*) ≤ **b**₁ on every axis): *E* = 1.
2. **h** = (**b**₁ − **b**₀) · 0.5, **m** = **b**₀ + **h**; *V* = *h*z · *h*y · *h*x; *A* = *V* / min(*h*x, *h*y, *h*z).
   If *O* has a physics shell that is active (`SH`) and the shell's **volume** is below *V*, *V* = the shell's
   volume: the sum over its elements of their geometries' volumes (box 8 · *a* · *b* · *c* of its half sizes, sphere
   4/3 · π · *r*³, cylinder π · *r*² · length; `bone` 2.3) [Q1b]. *A* keeps its value.
3. *sum* = 0. Five **samples**, each:
   1. **w** = *X*(**m** + (random offsets for *h*x, *h*y, *h*z)), three draws in the order x, y, z: a point of the
      box;
   2. the **source point** **s** (4.4; three more draws);
   3. if *X*⁻¹(**s**) lies in the box: *sum* = *sum* + 1, next sample;
   4. *L* = |**w** − **s**|; if |*L*| < 10⁻⁷ (the `f32` 0x33D6BF95): **the exposure is 1**, at once, whatever the
      other samples;
   5. **d** = (**w** − **s**)/*L* (**Disputed in review:** each component is multiplied by 1/*L*, computed once,
      not divided by *L*; the rounding differs); *S* = √((|**k** · **d**|/*h*z + |**j** · **d**|/*h*y + |**i** · **d**|/*h*x) · *V* /
      *A*) (believed, for an unscaled transform and no shell: the square root of the box's area seen along **d**
      over its largest face's area);
   6. *F* = *r*² / (2*L*² + *r*²); if *L* > 0.001, *F* = *F* × the **transparency** *T* of the segment from **s**
      along **d** of length *L* (4.5);
   7. *sum* = *F* · *S* + *sum*.
4. *E* = *sum* × 0.2.

*E* is random: the points **w** and **s** vary from sample to sample and from target to target. A target the
explosion is inside gets 1; a sample whose source point is inside the target counts 1.

### 4.4 The source point

- **Grenades and rockets** [P1]: **s** = *p* + (random offsets for the halves of the explosion's size), draws in
  the order x, y, z; so **s** is within half the size (1, 2.3) of *p* on each axis: for a grenade or a rocket
  1.5 × the largest extent of its model box (**derived**, with 2.3's believed lengths).
- **Explosive objects** [P1b]: with the explosive's own transform *X*ₑ, model box half sizes **g** and box centre
  **m**ₑ: **s** = *X*ₑ(random offsets for **g**) + **m**ₑ (the box centre added in world axes, not rotated), draws in
  the order x, y, z: a point of the explosive's own box, shifted by its centre offset.

### 4.5 Shelter: the transparency of a segment

The level is queried along the segment as `CV` 4.6 item 3 does, with these differences [X2, X4, X4b, X4c, X3]:

- the static mesh: every triangle of `level.cform` hit from its front side (`PC` 3.2, the culling test), at a
  distance 0 < *t* ≤ *L*, every hit, not only the nearest;
- objects: the collidable objects (`GL` 5.1) with a skeleton collision form, the target *O* left out (the explosive
  itself is not left out); each bone element whose shape the segment enters (`PC` 3.3) is one hit;
- the hits are sorted by distance, nearest first, and handled in that order: *T* starts at 1 and each hit multiplies
  it by its material's **factor 0** (the first float of the material's chunk 0x1003, `LC` 3.1) [X3b]; handling stops
  at the first hit after which *T* ≤ 0.01;
- a triangle's material is the index in its loaded attribute word (bits 0–13, `LC` 3.3); an object's is the game
  material of the hit bone of its skeleton model; for an object without a skeleton model the program reads the
  material entry 65535, past the list (**unestablished**; believed never reached, since only skeleton forms are
  tested).

Factor 0 of the shipped materials [D2]:

| Factor 0 | Materials |
|---|---|
| 0 (blocks) | `default`, `materials\concrete`, `asphalt`, `metal`, `earth`, `dirt`, `sand`, `bricks`, `stucco`, `flooring_tile`, `earth_death`; `objects\large_weapon`, `small_weapon`, `knife`, `bullet`, `dead_body`, `monster_body`, `large_metal_trash`, `concrete_box`, `default_object` |
| 0.2 | `materials\grass` |
| 0.25 | `creatures\human`, `actor`, `human_head`, `large`, `medium`, `small`, `hoof`; `objects\clothes` |
| 0.3 | `objects\metal_box` |
| 0.5 | `materials\gravel`, `creatures\phantom` |
| 0.6 | `materials\tree_trunk`, `objects\barrel` |
| 0.7 | `materials\wood` |
| 0.8 | `materials\metal_pipe`, `objects\small_metal_trash` |
| 0.9 | `materials\metal_plate`, `wooden_board`; `objects\car_cabine`, `small_box`, `bottle`, `car_wheel`, `large_furniture`, `fuel_can` |
| 0.95 – 0.98 | `objects\tin_can` 0.95, `materials\shifer` 0.975, `materials\tin`, `materials\cloth`, `objects\glass` 0.98 |
| 1 (no shelter) | `materials\glass`, `water`, `bush`, `setka_rabica`, `fake`, `fake_ladders`, `death` |

So walls, earth and metal shelter completely, a body (0.25) shelters three quarters, glass, water, bushes and the
invisible `fake` walls not at all; shelter multiplies along the segment.

## 5. Examples

**Distance.** *F* for `blast_r` 8 at *L* = 1, 2, 4, 5, 8, 11.3 m: 0.9697, 0.8889, 0.6667, 0.5614, 0.3333, 0.2004
[M1]. *F* = ½ at *L* = *r*/√2.

**Shape.** For a model box of half sizes (0.3, 0.9, 0.3) with no shell, axis-aligned: *S* = 1 seen from the side
(**d** = (1, 0, 0)), 0.5774 from above, 0.9309 along (0.6, 0.8, 0) [M1b].

**An F1 at 5 m** [M1c, M1d]. If all five samples of that target are seen from the side at about 5 m with nothing in
between: *E* ≈ 0.2 · 5 · 0.5614 = 0.5614, power ≈ 1.12 (`blast` 2), impulse ≈ 196 (`blast_impulse` 350); a barrel
(`blast` 1.5) gives power ≈ 0.84. Behind a wooden surface (0.7) the F1's power is ≈ 0.79; behind another body
(0.25) ≈ 0.28; two wooden surfaces let 0.49 through. At the player's `gd_novice` the explosion immunity (0.1, `PH` 3)
then scales the power.

**Direction** [M1e]. *c* − *p* = (3, 0.5, 4), `up_throw_factor` 1.2: (3, 1.7, 4) / √((2 · 0.5 + 1.2) · 1.2 + 1) =
(1.5724, 0.891, 2.0966).

**A smoke grenade.** `grenade_gd-05` has `blast` and `blast_impulse` 0 (so no blast hit is sent) and `frags` 0.

## 6. Relation to other specifications

- `ET` 5 (chains): the blast reaches explosive objects with `hit_type_blast` (4.2), the fragments with
  `hit_type_frag` through WP-7; grenades and rockets are not set off by either (`ET` 3.2).
- PH-18 (`explosion-impulses`): its rays and its impulses on shells and characters act on the hits of 4.2 (impulse,
  direction, position) and the fragments' hits; `blast_impulse`, `frag_hit_impulse` and `up_throw_factor` reach
  PH-18 only through those hits as far as this specification sees.
- `weapons-scope` WP-16 names `explode_duration` with the damage "over" it: the blast is not spread over the
  duration; the duration only bounds when the explosion ends (2.2).
- `LC` 3.1 leaves factor 0 of chunk 0x1003 unestablished: it is the explosion's transparency factor (4.5).

## 7. Unestablished and believed

- Whether an animated model's box and sphere follow its pose (conventions).
- How the physics moves the activation box of 2.3 (believed: a free centre stays).
- The order in which the spatial query returns targets, which decides which targets are hit in which update (4.1).
- That every explosive is local in single play, so that the blast always hits (believed, as `ET`).
- What a rocket's state 3 is (WP-13; believed: exploded) (2.2).
- The material read for an object hit without a skeleton model (4.5; believed never reached).
- The exact rounding of the x87 parts of 4.3.
- When the hit events arrive (`env` 2).


## Gaps found in review

- The fragments' round flags besides the tracer are not stated: the explosive-round flag (`explosive`, WP-7) and the unlimited flag (`can_be_unlimited`) are clear; the remaining flag is set, as in every round read from ammunition.
- *E* is not bounded by 1: *S* exceeds 1 when a box is seen along a diagonal (√(√3) ≈ 1.316 for a cube seen along its diagonal), so five such samples give *E* above 1 and power above `blast`; the specification does not say so.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll`.
- Data examined: the `system.ltx` tree (the explosive sections), `gamemtl.xr` (the materials' chunk 0x1003).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra,
  disassembly with objdump; tables of virtual functions from run-time type information): the explosion's loader,
  start, update, target processing, exposure, source points, centre placement, every write of the explosion's
  size (the rockets' and hand grenades' coming online), the transparency handler, the
  fragments' bullets and rounds, the hit record; of `bin\XR_3DA.exe` (decompilation): the spatial query, the ray
  query, the skeleton form's ray test, an object's centre and box; of `bin\xrCDB.dll` (decompilation): the ray
  query's options and its culling triangle test. Constants read from the binaries. No execution or debugging; the
  game was not run.
- The checks in `checks/explosion-damage/` reproduce every fact (`checks.py`; L1d and L1e in `fix1955.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
