# Script API: script zones and smart zones (`ce_script_zone`, `ce_smart_zone`)

How the shipped S.T.A.L.K.E.R.: Shadow of Chernobyl binaries (Russian edition) spawn, update and destroy
objects of the two client classes `ce_script_zone` and `ce_smart_zone`, beyond the general spawning, update and
destroying of a client object (spec L 5). It answers, for these classes, what the approved specs leave open:
what of the spawn data they read, whether they register as level restrictors, whether their spawning can fail,
how their binder's `net_spawn` result is taken (L 5.1, L's review gap 1), and where their update, release
notice and destroying differ from the general ones. It also states how a script zone tracks the objects that
touch it, which is when the engine raises the callbacks `zone_enter` and `zone_exit` (spec O 4).

Builds on (not repeated here):

- Spec L, `docs/behavior/script-api-object-binders.md` (cited as **L**): the general spawning (its 5.1), update
  (5.2), saving (5.3), release notices (5.5), destroying (5.6) and the failed-spawn handling of the level (5.1).
- Spec M, `docs/behavior/script-api-game-object-basics.md` (cited as **M**): engine objects and handles (2.1),
  the restrictor kind (2.2), the restrictor test `inside` (6.2), the client classes (10.3).
- Spec O, `docs/behavior/script-api-object-event-callbacks.md` (cited as **O**): the callback ids 4
  `zone_enter` and 5 `zone_exit`, the callback table and how the engine calls an entry (3, 4).
- Spec C, `docs/behavior/script-api-class-ids-and-the-object-factory.md` (cited as **C**): class ids and the
  client class of each (3.3), the factory (6).
- `docs/behavior/character-paths.md` (cited as **CP**): restrictor types and the registration of restrictors
  (1.1, 2.1); accessible vertices and positions (3.3, 3.4), a character's border (3.6) and its disabling (5 step 1).
- `docs/formats/sav.md` (cited as **sav**): the Shape block and the restrictor type (7.4.1, 7.4.2).
- `docs/behavior/object-visibility.md` (cited as **OV**): the engine's spatial index of objects (2).
- `docs/behavior/environment-hits.md` (cited as **EH**): which objects an anomalous zone holds (4.1).
- `docs/behavior/console-log.md` (cited as **CL**): the unhandled-exception occasion (3.3).
- `docs/behavior/creature-memory.md` (cited as **CM**): the monsters' enemy memory and its taking over of another
  monster's enemy (8.1), the monster's enemy (8.5).
- `docs/behavior/level-graph.md` (cited as **LG**): a vertex's cell, packed column and row and validity
  (conventions), the accessibility bits (2.2), a creature's current vertex (2.3), the walk to a point (3.2).

Conventions:

- Binaries: `bin\xrGame.dll` (6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`), "the game library";
  `bin\XR_3DA.exe` (1,636,424 bytes, MD5 `ba3ad0127bff6619ed991a7c82d8b946`), "the engine executable" [SZ-0].
  Game files are the winning copies of the root archives `gamedata.db0` … `gamedata.dbd`; scripts are those of
  `scripts\`.
- An **object** is an engine object of the level (M 2.1). A **script zone** is an object of the client class
  `ce_script_zone`, a **smart zone** one of `ce_smart_zone`, a **plain restrictor** one of `CSpaceRestrictor`.
  **Spawning**, **destroying**, the **scheduled update** and the **release notice** are L's; "the general
  spawning" (update, …) is that of L 5 for a client object. The **binder** is the attached binder of L.
- A **shape** is the restrictor's list of spheres and boxes from the Shape block (sav 7.4.1); a box is the 4×3
  transform of the block, its corners at ±0.5 along each of its three axes from its centre. "Mapped" means
  transformed by an object's transform (its placement in the level).
- Each fact is **measured** (from the game files), **static** (from static analysis of the binaries, not
  observed at run time), **believed** (inferred; the reason is given) or **unestablished**. No binary was run.
- Checks: `checks/script-zones/run_all.py` in the dirty workspace (`python3 -I run_all.py`; it runs `data.py`
  for the measured facts, `rev.py` for SZ-12 to SZ-17, `rev2.py` for SZ-18 to SZ-25 and `rev3.py` for SZ-26 to
  SZ-31, and reads the cached output of read-only headless static analysis beside it). Each claim carries the tag
  of the check lines that reproduce it, [SZ-*n*]; the run prints `ALL PASS 171`.
- An **access violation** is a read or write of memory the process cannot access. The lowest 64 KB of a Windows
  process's address space are never accessible (documented, Microsoft), so a read through an absent object (a
  null reference) at a small offset is one.

## 1. The classes and their class ids

| Class id | Section (`config\`) | Client class | Simulation object |
|---|---|---|---|
| `SCRIPTZN` | `script_zone` | `ce_script_zone` | the space-restrictor kind (sav 7.4.2 "restrictor") |
| `SMRTZONE` | none | `ce_smart_zone` | the smart-zone kind (sav 7.4.2 "smart zone") |
| `SMRTTRRN` | `smart_terrain` | `ce_smart_zone` (script registration) | `smart_terrain.se_smart_terrain` |
| `RE_SPAWN` | `respawn` | `ce_smart_zone` (script registration) | `se_respawn.se_respawn` |

The engine's factory entries of `SCRIPTZN` and `SMRTZONE` make the client and simulation objects of the
first two rows; `scripts\class_registrator.script` names `ce_smart_zone` as the client class of `SMRTTRRN` and
`RE_SPAWN` (C 3.3), and no shipped registration names `ce_script_zone` [SZ-2]. Both script server classes
derive from `cse_alife_smart_zone`, whose engine simulation object derives from the space-restrictor one
[SZ-2]. The three configuration sections are the only ones with these class ids [SZ-1].

Both client classes derive from the plain restrictor class `CSpaceRestrictor`, so their objects have the
restrictor kind (M 2.2); a script zone has in addition a **contact part** (section 5) [SZ-2]. A smart zone
behaves exactly as a plain restrictor except that it is scheduled (section 3) [SZ-3]. Where the three classes
differ from one another, other than in their destructors [SZ-3]:

| Behaviour | Plain restrictor | Smart zone | Script zone |
|---|---|---|---|
| spawning | restrictor spawning (2.1) | restrictor spawning | its own (2.2), around the restrictor spawning |
| scheduled (gets scheduled updates) | no | yes | yes |
| scheduled update | — | the general one | its own (4.2) |
| release notice | the general one | the general one | its own (5.5) |
| the query of section 7 | yes | yes | no |

Destroying (section 6), saving, loading and save relevance (L 5.3: asked of the binder) are the same for all
three [SZ-3].

## 2. Spawning (static)

### 2.1 The restrictor spawning

A smart zone's spawning (and a plain restrictor's) runs, in order [SZ-4]:

1. The restrictor's level-space shapes (those `inside`, M 6.2, derives when first needed) are marked out of date,
   so the next test derives them again from the new placement.
2. The spawn data's simulation object must be of the space-restrictor kind or one derived from it (every kind of
   section 1 is); otherwise, and when the spawn data has no simulation object, an **assertion failure**
   (believed: it ends the game, as in the other specifications; the game was not run). No shipped spawn data
   reaches it (believed, from section 1's pairing of client and simulation objects).
3. The **restrictor type** (sav 7.4.2) is read from the simulation object and kept.
4. The collision shape is made from the simulation object's shape: each sphere and box, in the order of the
   Shape block (a shape type other than 0 and 1 adds nothing). Its **bounds** are then computed (section 5.1).
5. The general spawning (L 5.1: identity and place, registration among the level's objects, the binding and the
   binder's `reload`, `reinit`, `load`, the engine's remaining work, the binder's `net_spawn`). It does not make
   a second collision shape from the section's `cform`, which it does only for an object without one [SZ-4].
   Scheduling (section 3) is part of it.
6. If the general spawning returned false: the restrictor spawning returns false at once (steps 7 – 9 are not
   done).
7. The object is made **disabled** and **invisible** (so it is not among the collision candidates of section
   5.2, and not drawn) [SZ-4, SZ-7].
8. If the level graph is loaded (the level's `level.ai`, [SZ-4]) and the restrictor type is not 3, the
   restrictor is **registered** by its name as CP 2.1 describes (type 1 to the default out-list, type 2 to the
   default in-list, type 0 to neither) [SZ-4].
9. It returns true.

### 2.2 The script zone's spawning

A script zone's spawning first empties its contact list (section 5.4), then runs the restrictor spawning of 2.1
and returns its result [SZ-5]. (A newly made object's list is already empty; the step matters only if the same
object were spawned again, **believed** never: a later spawning makes a new object, L 5.1.)

### 2.3 Failure and the binder's `net_spawn` result

For both classes the binder's `net_spawn` result is the spawning's result: when it is false (or the general
spawning is false for any other reason), the spawning is false, the zone is neither disabled, made invisible nor
registered, and the level then runs its failed-spawn handling of L 5.1 (destroying, deletion, the log line)
[SZ-4, SZ-5]. That destroying runs the unregistration of section 6 under its usual condition (restrictor type 0,
1 or 2, level graph loaded) although the spawning never registered the restrictor.

**Unregistering a restrictor that was never registered** (static) [SZ-16]. Besides the default lists of CP 2.1,
the level keeps a **table of restrictions** keyed by restriction text. An entry is put under a restrictor's name
when it is registered (types 0, 1 and 2 alike) and again when it is unregistered (below); an entry is put under a
text when a restriction text that has none is looked up (**believed**: the characters' restriction texts of
CP 2.2, normalised, so that a character whose combined out- or in-text is exactly one name puts one under that
name; the callers of the lookup were not followed). Such a lookup first runs a **collection**, and each
unregistration runs one at its end: it removes every entry that nobody holds, that was last released at least
300,000 units of the engine's time before (believed milliseconds: 300 s) and whose restriction answers no to a
query of its own. The query is asked of the restriction the entry holds: an entry put by a registration holds a
restriction of the registered restrictor's own shape, which answers yes, so the collection never removes it; an
entry put by a lookup or by an unregistration holds a composed restriction, which answers no [SZ-23].
Unregistering a restrictor runs, in order:

1. The table's entry under the restrictor's name is looked up and removed. When there is none, an **exception** is
   raised (the C++ standard library's out-of-range error for an invalid table position) and the steps below are
   not done. No exception handler lies between it and the engine's top-level handling [SZ-24, SZ-18]: no routine
   of the game library from which the unregistration (or the raising removal) is reached installs one, nor does
   the level's spawn routine (which is not reached from a scheduled update, 5.2); the engine's frame loop, object
   destroying, object-list, application and level routines install none; its entry routine has one that takes
   only a stack overflow (exception code `0xC00000FD`). So the exception reaches the
   unhandled-exception occasion of CL 3.3 (**believed** for the last step: the C runtime's start-up passes an
   exception that no handler took to the engine's top-level handling, as for any crash), and the game does not
   go on (**believed**: it ends; how is not established here).
2. Every item equal to the name is removed from the default out-list; only if none was, from the default in-list.
   When one of them changed, every character's restrictions are computed again (CP 2.1).
3. A new entry for the name is put in the table.
4. The collection runs.

So the destroying after a failed spawning raises the exception unless the table holds an entry under the zone's
name: one left by a character's lookup of exactly that name, or by an earlier registration or unregistration of a
restrictor of that name, not yet collected. With such an entry, the unregistration replaces it and changes
nothing else (the name is in neither default list, names being unique within a level, CP 2.1).

So a spawning of these classes fails exactly when the general spawning fails; the assertion failure of 2.1 step 2
ends the game instead.

### 2.4 What of the spawn data is read

Of their own, these classes read only the simulation object's shape and restrictor type (2.1 steps 3, 4) [SZ-4];
everything else is the general spawning's (L 5.1). Measured spawn data (`spawns\all.spawn`) [SZ-1]:

| Class id | Records | Restrictor type 0 | Restrictor type 3 | Shapes |
|---|---|---|---|---|
| `SMRTTRRN` | 282 | 226 | 56 | 244 one sphere, 36 one box, 1 two boxes, 1 two spheres |
| `RE_SPAWN` | 94 | 74 | 20 | 72 one sphere, 22 one box |
| `SCRIPTZN` | 1 | 0 | 1 | one box |

No record has class id `SMRTZONE`, and no record of these class ids has restrictor type 1 or 2 [SZ-1]. So the
smart zones of type 0 are registered restrictors (named only by the characters that name them, CP 1.1), those of
type 3 and the one script zone are not registered.

## 3. Scheduling (static)

The engine asks each object at spawning whether it is scheduled; if so its spawning registers it with the
scheduler, and its destroying unregisters it [SZ-3]. A plain restrictor answers no; smart zones and script
zones answer yes (as a general client object does) [SZ-3]. So smart and script zones get scheduled updates, and
with them their binders' `update(delta)` (L 5.2); a plain restrictor and its binder get none. How often an object
is scheduled is the scheduler's (L 5.2, **unestablished**).

## 4. Update (static)

### 4.1 Smart zone

The smart zone's scheduled update is the general one (L 5.2: the engine update, then the binder's `update`)
[SZ-3].

### 4.2 Script zone

The script zone's scheduled update runs the general update first (so the binder's `update`), then the contact
update of section 5.3 [SZ-7].

## 5. A script zone's contacts (static)

### 5.1 The bounding sphere

When the collision shape is made (2.1 step 4), its bounds are computed in the object's own space [SZ-8]:

- the **bounding box** of all its shapes: a sphere contributes its centre ± its radius on each axis, a box its
  eight corners;
- the **bounding sphere**: when the shape is exactly one sphere, that sphere; otherwise (several shapes, or any
  box) the centre of the bounding box and half its diagonal as radius. (A shape with no entry leaves it
  **unestablished**; no shipped record has one, [SZ-1].)

### 5.2 Candidates

Each contact update takes as **candidates** the objects found by one query of the engine's spatial index (OV 2):
entries of kind value 4 whose index sphere's axis-aligned box (centre ± radius) meets the axis-aligned box of
half-size *r* around **c** (both tests inclusive), where **c** is the zone's bounding-sphere centre mapped by its
transform and *r* that sphere's radius (not scaled); of these, an object is kept when the distance from **c** to
its index-sphere centre (OV 2.2) is less than *r* plus its index-sphere radius [SZ-7, SZ-12]. The candidates are
taken in the order of 5.2.2. An object's entry has kind value 4 exactly while the object is enabled and has a
collision shape: making an object enabled sets it when the object has a collision shape at that moment, making it
disabled clears it, and nothing else sets it; the kind word of a new object is empty [SZ-7, SZ-13]. Plain, smart
and script zones are disabled at spawning (2.1 step 7) and nothing in 5.2.1 enables them, so none of them is a
candidate and a zone is never its own (**believed**: the enablings found are those of 5.2.1). Anomalous zones and
level changers, also restrictors, are enabled (5.2.1) and so are candidates.

An object's index sphere is the centre and radius it answers (5.4), placed at its spawning and set anew at each
update of its place; places are updated only by each object's place update in its client and scheduled updates,
as OV 2.3 gives, never before a query [SZ-14, SZ-25]. The restrictor kinds, the further anomaly kind, ladders, the
multiplayer observer and hanging lamps answer without reading a model (OV 2.2; 5.4) [SZ-14]. Every other kind,
the human characters included (their centre is the default one and their radius starts from the default radius),
reads its model's bounding sphere with no test that the object has a model [SZ-14, SZ-18]. An engine object has no
model until a non-empty visual name makes one [SZ-18]. So an object of such a kind without a model, when it is
placed at its spawning, reads its centre (the first of the two answers asked) through the absent model: an
**access violation** (static) [SZ-18]. No exception handler lies on the paths to it [SZ-18]: spawning is reached
only from the level's spawn routine, which runs in the level's per-frame step, the game's handling of engine
events, the level's connection loop and disconnection and one load step; no routine of the game library from
which the spawning or the spawn routine is reached installs a handler, nor do the engine's frame loop, its object
spawning and placing, or its application and level routines; the engine's entry routine has one that takes only
a stack overflow. (The scheduler has a handler that takes every exception raised in an object's scheduled update:
it writes `Scheduler tried to update object %s` to the log, flushes the log and goes on with the next object,
without scheduling the failed one again; none of the starting points above is a scheduled update.) So the access
violation reaches the unhandled-exception occasion of CL 3.3 (**believed** for the
last step, as in 2.3; and **believed** for the load step, whose caller was not followed), and the game does not go
on (**believed**: it ends; how is not established here). Whether any shipped object is such a one is
**unestablished**.

#### 5.2.1 Which objects have kind value 4 (static)

**Collision shapes.** An object has a collision shape when [SZ-13, SZ-4]:

- its configuration section has a `cform` key: the engine's spawning, when the object has no collision shape yet,
  makes one built on the object's model skeleton; the key's value is not read. Measured: 485 sections of 97 class
  ids have the key, every value `skeleton` [SZ-13];
- it is a restrictor kind: the shape of its spawn data (2.1 step 4), made by its spawning; level changers
  (`LVL_CHNG`) and team bases (`Z_TEAMBS`) make theirs the same way;
- its spawning makes a skeleton shape of its own (replacing any earlier one): physic objects (`O_PHYSIC`, and
  destroyable objects `P_DSTRBL`, which spawn as physic objects), physics skeleton objects (`P_SKELET`), breakable
  objects (`O_BRKBL`), torches (`D_TORCH`, `TORCH_S`), and hanging lamps (`O_HLAMP`) only when they have a model.

The engine's destroying deletes the collision shape (section 6).

**Enabling at spawning.** These kinds are enabled by their spawning, once the spawning below theirs succeeded
[SZ-13]:

| Kind | At spawning |
|---|---|
| creatures: every client class built on the monster kind (20 classes: the mutants and the stalkers) | enabled |
| psy-dog phantoms (`AI_DOG_F`, one of those 20) | then disabled again; enabled later when they appear (below) |
| traders (`AI_TRADE`, `AI_TRD_S`), crows (`AI_CROW`), phantoms (`AI_PHANT`), script objects (`SCRPTOBJ`), projectors (`O_SEARCH`) | enabled |
| the player's character (`O_ACTOR`) | enabled when bit 0x01 of its spawn data's flags (sav 7.2, "local") is set, as in the player's record (0x0029); always when the game type is other than 0 and 1 (believed: the multiplayer types) |
| every item (68 client classes: weapons, ammunition, grenades and rockets, artefacts, outfits, devices, torches, food, medicine, documents and other inventory items) | enabled |
| anomalous zones (every anomaly kind) | the restrictor spawning disables them (2.1 step 7), then they are enabled |
| level changers (`LVL_CHNG`) | enabled |
| physic, destroyable, physics skeleton and breakable objects | enabled |
| hanging lamps (`O_HLAMP`) | enabled exactly when they have a collision shape (so only with a model) |
| cars (`C_NIVA`, `SCRPTCAR`), helicopters (`C_HLCPTR`, `C_HLCP_S`), inventory boxes (`O_INVBOX`), mounted weapons (`W_MOUNTD`), stationary guns (`W_STMGUN`) | enabled |
| plain, smart and script zones | disabled (2.1 step 7) |

**Later changes.** An item is disabled when it is attached to a parent (taken into an inventory or a hand, or put
into an inventory box) and enabled again when it is made independent (dropped), unless a flag of the item's own
is set [SZ-13]. Each item's reinitialisation at spawning (L 5.1) clears the flag; only two things set it, both when
the item is made independent while it is **not useful** [SZ-22]:

- an **eatable item** (class ids `II_FOOD`, `II_BOTTL`, `II_MEDKI`, `II_BANDG`, `II_ANTIR`) is useful when its
  section's `can_take` is true (true when the key is absent) and its **portions left** are not 0. The portions left
  are set to the section's `eat_portions_num` at spawning; each use takes one while they are at least 1 and sets
  them to 0 otherwise. A not useful eatable item made independent is made invisible and disabled and gets the flag;
- an **ammunition box** (class ids `AMMO`, `A_VOG25`, `A_OG7B`, `A_M209`) is useful while it holds rounds (its
  count of rounds is not 0). A not useful box made independent gets the flag and, when the object is local (bit
  0x01 of its spawn data's flags, sav 7.2) and is not already being destroyed, asks once for its own destruction
  (a destroy event).

So such an item stays disabled (and invisible) after it is dropped. An item spawned with a parent is enabled by its spawning and
disabled when attached (**believed**: the attaching follows the spawning). Network copies of objects (multiplayer
only) are enabled when their state is received. The game library has 67 places that enable or disable objects
[SZ-13]; besides the above, objects are disabled and enabled again in breaking physics objects, exploding
objects, thrown grenades and rockets and a few weapons' own ray tests; when those happen is **unestablished**
here. Kinds not named in this section are not enabled by any place found (**believed**).

**Psy-dog phantoms.** A phantom's spawning keeps an object id from its spawn data's monster part, notes the
engine time, and leaves the phantom invisible and disabled [SZ-21]. A **psy dog** is an object of the client class
of `AI_DOG_P` and `SM_DOG_P` (script name `CPsyDog`) [SZ-21].

*When the decision step runs.* The phantom's decision step is run only by its scheduled update (the monsters'
one), after the general creature update that begins it, when all of these hold [SZ-26]. **Disputed in review:** the
step is not run after the general creature update but inside it, partway through it (the conditions below are
tested there, and the rest of that update follows the step).

- the time the update is given (milliseconds, taken as unsigned, × 0.001, rounded to single precision) is at most
  3 s;
- the phantom is local: bit 0x01 of its spawn data's flags (sav 7.2) was set at its spawning;
- it is not under script control (the state the script method `get_script` reports); under script control the
  script's action step runs instead;
- the engine's frame number (a counter raised by one each frame) is greater than the frame number noted at its
  spawning, so the step never runs in the frame of the spawning. (A global value added to the noted number is
  never written, so 0.) That nothing else writes the noted number is **believed** (no other writer of it was found).

How often the phantom gets scheduled updates is the scheduler's (L 5.2, **unestablished**). No other path to the
step was found (**believed**: the other scheduled updates that call a step in the same way are the trader's and the
stalker's) [SZ-26, SZ-31].

*The step.* Until the phantom appears, each run of its decision step does, in this order [SZ-21, SZ-27]:

1. Nothing at all, once the id has been dropped (step 3). **Disputed in review:** the condition is that the kept
   id is 65535 (none); step 3 does not set it (see there), so this holds for an id that is 65535 from the spawn
   data, or that something not described here sets so.
2. The monster kind's step, only while the phantom's health is above 0 and it is not being destroyed. Among other
   things it updates the phantom's memories and chooses its enemy (CM 8.5) [SZ-27]; the rest of it is monster
   behaviour (`characters-scope` CH-22), not described here.
3. While it has no parent: looks the id up among the level's objects, and takes the object found as its parent when
   it is a psy dog. If it still has none: when less than 10,000 ms of engine time have passed since its spawning,
   it sends a destroy event for itself and drops the id; otherwise nothing. **Disputed in review:** on this path
   the id is not dropped (the routine drops it only when the phantom has a parent, which here it has not), so each
   run in the first 10,000 ms without a parent sends another destroy event, until the phantom is destroyed.
   **Disputed in review:** an object found that is not a psy dog does not simply leave the phantom without a
   parent: the phantom is then registered with its parent through the absent psy dog, a read through a null
   reference at a small offset, an access violation (static), raised in the scheduled update (the scheduler's
   handling of 5.2 then applies, believed).
4. With a parent, and not yet appeared: first, when the parent has an enemy (CM 8.5), that object with the parent's
   remembered position, level vertex and time is entered into the phantom's own enemy memory (CM 8.1) as CM 8.1's
   taking over of another monster's enemy enters it: a new record, or into the existing record only when the given
   time is later than the record's [SZ-27]. (So it can change the phantom's enemy only from its next step on.)
   Then it **appears** when all of these hold, in this order of testing:
   - **motion**: its current speed (below) is at least 2/3 of its run speed (below): the test fails only when 2/3
     of the run speed, in single precision, is greater than the current speed [SZ-28];
   - **enemy**: it has an enemy, the one chosen in step 2 of this run (CM 8.5) [SZ-29]; **Disputed in review:**
     the one chosen in step 2 of this run only when step 2 ran; otherwise (health not above 0, or being
     destroyed) the enemy as it was last set;
   - **angle**: the direction from it to its enemy's position lies within π/6 of its forward axis, as computed
     below [SZ-30];
   - **point**: the point 10 m ahead of its position along its forward axis lies on a level vertex that is valid
     and accessible to it, as found below [SZ-31].

   Appearing marks it as appeared (so steps 3 and 4 are not done again) and makes it visible and **enabled**, with
   its appearance effects (not described here).

*The run speed* is the first number of the line `Velocity_RunFwdNormal` of the configuration section the phantom
is loaded from (its first comma-separated item, read as a number), and 0 when the line is absent [SZ-28]. It is
read at the phantom's loading, into a table of speeds that keeps the first entry for each line [SZ-28]. Measured:
`psy_dog_phantom` (class id `SM_DOG_F`) is the only phantom section; its line is `6.6, 2.0, 2.0, 0.05, 1.0`, so
the motion test needs a current speed of at least 4.4 m/s [SZ-28].

*The current speed* is the phantom's movement's [SZ-28]:

- when its physical character exists and its body is enabled, or a velocity is waiting to be added to its physical
  movement at the movement's next step: *v*x·*d*x + *v*z·*d*z (single precision), with **v** the physical
  movement's velocity (as its character last gave it) and **d** its path direction (the direction toward its
  path's next point that the movement keeps); 0 when this is not above 0.001, and 15 when it is above 15;
- otherwise its movement control's **kept speed**: 0 when the control is reinitialised, and at each update of the
  control moved toward the control's target speed by the control's acceleration times the elapsed time, never past
  the target and never below 0. Which target and acceleration the phantom's behaviour sets is CH-22's.

*The angle* [SZ-30]. The **heading** of a horizontal vector (*x*, *z*) is: 0 when |*x*| < 10⁻⁷ and |*z*| < 10⁻⁷;
otherwise, when |*z*| < 10⁻⁷, −π/2 if *x* > 0 and π/2 if not; otherwise −atan(*x*/*z*) when *z* ≥ 0 and
π − atan(*x*/*z*) when *z* < 0, with *x*/*z* in single precision and the arctangent on the x87 unit, rounded to
single precision (the unit's precision setting is not established here). Let *h*₁ be the heading of the enemy's
position minus the phantom's (x and z, each difference rounded to single precision) and *h*₂ the heading of the
phantom's forward axis (its x and z). Each of the two outside [−π, π] is brought into range: *t* = *h* · 0.15915494
(the single-precision 1/(2π)); *t* minus its integer part (truncated toward zero), plus 1 when negative; times 2π;
minus 2π when above π (all single precision). By the heading's formula only headings above π occur, so this
subtracts 2π up to rounding. Then *d* = *h*₁ − *h*₂, minus 2π when above π or plus 2π when below −π; the test
passes when |*d*| ≤ π/6. The constants are single precision: π = 3.1415927, 2π = 6.2831855, π/6 = 0.5235988.
Worked headings: (0, 1) gives 0, (1, 0) gives −π/2, (−1, −1) gives 3π/4, and (1, −1) gives 5π/4, brought to −3π/4.

*The point and its vertex* [SZ-31]. **p** is the phantom's position plus 10 times its forward axis (all three
coordinates, single precision). Its vertex is the phantom's current level vertex (LG 2.3) when **p** lies in that
vertex's cell (the same packed column and row, LG conventions); otherwise the result of the walk to a point
(LG 3.2) from the current vertex, with **a** the phantom's position and **b** = **p**; the walk's "none" is not a
valid vertex. While the vertex is looked up, when the phantom's position is accessible to it (CP 3.4), its border
(CP 3.6) is disabled in the level graph, as for its level path (CP 5 step 1, LG 2.2), and enabled again after it; so
a walk that reaches a border vertex gives none (LG 3.2 tests accessibility). The vertex then passes when it is valid (below
*N*) and accessible to the phantom as CP 3.3 gives (the test behind the script method `accessible(v)`); an object
that has no restrictions in the level's restriction manager counts every vertex accessible.

#### 5.2.2 The order of the candidates (static)

The query walks the index's tree (OV 2.3) depth first from the root [SZ-12]: at a node whose box (its centre
± 2 *h*, OV 2.4) meets the query box (inclusive), it first takes the node's own entries in the order of the node's
list, keeping those whose kind word has the bit of value 4 set and whose sphere's box meets the query box, then walks the node's
children in index order 0 to 7, each one completely before the next. Child *i* is the cube whose centre is the
node's centre moved by *h* / 2 along x in the + direction when bit 0 of *i* is set (− otherwise), along y by bit
1, along z by bit 2; an entry descends into the child on the + side of an axis where its centre's coordinate is
greater than the node centre's (OV 2.3) [SZ-12]. A node's list keeps the order of placement: placing an entry
appends it at the end, removing one closes the gap keeping the order of the others, and an update that moves an
entry out of its node removes it and places it again, at the end of its new node's list [SZ-12]. The filter by
distance keeps this order [SZ-12].

### 5.3 The contact update

One contact update, in this order [SZ-7]:

1. Refusals whose time has run out are dropped from the contact part's **refusal list** (entries of object and
   expiry time). Nothing adds to a script zone's refusal list, so it stays empty and this step, like the refusal
   test of step 3, never has an effect (**believed** [SZ-15]: the one routine that adds to such a list is reached
   only through an object's own contact part, with no direct call in either binary; neither the script zone's
   routines nor the engine's contact update and release routine call it; the game library's calls of it address
   only monsters' and stalkers' own contact parts, refusing an object for 2000 ms; no script can call it).
2. The candidates are found (5.2).
3. Each candidate, in the order the query returns them, that is not marked for destruction (M's "destroy" state),
   is in contact (5.4) and is not yet in the contact list: unless it is on the refusal list, it is appended to the
   list and gets **new contact** (5.5).
4. Then each object of the contact list, in list order, that is marked for destruction, or no longer in contact,
   or not among this update's candidates, is removed from the list and gets **lost contact** (5.5).

### 5.4 The contact test

A script zone's contact test is the shape test alone, with no other condition (unlike the anomalous zones'
test, EH 4.1) [SZ-8]. The object is taken as a sphere [SZ-8]:

- an object with a model: its own centre and radius, the same two answers that give its index sphere (OV 2.2)
  [SZ-8, SZ-14]. By default they are its model's bounding-sphere centre mapped by its transform, and that sphere's
  radius [SZ-8]. Exactly the kinds that OV 2.2 lists answer otherwise [SZ-14]: the human characters (the
  player's character, also in multiplayer, and the stalkers), the 14 restrictor kinds, the one further anomaly
  kind (the client class of `Z_MINCER`, `Z_GALANT`, `ZS_MINCE` and `ZS_GALAN`, whose centre is its position and
  whose radius is its shape's bounding-sphere radius) [SZ-19], ladders, the multiplayer observer and hanging lamps,
  as OV 2.2 gives. A human character's radius is its
  model's radius plus, when the item in its active inventory slot is a **weapon**, that weapon's model radius;
  the weapons are the items of the 38 class ids `W_WMAGAZ`, `W_WMAGGL`, `W_FN2000`, `W_AK74`, `W_LR300`, `W_HPSA`,
  `W_PM`, `W_FORT`, `W_BINOC`, `W_SHOTGN`, `W_SVD`, `W_SVU`, `W_RPG7`, `W_VAL`, `W_VINT`, `W_WALTHR`, `W_USP45`,
  `W_GROZA`, `W_KNIFE`, `W_BM16`, `W_RG6` and the 17 `WP_…` weapon ids (C 5.3; binoculars and knives included;
  scopes, silencers, grenade launchers, grenades and ammunition are not) [SZ-14]. This settles OV 2.2's open
  item test.
- an object without a model: its collision shape's bounding sphere, centre mapped by its transform; an object
  with neither a model nor a collision shape is never in contact.

It is in contact when any shape of the zone, mapped by the zone's transform, meets that sphere [SZ-8]:

- a sphere: when the distance of the two centres is less than the sum of the radii;
- a box: when, for each of the box's six face planes (through its corners at ±0.5 of each axis), the signed
  distance of the object's centre from the plane, positive outside the box, is at most the object's radius.
  This holds for a **right-handed** box, whose three mapped axes **i**, **j**, **k** have a positive triple
  product (**i** × **j**) · **k** [SZ-17]. Each face plane's direction is formed from three of the face's mapped
  corners *Q*, *R*, *S* as the unit vector of (*Q* − *R*) × (*Q* − *S*), the corners being taken in a fixed
  order; for a right-handed box all six directions point out of the box [SZ-17]. For a **mirrored** box (negative
  triple product) all six point into it, and the same test (signed distance along the direction at most the
  radius) then holds when, for every face, the object's centre lies at most its radius **inside** that face's
  plane [SZ-17]. For a mirrored box with perpendicular axes of half-lengths *h*₁, *h*₂, *h*₃ and the object's
  centre at offsets *x*₁, *x*₂, *x*₃ from the box's centre along them, that is |*x*ᵢ| ≤ *r* − *h*ᵢ on every axis:
  the object is in contact only when its radius is at least the largest half-length, and never when it is small
  and inside the box [SZ-17]. A **flat** box (zero triple product) is tested by the same computation [SZ-20].
  A face's direction is (*Q* − *R*) × (*Q* − *S*) scaled by the square root of 1 / (its squared length), the
  quotient in single precision. When that cross product is the zero vector, the quotient is +∞ and the
  direction's components (0 · ∞) are not numbers, so the face's signed distance is not a number; the comparison
  that ends the box's test (no contact) only when the distance is **greater** than the radius is an ordered one,
  false for a non-number, so such a face is passed [SZ-20] (with floating-point exceptions masked: as the engine
  runs, physics-library.md 7.2; **believed** for the single-precision unit, whose masks that section does not
  give). A face with a direction is tested as for any box. So a box whose three axes are all zero (every corner at
  its centre) passes all six faces: every object tested against it is in contact with that shape. Which faces of
  another flat box get an exactly zero cross product depends on how its corners round in single precision (the
  order in which each corner's terms are added is **unestablished**). All 1,091 boxes of `spawns\all.spawn`
  (every class id) are right-handed [SZ-1].

### 5.5 Callbacks, release notices

- **New contact** raises callback 4 `zone_enter` of the zone with the zone and the object (O 4) [SZ-9].
- **Lost contact** raises callback 5 `zone_exit` likewise, unless the object is marked for destruction [SZ-9].
- **Release notice.** A script zone's release notice (L 5.5) does not run the general one, so **its binder
  never gets `net_Relcase`** [SZ-10]. Instead, when the released object is in its contact list, it raises
  callback 5 `zone_exit` with the zone and that object; it leaves the list unchanged [SZ-10].
- The contact part also has its own release routine, registered with the level's object list when the object is
  made [SZ-10]. When the level destroys queued objects (L 5.5), it gives first every listed object its release
  notice for each queued object, then runs the registered release routines for each queued object, then
  destroys the queued objects [SZ-10]. The contact part's routine removes the released object from the contact
  list (and from the refusal list) and gives it lost contact, which raises nothing, since every queued object is
  marked for destruction [SZ-10].

So when an object in a script zone's contact list is destroyed through the queue, the zone raises `zone_exit` for
it exactly once, from its release notice, and the object leaves the list in the same frame. When an object is
marked for destruction between updates, the next update removes it without a callback, unless its release notice
comes first.

## 6. Destroying (static)

The destroying of all three classes runs the general destroying (L 5.6: the engine's destroying, which deletes
the collision shape and unregisters from the scheduler, removal from the level's objects, the binder's
`net_destroy`, deletion of the binder), then, if the level graph is loaded and the restrictor type is not 3,
the restrictor's **unregistration** (CP 2.1: its name leaves the default lists) [SZ-6, SZ-3].

## 7. The further query (static)

The three restrictor classes differ in their answer to one further query of the engine object: a script zone
answers no, a smart zone and a plain restrictor yes [SZ-3]. The anomalous zones' contact test (EH 4.1) asks it
and holds only objects answering yes; that test also requires a model [SZ-11], which none of the three
sections gives (no `visual` key [SZ-1]), so in the shipped data the answer changes nothing (**believed**). What
else asks it is **unestablished**.

## 8. Use by the shipped scripts (measured)

- `smart_terrain` binds `bind_smart_terrain.bind`, `respawn` binds `bind_respawn.bind`, `script_zone` binds
  `xr_zones.bind` [SZ-1].
- `xr_zones.bind` attaches an `arena_zone_binder` only when the object's spawn configuration has a section
  `arena_zone` (and the simulation exists); that binder's `net_spawn` calls `object_binder.net_spawn` (returning
  false if it does), then sets the zone's `zone_enter` and `zone_exit` callbacks [SZ-1]. It has no
  `net_Relcase`, which a script zone never calls (5.5) [SZ-1].
- `smart_terrain_binder` (smart zones of `SMRTTRRN`) overrides `net_Relcase` and `update`, both of which the
  smart zone calls (sections 3, 4.1, and L 5.5) [SZ-1].

## 9. Worked example: `bar_arena`

The only script zone of `spawns\all.spawn` is `bar_arena` on `l05_bar`: position (153.25, −19.46, 103.67),
rotation angles below 0.001 rad, restrictor type 3, custom data `[arena_zone]`, one box with axes
(35.76, 0, 0), (0, 3.73, 0), (0, 0, 59.61) and centre (0, 0, 0) [SZ-1]. So:

- Spawning (2.1, 2.2): one box shape; the bounding sphere is the box's (a box is present): centre at the object's
  position, radius half the diagonal, 34.81 m [SZ-1]; general spawning with `xr_zones.bind`, which attaches an
  `arena_zone_binder` (custom data has `[arena_zone]`, section 8); disabled and invisible; type 3, so not
  registered.
- Each scheduled update: the binder's `update` (the default, since `arena_zone_binder` defines none), then the
  contact update: enabled objects with a collision shape whose index sphere meets the sphere of radius 34.81 m
  around (153.25, −19.46, 103.67) are tested against the box, which spans 17.88 m either side along x, 1.86 m
  along y and 29.80 m along z of the position, widened by each object's radius. An object newly in contact
  raises `zone_enter` (the binder's `on_enter`), one no longer in contact `zone_exit` (`on_exit`).
- Destroying: general destroying (binder `net_destroy`, which clears both callbacks); type 3, so no
  unregistration.

## 10. Verification facts

All static unless marked; `run_all.py` reproduces every number. Binaries [SZ-0]; the measured data and scripts
[SZ-1]; classes, factory entries, script names and derivations [SZ-2]; where the classes differ, scheduling and
the shared saving and loading [SZ-3]; restrictor spawning, the level graph condition, the `cform` rule [SZ-4];
the script zone's spawning [SZ-5]; destroying [SZ-6]; the script zone's update, the candidate query and kind 4
[SZ-7]; bounds and the contact test [SZ-8]; callbacks 4 and 5 [SZ-9]; release notices and the destruction queue
[SZ-10]; the further query [SZ-11]; the order of the spatial query and of a node's list [SZ-12]; collision shapes,
enabling, the class ids and the configuration's `cform` keys [SZ-13]; centre and radius, the human characters'
weapon, the default's model read [SZ-14]; the refusal list [SZ-15]; the table of restrictions and unregistration
[SZ-16]; the box test's plane directions for right-handed and mirrored boxes [SZ-17]; an absent model, the
handlers on the spawning paths, the entry routine's and the scheduler's handlers [SZ-18]; the further anomaly
kind [SZ-19]; the flat box [SZ-20]; the psy-dog phantom [SZ-21]; the item flag, usefulness and the class ids of
eatable items and ammunition [SZ-22]; the collection's query [SZ-23]; the handlers on the unregistration's path
[SZ-24]; when a place in the index is updated [SZ-25]; when the phantom's decision step runs, the frame noted at
spawning, the local bit and script control [SZ-26]; the order of the phantom's step, the monster kind's step and
the hand-over of the parent's enemy [SZ-27]; the run speed, its line and the measured section, the current speed
[SZ-28]; the enemy as the object tested [SZ-29]; the heading, the bringing into range (the integer part emulated on
20,013 values) and the angle test [SZ-30]; the point ahead, the vertex lookup, the border around it and the
accessibility test [SZ-31].

## 11. Unestablished

- That the assertion failure of 2.1 step 2 ends the game (believed), and that no shipped spawn data reaches it
  (believed).
- That the exception of an unregistration (2.3) and the access violation of an object of a default-answering kind
  without a model (5.2) end the game, and how (believed; the last step to the top-level handling, believed; for
  the access violation also the load step's caller, not followed).
- How often zones are scheduled (section 3).
- The bounding sphere of a shape with no entries (5.1).
- That nothing enables a plain, smart or script zone after its spawning, so that none is a contact candidate
  (5.2, believed).
- Of a psy-dog phantom's appearing (5.2.1): how often it is scheduled; that nothing but its spawning writes the
  frame noted there, and that its step has no other path (both believed); the x87 unit's precision setting for the
  heading's arctangent; the target speed and acceleration its behaviour gives its movement control (CH-22). When
  the breaking, exploding, thrown and weapon-test disablings of 5.2.1 happen; that kinds not named in 5.2.1 are
  never enabled (believed).
- Whether a shipped object of a default-answering kind has no model (5.2).
- That nothing adds to a script zone's refusal list (5.3, believed).
- Which faces of a flat box, other than one with all three axes zero, get a zero direction (5.4).
- What else asks the further query of section 7.

## Provenance

- Date: 2026-12-02; revised 2026-12-02 (sections 2.3, 5.2, 5.2.1, 5.2.2, 5.3 step 1, 5.4), again (sections 2.3,
  5.2, 5.2.1, 5.4) and again (5.2.1, the psy-dog phantom's appearing).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); `xrGame.dll` and `XR_3DA.exe` as
  identified above; the archive file tree of `gamedata.db0` … `gamedata.dbd` extracted with the project's archive
  tool; `config\system.ltx` with its includes and section inheritance (ltx-config.md); `spawns\all.spawn` read as
  sav.md 7.2 – 7.4 describes.
- Analysis: static analysis with Ghidra of `xrGame.dll` (the factory entries and script registrations of the two
  classes, their virtual-function tables compared with the plain restrictor's and the general client object's,
  their spawning, update, release notice, contact handling and destroying, the anomalous zones' contact test) and
  of `XR_3DA.exe` (the engine object's spawning, destroying, scheduling query and enabling, the spatial query, the
  shape bounds and contact test, the contact part's update and release routine, the object list's destruction
  queue); for the revision also `xrGame.dll`'s collision shape and enabling places, the spawning of the kinds
  they belong to, the centre and radius answers, the restriction table and its unregistration, and
  `XR_3DA.exe`'s spatial index walk, placing and removal, the refusal routine's references and the box test's
  plane construction (re-evaluated numerically); for the second revision also both binaries' exception
  registration frames and C++ exception tables (read from the file bytes), the direct-call paths to the spawning
  and to the unregistration, the entry routine's and the scheduler's structured handlers, the object's place
  update and its callers, the box test's face comparison (re-evaluated numerically), the psy-dog phantom's
  spawning and step, the physical items' independence and reinitialisation and the restriction kinds' answers to
  the collection's query; for the third revision also `xrGame.dll`'s monster scheduled update, the phantom's step
  and the monster kind's step, the enemy hand-over, the speed table and its loading, the movement's speed, the
  angle routine (its integer part emulated), the vertex lookup, the border bracket and the accessibility test,
  and `XR_3DA.exe`'s frame counter; run-time type information read by a throwaway parser; the
  spawn records and configuration read by throwaway readers; the shipped scripts' text. No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.


## Gaps found in review

- Taking a psy dog as its parent (5.2.1 step 3) also adds the phantom to a list the psy dog keeps; that list and its
  use are not described.
- What appearing does besides marking the phantom as appeared, making it visible and enabling it (among other
  things it hands the point 10 m ahead, raised by 1 m, to one of its controls) is not described.
