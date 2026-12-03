# Contacts of movable bodies

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the contacts the physics
world gathers in a step: which pairs of objects are collided (bounds overlap, the motion rays of fast objects,
the collision filters), how contacts of box, sphere and cylinder geometries are made with the level's static
mesh and with each other (count, point, normal, depth), the contact properties of every pair of materials, the
liquid damping, the bounce, and which bodies a contact joins. It is PH-4 of `docs/behavior/physics-scope.md`
(section 3); the world's solver takes the contacts this spec makes (`world` 3, item 3; 4.2). Section 7 states
what the first case the game needs, the trader's door leaf against the player's body at the Escape bunker,
takes.

Builds on (not repeated):

- `docs/behavior/physics-scope.md` (cited as `scope`): terms *body*, *shell*, *joint*, *step*, *frame*; the
  model user-data keys (1.3);
- `docs/behavior/physics-world.md` (cited as `world`): *object*, *group*, *active* objects, the order of a step
  (3), the groups, their limits and the solver (4.2), resting shells (4.4);
- `docs/behavior/physics-library.md` (cited as `library`): the shipped library, *public 0.5.0*, its colliders
  and their changes (6), the contact rows (5.2);
- `docs/behavior/physics-shells.md` (cited as `shells`): elements, their geometries and materials (2.2), the
  collide keys and the collision group number (5.2);
- PH-5, resting and waking (`physics-resting.md`, cited as `resting`): a shell activated at rest;
- `docs/behavior/step-assistance-movable-bodies.md` (cited as `step`): the player's body's touch flag and its
  rules for contacts with movable bodies;
- `docs/formats/level-cform.md` (cited as `cform`): the static mesh, its triangles' front side (2.3), the game
  materials and their flags (3), the contact properties (4.2), the player's body (5);
- `docs/behavior/player-body-contacts.md` (cited as `pbc`): the player's rules for movable bodies, the outer
  sphere.

Conventions:

- A **geometry** is one collision shape (the library's term): a box, a sphere or a cylinder. A geometry lies on
  an element's body, or on none (static geometry). Each object of the world has one **collision space** holding
  its geometries (`shells` 2.2). The library's own names (ERP, CFM, `dContact`, `dCollide`, the first and second
  geometry of a contact, *public 0.5.0*) are its published interface.
