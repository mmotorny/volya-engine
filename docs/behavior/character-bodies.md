# Character bodies of others

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the collision body of a living
stalker or monster: the configuration it is made from (`ph_box0_size` … `ph_box1_center`, `ph_mass`, the crash speeds,
`actor_restrictor`, `ph_collision_damage_factor`), when it exists, how a walking creature is moved by it, its contacts
with the player and with objects, its spacing type, and the query by which monsters gather objects for telekinesis
(`[ph_heavy]`). It is PH-22 of `docs/behavior/physics-scope.md` (section 3). It builds on PH-8 and settles the points
PH-8 left to it (section 8). Particular creatures appear only as worked examples (section 9).

Builds on (not repeated):

- `docs/behavior/player-body-contacts.md` (cited as `pbc`): one creation routine makes the player's body and every
  other creature's body (1.1), the three kinds of a creature's physics (player, stalkers, monsters), the player's three
  further cylinders, the spacing types and the kind-0 rule (3.5), the contact rules (2), the callbacks a contact
  passes through (1.3), other creatures' callbacks (3.4), the contact record and its impact speeds (5);
- `docs/formats/level-cform.md` (cited as `cform`): the four shapes made from a box (5.1), the contact rules (5.4), the
  ground and obstacle contacts and the drive (6.2), step assistance (6.3), the airborne rules (6.4);
- `docs/behavior/player-movement.md` (cited as `movement`): the body's step: the stored acceleration `a_k`, the speed
  limit, the drive, side and down forces, the speed cap and the drag (6.1 – 6.3), the jump (6.6);
- `docs/behavior/stalker-movement.md` (cited as `walk`): walking along the detail path (6.1), the speed *v*;
- `docs/behavior/physics-contacts.md` (cited as `contacts`), `docs/behavior/physics-world.md` (cited as `world`):
  collision passes, merged groups, the step and the list of active objects;
- `docs/behavior/physics-scope.md` (cited as `scope`; terms *body*, *shell*, *step*);
- not approved, cited by name: collision damage PH-12 (`collision-damage.md`: what a creature's crash speeds and kept
  impact cause), ragdolls PH-15 (the death shell).

Conventions:

- A **creature** is a stalker (class id `AI_STL_S`) or a monster (class ids `SM_BLOOD`, `SM_BOARW`, `SM_BURER`,
  `SM_CAT_S`, `SM_CHIMS`, `SM_CONTR`, `SM_DOG_F`, `SM_DOG_P`, `SM_DOG_S`, `SM_FLESH`, `SM_GIANT`, `SM_IZLOM`,
  `SM_POLTR`, `SM_P_DOG`, `SM_SNORK`, `SM_TUSHK`, `SM_ZOMBI`); the player is not one. Its **body** is its character
  body (`pbc` 1.1); "its section" is the creature's configuration section.
- `E` is the full extents of a box: twice its `ph_boxN_size`; `r = 0.5 × min(E.x, E.z)` (`cform` 5.1). `h` is the
  physics step (0.01 s, `cform` 6.1). Positions of a creature are of its feet; the body centre is `r` above them
  (`cform` 5.1).
