# Rockets and launched grenades

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the objects fired by a
launcher: the RPG-7's rocket (`rocket_class`) and the grenade launchers' grenades (`fake_grenade_name`), and the
helicopter's rocket, which is the same kind of object. It covers what such an object reads, what it does while loaded,
how its flight starts, its states, its engine (`engine_present`, `engine_work_time`), its light, effects and fly sound
(`lights_enabled`, `trail_light_color`, `trail_light_range`, `engine_particles`, `fly_particles`, `snd_fly_sound`), and
when it explodes: on contact or after `force_explode_time`. It also states what becomes of `jump_height`. It is WP-13 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-13.

Builds on (not repeated):

- `docs/behavior/weapon-launchers.md` (cited as `WL`): the launch objects, making and loading them (4.1), the
  hand-over at the launch (4.2 steps 1 – 5, 5, 6) and events 47 and 3 (4.2 step 6), and the placement rule of 4.2 step 2.
- `docs/behavior/explosion-triggers.md` (`ET`): the explode event, its sending (2.1) and its arrival (2.2), the
  initiator, the server side and **local**; a hit never sets off a rocket (3.2).
- `docs/behavior/item-physics.md` (`IP`): an item taken (4.3) and an item leaving its holder (4.2).
- `docs/behavior/weapon-states.md` (`WS`) 7: the RPG-7's rocket bone. `docs/behavior/object-visual-and-transform.md`
  4: an object's transform and its rows. `docs/formats/level-cform.md` 3.2: material flags.
- `docs/behavior/physics-world.md` (`PW`): the step and its length *h* (initially 0.01 s), the per-step updaters and
  their pre-step work (3, item 5).
- `docs/behavior/physics-contacts.md` (`PC`): a contact, its two geometries and their order, its normal (3.1), a
  geometry's own contact callbacks (2.3, item 3), crossed-triangle records (3.3), the ray mark (1.4), materials (2.1).
- `docs/behavior/physics-resting.md`: a shell put to rest (every body switched off).
- `docs/behavior/artefact-idle-effects.md` (`AI`): the light record and its requests (5), `jump_height` (2, 6.4).
- `docs/behavior/particle-lifecycle.md` and `docs/behavior/particle-groups.md`: an effect instance, its placement by a
  matrix and a velocity, playing and the deferred stop (7).
- `docs/behavior/sound-positional.md` (`SP`): a sound, its volume category, **play at position** with the looped flag
  (3.2), an emitter's position and stopping at once (3.3, 4.4); `docs/behavior/script-api-sound.md`: the effects
  category and "the file's AI sound type".
- `docs/formats/ltx-config.md`: reading keys (floats are the longest decimal prefix; booleans compare lowercased; a
  missing key read without a default is a reading error). `docs/formats/sav.md` 7.4.3: rockets are never saved.

Conventions:

- A **rocket** is an object of class id `G_RPG7` or `G_FAKE`; both make the same kind of object, with an item part and
  an explosive part (`ET`) [C1]. Everything below holds for all five rocket sections.
- The rocket's transform *X* has rows R[0], R[1], R[2] (its **third axis**, the one `WL` 4.2 step 2 makes the launch
  direction) and position **p** (`object-visual-and-transform` 4).
- The **game clock** is the world clock in seconds (32-bit float); the **frame time** is the difference, in
  milliseconds, between this frame's and the previous frame's `time_global()` [H1b]. Both are taken once per frame.
- The **client update** is the object's per-frame update, run while the object is processed (not by its enabled flag,
  below) [S1d]. **Disabled** clears the object's enabled flag (and its spatial collision bit); it does not stop the
  client update [S1d].
- *h* is the physics step length (`PW`; 0.01 s initially) [E2d].
- Statements are static (read from the shipped `bin\xrGame.dll` and `bin\XR_3DA.exe` and the game data); the game was
  not run. Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/rockets/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. The objects and their data

The five single-player sections of class `G_RPG7` or `G_FAKE` [D1, D1b]; none is in `all.spawn` (`ET` 1):

