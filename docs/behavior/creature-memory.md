# Creature memory and enemy choice

Behaviour specification CH-15 (`creature-memory`) of `docs/behavior/characters-scope.md` (cited as `scope`; its
section 2.3 item "Memory and enemy choice", section 5 row CH-15 and its "Gaps found in review", neither of which
concerns this part) for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): what a creature remembers of the objects
it has seen, heard and been hit by, where those records live and for how long, how the memory turns them into the
candidates of three choices (the best enemy, the best danger, the best item) and how each choice is made, the
monsters' own memories of enemies, sounds, corpses and hits, the monsters' detection of anomalies, the memory's part
of a creature's saved state, and the 8 keys `scope` 8 gives CH-15 (`DynamicObjectsCount`, `DynamicSoundsCount`,
`DynamicHitCount`, `ignore_monster_threshold`, `max_ignore_distance`, `species`, `Anomaly_Detect_Radius`,
`Anomaly_Detect_Time_Remember`).

Builds on (not repeated; cited by name and section):

- `docs/behavior/creature-vision.md` (**V**): the seen records and the not-yet records (5.1), the accumulation that
  records a seen object (5.2 step 4), a member's **bit** (5.1), what `see` reads (6), the vision flag (5.2 step 1).
- `docs/behavior/creature-hearing.md` (**H**): the sounds a stalker hands to its sound memory (3.2 step 6) and the
  sources entered in its hit memory (the same step), the sounds a monster hands to its sound memory with a kind number
  (4.1 step 8, 5).
- `docs/behavior/evaluation-functions.md` (**EF**): function 66 and the class index of function 68 with 2 classes, with
  the parameters of its 8.2 (the creature as online member, the candidate as online enemy, both item parameters
  cleared).
- `docs/behavior/script-api-relations-community-and-ranking.md` (**Q**): an entity's team, squad and group and the
  level's entry for them (3); a creature's relation to another object, with the codes `friend` 0, `neutral` 1, `enemy`
  2 and 3 (4); the monster community from `species` (2.1, the key's only reader besides Q 2.1's spawn rule).
- `docs/behavior/script-api-movement-sight-and-memory.md` (**X**): the record classes and members scripts read (7.1 –
  7.3), `best_enemy`, `get_enemy`, the ignore thresholds (8.1), `best_danger` and `danger_object` with the danger
  types and perceive types (8.2).
- `docs/behavior/script-api-object-event-callbacks.md` (**OC**): the enemy callback (7) and the script callback 16
  `hit`.
- `docs/behavior/autosave-timing.md` (**AS**) 3: the suppression counter kept by the enemy choice, the re-choice
  conditions as seen from it, and a stalker's `wounded` state (set by the script method `wounded`).
- `docs/behavior/character-paths.md` (**CP**): a creature's in-restrictions (2.3, the dynamic in-restrictions of 2.3
  last item) and the accessibility of a position under its restrictions (section 3).
- `docs/behavior/level-graph.md` (**LG**): level vertices, a position's vertex cell.
- `docs/formats/sav.md` (**sav**) 7.4: the Creature block (killer id).
- Parts of `scope` 2 cited by part: the stalker planner (CH-17), combat (CH-18), danger reactions (CH-19), monster
  behaviour (CH-22), monster abilities (CH-23), online life (CH-26), saved state (CH-27).

Conventions:

- **Creature**: as `scope` and V: a stalker (class id `AI_STL_S`; `AI_STL` the same), or a monster (an `SM_` class
  id). The trader and the crows have no memory of this kind (V 2.1: the memory is part of the creature's common
  base) [K-2].
- **Living object**: an object with health (stalkers, monsters, the trader, the player); **alive**: health above 0.
  **Human**: the stalker and the player answer human, the trader and every monster not [K-3].
