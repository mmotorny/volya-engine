# Items in the world

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the physics of items:
which shell each item kind builds (section 1) and its mass (section 2), when an item gets its shell and when it
loses it: lying in the level at spawn (section 3), leaving its holder (dropped, given out of a container, thrown)
and taken (section 4), the starting transform and velocity of an item that leaves its holder, with the search for
a free place (section 5), what the record's Item update does at spawn (section 6), each frame (section 7), and
the worked example of a medkit the player drops (section 8). It is PH-6 of `docs/behavior/physics-scope.md`
(section 3).

Builds on (not repeated):

- `docs/behavior/physics-scope.md` (cited as `scope`): terms *body*, *shell*, *step*; the record kinds (1.2);
- `docs/behavior/physics-shells.md` (cited as `shells`): elements, the build from the bone data and its plain
  entry (3), masses (2.3), an element's motion parameters and the **drags** (linear, angular; 2.4), activating a
  shell and **switched off** (conventions, 2.1), deleting a shell (1.1), the bone callbacks and the object's
  transform read from the shell (8);
- `docs/behavior/physics-world.md` (cited as `world`): the world, its *active* objects, the step and its length
  *h*, freezing (5);
- `docs/behavior/physics-resting.md` (cited as `resting`), `docs/behavior/physics-contacts.md` (cited as
  `contacts`): what a shell does once activated;
- `docs/formats/bone-physics.md` (cited as `bone`): *used shape* (2.2), masses (5);
- `docs/behavior/object-visual-and-transform.md` (cited as `OV`): the object's transform *X* and its rotation
  rows R[0], R[1], R[2] (4); `docs/formats/skeleton-ogf.md` (cited as `SK`): bones and the model-space bone
  matrices;
- `docs/formats/sav.md` (cited as `sav`): the spawn packet's parent id (7.2), the Item block and the Item update
  (7.4.1), the class ids per kind (7.4.2), the client data's item block (8);
- `docs/behavior/script-api-class-ids-and-the-object-factory.md` (cited as `factory`): which object a class id
  creates;
- `docs/behavior/inventory-screen.md` 5.7 (dropping an item);
- PH-17 (`throwing.md`): a grenade's and the bolt's launch; PH-19 (`physics-save.md`): the saved physics state.

Conventions:

- An **item** is an object of a class id whose simulation kind is an item (`sav` 7.4.2): the ids of the "item",
  "torch", "PDA", "document", "outfit", "ammunition" rows and every weapon id there (77 ids in all, scripted ids
  included) [K1]. An item's **holder** is its parent (`sav` 7.2): a character's inventory, an inventory box, a
  vehicle.
- A **living being** is the player, a stalker, the trader or a monster (the objects that answer the game's test
  for a living entity) [A1]. An **owner** is a living being with an inventory: the player, a stalker, the trader.
- Rows of transforms follow `OV` 4: *X*'s rotation rows R[0], R[1], R[2] (its first, second and **third axis**)
  and its position **p**. Transforms compose in the row-vector convention of `SK`.