| Section | Class id | Fired by | `engine_present` | `engine_work_time` | `engine_impulse` | `engine_impulse_up` |
|---|---|---|---|---|---|---|
| `wpn_rpg7_missile` | `G_RPG7` | `wpn_rpg7` (`rocket_class`) | `true` | 3000 | 300 | `133,906` (reads as 133) |
| `helicopter_missile` | `G_RPG7` | `helicopter` (`rocket_class`) | `true` | 5000 | 1000 | 137.34 |
| `wpn_fake_missile` | `G_FAKE` | `ammo_vog-25` (`fake_grenade_name`) | `false` | — | — | — |
| `wpn_fake_missile1` | `G_FAKE` | `ammo_vog-25p` (`fake_grenade_name`) | `false` | — | — | — |
| `wpn_fake_missile2` | `G_FAKE` | `ammo_m209` (`fake_grenade_name`) | `false` | — | — | — |

| Section | `lights_enabled` | `trail_light_color` | `trail_light_range` | `engine_particles` | `snd_fly_sound` | `force_explode_time` | `jump_height` |
|---|---|---|---|---|---|---|---|
| `wpn_rpg7_missile` | `true` | 0.6, 0.5, 0.3 | 15.0 | `weapons\rpg_trail_00` | `weapons\rocket_fly` | 30000 | 0 |
| `helicopter_missile` | `TRUE` (true) | 0.7, 0.6, 0.3 | 20.0 | `weapons\rpg_trail_01` | `weapons\rocket_fly` | 10000 | 0 |
| `wpn_fake_missile` | `false` | — | — | — | — | 10000 | 0 |
| `wpn_fake_missile1` | `true` | 0.6, 0.5, 0.3 | 8.0 | — | — | 10000 | 1 |
| `wpn_fake_missile2` | `true` | 0.6, 0.5, 0.3 | 8.0 | — | — | 10000 | 1 |

`engine_impulse_up` `133,906` reads as 133 and `TRUE` as true by `ltx-config`'s rules [D4, D4b]. No section has
`fly_particles` [D1c]. The two effects are defined in `particles.xr` and the sound file
`sounds\weapons\rocket_fly.ogg` is in the archives [D3].

Which object a launcher fires: `ammo_vog-25`, `ammo_vog-25p`, `ammo_m209` name theirs with `fake_grenade_name` (`WL`
4.1), `ammo_og-7b` names none; `rocket_class` is in `wpn_rpg7` (`wpn_rpg7_missile`, `WL` 5) and in the helicopter's
section `helicopter` (class `C_HLCP_S`, `helicopter_missile`) [D2]. When the helicopter fires is not this
specification's (it needs character AI, `weapons-scope` 1.7).

