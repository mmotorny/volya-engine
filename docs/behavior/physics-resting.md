# Resting and waking of shells

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of when a shell rests and
what wakes it: the rest test with its thresholds and count and a model's `[disable]` rest parameters (section
5), what resting stops (section 6), what wakes a shell: contacts, forces and hits, joints, scripts and saved
states (sections 2 and 7), and how the objects placed by the level start (section 8). Sections 1 – 4 state a
shell activated at rest, waking by the scripts' joint motor setter, what the rest test sees and the worked
example of the trader's door. It is PH-5 of `docs/behavior/physics-scope.md` (section 3). The character bodies of
`movement` run the same rest test from their own update; how they rest is PH-8's and not stated here.

Builds on (not repeated): `docs/behavior/physics-scope.md` (cited as `scope`; terms *body*, *shell*, *joint*,
*step*, *scripts*; the default rest parameters and `[disable]`, 1.1), `docs/behavior/physics-world.md` (cited
as `world`; *object*, *group*, *active* and *set-aside* objects, the step's order, 3, the per-step updaters, the
rest pass and the list of resting shells, 4.4, the floor, 4.5, freezing and the world's procedures, 5),
`docs/behavior/physics-library.md` (cited as `library`; *public 0.5.0*, the disabled flag, 3.3, the steppers,
4.1), `docs/behavior/physics-shells.md` (cited as `shells`; elements, an element's motion parameters, 2.4, the
physics types, 4, fixing, 5.1, hanging lamps, 5.3, what is drawn, 8), `docs/behavior/physics-contacts.md` (cited
as `contacts`; the collision passes, the "ignore characters once at rest" mark, 1.3, and waking by a contact,
1.5), PH-7, joints (`physics-joints.md`, cited as `joints`), `docs/formats/sav.md` (record layouts, the skeleton
flags and the saved bone state, 7.4.1, the client data's physics flag, 8),
`docs/behavior/script-api-physics-vehicles-helicopter-and-lamps.md` (cited as `Y`; `set_const_force`, 2.2, the
scripts' force calls, 3.1, 4.1, breaking, 3.3, the door scheme's calls of the joint motor setter, 11),
`docs/behavior/player-hits.md` (cited as `hits`; the hit types), `docs/behavior/artefact-idle-effects.md` 6.1 (an
object's client update and processing).

Conventions:

- An **element** is `shells`'s. A body is **switched off** when the library's disabled flag is set on it
  (`library` 3.3); a shell **rests** when it is taken out of the world's active objects because all its bodies
  are switched off (`world` 4.4). **Making a shell active** is section 7.1.
- An object is **processed** while the game runs its client update in each frame's pass over the objects
  (`artefact-idle-effects` 6.1).
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements
  are marked **believed**; what could not be established is marked **unestablished**; consequences worked out
  from established statements are marked **derived**.
- Bracketed ids are the checks reproducing a statement, in the dirty workspace's `checks/physics-resting/`:
  `[SR-…]` by `shapeless_root.py` (`python3 shapeless_root.py`), `[R…]` and `[RD…]` by `resting.py`
  (`python3 -I resting.py`).

## 1. A shell that starts at rest

A type-3 physics object's shell is activated **switched off** when bit 0x01 of the record's skeleton flags
(`sav.md` 7.4.1) is clear [SR-B8, SR-B8b]: every body is switched off after it is made and the shell is not put
among the world's active objects (it is not stepped) [SR-B8c]. Of the 475 `physic_object` records of type 3,
349 have the bit clear and 126 set [SR-D2c]. Either way the shell is entered in the physics objects' spatial
index, where a resting shell is still collided (`contacts`).

A type-0 shell is activated the same way, switched off when the bit is clear (`shells` 4.2) [R9]. A shell
activated switched off is not put on the world's list of resting shells (`world` 4.4): only a shell that comes to
rest after a step is listed [R9c].

## 2. Waking by the joint motor setter

Setting a joint's maximum force and velocity (the scripts' `set_max_force_and_velocity`) switches every body of
its activated shell on and makes the shell active [SR-B9] (section 7.4). (A joint built from the bone data has no
motor until then, `joints` 1.)

## 3. What the rest test sees

After each step every element whose body is switched on runs the rest test; when no body of the shell is left
switched on, the shell leaves the active objects (`world` 4.4) [SR-B10]. The test runs on a fixed element's body
(`shells` 5.1) as on any other, and a body with a force or torque in its accumulator at the test does not rest
[SR-B10b]. The test itself is section 5.

Nothing in a physics object's build changes its rest parameters other than the model's `[disable]` section
(`scope` 1.1) [SR-B10c]. A motor driving into its stop adds its maximum torque to body 1 while the step's rows
are built, and both steppers clear the accumulators at the end of the step (public 0.5.0) [SR-P2], so a motor's
torque is not seen by the rest test.

## 4. Worked example: the trader's door

- The door's record has skeleton flags 0 [SR-D2], so its shell rests from the moment it exists (section 1).
- The first `set_max_force_and_velocity` of its scheme (`Y` 11, step 4) wakes it (section 2); until then the
  door does not move.
- Its model has no user data, so no `[disable]` [SR-D2b]: its rest parameters are the defaults of `scope` 1.1
  (section 3). Its fixed frame body (`shells` 3.5) runs the rest test as the door's body does, and the closing
  motor's torque is not seen by the test (section 3).

So nothing keeps the held door's shell awake by construction. Whether its bodies meet the rest test while the
motor presses the door on its stop is **unestablished** statically (**believed**: yes, both bodies being still).
With the defaults, a body is still in a step when it moves less than 1.5625 × 10⁻⁵ m and changes its velocity by
less than 0.0015625 m/s, its orientation and angular velocity likewise (5.5) (**derived**).

## 5. The rest test

### 5.1 Rest values

Each element keeps five **rest values** [R1, R3f]:

| Value | Meaning | Default |
|---|---|---|
| *T*₁ | linear threshold for the position | 0.001 |
| *T*₂ | linear threshold for the velocity | 0.1 |
| *T*₃ | angular threshold for the orientation | 0.005 |
| *T*₄ | angular threshold for the angular velocity | 0.05 |
| *N* | the **count** (16-bit) | 64 |

The defaults are the values `scope` 1.1 names; no code changes the stored defaults [R1]. A build that applies a
model's `[disable]` section (`scope` 1.1: *T*₁ and *T*₂ times `linear_factor`, *T*₃ and *T*₄ times
`angular_factor`, *N* shifted by `change_count` bits) gives the five values to every element of the shell
[R3f]; three builds do: the physics object's (`shells` 4.1), the hanging lamp's (`shells` 5.3) and a character's
skeleton shell (**believed**: its death shell, PH-15) [R10]. Giving the values does not reset the element's rest
state (5.2) [R3f].

In the data [RD2]: `[disable]` is in 474 model files, always with `linear_factor` = `angular_factor`: 1 in 203,
0.1 in 115, 0.3 in 57, 0.7 in 52, 0.5 in 45, 0.2 in 2; `change_count` only in
`meshes\physics\decor\plakat_01.ogf` (1, so *N* = 128).

The world's **rest-pass countdown** *W*: at the start of a step, when *W* is 0 the rest pass runs and *W*
becomes 64; then *W* drops by 1 (`world` 3 items 1 – 2) [R1b]. So during a step's post-step work *W* is in 0 … 63,
and it is 0 in the step just before each rest pass (**derived**). The stored 64 that reloads *W* is the same
stored value as the default count and the modulus of 5.5 step 5 [R1b]: the one value plays all three parts.

### 5.2 An element's rest state

Besides its rest values each element keeps [R2, R3, R4]:

- the **rest flag** (set: the element votes for rest);
- the **counter** (16-bit);
- for the linear sample: the last position **p**′ and last linear velocity **v**′ of its body, and two sums **S**_p
  and **S**_v; for the angular sample: the last orientation entries **r**′ and last angular velocity **w**′, and
  two sums **S**_r and **S**_w (all three-component vectors);
- the still and too-fast results of its last per-step and period samples (5.3, 5.4).

The **orientation entries** of a body are three entries of its rotation matrix *R* (the library's, rows and
columns numbered from 1): (*R*₃₂, *R*₁₃, *R*₂₁) [R3d].

When the element is made, its counter is *N* + *W* (just *N* without a world) [R4]. The element's construction
does not set the rest flag; its first value is what the memory held (the game's allocator does not clear
memory) and is **unestablished** [R4b]. It matters only for a first sample that is neither still nor too fast
(5.5; **derived**).

**Reset.** Activating an element, and placing, turning or moving it (the game's transform setters, and a saved
element state, 7.5), resets the samples [R4c]: **p**′, **v**′, **r**′, **w**′ become the body's current values,
the four sums become zero, the samples' results are set from whether the body is switched on, and the counter
becomes *N* + *W*. The rest flag is left as it was [R4c].

### 5.3 The per-step sample

Each kind (linear, angular) takes a sample from a first value **a** and a second value **b**: for the linear
sample **a** = the body's position, **b** = its linear velocity, thresholds *T*_a = *T*₁, *T*_b = *T*₂; for the
angular sample **a** = the orientation entries, **b** = the angular velocity, *T*_a = *T*₃, *T*_b = *T*₄ [R3d].
With *c* the counter (already lowered, 5.5 step 1) [R3]:

1. **d**_a = **a** − **a**′ and **d**_b = **b** − **b**′; then **a**′ = **a** and **b**′ = **b**.
2. If *c* < *N*: **S**_a += **d**_a and **S**_b += **d**_b (otherwise the sums are left).
3. With *x* = |**d**_a| · *N* and *y* = |**d**_b| · *N* (lengths, single precision): the sample is **still** when
   *x* < *T*_a and *y* < *T*_b; **too fast** when *x* > 1.5 · *T*_a or *y* > 1.5 · *T*_b (1.5 is a stored constant
   that no code changes) [R1, R3].

The element's per-step sample is still when both its linear and its angular samples are still, and too fast when
either is too fast [R3e]. (A sample can be neither.)

### 5.4 The period sample

With the sums of 5.3: *x* = |**S**_a| / *N* and *y* = |**S**_b| / *N*; still and too fast as in 5.3 step 3 with
these *x*, *y*; then all four sums become zero [R3c]. The element's period sample combines the linear and angular
ones as in 5.3 [R3e].

### 5.5 The test

The rest test of an element runs after a step, in the element's post-step work (5.6), only while its body is
switched on [R2c]. In order [R2, R2b]:

1. The counter drops by 1.
2. The per-step sample (5.3). Then: if the rest flag is set, it stays set unless the sample is too fast; if
   it is clear, it becomes set when the sample is still.
3. If the counter is now 0: the period sample (5.4), and the flag is updated by it the same way (set: cleared
   only when too fast; clear: set when still); the counter becomes *N*.
4. If the body's force accumulator or its torque accumulator is not zero (squared length above 0), the flag is
   cleared [SR-B10b].
5. If the body is switched on (it is), the flag is clear, and the counter modulo 64 differs from *W*, the counter
   becomes *N* + *W*. The modulus is the stored 64 of 5.1, whatever *N* is.
6. If the flag is set, the element is **switched off** (5.7).

**Derived** consequences:

- The flag has hysteresis: still (below the thresholds) to set it, too fast (above 1.5 times them) to clear it.
  Per step, still means moving less than *T*₁ / *N* and changing the velocity by less than *T*₂ / *N* (at the
  defaults 1.5625 × 10⁻⁵ m and 0.0015625 m/s), and likewise for the orientation entries and the angular velocity
  with *T*₃, *T*₄. A falling body (velocity change 19.62 · *h* = 0.1962 m/s per step at the initial step 0.01 s)
  is never still.
- With *N* a multiple of 64 (every value in the data) and the flag clear, step 5 keeps the counter equal to *W*
  modulo 64, so the counter reaches 0, and the period sample is taken, in the steps where *W* is 0: all elements
  of the world take their period samples in the same steps, the step before each rest pass. The period sample then
  covers the last *N* steps (the sums grow only while the counter is below *N*). A body whose motion per step is
  above the thresholds but whose net motion over the period is small (jitter) still comes to rest at the period's
  end.
- With *N* not a multiple of 64 (not in the data), step 5 resets the counter at every test while the flag is
  clear, so no period sample is taken then.
- An element of a shell that is still active has its body switched back on by the next step (`library` 4.1); its
  flag stays set, so it is switched off again after each step until a sample is too fast. The shell rests after
  the first step after which every element's body is off.

### 5.6 Where the test runs

After a step, for every activated element of every active shell (`world` 3 item 8), the element's post-step work
does, while its body is switched on, in order [R5, R2c]:

1. the linear and angular velocities divided by their divisors (`shells` 2.4);
2. each speed above its limit limited (how: `shells` 2.4, **unestablished**);
3. the rest test (5.5);
4. if the body is still switched on: the drags of `shells` 2.4 added to the body (they act in the next step), and
   the body's pose recorded as the latest of the two step poses that what is drawn blends between (`shells` 8.2).

So the test sees the velocities after the divisors and limits, and the drags never count in it. This also states
when the drags of `shells` 2.4 run (left **unestablished** there): after the step, for the next one. Then the
shell's own post-step work tests whether any element's body is left switched on (section 3) [SR-B10].

### 5.7 Switching an element off

The rest test switches an element off only while the element is activated and its body is on: both recorded step
poses of 5.6 item 4 are set to the body's current position and orientation, then the body is switched off [R5b].
So a body that comes to rest is drawn exactly at its last pose (**derived**).

## 6. What resting stops

### 6.1 Coming to rest

When after a step no body of a shell is left switched on, in order [R6, SR-B10, R9c]:

1. the owner object is told; for a physics object this sends a network message outside single play and does
   nothing in single play (for other kinds: **unestablished**);
2. the shell leaves the world's active objects, and its processing count (6.2) drops by 1;
3. if the shell has breaking data (`Y` 3.3, PH-13), its breaking check leaves the world's per-step updaters;
4. if the shell carries the "ignore characters once at rest" mark, it gets bit 0x20 (`contacts` 1.3);
5. it is put on the world's list of resting shells with a count of 10 (`world` 4.4), unless already listed [R9c].

Items 1 – 4 are also what the game's "put to rest" does (with every element's body switched off, without item
5), used by the floor (`world` 4.5), a client-data physics flag 1 and a saved bone state (7.5) [R8b, R8c].