- A contact's **normal** is the library's: it points from the contact's second geometry towards its first
  (public 0.5.0's convention, e.g. sphere–sphere: first centre minus second centre) [T2]. "Front normal" and
  "front side" of a triangle are `cform` 2.3's.
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**; what could not be established is marked **unestablished**.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/physics-contacts/` (`python3 checks.py` runs them all); ids `SR-…` are run by `shapeless_root.py` in
  the same folder (`python3 shapeless_root.py`), ids `CL…`, `CS…` and `CB…` by `cyl.py` there (`python3 cyl.py`),
  ids `N…`, `X…` and `Q…` by `levels.py` there (`python3 levels.py`); ids `CF-…` by `checks/spec-conflicts/checks.py`
  (`python3 -I checks.py`).

## 1. Which pairs are collided

### 1.1 An object's collision pass

At the contact phase of each step (`world` 3, item 3) every active object, in the order of the active objects,
runs its collision pass; the player's body and shells run the same pass [SR-B11b]; only the active objects run
passes [SR-B11d]. It does, in this order [P1]:

1. **Motion rays**, only for an object carrying the ray mark (1.4).
2. **Other objects**: a box query of the physics objects' spatial index with the object's box; every object
   returned, other than itself, whose "to be collided" mark is set and which the collision filter (1.3) does
   not exclude, is collided with it as a pair (1.2) [P2].
3. **The level**, unless the object's class carries *ignore static* (1.3): its collision space is collided with
   the level geometry (section 3) [P1, P7].
4. Its own "to be collided" mark is cleared, so objects whose passes come later in the step skip it: each pair
   is collided once per step, in the pass of whichever of the two comes first among the active objects (1.5:
   an object woken by a contact is appended at the end) [SR-B11b].

**The object's box** is the bounding box of its collision space (for a shell and for a character body alike):
its centre and its half extents per axis are what the query uses; the largest half extent is kept as its
radius [P2, Q1]. The spatial index (code of the engine's executable, `bin\XR_3DA.exe`) holds each object by a
sphere: for a physics object, that box's centre and radius, entered again every time the box is updated (1.5)
[Q1]. A box query returns the objects of the physics objects' kind whose sphere's bounding cube (centre ± radius
on each world axis) overlaps the query box (centre ± half extents) on all three world axes, touching included
(an object is skipped only when the query's minimum exceeds the cube's maximum, or the cube's minimum exceeds the
query's maximum, on some axis) [Q2]. The index is a tree of cubic nodes, each bounding its objects with twice its
half size, its eight children of half its size; it only narrows the search (**believed**: it leaves out no
object meeting the test, each being entered in a node whose bounds hold its sphere) [Q2]. The order in which the
query returns objects (the order of the pairs in a pass) is **unestablished**.

### 1.2 A pair

For a pair met in the pass of object A, B being the other [P6]:

- B is told of the pair first (shells and character bodies do nothing then).
- With `jA`, `jB` the joint counts of the two groups so far (contacts counted as joints, `world` 4.2) and `bA`,
  `bB` their body counts: contacts are made only when `1500 − jA − jB > 0` and `bA + bB < 500`, and then at
  most `1500 − jA − jB` of them.
- The library collides **A's collision space first and B's second**, asking for at most 810 contacts and using
  at most the first 809 (`world` 4.2) [P6]. The library collides space with space as public 0.5.0 does (every
  geometry of one with every geometry of the other whose bounds overlap; `library` 6.1).
- Each contact is then handled as section 2 states; a contact still "made" at the end becomes a contact joint.
- If at least one contact joint was made, B's group is merged into A's for the rest of the step (`world` 4.2;
  1.6 for the solver requests), and B, if not active, is made active (woken; 1.5) [P6, T2, SR-B12].

### 1.3 The collision filter

Each object carries a **class word** of bits and a **group number** (0 when made) [P4]:

| Bit | Meaning here | Set |
|---|---|---|
| 0x1 | has a group number | with the number, from the counter of `[collide] not_collide_parts` (`shells` 5.2) |
| 0x2 | ignore static | `[collide] ignore_static` when the shell has fixed bones (`shells` 5.2) |
| 0x4 | dynamic object | for every shell and character body when made; cleared for the static-geometry objects (breakables before they break, climbable objects) |
| 0x8 | ignore dynamic objects | only in game modes other than single play: a death shell, and every other shell object except rockets and grenades in a routine of theirs (**believed**: their activation) [P10] |
| 0x10 | character | when a character body is made |
| 0x20 | ignore characters | see below |
| 0x40, 0x80 | small object, ignore small objects | `[collide]` / `[collide_parts]` `small_object`, `ignore_small_objects`; a death shell gets 0x80 |
| 0x100 | a third class (**believed**: ragdolls) | by a setter of its own; which objects call it: **unestablished** |
| 0x200 | ignore the class 0x100 | `[collide] ignore_ragdoll` |

The filter, with `a` and `b` the two class words [P3]:

- if both have 0x1: the pair is collided only when the two group numbers differ;
- otherwise the pair is excluded when `((b & 0x114) << 1) & a & 0x228` or `((a & 0x114) << 1) & b & 0x228` is
  not 0. So a bit 0x8, 0x20 or 0x200 of one object excludes the other object having 0x4, 0x10 or 0x100
  respectively.

The masks are fixed (set when the world is made) [P3]. Bits 0x40 and 0x80 are written but never read: the
small-object keys have **no effect** [P5]. Bit 0x2 is read only by the pass (1.1, item 3) [P5]; neither the ray
pass nor the level pass applies the filter [P11, P1].

**Ignore characters (0x20).** A shell can carry a mark "ignore characters once at rest". A shell is made without
it, and only a death shell gets it: when activated in single play; nothing else gives a shell the mark [P10, R1,
R2]. A shell carrying the mark gets bit 0x20 each time, after a step in which it was active, none of its bodies is
left switched on (`world` 4.4), so also when it comes to rest again after being woken; it gets it too when it is
switched off as a whole (as below the floor, `world` 4.5), when it is taken out of the world (deactivated), and
when one of its elements is given a state with its body switched off while that body is on [R4]. Being activated
switched off (`resting` 1) does not give it: such a shell gets bit 0x20 only once it has been woken and then comes
to rest or is switched off [R4]. Whether code outside the physics part of the game library runs that routine too
is **unestablished**. Besides, a death shell gets bit 0x20 at once in one state of the dying character (meaning
**unestablished**) (PH-15) [P10]. Bit 0x20 is set in no other way, and nothing clears it [R3, R6].

In the data `[collide]` reaches the class only as `shells` 5.2 states (`ignore_static` 704 records,
`not_collide_parts` 39 models, `ignore_ragdoll` 3 records); `small_object` keys change nothing (above).

### 1.4 Motion rays of fast objects

A shell gets the **ray mark** from one function, which also lists every geometry of the shell for the rays; a
thrown missile (the bolt, grenades) calls it when launched; other callers are **unestablished** (PH-17), and no
character body gets the mark [P9].

Each geometry keeps a **previous centre**: none when the geometry is made (stored as −∞), and set to the
geometry's centre at the end of each of its collisions with the level (section 3) [P8]. For each listed
geometry with a previous centre whose distance `L` from the current centre is at least 10⁻⁵ m [P8]:

- a ray from the current centre towards the previous centre, of length `L`, is cast through the physics
  objects' spatial index;
- every object it returns, other than the object itself, whose "to be collided" mark is set, is collided as a
  pair (1.2) with a ray geometry standing for that geometry: the ray (from the current centre, towards the
  previous one, length `L`) as the first geometry, the other object's space as the second. No filter applies
  [P11].
- Ray–box and ray–sphere contacts are the library's (public 0.5.0's ray colliders; point, normal and depth as
  they give them); ray–cylinder contacts come from a test of the game's own whose rule is **unestablished**,
  with their normals negated. In every case the contact's first geometry is then replaced by the moving
  geometry, so the contact acts on the moving object's body and the other's [P8, P11].

So a fast object meets objects it passed through between two steps. Rays do not meet the level. An object
with `ignore static` never stores a previous centre, so it casts no rays (derived).

### 1.5 Resting objects: the "to be collided" mark and waking

An object's **"to be collided" mark** is set whenever its box is updated: after every step it was active in,
after its post-step work (in which a shell that has come to rest leaves the active objects, `world` 4.4) [SR-B11],
and when a shell is entered in the physics objects' spatial index, which it is whether activated switched on or
off (`resting` 1) [SR-B8d]. Only the object's own collision pass clears it [SR-B11c], and only active objects run
passes (1.1) [SR-B11d].

So a resting shell keeps its mark set, and every active object whose box overlaps its box (as last updated) is
collided with it at every step, exactly as with an active one (subject to the filter, 1.3).

**Waking.** When a pair yields at least one contact joint, the two groups are merged for the step and, if the
other object is not active, it is made active [SR-B12]: taken off the resting list (`world` 4.4) and appended to
the end of the active objects, so it runs its own collision pass later in the same step and is solved with the
merged group [SR-B12c]. The count is that of contact joints made: a contact the callbacks drop (2.3) makes none
[SR-B12b]. That stepping the merged group switches its bodies back on is `library` 4.1's rule (every listed
body's disabled flag is cleared).

### 1.6 The merge and the solver requests

A merge adds the other group's own requests (the exact-solver request of a shell with fixed bones, `shells` 3.5,
among them) to the colliding object's own requests, which the per-step copy keeps from then on [SR-B13, SR-B4c]
(**believed** consequence: from that step on, every group the colliding object heads with fewer than 30 joints is
solved by the exact stepper). Which solver solves a merged group in the step of the merge, and in later steps,
depends on which object's group heads it (**unestablished**).

## 2. Contact properties and what a contact joins

### 2.1 Materials

The two materials of a contact (`cform` 3) are found as follows [C2]:

- a geometry on an object carries its element's material (`shells` 2.2);
- a contact with the level carries its triangle's material, written by the level collision into the contact
  (section 3); the level geometry is always a contact's first geometry (1.1, item 3).

### 2.2 The properties

Every contact, with the level or between objects, with materials `A` and `B`, step `h`, the world spring `S`
and damping `D` (`cform` 4.2) [C1]:

- mode: soft ERP, soft CFM, friction pyramid in both directions (the library's `dContactSoftERP`,
  `dContactSoftCFM`, `dContactApprox1`);
- friction `μ = A.friction × B.friction`;
- `k = h × A.spring × B.spring × S`, `d = A.damping × B.damping × D`; ERP `k / (k + d)`, CFM `1 / (k + d)`;
- **bounce** only when both materials are bouncy (flag 0x4): bounce mode on, bounce `min(A.bounce, B.bounce)`,
  bounce threshold speed `max(A.bounce start speed, B.bounce start speed)`; otherwise no bounce mode (the unused
  fields hold 0.01 and 1.5).

This is `cform` 4.2's rule, now for every pair, two dynamic materials included [C1].

### 2.3 Handling a contact

For each contact the library returned, in order [C2, C3, C4]:

1. Properties as 2.2. A contact with the level whose material is **pass-through** (0x80) starts as not made;
   every other contact starts as made.
2. **Liquid** (2.4).
3. The second geometry's own contact callbacks, then the first's (each can change the contact and whether it is
   made; the player's shapes have some, `step` 2.1).
4. Each geometry's crossed-triangle records (section 3.3) whose triangle is pass-through are dropped.
5. The second geometry's object's contact callback, then the first's: a shell's does nothing; the player's
   body applies its rules (`cform` 5.4, `step`, PH-8).
6. If either geometry still holds a crossed-triangle record, the contact's friction becomes **infinite** [C4]:
   the first friction coefficient `μ` is set to IEEE single-precision +∞ (bits 0x7F800000, copied without
   conversion), the library's own +∞ (`library` 2). Nothing else changes in this step: the second coefficient
   `μ2` keeps its value and the mode its flags (2.2's mode has no `dContactMu2`, so the library uses `μ` in both
   friction directions; a callback of items 3 and 5 may have changed the mode) [C4b].
7. If the contact is made and fewer than the pair's limit (1.2) have been made, it becomes a **contact joint** of
   the step's contact group (emptied after the step, `world` 3, item 10), put into the colliding group, and
   attached to the bodies of its first and second geometry [C3]. A geometry without a body (the level, a
   static-geometry object) gives no body: the joint then holds the other body against the fixed world.

The joint is of the library's ordinary contact kind; the capped kind (`library` 5.2, item 5) is made only by
the player's body's callback (PH-8) [C3].

### 2.4 Liquid damping

A contact with the level of a **liquid** material (flag bit 31, `cform` 3.2), whose other geometry holds no
crossed-triangle record [C5]:

- if that geometry has no body, the game stops with a fatal error ("static - static collision !!!");
- unless the material has flag 0x200 (none shipped), it is skipped for a geometry on an object with the ray mark
  (1.4);
- otherwise the body gets the damping value `1 − liquid factor` (`cform` 3.1, chunk 0x1004), the largest of the
  step's values kept, with that contact and its material recorded.

In its pre-step work (`world` 3, item 4) every object pushes each body holding such a value `q` (a shell: those
of its elements that are active; the player's body: its own) with the force `−k · v`, `v` the body's velocity,
`k = q² × 10000 × |v|`, at most (body mass) / `h`; no force when a quantity of the rule (believed: `k`) is below
10⁻⁷; when the material is not pass-through, the component of the force along the recorded contact's normal is
removed (only the part across it acts); then the value is dropped [C5]. The only shipped liquid material is
`materials\water` (liquid factor 0.8, so `q` = 0.2; pass-through, so the whole force acts; `cform` 3.2). This
settles the conditions `cform` 3.2 and 8 leave open (the "touching body's state" is the crossed records and the
ray mark).

## 3. Contacts with the level mesh

### 3.1 The level geometry

One geometry of a game-defined kind, made with the world, stands for the whole static mesh `level.cform`
(`cform` 2) [P7]. It collides with spheres, boxes and the game's cylinders only (no other kind gets contacts
from it), and only with a geometry whose "meets the level" mark is set: every geometry's is set when made; the
player's outer sphere clears it (`cform` 5.1) [L1]. Its contacts carry the level geometry first, the shape
second, so their normals point from the shape towards the surface (into the mesh); each carries the triangle's
material (2.1) [C2, L5].

### 3.2 The triangles near a geometry

A query box around the geometry's centre with half extents per world axis `i` [L2]:

| Shape | Half extent `e_i` |
|---|---|
| sphere radius `r` | `r + 0.04·|v_i|` |
| box sides `L_j`, rotation `R` | `0.5·Σ_j |R_ij·L_j| + 0.01`, plus `0.04·|v_i|` when on a body |
| cylinder radius `r`, length `l` (axis = column 1 of `R`) | `r·√(R_i0² + R_i2²) + 0.5·|R_i1·l| + 0.04·|v_i|` |

(`v` the body's velocity.) Each geometry keeps a list of triangles: it is fetched again, by a box query of the
static mesh (the engine's own query of its collision model) with half extents `1.3·e_i` about the current
centre, when the geometry has no previous centre or its query box (centre ± `e`) is not inside the box last
fetched; otherwise the kept list is used [L3]. Every triangle of the list is then tested against the **query
box** (centre ± `e`, sides along the world axes); only those passing take part [L4, N2]. With `a`, `b`, `c` the
triangle's vertices (in the mesh's order) minus the centre, the triangle passes when both hold:

- on each world axis `i`, some vertex has `≥ −e_i` and some vertex `≤ e_i` (the triangle's extent meets
  `[−e_i, e_i]`, ends included);
- with `m = (b − a) × (c − b)` (not normalised) and `r = |m_x|·e_x + |m_y|·e_y + |m_z|·e_z`: `−r < −(m·a) < r`
  (strict: a plane only touching the box fails).

The nine axes of the triangle's edges crossed with the world axes are not tested here (3.3's closer test adds
them).

### 3.3 Front side, crossing and push-out

Each geometry keeps, from step to step, its previous centre (1.4) and up to two **crossed-triangle records**, a
first and a second, each holding a triangle. The sphere, the box and the cylinder follow the same rules; only
their contacts (3.4, push-out below) and their support `s` (3.5) differ [N1 – N8]. For a triangle, `f` is its front
normal (`(v1 − v0) × (v2 − v1)` normalised, the vertices in the mesh's order) and `d = f·centre − f·v0` the signed
distance of the geometry's centre from its plane [L4]. `max` is the number of contacts the caller has room for.

One collision of the geometry with the level does, in this order:

1. **No previous centre** means the stored previous centre's x is −∞ (a geometry is made with all three
   coordinates −∞, 1.4) [N1].
2. **Kept records.** For each record held, `d` of its triangle is computed; when `d ≥ 0` (or not a number) the
   record is dropped, otherwise its slot's **bound** is `s(f) − d`. A slot without a record starts with bound +∞.
   The geometry is **inside** when it still holds a record. The front normal of each slot's record triangle as
   held at the start of the collision (one just dropped included) is that slot's **reference normal** [N3].
3. The **crossing mark** is cleared and the **list of triangles in front** emptied [N3].
4. For each triangle passing the query-box test (3.2), in the order of the list [N4, N5, N6]:
   - **In front** (`d ≥ 0`, or not a number), and only while at most `max − 10` contacts have been made in this
     collision: unless the geometry is inside, and unless the crossing mark is set while the geometry has a
     previous centre, the triangle's **ordinary contacts** (3.4) are added after those made; without a previous
     centre the triangle is also added to the list of triangles in front, whether it gave contacts or not.
   - **Behind** (`d < 0`): with `d_prev = f·previous centre − f·v0`, the triangle is ignored when `d_prev < 0`
     and the geometry is not inside (`cform` 4.1's rule). Without a previous centre `d_prev` is computed from the
     −∞ coordinates: it is −∞, so the triangle ignored, exactly when all three components of `f` are positive
     (a zero component gives a NaN, mixed signs a NaN, all negative +∞; none of these is below 0) [N9].
     Otherwise comes the **closer test**: the query box (3.2) against the triangle on the axes of 3.2's test and
     on the nine axes `world axis × edge`, by the separating-axis rule (on each of those nine axes the
     projections of the triangle's vertices, relative to the centre, must meet `[−ρ, ρ]`, ends included, `ρ` the
     box's projected half width) [N2]. A triangle failing it is ignored; one passing it is a **crossing
     candidate**:
     - **Within.** A point `X` lies *within* the triangle when, for each edge `k` (from `v0` along `v1 − v0`,
       from `v1` along `v2 − v1`, from `v2` along `v0 − v2`) with `m_k = f × edge_k`, `v_k·m_k ≤ X·m_k`: the
       line through `X` along `f` meets the triangle, its edges included [N4]. `P` is whether the centre is
       within the triangle.
     - **Crossing mark.** Set when the geometry is inside; otherwise, without a previous centre, when `P` holds
       and `s(f) > −d` (the shape reaches the plane); otherwise, when not set yet, when the point where the
       centre's path from the previous centre crossed the plane, `previous − t·(centre − previous)` with
       `t = d_prev / (d − d_prev)`, is within the triangle [N5].
     - **Slot.** With `P` the candidate competes for the first slot, otherwise for the second. Its push-out
       depth `p = s(f) − d` (compared before rounding to single precision) must be below that slot's bound,
       and for each slot that held a record at the start of the collision, `f` · that slot's reference normal
       must be above −0.70710677 (an angle below 135°). Then the triangle becomes that slot's triangle, `p` its
       bound and `f` its reference normal [N6].
5. **After the triangles**, only when the crossing mark is set (otherwise records stay as step 2 left them and
   no push-out contacts are made) [N7]:
   - **First slot**, when its bound is below +∞ (a candidate or a kept record). Without a previous centre it is
     abandoned (its record left as it is) when some triangle `T` of the list in front has the centre within it
     (by `T`'s own normal) and a vertex on or behind the slot's triangle's plane (`f·v − f·v0 ≤ 0`). Otherwise
     its push-out contacts (below) are written from the first of the collision's contacts, over any made before;
     the first record is held exactly when they are at least one, and then the collision's count of contacts
     becomes their number (the ordinary contacts are discarded).
   - **Second slot**, when its bound is below +∞. Without a previous centre the collision ends here (the second
     record left as it is) when any triangle of the list in front has a vertex on or behind the slot's
     triangle's plane. Otherwise, when fewer than `max − 10` contacts are counted, its push-out contacts are
     written after the counted contacts if the first record is held, else from the first contact; the second
     record is held exactly when they are at least one. The count becomes the sum when the first record is held,
     else their number when there are any.
6. The previous centre becomes the current centre, in every case [P8].

**Push-out contacts** of a slot, `f` its triangle's front normal: normal `−f` (into the mesh, 3.1), depth
`s(f) − d`, only when that depth is not negative: a sphere 1 contact at `centre − f·r`; a box up to 3 at its
vertices deepest along `−f`; a cylinder up to 3 on its rim, the second and third only when `|c| ≤ 0.70710677`
(`c` = axis · normal); never more than `max` [L7].

So a shape whose centre passes through a triangle's plane is pushed back out through that triangle, and keeps
being pushed out until its centre is in front again; while it holds a record it makes no ordinary contacts, and
every contact of that geometry, with the level or with objects, has infinite friction (2.3, item 6). Both tests
of a crossing candidate use the query box, which grows with the speed (0.04·|v_i|, 3.2), not the shape at its
pose: a shape thinner than its step's travel is caught as well. For example (derived), a box 0.044 m thick lying
flat (axes along the world's), falling at 5 m/s with steps of 0.01 s, moves 0.05 m per step; its query box's
vertical half extent is 0.022 + 0.01 + 0.04 × 5 = 0.232 m, so when its centre passes from 0.03 m above a
horizontal triangle to 0.02 m below it, both tests pass (the triangle lies 0.02 m from the centre, within the
box), the path's crossing point is within the triangle, and the triangle becomes the first record with push-out
depth 0.022 + 0.02 = 0.042 m [X3].

### 3.4 Ordinary contacts

**Sphere** (radius `r`), one contact per triangle at most [L6]:

- depth `r − d`; none when negative;
- with `u` a unit direction from the surface towards the centre, the contact has normal `−u` and point
  `centre − u·r`;
- if the centre's projection onto the plane lies inside the triangle: `u` = the front normal, depth `r − d`;
- otherwise the triangle's edges are tested in order (v0–v1, v1–v2, v2–v0), then its vertices: the first
  whose closest point lies within `r` of the centre gives the contact, `u` from that closest point towards the
  centre (when the centre is on it: (0, 1, 0)), depth `r − distance`;
- **duplicates**: an edge used marks that edge in every later triangle of the list sharing it with the opposite
  direction (the neighbour of consistent winding); a vertex used marks it in every later triangle using it; a
  triangle with any marked edge gives no edge or vertex contact, one with a marked vertex no vertex contact.

**Box** (half sizes `h_k`, axes `a_k`): a separating-axis test against the triangle [L5]:

- axes: the front normal (code 0; depth `Σ h_k·|a_k·n| − d`, none when negative); each box axis `a_k` with each
  triangle vertex (codes 1 – 9), considered only when all three vertices lie on one side of the centre along
  `a_k`; the nine products of the box axes with the triangle's edges (codes 10 – 18), whose depth, multiplied by
  1.05, must be smaller than the best so far to be chosen, and only when its contact point (below) exists;
  any axis that separates ends the test with no contact; the axis of least depth is chosen;
- the chosen normal `N` (the axis, signed towards the triangle) and depth `D`;
- code 0 [X1]: with `t_k = −(a_k·N)·2h_k` and `q_k = |t_k|` (the depth lost along the box's edge `k`), the
  first contact is the vertex `V = centre + Σ σ_k h_k a_k`, `σ_k = +1` when `t_k ≤ 0` (else −1, a NaN
  included), the vertex deepest along `N`, at depth `D`. Moving a point along edge `k` is `W_k(x) = x − σ_k·2h_k·a_k`.
  Three more points follow, at the depths given:
  - when `q1 ≤ q0`: `W_1(V)` at `D − q1`; then, when `q2 ≤ q0`, `W_2(V)` at `D − q2` and `W_1(W_2(V))` at
    `(D − q2) − q1`; otherwise `W_0(V)` at `D − q0` and `W_1(W_0(V))` at `(D − q0) − q1`;
  - when `q1 > q0`: `W_0(V)` at `D − q0`; then, when `q2 ≤ q1`, `W_2(V)` at `D − q2` and `W_0(W_2(V))` at
    `(D − q2) − q0`; otherwise `W_1(V)` at `D − q1` and `W_0(W_1(V))` at `(D − q1) − q0`.

  Each of the three is kept only when its depth is not negative (a NaN is not kept); a point not kept is
  overwritten by the next one. So 1 to 4 contacts;
- codes 1 – 9: one contact at that triangle vertex, normal ± that box axis, depth `D`;
- codes 10 – 18 [X2]: the cross axis `L` of box axis `a_k` and the triangle's edge `e` (from `v0` along
  `v1 − v0`, from `v1` along `v2 − v1`, or from `v2` along `v0 − v2`; `w` its start), signed by the triangle's
  side `σ` (+1 when the triangle lies on the positive side of the centre along `L`, else −1). The box edge
  parallel to `a_k` nearest the triangle is the one through `B = centre + σ_i h_i a_i + σ_j h_j a_j` (`i`, `j` the
  other two axes; `σ_i = +1` when `(a_i·L)·σ ≥ 0`, else −1). With `g = w − B`, `ae = a_k·e`, `ee = e·e`,
  `den = ee − ae²`: when `den ≠ 0`, `τ = ((a_k·g)·ae − e·g) × (1 / den)` and `u = ((e·g)·ae − (a_k·g)·ee) × (1 / den)`;
  the contact point is `w + τ·e`, the point of the triangle's edge closest to the box edge's line, and it exists
  only when `0 ≤ τ ≤ 1` and `−h_k ≤ u ≤ h_k` (both ends included). One contact there, normal `L·σ`, depth `D`;
- all contacts are dropped when the chosen normal points along the front normal (dot product above 0).

**Cylinder**: the same frame (query, front side, records); its ordinary per-triangle contacts are made by a
test of the game's own whose rules are **unestablished** (up to 3 contacts, with rim points 120° apart as in
4.3, **believed**).

A geometry may carry a **triangle callback**, called for every triangle that gave contacts (which geometries
carry one: **unestablished**) [L5].

### 3.5 Support along a normal

`s(n)` for a sphere `r`; for a box `Σ_k h_k·|a_k·n|`; for a cylinder `(l/2)·|c| + r·√(1 − c²)`, `c = axis · n`
limited to at most 1 [L7].

## 4. Contacts between objects

### 4.1 The shapes

Boxes and spheres are the library's (a box made with sides twice its half sizes). Cylinders are a game-defined
kind: radius and length, the axis along the geometry's y axis; bounds per axis `r·√(R_i0² + R_i2²) +
0.5·|R_i1·l|`; it has colliders for boxes, spheres, cylinders and planes [O1]. Geometries offset from their body
sit in the library's geometry transforms (public 0.5.0) (believed for shells; `shells` 2.2).

### 4.2 Box and sphere pairs

Sphere–sphere, sphere–box and box–box are the library's: public 0.5.0 with the changes of `library` 6.2 (normal
normalisation; box–box edge–edge contacts, 1 to 7) (`library` 6.1, 6.2) [O1]. Their counts, points and depths are
public 0.5.0's.

### 4.3 Cylinder pairs

**Where they live.** The shipped library has no flat-ended cylinder geometry (its only cylinder geometry is the
capped cylinder; it has no colliders for class 3, `library` 6.1) [CL1]. The game library registers the cylinder
as a **user geometry class** through the library's `dCreateGeomClass` (class data 8 bytes: radius, then length;
its own collider selector and bounds routine, 4.1), and every cylinder collider is code of `bin\xrGame.dll`: the
selector returns the cylinder–box collider for the box class (1), the cylinder–sphere collider for the sphere class
(0), the cylinder–cylinder collider for its own class, the cylinder–plane collider for the plane class (4) and no
collider for any other class [CL1, O1]. The library only stores the class record and calls the colliders through
`dCollide` (reversed pairs swapped and their normals negated, `library` 6.1). So the black-box harness, which
loads only `bin\ode.dll` and drives it through its API, cannot test these colliders; only static analysis
establishes them, and our implementation is checked against this section.

**Arithmetic conventions** (those of `docs/behavior/physics-harness-3.md`): single precision; every operation is
rounded and flushed (the game's SSE, `library` 7.2) unless marked **x87** (that specification's definition); a
sum of three terms is written by its grouping, `(x + y) + z` "source order", `(y + z) + x` the last two first.
A product of two factors and a sum of two terms are commutative, so only groupings and the factors of products of
three are stated. `u·v` is `u_x v_x + u_y v_y + u_z v_z` summed as stated. A product by +1 or −1 (the signs σ
below) is exact, so its place among the factors does not matter. Every value passed to an absolute value or a
square root is first rounded to single precision; square roots are x87; "−x" is computed as −0 − x (the exact
negation). **normalise(v)** is `library` 3.5's rule: `L = (v_y² + v_z²) + v_x²`; when `L ≥ 1.1920929 × 10⁻⁵`
(not below it; a NaN takes this branch) each component is `v_i ×` (1 / √L), the reciprocal and the products x87;
else `dNormalize3_slow` (`library` 3.5) [CS3, CB7].

**Notation.** The cylinder: centre `p`, rotation `C` with columns `c0`, `a` (the axis, column 1) and `c2`, radius
`r`, length `l`. `C_ij` is row i, column j. The other geometry's centre `q`; the sphere's radius `ρs`; the box's
rotation `B` with columns `b0`, `b1`, `b2`, sides `S_k`, half sides `e_k = S_k × 0.5`. `d = q − p`
componentwise. "Best" is the largest separation met so far, starting at −∞; an axis replaces it only when its
separation is strictly greater (a NaN never does), and an axis whose separation is above 0 ends the collider with
no contacts (a NaN does not) [CS2, CB6]. Each axis carries a **flip**: set when its stated test value is below 0.
Neither collider reads the maximum contact count the caller asks for (`dCollide`'s flags) [CB6]. Every value either
collider reads is computed in that call [CB7].

#### Cylinder–sphere

The half length `hl = l × 0.5` (x87). Three axes, in this order [CS1]:

1. **The axis** `a`. `s1 = a·d` `(y + z) + x`; separation `|s1| − (ρs + hl)` (x87); flip test `s1`.
2. **From the axis to the centre.** `t = a·q − a·p`, both sums `(y + z) + x`; `w_i = d_i − a_i t`;
   `n2 = normalise(w)`; `s2 = n2·d` `(y + z) + x`, x87; separation `|s2| − (ρs + r)` (x87); flip test `s2`.
3. **From the rim point to the centre.** `u = normalise(d)`. `g0 = c0·u` source order, `g2 = c2·u` `(y + z) + x`;
   `k = 1 / √(g2² + g0²)` (√ of the rounded sum, stored, then the quotient); `ĝ0 = g0 × k`, `ĝ2 = g2 × k`. The rim
   point's side: `σ = +1` when `a·u > 0` (`(y + z) + x`), else −1 (a NaN gives −1): the side of the centre of the
   sphere as seen along the axis, from the normalised direction between the two centres. The rim point
   - `K_x = ((ĝ2 r) C_02) + ((σ C_01) hl + ((ĝ0 C_00) r + p_x))`,
   - `K_y = ((C_12 ĝ2) r) + ((σ C_11) hl + ((ĝ0 C_10) r + p_y))`,
   - `K_z = ((C_22 ĝ2) r) + ((σ C_21) hl + ((ĝ0 C_20) r + p_z))`.

   `n3 = normalise(q − K)`; `s3 = n3·d` `(y + z) + x`, x87; `f0 = c0·n3`, `f2 = c2·n3`, `f = a·n3`, all
   `(y + z) + x`; separation `|s3| − (((√(f2² + f0²) × r) + (|f| × hl)) + ρs)`, the products, sums and difference
   x87; flip test `s3`.

**The contact** (always exactly one when no axis separates) [CS2]: with `m` the chosen axis's vector (`a`, `n2` or
`n3`), negated when its flip is set: normal `−m`, depth `−best`, point `q_i − m_i ρs` (on the sphere's surface),
first geometry the cylinder, second the sphere.

#### Cylinder–box

Up to 3 contacts, all with one normal and one depth; a wrapper takes the collider's normal `n` (pointing from the
cylinder towards the box) and writes `−n`, the cylinder as first geometry and the box as second into each of the
contacts counted [CB6]. `h = l × 0.5`.

**Shared values.** `D0 = c0·d` source order, `Da = a·d` and `D2 = c2·d` `(y + z) + x`. `X0k = c0·b_k`: source order for
k = 0, x87 `(y + z) + x` for k = 1, 2. `X2k = c2·b_k` and `Xak = a·b_k`, `(y + z) + x`. `Ak = |Xak|`. `ρ0 = √(A1² + A2²)`,
`ρ1 = √(A0² + A2²)`, `ρ2 = √(A0² + A1²)`. For a unit vector `u`: `βk(u) = (b_k·u) × e_k`, the dot `(y + z) + x`;
`βsum(u) = |β0| + (|β1| + |β2|)` (x87) [CB1].

**The eleven axes**, tested in code order 0 – 10; for each: its vector, its separation and its flip test [CB1, CB2]
(x87 for every separation's sums, its products with `h`, `r` and `e_k`, and its difference):

- **0, the axis** `a`: `|Da| − ((((A2 e2) + (A1 e1)) + (A0 e0)) + h)`; flip `Da`.
- **1 – 3, a box face** (code `k + 1`, box axis `b_k`): `sk = b_k·d` `(y + z) + x` (x87 for code 1); separation
  `|sk| − (((Ak h) + (ρk r)) + e_k)`; flip `sk`.
- **4, a box vertex against the side.** `t = a·q − a·p` (both `(y + z) + x`), `w_i = d_i − a_i t`, `u4 = normalise(w)`.
  The vertex `V = ((q + σ0 e0 b0) + σ1 e1 b1) + σ2 e2 b2` per component, `σk = +1` when `b_k·u4 ≤ 0` (`(y + z) + x`; a
  NaN gives +1), else −1: the box's vertex nearest the cylinder across the axis. `t' = a·V − a·p`, `w'_i = (V_i − p_i)
  − a_i t'`, `u = normalise(w')`. `s = u·d` `(y + z) + x`, x87; separation `|s| − (βsum(u) + r)`; flip `s`.
- **5 – 7, a box edge against the rim** (code 5 with `b0`, 6 with `b1`, 7 with `b2`). For a unit vector `n` define the
  rim tangent `T(n)_i = α C_i2 − β C_i0` with `α = c0·n`, `β = c2·n`, both `(y + z) + x`. Code 5: `t = b0·p − b0·q`,
  both source order; `w_i = (b0_i t − p_i) + q_i`; `n5 = normalise(w)`; `u = normalise(T(n5) × b0)`. Code 6: the same
  with `b1`, both dots `(y + z) + x`, giving `n6` and `u = normalise(T(n6) × b1)`. Code 7: `n7 = normalise(T(n6))`
  (code 6's tangent, not a vector from `b2`), `u = normalise(T(n7) × b2)`. Cross products `(k × b)_x = k_y b_z − k_z b_y`,
  `_y = k_z b_x − k_x b_z`, `_z = k_x b_y − k_y b_x`. Then `s = u·d` `(y + z) + x`, x87; `γ0 = c0·u` (source order for
  code 7, `(y + z) + x` for 5 and 6), `γ2 = c2·u`, `γa = a·u` `(y + z) + x`; separation
  `|s| − ((√(γ2² + γ0²) × r) + ((|γa| × h) + βsum(u)))`; flip `s`.
- **8 – 10, a box edge against the side** (code 8 with `b0`, `(i, j) = (1, 2)`; 9 with `b1`, `(0, 2)`; 10 with `b2`,
  `(0, 1)`; k = code − 8). `E = (D0 × X2k) − (D2 × X0k)` (x87); the test value `|E| − (((Ai e_j) + (Aj e_i)) + r)` ends
  the collider when above 0 (the cylinder's term `r` is not scaled); `λ = √((−X0k)² + X2k²)`. Only when `λ > 0` (a NaN
  is not) the axis is a candidate, with separation `(1 / λ) × ` the test value and vector, in the cylinder's frame,
  `v = ((1 / λ) X2k, (1 / λ) × 0, (1 / λ)(−X0k))`, turned to world axes as `n_x = C_00 v_0 + C_01 v_1 + C_02 v_2` in
  source order and `n_y`, `n_z` (rows 1 and 2 of `C`) `(y + z) + x`; flip `E`.

**The normal and depth** [CB2]: `n` is the chosen axis's vector (for codes 0 – 3 the column itself), negated when
its flip is set; depth `−best`.

**The contacts** by the chosen code [CB3, CB4, CB5], each at depth `−best` unless stated:

- **Code 0**: one, at the box vertex `W = ((q + σ0 e0 b0) + σ1 e1 b1) + σ2 e2 b2`, `σk = +1` when `b_k·n ≤ 0` (`(y + z)
  + x`; a NaN gives +1), else −1.
- **Code 4**: one, at code 4's vertex `V`.
- **Codes 1 – 3 and 5 – 7**: the rim point. `g0 = c0·n` source order, `g2 = c2·n` `(y + z) + x`, `s = √(g2² + g0²)`
  (stored); `s` exactly 0 is taken as 1 (a NaN is kept); `ĝ0 = (1 / s) g0`, `ĝ2 = (1 / s) g2`. `σ = +1` when `a·n > 0`
  (`(y + z) + x`; a NaN gives −1), else −1. The cap centre `E_i = σ a_i h + p_i`. The point
  - `K_x = ((ĝ2 C_02) r) + ((C_00 ĝ0) r + E_x)`,
  - `K_y = ((C_12 ĝ2) r) + ((C_10 ĝ0) r + E_y)`,
  - `K_z = ((ĝ2 r) C_22) + ((C_20 ĝ0) r + E_z)`.

  For codes 5 – 7 that is the only contact. For codes 1 – 3 (box axis `b_k`, `k` = code − 1), when `ρk < 0.70710677`
  (not when it is greater, equal or a NaN), two more rim points follow, turned by +120° and −120° in the cap's plane
  (constants −0.5, 0.5 and 0.8660254, bit pattern 0x3f5db3d7) <!-- spec-lint: constant -->. With
  `δ = −best − (ρk r)`, `W0 = |X0k|`, `W2 = |X2k|`:
  - the first: `X = ((ĝ0 × −0.5) − (ĝ2 × 0.8660254)) r`, `Z = ((ĝ0 × 0.8660254) − (ĝ2 × 0.5)) r`;
  - the second: `X = ((ĝ2 × 0.8660254) − (ĝ0 × 0.5)) r`, `Z = ((ĝ2 × −0.5) − (ĝ0 × 0.8660254)) r`;
  - each at `((X C_00) + (Z C_02)) + E_x`, `((Z C_12) + (C_10 X)) + E_y`, `((Z C_22) + (C_20 X)) + E_z`, depth
    `((Z W2) + (X W0)) + δ`, counted only when that depth is above 0 (not when equal or a NaN).

  The first extra point is written to the second contact slot; the second extra point to the slot after the
  contacts counted so far (so it overwrites the first when that was not counted); the rim point `K` is the first
  contact. The slots are written whatever maximum count the caller asked for, so the caller's array must hold 3;
  only the counted contacts get the wrapper's normal and geometries (1 to 3 in all) [CB5, CB6].
- **Codes 8 – 10**: one, the midpoint of the closest points of two lines. The cylinder's line: through the rim
  point `K'`, computed as `K` but without the zero test of `s` and with the sums ordered
  `K'_x = ((ĝ2 r) C_02) + (σ C_01 h + ((C_00 ĝ0) r + p_x))`, `K'_y = ((C_12 ĝ2) r) + (σ C_11 h + ((C_10 ĝ0) r + p_y))`,
  `K'_z = ((ĝ2 r) C_22) + (σ C_21 h + ((C_20 ĝ0) r + p_z))`, along `a`. The box's line: through code 0's vertex `W`
  (signs from `b_k·n` as there), along `b = b_k`. With `D = W − K'`, `c = a·b`, `q1 = a·D`, `q2 = −(b·D)` (all
  `(y + z) + x`) and `den = 1 − c²`: when `den > 0` (or a NaN), `t1 = ((q2 c) + q1) × (1 / den)` and
  `t2 = ((q1 c) + q2) × (1 / den)`, else both +0. The point `(((t1 a_i) + K'_i) + ((t2 b_i) + W_i)) × 0.5`.

