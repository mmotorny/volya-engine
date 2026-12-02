# Creature vision

Behaviour specification CH-13 of `docs/behavior/characters-scope.md` (cited as `scope`; its sections 1.2, 1.4, 2.3
and 5, with its "Gaps found in review", neither of which concerns this part), for S.T.A.L.K.E.R.: Shadow of Chernobyl
(Russian edition): what a creature (stalker or monster) sees. It covers the creature's eye (its position, direction,
field of view and range, with the weather's fog and far plane and a held weapon's factors), the engine's sight pass
that finds the objects in view and tests what lies between (the transparency of the level's materials and of
obstacles), the accumulation of visibility up to a threshold with the danger and free parameter sets of stalkers
and the single set of monsters, the player character's light level and speed as seen, the seen records and the
flags that say who of a group sees what, `[ranks_properties]`' visibility factors, the 21 keys `scope` 8 gives CH-13,
and what the scripts read (`see` and its callers). What is done with the seen records afterwards (enemy choice,
how long they are remembered) is CH-15's.

Builds on (not repeated; cited by name and section):

- `docs/formats/level-cform.md` (**LC**): the triangles of `level.cform` and their material index (3.3), the game
  material library `gamemtl.xr` and its material records, chunk 0x1003's four factors (3.1).
- `docs/behavior/particle-collision.md` (**PC**) 3.2: the ray–triangle test with back faces culled (a triangle is hit
  only from its front side) and its options bit 0x1.
- `docs/behavior/glows.md` (**GL**) 5.1: objects marked collidable in the level's spatial index, and the ray test of a
  skeleton collision form against its bone elements.
- `docs/behavior/object-visibility.md` (**OV**) 2: the engine's spatial index of objects, its kind word, the frustum
  query (an entry is returned when its kind word has a requested bit and its sphere is not outside); `visibility-scope`
  4 (**VS**): a frustum of the left, right, top, bottom and far planes, without a near plane.
- `docs/behavior/static-shading.md` (**SS**) 9.2: the current weather's blended `far_plane` (with `rs_vis_distance`)
  and `fog_density`.
- `docs/behavior/stalker-movement.md` (**SM**): headings and pitches (conventions), the stalker's current body state,
  movement type and mental state (3.4), the head's current heading and pitch (6.4), the path pipeline's state 8 (4).
- `docs/behavior/script-api-movement-sight-and-memory.md` (**X**): the numeric codes of those states (3: body state
  crouch 0, movement type stand 2, mental states danger 0, free 1, panic 2); 7.3, 7.4: the scripts' members `see`
  (on an object and on a section), `fov`, `range`, `set_fov`, `set_range`, `enable_vision`,
  `visibility_threshold`, `not_yet_visible_objects`, `make_object_visible_somewhen`.
- `docs/behavior/script-api-class-ids-and-the-object-factory.md`: the class ids.
- `docs/formats/sav.md` 7.4.1: a spawn record's object state flags and visual flags.
- Parts of `scope` 2 cited by part: identity and rank (CH-2), relations (CH-3), stalker movement and monster movement
  (CH-10, CH-12), memory and enemy choice (CH-15), the stalker's item handling and weapons (CH-20), online life and
  the cadence of the scheduled update (CH-26).

Conventions:

- **Creature**: an object of a class id `AI_STL_S` (stalker), `AI_STL` or an `SM_` class id (monster), as in `scope`.
  The trader (`AI_TRD_S`) and the crows have no vision (2.1). **Player** is the player character.
- **Update** is a creature's scheduled update (CH-26: its cadence is not specified here); *dt* is the time it is given,
  in milliseconds converted to seconds by × 0.001 (f32). **Now** is the engine's global clock in milliseconds.
- Headings and pitches as SM's conventions: a heading *h* and pitch *q* give the direction
  (sin *h* · cos *q*, −sin *q*, cos *h* · cos *q*) (positive pitch looks down). Angles in radians unless marked °.
- Arithmetic is single precision (f32) unless stated. clamp(*x*, *a*, *b*) is min(max(*x*, *a*), *b*).
- Each fact is **static** (static analysis of the shipped `bin\xrGame.dll` and `bin\XR_3DA.exe`; nothing was run),
  **measured** (game data and scripts), **believed** (with the reason) or **unestablished**. Every fact carries a check
  label: [D*n*] data, [B*n*] `xrGame.dll`, [E*n*] `XR_3DA.exe`, [M*n*] the model of section 10; all are assertions of
  `checks/creature-vision/checks.py` in the dirty workspace.

## 1. Data (measured)

