# Explosion impulses

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the impulses an explosion
gives physics shells and characters: what of an explosion reaches the physics (`blast_impulse`, `blast_r`,
`up_throw_factor` through the blast's hits; `frags`, `frags_r`, `frag_hit_impulse`, `fragment_speed` through the
fragments' hits), which objects pass a hit's impulse to their shell or body, how an explosion's impulse is spread
over a shell, how it pushes a living character and how it reaches a dead one, and which rays decide what is hit. It
is PH-18 of `docs/behavior/physics-scope.md` (section 3).

Builds on (not repeated):

- `docs/behavior/explosion-damage.md` (cited as `ED`): the blast's hits (4.2: type, power, direction, position,
  impulse, bone), the exposure and its shelter rays (4.3 – 4.5), the fragments (3), the random direction of 3 item 1,
  draws and random offsets (conventions).
- `docs/behavior/explosion-triggers.md` (`ET`): the explosives and how hits set them off.
- `docs/behavior/environment-hits.md` (`env`) 2: the hit event, its fields and its arrival;
  `docs/behavior/player-hits.md` (`hits`) 2: hit types and their numbers.
- `docs/behavior/bullet-impacts.md` (`BI`) 2 and 5: a bullet's impulse at a contact and the hit it sends;
  `docs/behavior/bullet-flight.md` (`BF`): what a bullet meets.
- `docs/behavior/physics-shells.md` (`SH`): shells, elements, an element's frame and mass centre, geometries,
  activated shells; `docs/formats/bone-physics.md` (`bone`) 2.3: box, sphere and cylinder values.
- `docs/behavior/physics-resting.md` (`resting`) 7.1, 7.3: making a shell active; a hit with an impulse reaching a
  shell (this specification states its spread and its element impulses in full).
- `docs/behavior/physics-world.md` (`world`): the step length `h`, the step counter (3 item 2).
- `docs/behavior/physics-library.md` (`library`): bodies, forces, the accumulators zeroed after each step.
- `docs/behavior/character-bodies.md` (`CB`) 3.5, 4.1: a creature's pending push, its airborne and jump states;
  `docs/behavior/player-movement.md` (`movement`) 6.1: the player's pending vector; `docs/formats/level-cform.md`
  (`cform`) 5.1: a character body's own step.
- `docs/formats/sav.md` 7.4.2: the compressed direction code.
- `docs/behavior/original-determinism.md` (`OD`) 2.2: the shared random generator.
- `docs/behavior/script-api-game-object-basics.md` 5.5: the script property `invulnerable`.

Conventions:

- A **hit** is the hit event of `env` 2 as its target receives it: type `t`, power, direction **d**, bone `b`,
  position **q**, impulse `I`, hitter and weapon.
- The **physics part** of a hit is what a target does with `t`, **d**, `b`, **q** and `I`. The rest of a hit
  (health, condition, effects, setting off explosives) belongs to other specifications.
- A **character** here is the player, a stalker or a monster of the kinds in 2.2; its **body** is its character
  body (`CB`); its **ragdoll** is its death shell (PH-15).