- A body is **active** when it exists and is switched on (`world`: the library's enabled state).
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**; what could not be established is marked **unestablished**; **derived** marks a consequence of
  stated rules.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/character-bodies/` (`python3 -I checks.py` runs them all).

## 1. Configuration

### 1.1 What is read

When a creature's section is loaded (stalkers and monsters alike, the same routine) [C1, C2]:

- `ph_box1_center`, `ph_box1_size`, then `ph_box0_center`, `ph_box0_size` (each three numbers, all required): box `N`
  spans `center ± size`; each read also makes that box the current one, so after loading the current box is box 0;
  `ph_box2_*` is read only for the player [C1, C2];
- `ph_crash_speed_min`, `ph_crash_speed_max`, `ph_mass` (required);
- `actor_restrictor`, when the key exists: the body's spacing type and requested spacing type become the token's
  value, `actor` 4, `medium_monster` 2, `stalker` 0, `none` 3 (`pbc` 3.5);
- `ph_collision_damage_factor`, optional (1 when absent); above 1 it is a fatal error.

The mass is handed to the body at once and kept for its making (2.1). The crash speeds and the damage factor are
PH-12's (the kept impact and the damage fraction of section 3.4) [C1].

The trader (`AI_TRD_S`) and the crow (`AI_CROW`) are not creatures in this sense: their objects have no character
body, so their sections' `ph_box*` and `ph_mass` are not read for one [C3].

### 1.2 Values in the data

Every creature section has `ph_box0_size` … `ph_box1_center` and `ph_mass`; values by class id (sections counted
with their inherited keys) [D1]:

| Class id (sections) | `ph_box0_size` | `ph_box1_size` | `ph_mass` | `actor_restrictor` | `r` | Spacing type |
|---|---|---|---|---|---|---|
| `AI_STL_S` (94) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 80 | — | 0.35 | 0 |
| `SM_BLOOD` (6) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 150 | — | 0.35 | 3 |
| `SM_BOARW` (4) | 0.55, 0.6, 0.55 | 0.55, 0.6, 0.55 | 250 | `medium_monster` | 0.55 | 2 |
| `SM_BURER` (6) | 0.35, 0.7, 0.35 | 0.35, 0.6, 0.35 | 70 | `medium_monster` | 0.35 | 2 |
| `SM_CAT_S` (1) | 0.30, 0.3, 0.30 | 0.30, 0.3, 0.30 | 50 | — | 0.30 | 3 |
| `SM_CHIMS` (1) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 220 | — | 0.35 | 3 |
| `SM_CONTR` (6) | 0.45, 0.9, 0.45 | 0.45, 0.6, 0.45 | 90 | — | 0.45 | 3 |
| `SM_DOG_F` (1), `SM_DOG_P` (2), `SM_P_DOG` (5) | 0.50, 0.4, 0.50 | 0.50, 0.4, 0.50 | 75 | — | 0.50 | 3 |
| `SM_DOG_S` (4) | 0.35, 0.4, 0.35 | 0.35, 0.4, 0.35 | 40 | `medium_monster` | 0.35 | 2 |
| `SM_FLESH` (4) | 0.55, 0.9, 0.55 | 0.40, 0.6, 0.40 | 200 | — | 0.55 | 3 |
| `SM_GIANT` (4) | 0.6, 0.9, 0.6 | 0.40, 0.6, 0.40 | 1500 | — | 0.6 | 3 |
| `SM_IZLOM` (1) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 170 | — | 0.35 | 3 |
| `SM_POLTR` (6) | 0.50, 0.4, 0.50 | 0.50, 0.4, 0.50 | 80 | — | 0.50 | 3 |
| `SM_SNORK` (9) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 90 | — | 0.35 | 3 |
| `SM_TUSHK` (3) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 20 | — | 0.35 | 3 |
| `SM_ZOMBI` (5) | 0.35, 0.9, 0.35 | 0.40, 0.6, 0.40 | 80 | — | 0.35 | 3 |

`r` is from box 0, the box the body is made with (2.1); the spacing type is 0 for stalkers and 3 for monsters unless
`actor_restrictor` sets it (`pbc` 3.5) (**derived**). Box 1 is loaded but no use of it for these bodies was found
(**unestablished**).

## 2. When the body exists

### 2.1 Making it

When a creature comes online (its spawn), its body is made if the creature is alive (health above 0), is not attached
to a parent object (**believed**: the tested field is the parent) and has no body yet [M1]:

- made with the current box (box 0 after loading: `E = 2 × ph_box0_size`), in the creature's physics kind (stalker or
  monster, `pbc` 1.1), so with the four shapes of `cform` 5.1 for `r` and `E.y`, on one body of mass `ph_mass`
  [M1, M2];
- given the material the movement holds (which one is **unestablished**) and the damage factor squared (`pbc` 5.1's
  `K`), and placed with its feet at the creature's position [M1];
- then switched on and placed at the creature's position again [M1].

The player's three cylinders are not made for it (`pbc` 1.1). The body is never rotated (the rotation reset of
`cform` 5.1 is the common step of every character body) [W5].

### 2.2 Removing and remaking it

The body is destroyed [M3]:

- when the creature dies: its update finds health at or below 0 and, unless a further condition holds
  (**unestablished**), hands over to the death shell (PH-15) and destroys the body;
- when a stalker is set wounded by the scripts (`wounded(true)`); setting it not wounded while alive makes it again;
- when the creature is attached to a parent object; made again when it becomes independent, if it had a body before
  (**believed**: these two events are attaching and detaching);
- while a poltergeist is in its hidden state (on entering it; made again on leaving it, at the position kept for it);
- when the creature goes offline (its object is destroyed).

## 3. Moving a walking creature

### 3.1 Which creatures

The walking step of `walk` 6.1 is that of stalkers and of every monster that walks a path; the poltergeist replaces it
by its own while hidden [W6]. Its step 3 ("the body moves it") is this section.

### 3.2 The step

With the new position `p'` the walking step computed (`walk` 6.1, steps 1 – 3) and its velocity `u` (the unit
direction with the vertical part limited, times *v*): if the creature has no body (2.2), the step ends at once and
the creature does not move; otherwise [W1]:

1. The objects within **2 m** of `p'` are gathered by the engine's query of nearest objects (the creature itself
   excluded), within **2.5 m** when the body is active or a push is pending (3.5) [W1]. How that query measures the
   distance to an object is **unestablished** here.
   **Disputed in review:** the query's centre is not `p'`: it is the creature's position at the start of the step,
   or, when the step passes path points, the last path point it passes; `p'` is reached from that centre by the
   remaining part of the step's distance after the query.
2. **No object near**: the body is placed at `p'` (feet) and switched off; the creature's position is `p'`; the step is
   marked "placed" [W1, W4b].
3. **Objects near**: unless the body is active and either a jump is requested or in progress or its gravity is off
   (by the scripts), the body's velocity is set to `u`. Then the body **tries** the move (3.3). If the try succeeds
   and no push is pending, the step is "placed" [W1a]. Otherwise the body is **driven** along the path (3.4) and the
   collision hit of PH-12 may follow [W1, W2].
4. The creature's position becomes the body's (its feet) [W1].

### 3.3 The try

The try moves the body from its position `q` toward `p'` as a sequence of physics steps of the body alone [W2, W3]:

- it fails at once if the body does not exist, its gravity is off (switched off by the scripts), a jump is requested
  or in progress, or a collision pass of the body alone (below) would now join another body to it; it succeeds at
  once if `|p' − q|` or the frame time is practically 0 (within 10⁻⁷);
- the distance `L = |p' − q|` is cut into `n = floor(L / r)` sub-moves of length `r`; when `n` exceeds 15, into 15 of
  length `L / 15`; a last sub-move covers the rest;
- the body's gravity is switched off; for each sub-move its velocity is set to (sub-move length / `h`) along
  `p' − q`, it is switched on and stepped alone: its collision pass with the other physics objects whose boxes overlap
  its own (`contacts` 1.1, with the collision filter) is made, and the step is taken only if no other body joined its
  group; if another body joined, the velocity in force before the try is restored and the sub-moves stop; the last
  sub-move is always tried, and the try succeeds exactly when it ends with no other body joined;
- afterwards the gravity setting and the velocity in force before the try are restored, the creature's position is
  the body's, and the velocity the body reports is its displacement divided by the frame time; on success the body is
  switched off (and the step is "placed").