From then on the shell is not stepped: it gathers no contacts of its own, takes no part in solving, and runs no
post-step work, so no rest test, divisors, limits or drags, no floor test (`world` 4.5) and no update of its box
(`contacts` 1.5); other active objects still collide with it (`contacts` 1.5).

### 6.2 Processing

A shell keeps a **processing count**, 0 when the shell is made [R6b]:

- when the shell is activated, it drops by 1 before the shell joins the active objects (whether or not it is
  activated switched off);
- each time the shell joins the active objects it grows by 1; if it is then 1 or more and the shell has an
  owner object, it becomes 0 and the owner's processing gains one reference;
- each time the shell leaves the active objects it drops by 1;
- each time the shell's transform is taken for its object through the full path of `shells` 8.2 (every element's
  frame brought up to date), if the count is below 0 and the shell has an owner, the owner's processing loses one
  reference and the count becomes 0.

An object's processing is a count of references: its spawn gives it one; at 0 the object is no longer processed,
from 0 to 1 it is again [R6c]. Nothing in a physics object's spawn or build turns its processing off [R6e].

Which objects take their transform through that path [R6d]: a physics object of physics type other than 0, in
its client update (`shells` 8.2; type 0 copies the element's frame instead), and an item without a parent whose
shell is active (the update `artefact-idle-effects` 6.1 step 1 names). **Disputed in review:** the item's
condition is that its shell is activated (put into the world), not that it is active: the item reads its
transform through that path also while its shell rests. **Derived**:

- A physics object of a type other than 0 is processed while its shell is active; at its first client update
  after its shell came to rest it is no longer processed; making its shell active again (section 7) makes it
  processed again. One that starts at rest (section 1) is processed until its first client update.
- A type-0 physics object stays processed whether its shell rests or not.

## 7. What wakes a shell

### 7.1 Making a shell active

Making a shell active [R7]: a set-aside shell (`world` 5) is only put back among the active objects. Otherwise,
if the shell is not active: it is taken off the list of resting shells (`world` 4.4), appended to the active
objects, and its processing count grows by 1 (6.2). Then, if the shell has breaking data and breaking is not
blocked (`Y` 3.3), its breaking check is put back among the world's per-step updaters and, if the shell is
activated, runs once with the step length. **Disputed in review:** the breaking-check part runs in every case,
also for a set-aside shell and for a shell that is already active: the check is put among the per-step updaters
unless already there and, when the shell is activated, runs once with the step length at each making active (so
at each force call of 7.3 on the shell).

Making a shell active does not switch its bodies on: the next step does (`library` 4.1). It changes no element's
rest state, so the rest flags set when the shell came to rest stay set (**derived**: unless a sample after the
next step is too fast, every body is switched off again after that step and the shell rests again; a push that
moves a body by more than 1.5 · *T*₁ / *N* in a step, or changes its velocity by more than 1.5 · *T*₂ / *N*, keeps
it awake).

Every place where the game switches a body on is one of [R7f]: three routines of the character body (PH-8), the
making of an element's body, the waking of an element (7.4), the restore after setting aside (`world` 5: on only
if the body was on when set aside [R7g]), the two impulses and the four force setters (7.3), a saved element state
(7.5), and the probing body of the search for a free place (`world` 5). No joint code switches bodies on; a joint
wakes a shell only through the motor setter (section 2).