- **Now** is the engine's global clock in milliseconds (V). An **update** is the creature's memory update (V 4.1;
  its cadence is CH-26's).
- An object **being destroyed** is one marked for destruction (H 2.1 step 2). An object's **parent** is the object
  holding it (an item in an inventory).
- **Seen now** by a creature: V 6's `see(obj)`: a seen record of the object exists in the creature's group whose
  visible mask has the creature's bit.
- Arithmetic is single precision (f32) unless stated; times are unsigned 32-bit milliseconds.
- Each fact is **static** (from static analysis of the shipped `bin\xrGame.dll`, 6,246,400 bytes, MD5
  `19938b4b9fa11e3b4b6462ce7e7a12ac`), **measured** (game data and scripts), **believed** (with the reason) or
  **unestablished**. No binary was run [K-1].

**Checks.** Every claim carries a tag [K-*n*]. The checks are one script in the dirty workspace,
`checks/creature-memory/run_all.py` (`python3 -I run_all.py`), reading the full read-only decompilation and the
instruction listing of the game library made for earlier specifications, its run-time type information and its
initial values, the winning copies of `config\` and `scripts\`, and `model.py` beside it, which implements sections
5.2 and 6.4 from this text and reproduces section 11. All checks pass.

## 1. Data (measured)

The 164 creature, trader and `m_izgoy` sections of `scope` 1.2 hold the 8 keys as follows [K-4]:

| Key | Values |
|---|---|
| `DynamicObjectsCount` | 32 in all 163 creature sections (the stalkers' from `[stalker]`, `m_izgoy`'s own, the monsters' from 15 sections `m_…_e`); absent in `m_trader` |
| `DynamicSoundsCount` | 32 in the 94 `AI_STL_S` sections and `m_izgoy`; absent in every monster section |
| `DynamicHitCount` | 32 in the 94 `AI_STL_S` sections (from `[stalker]`); absent in `m_izgoy` and every monster section |
| `ignore_monster_threshold` | 0.0 in 86 `AI_STL_S` sections and `m_izgoy`; 0.8 in the 8 zombied stalker sections (`stalker_zombied` and its descendants); absent in monsters |
| `max_ignore_distance` | 15.0 in 86 `AI_STL_S` sections and `m_izgoy`; 10.0 in the 8 zombied sections; absent in monsters |
| `species` | `human` in 85 `AI_STL_S` sections, `m_izgoy` and `m_trader`, `zombie` in 9 `AI_STL_S` sections; one of 16 monster names in every monster section (Q 2.1) |
| `Anomaly_Detect_Radius` | 15.0 in the 4 sections of class `SM_GIANT` (from `m_gigant_e`); absent elsewhere |
| `Anomaly_Detect_Time_Remember` | 10000 in the same 4 sections; absent elsewhere |

`DynamicSoundsCount` also occurs in `m_rat_e` (class `AI_RAT`, no record, not a creature) [K-4].

## 2. The memory and its storage (static)

### 2.1 Parts

Every creature has one **memory** made of [K-5]:

- three record lists: the **seen records** (V 5.1), the **sound records** and the **hit records** (section 3);
- three choices fed from them: the **enemy choice** (section 5), the **item choice** (section 7) and the **danger
  choice** (section 6).

When the creature's section is (re)loaded the memory reads [K-6]: `DynamicObjectsCount` (V 5.1), `DynamicSoundsCount`
(the sound records' capacity) and `DynamicHitCount` (the hit records' capacity), each a signed integer, 1 when absent;
the enemy choice's **ignore threshold** `ignore_monster_threshold` (1 when absent) and **ignore distance**
`max_ignore_distance` (0 when absent) (X 8.1 sets and restores the same two values). With section 1, a stalker keeps
32 seen, 32 sound and 32 hit records, a monster 32 seen records and 1 of each other kind.

At reinitialisation (V's) the memory empties its sound and hit lists' links, clears the enemy choice's candidates and
choice, the item choice's, and the danger choice's dangers, its ignored list and its time line (6.3), and sets the
last hitter (3.4) to none [K-7].

### 2.2 The group's storage

The three record lists are not the creature's own: they belong to the level's entry for the creature's (team, squad,
group) (Q 3), and all members of that group share them [K-8]:

- the entry's three lists are created when its first member registers and freed when its last member leaves;
- registering a member links its seen, sound and hit memories to the entry's lists; leaving clears the links (the
  seen memory's not-yet records, V 5.1, are cleared with it) [K-8];
- when the first stalker of an entry registers, the entry also gets a **coordinator** (5.4), which every member
  registering while it exists joins (the first stalker included); it is freed when it has no member left [K-9].

A stalker's **bit** (V 5.1) is 1 shifted by its index in the coordinator's member list, the shift taken modulo 32 (a
33rd member gets the first member's bit); a monster has no coordinator and acts on all bits [K-10, V 5.1].

## 3. The records (static)

### 3.1 Common fields

Each seen, sound and hit record holds [K-11]:

| Field | Meaning |
|---|---|
| object | the remembered object (none for a sound without a source) |
| level time | now at the record's last refresh (X 7.1 `level_time`) |
| previous level time | the level time before that refresh (X 7.1 `last_level_time`) |
| enabled | set at every refresh; X 7.3 `enable_memory_object` sets and clears it |
| object's place | the object's level vertex and a position (X 7.1 `object_info`) |
| own place | the remembering creature's level vertex and position (X 7.1 `self_info`) |
| squad mask | the bits of the members that recorded it |

A **place** of an object is its level vertex (−1 when the object has none; the vertex as LG numbers them) and a
position: when the vertex is valid and the object's position lies in that vertex's cell (LG), the object's x and z with
the y of its centre; otherwise the vertex's position with the object's y. Without an object the place is vertex −1 and
(0, 0, 0) [K-12].

A **refresh** of a record by a member, for an object, makes: previous level time ← level time; level time ← now; object;
object's place; own place; enabled ← set [K-13]. Kind-specific fields follow.

### 3.2 Seen records

A seen record also holds the **visible mask** (V 5.1). V 5.2 step 4's "recording" is a refresh with the member's bit
added to both masks [K-14].

### 3.3 Sound records

A sound record also holds the sound's **type** (H's AI sound type) and its **power** (H 3.2's perceived loudness
*p*′). Only stalkers fill them: H 3.2 step 6 hands a sound (source, type, position, *p*′) to the memory, which then [K-15]:

1. does nothing when the source is the stalker itself, is held by it (H 3.2 step 6), or is **seen now** by the stalker;
2. looks for the record of the same source (sounds without a source share one record, of no object);
3. without one, makes a new record by a refresh, with squad mask the stalker's bit, and adds it (below);
4. with one, adds the stalker's bit to its squad mask and refreshes it; for a sound without a source the object's
   place's position then becomes the sound's position (a new record of a sound without a source keeps the place of
   no object, 3.1, until the next such sound).

Either way type and power become the sound's [K-15]. **Adding** a record to a full list (as many records as the
capacity of 2.1) overwrites the record with the smallest level time (the first of equal ones); otherwise the record is
appended [K-16].

A monster's sounds go to its own sound memory (8.2), not to these records; no other path was found that fills a
monster's sound records (**believed** always empty for monsters) [K-17].

### 3.4 Hit records

A hit record also holds the hit's **direction**, **bone index** (16-bit) and **amount** (X 7.1). The memory also keeps
the **last hitter**: the id of the last object that hit the creature, none at first [K-18].

A hit (amount, direction, bone, hitter) reaches the memory [K-19]:

- when a stalker receives a hit while alive and not being destroyed;
- from H 3.2 step 6's shot rule, with amount 0, direction (0, 0, 1) and bone 0 [K-19].

Monsters' hits go to their own memories (8.4); no path fills a monster's hit records (**believed** always empty)
[K-17]. With the creature alive, the memory then [K-20]:

1. does nothing when the hitter is the creature itself;
2. when there is a hitter and |amount| ≥ 10⁻⁷, makes it the last hitter (a heard shot, amount 0, does not);
3. raises OC's script callback 16 `hit` with (creature, amount, direction, hitter, bone) — also for a heard shot;
4. when the hitter is a living object and the creature's relation to it (Q 4) is not `friend` (code 0): looks for
   its record; without one, makes a new record by a refresh with squad mask the member's bit (all bits for a monster)
   and the amount, and adds it as 3.3 does (capacity `DynamicHitCount`); with one, adds the member's bit to its squad
   mask, refreshes it and sets amount ← max(amount, given amount) [K-20]. The given direction and bone are not stored:
   no assignment of them to a record was found, so a record's direction and bone index (X 7.1) are **unestablished**
   (believed whatever the memory held there before) [K-20].

### 3.5 How long records live

No record is forgotten by time: a record leaves its list only [K-21]:

- when a new record overwrites it (3.3, V 5.1);
- at each update: seen records as V 5.2 step 6; sound records whose object has a parent; hit records whose object is
  being destroyed or has a parent;
- when an object is destroyed: while the creature is alive, its seen, sound and hit records of the object are removed
  and the object leaves the enemy, item and danger choices (their candidates, choice and dangers).

So with 32 places a group remembers up to the 32 objects (sounds: sources) most recently refreshed, for as long as
the game runs, unless one of the rules above removes them.

## 4. The memory update (static)

At each update the memory does, in order [K-22]:

1. updates the seen records (V 5.2);
2. removes sound records and hit records as 3.5;
3. for a stalker, notes whether it is in its coordinator's **combat set** (5.4);
4. clears the enemy choice's and the item choice's candidates;
5. **feeds** (below) from the seen records, when the vision flag is on (V 5.2 step 1);
6. feeds from the sound records, then from the hit records, each with the flag of step 3 (monsters: off);
7. updates the enemy choice (5.3); for a stalker then step 8;
8. when the stalker has no enemy or its enemy is a stalker in the `wounded` state (AS 3), and it is in the combat set:
   the coordinator redistributes (5.4: its enemy list is rebuilt and distributed), steps 5 and 6 are run again with
   the flag on, and the enemy choice is updated again;
9. updates the item choice (7), then the danger choice (6.4).

**Feeding** from a list goes through its records in list order. A record takes part when it is enabled and, for a
stalker, its squad mask has the stalker's bit (a monster takes every enabled record). For each [K-23]:

- the record is offered to the danger choice as 6.2 says for its list;
- **seen records**: when the object is a living object and the enemy choice takes it as a candidate (5.1), nothing
  more; otherwise, when the creature is a monster or the object is not a stalker, the object is offered to the item
  choice;
- **sound and hit records**: the same, except that the enemy choice is asked only when the flag of step 3 is on;
  with it off, every such object goes to the item test (monsters: any object; stalkers: any non-stalker object).

Offering a candidate adds it once (a second offer of the same object does nothing) when the choice's candidate test
passes [K-24]. So a stalker that is not in its group's combat set takes enemies only from what its group has seen;
heard and hitting objects become its enemy candidates only while it is in the combat set [K-23].

## 5. The enemy choice (static)

### 5.1 The candidate test

A living object is an enemy candidate of a creature when all of these hold [K-25]:

1. it is alive, has the seen-by-creatures kind (V 4.3) and is not the creature;
2. the creature's relation to it (Q 4) is `enemy` (2) or 3;
3. it has a valid level vertex (one less than the level graph's vertex count) [K-25];
4. for a stalker only: when the stalker is in its coordinator's combat set and the coordinator lists the object, the
   object's assignment has the stalker's bit (5.4) [K-26];
5. the **monster rule**, only when the creature is human and the object is neither human nor **dangerous**: an
   object with score (5.2) ≥ the ignore threshold and distance (between the two positions) ≥ the ignore distance
   fails [K-27];
6. when an enemy callback is stored (OC 7), its result decides; otherwise it passes [K-25].

An object is **dangerous** when the class index of EF's function 68 with 2 classes for (creature, object) is not 0, or
when the creature has a hit record of it [K-28].

Since every score of a non-human object is at least 7,500 (5.2) and the threshold lies in 0 … 1 (X 8.1 limits it;
section 1's values), rule 5 reduces to: a stalker ignores a monster that is not dangerous and is at least the ignore
distance away (15 m, the zombied stalkers 10 m) [K-27, K-4].

### 5.2 The score

A candidate's **score** (lower is better) is [K-29]:

- when the candidate is a stalker in the `wounded` state (AS 3) whose position and level vertex are accessible to the
  creature (CP 3, with radius 0.001): 0 when the creature is a stalker and its coordinator has assigned the candidate to
  it (5.4), otherwise the squared distance between the two positions;
- otherwise *b* + 0.01 · (*f* + *d*²), where *d* is the distance between the positions, *f* the value of EF's
  function 66 for (creature, candidate), and *b* is:

| Case | *b* |
|---|---|
| the candidate is the creature's last hitter (3.4) and the player | 8,500 |
| the candidate is the last hitter, not the player | 9,500 |
| otherwise | 10,000 |

  less 1,000 when the candidate is seen now by the creature [K-29].

Scoring the player marks the creature as counted against the automatic save (AS 3) [K-30].

### 5.3 Choosing

At each enemy-choice update (section 4 steps 7, 8), with *e* the current enemy [K-31]:

1. **Wounded filter**: unless every candidate is a stalker in the `wounded` state, those candidates are removed (the
   others keep their order) [K-31].
2. **Re-choice** happens when: there is no *e*; or *e* is dead; or the **see check** is on and *e* is not seen now; or
   *e* is a `wounded` stalker and not every candidate is a `wounded` stalker [K-32]. The see check is
   on when the choice is made; the stalker's combat (CH-18) turns it off while one of its actions runs and restores it
   [K-33]. Otherwise *e* is kept, whatever the candidates.
3. A re-choice takes the candidate with the smallest score, the first of equal ones; none when there is no
   candidate [K-34].
4. When the new choice *n* differs from *e* and both exist, *e* is kept instead when [K-35]:
   - *n* is the player: the last change was made at this very now (or later);
   - *e* is the player: fewer than 6,000 ms have passed since the last change (last change + 6,000 ≥ now);
   - otherwise: last change + 3,000 ≥ now;
   unless *e* is dead, or *n* is a stalker not `wounded` while *e* is a `wounded` stalker: then *n* is taken. When *n*
   is taken, or one of *n*, *e* is none, the **last change** becomes now [K-35].
5. When the enemy has changed, the creature is told (a stalker then clears two values of its own, whose use is
   CH-17/CH-18's; a monster does nothing) [K-36].

After it, when there is an enemy, the choice notes now as the **last enemy time** and the enemy as the **last enemy**
[K-37]. `best_enemy()` (X 8.1) returns the current enemy [K-38]; X 8.1's `get_enemy` is the fighting logic's.

The suppression counter of AS 3 is kept by this update [K-30].

### 5.4 A stalker group's coordination

Each group of stalkers has a coordinator (2.2) with a **combat set** of members (a mask of member bits) and a list
of the group's enemies, each with a mask of the members it is **assigned** to [K-9, K-26]. A stalker joins the combat
set when its combat planner starts and leaves it when that planner ends (CH-17, CH-18; **believed** from the classes
whose functions do it) [K-39]. The coordinator's redistribution (section 4 step 8) rebuilds the list from its
combat members' enemy choices and assigns enemies, treating `wounded` stalker enemies specially [K-40]. Its rule is
`docs/behavior/stalker-combat.md` 8.3 – 8.5: the routine the coordinator's kill-enemy action runs (the rebuild, the
distribution with its sharing steps or wounded mode), without that action's grenade alarms and reports; section 4
step 8 runs it whatever action the coordinator's planner runs [K-75]. The rebuild asks the candidate test of 5.1
without item 4 [K-76]. This specification uses only its result: the candidate test of 5.1 item 4 and the score 0 of
5.2.

### 5.5 Sharing between stalkers

Two further ways let a stalker take over what another stalker knows [K-72]:

- **Seen allies.** At each of its scheduled updates (CH-26; **believed** from the function's use of the update's
  time), a stalker without an enemy goes through its group's seen
  records that it sees now, in list order; for each that is an alive stalker it does not count as an enemy (5.1
  item 2): when that stalker has an enemy, the enemy is recorded as seen by this stalker as X 7.3's
  `make_object_visible_somewhen` does (V 6), and the pass ends; otherwise, when this stalker has no chosen danger and
  the other has one, a copy of the other's chosen danger is added (6.3) [K-72].
- **Heard allies.** Every sound that reaches a stalker's memory (H 3.2, after its step 1, before its step 2), whose
  sound carries the
  voice data of another stalker, is checked: when the hearer has no enemy and does not count the speaker as an enemy,
  then either the speaker has no enemy, and the speaker's chosen danger is copied as above when the hearer has none;
  or the speaker's enemy is not being destroyed, the hearer counts it as an enemy and both are alive (**believed**:
  the two alive tests are of the speaker and of its enemy): the log gets the line
  `<hearer> : Adding fiction hit by sound info from stalker <speaker>` (the two objects' names) and the
  enemy is recorded as seen by the hearer as above [K-73].

### 5.6 Who sets the thresholds

`stalker_generic.script` sets each stalker's ignore distance and ignore threshold from the keys `max_ignore_distance`
and `ignore_monster` of its logic section's threshold section when present, otherwise restores them (X 8.1) [K-41].

## 6. The danger choice (static)

### 6.1 Dangers

A **danger** holds an object (none allowed), a dependent object (none allowed), a position, a time, a **type** and a
**perceive type** (X 8.2's codes) [K-42]. Two dangers are **the same** when both have no object or objects of one id,
and the same type and perceive type (X 8.2's `==`) [K-43].

### 6.2 Where dangers come from

Feeding (section 4) offers, per record [K-44]:

| Record | Condition | Danger: object, position, time | Type | Perceive |
|---|---|---|---|---|
| seen | the object is a dead living object whose killer id is set (not 65535; **believed** the Creature block's killer id, sav 7.4) | the corpse, its current position, the level time | `entity_corpse` 4 | `visual` 0 |
| sound | type has the bit 0x00080000 (bullet hit) | the source's living object (or none), the record's position, the level time | `bullet_ricochet` 0 | `sound` 1 |
| sound | type has all bits of 0x80200000 (`weapon_shoot`) | the same | `attack_sound` 1 | `sound` 1 |
| sound | type has the bit 0x00010000 (`monster_injure`), and the source is not the player or the player is an enemy (relation 2 or 3) | the same | `entity_attacked` 2 | `sound` 1 |
| sound | otherwise, type has the bit 0x00020000 (`monster_die`) | the same | `entity_death` 3 | `sound` 1 |
| sound | otherwise, the source is a living object of relation `enemy` (2 or 3) | the same | `enemy_sound` 7 | `sound` 1 |
| hit | \|amount\| ≥ 10⁻⁷ and the hitter is not the creature | the hitter, its current position, the level time | `attacked` 5 | `hit` 2 |

The rows of a list are tried in order; the first matching row gives the danger [K-44]. A stalker also gets a danger
when its item choice is offered an explosive (7) whose thrower id is set and is a living object: object the thrower,
dependent object the explosive, position the explosive's, time now, type `grenade` 6, perceive `visual` 0 [K-45].
Besides these and the copies of 5.5, no other source of dangers was found [K-45].

### 6.3 Adding a danger

The danger choice keeps a list of dangers, a list of **ignored** object ids and a **time line** (0 at first). Adding a
danger [K-46]:

1. when the creature currently has an enemy (5.3) and the danger has an object, the object's id joins the ignored
   ids (once);
2. the danger is **useful** when it has no object, or has a dependent object, or its object's id is not ignored — and
   its time ≥ the time line; a danger that is not useful is dropped;
3. a useful danger replaces the same danger (6.1) when the list has one, otherwise it is appended [K-46].

So while the creature has an enemy, every danger from an object (without a dependent object) is dropped and that
object is ignored for good (until reinitialisation; the ignored ids are saved, section 9) [K-46].

### 6.4 Choosing

At each update (section 4 step 9) [K-47]:

1. dangers older than the time line, or no longer useful, are removed; a removed `entity_corpse` danger's corpse id
   joins the ignored ids;
2. the danger with the smallest score is chosen (the first of equal ones), none when the list is empty. The score is
   (now − time) + 10 · *k* (the age in ms as unsigned, plus a weight):

| Type | *k* |
|---|---|
| `grenade` 6, `enemy_sound` 7 | 1,000 |
| `entity_attacked` 2, `attacked` 5 | 2,000 |
| `entity_corpse` 4 | 2,250 |
| `attack_sound` 1 | 2,500 |
| `bullet_ricochet` 0, `entity_death` 3 | 3,000 |

`best_danger()` (X 8.2) returns the chosen danger [K-48]. So a grenade or an enemy's sound outranks an `attacked`
danger less than 10 s
younger, and a 14 s old enemy sound still outranks a fresh `attack_sound` (24,000 against 25,000).

The time line is set only by the stalker's planner actions (CH-17 – CH-19): its combat planner sets it to now +
3,000 ms when it ends, and another action to now when it ends while the stalker has an enemy (**believed** from the
classes whose functions do it) [K-49].

## 7. The item choice (static)

An object offered to the item choice (section 4) is a candidate [K-50]:

- for a **stalker**, when it exists, has the seen-by-creatures kind (V 4.3), the stalker is not being destroyed and has
  no parent, the object's position and level vertex are accessible to the stalker (CP 3), its vertex is valid, and,
  when it is an inventory item, it passes two tests of the item (one answered by the item's kind and one flag of its
  state; **unestablished** which); then, being an inventory item, it must pass the same two tests again, the
  stalker's own item tests (**unestablished** here; CH-6, CH-20) and not be a bolt;
- for a **monster**, when its position and level vertex are accessible to the monster (CP 3) and it is a dead living
  object (a corpse); nothing else is tested.

The choice takes the candidate with the smallest score: for a stalker the squared distance (a value below 10⁻⁷ counts
as 0.001), for a monster 0 (so the first candidate) [K-51]. The memory also has a step that drops the chosen item
when it is no longer accessible (its vertex or position, CP 3), run only while the creature is alive; when it runs
is **unestablished** (no direct caller was found) [K-51]. X's `best_item` returns it; no shipped script
calls it [K-52].

## 8. Monsters' own memories (static)

A monster has four memories of its own besides section 2's, updated at each of its updates after section 4, in this
order: enemies, sounds, corpses, hits [K-53].

### 8.1 Enemy memory

Records: object, position, level vertex, time, **value** [K-54].

- At each update, every candidate of the monster's enemy choice (5.1) that the monster sees now is entered: a new
  record, or its existing one updated with the object's position, vertex and time now [K-54].
- A monster hit by a living object of relation `neutral` (1) enters that object too [K-55]. (Other abilities enter
  objects as well: CH-23.)
- A monster that sees another alive monster that is not its enemy (V 4.4's routine; not when its own
  `skip_transfer_enemy` flag is set) takes over that monster's enemy (8.5) with the other's remembered vertex and
  time: as a new record, or into its record only when the given time is later than the record's [K-74].
- Records are removed when the object is gone, dead or being destroyed, belongs to the monster's team, or is older
  than the **memory time**: 20,000 ms, for the bloodsucker 40,000 ms [K-56].
- Each remaining record's value becomes (*r*³ + 1) / (*d* + 1), with *r* the monster's relation code to it (Q 4; 2 for
  an enemy) and *d* the distance from the monster to the recorded position [K-57].

### 8.2 Sound memory

Records: source, kind (H 5), position, power, time, **value** [K-58]. A sound handed on by H 4.1 step 8 is kept
unless its kind is 18 or above 13, or it is a `monster_step` (kind 10) without a source; it replaces every record of
the same source and kind not newer than it, and is appended when there is none (no capacity limit) [K-58].
**Disputed in review:** it is appended whenever it replaced no record, which includes the case where records of the
same source and kind exist but all are newer than it (the list then holds both). At each
update records whose source is being destroyed or dead, or older than 20,000 ms, are removed, and each record's value
becomes 2 · (25 · ⌊power⌋ − ⌊age in s⌋) + 144 − ⌊*d*⌋, with *d* the distance from the monster to the recorded position
(⌊ ⌋ the integer part) [K-59]. The best sound is the one of greatest value (the first of equal ones); the monster
notes whether its kind is below 8 (a dangerous sound) or not (CH-22 reads both) [K-60].

### 8.3 Corpse memory

Records: object, position, level vertex, time [K-61]. At each update every candidate of the monster's item choice (7)
that it sees now and that is a dead living object is entered (new, or updated with position, vertex and time now);
records are removed when the object is gone, alive or being destroyed, older than 20,000 ms, or its remaining food is
below 1 (**believed** the food the eating of CH-22 takes) [K-61]. The **corpse choice** takes the nearest accessible
recorded corpse (CP 3) and keeps it until its food is below 1 [K-62].

### 8.4 Hit memory

Records: hitter, time, a value given with the hit (**unestablished** what), the monster's own position at the hit
[K-63]. A hit while alive enters the hitter (replacing its record, or appended) [K-63]; at each update records older
than 50,000 ms, or whose hitter is a dead living object, are removed [K-63].

### 8.5 The monster's enemy

After its memories, the monster takes as its enemy the enemy-memory record of greatest value among those whose
position is accessible to it (CP 3), or, when none is accessible, of greatest value among all (above 0); unless its
enemy is held fixed (a flag its abilities set, CH-23; **believed**), which it then keeps while that object is alive
and not being destroyed [K-64]. When
a sound record of the enemy is newer than the enemy record, the sound's position and time replace the remembered ones
[K-64]. What the monster derives from it (its movement relative to the monster, the time it has been seen) is CH-22's.
This enemy is not `best_enemy()`'s (that is section 5's) [K-38].

### 8.6 Anomaly detection

A monster has an **anomaly detector** with a radius `Anomaly_Detect_Radius` (15 when absent) and a remember time
`Anomaly_Detect_Time_Remember` (u32, ms; 30,000 when absent), read when the monster's section is loaded [K-65]. While
the detector is **active** [K-66]:

- an anomaly (an object of the zone kinds) that comes within the radius of the monster's position (**believed**: the
  monster's contact query reports each object newly within the radius), whose restrictor
  type (CP 1) is not 3, that is not already among the monster's in-restrictions (CP 2.3) and not already listed, is
  listed with time 0;
- at each update: the listed anomalies with time 0 get time now and are added together to the monster's dynamic
  in-restrictions (CP 2.3); those listed longer than the remember time are removed from the in-restrictions and the
  list [K-66]. **Disputed in review:** only the listing (the first item, the query within the radius) depends on the
  detector being active; this per-update step runs at every monster update while the list is not empty, active or
  not, so anomalies listed before the detector is turned off still get their time and expire.

The detector is turned on when the monster's state handling (CH-22) starts and off when it stops (**believed** from
the functions that set it) [K-67]. With section 1, the four giant sections use 15 m and 10,000 ms; every other monster
15 m and 30,000 ms.

## 9. The memory in the saved state (static)

A creature's saved state (CH-27 places it) holds, when the creature is alive, in this order [K-68]:

1. its seen records: a `u8` count, then
   per record: `u16` object id, `u32` object's vertex, 3 × `f32` object's position, `u32` own vertex, 3 × `f32` own
   position, `u32` now − level time, `u32` now − previous level time (both 0 when the level time is later than now),
   `u32` visible mask;
2. its sound records: the same fields, then `u32` type and `f32` power;
3. its hit records: the same fields, then 3 × `f32` direction, `u16` bone index and `f32` amount;
4. the danger choice's ignored ids: `u32` count, then `u16` each.

A record's count is the list's length truncated to 8 bits [K-68]. Loading (when alive) rebuilds each record with
squad mask all bits, enabled, and level time and previous level time set to now **plus** the saved values (not
minus) [K-69]; a record whose object is not online yet is completed when that object appears (V 11) [K-69].

## 10. Scripts (measured)

`best_enemy` is called 55 times in 23 scripts: `gulag_agroprom` (2), `gulag_bar` (3), `gulag_dark_valley`,
`gulag_escape` (2), `gulag_military` (3), `gulag_pripyat`, `gulag_radar` (2), `sound_theme`, `state_mgr` (2),
`state_mgr_animstate`, `xr_assistance`, `xr_camper` (4), `xr_combat` (3), `xr_combat_camper` (5),
`xr_combat_monolith` (8), `xr_combat_zombied` (3), `xr_conditions` (7), `xr_danger`, `xr_heli_hunter`,
`xr_motivator`, `xr_rest`, `xr_robbers`, `xr_use` [K-70]. `memory_time` is called only by `xr_camper` (twice: of its
best enemy and of its remembered enemy), which also calls `memory_position` twice [K-70]. `best_danger` is called by 7
scripts; `enable_memory_object` by `xr_combat_camper`, `xr_combat_ignore` and `xr_combat_monolith`; the enemy
callback by `xr_combat_ignore`; the ignore thresholds by `stalker_generic` (5.6); no script calls `best_item`,
`memory_visible_objects`, `memory_hit_objects` or `memory_sound_objects` [K-70].

## 11. Verification facts (model)

Computed by `model.py` from sections 5.2 and 6.4 [K-71]:

| Case | Result |
|---|---|
| A stalker scores a dog 10 m away, *f* = 84.9688 (EF 9), not its last hitter, not seen now | 10,000 + 0.01 · (84.9688 + 100) = 10,001.849688 → f32 10001.849609 |
| the same, seen now | 9,001.849688 → f32 9001.849609 |
| the player 30 m away, last hitter, seen now, *f* = 50 | 8,500 − 1,000 + 0.01 · (50 + 900) = 7,509.5 |
| a `wounded` stalker 20 m away, accessible, not assigned | 400 (chosen before every non-wounded candidate within 86 m) **Disputed in review:** the parenthesis contradicts 5.3 step 1: while any candidate is not a `wounded` stalker, the `wounded` stalkers are removed before choosing, so a `wounded` stalker is never chosen over a non-wounded candidate; the score 400 only ranks it among `wounded` stalkers |
| dangers at now = 60,000: `enemy_sound` of time 40,000; `attack_sound` of time 59,000 | 30,000 and 26,000: the `attack_sound` is chosen |
| `grenade` of time 59,500 against `attacked` of time 60,000 | 10,500 against 20,000: the grenade |
| a monster's enemy record 9 m away, relation 2 | value 9 / 10 = 0.9 |
| a monster's sound record: power 1, age 3 s, 12.5 m away | 2 · (25 − 3) + 144 − 12 = 176 |

## 12. Unestablished

- Which item flag the item choice tests (7), and what the value of a monster's hit record is (8.4).
- The direction and bone index a hit record holds (3.4: the hit's are not stored).
- When the step that drops an inaccessible chosen item runs (7).
- Whether any path fills a monster's own sound and hit records of section 3 (believed none).
- The two values a stalker clears when its enemy changes (5.3 step 5).
- Exactly which planner actions and monster states switch the see check, the time line and the anomaly detector
  (5.3, 6.4, 8.6; believed as stated).
- Everything here is static or read from the data: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: the winning copies of `config\` (the `system.ltx` tree) and `scripts\`, as extracted for the approved
  `pda-scope`; the approved specifications listed above.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless read-only Ghidra decompilation and instruction
  listing made for earlier approved specifications, run-time type information, initial values read from the file),
  with the coordinator's redistribution as far as section 5.4 states it;
  a single-precision model of sections 5.2 and 6.4 for section 11. No debugging or execution; the game was not run.
- Checks: `checks/creature-memory/run_all.py` (with `x.py` and `model.py` beside it and the `stalker-planner`,
  `creature-hearing`, `creature-vision`, `game-object-basics` and `characters-scope` helpers), run with `python3 -I`;
  all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- When a stalker's item choice is offered an explosive, the stalker also passes it to its group's shared combat data (believed the coordinator of 5.4):
  an explosive that is an inventory item is registered there with the time now, and one with a thrower is reported
  there with that thrower; what the coordinator does with them is not described (believed CH-18's or CH-19's).
- 8.5: when a newer sound record of the enemy replaces the remembered position and time, the remembered level vertex
  becomes −1; the text omits the vertex.