Contacts with the level do not make a try fail (they join no other body) (**derived**); how the step alone treats the
level geometry is `contacts`' and the common step's (**believed**: as in the world step).

### 3.4 The drive

When the try fails, the body is driven by the common step of character bodies (`movement` 6.1 – 6.3, `cform` 5.4,
6.2 – 6.4) with these inputs, set each frame [W4]:

- **speed limit** `v_max` = *v* (the walking speed), not `0.1 × |a|`;
- **acceleration** `a_k` = the horizontal unit direction (y = 0) toward the path, accepted without the player's filter
  of `movement` 6.1 (every value replaces `a_k`); a non-zero direction switches the body on [W4, W4c];
- the direction: when the previous step was "placed", toward the next point of the path from the current point (the
  last point: from the body's feet), horizontally; otherwise toward a travel point on the path found by a search from
  the body's feet (its rule is **unestablished**); with no path points, 0 and *v* = 0 [W4].

So the driven body accelerates at the drive of `movement` 6.2 (25 m/s² on flat ground at traction 1) up to *v* and
slides along walls with friction 0, like the player's (**derived**). Then the movement keeps, for the creature, the
body's reported velocity, its speed, its environment (2 while airborne; else 1 in either of two movement states
of the body, **believed** to be climbing; else 0), the kept impact speed and the damage fraction of PH-12; "placed" is
cleared [W4].

### 3.5 A pending push

A push pending on the creature's movement (from hits' impulses; which hits, PH-9) is used by the next drive: the speed
becomes `0.1 × |10·v·d + P|` and the direction that vector's (`d` the drive direction, `P` the push), the push is
handed to the body and cleared [W4d]. While a push is pending the gather radius is 2.5 m and the try's success does
not count (3.2).

### 3.6 A creature standing

When the walking step does not move the creature (movement disabled, no path, the path finished or not up to date,
or speed 0), its reported speed is 0 and, if the body is active or a push is pending, the body is driven (3.4) with
speed 0: with no path points, or on a path of two or more points when the previous step was not "placed", the
direction is 0 too, and the body stops by its contacts' friction; otherwise the direction is toward the path with a
speed limit of 0, and on the ground its velocity is set to 0 after each step (`movement` 6.3) (**derived**); its
position is then the body's [W1b, W4].
**Disputed in review:** on a path of exactly one point when the previous step was not "placed", the direction is 0
as well (not toward the path), with a speed limit of 0.

## 4. Contacts

### 4.1 The rules

A creature's body meets the level, shells, ladders and other character bodies like the player's: its four shapes
(`cform` 5.1; the outer sphere does not meet the level), the contact rules of `pbc` 2 with its own values (`r`, mass,
material) [K1]. Its object callback then (`pbc` 3.4) [K1, K2]:

- sets the contact's friction to 0 while the body is **moving** (`|a_k| > 0.1`, which holds whenever it is driven
  along a path), **airborne** (`cform` 6.4: set by the departure rule and by a jump) or a **jump is in progress** (from
  the step that applies a requested jump until the jump ends); these are the two further states of `pbc` 3.4;
- when both geometries belong to character bodies, sets its touch flag and clears its obstacle contact for the step.

The impact by energy and by velocity are recorded for it as for the player (`pbc` 5.1 – 5.3), with its own mass and
damage factor; their use is PH-12's.

### 4.2 With the player

`pbc` 3.4 and 3.5 hold. With the values of 1.2 (**derived**):

- every stalker (spacing type 0, `r` = 0.35, below 1.5 × 0.55 = 0.825) whose shape reaches the player's kind-0
  cylinder is switched to type 1 and then held at the kind-1 cylinder's radius (0.55 m from the player's axis), the
  capped joint pushing only the player (`pbc` 3.5);
- monsters of type 2 (boars, burers, dogs `SM_DOG_S`) meet only the kind-2 cylinder (radius 0.1 about the player's
  axis), as an ordinary contact joining both bodies; monsters of type 3 meet the cylinders only as "blocked" sources.

