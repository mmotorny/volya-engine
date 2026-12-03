# Stalker movement

Behaviour specification CH-10 of `docs/behavior/characters-scope.md` (cited as `scope`; its sections 1.2, 2.2, 5 and
8, with its "Gaps found in review", neither of which concerns this part), for S.T.A.L.K.E.R.: Shadow of Chernobyl
(Russian edition): how the movement state a stalker is given (a destination level vertex, the path type, a desired
position and direction, the body state, mental state and movement type, and the sight setting) makes it walk and
turn. It covers the speeds of `[stalker_movement_speeds]` and the travel table built from them, the current states
the stalker reports, the **detail path** (the smooth trajectory laid over the level path), walking along it, turning
of the body and the head (the sight types, `max_left_torso_angle`, `max_right_torso_angle`) and the turning of the
head, shoulder and spine bones (`bone_head`, `bone_shoulder`, `bone_spin`), and the keys `bone_model` and
`bone_torso` that `scope` 8 gives this part.

Builds on (not repeated; cited by name and section):

- `docs/behavior/script-api-movement-sight-and-memory.md` (cited as **X**): what scripts set and read. Its 3: the
  **movement request** (target body state, movement type, mental state, path type, detail path type, desired position
  and direction with their "set" marks, destination vertex) and the **current** states the movement update moves
  toward it, with their numbers (`move.crouch` 0, `move.standing` 1; `move.walk` 0, `move.run` 1, `move.stand` 2;
  `anim.danger` 0, `anim.free` 1, `anim.panic` 2; `move.line` 0, `move.dodge` 1, `move.criteria` 2); its 4.2
  (`location_on_path`, `extrapolate_length`, `movement_enabled`); its 6 (the **sight request**: sight type, vector,
  object and the flags *A*, *B*, *C*; the sight types `eSightType…` 0 … 10 and the scripts' `look` constants).
- `docs/behavior/script-api-game-object-basics.md` (**M**): `is_body_turning()` (its 5.5).
- `docs/behavior/script-api-level.md` (**N**) 3.3: `level.vertex_in_direction`, used by the worked example.
- `docs/behavior/offline-simulation.md` (**OS**) 3: `level.ai`'s header and vertex positions, the cell of a level
  vertex (side *c* = 0.7, centred on the vertex's x and z).
- `docs/formats/ltx-config.md`: reading a missing key is fatal.
- `docs/behavior/stalker-planner.md` (CH-17) and `docs/behavior/smart-terrain-jobs.md` (CH-28): the planner and the
  campfire job of the worked example.
- Not approved, cited by name: the **level graph** CH-8 (the level vertices, their links, cells and planes) and
  **paths and restrictions** CH-9 (the level path search over level vertices, game and patrol paths, accessibility,
  arrival); the bodies of living creatures PH-22 (`physics-scope`); stalker motions CH-11; script control CH-24.
  Where this spec says "the level path" it means CH-9's sequence of level vertices from the stalker's vertex to the
  destination vertex; "walkable" and "the straight walk" mean CH-8's line tests over the level graph (a segment
  followed from cell to cell through linked level vertices, as N 3.3 describes for one such walk).

Conventions:

- **Stalker**: an object of the class id `AI_STL_S` (`scope` conventions). The scripts' names of states are used:
  body state standing / crouch, movement type walk / run / stand, mental state danger / free / panic.
- **Heading** (yaw) *h* of a horizontal direction (*dx*, *dz*) is the angle with (*dx*, *dz*) ∝ (sin *h*, cos *h*),
  that is atan2(*dx*, *dz*); the stalker's world rotation is the rotation by its body heading about the vertical axis,
  with the forward axis (sin *h*, 0, cos *h*) [SM-13e]. **Pitch** of a direction (*dx*, *dy*, *dz*) is
  −atan(*dy* / √(*dx*² + *dz*²)) (positive looks down) [SM-13c]. Angles are radians; "normalised" means brought into
  [−π, π].
- **Update** is the stalker's scheduled AI update (when it is alive, after its decision planner, CH-17); **frame** is
  the stalker's frame update (6.6; **believed** to run at each rendered frame of the online stalker), with *dt* the
  time since its previous frame update in seconds. Both are static except where marked.
- Each fact is **static** (from static analysis of the shipped `bin\xrGame.dll`, 6,246,400 bytes; nothing was run),
  **measured** (from game data or the shipped scripts' text), **believed** (with the reason) or **unestablished**.
  Every fact carries a check label [SM-*n*] of `checks/stalker-movement/checks.py` in the dirty workspace.

## 1. Keys

### 1.1 `[stalker]` and `[stalker_movement_speeds]` (measured)

`[stalker]` has `movement_speeds = stalker_movement_speeds`, `max_left_torso_angle = 45`,
`max_right_torso_angle = 30`, `bone_head = bip01_head`, `bone_shoulder = bip01_spine2`, `bone_spin = bip01_spine1`
and `bone_model = bip01` [SM-1, SM-1b]. `[stalker_movement_speeds]` (metres per second) [SM-1]:

| Key | Value | Key | Value | Key | Value |
|---|---|---|---|---|---|
| `danger_crouch_walk_forward` | 1.1 | `danger_crouch_run_forward` | 2.5 | `danger_stand_walk_forward` | 1.8 |
| `danger_crouch_walk_backward` | 1.05 | `danger_crouch_run_backward` | 2.5 | `danger_stand_walk_backward` | 1.8 |
| `danger_crouch_walk_left` | 1.05 | `danger_crouch_run_left` | 2.4 | `danger_stand_walk_left` | 2.0 |
| `danger_crouch_walk_right` | 1.05 | `danger_crouch_run_right` | 2.4 | `danger_stand_walk_right` | 2.0 |
| `danger_stand_run_forward` | 3.6 | `danger_stand_run_backward` | 3.0 | `danger_stand_run_left` | 2.0 |
| `danger_stand_run_right` | 2.0 | `free_stand_walk_forward` | 1.1 | `free_stand_run_forward` | 3.0 |
| `panic_stand_run_forward` | 7.0 | | | | |

### 1.2 How they are read (static)

- When a stalker's section is loaded, the section named by its `movement_speeds` is read: all 19 keys above, each
  without a presence test (so a missing one is fatal, `ltx-config`) [SM-3]. The 19 values are read once per section
  name and shared by every stalker naming it [SM-3]. `movement_speeds` itself is read without a presence test too: a
  stalker section without it is fatal (`ltx-config`) [SM-3b].
- `max_left_torso_angle` and `max_right_torso_angle` are read in degrees, each only when present, else 90 and 60
  [SM-13d].
- `bone_head`, `bone_shoulder` and `bone_spin` name the bones turned with the head (section 6) [SM-14].
- `bone_model` and `bone_torso` are not named in `xrGame.dll` [SM-2]; no reading of them by the stalker was found
  (**believed** not read; `bone_torso` occurs only in monster sections, CH-12's).

## 2. The travel table (static)

A stalker's movement is planned and followed with **travel entries**. Each has a **travel code** (bits below), a
**speed** (metres per second), a **path turn rate** *w* (radians per second; the trajectory's turning circles have
radius speed / *w*) and a **body turn rate** (how fast the body heading follows, section 6) [SM-4, SM-4b, SM-11b].

Code bits: 0x01 stand, 0x02 walk, 0x04 run; 0x08 standing, 0x10 crouch; 0x40 danger, 0x80 free, 0x100 panic;
0x80000000 forward, 0x40000000 a second direction (**believed** backward) [SM-4, SM-7]. The table has 17 entries
[SM-4, SM-4b]:

| Code | States | Speed | Path turn rate | Body turn rate |
|---|---|---|---|---|
| 0x89 | free, standing, stand | 0 | π/4 | 2π |
| 0x109 | panic, standing, stand | 0 | 2π | 2π |
| 0x49 | danger, standing, stand | 0 | 2π | 2π |
| 0x91 | free, crouch, stand | 0 | 2π | 2π |
| 0x111 | panic, crouch, stand | 0 | 2π | 2π |
| 0x51 | danger, crouch, stand | 0 | 2π | 2π |
| 0x8000008a | free, standing, walk | `free_stand_walk_forward` | π/8 | π/4 |
| 0x8000008c | free, standing, run | `free_stand_run_forward` | π/16 | π/8 |
| 0x8000004a | danger, standing, walk | `danger_stand_walk_forward` | 100π | 2π |
| 0x80000052 | danger, crouch, walk | `danger_crouch_walk_forward` | 100π | π |
| 0x8000004c | danger, standing, run | `danger_stand_run_forward` | 100π | 2π |
| 0x80000054 | danger, crouch, run | `danger_crouch_run_forward` | 100π | 2π |
| 0x8000010c | panic, standing, run | `panic_stand_run_forward` | π/16 | π/8 |
| 0x4000004a, 0x40000052, 0x4000004c, 0x40000054 | as the four danger entries | as those | 100π | as those |

So only 7 of the 19 speeds are used; the `backward`, `left` and `right` keys are read but enter no entry [SM-3,
SM-4]. The four 0x4000… entries are never selected: every mask of section 3.2 has the bit 0x80000000 or neither top
bit [SM-7]. There is no moving entry for free crouching, panic walking or panic crouching movement: such a stalker
has only stand entries as candidates (5.1) (**believed**: it cannot travel) [SM-4, SM-11].

## 3. The update (static)

### 3.1 Order

At each update of a stalker whose movement is enabled (X 4.2), in this order [SM-6]:

1. The movement request is copied into a **working state** (the target body state, movement type, mental state,
   path type, detail path type, desired position and direction with their marks) [SM-6].
2. When the working movement type is not stand, or the **stand-path flag** is on: the path settings (3.3) [SM-6,
   SM-6d].
3. If the stalker is under script control (CH-24) and its current scripted action has a speed of at least 10⁻⁷ in
   size, that speed becomes the stalker's speed and the update ends here [SM-6b].
4. Under the same condition: the travel masks (3.2), then the path pipeline (section 4) [SM-6, SM-6d].
5. The current states and speeds (3.4), then the run test (3.5) [SM-6].

With movement disabled none of these steps runs (6.6) [SM-6, SM-19].

The stand-path flag is off when the stalker's movement is created; its reinitialisation leaves the flag as it is
[SM-6h]. It is switched only by one action, the combat planner's
(CH-18) `stalker_ids.action_kill_if_player_on_the_path` (35): when it starts, it requests movement type stand and
mental state danger and switches the flag on; at each execution it sets the desired position and the destination
vertex to a point it chooses, when it finds one (CH-18's; which point is unestablished here); when it finishes, it
switches the flag off [SM-6e, SM-6f, SM-6g]; nothing else switches it off [SM-6e, SM-6h]. Meanwhile the path toward that position is built with the masks of a danger stand (3.2:
only the stand entry of the body state is a candidate), but the stalker does not walk it: with movement type stand
its speed is 0 (3.4) [SM-6d, SM-7, SM-8].

The request's defaults, before any script sets it: standing, stand, danger, path type 3 (no path), detail type line,
desired position and direction unset; body turn rate 2π, head turn rate 3π/2 [SM-5]. The path types are
`game_object.game_path` 0, `level_path` 1, `patrol_path` 2, `no_path` 3 (the listing, measured) [SM-16].

### 3.2 Travel masks

From the working states a **mask** is formed: 0x80000000, plus 0x08 standing or 0x10 crouch, plus 0x40 danger,
0x80 free or 0x100 panic, plus 0x02 walk or 0x04 run; for stand both top bits are cleared and 0x01 is set [SM-7].
Then [SM-7]:

- danger: **allowed** = mask, **wanted** = mask | 0x01;
- free or panic: allowed = mask | 0x01, wanted = mask | 0x03, and **shortest choice** is switched on (it stays on until
  the stalker's movement is reinitialised; danger does not switch it off).

A change of either mask marks the detail path to be rebuilt [SM-7].

### 3.3 Path settings

- With path type game (0) or patrol (2), the target's desired-position mark is cleared: a desired position is not
  used with those path types [SM-6c].
- The detail path type and whether the desired direction is set pass to the detail path (section 5) [SM-6c]; the
  detail path type changes nothing (5.1) [SM-11e].
- With the desired position set, the destination vertex becomes the level vertex of that position (CH-9 for
  accessibility), and the detail path ends at the position; otherwise (level path) it ends at the destination
  vertex's position, moved to an accessible one when the restrictions forbid it (CH-9) [SM-6c, SM-10b].

### 3.4 Current states and speeds

Each path point carries a travel code (5.4). With the working movement type not stand and an up-to-date, unfinished
detail path, let *e* be the entry of the stalker's current point [SM-8]:

- *e* has speed 0 (a stand point): in free, the body and head targets become the heading of the current segment
  and the head turn rate becomes the body turn rate in force; if the body heading is then not within 0.001 of the
  segment heading and the point is **new** (below), *e* is kept. Otherwise (and always in danger or panic) the entry
  of the next point is used [SM-8, SM-8b, SM-8d].
- *e* moves, in panic: if the body heading is more than π/16 from the segment heading, the danger entry with the same
  other bits is used instead [SM-8].
- *e* moves, in free: if the body heading is more than π/16 from the segment heading, the stalker stops to turn:
  speed 0 and body turn rate π, with body and head targets on the segment heading (as above) and the standing
  torso rule (6.3) off [SM-8, SM-8b].
- When a stand point's own entry would be replaced by the next point's but the point is the path's last, its own
  entry is kept, in every mental state [SM-8c].
- in danger, *e* is used as it is [SM-8].

The stalker remembers at most one point index; a stand point is new when its index is not the remembered one. The
memory is cleared when the stalker's movement is reinitialised, and each time this step runs, at its start (before
the movement type is tested), when the detail path has no points or the index of its current point is not the
remembered one. It is set to the current point's index whenever a stand point's own entry is not kept by the free
rule above: in danger and panic at once, in free once the body is aligned or the point is no longer new, whether or
not a next point exists [SM-8d, SM-8c]. So after the stalker has left a stand point, the next time this step runs
clears the memory. The memory holds an index, not a point: a newly built path (current from point 0, 5.4) whose
current point has the remembered index counts that point as not new [SM-8d, SM-11e].

The chosen entry gives the stalker's speed and body turn rate, and its code the **current** states: body standing if
the code has 0x08 (else crouch), mental danger / free / panic from 0x40 / 0x80 / else, movement stand if the code's
low bits are 0x01, walk if 0x02, else run [SM-8]. Head turn rate: in free, π/2 while the standing torso rule is on
(it is switched on at every update with movement enabled and off only by the cases above; 6.6); in danger or panic 3π/2 [SM-8b].

Without such a path, or with movement type stand: speed 0, body turn rate 2π in danger and π/2 otherwise, head turn
rate as above, current movement type stand; the current body and mental states are the working (target) ones
[SM-8]. So a stalker told to stand stops at once, wherever it is on its path [SM-6, SM-8].

### 3.5 The run test

A stalker whose current movement type is run in danger looks ahead along an unfinished path that has at least two
more points: with the current segment's direction as reference (point *i* to *i*+1; (0, 0, 1) when shorter than
0.001), it adds up the distance from the stalker to point *i*+1 and then the later segments one by one; if a segment
of length at least 0.001 turns by more than 3π/8 from the reference before the sum reaches 2 m, the current movement
type becomes walk [SM-9]. Only the reported state changes (the speed was set in 3.4) [SM-9].

## 4. The path pipeline (static)

By path type: none (3) builds nothing; game (0), level (1) and patrol (2) run CH-9's pipeline of the game path, level
path and patrol path, each ending in the building of the detail path (section 5) [SM-10]. For the level path
[SM-10b]:

1. The level path from the stalker's level vertex to the destination vertex is searched (CH-9), at once or later
   (**believed**: deferred when the update's time budget is spent).
2. The detail path is set up: its start is the stalker's position and the direction of its body heading; its
   extrapolation flag is off (for game paths it is on; for patrol paths CH-9's) [SM-10b].
3. The detail path is built (section 5); if the build fails, the pipeline starts again at step 1 [SM-10b, SM-11e].
4. While both paths are up to date it is followed; when the detail path is finished and the level path too, the
   path-building state becomes 8 (X 4.1's `path_completed`) [SM-10b].

A change of the destination vertex, the masks, the desired position or direction, the restrictions or the stalker
having been moved while disabled (X 4.2) marks a path to be rebuilt, which restarts the pipeline [SM-6c, SM-7,
SM-10].

## 5. The detail path (static)

### 5.1 Start, end and candidates

- **Start**: the stalker's position and the direction of its body heading; **end**: the destination position (3.3)
  and, with the desired direction set, its x–z direction, otherwise (0, 1); both directions are normalised, and one
  with squared length below 0.001 becomes (0, 1) [SM-11, SM-10b]. A start or end position that does not lie in its
  level vertex's cell is moved 0.001 m toward that cell's centre [SM-11f].
- **Candidates**: the travel entries whose code has no bit outside the wanted mask; of those whose code also has no
  bit outside the allowed mask, the fastest and the slowest are noted [SM-11]. For every departure, and for the arrival at each inner
  key point (5.2), every candidate is tried; for the arrival at the end, every candidate when the desired direction
  is set, otherwise a single entry of speed 0, turn rates 2π and code 0xffffffff, a code no travel entry has (the
  arrival direction then does not matter; **believed**: no point carries that code, 5.4) [SM-11, SM-11j, SM-11m].
  With no candidate the build fails [SM-11].
- The detail path type (X 3) is read but every value builds the same path [SM-11e].

### 5.2 Key points

The level path's vertices are reduced to **key points**: from the start, a binary search over the remaining
vertices finds the farthest one the straight walk from the current key point reaches; it becomes the next key
point, until the destination vertex (whose key point is the end position) [SM-11f]. Then each inner key point *B*
with neighbours *P* and *Q* is slid along *BQ* toward the point of that line equidistant from *P* and *Q* (the cosine
of the angle at *Q* clamped to ±0.99999), as far as a binary search (to 0.01 of the way) keeps the lines from *P* and
to *Q* walkable; this is done once toward the next and once toward the previous neighbour, and the one of the two
positions that makes the turn at *B* gentler is kept (**believed**: the comparison is of the cosines of the two turns)
[SM-11f].

### 5.3 Segments between key points

Each stretch from one key point to the next is a turn–straight–turn curve. Its departure state is the key point
with the direction of arrival there (at the start, the stalker's direction); its arrival state is the next key point
with the direction of the following stretch (at the end, the end direction) [SM-11, SM-11b]. For every pair of a
departure candidate and an arrival candidate [SM-11b, SM-11c]:

- each state gets two turning circles, left and right of its direction, of radius speed / path turn rate (a speed of 0
  gives radius 0: turning on the spot);
- for each of the four pairs of circles, the common tangent leaving the first circle and reaching the second in
  their turning senses is taken (when it exists), giving a first arc, a straight piece and a second arc; it is kept
  only if both ends of the straight piece lie within the level graph's area (its bounds widened by half a cell) over
  a cell that has a level vertex [SM-11i];
- the curves are ordered by their **time**: straight length / speed of the fastest allowed candidate + |first arc
  angle| / departure path turn rate + |second arc angle| / arrival path turn rate; the first, in that order, whose
  arcs and straight piece pass the level graph is the pair's curve [SM-11b].

Without shortest choice the first pair that yields a curve is used; with it, the pair of least time [SM-11c]. The
pairs are tried with the departure candidate in the outer loop and the arrival candidate in the inner one, each in
**candidate order**: the travel entries are kept sorted by code (ascending, as unsigned numbers); the candidates
that fit the allowed mask come first, in descending code order, then the other candidates in ascending code order
[SM-11h]. So a danger standing walker (candidates 0x8000004a, 0x49) and a free standing walker (0x8000008a, 0x89)
both try their moving entry before their stand entry [SM-11h2]. If no pair yields a curve for some stretch, the whole detail path is discarded and the build fails
[SM-11c, SM-11g]. A negative speed
would reverse the direction; no entry has one [SM-11c, SM-1].

### 5.4 Points

- An arc of length *L* above 0.1 m and angle *θ* is sampled at *n* = min(⌊10 *L* + 1.5⌋, ⌊10 |*θ*| / *w* + 1.5⌋)
  equal angular steps, each sample followed through the level graph from the previous one (the arc fails when a
  sample leaves it) [SM-11d]. Samples start at the arc's state position: the first arc adds *n* + 1 points, from the
  departure position to its tangent point; the second arc is sampled from the arrival position back toward its
  tangent point, *n* points without the tangent point, added in reverse order, so that it ends at the arrival
  position [SM-11n]. An arc of length at most 0.1 m is a single point at its state's position [SM-11o]. The straight
  piece is followed by the straight walk, with a point where it crosses into each next vertex (**believed** from the
  walk's structure) and a point at its end, the second circle's tangent point [SM-11d, SM-11p].
- Points are added without testing whether they coincide with the point before, with one exception: the single point
  of a short second arc is not added when the path has no point yet or its last point lies within 10⁻⁷ of it in x, in
  z and in height (**believed**: every point's height is 0 while the path is built; each part writes height 0, and
  heights are set afterwards) [SM-11o, SM-11p, SM-11g]. **Disputed in review:** the test is against the points of
  the stretch being built (each departure–arrival attempt collects its own points before they join the path), not the
  whole path; by then that list always holds the straight piece's end, so the "no point yet" case does not arise.
  **Disputed in review:** not every part writes height 0: the samples of an arc longer than 0.1 m get no height
  when built (unestablished until heights are set); the straight piece's end, the point the test meets, is written
  with height 0, so the outcome stated here holds. An arrival entry of speed 0 has a turning circle of radius 0
  centred on the arrival position, so its arc is short and the straight piece ends at the arrival position: that arc
  adds no point (**believed**: the tangent point of a radius-0 circle is computed as exactly its centre) [SM-11o,
  SM-11p].
- After each stretch but the last is built, its last point is dropped when its x–z distance to the point before it
  is below 10⁻⁷; the x–z direction of the last segment that then remains becomes the next stretch's departure
  direction, and the stretch's last point is dropped (the next stretch starts there) [SM-11k].
- Points of the first arc carry the departure entry's code, those of the straight piece the fastest allowed entry's,
  those of the second arc the arrival entry's [SM-11b, SM-11b2]. So the code 0xffffffff of the end's speed-0 arrival
  entry (5.1) is carried by no point (**believed**, as above): the path's last point is then the straight piece's,
  with the fastest allowed entry's code [SM-11m, SM-11o, SM-11p]. **Disputed in review:** that holds with the
  extrapolation flag off; with it on, the points the extension adds follow it.
- Each point holds its position, its level vertex and its code; its height is the height of its level vertex's plane
  (CH-8) at the point's x and z [SM-11g]. The number X 4.2's `location_on_path` returns with each point is that
  point's level vertex (static: the value is the point's vertex field, and the one returned without a path is the
  stalker's level vertex) [SM-11g].
- With the extrapolation flag on, the path is extended past its last point along the last segment by the extrapolate
  length (X 4.2; 8 by default), and the path counts as finished at the last point before the extension [SM-11g,
  SM-10b].
- A built path is used only if the squared x–z distance from its last point to the end position is below 10⁻⁷
  (with the extrapolation flag on, the last point before the extension); it is then current from point 0 [SM-11e,
  SM-11l]. A failure writes a message with the start and end positions to the log [SM-11e].

## 6. Walking and turning

### 6.1 Walking (static)

Each frame (*dt* in seconds; nothing below 10⁻⁵ s), when movement is enabled, the path up to date and not finished,
and the speed *v* (3.4) not 0 [SM-12]:

1. Points already passed are skipped: while the stalker is farther from the current point than the segment to the
   next is long and also farther from it than from the next, the next becomes current [SM-12].
2. The stalker advances by *v*·*dt* along the points, taking each point it reaches (it moves onto the point and the
   rest of the step is shortened by the hop) until the rest no longer reaches the next point or the path's last point
   is current [SM-12, SM-12b]. If the last hop considered (from the position before it to the point it was heading
   for) is shorter than 0.001 m, the last point of the path becomes current, wherever the stalker is on the path, and
   its speed becomes 0 [SM-12b]. Otherwise step 3 follows; when the step has reached the last point, the rest of the
   step continues past it along that hop's direction [SM-12b]. The stop comes in the same frame: right after that
   move (step 3), with the last point current, the reported speed is set to 0 and the body's velocity to zero,
   unless the stalker's body is active in a state in which it keeps moving (**unestablished**: which states those
   are); from the next frame the finished path is not walked and the speed is 0 [SM-12b, SM-12d].
3. Otherwise it moves toward the next point by the rest: its velocity is the unit direction to that point with the
   vertical part limited (above 0.9: 0.8, below −0.9: −0.8, renormalised), times *v*; the body (PH-22) moves it,
   considering objects within 2 m (2.5 m when its body is active), and its position is the body's [SM-12].
4. The speed it reports (X, CH-11) is the average of *v* and the planned distance (the hops taken plus the rest of the
   step, not the body's actual movement) divided by *dt*; that distance is *v*·*dt*, so the reported speed is *v*
   while walking [SM-12, SM-12c].

In a frame in which it does not walk because movement is disabled, the path is not up to date, is finished or is at
its last point, or *v* is 0, the stalker does not move and its reported speed is set to 0 [SM-19b].

### 6.2 Head and body targets by sight type (static)

In each frame's sight update (6.6), while the standing torso rule is on (3.4), the sight request (X 6.1) sets the
**head target** (heading and pitch) and for some types the **body
target** [SM-13]:

| Type | Head target | Body target |
|---|---|---|
| 0 current direction | the head's current heading and pitch | — |
| 1 path direction | heading of the current path segment, pitch 0; past the path's end, the heading of the stalker's last move; if it has not moved, the current head | the head target |
| 2 direction | heading and pitch of the vector | — |
| 3 position | heading and pitch from the stalker's eye point to the position | — |
| 4 object | toward the object (flag *C* set: pitch 0) | — |
| 9 fire object | toward the object by a rule of its own (**unestablished** in detail) | — |
| 5 cover, 8 cover look-over | look-around rules over the level vertex's cover values; look-over alternates on a 3,500 ms cycle (**unestablished** in detail) | — |
| 6 search | heading by the cover rule (**unestablished** in detail), pitch π/4 | — |
| 7 look-over | the type's entry is empty (**believed**: never set by the scripts; it would fail) | — |

[SM-13, SM-13b, SM-13c, SM-11g]. Flag *B* is read only by the cover and search rules [SM-13]. Flag *A* (X: "turn the torso only", believed) chooses which bones carry the head's turn
(6.4); for type 3 with *A* set, a position less than √0.1 m (in x–z) from the eye point is looked at from the
stalker's own position instead [SM-13c, SM-14].

### 6.3 The standing torso rule (static)

In each frame's sight update (6.6), while the rule is on (3.4), before the sight's targets (6.2), when the stalker's
reported speed (6.1) is below 10⁻⁷ [SM-13d, SM-19e]:

- not turning: let the side be given by sin(body heading − head heading) > 0 (then the limit is
  `max_right_torso_angle`) or not (`max_left_torso_angle`); if the head is within that limit of the body, the body
  target stays the body's heading; otherwise the stalker starts turning, with the head's current heading as body
  target;
- turning: when the body heading is within 0.001 of the head target, turning stops (body target = body heading);
  else the body target is the head target.

While the reported speed is at least 10⁻⁷, turning stops [SM-13d]. A path-direction sight then sets the body target again (6.2) [SM-13b].

### 6.4 Each frame (static)

Each frame, unless the stalker is in a state that suspends it (**unestablished** which), the four angles move
toward their targets: body heading and pitch at the body turn rate, head heading and pitch at the head turn rate
(π/16 instead while a cover look-over is running) [SM-13e]. A step moves by at most rate·*dt*, in the shorter
direction; within that it snaps to the target [SM-13e]. Before that, if the body target and the head lie on opposite
sides of the body heading and the two angles from it add up to more than 3.14059, the body target becomes the head's
heading (so the body turns the way the head looks) [SM-13e]. The stalker's world rotation is then set from the body
heading alone [SM-13e]. (M's `is_body_turning()` compares these headings with their targets.)

At spawn, body and head headings (current and target) are minus the creature's yaw from its server object (believed:
the creature update's yaw, `sav` 7.4.1), normalised, and the pitches 0 [SM-15].

### 6.5 Bones (static)

Matrices follow `docs/formats/skeletal-motions.md`'s row-vector convention (a point **p** goes to [**p** 1] · *M*;
row 3 the translation) and its bone callbacks (5.5); the current matrix *T* = *L* · *T*(parent) of a bone, in model
space, is `docs/behavior/motion-playback.md` 7.3's. The checks SM-14b … SM-14m are those of
`checks/stalker-movement/i2019/checks.py` in the dirty workspace.

**Set-up.** When the stalker's motion state is reloaded with the partition mask (`docs/behavior/stalker-motions.md`
3.1, under its two conditions), right after the mask is made, the bones named by `bone_head`, `bone_shoulder` and
`bone_spin` each get a bone callback in follow mode (`docs/behavior/head-bone-turning.md` 1: the bone's current matrix is first computed
from the motions, then the callback changes it), with the stalker as its subject; `bone_head` gets the **head
callback**, `bone_shoulder` and `bone_spin` the same **spine callback** [SM-14b, SM-14c]. Nothing else installs
these callbacks [SM-14d]. The partition mask does not limit them: the mask is only made in the same step; neither
the set-up nor the callbacks read it [SM-14d], and a bone's callback runs whenever the bone's matrix is computed,
whatever motions play on its partition (head-bone-turning 5). In the novice model `actors\novice\green_stalker_2`
(with `actors\stalker_animation`) the bones are `bip01_spine1` (spine), `bip01_spine2` (shoulder) and `bip01_head`,
each an ancestor of the next (`bip01_neck` between the last two), all four in the partition `torso`, not `head`
[SM-1b, SM-14l]. Whether other code later replaces these callbacks (for example a dead body's physics) is
**unestablished**.

**Angles.** Each run of either callback computes, with Δ = (head heading + an extra heading from the stalker's aiming,
**unestablished**, zero when inactive) − body heading, normalised, and *p* = (the recorded head pitch below + the
extra pitch), normalised [SM-14, SM-14e]:

- the heading angle *u* = −Δ · *s*ₕ, normalised, and the pitch angle *v* = −*p* · *s*ₚ, normalised, with the shares
  *s*ₕ, *s*ₚ of this table [SM-14, SM-14e]:

| Flag *A* of the running sight | Head bone (*s*ₕ, *s*ₚ) | Shoulder and spine bones (each) |
|---|---|---|
| not set | 0.5, 1 | 0.25, 0 |
| set, or no sight running | 0, 0 | 0.5, 0.5 |

So the shares add up to one in heading and in pitch either way [SM-14].

The head heading and the body heading are the current ones of 6.4 at the moment the callback runs. The pitch is not
read from the head's current pitch directly but from the stalker's **recorded state**: at each of its updates
(**believed** the update of the conventions) the stalker records the server time with its body heading, head heading
and head pitch (and its position) [SM-14f]; in its client update (stalker-motions 3.2, through the general client
update of creatures) the recorded pitch is taken at the server time less 50 ms: when the newest record is older than
that, or there is only one, the newest record's pitch; otherwise, for the last pair of consecutive records whose
times enclose it, the earlier pitch plus the fraction of the time between them (1 when their times are equal) times
their difference (brought into [−π, π] by one 2π step); when no pair encloses it the pitch stays as it was [SM-14g].
So the bones' pitch follows the head pitch of 6.4 late (by 50 ms and the spacing of the records), while their
heading does not lag.

**The turn.** From *u* and *v* the callback builds the rotation *R* = *X*(*v*) · *Y*(*u*), with the rows
[SM-14h, SM-14i]:

| | *X*(*v*) | *Y*(*u*) |
|---|---|---|
| row 0 | (1, 0, 0) | (cos *u*, 0, sin *u*) |
| row 1 | (0, cos *v*, −sin *v*) | (0, 1, 0) |
| row 2 | (0, sin *v*, cos *v*) | (−sin *u*, 0, cos *u*) |

and replaces the bone's current matrix *T* (as computed from the motions) by *T*′: rows 0 – 2 of *T*′ are the
3 × 3 product (rows 0 – 2 of *T*) · *R*, row 3 (the position) is *T*'s, and column 3 is (0, 0, 0, 1) [SM-14j]. So the
rotation is applied after the bone's animated matrix, about the axes of the model (x, then the vertical y), centred
on the bone's own position: the pitch turns about the model's x axis first, the heading about the model's y axis
after it. (The trader's head callback of head-bone-turning 4 is another rule: it multiplies on the other side, about
the bone's own x axis, and has no pitch.)

Signs: the model's +z axis turned by *R* points at heading −*u* = Δ · *s*ₕ and pitch −*v* = *p* · *s*ₚ in the
conventions' terms (pitch positive down); the stalker's world rotation (6.4) maps a model direction of heading *d* to
the world heading body heading + *d* [SM-14k]. So a positive Δ turns the bones toward the head's heading, and a
positive pitch turns them down.

**Along the chain.** The bones' children are computed after them from their turned matrices (head-bone-turning 4),
so the turns accumulate: the head bone's rotation is its animated rotation · *R*(spine) · *R*(shoulder) · *R*(head),
each spine turn also moving the bones below it about that bone's position [SM-14m]. Because each *R* pitches before it
heads, the composed turn is not exactly a heading of Δ and a pitch of *p*: for Δ = 0.6 and *p* = 0.3 the model's +z
axis through the three turns points at heading 0.6131 and pitch 0.2862 with flag *A* not set, and heading 0.6102 and
pitch 0.2931 with it set. In `green_stalker_2` with `norm_idle_0`, `norm_torso_0_idle_1` and `head_idle_0` at
*t* = 0, the head bone at (0.0475, 1.5853, −0.0182) in model space moves to (0.0523, 1.5853, −0.0247) (*A* not set)
or (0.0810, 1.5731, 0.0404) (*A* set) [SM-14m].

### 6.6 Order within a frame; movement disabled (static)

The stalker's frame update runs, in this order [SM-19c, SM-19d]:

1. The walking step (6.1), when the stalker is alive and locally controlled (**believed**: every stalker of a
   single-player game is) [SM-19c].
2. When it is alive, the **sight update**: the standing torso rule (6.3), then the sight type's targets (6.2). While
   the rule is off (3.4) neither runs, and the head and body targets stay as they were set [SM-19e].
3. The turning step (6.4), with *dt* the time since the previous frame update (whole milliseconds × 0.001) [SM-19d].

While movement is disabled (X 4.2):

- The update (3.1) does nothing. The working and current states (body, movement type, mental state), the speed and
  body turn rate of 3.4, the head turn rate and the torso rule's on/off keep the values of the last update with
  movement enabled; disabling and enabling write none of them [SM-19, SM-6]. A request made meanwhile (a movement type
  stand, say) takes effect only at the first update after movement is enabled again [SM-19, SM-6].
- The walking step does not move the stalker and sets its reported speed to 0 in every frame (6.1) [SM-19b]. The
  walking step comes first in the frame, so every sight update after movement is disabled sees a reported speed of 0:
  the torso rule (6.3) applies, turning the body toward the head's heading when the head is beyond the side's limit,
  at the body turn rate in force [SM-19b, SM-19d, SM-13d]. CH-11's speed is taken from the reported speed (0 when
  that is below 10⁻⁷), so the stalker's legs are still [SM-19b].
- The torso rule's on/off is written by the current-state step (3.4) at each update with movement enabled (on, or off
  by the free stop-to-turn rule), switched on by the sight's reinitialisation, and otherwise only by a pair of the
  stalker's functions that switch it off and later restore it (**unestablished** when they run) [SM-19f, SM-8]. So
  while movement is disabled it stays on, unless the last update with movement enabled stopped the stalker to turn;
  then neither the torso rule nor the sight request runs until movement is enabled again [SM-19e, SM-19f].
- Nothing else sets the speeds to 0 meanwhile; the movement's reinitialisation sets the reported speed and the speed
  of 3.4 to 0 [SM-19, SM-19b].

## 7. Worked example: a novice at the beginners' village campfire

On a New Game, `esc_lager1` (record 93 of `spawns\all.spawn`, a stalker with the profile `esc_stalker_novice`) is at
(−209.067, −19.751, −132.083) on `l01_escape` [SM-17b]. Take it given the campfire job (CH-28, CH-17 8): its scheme
`kamp1@esc_lager` has `center_point = camp_center`; `esc_lager_camp_center` is one point without flags at level vertex
45,944, (−207.2, −19.972, −140.0) [SM-17]. The scripts (measured) [SM-16]:

- The camp has eight sectors around the centre, directions (1,0,0), (1,0,1), (0,0,1), (−1,0,1), (−1,0,0), (−1,0,−1),
  (0,0,−1), (1,0,−1); none is blocked (no flagged points); one free sector is taken at random. The seat is
  `level.vertex_in_direction` from 45,944 in that direction, `radius` 2 m (the default), then moved again by
  `math.random(0, 0.5)` metres in a random direction; the look target *pp* is `level.vertex_in_direction` from 45,944
  by `math.random(0, 0.5)` metres (**believed**: 0 m, the runtime's integer form, so *pp* = 45,944 and the seat is the
  2 m vertex).
- "Go to position": destination vertex = the seat, desired direction = *pp* − seat, path type `level_path`, state
  `walk` (`def_state_moving`): walk, free, standing; no look position, so the sight is `look.path_dir` (type 1).
- On the seat vertex, "wait": a state such as `sit` (stand, free, standing, with an animation) with look position
  *pp*: `set_sight(look.direction, dir, true)` with *dir* = *pp* − position, its y set to 0.

The eight 2 m seats (believed: N 3.3's walk reaches the cell containing the target, every cell on the way having a
vertex) [SM-17c, SM-17d]:

| Sector | Seat vertex | Position | Heading toward 45,944 |
|---|---|---|---|
| (1,0,0) | 47,843 | (−205.1, −19.99, −140.0) | −90° |
| (1,0,1) | 47,203 | (−205.8, −19.95, −138.6) | −135° |
| (0,0,1) | 45,947 | (−207.2, −19.9, −137.9) | 180° |
| (−1,0,1) | 44,626 | (−208.6, −19.9, −138.6) | 135° |
| (−1,0,0) | 43,957 | (−209.3, −19.96, −140.0) | 90° |
| (−1,0,−1) | 44,622 | (−208.6, −20.03, −141.4) | 45° |
| (0,0,−1) | 45,941 | (−207.2, −20.06, −142.1) | 0° |
| (1,0,−1) | 47,199 | (−205.8, −20.04, −141.4) | −45° |

The movement, for the seat 45,947 (6.1 m in x–z from the stalker; its 2 m sector target is 6.2 m away) [SM-7, SM-11,
SM-18, SM-17e].

1. Masks: mask 0x8000008a; allowed 0x8000008b, wanted 0x8000008b, shortest choice on. Candidates: 0x89 (speed 0,
   path turn rate π/4) and 0x8000008a (1.1 m/s, π/8: turning radius 2.80 m); the fastest allowed is 0x8000008a.
2. The level path runs from the stalker's vertex to 45,947 (CH-9); the key points follow (5.2).
3. The end direction is the desired direction, (0, −2.1) normalised to (0, −1), heading 180°; with it set, both
   candidates may arrive. Every departure–arrival pair is tried and the curve of least time kept (5.3): a departure
   with 0x89 turns on the spot (π/4 per second of time), one with 0x8000008a curves with radius 2.80 m; likewise at
   the seat. Which pair wins depends on the stalker's starting heading and the level graph (**unestablished** here).
4. Walking: on 0x8000008a points at 1.1 m/s, body turn rate π/4; on a stand point it first turns (3.4). The sight
   (path direction) keeps head and body targets on each segment's heading.
5. As soon as its level vertex is the seat, the scheme's "wait" sets its seated state with the state manager's
   `set_state`; leaving a moving state for a stand state disables movement there, and the state manager's stand
   action then requests movement type stand without enabling movement (measured) [SM-19g]. The update no longer runs
   (6.6): the stand is not applied, the speed of 3.4 stays 1.1 m/s and the current movement type walk, the body turn
   rate π/4 and the head turn rate π/2 (when it was walking on a 0x8000008a point) [SM-19, SM-8, SM-8b, SM-4]. From
   the next walking step the stalker does not move and reports speed 0, so it stops where it entered the seat's cell,
   the 0.7 m square around the seat, mid-path (the scheme's test is on the vertex; **believed**: the test runs at the
   planner's update, CH-17) [SM-19b].
6. Seated: the body faces its last walking heading (the path's heading where it stopped, not necessarily the desired
   direction); head target heading of *dir* (about 180°, toward *pp*), pitch 0, at π/2 per second, set at each frame
   by the sight update while the torso rule is on, which it is unless the last update before the seat stopped the
   stalker to turn (3.4) [SM-19e, SM-19f]. With the reported speed 0 the torso rule applies: when the head is more
   than 45° or 30° (by side) off the body, the body turns toward the head's heading at π/4 per second (6.3, 6.4);
   flag *A* is set, so the shoulder and spine bones carry the head's remaining turn, half each (6.5) [SM-19b,
   SM-13d].

## 8. Unestablished and believed

- Which of the 0x4000… entries' bit means backward, and why they exist (2).
- The look-around rules of the sight types 5, 6 and 8 (6.2); the state that suspends the per-frame turning (6.4); the
  extra aiming heading and pitch of the bones (6.5); whether other code replaces the bones' callbacks (6.5); which
  update records the stalker's state (6.5, **believed** the update of the conventions).
- The point placement of the straight walk (5.4); that points have height 0 while the path is built and that the
  tangent point of a radius-0 circle is exactly its centre (5.4); the comparison choosing a corner position (5.2).
- That the frame update runs every rendered frame (conventions); the spawn heading's source field (6.4).
- That every stalker of a single-player game is locally controlled, so that its walking step runs (6.6); when the
  pair of the stalker's functions that switch the torso rule off and restore it run (6.6).
- Patrol paths' extrapolation flag and the game and patrol pipelines (CH-9).
- The states of an active body in which a stalker that reached its path's last point keeps moving (6.1).
- The point toward which `action_kill_if_player_on_the_path` builds its path (CH-18), and whether a build from a
  stand entry alone succeeds (3.1).
- Everything here is static or read from the data: nothing was observed in the running game.

## Provenance

- Date: 2026-11-28, revised 2026-12-02 (three times). Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); binary `bin\xrGame.dll`
  (6,246,400 bytes).
- Data examined: the winning copies of `config\`, `scripts\` and `spawns\all.spawn` as extracted for the approved
  `pda-scope` (`config\creatures\m_stalker.ltx`, `xr_kamp`, `state_lib`, `state_mgr_movement`, `state_mgr_bodystate`,
  `state_mgr_mental`, `state_mgr_direction`, `state_mgr`, `lua_help.script`), `levels\l01_escape\level.ai`, the patrol paths of
  `all.spawn`, the record `esc_lager1`.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless Ghidra decompilation made for earlier approved
  specifications, read-only headless instruction listings, run-time type information, initial values read from the
  file): the stalker's movement set-up, reload, update, travel table, path pipeline, detail path building, walking,
  sight control, per-frame turning, the stalker's frame update and the enabling and disabling of movement, bone
  callbacks and spawn. No debugging or execution; the game was not run.
- Checks: `checks/stalker-movement/checks.py` and `checks/stalker-movement/i2019/checks.py` (with the `stalker-planner`, `characters-scope` and `script-api-level`
  helpers), run with `python3 -I`; all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used. The turn–straight–turn
  construction is the generic shortest-path curve for a vehicle with a minimum turning radius (Dubins, 1957), used
  here only to name what the binary computes.

## Gaps found in review

- The travel codes of the points the extrapolation adds past the built path's last point (5.4).