**Count**: 1 for codes 0 and 4 – 10; 1 to 3 for codes 1 – 3 [CB3, CB5].

**Cylinder–cylinder** and **cylinder–plane** are the game's own routines too; their axes and contacts are
**unestablished**.

## 5. The player's body

The player's body is an object of 1.1 like the others: class bits 0x4 and 0x10, group number 0 [P4, P10]. Its box
is that of its collision space: its four shapes, the outer sphere included, and, in single play, the three
cylinders that the player's body adds to the same space (`pbc` 1.1, 1.2), which reach 2.15 m above the feet
(**believed**, as in `pbc` 1.2: that the space's box is the union of its shapes' boxes, as in public 0.5.0)
[CF-6]. In a pair met in its own pass its shapes are the first geometries, so contact normals point from the
movable body towards the player's shape; in a pair met in the other object's pass (that object active and earlier
in the active objects) the order and the normal's sign are reversed. Its contact rules for movable bodies (the
touch flag, traction 1, the normal softening) are PH-8's (`pbc` 2, `step`). It has no motion rays [P9]. The liquid
damping reaches it (2.4: through its pre-step) [C5]. Its class word never gets 0x8, 0x20 or 0x200 (only shells'
setters write them) [R3, R6].

**Material.** Its four shapes get material index 0 (`default`) when the body is made (`cform` 5.1) [M1]. The
actor's spawn then, in one routine, (re)builds the body and gives its four shapes the material named by the
`material` key of the actor's section, looked up by name without regard to case (a section without the key is a
fatal error) [M1 – M3]: `config\creatures\actor.ltx`, section `actor`, `material = creatures\actor` (index 53)
[M5]. The material is kept with the body's settings, and a later rebuild of the body through those settings
gives it again [M1, M2]; nothing else sets the shapes' material [M4]. So the body carries `creatures\actor` from
the spawn on (**believed**: no step runs between the two parts of that routine). `creatures\actor`: friction 0.8,
damping 1, spring 0.8; not bouncy, not pass-through, not liquid [M5]. This settles `cform` 5.1's open point.

