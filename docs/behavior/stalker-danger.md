# Stalker danger

Behaviour specification CH-19 (`stalker-danger`) of `docs/behavior/characters-scope.md` (cited as `scope`; its
sections 2.4 and 5, with its "Gaps found in review", none of which concerns this part) for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): how a stalker reacts to the danger its memory has chosen. It covers the engine's danger
planner (the inner planner `action_danger_planner` of the stalker's root) with its four inner planners for unknown
dangers, dangers from a direction, grenades and sounds, their evaluators and actions; the cover searches those
actions make and the places the group avoids after a danger (**danger locations**); the part of the group's
coordinator that reacts to dangers (its planner, the grenade alarms and the reports it hands to members); the
script evaluator `xr_danger` that decides, for every script-bound stalker, whether the root sees a danger at all,
with its settings and the shipped data that sets them; and what of this concerns anomalies. Which dangers exist and
which one is chosen is CH-15's (`creature-memory`).

Builds on (not repeated; cited by name and section):

- `docs/behavior/stalker-planner.md` (**SP**): the root and its action `action_danger_planner` (60) with its
  preconditions alive, no enemy, no anomaly, danger and effect danger = false (1.3); an inner planner's set-up (2.1);
  what every engine action does at its start (3.1, called **the engine start** below: the start time is the clock, the
  motion request is reset, a flag of the root is cleared); the stalker's **sounds stopped** at a start and reset at a
  finish (3.3, 3.5: **believed**, from the sound mask set and restored, CH-25); the stay request (3.4, 3.5: the target
  and desired position requested from the stalker's own position and level vertex, CH-9 4.1); the random
  sequences (3.4.1: the shared sequence *s* and the core library's sequence *t* with its **parity**); `xr_danger`'s
  replacement of the root's `danger` evaluator (4.2); the think step (5.2).
- `docs/behavior/creature-memory.md` (**CM**): dangers, their types and their fields (object, dependent object,
  position, time) (6.1), their sources (6.2: the grenade danger of an offered explosive among them), the chosen
  danger (6.4, `best_danger`), the time line (6.3, 6.4), the coordinator of a stalker group and a member's bit (2.2,
  5.4), the seen, sound and hit records and their enabled flag (3.1), seen now (conventions).
- `docs/behavior/script-api-action-planner.md` (**W**): world properties, evaluators, actions, the stored set, a
  planner's update (6.3) and planning (7), an action that is a planner (8: its goal is its own effects; its finish
  finishes its current action).
- `docs/behavior/script-api-movement-sight-and-memory.md` (**X**): the movement targets and their values (3: path
  type level 1; detail path line 0; body crouch 0, standing 1; movement walk 0, run 1, stand 2; mental state danger 0,
  free 1, panic 2; the desired direction and the desired position with their flags), `path_completed()` (4.1), the
  sight request (6.1: type, flags *A*, *B*, vector) and the sight types (6.3), `enable_memory_object` (7.3), the cover
  searches and their reuse of a previous result (9), `set_item` (10.1).
- `docs/behavior/stalker-movement.md` (**SMV**): what the sight types do (6.2), the path pipeline (4).
- `docs/behavior/level-graph.md` (**LG**): the level's cover points (2.4) and the cover point query (4.3).
- `docs/behavior/stalker-weapons.md` (**SW**): the item handler's goal (2.2: action numbers, objects, queue sizes and
  intervals), the queue and interval by distance for the stalker's best weapon (4.1, called **the distance rule**
  below), the best weapon (brought up to date while alive).
- `docs/behavior/creature-vision.md` (**CV**): the sight eye's position and direction (3.1), `eye_range` (the range a
  stalker sees to, `range()`).
- `docs/behavior/script-api-relations-community-and-ranking.md` (**Q**) 4: relation codes; a stalker **counts as an
  enemy** an object of relation 2 or 3.
- The parts of `scope` 2 cited by part: covers and paths (CH-9), movement (CH-10), sounds (CH-25), combat and the
  coordinator's other work (CH-18), weapons (CH-20).

Conventions:

- **Stalker**: an object of class id `AI_STL_S` (`scope`). Properties and actions are named by their `stalker_ids`
  constants (`scripts\lua_help.script`), prefixes dropped where unambiguous [G-2]:

  | Property | Id | Property | Id | Action | Id | Action | Id |
  |---|---|---|---|---|---|---|---|
  | `danger` | 8 | `danger_by_sound` | 37 | `danger_unknown_planner` | 39 | `danger_in_direction_detour` | 49 |
  | `in_cover` | 18 | `cover_actual` | 38 | `danger_in_direction_planner` | 40 | `danger_in_direction_search` | 50 |
  | `looked_out` | 19 | `cover_reached` | 39 | `danger_grenade_planner` | 41 | `danger_grenade_take_cover` | 51 |
  | `position_holded` | 20 | `looked_around` | 40 | `danger_by_sound_planner` | 42 | `danger_grenade_wait_for_explosion` | 52 |
  | `enemy_detoured` | 21 | `grenade_exploded` | 41 | `danger_unknown_take_cover` | 43 | `danger_grenade_take_cover_after_explosion` | 53 |
  | `use_crouch_to_look_out` | 24 | | | `danger_unknown_look_around` | 44 | `danger_grenade_look_around` | 54 |
  | `danger_unknown` | 34 | | | `danger_unknown_search` | 45 | `danger_grenade_search` | 55 |
  | `danger_in_direction` | 35 | | | `danger_in_direction_take_cover` | 46 | `action_danger_planner` | 60 |
  | `danger_grenade` | 36 | | | `danger_in_direction_look_out` | 47 | | |
  | | | | | `danger_in_direction_hold_position` | 48 | | |

  Danger types are `danger_object`'s: `bullet_ricochet` 0, `attack_sound` 1, `entity_attacked` 2, `entity_death` 3,
  `entity_corpse` 4, `attacked` 5, `grenade` 6, `enemy_sound` 7 [G-2].
