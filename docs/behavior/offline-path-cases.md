# Offline location and path search: open cases

Functional specification OS-2 of `docs/behavior/narrowed-specs-scope.md` (section 3.3) for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): the cases that `docs/behavior/offline-simulation.md` leaves open in locating an offline
object on the level graph and in its path search over the game graph. It settles offline-simulation 3 (which of the
16 non-position bytes of a level vertex these use), 5.2 (the level vertex taken among stacked vertices, and the
fallback when none lies at the position), 7.3 (tasks naming a missing path, a missing point, a point with an invalid
game vertex, or a point without a level vertex) and 7.4 (terrain masks when the start vertex matches none of them,
accessibility from one game to the next, and the order of equal and nearly equal priorities). What could not be
established is marked **unestablished**; what is inferred rather than read from the program or the data is marked
**believed**. Program behaviour was read from the shipped `bin\xrGame.dll` without running it (**static**); data facts
were computed from the game files (**measured**). Nothing here was observed in the running game.

Builds on (not repeated; cited by name and section):

- `docs/behavior/offline-simulation.md` (**OS**): 1 (`game.graph`: vertex records, global points, edges, vertex
  types, terrain masks, *V*), 2 (cross table), 3 (`level.ai` header, the vertex position formula, *N*, *c*, *r*, *s*,
  a vertex's **cell**), 4 (patrol paths, point *j*), 5 (where an object is; 5.2 the location update, **off the
  level's grid**; 5.3 arrival), 7.3 – 7.5 (target, path search, movement).
- `docs/behavior/level-graph.md` (**LG**) 1.2: every byte of the 21-byte vertex record (links, light, cover, plane,
  packed column and row, height) and 2.1 (a vertex's **neighbours**, link order 0 … 3).
- `docs/behavior/object-visual-and-transform.md` (**OV**) 4.2 (the **plane height** of a vertex at a point, and
  the unpacking of the plane bytes) and 4.4 (**the vertex search** for a point from a start vertex: steps 1 – 4,
  the **cell vertex** of step 3).
- `docs/behavior/physics-library.md` (**PL**) 7.2: the x87 control word the engine holds (24-bit precision, round to
  nearest) on its threads.
- `docs/behavior/script-api-simulation-registry-and-game-graph.md` (**K**) 10, 11: `game_graph():accessible`, the
  smart-terrain task `CALifeSmartTerrainTask`.

Conventions as OS. "Single precision" means IEEE 754 binary32 with each operation rounded to nearest, in the order
written; "x87" marks a step done on the x87 unit, which under PL 7.2's control word rounds each result to a 24-bit
significand, the same as single precision for the values met here (normal range) [PC-13].

**Checks.** Bracketed ids name the checks of the dirty workspace's `checks/offline-path-cases/` (`python3 -I
run_all.py` runs them all): [PC-*n*] in `bin.py` (the binary), [PD-*n*] in `data.py` (the data, with a single-precision
replica of section 2's search written from this text) and `astar.py` (section 4.3's comparison).

## 1. The level vertex bytes used (OS 3)

- **Locating** (section 2) reads, of each 21-byte vertex record (LG 1.2): the four links (bits 0 – 91 of bytes 0 – 11,
  23 bits each, a link used only when below *N*), the plane (bytes 14 – 15), the packed column and row (bytes 16 –
  18) and the height (bytes 19 – 20). It does not read the light value (bits 92 – 95) or the cover values (bytes
  12 – 13) [PC-4].
- **The path search** (section 4) reads no level vertex record at all: it works on `game.graph` vertices, edges and
  global points only [PC-5].

So of the 16 non-position bytes, only the links and the plane matter here; their meaning is LG 1.2's and OV 4.2's.

## 2. Locating an object (OS 5.2)

### 2.1 When the search is made

OS 5.2's rule, completed [PC-2, PC-3]:

1. An object with a parent, or an offline object whose level vertex is not below *N*, is left unchanged.
2. If the position is off the level's grid (OS 5.2), the object is left unchanged.
3. If the stored level vertex's cell contains the position, the object is left unchanged. This test compares bytes
   16 – 18 of the record numbered by the stored level vertex with the position's packed column and row, **without**
   first testing the level vertex against *N* (only an online object reaches it with an invalid one, step 1). For
   the value 0xFFFFFFFF the record read is the 21 bytes before vertex 0, so the packed value compared is header bytes
   51 – 53 of `level.ai` (bytes 11 – 13 of the level identifier) <!-- spec-lint: data position -->. In 17 of the
   18 levels that value is not below *s* · *r*, so it is never the packed cell of a position on the grid; in
   `l08_yantar` it is 62,019 (column 96, row 291), a cell on the grid that holds no vertex [PD-3], so an online
   object there with level vertex 0xFFFFFFFF is left unchanged. Other invalid values read outside the vertex table
   (**unestablished** what then; none occurs in the data).
4. Otherwise the vertex search of OV 4.4 is made, with the stored level vertex as the start vertex *k*0 and the
   object's **position** (x, y, z) as the query point — not a model centre as when coming online (OV 4.1) — and its
   result is the *k* of OS 5.2 [PC-2].

The grid tests of steps 2 and 3 are computed in single precision: the box test compares x with *x0* − *c* · 0.5 and
*x1* + *c* · 0.5 (likewise z), the column is floor(((x − *x0*) / *c*) + 0.5) and the row floor(((z − *z0*) / *c*) +
0.5) with each operation rounded [PC-21, PD-2b]. Example: point 5 of `mil_ara_walk1` (`l07_military`), position
(−318.65549, −13.62161, 381.15000), has row 646 in single precision, the row of its level vertex 27,999, but row
645 in exact arithmetic [PD-2b].

Since step 2 already leaves off-grid positions alone, OV 4.4 step 1 never applies to this search.

### 2.2 Stacked vertices

Which of several vertices sharing the position's cell is taken is OV 4.4 step 3 (the cell vertex: the highest whose
plane height at (x, z) is at or below y, else the lowest above; the earlier in file order on equal heights; then the
height comparison with the start vertex's plane) [PC-6]. The same search, with the same rules, serves OS 5.2 and
OV 4.1.

### 2.3 The fallback

When OV 4.4 step 3 gives no result (no vertex in the cell, or its height test fails), step 4 picks the vertex nearest
to the query point **q** = (x, y, z), measured to each candidate's **cell outline**. This section replaces the part of
OV 4.4 step 4 marked believed there.

**Cell outline** of a vertex *k* [PC-7, PC-7b]. With its centre *x*v = column · *c* + *x0*, *z*v = row · *c* + *z0*
(single precision; column and row from bytes 16 – 18 as OS 3), its height *y*v = ((*q* · *K*) · *h*) + *y0* (*K* the
single nearest 1/65535; OS 3), and its normal **n** = (*n*x, *n*y, *n*z) the unpacked plane bytes as OV 4.2 gives them,
**not** renormalised:

- *d* = −0 − (((*n*y · *y*v) + (*n*z · *z*v)) + (*n*x · *x*v));
- *e* = *c* · 0.5; the four corners, in this order: P0 = (*x*v − *e*, *z*v − *e*), P1 = (*x*v + *e*, *z*v − *e*),
  P2 = (*x*v + *e*, *z*v + *e*), P3 = (*x*v − *e*, *z*v + *e*), each first with height *y*v;
- each corner's height is then replaced by *y* − ((*s* + *d*) · (1 / *n*y)), where *y* is *y*v and *s* =
  ((*z* · *n*z) + (*y* · *n*y)) + (*x* · *n*x) for P0, P1 and P2, and *s* = ((*z* · *n*z) + (*x* · *n*x)) + (*y* ·
  *n*y) for P3 (*x*, *z* the corner's), all in single precision.

The outline is the four edges P0→P1, P1→P2, P2→P3, P3→P0.

**Nearest point of an edge** A→B to **q** [PC-8], single precision, the square root x87 and then stored single:

- **e** = B − A, **w** = **q** − A (componentwise); *L* = √(((*e*y · *e*y) + (*e*x · *e*x)) + (*e*z · *e*z));
  **u** = (1 / *L*) · **e** (each component); *t* = ((*u*x · *w*x) + (*u*y · *w*y)) + (*u*z · *w*z);
- if *t* ≤ 0 the nearest point is A; else if *t* ≥ *L* it is B; else it is (*u*x · *t* + *A*x, *u*y · *t* + *A*y,
  *u*z · *t* + *A*z);
- its squared distance is ((δz · δz) + (δx · δx)) + (δy · δy) with δ = **q** − the nearest point.

**Nearest point of the outline** [PC-9]: the four edges in the order above; a later edge replaces the best only when
its squared distance is strictly smaller. Its result is the nearest point **m** of the best edge.

**Fallback with a valid start vertex** (*k*0 < *N*) [PC-10]: the best is *k*0 with the squared distance ((δx · δx) +
(δy · δy)) + (δz · δz), δ = **q** − **m**(*k*0). Then the links of *k*0 in link order 0, 1, 2, 3, each one below *N*:
its squared distance is ((δy · δy) + (δz · δz)) + (δx · δx), δ = **q** − **m**(link); it replaces the best only when
strictly smaller. The result is the best. (Only *k*0 and its own neighbours are candidates; their links are not
followed.)

**Fallback without a valid start vertex** (*k*0 ≥ *N*; online objects only, 2.1 step 1) [PC-11]: every vertex in file
order; a vertex's distance is the least of its four edges' squared distances (edges in the order above, a later one
replacing only when strictly smaller), computed as for the nearest point of an edge but with the squared distance
((δx · δx) + (δy · δy)) + (δz · δz). A vertex replaces the best only when its distance is strictly smaller; the best
starts at the largest finite single (3.4028235 × 10³⁸) and the result at none (0xFFFFFFFF), which is the result if no
vertex is nearer than that (*N* = 0).

**Zero plane normal y.** Four vertices have *n*y = 0 [PD-5]: `l11_pripyat` 98,282 and 176,648, `l12_stancia_2` 57,230
and 235,916. Their outline divides by 0; the program does so in single precision without a test, so their corner
heights become infinite or NaN and their distances compare as IEEE comparisons give (a NaN distance never replaces a
best, and a NaN best is never replaced) (**believed** from the comparisons' form: every replacement above is "best >
candidate"). OV 4.2's plane height has its own test for this case and gives *y*v.

### 2.4 In the shipped data, and worked examples

- Every record of `spawns\all.spawn` that uses the level graph while offline (OS 5.1: 1,073 stalkers, 276 monsters, the
  actor, 376 smart zones, 61 items and 4 weapons with state flags bit 0x80; 1,791 records) has its position in the
  cell of its own level vertex, so at a New Game the location update makes no search for any of them [PD-1].
  Arrival in travel puts an object at a vertex's level point, inside its own level vertex's cell (OS 5.3), and every
  patrol point with a valid game and level vertex lies in its level vertex's cell [PD-2], so offline the search runs
  only for positions that came from elsewhere (an object that went offline where it stood online).
- **Example A** (`l01_escape`, neighbour fallback) [PD-7, PD-7c]: start vertex 44,010 (centre (−209.3, −99.4), height
  −15.390568; links: none, 44,011, 44,679, 44,009); query point (−210.0, −15.390568, −99.1), in the empty cell on its −x side. Squared distances to the outlines: 44,010 0.1257088, 44,011 0.1254718, 44,679 1.1199793, 44,009 0.5626255;
  the result is 44,011. Both 44,010 and 44,011 have cross-table cells naming game vertex 68 (distances 42.0 and 41.3),
  so an offline object there takes level vertex 44,011 and distance 41.3 and keeps game vertex and position (OS 5.2).
  From 44,011 with the point (−210.0, −15.205862, −99.000015) the result is 44,010 [PD-7b].
- **Example B** (`l12u_control_monolith`, fallback without a valid start vertex) [PD-8]: start 0xFFFFFFFF, query
  point (−43.4, −34.138840, −34.3), on the grid in the empty cell on the −z side of vertex 0: every vertex is measured and the
  result is vertex 0.

## 3. Unusable tasks (OS 7.3)

A task is made by the smart terrain's `task` script (K 11); the engine takes its point as the travel target (OS 7.3).

### 3.1 A path that does not exist

`CALifeSmartTerrainTask(path_name[, point])` looks the path up by name in the patrol paths of the spawn file. When no
path has that name, the lookup gives no path and the following point lookup reads through it: its first read is of 4
bytes 8 bytes past a null reference [PC-19]. This happens inside the script's call that makes the task, before the
engine sees a task.

### 3.2 A point the path lacks

When the path exists but has no point with that number, the task is made and refers to no point (the point reference
is the value 0x14 instead of a point) [PC-19]. The engine reads it when it takes the target (OS 7.3): first the point's
level vertex, 0x30 bytes past a null reference, then its position and game vertex [PC-19].

### 3.3 What a read through a null reference does

In both cases the read is below 64 KiB. **Believed** (Windows documentation, not examined here: the lowest 64 KiB of a
Win32 process's address space is never mapped): the read raises an access violation. Whether anything on the way
(the script binding library `bin\xrLUA.dll`, the engine's script call) handles it, and so whether the program ends or
the update is abandoned, is **unestablished**. Whether the shipped scripts ever name a missing path or point is
OS-5's (the job paths of smart terrains); the shipped `task` names only point 0 (K 11).

### 3.4 A point with an invalid game vertex

OS 7.3 gives the case of game vertex 51,048 (242 paths have such a point 0; it is the only invalid game vertex in the
spawn file's 10,367 points [PD-2]). In general, for any game vertex value from *V* (3,512) to 65,535 the estimate reads
three floats inside `game.graph` (the whole file is held in memory; the last such read ends at byte 2,753,980 of
8,128,486) [PD-4]. <!-- spec-lint: data position --> For 60,476 of the 62,024 values those floats are finite and OS
7.3's outcome holds (the search closes every admitted vertex reachable from the start and fails, since no edge leads to
an invalid vertex); for the other 1,548 values (the first 3,726, 3,912, 4,188) at least one is not finite, and what
the search does then is **unestablished**. None of those values occurs in the data.

### 3.5 A point without a level vertex

229 points have a valid game vertex and level vertex 0xFFFFFFFF; none of them is a point 0 [PD-2], so no task of the
shipped `task` script names one. A task naming one (`CALifeSmartTerrainTask(path, point)` with such a point) works as
OS 7.4 – 7.5 give it: the target test fails (no object has level vertex 0xFFFFFFFF), a path to the point's game vertex
is searched and travelled, and on arrival (OS 7.5 step 3) the object takes level vertex 0xFFFFFFFF and the point's
position, without a test [PC-20]. From then on, while it keeps that task, its movement updates do
nothing (game and level vertex equal the target's) [PC-20], and while it is offline the location update leaves it alone (2.1
step 1). If it comes online, its location update goes as 2.1 step 3 describes for 0xFFFFFFFF.

## 4. The path search (OS 7.4)

### 4.1 Terrain masks when the start vertex matches none

The record OS 7.4 describes ("whether masks apply") is one byte of the search's working state, which the search builds
afresh in the memory of its own call frame for every search [PC-16]. The byte is not given a value before the start
vertex's admission test reads it; the test's result is then stored in it. So for a start vertex that is accessible
and matches none of the masks, the outcome depends on what earlier calls left in that memory:

- byte 0: the start passes, the byte becomes 1, and the masks apply to the rest of the search;
- byte not 0: the start fails the masks, the byte becomes 0, and the masks do not apply (only accessibility counts).

The value is **unestablished**, and cannot be established statically: in a scheduled update the search follows the
smart terrain's script calls of the same update (OS 7.1), and the memory holds whatever the last call that used it
left. **Believed**: it is the same for the same sequence of calls, but not predictable from the data. A start vertex
that is not accessible, or that matches a mask, gives the outcome OS 7.4 states whatever the byte holds. 11 monster
records start on a vertex matching none of their masks (OS 9).

### 4.2 Accessibility from one game to the next

The accessibility bits live in the game graph, which the program builds once, the first time it needs it, with every
bit set, and keeps until the program ends [PC-17]:

- the game graph is built only when the object holding it is created, which happens on first use, only while none
  exists; that object is destroyed only when the application ends;
- the bits are set only when the graph is built, and changed afterwards only by `game_graph():accessible(vertex,
  flag)` (K 10) [PC-17, PC-17b];
- they are not saved (OS 7.4).

So nothing resets them when a New Game is started, a save is loaded or the level changes: a vertex made inaccessible
stays so, through any number of games, until a script makes it accessible again or the program ends.

The one shipped use (OS 7.4) [PC-18]: a physics object with `graph_point_marker` makes the game vertex of point 0 of
that path inaccessible at its first update once the actor exists (**believed**: again each time it comes online, as the
script's binder is made anew for each in-game object), and accessible again only in its death callback; going offline,
leaving the level, or loading another game does not restore it. The
one such object, `mil_zabor` (record 5,197, `l07_military`), marks vertex 1,625, which has edges to 1,613, 1,614,
1,627, 1,628 and 1,624; making it inaccessible leaves every other ordered pair of game vertices that was connected
still connected [PD-6]. Consequence within one run of the program: once `mil_zabor` has been online, vertex 1,625
stays inaccessible in every later game, New Games and loaded saves alike, until `mil_zabor` dies in one of them; in a
fresh run it is accessible until `mil_zabor` first comes online.

### 4.3 Equal and nearly equal priorities

The arithmetic is fixed, so every priority is a definite single-precision value [PC-12, PC-13]:

- the estimate *h* of a vertex: δ = target global point − vertex global point (single); *h* = √(((δz · δz) + (δy ·
  δy)) + (δx · δx)), the square root x87 and stored single;
- *g* of a vertex reached by an edge: edge distance + *g* of the vertex closed (single);
- *f* of a newly opened vertex: *h* + *g* (x87, stored single); of an improved vertex: its stored *h* + its new *g*
  (single); of the start: *f* = *h*, *g* = 0;
- an open vertex is improved only when its stored *g* is strictly greater than the new one.

The open list [PC-14] is kept exactly ordered by *f*: it is split into 8,192 buckets by trunc(*f* · 8,192 / 1,000)
(*f* ≥ 1,000 in the last, *f* ≤ 0 in the first), each bucket sorted ascending, a vertex inserted before the first one of
equal or greater *f*; the vertex taken is the first of the lowest non-empty bucket. So the vertex taken is always one
of least *f*, and among equal *f* the one most recently opened or improved (as OS 7.4). Values that differ in any bit
are ordered by value; there is no tolerance. The search has no limit on cost, steps or vertices visited [PC-15].

Over all ordered pairs of vertices within each of the 18 levels (570,076 searches), the paths found with the arithmetic
above equal those found with the same steps in double precision, and those found when equal *f* are taken oldest first
[PD-9b]; OS 9's example 225 → 36 is reproduced [PD-9a]. So in the shipped graph neither the rounding nor the tie order
changes a path within a level.

## 5. Unestablished

- What an invalid level vertex other than 0xFFFFFFFF reads in 2.1 step 3.
- Whether the access violation of a missing path or point (3.3) is handled anywhere, and what follows.
- What the path search does for an invalid game vertex whose bytes give a non-finite estimate (3.4).
- The value of the "masks apply" byte for a start vertex that is accessible and matches no mask (4.1).
- The last bit of the plane normal's scale factor (OV 4.2), which the outline uses unrenormalised (2.3).
- Everything here is static or measured from data; none of it was observed in the running game.

## 6. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`;
  binary `bin\xrGame.dll` (with the x87 environment of `bin\xrCore.dll` and `bin\XR_3DA.exe` as PL 7.2 establishes it).
- Data examined: `game.graph`, `spawns\all.spawn` (records and patrol paths), `levels\<level>\level.ai` and
  `levels\<level>\level.gct` of the 18 levels, `scripts\bind_physic_object.script` and the other shipped scripts
  (searched for `game_graph():accessible`).
- Analysis: static analysis of the binary (Ghidra, headless: whole-program disassembly and decompilation) of the
  simulation's location update, the level vertex search and its fallback geometry, the game-graph path search (its
  working state, admission, arithmetic and open list), the creation and destruction of the game graph and the writers
  of its accessibility bits, the making of smart-terrain tasks and the taking of their targets; constants read from the
  binary's data. Throwaway decoders and a single-precision replica written from this text in the dirty workspace
  decoded the data, ran the worked examples, and compared the path search in single and double precision and with both
  tie orders.
- No leaked source code, derived projects or third-party documentation of the engine were used.