`helicopter_missile` also has `engine_f` 530 and `engine_u` 90, which the program never names [D1d, R4]. `ph_mass`
(5; 7 for the helicopter's) and the shell are PH-17's [D1e].

## 2. Reading

When the rocket's section is read [R1, R1b]:

1. `engine_present` (boolean, required). When true: `engine_work_time` (unsigned integer, ms), `engine_impulse` and
   `engine_impulse_up` (floats), all required.
2. `lights_enabled` (boolean, required). When true: `trail_light_color` (three floats separated by commas, read as
   "%f,%f,%f") and `trail_light_range` (float), both required.
3. `engine_particles`, then `fly_particles`: each read only if present (the effect's name).
4. `snd_fly_sound`, only if present: the **fly sound** is created from it in the effects category with the file's own
   AI sound type.
5. The state becomes 0 (section 4).

This reading runs when the object is loaded (with the item part's and the explosive part's keys, WP-16, WP-17) and
again each time it comes online, just before its **re-initialisation**, which creates the **light record** (as the
artefact's, `AI` 5.1: a point light whose shadow setting is set on) [R1b, R2, R2b]. Loading also clears bit 0x10 of the
object's spatial type (its meaning is **unestablished**) [R1c].

`jump_height` is read by no part of the rocket: only two artefact classes' loaders read it (`AI` 2) [R3, A1d]. So the
rockets' `jump_height` (0 and 1) has no effect.

## 3. Made, online and loaded

A new rocket has state 0, is not launched, has no contact recorded and an effect velocity *w* = (0, 0, 0) [S1]. When it
comes online [S1b]: state 0; the physical item's and the item's steps; the **launch transform** is set to *X* (launch
velocity and angular velocity stay 0); the explosive part's size is set to 3 × the largest extent of the object's box
on all three axes (how the explosion uses it is WP-16's and WP-17's).

A rocket is made by the weapon (`WL` 4.1) with the weapon as its parent. Taken by its parent it follows the steps of an
item taken (`IP` 4.3): invisible, disabled, its shell (if any) deleted [S1c]. While loaded it does nothing of its own:
the loaded grenade or rocket seen in the weapon is the weapon model's bone (`WS` 7, `WL` 2.5).

The rocket has a test that holds only in state 0; what asks it is **unestablished** [X3].

## 4. The launch

### 4.1 The hand-over

At the launch (`WL` 4.2 step 5, 5, 6) the rocket is given the **launch transform**, the **launch velocity** and the
**launch angular velocity** (zero), which it stores, and its **time-out** is set: game clock + `force_explode_time` ×
0.001 (seconds; the key is read at this moment, required) [H1]. The weapon also records its holder's id as the
initiator of the rocket's explosive part (`ET` 2.1) [H2]: the one who fired is the explosion's initiator.

### 4.2 Leaving the weapon

When the weapon's event 47 comes back, the rocket's **launched** flag is set and its parent is cleared; event 3 clears
the parent with the flag clear (`WL` 4.2 step 6) [H3e]. Leaving the parent [H3]:

1. the item part's own steps, then the steps of an item leaving its holder (`IP` 4.2): the transform update; unless
   marked (a rocket never is, **believed**), visible and enabled and, unless just before its destruction, its shell
   **activated** (below);
2. its **owner** becomes the root holder of the parent it is leaving (for the player's weapon, the player); a rocket
   without a parent has no owner.

**Activation** [H3b, H3c]: the rocket builds its own shell (PH-17); if the shell is not active, it is activated at the
launch transform with the launch velocity and angular velocity, *X* is taken from it, the rocket's **contact rule**
(section 6.1) becomes each of its geometries' own contact callback (`PC` 2.3 item 3; replacing any other), and the
geometries get the ray mark (`PC` 1.4). The shell's build, mass and drags are PH-17's.

Then, only when the level has finished loading and the rocket is launched [H3d]: it is made visible, its **flight
starts** (section 5.2) and its **engine starts** (section 5.1).

So a rocket released by event 3 (not launched) gets an active shell and the contact rule but never starts its flight, never runs
its engine and never explodes by itself (section 6).

### 4.3 States and the client update

The rocket's **state** is 0 (none: loaded, or not launched), 1 (engine), 2 (flying) or 3 (stopped). Its client update,
in order [U1, U1b]:

1. in state 3: the explosive part's update (the explosion in progress, WP-16);
2. the physical item's update: without a parent and with an active shell, *X* is taken from the shell; then the
   general object update;
3. the **stop step** (section 6.3);
4. in state 1: the engine update (5.1);
5. in states 1 and 2: the light update and the effects update (5.2);
6. in states 1 and 2: if the game clock is greater than the time-out (strictly), the **contact** (6.2) at **p** with
   the third axis R[2] as normal.

When the rocket goes offline (destroyed), after the physical item's steps it leaves the per-step updaters, its engine
stops and its flight stops [V5].

## 5. Engine, light, effects and sound

### 5.1 The engine

**Start** [E1]: without `engine_present` the state becomes 2 and nothing else happens. Otherwise the **remaining
time** becomes `engine_work_time`, the state becomes 1, the engine effect starts (5.2) and the rocket is added to the
physics world's per-step updaters.

**Update** (each client update in state 1) [E1b]: if the remaining time is below 1, the engine stops; otherwise the
frame time is subtracted from it (signed integer). So the engine stops at the first client update at which the frame
times of the earlier engine updates add up to at least `engine_work_time`.

**Stop** [E1c]: the state becomes 2, the remaining time 0, the lights go off (the flag that makes them go off with the
engine is set for every rocket and never cleared [S1]), the engine effect stops (5.2), and the rocket leaves the
per-step updaters.

**Push** [E1d, E2, E2b, E2c]: at each physics step, as its pre-step work (`PW` 3 item 5), while it is a per-step updater
(state 1), the rocket makes three impulse requests on its shell, unless the level is replaying physics steps for
network correction (**believed** never in single play):

1. along the third axis R[2] made a unit vector, of size 2 × `engine_impulse` × *h*;
2. at the point (0, 0, −2) in the rocket's own frame, along −**v̂**, of size `engine_impulse` × *h*, where **v̂** is
   the shell's velocity made a unit vector when its squared length exceeds the smallest normal float (else the
   velocity itself);
3. along (0, 1, 0), of size `engine_impulse_up` × *h*.

A request along a direction reaches the shell's first element as the force direction × size / *h* (**believed**:
for one step, so the impulse is the size); a request at a point goes to that element too; both only while the shell
is active [E2b]. How they move the rocket is PH-17's.

With *h* = 0.01 the sizes are 6, 3 and 1.33 for the RPG-7's rocket and 20, 10 and 1.3734 for the helicopter's [M1].

### 5.2 Light, effects and fly sound

**Flight start** = the fly start, then lights on; **flight stop** = the fly stop, then lights off [V1].

**Lights** (only with `lights_enabled` true; otherwise they do nothing) [V1b]: **on** sets the light record's colour
(the three numbers of `trail_light_color`), range (`trail_light_range`) and position **p**, then makes it active;
**off** makes it inactive; the **light update** sets its position to **p** while it is active. So:

- `wpn_rpg7_missile`, `helicopter_missile`: the light is on from the flight start until the engine stops (or until
  the rocket stops, if earlier);
- `wpn_fake_missile1`, `wpn_fake_missile2`: on from the flight start until the rocket stops (no engine);
- `wpn_fake_missile`: never.

**Engine effect** (`engine_particles`; none without the key) [V2, V2b]: on engine start an effect instance of that
name is made, to be removed automatically when it ends; it is placed (the effects update, below) and played. On engine
stop it is stopped deferred (its particles live on) and handed to automatic removal.

**Fly start** [V3, V3b]: the fly sound, if one was created, is **played at position** **p**, looped, with no delay and
no owner object; then the fly effect (`fly_particles`, which no section has) as the engine effect. **Fly stop**: the fly
sound's emitter, if it has one, is stopped at once; the fly effect as the engine effect.

**Effects update** (each client update in states 1 and 2) [V4]: the fly sound's emitter, if any, is moved to **p**.
Then, if the engine or fly effect exists: *w* ← (*w* + **v**) × 0.5, where **v** is the shell's velocity ((0, 0, 0)
without a shell); each effect is placed by the matrix whose third row is −R[2], second and first rows built from it by
`WL` 4.2 step 2's rule (with *d* = −R[2]), and position **p**, with velocity *w*. So the trail points backwards and
moves with a smoothed velocity.

## 6. Exploding

### 6.1 The contact rule

For every contact of the rocket's geometries the rule runs (`PC` 2.3 item 3) [X1, X1b, X1c, X1d, X1e]:

1. The contact is **not made**: the rocket never bounces off or rests on anything; its own stop (6.3) holds it.
2. The rocket is the object of the contact's first geometry if that is a rocket, else of the second; the **normal** is
   the contact's normal, negated when the rocket is the second geometry, and the **other material** is the other
   geometry's. (With `PC` 3.1 for the level, which is always first: the normal then points from the surface towards the
   rocket.) The **other object** is the first geometry's object, or the second's when the first has none or is the
   rocket.
