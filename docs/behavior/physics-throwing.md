# Thrown and launched objects

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the physics of a thrown
grenade or bolt from the throw to rest, and of the physics part of the launcher rockets and grenades: the launch point and
direction (`missile_throw_offset`, `throw_point`, `throw_dir`), the launch velocity and angular velocity from the force
(`force_min` … `force_max`), the thrown object's shell, its activation and what keeps it from meeting its thrower, its
flight and rest, `destroy_time`, and the rockets' own shell and how their engine pushes reach the body. It is PH-17 of
`docs/behavior/physics-scope.md` (section 3).

Builds on (not repeated):

- `docs/behavior/throwing-hands.md` (cited as `TH`): the throwables, the held object, the force and the
  constant-force flag, the throw (5.2) and its event 3.
- `docs/behavior/item-physics.md` (`IP`): an item leaving its holder (4.2), the item build (1.2), the general
  activation (5.3), the frame update (7), **living being** (conventions).
- `docs/behavior/physics-shells.md` (`PS`): activating a shell and its elements (2.1), masses (2.3), an element's drags
  and velocity divisors (2.4), the reference object of a shell.
- `docs/behavior/physics-contacts.md` (`PC`): a geometry's own contact callbacks and their flag (2.3 item 3), the ray
  mark (1.4); `docs/behavior/collision-damage.md` (`CD`): triangle routines (2.1).
- `docs/behavior/physics-world.md` (`PW`): gravity, the step length *h*; `docs/behavior/physics-library.md` (`PL`):
  forces applied in a step and zeroed after it (4.2, 4.3); `docs/behavior/physics-resting.md`: rest.
- `docs/behavior/explosion-triggers.md` (`ET`): the destroy time, the scheduled update, the server time (3.1).
- `docs/behavior/rockets.md` (`RK`): the rockets, their launch hand-over, activation (4.2), engine push (5.1);
  `docs/behavior/weapon-launchers.md` (`WL`): the placement rule (4.2 step 2).
- `docs/behavior/weapon-firing.md` (`WF`) 6.1: the player's camera manager position and direction.
- `docs/behavior/original-determinism.md` 2.2: the shared random generator and a **draw** (0 … 32,767).

Conventions:

- **Throwable**, **holder**, **held object**, **force**, **local**: as in `TH`. A **thrown object** is a held object
  after its launch. The **root holder** is the object at the top of the thrown object's chain of parents at its
  launch (the throwable's holder). Rows of transforms (first, second, **third axis**, position) follow
  `object-visual-and-transform.md` 4.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/physics-throwing/checks.py` of the dirty workspace
  (`python3 -I checks.py`).

## 1. Data

**`throw_point`, `throw_dir`.** The throwables' reader reads both (three floats each) from the item's section and again
from its hud section [R1]. In the data [D1]:

| Section | `throw_point` | `throw_dir` |
|---|---|---|
| `grenade_f1`, `grenade_gd-05`, `grenade_rgd5` | 0,0.3,0.2 | 0,0,1 |
| `bolt` | 0,0.4,0.5 | 0,0,1 |
| `grenade_f1_hud`, `grenade_gd-05_hud`, `grenade_rgd5_hud` | 0.0,0.4,0.3 | 0,0,1 |
| `bolt_hud` | 0,0.4,0.3 | 0,0,0 |

`throw_point` (both sections) and the hud section's `throw_dir` are read by nothing found [R1b]. The item section's
`throw_dir` is used by one routine of the throwable: at most once a frame, while it has a holder, it sets the
throwable's **direction** to `throw_dir` carried by the holder's transform rows (x along the first row, y the second,
z the third), or, in a case tied to the first-person model, to a direction of that model; what calls this routine is
**unestablished** [R1c]. The throw computes the direction anew (section 2) before handing it over, so `throw_dir`
has **no effect** on the launch [R1c, L5].

**`missile_throw_offset`** is read (three floats) when the player's section is loaded: `actor` has 0.3, 0.5, 0.5 [R2,
D2].

**Rockets** read no `ph_mass`: the key is read only by the player's loader and by creature and body readers; the
rockets' values (5; 7 for `helicopter_missile`) are not used (their mass is section 6.1's) [K1d].

## 2. The launch point, direction and transform

At the throw (`TH` 5.2 step 2) the throwable computes a **point** *P* and a **direction** *d* [L1]:

- When the throwable is the item in its holder's active slot, the holder supplies them:
  - **the player**: *P* and *d* are the position and direction of the player's own camera manager (`WF` 6.1), and *P*
    is moved by `missile_throw_offset` (*o*) along the player's transform rows: *P* + R[0] · *o*x + R[1] · *o*y + R[2] ·
    *o*z (32-bit floats) [L2, L2b]. So with the data a throw starts 0.3 m to the side, 0.5 m up and 0.5 m forward of
    the eye, along the player's own axes.
  - **a stalker**: without an item in its active slot, its position and (0, 0, 1); with a throwable there, its
    **ballistic rule**: from its throw origin to its target point (distance *L*), *t* = √(2 *L* / *g*) with *g* the
    world's gravity (`PW`), velocity *v* = (Δ*x* / *t*, Δ*y* / *t* + *g* *t* / 2, Δ*z* / *t*); *P* is the throw origin,
    *d* = *v* / |*v*|, and the stalker's force is |*v*| (`TH` 5.2 step 2: holders other than the player supply their
    own). The rule is recomputed only when the stalker's position or third axis has moved by 0.001 or more in a
    coordinate since the last time [L3, L3b]. Which point is its throw origin and how its target is chosen are
    **unestablished** (character AI, CH-20).
- Otherwise (the throwable is not the active item, as when a grenade is put away during a throw, `TH` 7): *P* is the
  throwable's own position and *d* its third axis [L1].

The **launch transform** [L4]: third row *d*; second row from *d* by the placement rule of `WL` 4.2 step 2; first row
the second × *d*; position *P*. *d* is also kept as it is (it is not made a unit vector here). Both are handed to the
held object with its force (`TH` 5.2) [L5].

## 3. Leaving the hand

The throw's event 3 carries only the held object's id, so the optional "just before its destruction" byte is absent
and read as false: when it comes back the held object leaves its parent (the throwable) with its shell activated
(`IP` 4.1, 4.2) [P1]. Its transform update (`IP` 4.2 step 1) does nothing, its parent not being a living being [P1b].
The activation is the throwables' own (section 4); the bolt's also sets its drags afterwards [P1c].

## 4. The launch activation

When a throwable's shell is activated while its parent is a throwable (the launch), in order [A1, A2, A3, A4, A5]:

1. **Linear velocity** **v** = *d* made a unit vector (only when its squared length exceeds the smallest normal
   32-bit float, 2⁻¹²⁶; else *d* as it is) × the held object's force. The force is therefore the launch **speed** in
   metres per second.
2. **Angular velocity** **w**: zero, unless the root holder is an inventory owner whose test answers yes, which the
   player and the trader do and stalkers do not [A2b]. Then three draws *r*1, *r*2, *r*3 of the shared generator, in
   this order, give φ = *r*1 · 0.00019175345, θ = *r*2 · 0.000095876727, ω = 6.2831855 + *r*3 · 0.00009587672 (32-bit
   factors: 2π / 32767, π / 32767 and, one unit of the last place lower, the same again) [A2c], and **w** =
   (cos φ · sin θ · ω, sin φ · sin θ · ω, cos θ · ω): a direction given by two uniform angles (not uniform over the
   sphere) and a speed between 2π and 3π rad/s.
3. The object's transform becomes the launch transform.
4. **The holder's motion**: when the root holder is a living being with movement that has a character body, that
   body's linear velocity (its body's while the body exists, else the velocity it keeps) is added to **v**: the player
   and stalkers have it, the trader does not [A3, A3b, A6].
5. The **item build** (`IP` 1.2: the shell from the model's bone data, drags 0.001 / 0.02, only when the object has no
   shell yet) [A4].
6. The shell is activated (`PS` 2.1; only when not active) at the launch transform with **v** and **w**, not switched
   off: every element's body gets the same **v** and **w** [A4b].
7. The **ray mark** (`PC` 1.4) [A4c].
8. The **holder rule** is added to every geometry's own contact callbacks, and the root holder (as a living being;
   none when it is not one) becomes every geometry's **ignored object** (section 4.1) [A5, A5b, A5c].
9. Drags linear 0, angular 0, and both velocity divisors 1 (`PS` 2.4: so nothing slows the flight but contacts and
   gravity) [A4, A4c].
10. The model's bones are computed (marked invalid, then computed).

Then the **bolt** sets its drags to linear 0.0001, angular 0.05 [A4d]. A throwable leaving a parent that is not a
throwable (dropped, given) is activated as the items of `IP` 5.2 instead [A1].

### 4.1 The holder rule

For each contact of a thrown object's geometry, the rule takes its own geometry (the first of the contact when the
callback's flag says so, else the second) and the other one; when both carry object data and the own geometry's
ignored object is the other geometry's **object**, the contact is **not made** [A5]. A shell geometry's object is the
shell's reference object (the item build gives the object itself); a character body's four shapes carry the body's
reference object [A5c] (**believed**: the character itself). So a thrown grenade or bolt passes through the player or
stalker who threw it, for as long as its shell lives, including when it comes back to him; it meets everything else.

When a throwable whose shell is active is told that an object is going away (the notification every object gets,
**believed**: when another object is destroyed) and that object is its ignored object, it removes the rule and clears
the ignored object [A5d].

Whether the rule also drops the ray contacts of `PC` 1.4 is **unestablished** (**believed** yes: they are handled as a
pair's contacts).

## 5. Flight, rest and the destroy time

After the launch the thrown object is an ordinary item without a parent: its shell falls under gravity (`PW`), meets
the level and objects (`PC`), comes to rest (`physics-resting.md`), and each frame its transform is read from the shell
(`IP` 7). Its geometries keep the shell triangle routine of every element, so its level contacts make contact events
(`CD` 2.1) [F1]. Taken by a holder again, it loses its shell (`IP` 4.3).

**Destroy time** (`destroy_time`: 2500 ms for the grenades, 3000 for the bolt, `TH` 1): `ET` 3.1 states it; the
scheduled update tests no holder, the visible flag [F2d], an existing shell and the server time at or past the destroy
time; then a grenade explodes and a local bolt asks for its destruction [F2]. The **server time** is the elapsed
milliseconds of the level client's timer, which is the device timer that `time_global()` is read from at the start of
each frame, read at the moment it is asked, plus two corrections kept by the client (a synchronisation delta and a
user delta) [F2b]. The values of those corrections in single play are **unestablished** (**believed** 0), so the
destroy time, set from `time_global()`, is compared with a clock that is at least as late as `time_global()` within
the frame.

A local throwable whose destroy time is exactly 0 when it leaves its holder asks for its own destruction at once; the
throwables' code sets the destroy time only to "none" or to `time_global()` + `destroy_time`, so this is **believed**
never to happen [F2c].

## 6. Rockets

### 6.1 The shell

A rocket (`RK`) builds its own shell, each time it is activated [K1, K1b, K1c]: with *h* = (box maximum − box minimum)
× 0.5 and *c* = box minimum + *h* from its model's box (**believed**: its current bounds),

- one element with a **box** of centre *c*, axes parallel to the model's, half sizes *h* except that the two shorter
  axes are halved: the longest axis is x when *h*x > *h*y and *h*x > *h*z, else y when *h*y > *h*z, else z (ties go to
  the later axis); the box's half sizes are then at least 0.005 (`PS` 2.2);
- two **spheres**: at *c* + (longest axis) × its half size, radius 1.4142 × *s*, and at *c* − (longest axis) × its half
  size, radius 0.5 × *s*, with *s* the smaller of the two other half sizes before halving;
- the element alone in a new shell; the shell's mass 7 shared by volume (`PS` 2.3: all of it to the one element, about
  the volume-weighted centre of its three geometries); drags linear 0.0002, angular 0.05.

The element's material is **unestablished** (none is given). Example (`wpn_rpg7_missile` and `helicopter_missile` share
`weapons\rpg_7\wpn_rpg_7_grenade`; **believed** with the box of the model file's header): *c* = (0.0009, 0.0028,
0.0064), box half sizes 0.0255, 0.0256, 0.353 (z longest), spheres at z = 0.3594 (radius 0.0722) and z = −0.3466
(radius 0.0255) [M1].

### 6.2 The activation

After `RK` 4.2's activation (built, activated at the launch transform with the launch velocities when not active) [K2,
K2b]: the shell's transform is taken from its first element and the object's transform from the shell; the rocket
becomes the shell's reference object; the contact rule of `RK` 6.1 replaces every geometry's own callbacks; the
geometries get **no triangle routine** (`CD` 2.1: a rocket makes no contact events); drags linear 0, angular 0;
velocity divisors 1; the ray mark.

### 6.3 How the engine's pushes act

`RK` 5.1's three requests reach the shell's first element [K3, K3b, K3d]:

- **Along a direction** (items 1 and 3): on an active element not marked as taking no forces, its body is switched on
  if it was off, and the force direction × size / *h* is added to the body. The library applies an added force in the
  next step it runs and then zeroes it (`PL` 4.2, 4.3), so each request is an impulse of its size, spent in one step.
- **At a point** (item 2, point (0, 0, −2) given in the frame of the model's bone 0): when the element's bone is bone 0,
  the position is the point less the element's mass-centre offset; else, when the shell has a model, the point carried
  from bone 0 into the element's bone frame, less that offset; without a model, the mass centre itself. The force
  direction × size / *h* (world axes) is added at that position relative to the body (giving a torque), the body being
  switched on first. The rocket's element is given no bone by its build (nothing found sets its bone number), so which
  case applies is **unestablished** [K3c].

Derived for the 7 kg shell at *h* = 0.01 [M2]: the RPG-7's rocket is pushed by 600 N along its axis (85.71 m/s²), 300 N
against its velocity (42.86 m/s²) and 133 N upwards (19.0 m/s², against gravity's 19.62); the helicopter's by 2000 N
(285.7 m/s²) and 137.34 N upwards (19.62 m/s²: gravity balanced while the engine runs).

## 7. Example

The player, standing still, holds a `grenade_f1` and throws it by holding `wpn_zoom` until the force reaches 30
(`TH` 10). At the act motion's end the launch point is the camera manager's position + 0.3 R[0] + 0.5 R[1] + 0.5 R[2]
of the player's transform and *d* its view direction; the launch transform's third row is *d*. When event 3 comes
back, the grenade's item build makes its shell from `weapons\grenade\wpn_f_1`, which is activated at that transform
with **v** = 30 · *d* (m/s; plus the player's body velocity, zero here) and a random spin of 2π … 3π rad/s; drags 0. It
flies through the player if it meets him, falls under gravity 19.62 m/s², bounces and rests as any shell; at the first
scheduled update 2500 ms or more (server time) after the throw it explodes (`ET` 3.1). Thrown with `wpn_fire`, the speed
is `force_const`, 25 m/s [M3]. A bolt thrown with `wpn_fire` leaves at 20 m/s with linear drag 0.0001 and angular drag
0.05, and is removed 3000 ms after the throw.

## 8. Relation to approved specifications

- `IP` 5.1.1 leaves the transform update of grenades and the bolt unestablished: for a held object leaving a
  throwable it does nothing (section 3); with a living holder it is not described here.
- `IP` 5.4 gives the launched drags 0 / 0 (bolt 0.0001 / 0.05): the launch also sets both velocity divisors to 1 and
  installs the holder rule (section 4).
- `PC` 1.4 leaves callers of the ray mark other than thrown missiles unestablished: rockets are one (`RK` 4.2).
- `RK` gaps (activation, the push at a point): sections 6.2 and 6.3. `RK` 1 names `ph_mass` PH-17's: rockets do not read
  it; their shell's mass is 7 (6.1).
- `physics-scope` 1.4 believes the force lies between `force_min` and `force_max`: for the player it is `force_const`
  or the grown force (`TH` 4, 5.2), and it is the launch speed in m/s (section 4).
- `TH` 1 lists `throw_point` and `throw_dir` as read (review gap): they do not affect the launch (section 1).

## 9. Unestablished and believed

- What calls the routine that sets the direction from `throw_dir`, and its first-person case (1).
- A stalker's throw origin and target point (2; CH-20).
- That the character body's reference object is the character (4.1); that the "object going away" notification is
  sent on destruction (4.1); whether the holder rule drops ray contacts (4.1).
- The server time's corrections in single play (believed 0) (5); that a destroy time of 0 never occurs (5).
- That a rocket's shell uses the model's current bounds, and the example's header box (6.1); the rocket element's
  material (6.1) and bone, so which point rule applies (6.3).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll`.
- Data examined: the `system.ltx` tree (the throwables' item and hud sections, `actor`, the five rocket sections, every
  section's `ph_mass`), the models `weapons\rpg_7\wpn_rpg_7_grenade` and `weapons\grenade\wpn_f_1` (header and bone
  physics data).
- Analysis: static analysis of `bin\xrGame.dll` (whole-binary headless Ghidra decompilation and instruction listing;
  tables of virtual functions and class hierarchies from run-time type information): the throwables' reader and
  direction routine, the throw's point and transform computation, the player's and stalkers' supply of a point and
  direction and the stalkers' ballistic rule, the event that releases the held object, the throwables' activation and
  their contact rule and its removal, the shell and element setters it calls (activation, drags, velocity divisors,
  callbacks, ignored and reference objects, ray mark, triangle routine), the character bodies' velocity getter, the
  scheduled update, the readers of `ph_mass` and the player's throw offset, the rocket's shell build and activation, the
  element's force requests; of `bin\XR_3DA.exe` (decompilation): the frame clocks and the visible flag; of
  `bin\xrNetServer.dll` (disassembly with the system's objdump, export and import tables): the client's server time.
  Constants read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/physics-throwing/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Activation outside a launch (section 4, last paragraph): after the activation of `IP` 5.2, when the shell is active
  and the game type is neither single play (1) nor 0, the holder rule is also added and the root holder (the player and the
  trader give themselves; none without a root holder) becomes every geometry's ignored object. This does not apply in single play.