### 1.1 Keys of the creature sections

With parents merged, the 164 creature sections of `config\system.ltx` (`scope` 1.2) carry the 21 keys of CH-13 as
follows [D1]:

- `[stalker]` (inherited by the 94 `AI_STL_S` sections): `eye_fov = 110`, `eye_range = 80`,
  `vision_free_section = stalker_vision_free`, `vision_danger_section = stalker_vision_danger`,
  `far_plane_factor = 1.0`, `fog_density_factor = 0.05`. The 8 zombied sections (`stalker_zombied`,
  `stalker_fresh_zombied` and the six `rad_`/`yan_zombied_respawn_*`) have `eye_fov = 120`, `eye_range = 50` and the
  sections `stalker_zombied_vision_free` and `stalker_zombied_vision_danger` [D1]. `far_plane_factor` and
  `fog_density_factor` occur only in `[stalker]` [D1].
- The four vision sections have the same nine keys [D2]:

| Section | min | max | threshold | always | time quant | decrease | velocity | luminosity | transparency |
|---|---|---|---|---|---|---|---|---|---|
| `stalker_vision_free` | 0.4 | 0.8 | 150 | 0.1 | 0.005 | 0.1 | 0.5 | 0.5 | 0.4 |
| `stalker_vision_danger` | 0.7 | 1.0 | 120 | 0.2 | 0.001 | 0.01 | 0.5 | 0.5 | 0.4 |
| `stalker_zombied_vision_free` | 0.3 | 0.5 | 100 | 0.1 | 0.01 | 0.1 | 0.5 | 0.5 | 0.4 |
| `stalker_zombied_vision_danger` | 0.7 | 1.0 | 100 | 0.2 | 0.005 | 0.01 | 0.5 | 0.5 | 0.4 |

  (columns: `min_view_distance`, `max_view_distance`, `visibility_threshold`, `always_visible_distance`, `time_quant`,
  `decrease_value`, `velocity_factor`, `luminocity_factor`, `transparency_threshold`).
- Each of the 68 monster sections carries `eye_fov`, `eye_range` and the nine keys itself [D3]. Every one has
  `max_view_distance = 1.0`, `visibility_threshold = 100.0`, `decrease_value = 0.01`, `velocity_factor = 0.5`,
  `transparency_threshold = 0.25`; the rest by class id (19 distinct sets) [D3]:

| Class id (sections) | `eye_fov` | `eye_range` | min | always | time quant | luminosity |
|---|---|---|---|---|---|---|
| `SM_BLOOD` (6) | 110 | 80 | 0.4 | 0.3 | 0.001 | 0.5 |
| `SM_BOARW` (4) | 110 | 40 | 0.5 | 0.3 | 0.001 | 0.5 |
| `SM_BURER` (6) | 130 | 110 | 0.6 | 0.3 | 0.001 | 0.5 |
| `SM_CAT_S` (1) | 90 | 90 | 0.8 | 0.3 | 0.001 | 1.5 |
| `SM_CHIMS` (1) | 80 | 90 | 0.8 | 0.3 | 0.001 | 1.5 |
| `SM_CONTR` (6) | 110 | 60 | 0.5 | 0.3 | 0.001 | 0.5 |
| `SM_DOG_F` (1), `SM_DOG_P` (2), `SM_P_DOG` (5) | 110 | 60 | 0.4 | 0.2 | 0.001 | 0.5 |
| `SM_DOG_S` (3; `dog_weak`) | 110 (100) | 30 (20) | 0.7 | 0.4 | 0.001 (0.003) | 0.5 |
| `SM_FLESH` (4) | 100 | 30 | 0.4 | 0.2 | 0.001 | 0.5 |
| `SM_GIANT` (4) | 100 | 40 | 0.5 | 0.3 | 0.001 | 0.5 |
| `SM_IZLOM` (1) | 100 | 100 | 0.8 | 0.3 | 0.001 | 1.5 |
| `SM_POLTR` (6) | 100 | 40 | 0.8 | 0.5 | 0.001 | 0.5 |
| `SM_SNORK` (9) | 110 | 40 | 0.4 | 0.2 | 0.001 | 0.5 |
| `SM_TUSHK` (3) | 100 | 50 | 0.8 | 0.3 | 0.001 | 0.5 |
| `SM_ZOMBI` (5) | 80 | 50 | 0.7 | 0.3 | 0.001 | 0.5 |