- **The danger** is the stalker's chosen danger (CM 6.4); **the danger position** its position. **Now** is the
  clock in milliseconds. A **stored** property is one an evaluator reads from the planner's stored set (W): it is
  true when the set holds it with value true [G-7].
- The **coordinator** is the stalker's group coordinator (CM 2.2, 5.4). It keeps, per member, a **cover** (a cover
  point or none), a **detour mark**, a pending **grenade alarm** and a pending **report** (sections 6.3, 7).
- An action's **duration** is a number of milliseconds an action measures from its start time; it is 0 after the
  action is added to its planner, and only the starts named below set it [G-36]. "**The duration has passed**" means
  start time + duration ≤ now.
- **Going to a cover** *c*: the destination level vertex becomes *c*'s level vertex (a different vertex makes the path
  not up to date at once, so `path_completed()` is false until the stalker has got there, SMV 4), then the desired
  position becomes *c*'s position with its flag set [G-37, G-9].
- **Action 11 by distance**: the item handler (SW 2.2) is given action number 11 on the stalker's best weapon (none
  when the stalker is not alive or has none; the best weapon is brought up to date first while alive), with the queue
  sizes and intervals of the distance rule (SW 4.1) for the distance from the stalker's position to the danger
  position [G-35]. **Idle with the weapon**: action 8 on the best weapon, queue −1, −1, intervals 300, 300; **idle
  with nothing**: action 8 with no object, queue −1, −1, intervals 300, 300 (SW 2.2: no item in the hands).