3. Nothing more happens when: the other material is pass-through (flag 0x80, `level-cform` 3.2: `materials\water`, `materials\bush`,
   `materials\fake`, `materials\death`), neither geometry is a rocket's, the rocket already has a contact recorded, the other object is the rocket's
   owner, or the rocket has no owner. So a rocket passes through the one who fired it and through pass-through
   surfaces.
4. The **position** is **p**. When one of the two geometries carries no object data (**believed**: the level's) and
   the rocket's geometry holds a first crossed-triangle record (`PC` 3.3), and the squared length of the shell's
   velocity exceeds 1e-5: with **u** the velocity made a unit vector and *n* the recorded triangle's plane normal,
   the position is moved back to **p** − 1.1 · *t* · **u**, *t* = (*n* · **c** − *n* · **a**) / (*n* · **u**), **c** the
   geometry's centre and **a** a vertex of the triangle: 1.1 times the distance, along the flight, from the centre to the
   triangle's plane.
5. The **contact** (6.2) with that position and normal.
6. The shell leaves the physics index; its velocity, angular velocity, force and torque are set to 0 and its gravity
   is switched off; the object is disabled.

For example a rocket whose centre is 0.05 below a floor triangle explodes at height 0.005 when falling straight down,
and also 0.055 back along its path when falling at 45° [M2].

### 6.2 The contact

The **contact** (position, normal), unless the state is 3 [X2]:

1. if the rocket is launched: it **sends the explode event** (`ET` 2.1: only on the server side and for a local
   object, with the recorded initiator, else its own id) with this position and this normal; the rocket does not search
   for a normal as a grenade does;
2. it records the contact (position, normal).

### 6.3 The stop step

At its next client update (4.3 step 3), if a contact is recorded and the state is not 3 [X2b]: the engine stops (5.1),
the flight stops (5.2), the state becomes 3, the shell's velocity and angular velocity are set to 0, the contact rule is
removed from its geometries and the shell is put to rest; **p** becomes the recorded contact position; the record is
cleared. From then on the client update runs the explosive part's update (4.3 step 1) and nothing of sections 5 and 6.

### 6.4 The time-out

In states 1 and 2, at every client update whose game clock is past the time-out (4.3 step 6), the contact runs with
**p** and R[2]: a launched rocket that has touched nothing for `force_explode_time` (30 s for the RPG-7's rocket, 10 s
for the others) sends the explode event at its own position, with its third axis as normal, and stops at its next
client update [U1, H1].

### 6.5 The explode event arriving

The rocket hands every event to its explosive part first: event 23 starts the explosion (`ET` 2.2: centred 0.1 above
the position carried, with the initiator carried) [X2c, X2d]. Then, for event 23 in a state other than 3 on a side of
the game that is **not** the server side, a contact at **p** with R[2] is recorded (so a client that did not see the
contact stops the rocket too; **believed** never in single play, where this side is the server side, `ET` 2.1). What
the explosion does is WP-16's and WP-17's.

A hit on a rocket is the plain hit of physical objects; it never sets a rocket off (`ET` 3.2) [X2e].

## 7. Examples

**An RPG-7 rocket.** The player fires `wpn_rpg7` at game clock *T* (`WL` 5): `wpn_rpg7_missile` is handed its launch
transform (along the camera direction), velocity 5 m/s along it, the player's id as initiator, and the time-out
*T* + 30. When event 47 comes back it leaves the weapon: shell activated at the launch transform; owner the player;
then visible, its light on (0.6, 0.5, 0.3, range 15) at **p**, `weapons\rocket_fly` playing looped at **p**, the
engine on with `weapons\rpg_trail_00` placed behind it. Each physics step pushes it (6, 3, 1.33 at *h* = 0.01). With
steady 16 ms frames the engine stops at its 189th engine update (after 3008 ms of frames), with 33 ms frames at the
92nd [M3]: the trail is stopped deferred and the light goes off; it flies on (state 2), the fly sound playing. When one
of its geometries touches a wall, it sends event 23 with the (possibly moved-back) contact position and the wall's
normal, is held still and disabled; at its next client update it stops: the fly sound stops, state 3, **p** at the
contact position. When the event comes back the explosion starts 0.1 above that position, with the player as
initiator.

**A VOG-25** (`wpn_fake_missile`) has no engine, light, effect or sound: from the flight start it is in state 2 and
moves as PH-17 says; it explodes on its first contact other than the shooter and pass-through surfaces, or 10 s
after the hand-over. A VOG-25P or M209 (`wpn_fake_missile1`, `wpn_fake_missile2`) also carries a light of range 8 for
its whole flight.

## 8. Relation to approved and scoping specifications

- `WL` 9 leaves believed that the holder's id handed to the launched object is the one credited with its explosion:
  it is recorded as the explosive part's initiator (4.1) [A1c, H2].
- `PC` 1.4 leaves the callers of the ray mark other than thrown missiles unestablished (PH-17): a rocket's activation
  is one (4.2) [A1b, H3b].
- `weapons-scope` 5 gives WP-13 `jump_height`: no rocket reads it (section 2) [A1, R3].
- `ET` 1 lists the rockets as explosives without the delayed fuse; their triggers are section 6.

## 9. Unestablished and believed

- The meaning of the spatial-type bit cleared at loading (2).
- That a rocket leaving its weapon is never marked (so always gets a shell) (believed, 4.2).
- What asks the rocket's state-0 test (3).
- That the level's network-correction replay never happens in single play, so the engine always pushes (believed,
  5.1).
