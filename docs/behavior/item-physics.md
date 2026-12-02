# Items in the world

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the physics of items:
which shell each item kind builds (section 1) and its mass (section 2), when an item gets its shell and when it
loses it: lying in the level at spawn (section 3), leaving its holder (dropped, given out of a container, thrown)
and taken (section 4), the starting transform and velocity of an item that leaves its holder, with the search for
a free place and what an event that puts an item at a position does (section 5), where the simulation's record of a
dropped item is put (4.5), what the record's Item update does at spawn (section 6), each frame (section 7), and the
worked example of a medkit the player drops (section 8). It is PH-6 of `docs/behavior/physics-scope.md`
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
  `contacts`): what a shell does once activated; a contact's materials, the pass-through flag 0x80 and a
  geometry's own contact callbacks (`contacts` 2.3), the class word (`contacts` 1.3); a saved element state
  (`resting` 7.5);
- `docs/behavior/physics-library.md` (cited as `library`): stepping one body alone (4.4);
- `docs/behavior/script-api-inventory.md` (cited as `inventory`): the drop messages and the server's handling of
  them (5.1, 5.2);
- `docs/formats/bone-physics.md` (cited as `bone`): *used shape* (2.2), masses (5);
- `docs/behavior/object-visual-and-transform.md` (cited as `OV`): the object's transform *X* and its rotation
  rows R[0], R[1], R[2] (4); `docs/formats/skeleton-ogf.md` (cited as `SK`): bones and the model-space bone
  matrices;
- `docs/formats/sav.md` (cited as `sav`): the spawn packet's parent id (7.2), the Item block and the Item update
  (7.4.1), the class ids per kind (7.4.2), the client data's item block (8);
- `docs/behavior/script-api-class-ids-and-the-object-factory.md` (cited as `factory`): which object a class id
  creates;
- `docs/behavior/inventory-screen.md` 5.7 (dropping an item);
- `docs/behavior/weapon-attachment.md` (cited as `weapon-attachment`): a weapon's strap keys and can-strap flag (1.2),
  the holder's bones (4.1); `docs/behavior/stalker-weapons.md` (cited as `stalker-weapons`): the stalker's item
  handler, its goals (2.2) and actions (2.4);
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
portions left, or the item's **can-take flag** clear) is made invisible and disabled and marked, so it gets no
shell [P2c]. Nothing else marks an item [P2c]. The can-take flag is set when an item is made; loading the item's
section clears it when the section has `can_take` false and leaves it set when the key is absent; nothing else
changes it. No eatable section of the data has `can_take`, so in the shipped data only the portions decide [P2d].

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

### 4.5 The simulation's record of a dropped item

When an item leaves its holder through the server (`inventory` 5.1, step 5), the server first hands the leave to
the simulation, which places the record as follows, and then takes the holder off the item's record [R1]. "Known" means
entered in the simulation's registry of objects; "listed on the level" means entered among the current level's
objects (**believed**, from the registries the test reads).

1. The holder's record is known, the item's record is not listed on the level and is known (**believed** the case
   of every item an owner drops): the item's record takes the holder record's **position** (`sav` 7.2) and its
   Object block's game-graph vertex, distance and level-graph node (`sav` 7.4.1), and is listed on the level when
   that game-graph vertex lies on the current level.