### 7.2 Contacts

A contact with an active object makes a resting shell active (`contacts` 1.5).

### 7.3 Forces, impulses and hits

- **Forces.** Each of an element's four force setters (add a force, set the force, set the torque, give an
  acceleration as mass × acceleration) acts only on an element that is not fixed (and, except the acceleration,
  is activated); it switches the body on and makes the shell active, then gives the force or torque [R7b]. Adding a force is the scripts' element
  `apply_force` (`Y` 4.1). The shell's force application (the scripts' shell `apply_force`, `Y` 3.1, which
  `set_const_force` uses, `Y` 2.2) acts only on an activated shell: it gives each element its share through the
  element's force setter, then makes the shell active [R7b].
- **Impulses.** An element's two impulse calls (at a point in its own frame, at a point in the world) act only
  on an activated element that is not fixed; each switches the body on and adds the impulse as a force of impulse /
  step length, but does not make the shell active by itself [R7c].
- **Hits.** A hit with an impulse above 0 on an object that has a shell goes to the shell's hit application
  [R7d]: with bone −1 (0xFFFF) nothing; a shell without a model gives the impulse to its first element; a hit of
  type 7 (`explosion`, `hits`) spreads the impulse over the shell's geometries; any other type gives it to the
  element that drives the struck bone (nothing when none does). Each of these acts only on an activated shell and
  makes it active [R7d]. How the impulse moves the bodies is PH-9.