## 6. Which bodies a contact joins (summary)

- level contacts: the shape's body alone, against the fixed world (2.3, item 7); the joint goes into the
  shape's object's group;
- pair contacts: both bodies; the pair's groups merge for the step and a resting object is woken (1.2);
- ray contacts: the moving geometry's body and the other's (1.4);
- contacts with static-geometry objects (no body): the moving body alone.

## 7. The trader's door against the player's body

What the game does, from the data and sections 1 – 6:

1. **Classes.** The door object's shell: 0x4 (made), 0x2 (`ignore_static`, with its fixed bone `link`), no group
   number (its model has no user data, `shells` 10); the player's body: 0x4 | 0x10. The filter passes [P3, T1].
   Neither word changes later: the door's shell (of the ordinary shell kind [R5]) never gets the "ignore
   characters once at rest" mark, which only death shells get (1.3), so it never gets bit 0x20, whether it rests
   from the start (`resting` 4), has been woken or has come to rest again; 0x8 is not set in single play; the
   player's body never gets 0x8, 0x20 or 0x200 (section 5) [R1 – R6]. So the filter passes at every step, and the
   closed door at rest blocks the player's body from the moment its shell is entered in the index, as an active
   door does (2. below). The door's shell never meets the level; its frame element has no geometry (`shells` 3.5), so the leaf's box is
   its only geometry.