2. Otherwise, when the item's record is known: nothing more.
3. Otherwise (the item's record is not known): it takes only the holder record's game-graph vertex and level-graph
   node, two of its state marks are set (meaning **unestablished**) and it is entered into the registry.

So the record is put where its holder's record is, not where the item's shell is put or comes to rest. (The names
of the copied fields are **believed**: four fields of the record's position and Object block, copied each from the
same field of the holder's record.)

Later messages do not move the record's position [R1, R2]:

- **Event 29** (5.5): the server passes it on unchanged to its own client, where the item handles it (5.5); the
  record's own handling of events reacts only to two other event numbers, so the record is left as it was.
- **An object update** the server reads for the item: it writes the item part's own state (the Item update,
  `sav` 7.4.1), not the record's position.
- **A save packet** the server reads for the item: it writes only the record's client data (`sav` 8).

## 5. A dropped item's starting transform and velocity

### 5.1 The transform update

Items other than weapons, artefacts, grenades and the bolt (5.1.1) [A3, A3b]: when the item's parent is an
owner, the owner's model's bones are computed and the item's position (only; its rotation is not changed) becomes:

- **p** = the model-space position of the owner's **position bone**, carried into the world by the owner's
  transform;
- but when the direction from the position bone to the owner's **direction bone**, normalised, has a length
  below 1e-7 (the two bones at the same place), the model-space position itself, not carried into the world.

Nothing changes when the parent is not a living being, when it is a monster (every monster answers the test that
ends the update at once; the player, stalkers and the trader do not) [A3e], when the item is in the owner's list
of attached objects, or when the owner is a stalker shown with its corpse model (the player and the trader never
are) [A3, A3b].

Each owner answers with three bones: a **position bone**, a **direction bone** and a **third bone** (used by
5.1.1) [A3c, A3f, A3h]:

| Owner | Position bone | Direction bone | Third bone |
|---|---|---|---|
| player (`O_ACTOR`) | `weapon_bone0` of its section: `bip01_r_finger1` | `weapon_bone1`: `bip01_l_finger1` | `weapon_bone2`: `bip01_r_finger11` |
| stalker, weapon strapped (below) | the weapon's `strap_bone0` | the weapon's `strap_bone1` | the weapon's `strap_bone1` |
| stalker, otherwise | `weapon_bone0` of its section | `weapon_bone2` when its first queued script animation was queued with the hand flag (below), else `weapon_bone1` | `weapon_bone2` |
| trader | `bip01_r_hand` | `bip01_l_finger1` | `bip01_r_finger2` |

- **Weapon strapped**: the stalker's active slot holds a weapon and the stalker's weapon-handling state marks the
  weapon as strapped (the mark the script method `weapon_strapped` also reads, which adds its own tests) [A3f].
  The stalker's answer then also sets the weapon's **strapped mark**, and clears it when the active slot holds a
  weapon that is not strapped. In the data the 67 sections that name strap bones all name `bip01_spine2` and
  `bip01_spine1`; all 94 stalker sections name `bip01_r_finger1`, `bip01_l_finger1`, `bip01_r_finger11`
  [A3f]. In the data, 29 of the 92 weapon sections name neither strap bone (the knife, the binoculars, the pistols
  and the RG-6, in their single-player and multiplayer sections); the other 63 name both [A3i].
- **A strapped weapon without strap bones.** A weapon starts with no strap bone names and keeps a name only when its
  section has the key; a missing key also clears the weapon's can-strap flag (`weapon-attachment` 1.2) [A3i]. The
  strap bones are looked up in the stalker's model when the weapon differs from the one they were last looked up for
  (`weapon-attachment` 4.1); for a weapon without names the lookup by name is given no name, and it reads the name's
  characters through an empty pointer as soon as the model has a bone (every model has), so it fails with an access
  fault (**believed** to end the game, with no message of the game's own) [A3i]. Whether a stalker's handler can
  hold the strapped state while such a weapon is in its active slot is **unestablished**; it is **believed** not to
  arise in ordinary play: a strap goal for a weapon that cannot be strapped becomes an idle goal
  (`stalker-weapons` 2.2) [A3i], and hiding a strapped weapon to take out another needs unstrapping first
  (`stalker-weapons` 2.4).
- **The hand flag**: the script method `add_animation(name, a, b)` queues an animation for a stalker; the flag is
  its second argument `a`. Only the first animation of the queue counts; with the queue empty, `weapon_bone1` is
  the direction bone [A3f].

**A bone the model lacks.** Naming a bone the owner's model does not have gives the bone number 65535, which every
transform update (5.1, 5.1.1) uses unchecked as an index into the model's bones: what it reads is outside them
(undefined in the original; no fatal error) [A3g]. It does not arise with the shipped data: each of the 184 models
under `meshes\actors\` has every bone the player and stalkers name (the trader's model lacks only `bip01_spine2`,
which the trader does not name), and all 1,074 player and stalker records of `spawns\all.spawn` and all 904 visuals
of the character descriptions name models there [A3g].

The item's rotation is whatever its transform last held: as it was when it was taken, for an item picked up in
the world (its transform read from its shell, section 7); from its record for an item created in an inventory
(**believed**: nothing else sets an inventory item's rotation, which was not searched exhaustively).

#### 5.1.1 Weapons, artefacts, grenades and the bolt

Each of these kinds has its own transform update, which sets the whole transform *X* (rotation and position) from
the holder's bones, the item as held in the hands [A3d]. All three run at most once per frame: a second call in
the frame that already ran it changes nothing [A5d]. Each changes nothing when the parent is not a living being
(weapons too in single play), or the holder is shown with its corpse model; weapons, grenades and the bolt also
when the item is in the holder's list of attached objects (artefacts are not tested for it) [A5d]. They do not
test for monsters: a monster's bone answer sets no bone numbers, so with a monster as holder the bones used are
whatever the storage held (undefined in the original) [A5d].

Otherwise, with the holder's bones computed and its answer of 5.1 (position bone *P*, direction bone *D*, third bone
*T*; model-space bone matrices of `SK`, rows R[0] … R[2] and position **c**) [A5]:

1. **Which bone gives the direction.** Weapons: *T* instead of *D* when the weapon's `hand_dependence` (an integer
   of its section) is 1, or the weapon is in state 3 (reloading: the state entered by a reload, which plays its
   `snd_reload`; at the end of its animation the magazine is filled and the weapon goes back to state 0 [A5c]), or
   the holder's health is not above 0 (**believed** its health: a value of the holder's conditions). Artefacts, grenades and the bolt: always *T*.
2. **The model-space frame.** With **d** = (that bone's **c**) − *P*.**c** and **j** = *P*'s R[1]:
   - weapons: when |**d**| < 1e-7, the frame is the holder's rotation with position *P*.**c**, not carried into the
     world (step 3 is skipped). Otherwise **d̂** = **d** / |**d**|, **a** = **j** × **d̂** (not normalised),
     **b** = normalise(**d̂** × **a**);
   - artefacts, grenades and the bolt: **d̂** = **d** normalised, **a** = normalise(**j** × **d̂**),
     **b** = normalise(**d̂** × **a**), where each normalisation is skipped for a vector whose squared length is not
     above 1.1754944e-38 (so two bones at the same place give zero rows).

   The frame has rows **a**, **b**, **d̂** and position *P*.**c**.
3. **Into the world**: the frame is multiplied by the holder's transform (frame × holder's *X*, row vectors).
4. **The offset**: *X* = offset × (the result), with the offset [A5b, A5s]:
   - weapons: the **strap offset** when the weapon's strapped mark is set, else the **hand offset**. The hand offset
     is made from the section's `orientation` (three angles in degrees) and `position`; the strap offset from
     `strap_orientation` and `strap_position` (degrees), or is a copy of the hand offset when either key is
     missing;
   - artefacts, grenades and the bolt: the **attach offset**, made from the section's `attach_angle_offset` (three
     angles in radians, as written) and `attach_position_offset`; the identity when `attach_angle_offset` is
     absent (every item section loads it).

   An offset made from angles *a*, *b*, *c* (in radians) and a position **q** has, with `sa` = sin *a*, `ca` = cos
   *a*, `sb` = sin *b*, `cb` = cos *b*, `sc` = sin *c*, `cc` = cos *c* [A5b]:

   | Row | Value |
   |---|---|
   | R[0] | (`cc·ca − sc·sa·sb`, `−sc·cb`, `sc·ca·sb + cc·sa`) |
   | R[1] | (`cc·sa·sb + sc·ca`, `cc·cb`, `sc·sa − cc·ca·sb`) |
   | R[2] | (`−cb·sa`, `sb`, `cb·ca`) |
   | position | **q** |

The weapon's strapped mark is clear when the weapon's section is loaded, is set and cleared only by a stalker
holder's answer (5.1), and is cleared when the weapon leaves a holder, after the steps of 4.2 [A5d] (so a dropped
weapon is placed with the offset its last holder's answer chose).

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

[A4, A4b, A4c]

1. The shell's **extents** along *X*'s three axes are taken: for each axis, the least and the greatest extent of
   all elements along it; the probe's lengths are (greatest − least) per axis, and its centre is the sum over the
   axes of axis × (least + greatest) × 0.5.
2. A **probing body** is made: total mass 1 (the mass of a sphere of radius 100000, adjusted to 1), a box of
   those full lengths, placed at that centre and rotated like *X*, and switched on.
3. The item's shell is taken out of the spatial registry of objects (so the probe does not meet it, **believed**).
4. The search [A4b, A4c]:
   1. The probe is made active; the world is frozen (`world` 5), which sets every active object aside, the probe
      included; the probe alone is then made active again.
   2. **The start depth *d***: the recorded depth is set to 0 and the probe's geometry gets a contact callback
      (`contacts` 2.3, item 3) that adds the depth of each contact it sees to the recorded depth; a contacts-only
      pass runs (`world` 5: every active object, so the probe, runs its collision pass of `contacts` 1.1, and the
      contacts are dropped without solving). *d* is the recorded depth after it: the **sum** of the depths.
   3. **Two speed limits**, from the step length *h*: linear *l* = the smaller of (1/*h*) · *d* / 15 and
      (1/*h*) · (the greatest of the three lengths) / 15 capped at 150; angular, (1/*h*) · 0.0261799 capped at
      9.817477.
   4. The probe's contact callback is replaced by one that keeps the **deepest** depth it sees in the recorded
      depth and changes the contact: its friction is multiplied by a stored factor that no code writes (so 0:
      frictionless, **believed** from the factor's zero initial value), its soft ERP becomes 1 and its soft CFM
      1e-10.
   5. **The kept state** [A4f]: the state of every element of every object active at this moment is kept (the
      fields of an element state, `resting` 7.5: position, orientation, linear and angular velocity, force, torque,
      on/off). The probe has no elements; a character body counts as one. The objects active at this moment are the
      probe and those the contacts-only pass of step 4.2 woke (**believed**, from the waking rule below).
   6. Up to 10 rounds of up to 15 steps; each step: the recorded depth is set to 0; one world step (`world` 3, with
      its step counter; only the active objects are stepped); then every active object is given the two limits.
      When after a step the recorded depth is below **0.01**, the search stops.

   Both callbacks see a contact only while it is still made, and skip it when either of its materials is
   pass-through (0x80, `contacts` 2.3). The probe's geometry is a box of material 0 (the first material) on its
   body; its class word is 0x4 (`contacts` 1.3), so it meets the level and the other objects as any active object
   does (`contacts` 1.1): the other objects are set aside but keep their place in the spatial index (**believed**
   they are met as resting objects are, `contacts` 1.5). A set-aside object a probe contact joins is made active
   again alone (`contacts` 1.5's waking) and is stepped for the rest of the search (**believed** from the waking
   rule).

   **The probe's gravity stays on** [A4d]: nothing in the item's activation or in the search switches it, so the
   probe keeps the gravity every body has when made (`world` 1.4) and falls with the world's gravity in each world
   step. (Of the four procedures that run this search, one other than the item's switches its probe's gravity off;
   section 9.)

   **Limiting a velocity.** A velocity **u** above its limit *m* (|**u**| > *m*) becomes **u**′ =
   **u** · (1 / (|**u**| / *m*)); one not above it stays as it is.

   **What each active object does with the limits** [A4c, A4e]:

   - **The probe** uses only the linear limit: when after a step its linear speed exceeds *l*, its velocity is set
     to **v**′ − **v** (**v** its velocity, **v**′ the limited one) and its angular velocity to 0, its body alone is
     stepped by *h* (`library` 4.4), and its velocity is set to **v**′; so the step moves it as if at **v**′. At a
     speed not above *l* nothing is done.
   - **A character body** does the same with its own body: only the linear limit is used.
   - **A shell**, for each of its elements that is active: the element body's linear velocity is limited by *l* and
     its angular velocity by the angular limit. When either was above its limit, both velocities are set to
     (limited − present), the body alone is stepped by *h* (`library` 4.4), and both are set to the limited values;
     otherwise nothing is done.
   - The kinds of physics object that have no elements do nothing.

   **After each step** (the probe's own post-step work, `world` 3 item 8), the probe's rotation is set to the
   identity and its angular velocity to 0, and any component of its position or velocity that is not a finite
   number is replaced by the last finite value kept for it (each finite one is kept). So the box is rotated like
   *X* only in the first step's contacts; from the second step on its sides are along the world axes.
5. **The given-back state** [A4f]: after the last step, whether or not the search succeeded, and before the world
   is unfrozen, each element kept in step 4.5 of the search gets back its kept linear velocity, angular velocity
   and on/off state: its present state is read and written back with those three fields taken from the kept state,
   the others (position, orientation, force, torque) as they now are. For a shell's element the writing is `resting` 7.5's
   application of a saved element state; what the writing does for a character body is **unestablished**. An
   object woken during the steps (after the keeping) is not kept and keeps the velocities the steps left it
   (**derived**).
6. The world is unfrozen; the shell is put back into the spatial registry; the shell is moved by the probe's
   displacement (its final position − its starting centre), whether or not the search succeeded; the object's
   transform is read back from the shell.

### 5.4 Grenades and the bolt

A grenade or the bolt that leaves its holder without being launched is activated as the items of 5.2 (transform
update, general activation). When launched (PH-17), its shell is made by the item build (1.2) and activated at the
launch transform with the launch's linear and angular velocities, without the free-place search; its drags are
then set to 0 / 0, and for the bolt to 0.0001 / 0.05 [T1]. The launch values are PH-17's.

### 5.5 Event 29: putting an item at a position

`drop_item_and_teleport` (`inventory` 5.2) sends event 29 with a position **p** after its drop; the level passes it
to the item, whose handling is the same for every item kind [E1]:

1. **p** is read.
2. If the item has a shell, its **first element's** state is read (the fields `resting` 7.5 applies: position,
   orientation, linear and angular velocity, force, torque and whether its body is on; and the previous position and
   orientation the element keeps for drawing), its position and its previous position are replaced by **p**, and
   the state is written back as `resting` 7.5 applies a saved element state: the body's position is set to **p**
   (only when the element is active), the orientation, the velocities, the force and the torque are set again to
   the values read, and the body's on/off state is set to what was read (so a resting item stays at rest, a moving
   one keeps moving).
3. If the item has no shell (an item a holder holds, 4.3), nothing happens.

So only the first element moves; the item's rotation, velocities and rest state are kept; the free-place search
does not run. (`drop_item_and_teleport`'s drop comes first; that the level applies the drop, which gives the item
its shell and runs the search of 5.3.1, before event 29 is **believed**, as in 4.4.) The object's transform then
follows its shell in the frame's update (section 7).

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
- `world` 1.4 ("the search for a free place (section 5) switches off the gravity of its own probing body"): the search
  is run by four procedures, and only one of them switches its probe's gravity off; the item's activation (5.3.1)
  does not, so its probe falls with the world's gravity.
- `inventory` 5.2 ("What the item does with it is **unestablished** (**believed**: it is put at `position`)"):
  established in 5.5: only an item with a shell is moved, its first element's body to `position`, keeping its
  rotation, velocities and rest state.

## 10. Unestablished and believed

- **Believed**: the box and box-and-sphere builders are never called (1.4); every kind is made invisible and disabled
  when taken (4.3); a drop is not marked as just before destruction (4.2); the source's "give out" and the
  destination's "take" are applied in the order sent (4.4); which registries the record's placement tests, and the
  names of the fields it copies (4.5); an inventory item's rotation is set by nothing but its shell and its record
  (5.1); the probe does not meet the item's own shell, meets the set-aside objects as resting ones, wakes those
  its contacts join, and its friction factor is 0 (5.3.1); the objects active when the search keeps its state are the
  probe and those its contacts-only pass woke (5.3.1); event 29 is applied after the drop sent before it (5.5);
  the Item update's network reading does not happen in single player (6); a stalker's handler does not hold the
  strapped state with a weapon that cannot be strapped in its active slot, and the failed lookup ends the game (5.1).
- **Unestablished**: whether a transfer's two messages are applied in the same frame (4.4); the meaning of the two
  state marks set on an unknown record (4.5); whether a stalker's handler can hold the strapped state with a weapon
  that cannot be strapped in its active slot (5.1); the step outside single-player games (5.3); what giving back the
  kept state does for a character body (5.3.1).

## 11. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: `config\system.ltx` and its includes (every section of an item class id, its model, its
  `inv_weight`, its offset keys and `can_take`; the player's, stalkers' weapon-bone keys; every section's strap
  bones; every weapon section's strap bone keys), every model those sections name and every model of an item record
  (bones, bone physics data), every model under `meshes\actors\` (bones), `config\gameplay\*.xml` (character
  visuals), `spawns\all.spawn` (every record of an item class id, its parent and model; every player and stalker record's model).
- Analysis: static analysis of `bin\xrGame.dll` (whole-binary headless Ghidra decompilation and instruction
  listing; its run-time type information for the tables of virtual functions and the class hierarchies; the object
  factory's table) of the item kinds' shell makers, the artefact and item builds, the box and box-and-sphere
  builders and every slot call that could reach them, the item spawn and set-up, the level's spawn of an object and
  its update messages, the parent-change steps of every item kind, the eatables' mark, the activation of a dropped
  item by kind and parent, the general activation, the shell's activation with two transforms and its velocity
  setter, the transform update of inventory items and the owners' weapon bones, the free-place search and its
  probe, the grenades' and the bolt's activation, the inventory box's and the container window's messages, the
  item's frame update, every caller of the shells' mass and density setters, the transform updates of weapons,
  artefacts and missiles with their offsets and the owners' bone answers, the eatables' usability, the
  simulation's handling of a leave, the free-place probe's callbacks, limiter and post-step work, and the items'
  event handling; every procedure that runs the free-place search and every gravity switch in them, the speed
  limiters of every kind of physics object, the search's keeping and giving back of element states, the server's
  handling of events, object updates and save packets for an item's record, a weapon's creation and its strap
  keys, and the stalker's strapped bone answer; of `bin\XR_3DA.exe` (Ghidra decompilation) for the engine's parent
  change and the bone lookup by name with its search. Constants read from the binary. The transform updates and the
  offset construction were also run instruction by instruction in an interpreter of the binary's own code
  (`emu.py`, `xf.py`, `hpb.py` in `checks/item-physics/`) on prepared holders and bones; no debugging, and the game was not run. The checks in
  `checks/item-physics/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- 3: the bast artefact (`AF_BAST`) at spawn also installs a contact handler on its shell's elements (what it does is
  not described); the drop activation (5.3), which rebuilds the shell, does not install it again.