- `h` is the step length (`world`; 0.01 s as loaded). Arithmetic is single precision unless said; "extended" is the
  x87 unit's precision.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\xrCore.dll` and the game data); the game was
  not run. Inferred statements are marked **believed**; what could not be established is marked **unestablished**;
  consequences worked out from established statements are marked **derived**. Bracketed ids are checks in
  `checks/physics-explosion-impulses/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. What an explosion hands to the physics

An explosion moves nothing by itself: it sends hits, and their targets move their shells and bodies.

**Blast hits** (`ED` 4.2), one per target: type `hit_type_blast`, impulse `I` = `blast_impulse` × *E* (the exposure,
`ED` 4.3, which `blast_r` and the shelter rays decide), direction toward the target raised by `up_throw_factor`,
position **q** = the target's centre in world coordinates, bone 0. A blast hit is sent only when its impulse or its
power is above 0.001 (`ED` 4.2) [X1e]. In the data `hit_type_blast` is `explosion` (`t` = 7) for every explosive but
`explosive_dinamit` (`chemical_burn`, 6) and `grenade_gd-05` (`strike`, 2, whose blast values are 0, so it sends no
blast hit) (`ED` 1; type numbers `hits` 2) [X1e, X1f].

**Fragment hits**: `frags` bullets (`ED` 3) with impulse `frag_hit_impulse`, speed `fragment_speed` and range
`frags_r`; each object contact sends a hit by `BI` 5 whose impulse is what `BI` 2 leaves of the bullet's impulse at
that contact, with the bone of the element hit and the contact point in that bone's frame. Their type is
`hit_type_frag`: `fire_wound` (8) or `burn` (0) in the data (`ED` 1) [X1f]. So `frags`, `frags_r` and `fragment_speed`
reach the physics only through how many bullets fly, how far, and how `BI` 2 reduces their impulse.

**How the hit arrives.** The direction travels as the `u16` direction code of `sav` 7.4.2 alone; the code depends
only on the ratios of the components, so the receiver's **d** has length 1 (within the code's 0.034 rad of the
sent direction's own), whatever the sent vector's length (`ED` 4.2's direction is generally not of length 1)
[R3b, M1f, X1c]. The position is used as sent, with no change of frame [R3c, R1].

## 2. Which objects pass the impulse on

### 2.1 Objects that are not characters

| Target | Physics part |
|---|---|
| physics objects (every physics type), skeleton objects (split parts), climbable objects, rockets, mounted weapons | the shell rule [R1b] |
| inventory items lying in the level (weapons, ammunition, outfits, devices, food, bottles, artefacts of the plain kind) | the shell rule, before their condition changes [R1c] |
| grenades | the shell rule, after `ET`'s test [R1d] |
| explosive objects | the shell rule; `ET` may set the hit's power to 0, never its impulse [R1e] |
| destroyable objects | the shell rule; PH-14 scales the power, not the impulse [R1f] |
| the stationary gun | the shell rule while no one uses it; nothing while it is used [R1g] |
| crows, the trader, phantoms (phantoms only while alive) | the shell rule (after their own hit handling) [R2g, R2i] |
| breakable objects | section 4.1 [B1] |
| hanging lamps | section 4.2 [B2] |
| zones, containers, level changers, restrictors and other objects without a physics part | nothing [R1h] |
| the car and the helicopter | their own (PH-21) [R1i] |

The **shell rule** [R3]: when `I` > 0 and the object has a shell, the shell's hit application (section 3) gets
**q**, **d**, `I`, `b` and `t`; otherwise nothing. An item in an inventory has no shell (`item-physics` 4.3), so a hit moves nothing [X1d].

Two artefact kinds (made for the class ids `AF_BAST`, `AF_NEEDL` and `AF_BGRAV`) take away a hit's impulse above
their `impulse_threshold` before the shell rule (their own use of it is PH-9's) [B3, B3b]. No section of the data
has those class ids (every artefact section is `ARTEFACT`, the plain kind, or `SCRPTART`), so this never happens
with the shipped data [B3c].

### 2.2 Characters

The player, stalkers and the monsters (bloodsucker, boar, dog, flesh, pseudo-dog, burer, cat, chimera, controller,
fracture, poltergeist, pseudo-giant, psy-dog, snork, tushkano, zombie) take the character rule (section 5) after
their own hit handling, with these exceptions [R2, R2b – R2j]:

- a stalker or monster whose invulnerability flag is set (the script property `invulnerable`) ignores the whole
  hit [R2b, R2c];
- a monster ignores a `strike` hit (2) while a further flag of it is set (**unestablished**: what sets it; no
  explosion sends such a hit) [R2c];
- the burer ignores every hit while a flag of its own is set (**believed**: its shield), showing an effect for
  `fire_wound` hits [R2d];
- the psy-dog's phantoms have no physics part [R2e].

The player and stalkers hand the character rule a **dead** flag, health ≤ 0; monsters hand it "not dead" [R2j].
A hit of type 9 is handled as type 3 by every character before its physics part [R2].

## 3. The shell's hit application

Given **q**, **d**, `I`, `b`, `t` [S1, S1b]:

1. If `b` is none (0xFFFF): nothing.
2. If the shell has no model: if the shell is activated, the first element's impulse (3.2) with **q**, **d**, `I`
   and bone 0, then the shell is made active (`resting` 7.1); otherwise nothing.
3. If `t` = 7 (`explosion`): the **spread** (3.1), if the shell is activated.
4. Otherwise, if the shell is activated: the element that drives bone `b` (as the model's bone record names it;
   nothing when none does) gets its impulse (3.2) with **q**, **d**, `I`, `b`, then the shell is made active.

So of a blast only `explosion` hits spread; `explosive_dinamit`'s `chemical_burn` blast pushes the element of bone
0 at **q**, the target's world centre taken as a point in bone 0's frame (**derived**), and fragments push the
element of the bone they struck at their contact point.

### 3.1 The spread

The shell is made active first [S2]. With `n` its element count, each element's **share** is `I` / √(√`n`): the
inner root rounded to single precision, the outer root and the division in extended precision, the result rounded
to single [S2]. Then, for each element in order and each of its `g` geometries in order (an element with no
geometries gets nothing) [S2b – S2j]:

1. The geometry's impulse is the element's share / `g`.
2. A **point**: three random offsets (`ED` conventions; draws for x, y, z in that order) for the half size `r`, the
   element's **radius**: that of its last geometry: a box's first half size (raised to at least 0.005, `bone` 2.3),
   a sphere's or a cylinder's radius; 0 for an element without geometries [S2c – S2e].
3. A random direction **u** by `ED` 3 item 1's two draws, before that item's normalisation [S2f].
4. The **direction**: if the length of **q** (the squares summed x, y, z; the root rounded to single precision) is
   at least 0.001, **d** + 0.5 **u** (each component **u** × 0.5 + **d**); otherwise **u** [S2g]. If its squared
   length ((y² + z²) + x²) exceeds 1.1754944 × 10⁻³⁸, each component is multiplied by √(1 / squared length) (the
   quotient single, the root and the products extended, each component rounded to single) [S2h].
5. The element's impulse (3.2) with that point, that direction, the geometry's impulse and the geometry's bone (the
   bone recorded with the geometry when the shell was built, `SH`; none until then) [S2i, S2j].

All draws come from the shared generator (`OD` 2.2), five per geometry [S2c, S2f]. The impulse handed out in all
is `n`^¾ × `I` when every element has geometries (**derived**), spread over random directions near **d** (as **q**
of a blast hit is the target's world centre, the first case of item 4 holds except for a target at the world's
origin; **derived**).

### 3.2 An element's impulse

An element's impulse with a point **p**, a direction **v**, a value `J` and a bone `k` does nothing unless the
element is activated and not fixed (`SH`) [E1]. Otherwise:

1. The **point** in the element's frame: if `k` is the element's own bone, **p** minus the element's mass centre;
   if `k` is another bone, **p** taken from bone `k`'s frame to the element's bone's frame by the model's current
   transforms of the two bones, minus the mass centre; if `k` is none, the mass centre itself (point 0) [E1].
2. The element's body is switched on and given the force **v** × (`J` / `h`) at that point relative to the body
   (the library's force at a body-relative position) [E1b]. The library zeroes forces after each step
   (`library` 4) [X1b], so this force acts for one step: the body gains the impulse **v** × `J` there (**derived**).
3. When the element's shell keeps a list for splitting, **v** × `J` / `h` is also recorded there (its use is
   PH-13's) [E1c].

This does not by itself make the shell active; the callers of section 3 do (`resting` 7.3).

## 4. Breakable objects and hanging lamps

### 4.1 Breakable objects

A breakable object with a shell takes this physics part instead of the shell rule [B1]:

- `t` = 7: for each element in order, with `n` the element count: the element's impulse (3.2) with the point 0 of
  bone 0, the value `I` / `n`, and the direction **a** = the world direction of the axis of the element's first
  geometry across its largest face (for a box: the axis whose two other edges give the largest product; on a tie the
  box's x axis; then **a** is negated unless **a** · **d** > 0) [B1b, B1c]. **Disputed in review:** "on a tie the
  box's x axis" holds only for ties that include the x axis' face; when the faces across the y and z axes tie as the
  largest (y and z half sizes equal and smaller than the x half size), the y axis is taken. Every breakable's model has box shapes
  (`physics-scope` 1.3) [X1]; for a sphere or cylinder the direction would be left from the previous element
  (**unestablished** what the first would get). No shell is made active and no random draw is taken [B4].
- otherwise, when `I` > 10⁻⁵ and `b` is not none: the element that drives bone `b` gets its impulse (as section 3
  item 4) [B1].

### 4.2 Hanging lamps

A hanging lamp with a shell passes every hit to the shell's hit application, whatever its impulse (so a hit with
`I` = 0 still makes the shell active) [B2].

## 5. Characters

### 5.1 The character rule

Given the hit and the dead flag (2.2) [C1 – C1h]:

1. Nothing if the character uses its **corpse visual**: a dead stalker or monster brought into the level more than
   `corpse_remove_game_time_interval` game hours (36, `[monsters_common]`) after its death gets its `corpse_visual`
   model and this mark (other conditions of its record **unestablished**); the player never [C1b, D1b].
2. Nothing during the **guard** of 5.3, until 2,000 ms of the global clock after the character's death time (the
   moment its death was recorded); then the guard ends [C1, C1c].
3. The character is **lifeless** when the dead flag is set, or when its health is ≤ 0 and its ragdoll has not been
   made (**believed**: the state the character's physics holds from its making until the ragdoll) [C1d, C2c].
4. When its health is ≤ 0 or it is lifeless, `t` is not 7 and |`ph_skel_shot_up_factor`| ≥ 10⁻⁷: the factor is
   added to **d**.y and **d** is multiplied by √(1 / squared length) (the squares x, y, z; the quotient single;
   the root rounded to single for x and z, kept extended for y, each product rounded to single) [C1f]. This **d** is the hit's own and stays changed for the rest of the
   hit's handling (**derived**).
5. When it has no ragdoll and is lifeless: its ragdoll is made (5.3) [C1g].
6. When it has a ragdoll that is activated: the shell's hit application (section 3) with **q**, **d**, `I`, `b`,
   `t`; nothing more [C1g]. (The test is of the character's shell; **believed**: a character's only shell is its
   ragdoll.)
7. Otherwise, when it is not lifeless, its health is > 0 and `t` is 7 (`explosion`) or 3 (`wound`): the push of 5.2
   [C1h].

A further step for health > 0, lifeless, `t` = 7 and power > 70 makes a split part ("ph_skeleton_object");
**believed** never taken, as the two health tests contradict [C1e].

So of an explosion only `explosion` blast hits push a living character; `chemical_burn` blasts and fragments
(`fire_wound`, `burn`) do not (**derived**). Dead characters are moved by every hit with an impulse.

### 5.2 The push on a living character

With **d** and `I` [C3 – C3f]:

1. Nothing if |`I`| < 10⁻⁷.
2. The character's movement's **pending push** gains **d** × (`I` / `h`) and is marked pending; its use is `CB` 3.5
   (creatures) and `movement` 6.1 (the player, PH-11) [C3].
3. The body's **impulse** with **d** and `I` [C3b, C3c]: only when the body exists and no body impulse is pending.
   The body keeps **d** as its impulse direction, or (0, −1, 0) when it is airborne or a jump is requested or in
   progress (`CB` 4.1) [B4b]; it is switched on; it becomes airborne; a body impulse is pending until the world's step
   counter exceeds its value now + 30; and the body's force is **set** (not added) to that direction × (`I` / `h`).
   **Disputed in review:** the value is not `I` / `h`: the reciprocal 1 / `h` is taken first, in single precision,
   and the force's components are (1 / `h` × `I`) × x, (y × 1 / `h`) × `I` and (z × 1 / `h`) × `I`, each product
   rounded to single precision (equal to direction × `I` / `h` up to rounding).
4. In the body's own per-step routine (`cform` 5.1), while the body is switched on, once the step counter exceeds
   the stored value: the pending body impulse ends, its direction is cleared and the body's velocity is set to
   (0, 0, 0) (the routine reads the velocity and limits it first, but uses the zero vector) [C3d, C3e, C3f].

So a blast gives a living character's body one step of force **d** × `I` / `h` (**derived**: an impulse **d** × `I`,
replacing any force set for that step), and 30 steps (0.3 s at `h` = 0.01) later, if the body is switched on, stops
it; a second blast within those steps adds only to the pending push [M1e].

### 5.3 A lifeless character without a ragdoll

Its ragdoll is made (PH-15). On that occasion `I` is multiplied by `ph_skel_fatal_impulse_factor`, by 1 when `t` is
7, and not at all when the death was found to be in the **wounded state** [C2]. Then the shell's hit application
gets the hit (5.1 item 6, the ragdoll being activated) [C1g]. When no death-motion hand-over of PH-15 applies, the
guard of 5.1 item 2 starts [C2].

The wounded state is found (PH-15) for a character with `ph_character_have_wounded_state` when a ray of the level
straight down, (0, −1, 0), of length `ph_pelvis_factor_low_pose_detect`, from a point of its model (**believed**: the
pelvis) meets any triangle [C2b].

The data: `ph_skel_shot_up_factor` 0.25 in all 169 sections that have the ragdoll keys; `ph_skel_fatal_impulse_factor`
6 in 143, 12 in 19, 8 in 7; the wounded state on in 94, off in 75; `ph_pelvis_factor_low_pose_detect` 0.3 everywhere.
`[actor]`: 6, no wounded state; `[stalker]`: 6, wounded state [D1, D1b].

## 6. The rays that decide what is hit

- The blast's shelter rays (`ED` 4.5) decide the exposure *E*, so each target's `I`; the blast hits only the targets
  of `ED` 4.1.
- The fragments' flight (`BF`) decides which objects, bones and points the fragments hit.
- The wounded-state ray (5.3) decides whether a dead character's ragdoll gets the fatal impulse factor.

The physics part adds no ray: the spread chooses its points and directions at random (3.1), and the element pushed
by a non-explosion hit is the one of the hit's bone.

## 7. Examples

**An F1 at 5 m** (`ED` 5: `I` ≈ 196.49) [M1, M1b, M1c]:

- On a shell of one element: one geometry's impulse 196.49, as a force of 19,649 for one step of 0.01; on 20 kg a
  speed change of 9.82 m/s (**derived**).
- On a shell of 4 elements: 138.94 each (555.8 in all); on a ragdoll of 15 elements: 99.84 each (1,497.6 in all).
- With **d** = (0.6, 0, 0.8) and **u** = (0, 0, 1): direction (0.4191, 0, 0.908).
- On a living stalker: pending push 196.49 / 0.01 × **d**; body force the same, for one step; the body stopped 30 steps
  later.
- On a dead stalker hit by a fragment with **d** = (0.6, 0, 0.8): **d** becomes (0.5821, 0.2425, 0.7761) [M1d].

## 8. Unestablished and believed

- What sets the monster flag that ignores `strike` hits, and the burer's flag (believed: its shield) (2.2).
- The further record conditions of the corpse visual (5.1).
- The character physics' state that marks "ragdoll not made" (believed) (5.1).
- The branch for a living, lifeless character hit by an explosion above power 70 (believed never taken) (5.1).
- The point of the model the wounded-state ray starts from (believed: the pelvis) (5.3).
- The direction a breakable's spread would use for a sphere or cylinder geometry (4.1; not reached with the data).
- How the pending push and the body's force move the character over the following steps (`CB` 3.5, PH-11).
- When the hit events arrive (`env` 2).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\xrCore.dll`.
- Data examined: the `system.ltx` tree (the explosive sections, the ragdoll keys of character sections,
  `[monsters_common]`, artefact classes).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra,
  disassembly with objdump; tables of virtual functions from run-time type information): the hit entries of the
  object kinds, the shell holder's and the characters' physics parts, the shell's hit application and its spread,
  an element's impulse, the geometries' sizes, the breakable's and the lamp's hits, the artefacts' thresholds, the
  ragdoll's making on a hit, the character body's impulse and its end, the hit record's writing and reading; of
  `bin\xrCore.dll` (decompilation): the direction code. Constants read from the binaries. No execution or
  debugging; the game was not run.
- The checks in `checks/physics-explosion-impulses/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- 3.2: when `k` is a bone other than the element's own and the shell has no model, the point is the mass centre
  (point 0), as for `k` none.
- 4.1: a breakable's own hit handling, including its breaking (PH-14), comes before this physics part in the same
  hit, so a hit that breaks a breakable and so gives it a shell also pushes that new shell by 4.1; the specification
  does not state this order.
