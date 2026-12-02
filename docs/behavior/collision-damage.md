# Collision damage and contact events

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what the physics world's
contacts cause beyond their forces: the **contact events** (sounds, particle effects and surface marks) that contacts
with the level make, with how strong a contact counts and which sound, particle or mark it picks; the **collision
damage** of objects whose model has a `[collision_damage]` section (destroyable physics objects and cars); and the
**collision damage of creatures** hit by objects or by the ground, where it is not already specified (the other
creatures; the part of `object_damage_factor`). It is PH-12 of `docs/behavior/physics-scope.md` (section 3) and the
system home of the contact sounds of `docs/behavior/level-sound-scope.md` S13. Particular objects appear only as worked
examples (section 7).

Builds on (not repeated):

- `docs/behavior/physics-scope.md` (cited as `scope`): terms *body*, *shell*, *step*, *frame*; the configuration keys
  (1.3);
- `docs/behavior/physics-contacts.md` (cited as `contacts`): which pairs are collided, the contact's two geometries,
  its **library normal** (from the second geometry towards the first), the level geometry as a contact's first
  geometry, contact handling and each geometry's own contact callbacks (2.3), the level colliders (3), geometries
  and their elements;
- `docs/behavior/physics-shells.md` (cited as `shells`): elements, geometries and the bones they are made from (2);
- `docs/behavior/player-body-contacts.md` (cited as `pbc`): the player's contact record, its impact speeds (5.1), the
  record's lifetime, cause and handler (5.2 – 5.5), the ground material (5.6);
- `docs/behavior/environment-hits.md` (cited as `env`): the player's damage fraction and fall hit (3), the hit event
  and its fields (2, 3.2);
- `docs/formats/level-cform.md` (cited as `cform`): the game materials, their flags (3.2: **pass-through** 0x80,
  **deadly** 0x10000000), the **impact factor** (factor 1 of chunk 0x1003, 3.1), the level's triangles and their
  material (3.3);
- `docs/formats/material-pairs.md` (cited as `pairs`): the pair of two materials (5) and its lists: collide sounds,
  collide particles, collide marks (2 – 4);
- `docs/behavior/sound-positional.md` (cited as `snd`): creating a sound, **play independently**, **play at position**,
  the play volume (3);
- `docs/behavior/physics-world.md` (cited as `world`): the step and the frame.

Conventions:

- A **strength** is the measure of section 2.1; a **collision energy** that of section 4.1. "Shell geometries" are the
  geometries of shells' elements; "creature shapes" the three level-colliding shapes of a character body (the bottom
  sphere, the torso cylinder, the head sphere: `cform` 5.1), the player's and other creatures' alike.