2. **When.** The door's shell starts at rest (`resting` 4) with its "to be collided" mark set (1.5); every step in
   which the player's box overlaps the door's (the outer sphere's reach included), the player's pass collides
   the pair. After the door wakes it is appended after the player's body among the active objects, so the pair
   stays in the player's pass as long as the player's body is earlier in the list (it is, unless it was itself
   re-activated later).
3. **Geometry.** Bottom, head and outer spheres against the leaf's box: library sphere–box, at most 1 contact each;
   torso cylinder against the box: the game's cylinder–box, up to 3 contacts (4.3). Normals from the leaf
   towards the player's shape.
4. **Properties.** Materials `creatures\actor` (the player's, section 5) and `objects\large_metal_trash`:
   μ = 0.8; `k = h × 0.8 × 1 × S`, `d = 1 × 1 × D`, so ERP 0.3243 and CFM 1.689 × 10⁻⁶ at `h` = 0.01 (before the
   player's rules); no bounce (`creatures\actor` is not bouncy), not pass-through, not liquid [T1, M5].
   Friction becomes infinite only if one of the
   player's shapes holds a crossed-triangle record from the floor (3.3).
5. **Handling.** The player's shapes' callbacks (the outer sphere's), then the player's body rules (PH-8);
   kept contacts join the player's body and the leaf's body, in the player's group; the door's group merges in
   (carrying its exact-solver request, 1.6) and the door is woken by the first kept contact [C3, T2] (1.5): the
   player's bottom sphere, torso cylinder or head sphere touching the resting door wakes it in that step (their
   contacts are kept, `pbc` 9); the outer sphere's overlap alone does not (its contacts only set the "blocked"
   flag, `pbc` 6) [SR-B12b]. From the merge on, the player's body itself requests the exact solver
   (**believed**, 1.6).
6. **Not involved.** Motion rays (neither object has the ray mark), liquid damping, the level collision of the
   leaf, the group limits (two small groups).

So an implementation needs: the pass and filter of section 1 (the player's pass at least), sphere–box (library)
and cylinder–box (4.3) contacts, the properties of 2.2, the joint attachment and wake of 1.2 and 2.3, and the
player's rules of PH-8.

## 8. Corrections to approved specifications

- `world` 4.2 ("no code sets the exact-solver mark"): a merge carries a group's exact-solver request into the
  colliding object's requests (1.6); fixed bones set it (`shells` 3.5).

## 9. Unestablished and believed

- The spatial index's ray query test (1.4); the order of a box query's results (1.1).
- Which objects set class bit 0x100, the character state that sets 0x20 at once, whether code outside the
  physics part of the game library runs the routine giving a marked shell bit 0x20 (1.3); which other objects get
  the ray mark (1.4).
- The ray–cylinder test (1.4).
- The level: the cylinder's ordinary contacts (3.4); which geometries carry triangle callbacks.
- Cylinder–cylinder and cylinder–plane (4.3); the cylinder colliders' results when a separation or a
  normalised vector is not a number beyond what 4.3 states.
- Which solver solves a merged group, by which object heads it (1.6); believed: an object that merged a group
  requesting the exact solver requests it from then on (the player's body after merging with the trader's door,
  section 7).
- **Believed**: geometries offset from their body sit in geometry transforms (4.1); the liquid rule's 10⁻⁷ test
  is on `k` (2.4); the spatial index's tree leaves out no object meeting the box query's test (1.1); no step
  runs inside the actor's spawn routine that sets the player's material (5).

## 10. Provenance

- Date: 2026-11-27; section 4.3 revised 2026-11-28; section 2.3, item 6, revised 2026-12-02; sections 1.1, 3.2,
  3.3 and 3.4 (the box) revised 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll` and (the spatial index, 1.1) `bin\XR_3DA.exe`.
- Data examined: `gamemtl.xr` (materials `default`, `objects\large_metal_trash`, `creatures\actor`),
  `config\creatures\actor.ltx` (section `actor`), the trader's door record and model (read with the record layouts of
  `sav.md` 7.4 and the bone data of `bone-physics.md`).
- Public material: ODE 0.5.0 as released (its source, `include/ode/contact.h` and the collision utilities).
- `bin\ode.dll`'s export table (its cylinder geometries).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of
  the objects' collision pass, the spatial queries, the class word and its setters, the filter and its masks,
  the pair and level collisions, the contact handling, its properties, callbacks and joint creation, the liquid
  record and force, the motion rays and the ray geometry, the level geometry kind and its colliders for spheres,
  boxes and cylinders (query, triangle cache, front side, crossed-triangle records, per-triangle contacts,
  push-out contacts), the cylinder kind and its colliders (cylinder–sphere and cylinder–box: the dataflow of every
  value from the instructions, the x87 register forms decoded from the bytes, every path followed with its branch
  outcomes), the death shell's and missiles' class settings;
  the "ignore characters once at rest" mark (its one setter and every call through its slot), the routine giving
  bit 0x20 and its callers, every write of the class word, the shell kind of a type-3 physics object; the
  player's body's material (its setter and every call through its slot, the section's material key, the actor's
  spawn); the "to be collided" mark's setting and clearing, the box update after a step, the entry of a shell in
  the spatial index, waking by a contact and the merge of the groups' requests; constants read from the binary;
  the level colliders' per-collision rules for all three shapes (the record drops, both query-box tests, the
  within-triangle test and its call arguments, the crossing mark, the slots' choice, the list of triangles in
  front, the push-out placement and count; stack offsets of the instruction listings followed by hand), the box's
  code-0 contact points and the cross-axis contact point; in `bin\XR_3DA.exe` (objdump instruction listing) the
  spatial index's box query and its tree walk, with the constants it reads.
  No execution or debugging; the game was not run. The checks in `checks/physics-contacts/` reproduce every fact
  (the `SR-…` checks, moved here with sections 1.1, 1.2, 1.5, 1.6 and 7's facts from an earlier specification of
  the trader's door's shell, through `shapeless_root.py`).
- Revision 2026-12-02 (section 5): static analysis of `bin\xrGame.dll` (the same decompilation and listing) of the
  character body's box update, its collision space and the adding of the player's cylinders to it; public ODE
  0.5.0's space box.
- No leaked source code, derived projects or third-party documentation of the engine were used.


## Gaps found in review

- Cylinder–cylinder contacts (4.3): their axes and contacts remain unestablished.
- The cylinder's ordinary contacts with the level's triangles (3.4): their rules remain unestablished.
- Section 7 (the trader's door) leaves out the player's three single-play cylinders that section 5 now adds to the player's box: their reach in item 2, their tests against the leaf's box in item 3, and their contacts, which only set the "blocked" flag (`pbc` 3.5), in item 5.