### 4.3 The spacing type over time

- A stalker's type, once 1, returns to 0 only by the kind-0 rule's second branch, which requires its body radius
  field above 0.825; that field is the body radius (0.35) [S1, S3]. So a stalker stays type 1 until its section is
  loaded again (**derived**; that remaking the body leaves the type as it is: [S3]).
- The requested type is applied to the type by one routine only, which sets the type to the requested one and keeps
  it only if a test of the two bodies' contacts passes (else the request is reset to the old type; the test's detail is
  **unestablished**); it is run only from a loop of the player's update over a list whose count is never set above 0
  [S3]. So in play the requested type has no effect (**believed**: no other writer of the count exists).
- The mark the cylinder test gives the other creature (`pbc` 3.5) is cleared at each step of its body and read by
  nothing [S2].

## 5. The telekinesis query

Burers and poltergeists gather objects for telekinesis by one query each, run around three centres and merged without
repeats [T1, T2]:

- burer: around the burer's enemy (**believed**: the tested object is its enemy), around the burer, and at the
  midpoint between them; radius `Tele_Find_Radius`, mass bounds `Tele_Object_Min_Mass`, `Tele_Object_Max_Mass` of its
  section (required);
- poltergeist: around the player, around the poltergeist and at the midpoint between them; radius, minimum and maximum
  mass from the same keys, 10, 40 and 500 when absent.

An object found by the engine's query of nearest objects within the radius of a centre is taken when all hold
[T1, T2, T4]:

1. it has a physics shell and the shell is active;
2. it is not a creature (stalkers and monsters are skipped);
3. its custom data has no section `[ph_heavy]` (an object without custom data passes);
4. its shell's mass (the sum of its elements' masses) is within the two bounds (inclusive);
5. it is not the monster itself and not already in the monster's telekinesis list (**believed**: the objects it
   holds);
6. the first element of its shell is under gravity;
7. for the poltergeist only: it is visible to the player: a ray from the object's centre toward the player's centre
   (as long as their distance, the object itself ignored) first hits the player; if not, one retry after a further
   preparation whose effect is **unestablished**.

Values [D2]:

| Sections | `Tele_Find_Radius` | min mass | max mass |
|---|---|---|---|
| `burer_arena` | 15 | 30 | 2000 |
| the other 5 burer sections | 7 | 30 | 1000 |
| `m_poltergeist_normal_tele` | 10 | 40 | 500 |
| `m_poltergeist_tele_outdoor` | 12 | 40 | 500 |
| the other 4 poltergeist sections | (10) | (40) | (500) |

`[ph_heavy]` is in the custom data of 4 records of `spawns\all.spawn`: `fire_vedro` and `freezer` on `l04u_labx18`,
`fire_vedro_0000` and `fire_vedro_0001` on `l10u_bunker`, all physics objects [D3]. What the monsters then do with the
objects (lifting, holding, throwing: the other `Tele_*` keys) is not part of this specification (`scope`, its gaps).

## 6. Dependencies outside this specification

- The travel-point search of the drive (3.4); the distance measure of the nearest-object query (3.2).
- Which hits leave a push pending and how the body takes it (3.5; PH-9).
- What the crash speeds and kept impact cause (PH-12); the death shell (PH-15).

## 7. Verification facts

- Stalker body (box 0 of the 94 stalker sections): `E` = (0.7, 1.8, 0.7), `r` = 0.35, so the shapes of
  `cform` 5.2's box-0 row: bottom sphere 0 … 0.7 m, torso cylinder 0.204898 … 1.401633 m, head sphere centre
  1.45 m, outer sphere radius 0.7 centred 1.225 m above the feet; mass 80 kg [N1].
- A try over `L` = 0.03 m (a stalker walking at 1.8 m/s in a 1/60 s frame) with `r` = 0.35: `n` = 0, one sub-move of
  0.03 m at 3 m/s for one step [N1].