- That an impulse request along a direction acts for one step, so its size is the impulse (believed, 5.1); how the
  pushes move the rocket (PH-17).
- That the geometry without object data in the moved-back position rule is the level's (believed, 6.1).
- That the client-side contact on event 23 never happens in single play (believed, 6.5).
- When events 47 and 23 come back (`WL` 9, `ET` 9).
- When and how the helicopter fires `helicopter_missile` (needs character AI).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrSound.dll` (through the
  approved sound specifications' checks).
- Data examined: the `system.ltx` tree (the five rocket sections, the launcher ammunition's `fake_grenade_name`, every
  section for `rocket_class`, `fly_particles`, `jump_height`), the archive listing (`sounds\weapons\rocket_fly.ogg`),
  `particles.xr` (the two engine effects).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables of
  virtual functions from run-time type information): the object factory's class for the rocket class ids; the rocket's
  construction, loading, reading, re-initialisation, coming online, going offline, being taken and leaving its parent,
  shell activation, client update, engine start, update, stop and per-step push, lights, effects and sound, the
  contact rule, the contact, the stop step, the event handler; the launch hand-over and the initiator; the shell's and
  element's impulse, velocity, force, torque and gravity requests; the readers of `jump_height`; of `bin\XR_3DA.exe`
  (decompilation, export table): the object's virtual functions, the device clocks, the enabled flag, the object list's
  per-frame update, the level's loaded flag, the effect instance. Constants read from the binaries. No execution or
  debugging; the game was not run.
- The checks in `checks/rockets/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Re-initialisation (2) also clears the rocket's owner, the effect velocity *w*, its engine and fly effect references and the item's mark (`IP` 4.2), which makes a rocket coming online always unmarked; the spec states only the light record.
- Activation (4.2) also, after activating the shell: takes the shell's transform from its first element, makes the rocket the shell's reference object, sets a per-geometry value to 0, and sets two pairs of element parameters to (0, 0) and (1, 1); their meanings are not stated and are left to PH-17 without being named there.
- The engine push's request at a point (5.1 item 2): the point (0, 0, −2) is given in the frame of the model's bone 0 and applied relative to the element's mass centre (the point less the mass-centre offset), the force direction in world axes, as a force of size / *h*; both kinds of request also wake a disabled body and are ignored for an element flagged as not taking forces. Not stated.