- `m_izgoy` (`AI_STL`, no record) has `eye_fov = 170`, `eye_range = 70`, the stalker vision sections, its own
  `visibility_threshold = 20.0`, `time_quant = 0.1`, `decrease_value = 0.1`, `velocity_factor = 0.5`,
  `transparency_threshold = 0.25`, and six keys found nowhere else: `min_view_distance_danger = 0.2`,
  `min_view_distance_free = 0.1`, `max_view_distance_danger = 1.0`, `max_view_distance_free = 0.8`,
  `always_visible_distance_danger = 0.3`, `always_visible_distance_free = 0.2` [D4].
- Of the 21 keys, these six are not named in `xrGame.dll` (`scope`'s sense); the other 15 are [D4]. Nothing in this
  specification reads the six (believed: they are not read, since the vision reads only the fixed names of 2.2).
- Every creature section's `bone_head` is `bip01_head` (CH-10's key; the eye bone, 3.1) [D1].
- Outside the creature sections, `[actor]` carries the nine keys (1.0, 1.0, 1.0, 1.0, 0.005, 0.1, 0.5, 0.5, 0.4 in the
  column order above) and `still_visible_time = 5000`, the only section with that key; the multiplayer `[mp_actor]`
  has the nine keys with values of its own [D5]. `m_rat_e` (`AI_RAT`) has `eye_fov`, `eye_range` and `transparency_threshold` (no record; not a creature here)
  [D5].

### 1.2 Other data

- `config\creatures\game_relations.ltx` `[ranks_properties]`: `visibility_novice_k = 1`,
  `visibility_experienced_k = 1` (with the immunity and dispersion factors of CH-21, CH-20) [D6].
- `gamemtl.xr`: the third float of a material's chunk 0x1003 (LC 3.1's factor 2) is its **visual transparency** (4.7):
  0 in 50 of the 57 records; `materials\water` 0.8, `materials\bush` 0.7, `materials\setka_rabica` 0.95,
  `materials\fake`, `materials\fake_ladders`, `materials\death` and `objects\glass` 1.0 [D7]. So `materials\glass` and
  every `creatures\*` material are 0 [D7].
- Weapons and scopes: `holder_range_modifier` and `holder_fov_modifier` (3.3) occur in 33 sections each (31 weapons,
  `wpn_addon_scope` 1.2 / 0.3, `wpn_addon_scope_susat` 1.3 / 0.3); e.g. `wpn_svd` 2.15 / 0.3, `wpn_ak74` 1.0 / 0.7,
  `wpn_pm` 1.0 / 1.0; `scope_status` 1 or 2 with `scope_name` as listed in the data [D8].
- `spawns\all.spawn`: every stalker, monster, trader, crow and player record has bit 0x10 of its object state flags
  set (sav 7.4.1) [D9]. The visual flags (the `u8` after the model name) are 0 in every such record except one
  stalker record (1) [D9].

## 2. Who sees, with which parameters

### 2.1 The seers (static)

The engine's sight pass (section 4) exists in two kinds of game object only: every creature (the common base of the
stalker and of every monster class; the trader's and the crow's classes are not derived from it) and the **sight
watchers** of the player and of vehicles (section 7) [B1, B2]. A creature's sight and its accumulation (section 5) run
only while it is alive (health above 0) [B3, B4].

### 2.2 Parameter sets (static)

A creature has a **free set** and a **danger set** of the ten values *min*, *max*, *threshold*, *always*, *quant*,
*decrease*, *velocity*, *luminosity*, *transparency* (the nine keys of 1.1 in that order) and *still* (the key
`still_visible_time` read as an integer number of milliseconds, 0 when the key is absent) [B5]. At load:

- a stalker (`AI_STL_S`; `AI_STL` believed the same) reads the free set from the section named by its
  `vision_free_section` and the danger set from the section named by `vision_danger_section` [B5];
- a monster reads one set from its own section into the free set; its danger set is not read and never used [B5, B6].