- A try over 6 m (a 0.1 s frame at 60 m/s, not reached in play) is cut into 15 sub-moves of 0.4 m (`n` = 17 > 15)
  and a last one of 0 m [N1].

## 8. Settlements

- `pbc` 3.4: the two further states in which another creature's callback zeroes the friction are airborne and jump
  in progress (4.1).
- `pbc` 3.5 and its review note: a stalker's body radius is 0.35, below 0.825, so the switch to type 1 holds (4.2);
  the other creature's mark is read by nothing (4.3); how the requested type becomes the type (4.3).
- `walk` 6.1 step 3: "the body moves it, considering objects within 2 m (2.5 m when active)" is section 3; the review
  note on its step 2 ("unless the stalker's body is active in a state in which it keeps moving"): the state is a jump
  requested or in progress, or the body's gravity switched off, the same test as 3.2, item 3 [W1a].

## 9. Worked example: novices at the Rookie Village campfire

A novice stalker of `l01_escape` walking to its seat (`walk` 7) at 1.8 m/s (**derived**):

- its body is made when it comes online: `r` = 0.35, mass 80 kg, the shapes of section 7;
- each frame, with nothing within 2 m of its next position (2.5 m while its body is active), it is placed there and
  its body switched off; next to the campfire's other novices, the player or physics objects it tries the move as
  section 3.3, and if another body joins it, it is driven at up to 1.8 m/s along the path, sliding along the obstacle with friction 0;
  **Disputed in review:** the 2 m (2.5 m) are measured from the query centre of 3.2, item 1 (its position at the
  start of the step or the last path point the step passes), not from its next position;
- when one of its shapes reaches the player's kind-0 cylinder (radius 0.55 about the player's axis, 0.35 to 2.15 m
  above the player's feet), it is switched to type 1, after which the player's kind-1 cylinder holds the player away
  from it (`pbc` 3.5).

## 10. Unestablished and believed

- Any use of box 1 for these bodies (1.2).
- That the field tested at making is the parent; that the attach events are attaching and detaching (2.1, 2.2).
- The distance measure of the nearest-object query (3.2); how the step alone treats the level geometry (3.3).
- Which material the body is given (2.1); the further condition at death (2.2); that environment 1 is climbing (3.4).
- The travel-point search (3.4); which hits leave a push pending (3.5).
- That no writer raises the count of the player's list; the fit test of the type routine (4.3).
- That the burer's centre is its enemy; that the monster's list holds its telekinesis objects (5).
- The poltergeist's retry before its visibility test (5).

## 11. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binary `bin\xrGame.dll`.
- Data examined: the configuration tree from `config\system.ltx` (every creature section, the burer and poltergeist
  sections' `Tele_*` keys), `spawns\all.spawn` (every record's custom data), the class registrations of the scripts.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of the
  creatures' section loading, the making, switching and destroying of their bodies and its callers, the walking step
  and its object gathering, the try of a move and the step of one object alone, the drive along a path and the pending
  push, the common character step's flags, the other creatures' contact callback, the spacing type routines and their
  callers, the burer's and poltergeist's telekinesis gathering and key loading, the shell and element queries they
  use; type information of the binary's classes; constants read from the binary. No execution or debugging; the game
  was not run. The checks in `checks/character-bodies/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The walking step (3.2) does nothing when the frame time is below 10⁻⁵ s; and when, after passing path points, the
  distance to the next point is below 0.001 m at the path's end, the creature is put on the last point passed, the
  path is marked at its last point and the reported speed is 0, without the body being placed, tried or driven.
- After the walking step (3.2) the reported speed is the mean of *v* and the path distance the step planned divided
  by the frame time; then, when the path is at its last point and the test of 3.2, item 3 (body active and a jump
  requested or in progress or gravity off) does not hold, the kept velocity and the body's velocity are set to 0
  and the reported speed to 0.