- "Fatal" is a failed check with a message (`world` 5); the game stops.
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements
  are marked **believed**; what could not be established is marked **unestablished**.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/item-physics/` (`python3 -I checks.py` runs them all; `python3 -I checks.py K1 A2` runs the named ones).

## 1. The shell of each item kind

Every item kind makes its shell in one of two ways [K2, K3]:

| Item kinds | Shell |
|---|---|
| artefacts (`AF_*`, `ARTEFACT`, `SCRPTART`) | the **artefact build** (1.1) |
| every other item: food, drinks, medkits, bandages, antiradiation drugs, documents, explosives, attachables, outfits, ammunition, the torch, the PDA, the detector, scopes, silencers, grenade launchers, every weapon, the grenades (`G_F1`, `G_RGD5`) and the bolt (`II_BOLT`) | the **item build** (1.2) |

(The rockets of the grenade launcher and the RPG are temporary objects, not items; they build their own shell,
PH-17 [K1, K2].)

### 1.1 The artefact build

The plain bone-data build of `shells` 3 without fixed bones, tied to the object, placed at *X*, **activated**
(not switched off), drags 0.0002 / 0.05; then the shell is at once taken out of the simulation again (the first
step of `shells` 1.1's deletion, without deleting it), so it is built but not active [K2b]. It is activated later
by section 3 or 5.

### 1.2 The item build

Only when the object has a model and no shell yet: the plain bone-data build of `shells` 3 without fixed bones,
the shell tied to the object, its transform set to *X*, drags **0.001 / 0.02**. It does not activate the shell
[K2c]; section 3 or 5 does.

### 1.3 The models

So every item's shell comes from its model's bone physics data, element by element, as any bone-data build
(`shells` 3), with the elements' geometries, masses and joints of `bone`. In the data [DT1, DT2]: every one of the
289 sections of an item class id that names a model (`visual`) names a model with bones, bone physics data and a
used shape at its root bone (the one item section without a model is `attachable_item`); `spawns\all.spawn` has
631 records of item class ids, none with a parent, each with such a model. So no item's root element is the
fixed shapeless element of `shells` 3.5.

### 1.4 The box and box-and-sphere builders

The box shell and the box-and-sphere shell of `shells` 6 belong to every item kind but are made by no code path
found: nothing calls them directly, and of the 39 places that read a table entry at the positions that hold them,
none calls them on an item [B1] (**believed** unused). The item build of 1.2 is one of the thirteen shell makers of
`shells` 1 [K2c].

For completeness, the box-and-sphere builder (unused) adds its spheres in this order [B2]: first the sphere
centred at the box centre plus the longest axis times its half size, radius 1.4142 · *r*; then the sphere
centred at the box centre minus that, radius 0.5 · *r*.

## 2. Mass

No item code sets a shell's mass or density (searched as the calls of the shells' mass and density setters on an
object's shell): an item's elements have the masses of the bone data (`shells` 2.3, `bone` 5), and the item's
`inv_weight` plays no part [M1]. Example: the medkit (`medkit`, model
`equipments\item_aptechka`) has one bone, `bone01`, a box of material `objects\clothes` with mass 10, so its shell
is one element of mass 10 (its `inv_weight` is 0.3) [D8].

## 3. Lying in the level: the shell at spawn

When an item spawns (comes online, `OV` 4.1) [S1, S1b]:

1. the spawn of the object (its transform *X* from the record, `OV` 4) and a computation of its model's bones;
2. if its spawn packet names no parent (0xFFFF, `sav` 7.2) and it has no shell yet: the shell is made (section 1)
   and **activated** with *X* as the first transform and *X* again as the second, not switched off (activating
   with two transforms: below); the model's bones are computed; the object's transform is read back from the
   shell (`shells` 8.2);
3. the object is made visible and enabled.

Every item kind's spawn runs these steps; the grenades and the bolt run the same steps of item 2 inline [S1b].
There is no free-place search at spawn (section 5.3 runs only when an item leaves its holder).

**Activating a shell with two transforms** [S1c]: only when the shell is not active: the shell is activated at the
first transform (`shells` 2.1: elements placed, bodies made with zero linear and angular velocity, joints made),
not switched off here; then every element's linear velocity is set to (the second transform's position − the
first's), not divided by any time. At spawn both are *X*, so the item starts at rest: zero velocity, switched on
and active (what then happens is `resting`'s).

An item spawned with a parent (in an inventory or a box) makes no shell; its holder is then told that it holds
it [S2].

The client data's physics state of an item (`sav` 8) is restored when an item comes online from a save; that is
PH-19's.

## 4. Getting and losing the shell when the holder changes

### 4.1 The parent change

A change of an object's parent runs, in order [P1]: if the object had no parent, the **becoming a child** step;
if it had one, the **becoming independent** step, given a flag saying that the change comes just before the
object is destroyed; then the new parent is set.

### 4.2 Becoming independent: getting the shell

When an item leaves its holder [P2, P2b]:

1. the item's **transform update** (section 5.1);
2. its inventory place is cleared;
3. unless the item is **marked** (below): it is made visible and enabled and, unless the change comes just before
   its destruction, its shell is **activated** (section 5.2).

An eatable (food, drinks, medkits, bandages, antiradiation drugs) that is no longer usable when it leaves (no
portions left, or the item's own usability flag clear: **unestablished** what that flag means) is made invisible
and disabled and marked, so it gets no shell [P2c]. Nothing else marks an item [P2c].

So an item gets a shell whenever it leaves a holder other than just before its destruction: dropped by the player
(`inventory-screen` 5.7) or by a character, given out of an inventory box, a vehicle or a body, and a grenade or
the bolt thrown (section 5.4). (**Believed**: a drop is not marked as just before destruction; the flag is an
optional byte of the leave message.)

### 4.3 Taken: losing the shell

When an item gets a holder (taken into an inventory or put into a box), the item's shell, if it has one, is taken
out of the simulation and deleted (`shells` 1.1's deletion), for every item kind, and the item is made invisible
and disabled (read for the general items; **believed** for every kind) [P3, S1].

### 4.4 Containers

An inventory box that takes an item becomes its parent (the item invisible, disabled); one that gives an item out
leaves it without a parent (4.2) [C1]. Moving an item between two holders in the container window (the box and the player) sends the source's "give out" message first and the destination's "take" message second [C1]; the item
is therefore without a parent in between: it gets its shell at the source (section 5) and loses it at the
destination (4.3). (**Believed**: both messages are applied in the order sent, the item becoming independent and
then a child; whether in the same frame is **unestablished**.)

## 5. A dropped item's starting transform and velocity

### 5.1 The transform update

Items other than weapons, artefacts, grenades and the bolt (5.1.1) [A3, A3b]: when the item's parent is an
owner, the owner's model's bones are computed and the item's position (only; its rotation is not changed) becomes:

- **p** = the model-space position of the owner's **position bone**, carried into the world by the owner's
  transform;
- but when the direction from the position bone to the owner's **direction bone**, normalised, has a length
  below 1e-7 (the two bones at the same place), the model-space position itself, not carried into the world.

Nothing changes when the parent is not a living being, when the item is in the owner's list of attached objects,
or when the owner is a stalker shown with its corpse model (the player and the trader never are) [A3, A3b].

| Owner | Position bone | Direction bone |
|---|---|---|
| player (`O_ACTOR`) | `weapon_bone0` of its section: `bip01_r_finger1` | `weapon_bone1`: `bip01_l_finger1` |
| stalker | `weapon_bone0` of its section (`stalker`: `bip01_r_finger1`); in a case tied to its active weapon (**unestablished**) a bone named by the weapon | `weapon_bone1` (`bip01_l_finger1`) or `weapon_bone2` (`bip01_r_finger11`), by a condition **unestablished** |
| trader | `bip01_r_hand` | `bip01_l_finger1` |

[A3c]

The item's rotation is whatever its transform last held: as it was when it was taken, for an item picked up in
the world (its transform read from its shell, section 7); from its record for an item created in an inventory
(**believed**: nothing else sets an inventory item's rotation, which was not searched exhaustively).

#### 5.1.1 Weapons, artefacts, grenades and the bolt

Each of these kinds has its own transform update, which sets the whole transform (rotation and position) from
the holder's bones (the item as held in the hands) [A3d]. Its rules are **unestablished** here.

### 5.2 Activating the shell

How the shell is activated depends on the kind and the parent [A1, A1b]:

- weapons and the torch: the general activation (5.3);
- the other items except grenades and the bolt (5.4): with a living being as parent, the transform update (5.1)
  again, then the general activation; with any other parent (an inventory box, a vehicle), the item first takes
  its parent's whole transform (rotation and position), then the general activation.

(An item that leaves a box therefore starts at the box's own transform; the free-place search then moves it out of
whatever it overlaps.)

### 5.3 The general activation

With *X* the item's transform as it stands [A2]:

1. the shell is made (section 1);
2. it is activated with two transforms (section 3): the first *X*, the second *X* with position **p** + **v**,
   where **v** = R[2] · 2 · 2 (the item's third axis times 2, times 2 again, in single precision); not switched
   off;
3. the bones of the parent's model and of the item's model are computed;
4. (outside single-player games a further step, not described);
5. the **free-place search** (5.3.1);
6. every element's linear velocity is set to **v**;
7. the object's transform is read back from the shell (`shells` 8.2).

So a dropped item starts with linear velocity 4 m/s along its own third axis (in the direction of R[2]) and zero
angular velocity (`shells` 2.1), switched on and active, at the place the search left it.

#### 5.3.1 The free-place search

[A4, A4b]

1. The shell's **extents** along *X*'s three axes are taken: for each axis, the least and the greatest extent of
   all elements along it; the probe's lengths are (greatest − least) per axis, and its centre is the sum over the
   axes of axis × (least + greatest) × 0.5.
2. A **probing body** is made: total mass 1 (the mass of a sphere of radius 100000, adjusted to 1), a box of
   those full lengths, placed at that centre and rotated like *X*, and switched on.
3. The item's shell is taken out of the spatial registry of objects (so the probe does not meet it, **believed**).
4. The search, with the world frozen (`world` 5): up to 10 rounds of up to 15 world steps. Before each step a
   recorded depth is reset to 0; during the step the probe's contacts record the deepest contact depth; when after
   a step the recorded depth is below **0.01**, the search stops (**believed**: the depths recorded are those of
   the probe's contacts). Two speed limits are computed for the probe from the step length *h*: linear, the
   smaller of (1/*h*) · *d* / 15, with *d* the recorded depth when the search starts, and (1/*h*) · (the greatest
   of the three lengths) / 15 capped at 150; angular, (1/*h*) · 0.0261799 capped at 9.817477. How the probe uses
   them, what *d* is at the start, and how the probe's contacts are made, is **unestablished**.
5. The world is unfrozen; the shell is put back into the spatial registry; the shell is moved by the probe's
   displacement (its final position − its starting centre), whether or not the search succeeded; the object's
   transform is read back from the shell.

### 5.4 Grenades and the bolt

A grenade or the bolt that leaves its holder without being launched is activated as the items of 5.2 (transform
update, general activation). When launched (PH-17), its shell is made by the item build (1.2) and activated at the
launch transform with the launch's linear and angular velocities, without the free-place search; its drags are
then set to 0 / 0, and for the bolt to 0.0001 / 0.05 [T1]. The launch values are PH-17's.

## 6. The Item update at spawn

The record's Item update (`sav` 7.4.1: position, rotation, the two velocities) is **not used** when an item
spawns: the level's spawn of an object runs the object's spawn and tells the parent, and imports no update data;
the item's own spawn takes only the condition from the record's item part [S2]. The item reads an Item update
only from an update message of the network, and then queues what it read for its network interpolation [S2b]
(**believed** not to happen in single player). So an item spawned from a record with `f` ≠ 0 (44 records of
`spawns\all.spawn`, `sav` 15) starts at the record's position and angles (`OV` 4), at rest (section 3).

## 7. Each frame

In each frame's update of an item without a parent whose shell is active, the object's transform is taken from
the shell (the blended read of `shells` 8.2) [U1].

## 8. Worked example: the player drops a medkit

The player drops a medkit (`II_MEDKI`, section `medkit`) from the inventory screen (`inventory-screen` 5.7):

1. The item leaves the player (4.2): its position becomes the world position of the player's model bone
   `bip01_r_finger1` (5.1); its rotation stays what it was.
2. It is not marked (a medkit with portions left), so it is made visible and enabled, and its shell is activated
   (5.2): the player is a living being, so the transform update runs again and then the general activation.
3. The item build (1.2): one element from the bone `bone01`, a box of material `objects\clothes`, mass 10 (2),
   drags 0.001 / 0.02.
4. The shell is activated at *X* (5.3) and the free-place search runs with a probe box of the shell's extents
   along the medkit's axes; the shell is moved by the probe's displacement.
5. Its linear velocity is R[2] × 4 (the medkit's third axis), its angular velocity zero; it is switched on and
   falls (`resting`, `contacts`).
6. When the player picks it up again (4.3) its shell is deleted.

## 9. Corrections to approved specifications

- `scope` 1.2, items row ("a one-body box (or box-and-sphere) shell from the model's bounds"): items build their
  shell from their model's bone data (section 1); the box and box-and-sphere builders are not used (1.4).
- `shells` 1 (items row) and 6 ("Items build one of two simple shells"): as above; artefacts use the artefact
  build (1.1), every other item the item build (1.2).
- `shells` 12 ("Which sphere of the box-and-sphere shell gets which radius"): established in 1.4.

## 10. Unestablished and believed

- **Believed**: the box and box-and-sphere builders are never called (1.4); every kind is made invisible and disabled
  when taken (4.3); the search's depths are those of the probe's contacts (5.3.1); a drop is not marked as just before
  destruction (4.2); the source's "give out" and the destination's "take" are applied in the order sent (4.4); an
  inventory item's rotation is set by nothing but its shell and its record (5.1); the probe does not meet the
  item's own shell (5.3.1); the Item update's network reading does not happen in single player (6).
- **Unestablished**: what the eatable's usability flag means (4.2); whether a transfer's two messages are applied in
  the same frame (4.4); the stalker's position bone in the case tied to its active weapon and its choice of direction bone (5.1); the transform
  update of weapons, artefacts, grenades and the bolt (5.1.1); how the probe uses its speed limits and how its
  contacts are made (5.3.1); the step outside single-player games (5.3); the transform update with a monster as
  parent (monsters are not owners). **Disputed in review:** established, not unestablished: with a monster as parent the
  transform update (5.1) changes nothing (it is skipped for monsters as for a parent that is not a living being).

## 11. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: `config\system.ltx` and its includes (every section of an item class id, its model and its
  `inv_weight`; the player's, stalkers' weapon-bone keys), every model those sections name and every model of an
  item record (bones, bone physics data), `spawns\all.spawn` (every record of an item class id, its parent and
  model).
- Analysis: static analysis of `bin\xrGame.dll` (whole-binary headless Ghidra decompilation and instruction
  listing; its run-time type information for the tables of virtual functions and the class hierarchies; the object
  factory's table) of the item kinds' shell makers, the artefact and item builds, the box and box-and-sphere
  builders and every slot call that could reach them, the item spawn and set-up, the level's spawn of an object and
  its update messages, the parent-change steps of every item kind, the eatables' mark, the activation of a dropped
  item by kind and parent, the general activation, the shell's activation with two transforms and its velocity
  setter, the transform update of inventory items and the owners' weapon bones, the free-place search and its
  probe, the grenades' and the bolt's activation, the inventory box's and the container window's messages, the
  item's frame update, and every caller of the shells' mass and density setters; of `bin\XR_3DA.exe` (Ghidra
  decompilation) for the engine's parent change. Constants read from the binary. No execution or debugging; the
  game was not run. The checks in `checks/item-physics/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- 5.3.1: *d* is established: before the steps, a contacts-only pass (`world`) runs while the probe's contacts add
  their depths into the recorded depth, so *d* is the **sum** of the probe's contact depths in that pass (during the
  steps the deepest is recorded instead).
- 3: the bast artefact (`AF_BAST`) at spawn also installs a contact handler on its shell's elements (what it does is
  not described); the drop activation (5.3), which rebuilds the shell, does not install it again.