The nine keys are read without a presence test and without defaults; `still_visible_time` is tested and may be absent
[B5]. The set **in force** is chosen each time it is used [B6]: for a stalker, the danger set while its
mental state (SM 3.4, as its last movement update left it) is danger (0; X 3's code), the free set while it is free or panic; for
a monster always the free set.

The eye's raw field of view `eye_fov` (degrees) and range `eye_range` (metres) are read at load from the creature's
section, without defaults [B7]; X 7.4's `set_fov`, `set_range` overwrite them. `far_plane_factor` and
`fog_density_factor` are read by every creature, with the defaults 1.0 and 0.05 when absent [B7]; in the shipped data
every creature thus has 1.0 and 0.05 [D1].

## 3. The eye (static)

### 3.1 Eye point and direction

The **eye bone** is the bone of the creature's model named by its section's `bone_head` (read at spawn) [B8]. Two
eye frames are used:

- the **sight eye** (section 4), set at each query step: its position is the eye bone's position (bone matrix
  translation, model space) placed by the creature's transform, plus an **eye offset** vector; its direction is
  heading *h* − *y*₀ and pitch *q* (conventions), where (*h*, *q*) is the creature's head: for a stalker the head's
  current heading and pitch (SM 6.4), for a monster the head heading and pitch its movement keeps (CH-12), and *y*₀
  a **yaw offset**; its up axis is (sin *h*′ sin *q*, cos *q*, cos *h*′ sin *q*) with *h*′ = *h* − *y*₀ [B9]. The eye offset and the yaw offset are set to 0 when the creature is reinitialised; the flesh class sets the
  yaw offset to π/6 when constructed, which the reinitialisation at spawn then clears (**believed**: it always
  follows construction); nothing else sets them [B9, B10].
- the **memory eye** (section 5), computed at each accumulation: the eye bone's position placed by the creature's
  transform (no offset), and the direction of heading *h* and pitch *q* of the same head (no yaw offset) [B11].

### 3.2 Effective field of view and range

From a range *r*₀ and a field of view φ₀ the creature derives an effective pair (*r*, φ) [B12]:

1. A stalker that holds an active item (its inventory's active slot) multiplies *r*₀ by the item's **range factor**
   and φ₀ by its **fov factor** (3.3) when both: it is standing still (movement type stand) or crouching (body
   state crouch) or its path pipeline is in state 8 (SM 4) with a flag of its movement set (**believed**: the path is up to date); and its item-handling
   state (CH-20) is one of the 11 ids 9, 10, 13 … 17, 21 … 24 (which actions they are is **unestablished**;
   **believed** aiming and firing) [B13]. Monsters skip this step [B12].
2. With *F* the current weather's far plane and *D* its fog density (SS 9.2), *k*ₚ = `far_plane_factor`,
   *k*_f = `fog_density_factor` and *R*ₑ the raw `eye_range`:
   *r* = (1 / (*k*_f · *D* + 1)) · (min(*R*ₑ, *k*ₚ · *F*) / *R*ₑ) · *r*₀, and φ = φ₀ [B12].

So fog shortens sight by the factor 1 / (1 + 0.05 *D*), and a far plane nearer than the eye's range by
*k*ₚ*F* / *R*ₑ [B12].

### 3.3 Item factors

An inventory item has a range factor `holder_range_modifier` and a fov factor `holder_fov_modifier` from its
section, each 1.0 when absent [B14]. A weapon uses other factors with a scope: when its
`scope_status` is 2 and a scope is attached, the attached scope section's (`scope_name`) two keys, each falling back
to the weapon's own when absent there; with `scope_status` 1 the weapon's own [B14]. So a stalker aiming a `wpn_svd`
sees 2.15 times as far with 0.3 of the field of view [D8].

## 4. The sight pass (static)

### 4.1 Steps

At each update of a live creature the sight pass makes one step, alternating: a **query step** at even counts and a
**trace step** at odd counts of a step counter that reinitialisation sets to 0 (so the first step after spawn is a
query) [B3, B15]. (With a switch of the engine's AI settings on, the step is instead queued to run later; which
switch and when the queue runs are **unestablished**; believed off in play [B15].) Then the creature's memory update
runs, with the visual accumulation of section 5 first [B16].

### 4.2 Query step

1. The sight eye is set (3.1) [B15].
2. (*r*, φ) = the effective pair (3.2) of *r*₀ = *max* × `eye_range` and φ₀ = `eye_fov` (degrees), with *max* of the
   set in force [B17].
3. A view frustum is built from the sight eye: the view looking along the eye direction from the eye point, with a
   square perspective of vertical and horizontal field of view φ, near plane 0.1 and far plane *r*; its left, right,
   top, bottom and far planes (VS 4's plane set) are used [B17, E1].
4. The engine's spatial index is queried with this frustum for entries whose kind word has bit 0x08 (OV 2.1's query
   rule; the **seen-by-creatures** kind) [E1]. Of the returned entries, those that are game objects and that the
   creature finds **relevant** (4.4) are kept, without duplicates; this **kept list** is all the query step
   produces: the sight records (4.5) are not changed by it [E1, E2].

### 4.3 The seen-by-creatures kind

At spawn, any game object gets kind bit 0x08 when its spawn record's object state flags have bit 0x10 and loses it
otherwise; creatures, crows and vehicles set it at their own spawn regardless [B18]. The game never clears it otherwise
[B18]. Every creature, trader, crow and player record has the flag (1.2) [D9].

### 4.4 Relevance

- A **stalker** finds an object relevant when the stalker is alive and the object is a living entity (creatures, the
  player, the trader) or an inventory item [B19].
- A **monster** finds an object relevant when the monster is alive, the object is an entity (living entities and
  vehicles), its kind word has bit 0x08, and a flag of the monster is clear that the monster classes'
  controllable part sets when control is taken and clears when it is released (**believed**: control by a
  controller monster, CH-23) [B20]; and then, if the object is a living entity that is alive and that is not an
  enemy of a different team (the monster's team differs from the object's and its relation to it is enemy, CH-3),
  the object is **not** relevant; when that object is itself a monster it is in addition handed to a routine of
  the seer (**believed**: the sharing of enemies among monsters, CH-15), unless the seer's `skip_transfer_enemy`
  flag (set by the script member of that name) is set [B20]. So monsters see their enemies, dead bodies and
  vehicles, not their friends.
- The player's sight watcher finds living entities relevant; a vehicle's, only the player (section 7) [B2].

Which objects are "living entities", "entities", "inventory items" and "the player" is told by the game's type
tests; the stalker, the player, the trader and every monster class answer as living entities, vehicles as entities
only [B21].

### 4.5 Trace step

The trace step first compares the kept list of the last query step with the list as it stood at the previous trace
step: an object new to it gets a **sight record** with value −10⁻⁷, transparency 1, point offset (0, 0, 0) and no
cached ray; an object no longer in it loses its record; the kept list then becomes the list compared next time
[E2]. So an object that left the frustum keeps its record, and its in-sight state, through the memory update that
follows the query step, and loses it only at the next trace step [E2, B3, B16].

Then for each sight record, in record order, with the eye point **E** of the last query step (the sight eye's
position), *dt*ₜ the time in seconds since the previous trace step (for a creature the server clock; for a sight
watcher, section 7, now; the value before the first is **unestablished**) and *τ* the *transparency* of the set in
force [B22, B40, E3]:

1. An object without a visual model: value −1 (not seen); next record [E3].
2. If the value is not negative and neither the object's position nor **E** moved by 0.1 or more on any axis since
   this record was last traced: nothing changes [E3].
3. Otherwise both positions are stored and the **vis point** is computed: with the object's model bounding box
   (minimum **a**, maximum **b**), centre **c** = (**a** + **b**)/2, half size **s** = (**b** − **a**)/2 and the record's
   point offset **o**, the vis point **P** is (**c** + **s** ⊙ **o**) placed by the object's transform [E3].
4. **d** = **P** − **E**, *L* = |**d**|. If *L* ≤ 0.001: value ← clamp(value + 1000 *dt*ₜ, −0.5, 1); next record [E3].
5. Otherwise the transparency *t* between **E** and **P** is found (4.6); if *t* ≥ *τ* the value ←
   clamp(value + 1000 *dt*ₜ, −0.5, 1); if *t* < *τ* the value ← clamp(value − 1000 *dt*ₜ, −0.5, 1) and a new point
   offset is drawn: a random unit vector (cos *b* · √(1 − *z*²), sin *b* · √(1 − *z*²), *z*) with *z* = cos(*n*₁ · π /
   32,767) and *b* = *n*₂ · 2π / 32,767, *n*₁ then *n*₂ the next two draws of a linear congruential generator
   *x* ← *x* · 214,013 + 2,531,011 (mod 2³²), draw = bits 16 … 30 of *x*, scaled by 0.7 (whose generator state it
   advances is **unestablished**) [E3, E4].

An object is **in sight** while its record's value is not negative (sign bit clear) [E5]. So with trace steps more
than 1 ms apart, one clear trace puts an object in sight and one blocked trace takes it out [E3].

### 4.6 Transparency between eye and point

The segment from **E** in direction **d**/*L* of length *L* is tested [E3, E6]:

1. **Cached ray.** If the record's cached ray is valid and has the same start (each axis within 0.001), a
   direction whose dot product with this one is within 10⁻⁵ of 1 and the same length (within 10⁻⁵): *t* = the
   cached transparency, no further test [E3].
2. **Cached blocker.** Else, if the record holds a cached triangle and the segment crosses it (two-sided test,
   determinant outside ±10⁻⁵) at a distance strictly between 0 and *L*: *t* = 0, no further test, and the cached ray
   is left as it was [E3, E7].
3. **Query.** Else the level is queried along the segment: the static mesh (every triangle of `level.cform`, PC 3.2's
   culling test with options bit 0x1: hit only from the front side, 0 < distance ≤ *L*; every hit, not only the
   nearest) and the objects whose spatial kind word has both bit 0x04 (collidable, GL 5.1) and bit 0x40 (**obstacle**)
   and whose collision form is a skeleton form (GL 5.1's bone elements); neither the seer nor the seen object is left
   out [E6, E8]. The hits are sorted by distance (nearest first, strict "less than") and handled in that order:
   *t* starts at 1 and each hit multiplies it by the hit's visual transparency (4.7); when the hit is a static
   triangle whose factor is below 10⁻⁷ in size, that triangle is cached as the record's blocker; handling stops at
   the first hit after which *t* ≤ *τ* [E6, E9]. If the query had any hit, the ray and *t* are cached (valid);
   otherwise the cache is marked invalid and *t* = 1 [E3].

At spawn an object gets the obstacle bit 0x40 when its spawn record's visual flags have bit 0x01 [B18]; no creature
or player record has it except one stalker (1.2) [D9], so creatures and the player do not block one another's sight
(**believed** for objects created in play, whose flags are not read here).

### 4.7 Visual transparency of a hit

For a static triangle, the visual transparency of its material (LC 3.3's index) [B23]; for an object, the visual
transparency of the game material of the hit bone element of its model; 1 for an object without a skeleton model
[B23]. The visual transparency is factor 2 of the material's chunk 0x1003 (LC 3.1) [B24, D7]. So with the shipped
materials and *τ* = 0.4 or 0.25: water (0.8), bushes (0.7), the mesh fence `setka_rabica` (0.95) and the invisible
`fake` materials (1) let sight through singly, two bushes (0.49) still do for *τ* = 0.4; of the objects' materials
only `objects\glass` (1) does; every other material (walls, the level's `materials\glass`, bodies) blocks [D7].

## 5. Accumulation (static)

### 5.1 The two record lists

- The **seen records** of a creature are the list of its group (the creature's team, squad and group; CH-15),
  shared by all its members: each holds the object, the time it was last updated, the object's and the seer's
  state at that time (CH-15), an enabled flag, and two masks of member bits, **squad** and **visible** [B25, B26].
  A member's **bit** is 1 shifted by its index in the group's member list for a stalker, and all bits (0xFFFFFFFF)
  for a monster [B27]. The list holds at most `DynamicObjectsCount` records of the creature's section (CH-15's key;
  1 when absent); a new record beyond that replaces the record with the oldest update time (the first of equal ones)
  [B26].
- The **not-yet records** are the creature's own: object, accumulated **value**, time of last change, and the time
  stamp of the object's position history it last saw (5.4) [B28].

### 5.2 The update

At each memory update (4.1), with *dt* (seconds) and the set in force [B29]:

1. If the creature's vision flag is off (X 7.4 `enable_vision`; on by default), nothing else happens [B29].
2. The time of this update is noted [B29].
3. Every seen record whose update time + *still* is less than now loses this creature's bit from its visible mask
   (so with *still* = 0, unless updated now) [B29].
4. Every object in sight (4.5), in the order of the sight records, is **tested** (5.3) with *dt*; one that passes is
   **recorded**: if it has no seen record a new one is made with this creature's bit as both masks, else the bit is
   added to both masks and the record's time and states are refreshed [B29, B26].
5. Every not-yet record not changed at this update (its time < now) gets value 0 [B29].
6. Seen and not-yet records whose object is being destroyed or is held by another object (a parent) are removed
   [B30].
7. If the seer is a creature, the player exists and the creature's relation to the player is enemy (relation
   codes 2 or 3, CH-3), it reports to the in-game interface the level clamp(*v* / *threshold*, 0, 1) of its not-yet
   record of the player (0 without one); the interface keeps one value per reporting creature (**believed**: the
   motion icon's luminosity bar of `hud-scope` 4; how it is shown is not covered) [B31].

### 5.3 The test of one object

With *d* the distance from the memory eye's position (3.1) to the object's centre (its sphere centre, OV 2.2) [B11],
α the angle between the memory eye's direction and the
direction to that point (arccos of the dot product clamped to ±0.99999), (*r*, φ) the effective pair (3.2) of
*r*₀ = `eye_range` and φ₀ = `eye_fov` (as radians), and α′ = clamp(α, 0, φ/2) [B11, B32]:

- the **reach** *R* = *r* · (*min* + (*max* − *min*) · (1 − α′ / (φ/2))) [B11];
- an object being destroyed fails [B32];
- **beyond reach** (*d* > *R*): with no not-yet record the object fails; else its value ← value − *decrease* (per
  update, not per second); if that is below 0 the value becomes 0, else its time ← now; it passes when value ≥
  *threshold* [B32];
- **within reach** (*d* ≤ *R*): the **increment** *i* is *threshold* when *always* + 0.001 ≥ *R*, otherwise
  *i* = ((*velocity* · *v* + 1) / *quant*) · (*R* − *d*) · *dt* · λ / (*R* − *always*), with *v* the object's speed
  (5.4) and λ its light factor (5.5), computed in this order in f32 [B33]. A new not-yet record gets value
  clamp(*i*, 0, *threshold* + 0.001); an existing one value ← clamp(value + *i*, 0, *threshold* + 0.001); either way
  its time ← now and its position stamp is updated [B32]. The object passes when value ≥ *threshold* [B32].

So an object stays seen only while it is in sight at each update and its value holds at the threshold; out of sight
for one update, its value returns to 0 (step 5); in sight but beyond reach, it decays by *decrease* per update
[B29, B32].

### 5.4 Speed as seen

Every game object keeps a **position history** of at most 4 records (time in milliseconds, position): when it moves
by at least 0.25 (at its frame update) or 0.05 (at its scheduled update) on some axis since the last record, a new
record is added (the oldest dropped when there are 4); otherwise the last record's time becomes now [E10]. The speed
*v* is 0 with fewer than 2 records, and 0 when the second-to-last record's time equals the stamp in the not-yet
record (nothing new since the last test); otherwise *v* = |**p**ₙ₋₁ − **p**ₙ₋₂| / (0.001 *t*ₙ₋₁ − 0.001 *t*ₙ₋₂) of the
last two records (times as unsigned integers) [B34]. **Believed**: every object's frame and scheduled updates make
these calls.

### 5.5 Light as seen

λ is 1 for every object except the player (class id `O_ACTOR`): for the player λ = ℓ^*luminosity*, where ℓ is the
light level the renderer keeps for the player's model, raised to 0.001 when not above it [B35]. How the renderer
computes ℓ (the lighting of dynamic objects) is **unestablished** here (`scope` 5: waits on it).

## 6. What others read (static)

- `see(obj)` (X 7.4) on a creature: whether a seen record of the object exists whose visible mask has the creature's
  bit [B36]. So after a monster's update every member of its group "sees" what the monster saw, and a monster's
  step 3 (5.2) clears every member's bit (all bits) [B27, B29].
- `visibility_threshold()` returns *threshold* of the set in force; `not_yet_visible_objects()` the not-yet records
  with their values (X 7.3) [B37].
- `make_object_visible_somewhen(obj)` records the object as passed, without the test, and then puts the creature's
  visible bit back as it was before (X 7.3) [B38]. **Disputed in review:** "recorded" in 5.2's sense is not what
  happens to an object that already has a seen record: without the test, only the creature's bit is added to the
  record's masks and the record is enabled; its time and states are not refreshed (and the visible bit is then put
  back). Only a new record is made with the time and states of now.
- `enable_vision(b)` sets the flag of 5.2 step 1 [B37].
- `see(section)` (X 7.4) on a creature: whether the seen records of its group (5.1) hold a record of an object whose
  configuration section's name equals `section` (exact, case-sensitive), whatever the record's masks and time; so
  it stays true for as long as such a record is kept, whether or not the object is seen now. On any other object,
  X 7.4's fallback [B40]. No shipped script passes a section [D10].
- Enemy choice and how long seen records count are CH-15's.

## 7. Sight watchers of the player and vehicles (static)

The player and each vehicle have a **sight watcher**: a scheduled object of its own (scheduled with the value 100,
**believed** milliseconds) that, while its owner is
alive, alternates the query step and the trace step of section 4 and then runs the accumulation of section 5 with
the section's set (the player: `[actor]`'s keys, with `still_visible_time` 5000 ms) [B2, D5]. The *dt* of its trace
step is the time since its previous trace step on now (the engine's global clock), that of its accumulation the
time its scheduled update is given [B2, B40]. Its query uses the
owner's camera: the player's active camera's position and direction, its field of view (degrees → radians) and
aspect, near 0.1 and far the weather's far plane; a vehicle's own camera values [B2]. In its accumulation the eye is
that camera and *r*, φ are the camera's [B11]. The player's watcher finds living entities relevant, a vehicle's only the
player [B2]. X 7.4's `see` on the player reads the player's watcher's records [B36].

## 8. `[ranks_properties]` (static)

At a stalker's spawn (not at its reinitialisation) its **visibility factor** = *n* + (*e* − *n*) · clamp(rank, 0, 100) · 0.01 is stored, with
*n* = `visibility_novice_k`, *e* = `visibility_experienced_k` (read at the first stalker spawn of the run) and the rank of its character
(CH-2) [B39]. No code of the vision reads it, and no other read of it was found (**believed** unused: the only read of a float at
that field position in the library is in the vehicle's code) [B39]. With both keys 1 it is 1 anyway [D6].

## 9. Scripts (measured)

`see` is called 19 times in 14 scripts: `state_mgr`, `xr_camper`, `xr_combat_camper`, `xr_combat_monolith`,
`xr_combat_zombied`, `xr_conditions` (5), `xr_effects`, `xr_guide`, `xr_logic`, `xr_meet`, `xr_robbers`, `xr_sos`
(2), `xr_wounded`, `xr_zoneguard`; every call is on a creature (`npc`, `self.object`, `self.npc`) [D10].
`visibility_threshold` is called by `xr_reactions` (3) and `xr_talker` (1), `not_yet_visible_objects` by the same
two; no script calls `set_fov`, `set_range`, `fov`, `enable_vision`, `vision_enabled` or
`make_object_visible_somewhen` [D10].

## 10. Worked example (model)

A stalker (`eye_range` 80, `eye_fov` 110, factors 1.0 and 0.05) under `default_weather_06` with no modifier in range
(far plane 350, fog density 0.9, `rs_vis_distance` 1; SS 9.2, `sky` 8.1) [D11], unarmed, looking straight at the
player standing still at *d* = 20 m (α = 0, *v* = 0, λ = 1 assumed):

- effective range factor 1 / (0.05 · 0.9 + 1) · min(80, 350) / 80 = 0.956938; danger set: query far plane and
  reach *R* = 76.555 m; free set: query far plane 61.244, reach 61.244 m [M1];
- increment per second of *dt*: danger 1000 · (76.555 − 20) / (76.555 − 0.2) = 740.68, so the threshold 120 is
  reached after 0.162 s of sight; free 200 · (61.244 − 20) / (61.244 − 0.1) = 134.91, threshold 150 after 1.112 s
  [M1];
- at λ = 0.25 (ℓ^0.5 = 0.5) the times double (0.324 s, 2.224 s) [M1]. **Disputed in review:** λ and ℓ are swapped:
  the case is a light level ℓ = 0.25, giving λ = ℓ^0.5 = 0.5, which doubles the times.

## 11. Not covered

- The renderer's light level of the player's model (5.5) and the motion icon's display (5.2 step 7).
- What the seen records' states hold and how long they count; enemy, danger and item choice (CH-15).
- The cadence of the scheduled update (CH-26); the controller's control (CH-23).
- Saved and loaded records (CH-27): records restored from a save for objects not yet present are resolved when
  those objects appear.

## 12. Unestablished

- The light level ℓ of the player (5.5).
- Which item-handling states let a stalker use its item's factors (3.2 step 1).
- The switch that queues the sight step, and when the queue runs (4.1).
- The time of the previous trace step before the first (4.5).
- Which random generator state the point offsets advance (4.5).
- Whether objects created in play get the seen-by-creatures and obstacle bits from flags other than their spawn
  record's (4.3, 4.6).
- Whether the six unnamed keys of `m_izgoy` are read (1.1; believed not).
- Everything here is static or read from the data: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: the winning copies of `config\` (`system.ltx` tree, `creatures\game_relations.ltx`,
  `weathers\weather_default.ltx`), `scripts\`, `spawns\all.spawn` and `gamemtl.xr`, as extracted for the approved
  `pda-scope` and `collision-damage`; the shipped default `user.ltx`; the approved specifications listed above.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless Ghidra decompilation made for earlier approved
  specifications, read-only headless instruction listings of the vision, memory, eye and relevance routines,
  run-time type information, initial values read from the file) and of `bin\XR_3DA.exe` (its full headless
  decompilation: the engine's sight pass, the ray query, the position history, the weather blend); a single-precision
  model of sections 3 and 5 for section 10. No debugging or execution; the game was not run.
- Checks: `checks/creature-vision/checks.py` (with the `characters-scope`, `stalker-planner` and `collision-damage`
  helpers), run with `python3 -I`; all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- What the scripts' `fov()` and `range()` return on a creature (X 7.4 leaves the unit of `fov()` believed): the raw
  `eye_fov` in degrees and `eye_range` as read or as set by `set_fov`, `set_range`, or an effective value, is not
  stated.