Which features use these calls (zones, the player's body, dragging, throwing, explosions) is their specs'
(PH-8 – PH-17).

### 7.4 Joints and scripts

- Waking a shell as a whole (as the joint motor setter does, section 2): when the shell is activated, every
  element's body is switched on and the shell is made active [R7e, SR-B9].
- The scripts' calls that wake: `set_max_force_and_velocity` (section 2), the element's and the shell's
  `apply_force` and `set_const_force` (7.3). No other call of `Y` switches a body on (7.1).

### 7.5 Saved states

- **Client data.** When an object comes online with a non-empty client-data block, its physics flag 0 wakes the
  shell as a whole (7.4) and 1 puts it to rest (6.1) (`sav.md` 8) [R8c].
- **Saved bone state.** When an object with skeleton flag 0x04 comes online (`sav.md` 7.4.1), its activated shell
  is first put to rest (6.1), then each element's saved state is applied, in element order [R8b]. For one element
  [R8]: its position and orientation are set; its linear and angular velocities, force and torque are set, the
  force and torque through the force setters, so a not-fixed activated element's body is switched on and the shell
  made active (7.3); then, with "enabled" 1, the body is switched on (if off) and the shell made active; with
  "enabled" 0 and the body on, the shell leaves the active objects (6.1 items 1 – 4) and the body is switched off
  (5.7); finally the samples are reset (5.2). **Derived**: the last element's "enabled" byte decides whether the
  shell ends active. **Disputed in review:** only when the last element is not fixed; a fixed element's force
  setters do nothing, so with "enabled" 0 its body stays off, nothing happens, and the shell stays as the earlier
  elements left it.

## 8. The start of a level

There is no settling pass when a level loads: steps run only from the frame (`world` 2) and inside the
world's procedures (`world` 5: network correction, a character's tests, the death hand-over, the search for a
free place) [R9b]. So the first frame's steps simulate the objects placed by the level like any later step
(**derived**):

