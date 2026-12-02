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
- `docs/behavior/climbing.md` (cited as `climbing`): the climbing states of a character body (2.2);
- `docs/formats/ltx-config.md`: how an integer value is interpreted (7), the reader's fatal errors (11);
- `docs/behavior/script-api-time.md`: the game clock `game.get_game_time()` reads (3.1);
- `docs/behavior/object-visibility.md` (cited as `vis`): the engine's spatial index, the place update of a game
  object and which objects get a client update in a frame (2.1, 2.3);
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
  `checks/character-bodies/` (`python3 -I checks.py` runs them all), and K1 – K5 of `r1798.py` there (`python3 -I
  r1798.py`).

## 1. Configuration

### 1.1 What is read

When a creature's section is loaded (stalkers and monsters alike, the same routine) [C1, C2]:

- `ph_box1_center`, `ph_box1_size`, then `ph_box0_center`, `ph_box0_size` (each three numbers, all required): box `N`
  spans `center ± size`; each read also makes that box the current one, so after loading the current box is box 0;
  `ph_box2_*` is read only for the player [C1, C2];
- `ph_crash_speed_min`, `ph_crash_speed_max`, `ph_mass` (required);
- `actor_restrictor`, when the key exists: the body's spacing type and requested spacing type become the token's
  value, `actor` 4, `medium_monster` 2, `stalker` 0, `none` 3 (`pbc` 3.5);
- `ph_collision_damage_factor`, optional (1 when absent); above 1 it is a fatal error;
- `material` (required), read by the creatures' load as well: the name of a game material (`gamemtl.xr`), looked up
  among the game materials without regard to case [M4].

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

`material` is `creatures\human` in every stalker section; `creatures\hoof` for `SM_BOARW` and `SM_FLESH`,
`creatures\large` for `SM_BURER`, `SM_GIANT` and `SM_POLTR`, `creatures\small` for `SM_CAT_S` and `creatures\medium`
for every other monster section; each of the five is a material of `gamemtl.xr` [M4].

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
- given the material the movement holds and the damage factor squared (`pbc` 5.1's `K`), and placed with its feet
  at the creature's position [M1]. The movement's material is the section's `material` (1.1): the creature's
  reinitialisation (stalkers and monsters, at each spawn) hands it to the movement, which keeps it for every making
  of the body, and to the body as well [M4];
- then switched on and placed at the creature's position again [M1].

The player's three cylinders are not made for it (`pbc` 1.1). The body is never rotated (the rotation reset of
`cform` 5.1 is the common step of every character body) [W5].

### 2.2 Removing and remaking it

The body is destroyed [M3]:

- when the creature dies: its update finds health at or below 0 and, unless the creature is an **old corpse**,
  hands over to the death shell (PH-15) and destroys the body. A creature is an old corpse when it was spawned dead
  (health at or below 0) with a recorded game time of death, an id field of its record at −1 (**believed**: no
  story id), and more than `[monsters_common] corpse_remove_game_time_interval` (36) game hours after that time (it
  then takes its section's `corpse_visual`); nothing else sets it [M5]. Such a creature never had a body (2.1)
  (**derived**);
- when a stalker is set wounded by the scripts (`wounded(true)`); setting it not wounded while alive makes it again;
- when the creature is attached to a parent object; made again when it becomes independent, if it had a body before
  (**believed**: these two events are attaching and detaching);
- while a poltergeist is in its hidden state (on entering it; made again on leaving it, at the position kept for it);
- when the creature goes offline (its object is destroyed).

How the interval is read [K1–K5]:

- `[monsters_common] corpse_remove_game_time_interval` is read at that model choice only, and only for a creature that
  has passed the other three tests (dead, id field −1, death time non-zero); every such choice reads it afresh, no
  value is kept, and nothing else reads the key [K1, K2].
- It is read as an unsigned 32-bit integer (`ltx-config.md` 7, Integer: the `atoi` prefix of the value, so a
  fraction is dropped and a negative value becomes 2³² plus it) [K4]. A missing `[monsters_common]` section or a
  missing key is the configuration reader's fatal error (`ltx-config.md` 11); it is raised only when such a creature
  is spawned, not at loading [K2, K4].
- Its value N is in game hours. The creature is an old corpse when the game time (the clock `game.get_game_time()`
  reads, `script-api-time.md` 3.1, in milliseconds) is greater than its death time plus N × 3,600,000, compared as
  unsigned 64-bit numbers (the product exact, the sum taken mod 2⁶⁴); a game time equal to that sum is not old [K3].
  No rounding takes place: both times are whole milliseconds. **Disputed in review:** the game time compared is the
  client game clock's reading (`script-api-time.md` 3.2) in every case, not the clock `game.get_game_time()` reads:
  that call reads the simulation clock whenever the simulation exists (3.1) and the client game clock only otherwise.
- The data has N = 36: 129,600,000 game milliseconds [K5].

## 3. Moving a walking creature

### 3.1 Which creatures

The walking step of `walk` 6.1 is that of stalkers and of every monster that walks a path; the poltergeist replaces it
by its own while hidden [W6]. Its step 3 ("the body moves it") is this section.

### 3.2 The step

The walking step of `walk` 6.1, when its conditions hold (movement enabled, the path up to date and not finished,
*v* not 0), goes as follows [W1, W7]:

1. If the creature has no body (2.2), or the frame time is below 10⁻⁵ s, the step ends at once: the creature does
   not move and nothing else changes (its reported speed keeps its value) [W1, W7].
2. The hops of `walk` 6.1, steps 1 – 2, are taken: the creature's position is put on each path point the step
   reaches. If the last hop considered is shorter than 0.001 m, the path's last point becomes current, the reported
   speed becomes 0 and the step ends: the body is not placed, tried or driven [W7].
3. The objects near are gathered by the engine's query of nearest objects (the creature itself excluded), with radius
   **2 m**, **2.5 m** when the body is active or a push is pending (3.5), around the **query centre**: the creature's
   position at the start of the step or, when the step passed path points, the last point it passed. Then the new
   position `p'` is the query centre moved by the rest of the step toward the next point (`walk` 6.1, step 3; when
   the step reached the path's last point, past it along the last hop's direction, `walk` 6.1, step 2), and its
   velocity `u` is the unit direction of that move with the vertical part limited, times *v* [W1, W7].
4. **No object near**: the body is placed at `p'` (feet) and switched off; the creature's position is `p'`; the step is
   marked "placed" [W1, W4b].
   **Disputed in review:** the setting of the body's velocity to `u` described in item 5 (unless the body is active
   and a jump is requested or in progress or its gravity is off) comes before the test for objects near, so it is
   made in this case too, before the body is placed and switched off.
5. **Objects near**: unless the body is active and either a jump is requested or in progress or its gravity is off
   (by the scripts), the body's velocity is set to `u`. Then the body **tries** the move (3.3). If the try succeeds
   and no push is pending, the step is "placed" [W1a]. Otherwise the body is **driven** along the path (3.4) and the
   collision hit of PH-12 may follow [W1, W2].
6. The creature's position becomes the body's (its feet) [W1].
7. The reported speed is the mean of *v* and the planned distance (the hops and the rest of the step) divided by the
   frame time, so *v* (**derived**). Then, when the path's current point is its last and the test of item 5 (body
   active and a jump requested or in progress or its gravity off) does not hold, the velocity the movement keeps
   (3.4) and the body's velocity are set to 0 and the reported speed to 0 [W7].

**The query of nearest objects** [Q1, Q1b]: the candidates are the objects the engine's spatial index returns for
the box centred at the query centre with half size the radius on each axis, among the objects marked **collidable**
(below). A candidate other than the creature is gathered when the distance from the query centre to the centre of
its **sphere** (below) is less than the radius plus the sphere's radius (strictly). The sphere used is the one last
recorded in the index (below).

**Attached objects** [Q7]. An object attached to a parent object (an item taken into an inventory or a hand, an
object an anomalous zone takes) is taken out of the index, and put back when it becomes independent again, its
sphere recorded anew (centre and radius taken anew, as below); while it is attached no refresh puts it back (`vis`
2.1). So an attached object is never a candidate (**derived**).

**The collidable mark** [Q4]. An object is marked collidable when it is made. Disabling it clears the mark; enabling
it sets the mark only when the object has a collision form (without one the mark stays as it was). The anomalous
zones also set the mark when their section is loaded. No other writer of the mark was found (**believed**: none
exists). So, after each kind's spawn:

- stalkers, monsters (the psy-dog phantom `SM_DOG_F` aside: it disables itself at its spawn; when it is enabled again
  is **unestablished**; **Disputed in review:** established: it enables itself again when it appears, at the same
  time as it is made visible), traders (`AI_TRD_S`, `AI_TRADE`), crows (`AI_CROW`), breakable objects (`O_BRKBL`), level
  changers (`LVL_CHNG`) and team base zones (`Z_TEAMBS`) are enabled at their spawn, so they are marked; ladders
  (`O_CLMBL`) keep the mark from their making; traders, crows, breakable objects, ladders, anomalous zones and level
  changers are not disabled after their spawn (**believed**: no disabling call was found among their routines);
- space restrictors (`SPACE_RS`, `SPC_RS_S`), smart zones (`SMRTZONE`) and script zones (`SCRIPTZN`) are disabled at
  their spawn, after their collision form is made from their shapes, so they are not marked;
- anomalous zones (the class ids `Z_*` other than `Z_TEAMBS`, and `ZS_*`) take the same spawn steps and then enable
  themselves, so they are marked;
- hanging lamps (`O_HLAMP`) are enabled at their spawn when they have a collision form and disabled when they have
  none;
- physics objects (`O_PHYS_S`, `P_SKELET`, `P_DSTRBL`), vehicles (`SCRPTCAR`, `C_HLCP_S`), inventory boxes
  (`O_INVBOX`), stationary and mounted guns, items, weapons, grenades and artefacts are enabled at their spawn
  [Q8], and each of them has a collision form then: the engine's spawn makes one for every object whose section has
  a `cform` key, which every section of these kinds but the physics objects has, and the physics objects make their
  own at their spawn before they are enabled [Q9]. So they are marked after their spawn (**derived**). Afterwards
  [Q8, Q8a]:
  - items, weapons, grenades and artefacts (every class of them) are disabled when they are attached to a parent
    and enabled when they become independent again, so they are marked whenever they are free (**derived**),
    except that an eatable item (food, drink, medkit, bandage, antirad) that fails a test of its own when it
    becomes independent (**believed**: whether it is still usable) is disabled then and stays disabled.
    **Disputed in review:** the test is established: the item passes when its section's `can_take` holds (true when
    absent) and it has portions left. The exception is incomplete: ammunition (`AMMO`, `A_VOG25`, `A_OG7B`,
    `A_M209`) with no rounds left is not enabled when it becomes independent either, stays disabled, and asks for its
    own destruction when it is a local object;
  - explosive items, grenades and vehicles are disabled when they explode; destroyable physics objects
    (`P_DSTRBL`), vehicles and helicopters when they are destroyed; an object a whirlwind of a gravitational
    anomaly destroys, when it is destroyed; a flying rocket (the launchers' grenades and rockets) by its contact
    handler on some of its contacts (which: **unestablished**);
  - a vehicle (`SCRPTCAR`) is enabled again by its scheduled update while it is in some state (which state is
    **unestablished**);
  - a weapon firing a grenade (those with a grenade launcher, and the RG-6) disables its holder and itself only
    around a ray test of its own and enables both again after it;
  - inventory boxes, plain physics objects (`O_PHYS_S`, `P_SKELET`) and stationary and mounted guns have no
    disabling call of their own; an inventory box disables only the items it takes (which it holds attached).

**What the index returns** [Q3]. The index is a loose octree. Its top cell is the cube of half size 1024 m about the
origin; a cell's children are its eight octants (half its half size); a cell's **loose box** is its cube with the half
size doubled. The **cube** of an object is its recorded sphere's centre ± its recorded radius on each axis. An object
whose cube lies in the top cell is put, going down from the top cell, into the octant of its sphere's centre for as long
as the current cell's half size is above 8 m and the sphere's radius is below the octant's half size; it stays in its
cell while that cell's loose box holds its cube (otherwise a refresh puts it in anew). Any other object is kept in the
top cell. The box query visits every cell whose loose box meets the query box and returns every object with the asked
mark whose cube meets the query box, borders included. So the candidates are exactly the marked objects whose cube meets
the query box, which includes every marked object whose sphere meets the box; for an object whose cube does not lie in
the top cell, only when the query box also meets the cube of half size 2048 m about the origin (**derived**). An object
whose sphere passes the distance test has its cube meeting the query box (on each axis the centres differ by less than
the sum of the radii), so the box drops none of them (**derived**).

**The spheres** [Q1, Q1b, Q5, Q6]. An object's sphere is the one its kind reports:

- every kind not named below (among them monsters, traders, crows, breakable objects, physics objects, vehicles,
  items, weapons and artefacts): the bounding sphere of its visual model, its centre placed by the object's
  transform;
- stalkers and the player: the same, with the radius of the item in their inventory's active slot added
  (**believed**: the item in hand);
- anomalous zones other than the mincer kinds, space restrictors, smart zones, script zones, level changers and team
  base zones: the sphere of their collision form, its centre placed by the object's transform. For the form these
  kinds make from their shapes, that sphere is the **shape sphere** of `docs/behavior/zone-idle-effects.md` 6.2 (a
  single sphere shape: that sphere; otherwise the sphere about the axis-aligned box, in the object's own space, of all
  its shapes: centre the box's centre, radius half its diagonal);
- the mincer kinds (`Z_MINCER`, `Z_GALANT`, `ZS_MINCE`, `ZS_GALAN`): centre the object's position, radius that of
  the collision form's sphere;
- ladders: centre the object's position; radius the largest of three entries of its record's first shape read as a
  box (`docs/formats/sav.md` 7.4.1, Shape): the first axis's x, the second axis's y and the third axis's z. The
  shape's kind is not tested; every ladder record of `spawns\all.spawn` (232) has exactly one shape, a box [Q5,
  D4]. What radius a ladder whose first shape is a sphere gets is **unestablished**;
- hanging lamps: the bounding sphere of their visual model placed by their transform; without a visual model, centre
  the object's position and radius 10⁻⁵;
- the spectator (`SPECT`): centre its position, radius 10⁻⁵.

**When the sphere is refreshed** [Q2]. The index records an object's sphere (centre and radius taken anew, as above)
when the object is registered at its spawn, and when one of its two common updates refreshes it: the update each
frame, with the tolerance **0.25 m**, and its scheduled update, with the tolerance **0.05 m**. Each such update:

1. when no position of the object has been recorded for this since its spawn: records its position and refreshes the
   sphere;
2. otherwise, when the object's position differs from the last recorded one on some axis by at least the tolerance:
   records the position and refreshes the sphere;
3. otherwise, for an object in the index: refreshes the sphere when its radius differs from the recorded radius by at
   least the tolerance or its centre differs from the recorded centre on some axis by at least the tolerance.

So right after such an update the recorded sphere differs from the object's by less than the tolerance in radius and on
each axis of its centre (**derived**). That every kind's updates include these common ones is **believed** (`vis`
2.3).

**When the walking step runs** [W11, Q10, Q11]. The walking step is part of the creature's client update (stalkers and
monsters alike): that update first takes the frame time, the engine's time since the creature's previous client update
(whole milliseconds, × 0.001 s), then refreshes the creature's own sphere (above), and then, when the creature is
locally controlled (**believed**: every creature in single-player play) and alive, runs its movement's step, which makes
the walking step with that frame time. Which objects get a client update in a frame, and in what order, is `vis` 2.3: in
single-player play the objects that asked for one since the previous frame's walk, in the order they asked, an object's
parent first; each frame's scheduled updates come before that walk. So when a creature walks, the recorded sphere of
another object is the one recorded at the latest of: its registration, its last scheduled update (this frame's
included), and its last client update, which is this frame's when the object came before the creature in this frame's
walk (**derived**). In single-player play an object whose processing is on and that is less than 30 m from the camera
gets a client update in every frame; a creature or object farther away, not drawn and not of a kind that always asks
gets one (a creature: walks) only in the frame after one of its scheduled updates (`vis` 2.3), with the frame time
covering the time since its previous client update (**derived**). **Disputed in review:** not in the frame after:
a scheduled update asks before that frame's walk (the walk takes the list of asks made since the previous walk, and the
scheduled updates run before it), so the client update follows in the same frame's walk; only an ask made during a
walk waits for the next frame's. The creature's first frame time after its spawn is
**unestablished** (the time of its previous client update is not set before its first one).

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

The physics step of a sub-move is the body's alone and differs from the world's [W3, W8]:

- its collision pass is only the pass with other objects (`contacts` 1.1, item 2): no motion rays and no pass with
  the level. So the level does not hold the body during a try: its sub-moves pass through the level's geometry, and
  the level neither makes a try fail nor acts on it;
- none of the common step of character bodies runs (`movement` 6.1 – 6.3, `cform` 5.4, 6.2 – 6.4): no drive, side or
  down force, speed cap or drag, no rotation reset, no airborne or climbing rules. The library steps the body's
  group with the velocity set, its gravity off and the contacts of the pass that joined no other body (those with
  objects without bodies, `contacts` 2.3, item 7) (**derived**);
- after the step the body's box and its entry in the physics objects' index are updated, and it is marked to be
  collided again.

### 3.4 The drive

When the try fails, the body is driven by the common step of character bodies (`movement` 6.1 – 6.3, `cform` 5.4,
6.2 – 6.4) with these inputs, set each frame [W4]:

- **speed limit** `v_max` = *v* (the walking speed), not `0.1 × |a|`;
- **acceleration** `a_k` = the horizontal unit direction (y = 0) toward the path, accepted without the player's filter
  of `movement` 6.1 (every value replaces `a_k`); a non-zero direction switches the body on [W4, W4c];
- the direction [W4, W9]:
  - with no path points: 0, and the speed limit 0; the kept travel point is left as it was [P2];
  - when the previous step was "placed": toward the next point of the path from the current point (the last point:
    from the body's feet), horizontally; the kept travel point (below) becomes the body's feet and the kept index
    the path's current point;
  - otherwise, on a path of one point: 0, and the speed limit 0; the kept travel point becomes that point;
  - otherwise (two or more points): the **travel-point search** below gives a travel point, its index and its kind
    (inside a segment or at a point); the path's current point and the kept index become that index; the direction
    is the kind's (below); when *v* is practically 0 (within 10⁻⁷) it is 0;
  - then its vertical part is dropped and it is made unit.

**"Placed" and the kept travel point at first** [P1, P2]. The movement is made with "placed" set. After that only the
walking step sets it (3.2, items 4 and 5) and only the drive clears it, at its end, whichever branch above it took
(3.6 included). The kept travel point is not set when the movement is made (its memory, taken from the engine's
allocator, is not cleared); only the branches above that name it, and the travel-point search, set it. So a
creature's first drive takes the "placed" branch, which sets the kept travel point, unless that drive has no path
points: then "placed" is cleared and the kept travel point stays unset, and a travel-point search made before it is
first set measures `D` from leftover memory (**derived**). That memory is a block of the engine's pool, which takes
its blocks from the C runtime's heap and clears neither new blocks nor reused ones [P3]: it holds whatever the heap
or an earlier object left there, so the reach of such a search, and its outcome, are **unestablished**.

**The travel-point search** [W9, W9a, F1]. With `q` the body's feet, `k` the kept index (0 at first), `n` the number
of points `P_0 … P_(n−1)`, segment `i` from `P_i` to `P_(i+1)` with unit direction `t_i`, and the reach `D` = 2 × the
distance from `q` to the travel point kept by the previous drive; the best distance starts infinite (once, before
step 1: steps 1 and 2 share it), and a candidate is taken only when it is nearer to `q` than the best so far
(strictly), its distance, point, index and kind then kept with the segment's `t` as the **path direction**:

1. When `k < n`, **upward**: for `i = k, k + 1, …` while `i < n − 1`, with `s = (q − P_i)·t_i` and
   `e = (q − P_(i+1))·t_i`:
   - `s ≥ 0` and `e ≥ 0` (`q` beyond the segment): the mark *passed* is set; the search stops if
     `|q − P_(i+1)| > D`;
   - `s ≥ 0` and `e < 0`: the foot `F = P_i + s·t_i` is a candidate (index `i`, inside a segment); the search stops if
     `|q − F| > D`;
   - `s < 0` (`q` before the segment): `P_i` is a candidate (index `i`, at a point) if *passed* is set; the search
     stops if `|q − P_i| > D`; *passed* is cleared.

   *Passed* is set at the start. If the loop ran to its end (also when it does not run because `k = n − 1`) and the
   best is still infinite, the travel point is `P_(n−1)` (index `n − 1`, at a point) and the best distance becomes
   `|q − P_(n−1)|`.
2. When `k < n`, **downward**: for `i = k, k − 1, …` while `i > 1`, segment `P_(i−1)` to `P_i` with unit direction
   `t`, `s' = (q − P_i)·t`, `e' = (q − P_(i−1))·t`:
   - `s' ≤ 0` and `e' ≤ 0` (`q` before the segment): *passed* is set; the search stops if `|q − P_(i−1)| > D`;
   - `s' ≤ 0 < e'`: the foot `F = P_i + s'·t` is a candidate (index `i − 1`, inside a segment); the search stops if
     `|q − F| > D`;
   - `s' > 0` (`q` beyond the segment): `P_i` is a candidate (index `i`, at a point) if *passed* is set; the search
     stops if `|q − P_i| > D`; *passed* is cleared.

   *Passed* is set at the start. If the loop ended at `i = 1` (also when it does not run because `k = 1`) and the best
   is still infinite, the travel point is `P_1` (index 1, at a point) and the best distance becomes `|q − P_1|`.
3. If the best distance is then above `D` (always when `k ≥ n`), the **whole path**: as the upward search for
   `i = 0 … n − 2`, without stopping and keeping the best found so far; if the best is still infinite, `P_(n−1)`
   (index `n − 1`, at a point), the best distance becoming `|q − P_(n−1)|`.

In a fallback the path direction is the `t` of the last segment examined, (0, 0, 1) if none was. As a fallback sets
the best distance, after the upward fallback a downward candidate is taken only when nearer to `q` than `P_(n−1)`,
the downward fallback does not occur, and the whole path runs only when `|q − P_(n−1)|` (or the nearer downward
candidate's distance) is above `D` (**derived**).

**The direction by kind** [W9b], with `w` = travel point − `q`, `L = |w|`, `ŵ = w / L`, `r` the body radius, and
`κ` = 0.5 when `L > r`, else 0.5 · `L`:

- the **tangent** `T`, from the path direction `v` and the found index `i`: if the horizontal length of `v` (its x
  and z) is at least 0.1, `T = v`; else if it is at least 10⁻⁵, `T` is `v`'s horizontal unit vector; else, if `i`
  is the last point, `T = v`, otherwise `v` becomes the unit direction of the segment from `P_i` to `P_(i+1)`, `i`
  the next index, and the test repeats;
- inside a segment: `T` when `L < 10⁻⁵`; else `T + κ·ŵ`, made unit;
- at a point: `T` when `L < 10⁻⁵`; else `ŵ` at the last point; else `T` when `ŵ`'s horizontal length is below
  10⁻⁵; else `m + κ·ŵ`, made unit, where `m` is (`ŵ.z`, 0, `−ŵ.x`) made unit and reversed when its scalar product
  with `T` is negative.

So the driven body accelerates at the drive of `movement` 6.2 (25 m/s² on flat ground at traction 1) up to *v* and
slides along walls with friction 0, like the player's (**derived**). Then the movement keeps, for the creature, the
body's reported velocity, its speed, its environment (2 while airborne; else 1 while the body's climbing state,
`climbing` 2.2, is *climbing up* or *climbing down*: the climbing rules belong to the common step and so run for
a creature's body too; else 0), the kept impact speed and the damage fraction of PH-12; "placed" is cleared
[W4, W10].

### 3.5 A pending push

A push pending on the creature's movement (from hits' impulses; which hits, PH-9) is used by the next drive: the speed
becomes `0.1 × |10·v·d + P|` and the direction that vector's (`d` the drive direction, `P` the push), the push is
handed to the body and cleared [W4d]. While a push is pending the gather radius is 2.5 m and the try's success does
not count (3.2).

### 3.6 A creature standing

When the walking step does not move the creature (movement disabled, no path, the path finished or not up to date,
or speed 0), its reported speed is 0 and, if the body is active or a push is pending, the body is driven (3.4) with
speed 0: with no path points, or whenever the previous step was not "placed", the direction is 0 too (on a path of
two or more points the travel-point search still runs and sets the path's current point), and the body stops by its
contacts' friction; otherwise the direction is toward the path with a speed limit of 0, and on the ground its
velocity is set to 0 after each step (`movement` 6.3) (**derived**); its position is then the body's
[W1b, W4, W9].

## 4. Contacts

### 4.1 The rules

A creature's body meets the level, shells, ladders and other character bodies like the player's: its four shapes
(`cform` 5.1; the outer sphere does not meet the level), the contact rules of `pbc` 2 with its own values (`r`, mass,
material) [K1]. Its object callback then (`pbc` 3.4) [K1, K2]:

- sets the contact's friction to 0 while the body is **moving** (`|a_k| > 0.1`, which holds whenever it is driven
  along a path), **airborne** (`cform` 6.4: set by the departure rule and by a jump) or a **jump is in progress** (from
  the step that applies a requested jump until the jump ends); these are the two further states of `pbc` 3.4;
- when both geometries belong to character bodies, sets its touch flag and clears its obstacle contact for the step.

Pass-through level triangles (`cform` 3.2) never hold the body, those of an actor-obstacle material included: that
flag is read only by the player's object callback, which makes such contacts for the player; a creature's callback
leaves a pass-through contact not made [K3].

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

- Which objects get a client update in a frame, and their order (3.2): `vis` 2.3.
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
- `cform` 3.2 ("the player is blocked, other bodies pass"): a creature's body is not held by actor-obstacle
  triangles (4.1).
- `walk` 6.1 step 3: "the body moves it, considering objects within 2 m (2.5 m when active)" is section 3; the review
  note on its step 2 ("unless the stalker's body is active in a state in which it keeps moving"): the state is a jump
  requested or in progress, or the body's gravity switched off, the same test as 3.2, item 5 [W1a].

## 9. Worked example: novices at the Rookie Village campfire

A novice stalker of `l01_escape` walking to its seat (`walk` 7) at 1.8 m/s (**derived**):

- its body is made when it comes online: `r` = 0.35, mass 80 kg, the shapes of section 7;
- each frame, with no object's sphere within 2 m (2.5 m while its body is active) of its position at the step's
  start (or of the last path point the step passes), it is placed at its next position and its body switched off;
  next to the campfire's other novices, the player or physics objects it tries the move as section 3.3, and if
  another body joins it, it is driven at up to 1.8 m/s along the path, sliding along the obstacle with friction 0;
- when one of its shapes reaches the player's kind-0 cylinder (radius 0.55 about the player's axis, 0.35 to 2.15 m
  above the player's feet), it is switched to type 1, after which the player's kind-1 cylinder holds the player away
  from it (`pbc` 3.5).

## 10. Unestablished and believed

- Any use of box 1 for these bodies (1.2).
- That the field tested at making is the parent; that the attach events are attaching and detaching (2.1, 2.2).
- That the id field tested for an old corpse is the story id (2.2).
- That the stalkers' and player's addition is the item in hand; that no other writer of the collidable mark exists and
  that the listed kinds are not disabled after their spawn; when the psy-dog phantom is enabled again (**Disputed in
  review:** established, 3.2); in which state
  a vehicle's scheduled update enables it; on which contacts a flying rocket is disabled; the radius of a ladder
  whose first shape is not a box; that every kind's updates include the common ones; a creature's first frame time
  after its spawn (3.2).
- What a travel-point search does when the kept travel point is still unset (after a first drive with no path
  points): its reach comes from uncleared memory (3.4).
- Which hits leave a push pending (3.5).
- That no writer raises the count of the player's list; the fit test of the type routine (4.3).
- That the burer's centre is its enemy; that the monster's list holds its telekinesis objects (5).
- The poltergeist's retry before its visibility test (5).

## 11. Provenance

- Date: 2026-12-02; revised 2026-12-02 (section 3.2: attached objects, the collidable mark of physics objects,
  vehicles, inventory boxes, items, weapons and artefacts, the ladder's shape, when the walking step runs; section
  3.4: the kept travel point's memory); revised 2026-12-02 (section 2.2: how the old-corpse interval is read).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe` and `bin\xrCore.dll`.
- Data examined: the configuration tree from `config\system.ltx` (every creature section with its `material`, the
  burer and poltergeist sections' `Tele_*` keys, `[monsters_common]`), `gamemtl.xr` (material names),
  `spawns\all.spawn` (every record's custom data, the ladder records' shapes), every configuration section's `class`
  and `cform` keys, the class registrations of the scripts (`class_registrator.script`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of the
  creatures' section loading, the making, switching and destroying of their bodies and its callers, the walking step
  and its object gathering, the try of a move and the step of one object alone, the drive along a path and the pending
  push, the common character step's flags, the other creatures' contact callback, the spacing type routines and their
  callers, the burer's and poltergeist's telekinesis gathering and key loading, the shell and element queries they
  use, the creatures' material keeper and their corpse rule, the travel-point searches and directions of the drive,
  the contact callbacks' material tests, the reading of the old-corpse interval and its comparison, the making of the movement and every writer of its "placed" mark and kept
  travel point, the fallbacks of the travel-point searches, the object kinds' sphere reports, spawns and disabling
  calls, the ladder's radius, the object factory's class registrations, the enabling and disabling calls of every
  object class and the routines they belong to, the creatures' client update and the level's and game's frame steps;
  of `bin\XR_3DA.exe` the nearest-object
  query, the spatial index (insertion, moving, box query, bounds), the objects' spheres, their refresh in the common
  updates and their collidable mark, the shape form's bounds, attaching and detaching, the object list's per-frame
  update and its requests, the frame steps' order; of `bin\xrCore.dll` the engine's allocator and pool, the configuration reader's integer read and its errors; type
  information of the binaries' classes; constants read from the binaries; a search of every shipped binary in `bin\` for the old-corpse interval's key name. No execution or debugging; the game was not
  run. The checks in `checks/character-bodies/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The collidable mark (3.2) of the player (`O_ACTOR`), of phantoms (`AI_PHANT`) and of searchlights (`O_SEARCH`) after
  their spawn is not stated; the player's enabling at its spawn depends on a flag of its spawn record.