- Arithmetic is single precision (f32) unless stated. Each statement is **static** (from static analysis of the
  shipped `bin\xrGame.dll`, 6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac` [G-1]), **measured** (the game
  data and the shipped scripts' text), **derived** (a consequence of stated rules), **believed** (with the reason) or
  **unestablished**. No binary was run. What a shipped script does is measured from its text; that it runs as read is
  believed.

**Checks.** Every claim carries a tag [G-*n*]: an assertion of `checks/stalker-danger/run_all.py` in the dirty
workspace (`python3 -I run_all.py`), reading the full read-only decompilation and instruction listing of the game
library made for earlier specifications, its run-time type information and initial values, and the winning copies of
`config\`, `scripts\` and `spawns\all.spawn`; [G-25b] is an assertion of `checks/stalker-danger/r1867.py` beside it, [G-25c] of `checks/stalker-danger/fix1953.py`.
All pass. Statements cited from an approved specification carry
its checks.

## 1. Data (measured)

The danger planner has no keys of its own. `xr_danger` (section 8) reads, from the stalker's active logic section,
the key `danger` naming a **danger section**, and from that section `ignore_types`, `ignore_distance`,
`ignore_distance_grenade`, `ignore_distance_corpse`, `ignore_distance_hit`, `ignore_distance_sound`,
`danger_inertion_time_grenade`, `danger_inertion_time_corpse`, `danger_inertion_time_hit`,
`danger_inertion_time_sound` and `danger_inertion_time_ricochet` [G-31]. In the shipped data [G-33]:

| Key | `.ltx` files of `config\` (in 36 files) | custom data of `spawns\all.spawn` records |
|---|---|---|
| `danger` | 676 | 89 |
| `ignore_types` | 13 | 3 |
| `ignore_distance` | 45 | 43 |
| `ignore_distance_grenade` | 6 | 4 |
| `ignore_distance_corpse` | 13 | 18 |
| `ignore_distance_hit` | 2 | 4 |
| `ignore_distance_sound` | 18 | 10 |
| `danger_inertion_time_grenade` | 4 | 0 |
| `danger_inertion_time_corpse` | 4 | 0 |
| `danger_inertion_time_hit` | 6 | 0 |
| `danger_inertion_time_sound` | 8 | 0 |
| `danger_inertion_time_ricochet` | 5 | 0 |
| `danger_inertion_time` | 2 | 20 |
| `ignore_distance_danger_hit` | 2 | 0 |

Counted are lines of the form `key = value` (comments after `;` removed). The 13 `ignore_types` values of `config\`
name `corpse` 13 times and `grenade`, `hit`, `sound` once each [G-33]. `danger_inertion_time` and
`ignore_distance_danger_hit` are read by nothing (`xr_danger` reads only the names above) [G-33].

## 2. The danger planner (static)

### 2.1 Parts

When the root adds `action_danger_planner` (SP 1.3), the planner is set up as SP 2.1 says and built with, in this
order [G-3, G-4, G-5]:

- evaluators: `danger` (8), true when the stalker has a chosen danger (the engine's rule, also inside this planner
  when the scripts have replaced the root's, SP 4.2); `danger_unknown` (34), true when the danger's type is 0, 3 or 4;
  `danger_in_direction` (35), true when it is 1, 2, 5 or 7; `danger_grenade` (36), true when it is 6;
  `danger_by_sound` (37), constant false;
- actions, each an inner planner (2.3 – 2.6):

| Action | Precondition | Effect |
|---|---|---|
| `danger_unknown_planner` (39) | `danger_unknown` = true | `danger` = false |
| `danger_in_direction_planner` (40) | `danger_in_direction` = true | `danger` = false |
| `danger_grenade_planner` (41) | `danger_grenade` = true | `danger` = false |
| `danger_by_sound_planner` (42) | `danger_by_sound` = true | `danger` = false |

Its goal is its effect, `danger` = false (W 8). Every type 0 … 7 makes exactly one of 34, 35, 36 true, so while a
danger is chosen the plan is the one inner planner for its type; 42 is never planned (37 is constant false)
(**derived**). No action reaches `danger` = false by itself (the evaluator reads the memory), so the running inner
planner stays until the danger is gone, changes type, or the root stops choosing this planner (**derived**).

| Types | Inner planner |
|---|---|
| `bullet_ricochet` 0, `entity_death` 3, `entity_corpse` 4 | unknown danger (2.3) |
| `attack_sound` 1, `entity_attacked` 2, `attacked` 5, `enemy_sound` 7 | danger in a direction (2.4) |
| `grenade` 6 | grenade (2.5) |

### 2.2 Start, update and finish

- **Start** [G-6]: the start time is now; the stalker's sounds are stopped (SP); the stalker's cover (coordinator) becomes
  none.
- **Update** [G-6]: the general update (W 6.3), then the member's grenade alarm step and report step (7.3), in that
  order. The combat planner (CH-18) has the same update.
- **Finish** [G-6]: the current inner planner is finished (W 8); then, when the stalker is alive (health above 0) and
  has a chosen enemy, the danger choice's time line becomes now (CM 6.3, 6.4: dangers older than now are dropped).

Every inner planner below is updated by the general update and finished by W 8's rule only; its own start is given
with it [G-7, G-12, G-18, G-22]. Every action below begins its start with the engine start (SP 3.1) and, except where
stated, stops the stalker's sounds; every action finishes with the **common finish**: the stalker's motion request is
reset and, when the stalker is alive, its sounds are reset (as SP 3.3's finishing) [G-23].

### 2.3 Unknown danger (`danger_unknown_planner`)

Evaluators, in order: `danger` (8) as in 2.1; `cover_actual` (38, 3.1); `cover_reached` (39) and `looked_around`
(40), stored [G-7]. **Start**: the stalker's cover becomes none; `cover_reached` and `looked_around` are stored false
[G-7].

| Action | Preconditions | Effects |
|---|---|---|
| `danger_unknown_take_cover` (43) | none | `cover_actual` = true, `cover_reached` = true |
| `danger_unknown_look_around` (44) | `cover_actual`, `cover_reached` = true, `looked_around` = false | `looked_around` = true |
| `danger_unknown_search` (45) | `cover_actual`, `cover_reached`, `looked_around` = true | `danger` = false |

[G-7]. So: take cover, look around, search; whenever the cover stops being actual (3.1) the plan returns to taking
cover (**derived**).

**Take cover (43)** and **look around (44)**: section 4.1, 4.2. **Search (45)** [G-11]: its start only stops the
sounds (no movement targets). Each run: when the stalker has no cover, `cover_reached` and `looked_around` are
stored false; otherwise its cover becomes a cover danger location (5.3: 120,000 ms, radius 5 m, every member), which
makes the danger-cover search avoid it, so `cover_actual` turns false and the stalker moves on to another cover
(**derived**, 3.1, 5.2).

### 2.4 Danger in a direction (`danger_in_direction_planner`)

Evaluators: `danger` (8); `in_cover` (18), `looked_out` (19), `position_holded` (20), `enemy_detoured` (21), stored
[G-12]. **Start**: the stalker's cover becomes none; 18 – 21 are stored false [G-12].

| Action | Preconditions | Effects |
|---|---|---|
| `danger_in_direction_take_cover` (46) | `in_cover` = false | `in_cover` = true |
| `danger_in_direction_look_out` (47) | `in_cover` = true, `looked_out` = false | `looked_out` = true |
| `danger_in_direction_hold_position` (48) | `looked_out` = true, `position_holded` = false | `position_holded` = true |
| `danger_in_direction_detour` (49) | `position_holded` = true, `enemy_detoured` = false | `enemy_detoured` = true |
| `danger_in_direction_search` (50) | `enemy_detoured` = true | `danger` = false |

[G-12]. The actions are section 4.3 – 4.7.

### 2.5 Grenade (`danger_grenade_planner`)

Evaluators, in order: `danger` (8); `cover_actual` (38, 3.1); `cover_reached` (39), stored; `grenade_exploded` (41),
true when the danger's type is 6 and it has no dependent object (the explosive is gone, CM 6.1); `looked_around`
(40), stored [G-18, G-4]. **Start**: `cover_reached` and `looked_around` are stored false; the stalker's cover is
kept [G-18].

| Action | Preconditions | Effects |
|---|---|---|
| `danger_grenade_take_cover` (51) | none | `cover_actual` = true, `cover_reached` = true |
| `danger_grenade_wait_for_explosion` (52) | `cover_actual`, `cover_reached` = true, `grenade_exploded` = false | `grenade_exploded` = true |
| `danger_grenade_take_cover_after_explosion` (53) | `grenade_exploded` = true | `cover_actual` = true, `cover_reached` = true |
| `danger_grenade_look_around` (54) | `grenade_exploded`, `cover_actual`, `cover_reached` = true, `looked_around` = false | `looked_around` = true |
| `danger_grenade_search` (55) | `grenade_exploded`, `cover_actual`, `cover_reached`, `looked_around` = true | `danger` = false |

[G-18]. The actions are section 4.8 – 4.10; 53 is 43, 54 is 44 with a weapon request.

### 2.6 By sound (`danger_by_sound_planner`)

Evaluators: `danger` (8); `danger_unknown` (34) as a constant false [G-22]. One action under the id 43, without
preconditions, effect `danger` = false, which does what 4.10 says [G-22, G-21]. Since the danger planner never plans
42 (2.1), none of this runs in play (**derived**).

## 3. Whether the cover is still good (static)

### 3.1 `cover_actual` (38)

The evaluator keeps a **reference point**. At each evaluation, with a chosen danger (false without one) [G-8]:

1. When the stalker has no cover, the reference point becomes the stalker's position. When `cover_reached` is stored
   false and `path_completed()` holds, it also becomes the stalker's position.
2. When the danger-cover evaluator (5.1) has a previous result and the stalker has no cover, that previous result is
   no longer reused (its time is reset, so X 9's reuse does not apply; **believed**) [G-8].
3. The **danger-cover search** (5.1) is made around the reference point with radius 10 m; when it finds nothing,
   again with radius 30 m. Both are made with the coordinator's enemy test on and without reserving the result
   (5.2) [G-8].
4. The cover is **actual** when the result is the stalker's cover, or both exist and lie within 1 m of each other
   (squared distance ≤ 1); then the stalker's cover is kept.
5. Otherwise, the first time only: when the reference point is within 0.001 m of the stalker's position in each axis,
   the cover is not actual; else the reference point becomes the stalker's position and steps 3 – 5 are repeated
   once, after which the cover is not actual whatever the result.
6. The stalker's cover becomes the result (the kept cover in the case of step 4; the last search's result otherwise,
   none when it found none), with the reservation rule of 5.2; when the cover is not actual, `cover_reached` is
   stored false [G-8].

So the cover stays actual while the best danger cover from where the stalker took it is still the same cover; once
another cover is better (another member took one near it, a danger location now covers it, the danger moved), the
stalker gets the new one and must reach it again (**derived**).

## 4. The actions (static)

Movement targets are written as X 3's values. "Look at *p*" is a sight request of type 3 (position) with vector *p*;
flags are given as (*A*, *B*). Each danger-cover, far, safe and search-evaluator search is section 5's.

### 4.1 Take cover (43, and 53 of the grenade planner)

**Start** [G-9]: engine start, sounds stopped; `cover_reached` and `looked_around` stored false; no desired direction;
path type level (1); detail path line (0); mental state danger (0); a **look ahead** mark: the parity of one draw of
the core sequence (SP 3.4.1: the mark is set when the draw is odd).

**Run** [G-9], while there is a chosen danger:

1. With no cover, the stay request; otherwise going to its cover.
2. Action 11 on the best weapon (when alive and it has one) with queue −1, −1 and intervals 300, 300.
3. When `path_completed()` holds: `cover_reached` is stored true, and nothing else.
4. Otherwise: body standing (1), movement run (1); when the look-ahead mark is set and the remaining path ahead is at
   least 2 m long (or there is no path with two points, or the path is completed): sight type 1 (path direction),
   flags (1, 1); else sight type 5 (cover), flags (1, 1).

The remaining length is summed segment by segment from the stalker's current path point; the test is true as soon as
the sum reaches 2 m [G-9].

### 4.2 Look around (44, and 54 of the grenade planner)

**Start** (44) [G-10]: duration 15,000 ms; engine start, sounds stopped; no desired direction; path type level (1);
detail path line (0); movement stand (2); mental state danger (0); body crouch (0). No item request.
**Start** (54): the same, then action 11 on the best weapon with queue −1, −1 and intervals 300, 300 [G-10].

**Run** (both) [G-10], while there is a chosen danger: sight type 5 (cover) while two head angles of the stalker's
movement differ by at least 10⁻⁵ (**believed**: the head's current and target heading, from the fields read), else
type 8 (cover look-over); flags (1, 0). When the duration has passed, `looked_around` is stored true.

### 4.3 Take cover in a direction (46)

**Start** [G-13]: engine start, sounds stopped; mental state danger (0); body standing (1); path type level (1);
detail path line (0); movement walk (0) or run (1): run when one draw of the core sequence is odd; action 11 by
distance.

**Run** [G-13], while there is a chosen danger: look at the danger position, flags (1, 0); the danger-cover search
around the stalker's position (radius 10 m, then 30 m), with the enemy test and reserving the result; with a result,
going to it; without, the stay request. Then, when `path_completed()` holds, `in_cover` is stored true.

### 4.4 Look out (47)

**Start** [G-14]: engine start, sounds stopped; `use_crouch_to_look_out` (24) is stored as the result of one draw of
the action's own sequence (below); no desired direction; path type level (1); detail path line (0); mental state
danger (0); body crouch (0) when 24 is true, else standing (1); movement walk (0); the stay request; action 11 by
distance; duration 1,000 ms.

The action's own sequence is a 32-bit value *u* set, when the action is created with its planner (2.4), to the low 32
bits of the processor's performance counter (the engine core's counter query); each draw sets *u* ← (*u* ×
134,775,813 + 1) mod 2³² and gives true when *u* ≥ 2³¹ [G-14b]. <!-- spec-lint: constant --> It is not saved, so the
choice is not reproducible from run to run (**derived**).

**Run** [G-14b], while there is a chosen danger: look at the danger position, flags (1, 0). A **view ray** is cast from
the sight eye's position along its direction (CV 3.1) over 10 m (with query type 2; **unestablished** which geometry
it hits): its result is the distance to the hit, 100 when nothing is hit. Then:

- result ≥ 3: the stay request and `looked_out` stored true;
- otherwise the far search (5.1) around the stalker's position, radius 10 m (enemy test on, no reservation). When it
  finds a cover more than 0.001 m away from the stalker in some axis, or the path is not completed, that cover is
  used; otherwise the far search is made again with radius 30 m. With a cover: going to it; when it is within 0.5 m
  of the stalker in each axis and `path_completed()` holds, `looked_out` is stored true and the stay request is made.
  Without a cover: the stay request.

### 4.5 Hold position (48)

**Start** [G-15]: engine start, sounds stopped; no desired direction; path type level (1); detail path line (0); the
stay request; mental state danger (0); body crouch (0) when 24 is stored true, else standing (1); movement stand (2);
action 11 by distance; duration 5,000 + ⌊*s* × 5,000 / 2³²⌋ ms after one draw of the shared sequence *s* (SP
3.4.1).

**Run** [G-15], while there is a chosen danger: the view ray of 4.4; when its result is below 3, `looked_out` is
stored false (which makes the plan look out again, **derived**); look at the danger position, flags (1, 0). When the
duration has passed and the group is not mostly detouring (below), `position_holded` is stored true and `in_cover`
false. Action 11 by distance.

The group is **mostly detouring** when at least one member has its detour mark set and their number is at least half
the members (count ≥ ⌊members / 2⌋) [G-15].

### 4.6 Detour (49)

**Start** [G-16]: engine start, sounds stopped; the stalker's detour mark is set; no desired direction; path type level
(1); detail path line (0); body standing (1); movement walk (0); mental state danger (0); action 11 by distance; the
stalker's cover becomes none. When the detour mark is cleared again is **unestablished** (believed CH-18's).

**Run** [G-16], when the danger has an object and the memory has a record of it (the newest of its seen, sound and hit
records by level time, CM 3) [G-38]: when `path_completed()` holds, the safe search (5.1) around the stalker's position with the minimum
distance 10 m and the maximum the stalker's `eye_range` (CV), radius 10 m, then 30 m (enemy test on, reserving);
going to the result, or the stay request without one; then, still when `path_completed()` holds,
`enemy_detoured` is stored true. In every case with a record: look at the record's position of the object, flags
(1, 0). Since going to a new cover makes `path_completed()` false at once (conventions), the property is stored only
when no new cover was taken in that run (**derived**).

### 4.7 Search (50)

**Start** [G-17]: engine start, sounds stopped; no desired direction; path type level (1); detail path line (0); body
standing (1); movement walk (0); mental state danger (0); action 11 by distance; the stalker's cover becomes none. The
duration is not set (0, conventions).

**Run** [G-17], when the danger has an object and the memory has a record of it: when `path_completed()` holds, the
search-evaluator search around the danger position, radius 10 m, then 30 m (enemy test on, reserving), with the
evaluator given two positions and the value 10 (**believed**: the danger position and the record's position);
going to the result, or the stay request. Then, when `path_completed()` holds and the duration has passed (always,
**derived**): when the danger has no object, the danger choice's time line becomes now (CM 6.3); otherwise the
danger's object is disabled in the memory (its seen, sound and hit records get enabled = false, as X 7.3's
`enable_memory_object(obj, false)`), so the memory stops feeding dangers and enemies from it (CM 4) (**derived**).
In every case with a record: look at the record's position, flags (1, 0).

### 4.8 Grenade: take cover (51)

**Start** [G-19]: engine start, sounds stopped; `cover_reached` and `looked_around` stored false; no desired direction;
path type level (1); detail path line (0); movement run (1).

**Run** [G-19], while there is a chosen danger:

1. With no cover, the stay request; otherwise going to its cover.
2. The item request and a **flight mental state** *m*:
   - no item in the active slot: idle with nothing; *m* = panic (2);
   - the item in the active slot is a weapon that can be strapped and is the stalker's best weapon (same object
     id): action 9 (`strap`) on it with queue −1, −1 and intervals 300, 300; *m* = panic (2) when it is already
     strapped (the strapped mark of `docs/behavior/weapon-attachment.md`, as SW reads it), else danger (0);
   - otherwise: idle with nothing; *m* = danger (0).
3. When `path_completed()` holds: `cover_reached` is stored true.
4. Otherwise: body standing (1); when the remaining path is at least 2 m (4.1's test): mental state *m*, sight type 1
   (path direction); else mental state danger (0), sight type 5 (cover); flags (1, 1).

### 4.9 Grenade: wait for the explosion (52)

**Start** [G-20]: engine start, sounds stopped; no desired direction; path type level (1); detail path line (0);
movement stand (2); mental state danger (0); body crouch (0); idle with the weapon (the best weapon when alive).

**Run** [G-20], while there is a chosen danger: sight type 8 (cover look-over) while the two head angles of 4.2 differ
by less than 10⁻⁵, else type 5 (cover); flags (1, 0). It ends when `grenade_exploded` becomes true (2.5).

### 4.10 Grenade: search (55), and the by-sound action

**Start** [G-21]: engine start, sounds stopped; no desired direction; path type level (1); detail path line (0); the
stay request; body standing (1); movement stand (2); mental state danger (0); sight type 0 (current direction),
flags (0, 0); idle with nothing. **Run**: nothing [G-21]. So after a grenade the stalker stands where it is, hands
empty, until the danger goes (**derived**).

## 5. Covers and danger locations (static)

### 5.1 The four searches

Each stalker has its own cover evaluators; the danger actions use four of them [G-24]:

| Search | Used by | Parameters given |
|---|---|---|
| **danger-cover** | 3.1, 4.3 | the danger position, minimum 10, maximum 170, a third value 10 |
| **far** | 4.4 | the danger position, 10, 170, 10 |
| **safe** (X 9's safe-cover evaluator) | 4.6 | the danger position (**believed**: the copy given), minimum 10, maximum `eye_range`, 0 |
| **search-evaluator** | 4.7 | two positions and 10 (4.7) |

[G-8, G-14b, G-16, G-17]. How each evaluator values a cover point (its use of the parameters, the level graph's cover
values) is the cover search's own (X 9, CH-18) and **unestablished** here, except for the danger-cover evaluator's
outline: a cover whose distance to the danger position lies outside the limits it keeps is skipped, and the value is
a cover value of the cover's level vertex in the direction of the danger (**believed**, from the angle computed
between the two positions; plus 10 when a further test of the vertex holds, **unestablished** which), divided by the
weight *w* of 5.2; the smallest value wins [G-25]. Of equal values the one whose cover point record lies at the
lower memory address wins, whatever the order they are valued in [G-25b]. Each record is allocated on its own when
the points are made in vertex order (LG 2.4) [G-25b]; that a lower vertex number gives a lower address is
**believed** (allocation order), and which of two equal values wins is otherwise **unestablished**.

### 5.2 The common search

A search around a centre point with a radius, for a stalker and its coordinator, with two flags (**enemy test**,
**reserve**) [G-25]:

1. When the evaluator's previous result may be reused (X 9), it is returned.
2. Otherwise every cover point the cover point query (LG 4.3) gives for the centre and radius, taken in the query's
   order [G-25b], that lies within the radius of the centre, whose height differs from the centre's by at most 3 m,
   that is accessible to the stalker's restrictions (CH-9), and that passes the **reservation test**, is valued; the previous result is valued first when it lies within 3 × radius of the centre [G-25]. The
   accessibility test is **believed** (the evaluator's restriction test, CH-9).
3. Before valuing a cover the weight *w* is computed (below) [G-25]. Only the danger-cover search gives *w* to its
   evaluator, which skips a cover with |*w*| < 10⁻⁷ (and divides by *w*, 5.1); the far, safe and search-evaluator
   searches compute *w* but neither skip a cover for it nor give it to their evaluators, which value such a cover
   [G-25, G-25c].
4. With the reserve flag, the stalker's cover becomes the result (none when nothing was found), and every other
   member whose cover lies within 5 m of the result loses its cover [G-25].

The **reservation test** fails for a cover point *c* when another member (another object id) has a cover within 5 m
of *c* and that member's squared distance to its own cover is at most the stalker's squared distance to *c* plus 2;
with the enemy test on, it also fails when *c* is within 3 m of a position in the coordinator's enemy list (CM 5.4,
**believed**: the list read) [G-25].

The **weight** *w* starts at 1. For each danger location *L* of the coordinator (5.3) that is still active (now ≤
*L*'s start + its interval) and whose member mask has the stalker's bit (CM 2.2), and whose position is close to the
cover (the distance plus 1 is at most *L*'s radius), *w* ← *w* × (now − start) / interval, both taken as unsigned
32-bit numbers converted to floating point [G-25]. So a cover near a fresh location (weight near 0) is skipped or
valued very badly by the danger-cover search, and the penalty fades linearly over the interval; the other three
searches are not affected by it (**derived**).

### 5.3 Danger locations

The coordinator keeps a list of **danger locations**, each with a position, a start time, an interval, a radius and
a member mask; adding one that equals a listed one (an equality test of the two locations; **believed**: the same
object or cover) keeps the listed entry, whose start becomes the new one's and whose interval and radius become the
larger of the two [G-26]. They are added:

| Location | Added when | Position | Interval | Radius | Mask |
|---|---|---|---|---|---|
| cover | the search action of an unknown danger runs with a cover (2.3) | the cover's | 120,000 ms | 5 m | all |
| object | a stalker's item choice is offered an explosive that is an inventory item (CM 6.2, 7) | the object's (**believed**: as it moves) | 60,000,000 ms | 10 m | all |
| object | the same explosive has a thrower and is newly registered with the coordinator (5.4) | the explosive's | its explosion time − now + 1,000 ms when the explosion time is later than now, else 1,000 ms | 10 m | all |

[G-11, G-26]. The coordinator's react-on-danger and kill-enemy actions empty the list when they start (6.2).
Whether locations are removed otherwise (for example when their object is destroyed) is **unestablished**.

### 5.4 Registered explosives

When an offered explosive has a thrower (CM 6.2's grenade danger), it is registered with the coordinator before the
grenade danger is added, unless the coordinator already lists it or its object id is in the coordinator's list of
handled explosive ids: its id joins that list (so each explosive is registered once), a record (explosive, no member,
now) is added, and the third location of 5.3 [G-26]. Section 6.2 hands these records to members.

## 6. The coordinator (static)

### 6.1 Its planner

The coordinator has a planner of its own, with properties [G-27]:

| Property | Evaluator |
|---|---|
| 0 | constant false |
| 1 | some member has a chosen item (CM 7) |
| 2 | some member has a chosen enemy (CM 5) |
| 3 | some member has a chosen danger (CM 6.4) |

and actions: 0 **no orders** (0, 1, 2, 3 false → 0 true); 1 **gather items** (1 true, 2, 3 false → 1 false); 2 **kill
enemy** (2 true → 2 false); 3 **react on danger** (2 false, 3 true → 3 false). Its goal is 0 = true [G-27]. So while a
member has a danger and none has an enemy, it runs react on danger (**derived**). When the coordinator's planner is
updated is CH-18's (**unestablished** here); kill enemy's own work beyond 6.2 is CH-18's.

### 6.2 React on danger

**Start** (also kill enemy's start): the danger locations (5.3) are emptied [G-28]. **Each run** (also each run of
kill enemy, after its own work) [G-28]:

1. **Grenade alarms.** Passes over the members without a pending grenade alarm are repeated until a pass hands
   nothing. In a pass each such member goes through the registered explosive records (5.4) in order, keeping the
   smallest squared distance *b* found so far (the largest float at first); a record whose explosive it sees now
   (CM) at squared distance *e* < *b* is taken (*b* ← *e*) when no member holds it, or when its holder's squared
   distance to it is greater than *b* before the update; the last record taken is handed to the member. Then every
   handed record becomes its member's pending alarm (the explosive, its object, the record's time) and leaves the
   list.
2. **Reports.** The same with the coordinator's list of reported objects (**believed** corpses of killed enemies;
   what fills the list is CH-18's): each handed one becomes its member's pending report with the record's time.

### 6.3 The member's alarm and report steps

At each update of the stalker's danger planner (2.2) or combat planner [G-29]:

- **Grenade alarm**: when an alarm is pending and now ≥ its time: when its explosive is a thrown explosive (a
  grenade) and the coordinator has more than one member, the thrower (by the explosive's thrower id) is looked up;
  when the stalker counts the thrower as an enemy (Q 4), the sound kind `sound_grenade_alarm` (16) is played;
  otherwise, when the explosive is less than 5 m from the stalker, `sound_friendly_grenade_alarm` (17). The alarm is
  then cleared.
- **Report**: when a report is pending and now ≥ its time + 2,000 ms: when the coordinator has more than one member,
  the sound kind `sound_tolls` (15) is played; the report is cleared.

How the sound kinds are played is CH-25's [G-29].

## 7. The script evaluator `xr_danger` (measured)

### 7.1 Who has it

The generic schemes of every script-bound stalker include `xr_danger` (`xr_logic.enable_generic_schemes` binds it
once), which replaces the root's `danger` evaluator (SP 4.2) [G-30, G-31]. At each switch of the stalker's scheme
(`reset_generic_schemes_on_scheme_switch`) its settings are reset from the new active section [G-31]:

- the danger section is the value of `danger` in the active section (none when the scheme is none or the key is
  absent);
- `ignore_types`: the names in its `ignore_types` (split into words of letters, digits, `_` and `\`), none without a
  section or key;
- each `ignore_distance*` key, squared, defaulting to `ignore_distance` 150, `_grenade` 15, `_corpse` 10, `_hit` 150,
  `_sound` 50 (squared: 22,500; 225; 100; 22,500; 2,500);
- each `danger_inertion_time_*` key, defaulting to `_grenade` 20,000, `_corpse` 10,000, `_hit` 60,000, `_sound`
  15,000, `_ricochet` 30,000 (milliseconds).

### 7.2 The evaluation

The evaluator keeps a **danger time** (none at first). At each evaluation, in order [G-30]:

1. No chosen danger: danger time ← none; false.
2. The **danger object** is the danger's dependent object, else its object. When it exists and its section is
   `m_car`: false.
3. When the danger object is the player and the type is `attack_sound` (1) or `bullet_ricochet` (0): when the stalker
   has no chosen enemy and its relation to the player is not `enemy`: false.
4. By type: `grenade` with `grenade` ignored, `entity_corpse` with `corpse` ignored, `entity_attacked` or `attacked`
   with `hit` ignored, `enemy_sound`, `attack_sound` or `entity_death` with `sound` ignored: false. (`bullet_ricochet`
   is never ignored by type.)
5. The stalker's script storage field `enemy` becomes the danger's object. When that is not nil, the stalker has a
   `combat_ignore` override, an active scheme, and the override's condition list picks a section: false.
6. When a danger time is kept: danger time ← the danger's time; with *p* = now − danger time, the result is whether
   *p* is below the type's inertion time (grenade, corpse, hit for types 2 and 5, sound for types 1, 3, 7, ricochet
   for 0); returned here.
7. With *d*² the squared distance from the danger position to the stalker: false when *d*² ≥ `ignore_distance`, or
   by type when *d*² ≥ the type's squared distance (grenade, corpse, hit for 2 and 5, sound for 1, 3, 7).
8. False when the danger position is inside a danger territory (7.3), or restricted for the stalker by its job's
   info restrictions (`xr_gulag.is_info_restricted`), or the stalker is heavily wounded or psy-wounded (`xr_wounded`).
9. When the active scheme is `camper`: for a `grenade` danger, danger time ← the danger's time and true; otherwise
   false. Any other scheme: danger time ← the danger's time; true.

So once the evaluator has said true, it keeps saying true (skipping steps 7 – 9) until the chosen danger is older
than its type's inertion time or step 1 – 5 says false; the distance and the other tests of steps 7 – 9 apply only to
the first true (**derived**). **Disputed in review:** "only to the first true" is incomplete: the danger time is
cleared only by step 1 (no chosen danger); a false from steps 2 – 5, or from step 6 once the inertion time has passed
(step 6 has already set the danger time to the danger's time), keeps it, so every later evaluation with a chosen
danger still goes to step 6 and skips steps 7 – 9. Steps 7 – 9 apply only to the first evaluation that reaches step 7
after an evaluation with no chosen danger (or after the binding). The scripts' fallback for a missing settings table (the defaults, distances not
squared) is never reached: the table exists from the binding on (**derived**); that the reset has run before the
first evaluation is **believed** (the first scheme activation runs it) [G-31].

### 7.3 Danger territories (`sr_danger`)

A space restrictor given the scheme `sr_danger` makes, while the scheme is active, a **danger territory** of its
zone; a danger whose position is inside any territory's zone (`inside`) is ignored by 7.2 step 8 [G-32].

## 8. Anomalies (static)

No danger type concerns anomalies (the eight types of the conventions, CM 6.2's sources), and no routine of the danger
planner, its inner planners, actions or evaluators refers to zones or anomalies [G-34]. A stalker's reaction to
anomalies is the root's anomaly planner (SP 2.3), which the scripts switch off (SP 4.2); the danger planner itself
requires anomaly = false (SP 1.3). The only explosive-related places a group avoids are the danger locations of 5.3.

## 9. Worked example: a shot heard at a campfire

A novice at a campfire of the beginners' village (SP 8), not fighting, hears a shot from a stalker it counts as an
enemy; its memory chooses an `attack_sound` danger (CM 6.2), 40 m away, and no danger section is set (defaults, 7.1).

1. `xr_danger` (7.2): not the player, type 1 not ignored, no `combat_ignore`; first true: *d*² = 1,600 < 22,500 and
   < 2,500; no territory; the root's danger is true and the danger planner runs (SP 1.3) (**derived**).
2. Type 1 → danger in a direction (2.4): take cover (4.3) with a danger cover 10 – 170 m from the danger, within 10 m
   (else 30 m) of the novice, walking or running by the parity draw, weapon handled by action 11 with the distance
   rule at 40 m (SW 4.1: the far keys for a rifle).
3. In cover: look out (4.4) for its ray test; hold position (4.5) for 5 – 10 s; detour (4.6) to a safe cover; search
   (4.7) near the danger position; at the end the shooter is disabled in its memory, so no new dangers come from it.
4. While `xr_danger` keeps true for 15,000 ms after the danger's time (7.2 step 6, sound inertion), a newer danger of
   the same kind keeps it going (**derived**).

## 10. Unestablished and believed

- How the danger-cover, far, safe and search evaluators value covers in detail, the third parameter of the
  danger-cover and far evaluators, the vertex test adding 10 (5.1), and the parameters of the search evaluator (4.7).
- Which of two equal danger-cover values wins beyond the lower record address, and whether a lower vertex number
  gives a lower address (5.1).
- The geometry the view ray hits (query type 2, 4.4).
- When a member's detour mark is cleared (4.6); what fills the coordinator's reports and ignored explosives (6.2, 5.4);
  when the coordinator's planner is updated (6.1); whether danger locations are removed before their interval ends
  (5.3).
- That the two head angles of 4.2 and 4.9 are the head's current and target heading; that the enemy list of the
  reservation test is the coordinator's enemies (5.2); the sound stopping and resetting (SP's belief).
- Everything here is static or read from the scripts and data: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: the winning copies of `config\` (all `.ltx` files), `scripts\` (`xr_danger`, `xr_logic`, `sr_danger`,
  `utils`, `_g`, `modules`, `lua_help`) and the custom data of `spawns\all.spawn`, as extracted for the approved
  `pda-scope`; the approved specifications listed above.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless read-only Ghidra decompilation and instruction
  listing made for earlier approved specifications, run-time type information, initial values and the import table
  read from the file): the danger planner and its inner planners, their evaluators and actions, the stalker's cover
  evaluators and the common cover search (with the order it values cover points in, the danger-cover evaluator's
  ties and which searches pass the weight to their evaluators), the coordinator's planner, danger locations and alarms. No debugging or
  execution; the game was not run.
- Checks: `checks/stalker-danger/run_all.py`, `checks/stalker-danger/r1867.py` and `checks/stalker-danger/fix1953.py` (with `x.py` beside them and the `stalker-planner`, `creature-hearing`,
  `creature-vision`, `game-object-basics`, `characters-scope` and `pda-scope` helpers), run with `python3 -I`; all
  pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Section 1 counts only `config\` and the custom data of `spawns\all.spawn`: six shipped scripts (`gulag_agroprom`,
  `gulag_agroprom_underground`, `gulag_dark_valley`, `gulag_deadcity`, `gulag_pripyat`, `gulag_radar`) build job
  logic sections as text that also set `danger`, `ignore_distance*`, `danger_inertion_time*` and the other keys of
  section 1 (152 such lines); which keys and values they set, and for which jobs, is not given.
- The belief of 5.1 that a lower vertex number gives a lower record address rests on allocation order alone; the
  previous level's records are freed just before the new ones are made (LG 2.4), and whether the freed space is
  reused in an order that keeps vertex order is not examined.