- A **random item** of a list is item `r mod n` (`n` the list's item count), `r` the engine's shared random number:
  `x ← x × 0x343FD + 0x269EC3` (32-bit), `r = (x >> 16) & 0x7FFF` <!-- spec-lint: constant --> [E1b]. The state `x`
  is shared with every other user of the same generator; its seed is **unestablished** here.
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**; what could not be established is marked **unestablished**; **derived** marks a consequence of
  stated rules.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/collision-damage/` (`python3 checks.py` runs them all).

## 1. Configuration

| Key | Value | Use |
|---|---|---|
| `system.ltx` `[sound]` `snd_collide_min_volume` | 0.1 | contact sound volume (2.3) |
| `system.ltx` `[sound]` `snd_collide_max_volume` | 200 | contact sound volume (2.3) |
| `system.ltx` `[physics]` `object_damage_factor` | 1.2, used squared (1.44) | creatures hit by objects (5.1) |
| `system.ltx` `[collision_damage]` `bonce_damage_factor_for_objects` | 1 | creatures as the other side of a receiver's contact (4.3) |
| creature sections: `ph_crash_speed_min`, `ph_crash_speed_max`, `ph_collision_damage_factor` | table below | creatures' damage fraction (5) |
| model user data `[collision_damage]` | a factor per bone | the receiver (4) |

[D1] `snd_collide_min_volume`, `snd_collide_max_volume` and `object_damage_factor` are read once per level, when the level's client starts spawning, before the
physics world is made; `object_damage_factor` is squared as it is read [K1].

Creature sections with crash speeds (168) [D2]:

| `ph_crash_speed_min` / `max` | Sections |
|---|---|
| 10 / 30 | 130: the stalkers (94) and the monster kinds flesh, dog, boar, zombie, burer, poltergeist, tushkan, chimera, fracture, cat, rat |
| 100 / 300 | 27: snork, controller, pseudodog, giant, psy dogs |
| 100 / 200 | 6: bloodsuckers |
| 16 / 30 | 2: `m_crow`, `m_izgoy` |
| 8 / 16 | `m_trader` |
| 14 / 30 | `actor` |
| 16 / 20 | `mp_actor` |

`ph_collision_damage_factor` is 0.1 in 163 of them, 1.0 in `[actor]`, absent in 4 [D2]. Loading a creature: both crash
speeds are required; `ph_collision_damage_factor` is optional, 1 when absent; a value above 1 is a fatal error
("ph_collision_damage_factor >1.") [C2]. No section has a key `bonce_damage_factor` [D2b].

## 2. Contact events with the level

### 2.1 When and with what

Contact events come only from contacts with the level's static mesh. Each geometry may carry a **triangle routine**
(`contacts` 3.4's triangle callback); the level colliders call it while they make contacts, before the contacts are
handled (`contacts` 2.3), so a contact that handling drops later (for example a pass-through one) still makes events
[T3]:

- a box or a cylinder: once per triangle that gave contacts, with that triangle and a contact made from it
  (**believed**: the first);
- a sphere: for each contact it makes with a triangle, with that triangle and that contact.

Which routine a geometry carries [T1, T1b, T2, T2b]:

- **shell geometries**: the **shell routine**, which every element starts with and gives each geometry built for it;
- **creature shapes**: the **creature routine**, given to the bottom sphere, torso cylinder and head sphere when a
  character body is made (the player's and other creatures'); the outer sphere carries none (it does not meet the
  level, `cform` 5.1);
- set otherwise: a rocket's shell and the shell of one artefact kind (the kind whose activation sets it; which
  artefact sections: **unestablished**) carry none; a living helicopter's shell carries a routine that does nothing, and
  the helicopter's death gives its shell the shell routine back (PH-21).

Both routines then do the same, with different thresholds (2.2 – 2.5). For the contact:

1. The **body**: the body of the contact's first geometry, or, if it has none, of its second (the level's geometry has
   no body, so this is the moving geometry's body) [E1].
2. The **strength** `s = √m × |n · v|`: `m` the body's mass, `n` the contact's normal, `v` the velocity of the body at
   the contact point (linear and angular together) [E1].
3. The squared distance `d²` from the contact point to the camera [E1].
4. The **pair** of the triangle's material and the geometry's material (`pairs` 5). Without a pair nothing happens
   [E1].

Then, independently: the mark (2.2), the sound (2.3, or 2.4 for a pass-through triangle) and the particles (2.5).
Contacts between two objects make no event: no other code looks up a pair's collide lists (the pair is otherwise
used only by footsteps, particle collisions and bullets) [E7].

| | Shell routine | Creature routine |
|---|---|---|
| mark: `s` above | 30 | 100 |
| sound: `s` above | 10 | 20 |
| particles: `s` above | 15 | 60 |
| sound and particles: `d²` below | 4,900 (70 m) | 4,900 (70 m) |

[K2] Every comparison is strict.

### 2.2 Mark

If `s` is above the mark threshold and the pair's **collide mark** list is not empty (at any distance): a random mark
of the list is **queued** (2.6) together with the triangle and the contact point. When it runs, the mark is handed to
the renderer as a surface mark at that point on that triangle with size 0.09 [E2]. How the renderer places and draws it
is **unestablished** here (no approved specification of surface marks).

### 2.3 Sound

If `d²` < 4,900, the triangle's material is not pass-through, `s` is above the sound threshold `t` and the pair's
**collide sound** list is not empty: a random sound of the list is played at once, **independently** (`snd` 3.2: a new
emitter attached to no sound), 3D, not looped, without delay, at the contact point, with the play volume [E3, E3b]

    volume = min + (max − min) × s / (√10000 × 150 − t)

with `min` = `snd_collide_min_volume` (0.1), `max` = `snd_collide_max_volume` (200): `0.1 + 199.9 × s / 14,990` for the
shell routine, `0.1 + 199.9 × s / 14,980` for the creature routine. Frequency and range are not set (the file's). The
volume has no upper limit; it reaches `max` at `s` = 15,000 (**derived**). **Disputed in review:** by the formula
above it reaches `max` at `s` = 15,000 − `t`: 14,990 for the shell routine, 14,980 for the creature routine. How a play volume above 1 sounds is `snd`'s.

### 2.4 Pass-through triangles

If `d²` < 4,900, the triangle's material is pass-through and the pair's collide sound list is not empty (any `s`): the
object the geometry belongs to is asked for its **contact-sound holder** (a sound slot and an owner object of its own)
[E4]. If it has one, the holder's sound has no emitter (`snd` 3.2), and the speed its owner reports is above 0.1 m/s (squared above
0.01; **believed**: its linear speed): the holder's sound becomes a random sound of the list (`snd` 3.1, effects
category, the file's AI type) and plays **at position** (`snd` 3.2) at the contact point, owned by the holder's owner,
3D, not looped, without delay, at the play volume a new emitter has [E4, E3b]. Physics objects, destroyable,
breakable and skeleton objects, hanging lamps, crows, cars, helicopters and plain physic items have no holder; the
player and stalkers answer one of their own (what it is: **unestablished**); monsters' and other items' answers are
**unestablished** [E4b].

### 2.5 Particles

If `d²` < 4,900, `s` is above the particle threshold and the pair's **collide particle** list is not empty: a random
name of the list is queued (2.6) with a copy of the contact; its normal is reversed when the body of step 1 was the
second geometry's. When it runs, a particle effect of that name, removed when it has finished, is placed at the contact
point with the (possibly reversed) normal as its direction, and played [E5]. For a contact with the level (level first,
moving geometry second) the direction is therefore the reverse of the library normal (**derived**).

### 2.6 The queue

Marks and particles are not made inside the step: each is appended to a list of the level with a run-once condition;
the level's frame update runs the list, so each queued call runs once, at the level's next frame update, and is
removed [E6]. Sounds (2.3, 2.4) start inside the step.

## 3. Strength examples

(**Derived** from 2.1 – 2.3 [N1].) A 10 kg shell element meeting the level straight on: a sound above 3.162 m/s,
particles above 4.743 m/s, a mark above 9.487 m/s; at 5 m/s `s` = 15.81 and the volume 0.311. The player (80 kg)
landing: a sound above 2.236 m/s, particles above 6.708 m/s, a mark above 11.18 m/s; at 5 m/s the volume is 0.697.

## 4. Objects damaged by collisions (the receiver)

### 4.1 Collision energy

For a contact with normal `n` (the library normal), `v₁`, `v₂` the linear velocities and `m₁`, `m₂` the masses of the
bodies of its first and second geometry, `a = n · v₁`, `b = n · v₂` [R4]:

- both geometries have bodies: `E = 0` when `a > b` (the bodies separate along `n`); otherwise
  `E = ½·m₁·a² + ½·m₂·b² − ½·(m₁ + m₂)·c²`, `c = (m₁·a + m₂·b) / (m₁ + m₂)` (equal to `½·m₁·m₂·(b − a)² / (m₁ + m₂)`,
  **derived**);
- only the first has a body: `E = ½·m₁·max(−a, 0)²`;
- only the second has a body: `E = ½·m₂·max(b, 0)²`.

The same one-body energy is what breakable objects compare with their collision threshold (PH-14) [R7].

### 4.2 Who has a receiver

A **receiver** is set up by [R1]:

- a destroyable physics object (`P_DSTRBL`) at its spawn, after its model's `[destroyed]` and `[immunities]` are read
  and before `[sound]` and `[particles]` (PH-14);
- a car, when it is initialised (PH-21).

Physics objects of other kinds, items and the rest have none, whatever their model's user data holds. In the data, 38
model files have `[collision_damage]` (11 of them vehicles); the all.spawn records using them are 907 `P_DSTRBL`, 6
`SCRPTCAR`, 10 `O_PHYS_S` and 53 `II_BOTTL`, so only the first two get receivers (**derived**) [D3, D3b]. The factors
range from 0 to 5: e.g. `box_wood_01` `link` 0.004, the wood fences `link` 5.0, `bottle_bar_stakan` `link` 0.5,
vehicles 0.00001 – 0.001 [D3].

**Set-up.** If the model's user data has `[collision_damage]`, each of its keys names a bone of the model and its value
(read as a decimal number) is that bone's **factor** [R2]:

- a name the model lacks is a fatal error ("Wrong bone name"); a bone named twice is a fatal error ("duplicate bone!");
- the first geometry made from that bone (the shell's elements in order, each element's geometries in order: `shells`
  2) gets the receiver's contact callback added after its own contact callbacks (`contacts` 2.3, item 3); a bone with no
  geometry gets none, silently.

### 4.3 A contact

The callback runs in contact handling (`contacts` 2.3, item 3), for the geometry that carries it (**own**) and the other
geometry of the contact (**other**), with the contact's two materials as handling found them (a level contact: its
triangle's) [R3]:

1. Nothing when either material is pass-through.
2. `f_own`, `f_other`: the impact factors of the own and other material; but when the other geometry is a creature's
   character body and the creature has its ragdoll values (every creature section with the ragdoll keys of `scope` 1.3),
   `f_other` is the creature's `bonce_damage_factor_for_objects`, read from its own section if that section has a key
   `bonce_damage_factor`, else from `[collision_damage]` (so 1 for every creature in the data, whose own materials have
   impact factor 0) [R3, R6, D2b, D4]. **Disputed in review:** "1 for every creature in the data" is unbacked:
   the ragdoll values are read when the player, a stalker or a monster is loaded; whether the trader (and any other
   creature kind) has them is **unestablished**, and one without them gives its own material's impact factor.
3. Nothing when `|f_own + f_other| < 10⁻⁷`.
4. `E` of 4.1 for the contact; `P = E × f_other / (f_own + f_other)`.
5. The factor `k` of the own geometry's bone (4.2). If `k × P ≥ 5`, a **hit** is sent [R5].

### 4.4 The hit

A hit event (`env` 2: event 5, delivered through the game's messages) to the receiver's object itself [R5]:

| Field | Value |
|---|---|
| power | `k × P` |
| type | 2 (`strike`) |
| bone | the own geometry's bone |
| direction | the contact's library normal |
| position | the contact point minus the own geometry's position (world axes, not rotated) |
| impulse | 0 |
| armour piercing | 0 |
| hitter | the object itself |
| weapon | the other geometry's object's id; 0xFFFF when it has none (the level) |

One hit per contact per step whose power reaches 5 (**derived**). What the hit does to a destroyable object is PH-14's;
to a car, PH-21's.

## 5. Creatures hit by objects and the ground

### 5.1 The impact by energy

`pbc` 5.1's impact by energy is recorded by the contact callbacks of the player's body and of every other creature's
body alike [C1b]. Its energy is, as read from the program [C1]:

    W = ½·K·m₁·a² + ½·D·m₂·b² − ½·(m₁·a + m₂·b)² / (m₁ + m₂)

with `K` the square of the creature's `ph_collision_damage_factor` (`pbc` 5.1) and `D` the square of
`object_damage_factor` (1.44). The rest of `pbc` 5.1 – 5.3 stands (the speed `√(2W / m₁)` × the other material's
impact factor). With `K` = 0.01 (the 163 sections with 0.1) a creature's own motion contributes almost nothing; with
the other body at rest, `D` plays no part (**derived**).

### 5.2 Other creatures' damage

The player's damage fraction and fall hit are `env` 3. Other creatures (stalkers and monsters, whose movement is driven
by their path movement; AI needed) [C3, C3b, C4]:

1. In each of their movement updates the contact speed `v` is the kept impact (`pbc` 5.3, read and cleared), and the
   damage fraction is `f = (v − min) / (max − min)` when `v > min`, else 0 (`min`, `max` the creature's crash speeds).
   There is no deadly-ground term and no handler (both are the player's only).
2. Then, if the creature is alive (**believed**: the value tested is its health, above 0) and `|f| ≥ 10⁻⁵`, a hit is
   made at once and handed directly to the creature's own hit handling (no event): power `f`; direction and position
   as `pbc` 5.4 (the recorded normal × sign, the recorded point); bone by the same bone query as the player's (`pbc` 5.4); hitter the record's cause (`pbc` 5.4);
   impulse 0; armour piercing 0; type 4 (`radiation`) when the last ground material is deadly, else 2 (`strike`) in
   single play.

What a hit does to a creature is for the specifications of creatures' health (none approved for other creatures).

## 6. Corrections to approved specifications

- `pbc` 5.1: the energy's second term carries `object_damage_factor` squared (1.44): `½·D·m₂·b²`, not `½·m₂·b²`
  (5.1 above). The example of `pbc` 5.1 (the other body at rest) is unchanged; a 10 kg body at 10 m/s into the
  resting player gives `W` = 664.4 and the speed 4.076 × factor, not 3.333 × factor [C1, N1d].
- `level-sound-scope` S13: contacts between two objects play no collide sound (2.1); the player's body plays them
  through the creature routine (2.1 – 2.3).

## 7. Worked examples

(**Derived** [N1, D3, D4].)

- **A wooden box** (`P_DSTRBL`, model `physics\box\box_wood_01`: one bone `link`, material `objects\concrete_box`, impact
  factor 1, receiver factor 0.004) whose body of mass 50 kg lands at 10 m/s straight onto asphalt (impact factor 1):
  `E` = 2,500, `P` = 1,250, power 5: one strike hit. Onto earth (0.8): `P` = 1,111, power 4.44: none. The same landing
  plays a contact sound (`s` = 70.7, volume 1.04), particles within 70 m and a mark, from the pair of
  `objects\concrete_box` and the ground's material, if their lists are not empty.
- **A wood fence** (factor 5): power 5 is already reached when `m·v²` = 4 against a material of equal impact factor.

## 8. Unestablished and believed

- The seed of the shared random generator (conventions).
- Which contact a box or cylinder passes to the triangle routine (believed: the first of the triangle's) (2.1).
- Which artefact kind's shell carries no triangle routine (2.1).
- How the renderer places and draws a surface mark (2.2).
- The contact-sound holder of the player and stalkers, and whether monsters and items have one; that the owner's
  reported speed is its linear speed (2.4).

## 9. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binaries `bin\xrGame.dll`, `bin\xrSound.dll`.
- Data examined: the configuration tree from `config\system.ltx` (`[physics]`, `[sound]`, `[collision_damage]`, every
  creature section), the user data of every model file (with its includes), `gamemtl.xr` (every material's flags and
  factors), `spawns\all.spawn` (the records' classes and models, read with `sav.md` 7.4), the model
  `meshes\physics\box\box_wood_01.ogf`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of the
  reading of the collision constants, the triangle routines of shells and creatures (who carries them, their setters,
  the level colliders that call them), the strength, distance and pair, the mark, sound and particle effects and their
  queue, the pass-through sound, every lookup of a material pair, the collision-damage receiver (set-up, contact
  callback, collision energy, hit), the creatures' ragdoll values used by it, the creatures' impact by energy, their
  loading of the crash speeds and damage factor, the other creatures' movement update and collision hit; the sound
  library's play entries (from the sound specification's evidence); constants read from the binary. No execution or
  debugging; the game was not run. The checks in `checks/collision-damage/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Section 6 leaves `pbc` 5.1's closed form `|a − b|·√(m₂ / (m₁ + m₂))` × factor uncorrected: with
  `object_damage_factor` it holds only while the other body's `b` is 0.