- Shells activated switched off (section 1) do not move until woken. In `spawns\all.spawn` [RD1]:
  `physic_object` type 0: 9 of 10 records; type 3: 349 of 475; `physic_destroyable_object` (all type 3): 1,169 of
  1,420. Hanging lamps' shells are activated switched off (`shells` 5.3).
- The other shells (1 + 126 + 251 of these records) are active from their spawn: they fall and settle under the
  steps of the first frames, and each comes to rest by the rest test (section 5) once all its elements vote for
  rest. How many steps that takes for a given object is **unestablished** statically.
- An object starting at rest stops being processed at its first client update (6.2; physics types other than 0).

## 9. Unestablished and believed

- The rest flag's first value after an element is made (5.2).
- How a speed above its limit is limited (5.6; `shells` 2.4).
- Whether the trader's door's shell comes to rest while held closed (section 4; believed yes).
- Whether any other per-frame work of the trader's door object wakes its shell while locked.
- How many steps the objects active at spawn take to come to rest (section 8).
- That the third build reading `[disable]` is the death shell (believed, 5.1).
- What the owner notification of coming to rest does for object kinds other than the physics object (6.1).

## 10. Provenance

- Date: 2026-12-02 (sections 1 – 4: 2026-11-27).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCore.dll`.
- Data examined: `spawns\all.spawn` (every `physic_object` and `physic_destroyable_object` record's
  physics-object block, `sav.md` 7.4.2, and skeleton flags, 7.4.1), the user data of every model file (`[disable]`),
  the trader's door's model (bone data, user data); public ODE 0.5.0's sources for the steppers' clearing of
  accumulators and the limit-motor rows.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of
  shell activation switched off, the joint motor setter, the rest test with its samples, rest values and resets,
  the element's post-step work, switching off, coming to rest, making a shell active, the processing count, the
  force, impulse and hit calls, every call that switches a body on, saved states, the physics object's build and
  client update, and every caller of the world's step; of `bin\XR_3DA.exe` (an object's processing count and
  spawn) and `bin\xrCore.dll` (the allocator); constants read from the binary. No execution or debugging; the game
  was not run. The checks in `checks/physics-resting/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Activating a shell lowers its processing count (6.2) only while a flag of the shell is clear; which flag that is, and when it is set, is not stated.
- Putting a shell to rest (6.1) also resets values kept for each geometry of each element; what they are is not stated.
- Two further shell-level force calls make an activated shell active through the element force setters (7.3): a force on the first element, and an acceleration given to every element scaled by the number of elements; neither is stated.
