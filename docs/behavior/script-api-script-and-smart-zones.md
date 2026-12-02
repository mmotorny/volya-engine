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
  (1.1, 2.1).
- `docs/formats/sav.md` (cited as **sav**): the Shape block and the restrictor type (7.4.1, 7.4.2).
- `docs/behavior/object-visibility.md` (cited as **OV**): the engine's spatial index of objects (2).
- `docs/behavior/environment-hits.md` (cited as **EH**): which objects an anomalous zone holds (4.1).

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
  for the measured facts and reads the cached output of read-only headless static analysis beside it). Each
  claim carries the tag of the check lines that reproduce it, [SZ-*n*]; the run prints `ALL PASS 52`.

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
[SZ-4, SZ-5]. That destroying runs the unregistration of section 6 under its usual condition although the
spawning never registered the restrictor; what unregistering a restrictor that was never registered does is
**unestablished**.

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
entries of kind value 4 inside the axis-aligned box of half-size *r* around **c**, where **c** is the zone's
bounding-sphere centre mapped by its transform and *r* that sphere's radius (not scaled); of these, an object is
kept when the distance from **c** to its index-sphere centre (OV 2.2) is less than *r* plus its index-sphere radius
[SZ-7]. An object's entry has kind value 4 exactly while the object is enabled and has a collision shape: making an
object enabled sets it (when it has a collision shape), making it disabled clears it, and nothing else sets it
[SZ-7]. Restrictors, script zones included, are disabled at spawning (2.1 step 7), so no restrictor is a candidate
and a zone is never its own (**believed**, assuming nothing enables a restrictor later). Which other objects are
enabled is outside this spec.

### 5.3 The contact update

One contact update, in this order [SZ-7]:

1. Refusals whose time has run out are dropped from the contact part's **refusal list** (entries of object and
   expiry time; nothing in this spec adds to it for a script zone, and whether anything does is
   **unestablished**).
2. The candidates are found (5.2).
3. Each candidate, in the order the query returns them, that is not marked for destruction (M's "destroy" state),
   is in contact (5.4) and is not yet in the contact list: unless it is on the refusal list, it is appended to the
   list and gets **new contact** (5.5).
4. Then each object of the contact list, in list order, that is marked for destruction, or no longer in contact,
   or not among this update's candidates, is removed from the list and gets **lost contact** (5.5).

### 5.4 The contact test

A script zone's contact test is the shape test alone, with no other condition (unlike the anomalous zones'
test, EH 4.1) [SZ-8]. The object is taken as a sphere [SZ-8]:

- an object with a model: its own centre and radius (by default its model's bounding-sphere centre mapped by its
  transform, and that sphere's radius [SZ-8]; whether particular client classes answer otherwise is not
  established here);
- an object without a model: its collision shape's bounding sphere, centre mapped by its transform; an object
  with neither a model nor a collision shape is never in contact.

It is in contact when any shape of the zone, mapped by the zone's transform, meets that sphere [SZ-8]:

- a sphere: when the distance of the two centres is less than the sum of the radii;
- a box: when, for each of the box's six face planes (through its corners at ±0.5 of each axis), the signed
  distance of the object's centre from the plane, positive outside the box, is at most the object's radius.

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
[SZ-10]; the further query [SZ-11].

## 11. Unestablished

- That the assertion failure of 2.1 step 2 ends the game (believed), and that no shipped spawn data reaches it
  (believed).
- What unregistering a restrictor that was never registered does (2.3).
- How often zones are scheduled (section 3).
- The bounding sphere of a shape with no entries (5.1).
- That nothing enables a restrictor after its spawning, so that no restrictor is a contact candidate (5.2,
  believed).
- What adds to a script zone's refusal list, if anything (5.3).
- Which client classes answer the contact test's centre and radius other than by their model (5.4).
- What else asks the further query of section 7.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); `xrGame.dll` and `XR_3DA.exe` as
  identified above; the archive file tree of `gamedata.db0` … `gamedata.dbd` extracted with the project's archive
  tool; `config\system.ltx` with its includes and section inheritance (ltx-config.md); `spawns\all.spawn` read as
  sav.md 7.2 – 7.4 describes.
- Analysis: static analysis with Ghidra of `xrGame.dll` (the factory entries and script registrations of the two
  classes, their virtual-function tables compared with the plain restrictor's and the general client object's,
  their spawning, update, release notice, contact handling and destroying, the anomalous zones' contact test) and
  of `XR_3DA.exe` (the engine object's spawning, destroying, scheduling query and enabling, the spatial query, the
  shape bounds and contact test, the contact part's update and release routine, the object list's destruction
  queue); run-time type information read by a throwaway parser; the spawn records and configuration read by
  throwaway readers; the shipped scripts' text. No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.

## Gaps found in review

- The box test of 5.4 forms each face plane's direction from the order of the box's corners, so "positive outside
  the box" holds for a box whose three axes form a right-handed frame; for a mirrored (left-handed) box the planes
  face inward and the test is not the one stated. What the test does then is not stated (the one shipped script
  zone's box is right-handed).
