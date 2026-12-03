# Stalker combat

Behaviour specification CH-18 (`stalker-combat`) of `docs/behavior/characters-scope.md` (cited as `scope`; its
sections 2.4 and 5, with its "Gaps found in review", none of which concerns this part) for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): how a stalker fights the enemy its memory has chosen. It covers the engine's combat
planner (the inner planner `action_combat_planner` of the stalker's root) with its evaluators, its actions (attack,
taking cover, looking out, holding position, detouring, searching, retreating, the sudden attack, hiding from a
grenade, the post-combat wait, the critical-hit pause, taking an item to kill with) and its inner planner for killing
wounded enemies; the stalker's **combat cover** and the cover searches the actions make; the group rating that decides
**panic**, with the key `panic_threshold`; the combat part of the group coordinator (the combat set, its update, the
distribution of the group's enemies, the wounded enemies); the scripted combat types (`xr_combat`,
`xr_combat_zombied`, `xr_combat_camper`, `xr_combat_monolith`, `xr_combat_ignore`) and their keys; and the ten keys
`scope` 8 gives CH-18 (`panic_threshold` and the nine `selector_*` keys). Which enemy is chosen is CH-15's
(`creature-memory`); firing, aiming and reloading are CH-20's (`stalker-weapons`).

Builds on (not repeated; cited by name and section):

- `docs/behavior/stalker-planner.md` (**SP**): the root and its action `action_combat_planner` (58) with its
  preconditions alive, no anomaly, enemy and effect enemy = false (1.3); the root's `enemy` rule (1.2); an inner
  planner's set-up (2.1, S6); what every engine action does at its start (3.1, called **the engine start** below);
  the random sequences (3.4.1: the shared sequence *s*); the dying-fire flag and the combat mark (3.2); the scripts'
  preconditions on the combat planner (4.3); the think step (5.2); the planner's part of a save and its load mark
  (6).
- `docs/behavior/stalker-danger.md` (**SD**): the danger planner's start, update and finish (2.2, whose update the
  combat planner shares), the **sounds stopped** at a start and reset at the **common finish** (2.2), **going to a
  cover** and the stay request (conventions, SP 3.4), the view ray (4.4), the cover searches and their evaluators
  (5.1: danger-cover, far, safe), the common search with its enemy test and reservation (5.2), danger locations (5.3),
  the coordinator's planner and its kill-enemy action (6.1, 6.2), the member's alarm and report steps (6.3), the
  coordinator's per-member cover and detour mark (conventions), the look-out draw (4.4: an action's own sequence).
- `docs/behavior/creature-memory.md` (**CM**): the chosen enemy (5.3, `best_enemy`), the last enemy time and last
  enemy (5.3), the see check (5.3 step 2), the enemy candidates and their test (5.1), `wounded` stalkers (5.2), the
  records and their squad mask (3.1), a record's object place, **seen now** (conventions), the coordinator, its
  combat set and enemy list (5.4), the danger choice and its time line (6.3, 6.4).
- `docs/behavior/stalker-weapons.md` (**SW**): the item handler's goal (2.2: action numbers 6 `fire1`, 8 `idle`, 11,
  13 and their goal properties), the queue and interval by distance (4.1, called **the distance rule** below), the
  line-of-fire test and its enemy and non-enemy marks (4.3), ready to kill and its second form (8), the throw target
  (5).
- `docs/behavior/script-api-inventory.md` (**SI**) 8.4: the best weapon (brought up to date), the weapon to take, the
  ammunition to take.
- `docs/behavior/evaluation-functions.md` (**EF**): function 66 (5.4, 8.2, 8.3).
- `docs/behavior/script-api-action-planner.md` (**W**): world properties, evaluators, actions, weights (5), the
  stored set, a planner's update (6.3), planning (7.3), an action that is a planner (8).
- `docs/behavior/script-api-movement-sight-and-memory.md` (**X**): the movement targets and their values (3: path
  type level 1; detail path line 0; body crouch 0, standing 1; movement walk 0, run 1, stand 2; mental state danger 0,
  free 1, panic 2; the desired direction and position), `path_completed()` (4.1), the sight request (6.1: type,
  flags *A*, *B*, *C*, vector, object) and the sight types (6.3), `enable_memory_object` (7.3), `set_enemy_callback`
  (8.1).
- `docs/behavior/stalker-movement.md` (**SMV**): the sight types (6.2), the remaining-path length (SD 4.1), the
  flag of `action_kill_if_player_on_the_path` (3.1).
- `docs/behavior/character-paths.md` (**CP**): accessibility under a creature's restrictions (3), a deferred path
  search.
- `docs/behavior/script-api-relations-community-and-ranking.md` (**Q**) 4: a stalker **counts as an enemy** an
  object of relation 2 or 3.
- `docs/behavior/environment-hits.md` (**EH**) 2: the hit event and its fields.
- `docs/behavior/player-state.md` 3.3: slot 1 (pistol).
- `docs/behavior/script-api-level.md` (**N**) 3.4: `level.cover_in_direction`, its heading and interpolation of a
  vertex's four cover values (with its review note on precision).
- `docs/behavior/level-graph.md` (**LG**): the file read in place (1.1), the vertex record (1.2), the step test in a
  direction (3.4).
- `docs/behavior/offline-simulation.md` (**OS**) 3: the `level.ai` header and its level identifier.
- `docs/behavior/particle-collision.md` (**PC**) 3.1, 3.2: the engine's ray query with a mask, and the static mesh.
- `docs/behavior/creature-vision.md` (**CV**) 6: `make_object_visible_somewhen` (with its review note).
- SP 3.4.1's second sequence: the core library's sequence *t* (draws 0 … 32,767).
- The parts of `scope` 2 cited by part: hits, critical wounds and death (CH-21), sounds (CH-25), monster behaviour
  (CH-22), character descriptions (CH-1).

Conventions:

- **Stalker**: an object of class id `AI_STL_S` (`scope`). Properties and actions are named by their `stalker_ids`
  constants (`scripts\lua_help.script`), prefixes dropped where unambiguous; ids that `stalker_ids` does not name are
  given by number with a descriptive name in quotes [C-2]:

  | Property | Id | Property | Id | Action | Id | Action | Id |
  |---|---|---|---|---|---|---|---|
  | `enemy` | 7 | `see_enemy` | 15 | `get_item_to_kill` | 12 | "hide from grenade" | 27 |
  | `item_to_kill` | 9 | "enemy sees me" | 16 | `make_item_killing` | 14 | `sudden_attack` | 28 |
  | `found_item_to_kill` | 10 | `panic` | 17 | `get_ready_to_kill` | 17 | `kill_enemy_if_not_visible` | 29 |
  | `item_can_kill` | 11 | `in_cover` | 18 | "get ready to detour" | 18 | `reach_wounded_enemy` | 30 |
  | `found_ammo` | 12 | `looked_out` | 19 | `kill_enemy` | 19 | "aim at wounded" | 31 |
  | `ready_to_kill` | 13 | `position_holded` | 20 | `retreat_from_enemy` | 20 | `prepare_wounded_enemy` | 32 |
  | `ready_to_detour` | 14 | `enemy_detoured` | 21 | `take_cover` | 21 | `kill_wounded_enemy` | 33 |
  | `use_suddenness` | 22 | `pure_enemy` | 23 | `look_out` | 22 | `post_combat_wait` | 34 |
  | "enemy wounded" | 25 | "enemy reached" | 26 | `hold_position` | 23 | `kill_if_player_on_the_path` | 35 |
  | "prepared" | 27 | "player on the path" | 28 | `detour_enemy` | 25 | `critically_wounded` | 36 |
  | `critically_wounded` | 29 | `enemy_critically_wounded` | 30 | `search_enemy` | 26 | `kill_if_enemy_critically_wounded` | 37 |
  | "aimed" | 31 | "pause after kill" | 32 | "pause after kill" | 38 | `action_combat_planner` | 58 |
  | "killing wounded" | 33 | `danger_grenade` (as "grenade to explode") | 36 | | | | |

- **The enemy** is the stalker's chosen enemy (CM 5.3); **the record** of the enemy is the newest of the stalker's
  seen, sound and hit records of it by level time (CM 3; SD 4.6's lookup), and **the record position** its object
  place's position. **Now** is the clock in milliseconds. A **stored** property is one an evaluator reads from a
  stored set (W); which set is given with each.
- **Combat members** are the members of the stalker's coordinator that are in its combat set (CM 5.4, section 8.1);
  **the coordinator has more than one member** counts all its members.
- **Talking**: the stalker's sound player has a sound being played (**believed**, from the list it counts, CH-25).
  "**No combat member is talking**" is that test for every combat member [C-30].
- An action's **duration** is SD's (conventions): 0 unless stated, so "the duration has passed" holds from the start.
- Movement targets are X 3's values; "look at *p*" is a sight request of type 3 (position) with vector *p*; sight
  flags are given as (*A*, *B*) or (*A*, *B*, *C*).
- Arithmetic is single precision (f32) unless stated. Each statement is **static** (from static analysis of the
  shipped `bin\xrGame.dll`, 6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac` [C-1]), **measured** (the game
  data and the shipped scripts' text), **derived** (a consequence of stated rules), **believed** (with the reason) or
  **unestablished**. No binary was run. What a shipped script does is measured from its text; that it runs as read is
  believed.

**Checks.** Every claim carries a tag [C-*n*]: an assertion of `checks/stalker-combat/run_all.py` in the dirty
workspace (`python3 -I run_all.py`), reading the full read-only decompilation and instruction listing of the game
library made for earlier specifications, its run-time type information and initial values, the engine
executable's ray query decompiled for `particle-collision`, the core library's memory allocator decompiled from
`bin\xrCore.dll` (856,064 bytes, MD5 `eab71f90f01575eca3500e623873e57c`), the shipped binaries' strings, the headers of
the 18 levels' `level.ai`, and the winning copies of `config\`, `scripts\` and `spawns\all.spawn`. All pass. Statements cited from an approved specification carry its
checks.

## 1. Data (measured)

### 1.1 The `selector_*` keys

The nine keys `selector_approach`, `selector_attack`, `selector_cover`, `selector_free_hunting`, `selector_getaway`,
`selector_hear_sound`, `selector_reload`, `selector_retreat` and `selector_walk_around` appear in 12 files of
`config\creatures\` (`m_army`, `m_bandit`, `m_bloodsucker`, `m_burer`, `m_cat`, `m_chimera`, `m_controller`, `m_dog_`,
`m_flesh`, `m_fraction`, `m_giant`, `m_person`), 83 lines in all, each a list of numbers [C-3]. No shipped binary of
`bin\` and no shipped script contains the text `selector_`: nothing reads them, and they change nothing [C-3].

### 1.2 `panic_threshold`

- **The section key.** A stalker reads `panic_threshold` from its section, as a number, at its reload (SP 1.1), in
  the part of the reload common to creatures; the key is read without a presence test, so a section without it is an
  error of reading the configuration [C-4]. A stalker keeps it as its **panic threshold**. In the shipped data
  `[stalker]` (`config\creatures\m_stalker.ltx`) has 0.0, `[stalker_zombied]` and `[stalker_monolith]` 0 [C-5].
  What monsters do with theirs is CH-22's.
- **The character's value.** When a stalker comes online, its specific character's `panic_threshold` (CH-1: the
  character description's element of that name, 0 when absent) replaces the panic threshold when its absolute value is
  at least 10⁻⁷ [C-4]. In the character descriptions the game reads (the files listed in `system.ltx`, CH-1) the
  element is given to 20 specific characters, all with 0.0 [C-87]; the misspelt element `panic_treshold` appears 7
  times (value 0) and is read by nothing [C-5]. `config\gameplay\` also holds 11 occurrences in two files that are
  not listed and so not read: 10 times 0.0 in `character_desc_aes2.xml` and once 0.1 in `character_desc_dolg.xml`
  [C-87]. So every shipped stalker has the threshold 0 (**derived**).
- **Scripts.** `set_custom_panic_threshold(v)` and `set_default_panic_threshold()` act only on monsters: on a
  stalker the object's monster view is none and the call does nothing [C-6]. The shipped `mob_panic` calls them for
  monsters (CH-22) [C-6].

The threshold is used by the group rating (section 4).

### 1.3 The keys of the scripted combat

Read by the scripts of section 9 [C-7]: `on_combat` (in a logic section: the name of a combat section),
`combat_type` (a condition list picking a combat type, in a combat section or as an override of the active section),
`combat_ignore` (in a logic section: the name of a combat-ignore section), `combat_ignore_cond` (an override: a
condition list) and `combat_ignore_keep_when_attacked` (an override: a flag). Lines of the form `key = value`
(comments after `;` removed) [C-7]:

| Key | `.ltx` files of `config\` (in 78 files) | custom data of `spawns\all.spawn` records |
|---|---|---|
| `on_combat` | 64 | 14 |
| `combat_type` | 2 (`monolith`, `camper`) | 15 (`monolith` 11, `nil` 4) |
| `combat_ignore` | 317 | 110 |
| `combat_ignore_cond` | 442 | 134 |
| `combat_ignore_keep_when_attacked` | 8 | 0 |

The scripts `gulag_dark_valley` and `gulag_radar` also build logic text that names `on_combat` or `combat_type`
(23 lines) [C-7]; which keys and values they set is not given here.

## 2. The combat planner (static)

### 2.1 Parts

When the root adds `action_combat_planner` (SP 1.3), the planner is set up as SP 2.1 says. Building it stores, in its
own stored set, `in_cover`, `looked_out`, `position_holded`, `enemy_detoured` false, `use_suddenness` true,
property 24 (`use_crouch_to_look_out`) true, 33 and 29 false; then it adds its evaluators and
actions and registers a **cover-change callback** with the stalker (2.4) [C-8].

Evaluators, in order (rules in section 3) [C-9]:

| Property | Evaluator |
|---|---|
| `pure_enemy` (23) | the enemy rule without delay (3.1) |
| `enemy` (7) | the enemy rule with 3,000 ms (3.1) |
| `see_enemy` (15), "enemy sees me" (16) | 3.2 |
| `item_to_kill` (9), `item_can_kill` (11), `found_item_to_kill` (10), `found_ammo` (12) | 3.3 |
| `ready_to_kill` (13), `ready_to_detour` (14) | 3.3 |
| `panic` (17) | section 4 |
| `danger_grenade` (36, "grenade to explode") | 3.4 |
| "enemy wounded" (25), "player on the path" (28), `enemy_critically_wounded` (30) | 3.4 |
| `in_cover` (18), `looked_out` (19), `position_holded` (20), `enemy_detoured` (21), `use_suddenness` (22) | stored, the combat planner's own set |
| `critically_wounded` (29), "killing wounded" (33) | stored, **the root's** set (3.5) |

Actions (precondition and effect values written as `id` = true or false; all weights 1 except where stated) [C-10,
C-11]:

| Action | Preconditions | Effects |
|---|---|---|
| `get_item_to_kill` (12) | 29 f, 10 t, 9 f | 9 t, 11 t |
| `make_item_killing` (14) | 29 f, 12 t, 11 f | 11 t |
| `retreat_from_enemy` (20), weight 100 | none | 23 f |
| `get_ready_to_kill` (17) | 29 f, 36 f, 22 f, 9 t, 11 t, 13 f, 25 f, 28 f | 13 t, 18 f, 19 f, 20 f, 21 f |
| "get ready to detour" (18) | 29 f, 36 f, 22 f, 9 t, 11 t, 14 f, 25 f, 28 f | 14 t |
| `kill_enemy` (19) | 29 f, 36 f, 22 f, 13 t, 15 t, 18 t, 17 f, 25 f | 23 f, 19 f, 20 f, 21 f |
| `take_cover` (21) | 29 f, 36 f, 22 f, 9 t, 11 t, 13 t, 18 f, 25 f, 28 f | 18 t, 19 f, 20 f, 21 f |
| `look_out` (22) | 29 f, 36 f, 22 f, 13 t, 18 t, 19 f, 15 f, 25 f, 28 f | 19 t |
| `hold_position` (23) | 29 f, 36 f, 22 f, 13 t, 18 t, 19 t, 15 f, 20 f, 25 f, 28 f | 18 f, 20 t |
| `detour_enemy` (25) | 29 f, 36 f, 22 f, 13 t, 14 t, 18 f, 21 f, 15 f, 19 t, 20 t, 17 f, 25 f, 28 f | 21 t |
| `search_enemy` (26) | 29 f, 36 f, 22 f, 13 t, 15 f, 18 f, 19 t, 20 t, 21 t, 17 f, 25 f, 28 f | 23 f |
| `kill_enemy_if_not_visible` (29) | 29 f, 36 f, 22 f, 13 t, 15 t, 16 f, 17 f, 25 f | 23 f |
| `kill_if_enemy_critically_wounded` (37) | 29 f, 36 f, 22 f, 13 t, 15 t, 30 t, 17 f, 25 f | 23 f |
| `post_combat_wait` (34) | 29 f, 36 f, 23 f, 7 t | 7 f |
| "hide from grenade" (27) | 29 f, 36 t | 7 f, 18 f, 19 f, 20 f, 21 f |
| `sudden_attack` (28) | 29 f, 36 f, 22 t, 25 f | 7 f |
| `kill_if_player_on_the_path` (35) | 29 f, 22 f, 15 t, 17 f, 28 t, 25 f | 7 f, 18 f, 19 f, 20 f, 21 f |
| `kill_wounded_enemy` (33), an inner planner (section 7) | 29 f, 36 f, 25 t, 7 t | 7 f |
| `critically_wounded` (36) | 29 t, 17 f | 29 f |

Actions 17 and 18 are the same action with a **kill** or a **detour** variant; 19, 29 and 37 are the same action
(6.4) [C-10]. The planner's goal is its effect, `enemy` = false (W 8) [C-8].

### 2.2 What it plans (derived)

The search of W 7.3 finds the cheapest plan; only `retreat_from_enemy` costs more than 1. With the evaluator rules of
section 3, typical plans are:

| Situation | Plan |
|---|---|
| a grenade danger whose explosive exists (36) | hide from grenade |
| the stalker critically wounded (29, the root's) | critically wounded, until the wound ends; then as below |
| `use_suddenness` stored true | sudden attack |
| the enemy is a wounded stalker the stalker can reach (25) | kill wounded enemy |
| the player, an enemy, seen and on the stalker's path (28) | kill if player on the path |
| no chosen enemy for less than 3 s (23 false, 7 true) | post-combat wait |
| no weapon carried, a weapon or ammunition to take seen | get item to kill or make item killing, then as below |
| not ready (13 false) | get ready to kill first |
| sees the enemy, not in cover | take cover, kill enemy, post-combat wait |
| sees the enemy, the enemy does not see it | kill enemy if not visible, post-combat wait |
| sees a critically wounded enemy | kill if enemy critically wounded, post-combat wait |
| does not see the enemy | take cover, look out, hold position, (get ready to detour), detour, search, post-combat wait |
| panic (17) true, no earlier row applying | retreat, post-combat wait (kill, detour and search need 17 false) |
| no other plan reaches 23 false | retreat (weight 100), post-combat wait |

No action reaches `enemy` = false while the enemy rule holds; the chain is re-planned at each update as the evaluators
change (W 6.3) (**derived**).

### 2.3 Start, update and finish

**Start** [C-12, C-13]:

1. The start time is now and the first-execution flag is set (W).
2. Unless the planner's **load mark** is set (SP 6: set when the planner's state is read from a save; SP 6 says no
   engine routine reads it, but this start does): `in_cover`, `looked_out`, `position_holded`, `enemy_detoured`
   false, `use_suddenness` true, 33 and 29 false in its own set.
3. The stalker's coordinator cover (SD conventions) becomes none; the stalker's detail path is emptied and a deferred
   path search of it is cancelled (CP; **believed** from the fields cleared); the stalker's **combat mark** is set
   (SP 3.2); a flag of the planner that the enemy rule reads is cleared (3.1).
4. Unless the load mark is set, when the stalker has an enemy: `use_suddenness` is stored as "the enemy does not see
   the stalker now" (the enemy's own visual memory: a creature's, or the player's, CM's seen now). In every case the
   load mark is then cleared.
5. When the coordinator's combat set is not empty, `use_suddenness` is stored false.
6. When the stalker sees the enemy now, the enemy is human (a stalker or the player, CM conventions), no combat
   member is talking and the coordinator has more than one member: if `use_suddenness` is stored false, the sound
   kind `sound_alarm` (4) is played with the values 0, 0, 0, 0, −1 (**believed**: delays and a limit; CH-25).
7. The stalker joins the coordinator's combat set (CM 5.4).

**Update** [C-12]: the first-execution flag is cleared, then SD 2.2's update (the general update, then the member's
grenade alarm and report steps of SD 6.3).

**Finish** [C-12, C-14]: the current action is finished (W 8); then, when the stalker is alive (health above 0): the
danger choice's time line becomes now + 3,000 ms (CM 6.3: dangers older than it are dropped, so for 3 s after the
fight no danger is taken up, **derived**), the stalker leaves the combat set when it is in it, and the combat mark is
cleared.

### 2.4 The cover-change callback

Whenever the stalker's combat cover (section 5.3) changes to another cover point (or none), the combat planner stores
`in_cover`, `looked_out`, `position_holded` and `enemy_detoured` false in its own set [C-8, C-15]. So a stalker whose
best cover moves restarts at taking cover (**derived**).

### 2.5 `get_enemy()`

On a stalker, X 8.1's `get_enemy()` always returns nil: the fighting part it reads gives no enemy for the stalker's
class [C-61]. The enemy the combat planner fights is the chosen enemy (`best_enemy()`, CM 5.3).

## 3. The evaluators (static)

### 3.1 The enemy rule (7, 23)

True when the stalker has a chosen enemy; otherwise, when the planner flag of 2.3 step 3 is clear, true while now is
less than the last enemy time (CM 5.3) plus the delay; otherwise false [C-16]. Property 7 has the delay 3,000 ms (the
root's rule, SP 1.2), property 23 the delay 0, so `pure_enemy` is "has a chosen enemy" (the last enemy time is never
after now, **derived**) [C-16]. Nothing sets the planner flag (only the start clears it), so it never changes the rule
[C-16]. The inner planner of section 7 has its own `enemy` (7) with the delay 0 [C-16, C-47].

### 3.2 Seeing (15, 16)

- `see_enemy` (15): the stalker has an enemy and sees it now (CM conventions) [C-17].
- "enemy sees me" (16): the stalker has an enemy and the enemy sees the stalker now, by the enemy's visual memory: a
  creature's own, the player's for the player; false for any other enemy [C-17].

### 3.3 Items and readiness (9 – 14)

Each of 9 – 12 first brings the stalker's best weapon up to date (SI 8.4) [C-18]:

- `item_to_kill` (9): the stalker has a best weapon.
- `item_can_kill` (11): the best-weapon update recorded a **killing item**: the best weapon when it found one among
  the carried weapons, or, when it chose a seen weapon to take, what that weapon's readiness test returned
  (**believed**: the ammunition the stalker carries for it, or the weapon itself).
- `found_item_to_kill` (10): a weapon to take is recorded (SI 8.4 step 3 or 4).
- `found_ammo` (12): ammunition to take is recorded (SI 8.4 step 3 or 4).

`ready_to_kill` (13) is SW 8's test; `ready_to_detour` (14) is its second form (more than half the magazine) [C-18].

### 3.4 Dangers and special enemies (36, 25, 28, 30)

- "grenade to explode" (36): the chosen danger is of type 6 (`grenade`) and has a dependent object (the explosive
  still exists) [C-19].
- "enemy wounded" (25): the enemy is a stalker in the `wounded` state whose position and level vertex are accessible
  to the stalker (CP 3, radius 0.001) — CM 5.2's test [C-19].
- `enemy_critically_wounded` (30): the enemy is a stalker that is critically wounded: its critical-wound mark is set
  (CH-21) and its root's stored `critically_wounded` (29) is true; when the mark is set but 29 is not, the mark is
  cleared [C-19].
- "player on the path" (28): the stalker has an enemy, counts the player as an enemy (Q 4), sees the player now, and
  the player is **on its path**: the stalker's path is up to date (SMV) and has points ahead of its current one; going
  along the segments from the current point, the player is within 1 m of a segment (**believed**: its distance to the
  segment), segments being examined while the length summed before them is at most 2 m [C-20]. The result is kept
  and reused while the tested object is the same player, the stalker's and the player's positions are each within
  0.001 m per axis of those of the last test, and the length is the same [C-20].

### 3.5 Stored properties

`critically_wounded` (29) and "killing wounded" (33) are read from the **root's** stored set, whatever set the planner
gives them [C-21]. The root's 29 is stored true when a critical wound starts and false again by a function the wound
registers (**believed**: when its motion ends; CH-21) [C-21]. No combat precondition reads 33 [C-10]. The combat
planner's own set also receives 29 (2.3) and 33 (section 7, 6.13), which no evaluator reads; only the post-combat
wait reads 33 from the combat set (6.13) (**derived**).

## 4. The group rating and panic (static)

### 4.1 The rating

The **group rating** of a stalker, a number 0 … 4, is kept per group (the team, squad and group numbers of Q) and
renewed at most every 2,000 ms: when less than 2,000 ms have passed since its last renewal, the kept value is
returned [C-22]. Otherwise, for the stalker *S*:

1. The **members** are the group's members, in the group's order, that are alive, have a flag of the object set
   (**believed**: online and not being destroyed), lie less than 300 m from *S* (distance of the positions), and
   either are not stalkers, or are in the coordinator's combat set, or are *S* [C-22].
2. The **enemies** are *S*'s enemy candidates (the list its enemy choice keeps, CM 5.1, 5.3; **believed** the list
   read), in order [C-22].
3. The **comparison** (below) with the threshold *T* = *S*'s panic threshold (1.2): when it says the members win, the
   rating is 0; otherwise the comparison with *T* = 0: when it wins, 1; otherwise again with 0: 2; again: 3; else 4
   [C-22]. The last three comparisons are identical to the second, so the rating is 0, 1 or 4 (**derived**).
4. The time and the rating are kept [C-22].

A group's kept time and rating are both 0 when the group's record is made (the first time any part of the game needs the
group), and no other routine was found writing them (**believed**: only the rating does) [C-60]. So before now reaches
2,000 ms the rating is 0, and the first ask at or after 2,000 ms renews it (**derived**).

**The comparison** of a member list *M* (*m* entries) with an enemy list *E* (*e* entries) and a threshold *T*, with
*v*(*a*, *b*) = EF function 66 for member *a* and enemy *b* (both item parameters cleared) × 0.01 [C-23]:

- Keep a member index *i* = 0, an enemy position *p* = 0 (the first enemy) and a count *j* = 0 of enemies beaten; the
  members win when *j* ≥ *e* at the end. With *m* = 0 the result is *j* ≥ *e* at once.
- **A.** While *j* < *e* and *i* < *m*: when member *i* is none or not alive, *i* += 1 and repeat. When the enemy at
  *p* is none or not alive, *j* += 1, *p* += 1 and repeat A (with the same *i*). Otherwise let *x* = *v*(member *i*,
  enemy at *p*):
  - *x* > *T*: *j* += 1, *a* = *x*; then, while *j* < *e*: with the enemy at *p* (the position does not move): when it
    is none or not alive, *j* += 2 and *p* += 1; otherwise *a* ← *a* × *v*(member *i*, enemy at *p*); when *a* < *T*,
    *i* += 1 and go back to A; else *j* += 1.
  - *x* ≤ *T*: *a* = 1 − *x*, *i* += 1; then, while *i* < *m*: when member *i* is none or not alive, *i* += 2;
    otherwise *a* ← *a* × (1 − *v*(member *i*, enemy at *p*)); when *a* < 1 − *T*: *p* += 1, *j* += 1 and go back to
    A (with this *i*); else *i* += 1.
- At the end of any loop: the members win when *j* ≥ *e* [C-23].

So, with *T* = 0, the members lose only when every living member scores 0 against a living enemy (**derived**, with
values of function 66 never negative, **believed**); a
member that scores above the threshold counts several enemies against the same enemy position, as written
(**derived**).

### 4.2 Panic (17)

`panic` is true when the group rating is not 0 [C-24]. With the shipped thresholds (1.2: all 0) a stalker panics
only when its side's values of function 66 are all 0 against some enemy (**derived**). The same rating, read as "is 0", is what SP 1.2 and 2.3 call the group rating for the
anomaly evaluators (true with no enemy, otherwise when the rating is 0) [C-24]; its users outside the stalker
planners are monster code (**believed** CH-22's).

## 5. Common pieces (static)

### 5.1 Every action

Every action of this specification begins its start with the engine start and stops the stalker's sounds, and
finishes with SD's common finish, except where stated [C-25]. The engine start clears the root's **in-cover flag**
(SP 3.1's flag) [C-25].

### 5.2 Weapon requests

- **Aim by distance**: action 11 on the best weapon (renewed while alive; none when dead or without one) with the
  queue sizes and intervals of the distance rule for the distance from the stalker to the enemy (SW 4.1) [C-26].
- **Reload by distance**: the same with action 13 [C-26].
- **Fire when facing**: with Δ the enemy's position minus the stalker's, the heading *h* is arctan(Δx / Δz) when
  |Δz| ≥ 10⁻⁷ (less π when Δz < 0); otherwise π/2 when Δx > 0 and −π/2 when Δx ≤ 0, provided |Δx| ≥ 10⁻⁷; and 0
  when both are below 10⁻⁷. With *b* the body's current heading (SMV), each of *h* and *b* outside [−π, π] is brought
  into it (modulo 2π), and so is *h* − *b*; when |*h* − *b*| is above π/8: aim by distance; otherwise action 6
  (`fire1`) on the best weapon with the distance rule's queue and intervals [C-26].
- **Idle with nothing**: action 8 with no object, queue −1, −1, intervals 300, 300 (SD conventions) [C-32, C-41].

### 5.3 The combat cover

Each stalker keeps a **combat cover** (a cover point or none), a **value**, a **valid** mark, a **last reached** cover
and a **change request**. **Refreshing** it against a **threat point** *P* (the record position of the enemy, or a
danger position) [C-27, C-28]:

1. When valid and set: when the cover is within 3 m of *P* (squared distance below 9), or its **value now** is at least
   the kept value + 1, it is no longer valid. The value now is the danger-cover evaluator's (5.6) for this one cover:
   given *P*, minimum 3, maximum 170, third value 3, with *s* the distance from the stalker's position to *P* and the
   weight *w* of SD 5.2 for this cover, the evaluator's best after valuing it: the smaller of the value 5.6 gives it
   and 1,000 (the evaluator starts at a best of 1,000 and takes only values not above it), or 1,000 when the
   evaluator skips it; this leaves that cover (or none) as the evaluator's previous result (SD 5.2 step 1) [C-68,
   C-72]. Otherwise it stays; and when the change
   request is set and the cover is not the last reached one: the last reached becomes the cover, the request is cleared,
   and the cover becomes the result of the danger-cover search (SD 5.1, 5.2) with *P*, minimum 3, maximum 170, third
   value 3, around the stalker's position, radius 10 m, enemy test and reservation on (none when it finds nothing) —
   without the cover-change callbacks.
2. When not valid: it becomes valid; the new cover is the danger-cover search with *P*, 3, 170, 3, radius 10 m, enemy
   test and reservation on; when that finds nothing, with *P*, 10, 170, 10, radius 30 m. When the new cover differs
   from the kept one, every registered cover-change callback (2.4) is told, the cover is replaced, the last reached
   becomes none and the change request is cleared. The kept value becomes the new cover's value now (step 1), or
   the largest float with none [C-68].
3. The combat cover is the result.

The actions that reach their cover set the change request when the path is completed, the cover is valid and it is
not the last reached one (6.2, 6.4) [C-29]. A danger location that is removed (8.1) makes every member in its mask whose
combat cover (or, without one, whose position) lies within its radius (the radius included, 8.1) drop the valid mark
[C-27, C-83].

### 5.4 Being hit in cover

When a living stalker that is not critically wounded is hit by another object with a power whose absolute value is at
least 10⁻⁷ (CH-21), while it has a coordinator cover and its root's in-cover flag is set, a cover danger location (SD
5.3) is added at that cover with interval 120,000 ms, radius 3 m and every member in its mask [C-31]. So covers in
which members are hit are avoided for 2 minutes (**derived**, SD 5.2).

### 5.5 Sounds

The sounds of the actions are sound kinds of `stalker_ids` played by the stalker's sound player with five values
(**believed**: delays and limits; how they play is CH-25's) [C-30]:

- **Attack sound**: when the enemy is human and no combat member is talking: `sound_attack_no_allies` (5) when there
  are fewer than two combat members; otherwise `sound_attack_allies_single_enemy` (6) when the coordinator's enemy list
  (8.4) has fewer than two entries, else `sound_attack_allies_several_enemies` (7); values 0, 0, 6,000, 4,000, −1.
- **Panic sound**: `sound_panic_human` (13) when the enemy is human, else `sound_panic_monster` (14); values 0, 0,
  10,000, 0, −1.
- **Search sound**: when no combat member is talking: `sound_search1_with_allies` (10) with more than one combat
  member, else `sound_search1_no_allies` (11); values 0, 0, 10,000, 10,000, −1.

### 5.6 The cover evaluators

The searches of this specification and of SD 5.1 use four of the stalker's cover evaluators: **danger-cover** (5.3
here; SD 3.1, 4.3), **far** (6.5; SD 4.4), **safe** (6.7; SD 4.6) and **best** (6.9) [C-64 – C-67]. Each is given a
threat point *P*, a minimum *m*, a maximum *M* and a third value *k* (the three numbers given with each search). A
search (SD 5.2) records the distance *s* from its centre (the stalker's position in every search of this
specification) to *P*, and starts with no result and a **best** value of 1,000; the weight *w* is SD 5.2's [C-64].

**The limits.** For a cover point *c* offered by the search, with *d* = |*P* − *c*|, every evaluator skips *c* when
*d* ≤ *m* and *d* < *s*, or when *d* ≥ *M* and *d* > *s* [C-64 – C-67]. So a cover nearer to *P* than the minimum,
or farther than the maximum, is still valued when it is no nearer (no farther) than the search's centre is
(**derived**). The comparison with *m* uses the root before it is rounded to single precision [C-64].

**The weight test.** SD 5.2 step 3's test (a cover with |*w*| < 10⁻⁷ is skipped) is made by the danger-cover
evaluator only, not by the search: the far, safe and best evaluators value such a cover [C-73].
**Disputed in review:** the opening sentence's "four" evaluators: SD 5.1 also uses a fifth, the search evaluator
(SD 4.7), distinct from the best evaluator; it too neither receives nor tests *w* and values such a cover (SD 5.2
step 3).

**Danger-cover** [C-64]. A cover with |*w*| < 10⁻⁷ is skipped (the weight test). With **u** = *P* −
*c*, the value is (N 3.4's `cover_in_direction` of *c*'s level vertex in direction **u**, plus 10 when LG 3.4's step
test from *c*'s vertex in direction **u** (x and z) holds) / *w*. It is taken when it is not greater than the best,
and, when equal, only when *c* is placed no later in memory than the result (**believed**: listed no later in the
level's cover data, SD 5.1); the result becomes *c* and the best its value. With no result yet, a value equal to
the best (the starting 1,000) is not taken [C-72]. So the smallest value below 1,000 wins (**derived**). The third
value takes no part.

**Far** [C-65]. Valued only when *d* < *s* + *k*; taken when *d* is less than the best (which becomes *d*). So the
cover nearest to *P* wins, ties keeping the earlier one (**derived**). The search computes *w* but the far evaluator
neither uses nor tests it.

**Best** [C-67]. Valued only when *d* > *s* − *k*; taken when −*d* is less than the best (which becomes −*d*). So the
cover farthest from *P* wins, ties keeping the earlier one (**derived**); *w* is not used.

**Safe** [C-66]. It is also given a level vertex *V*: for the detour (6.7), the vertex of the enemy's record (its
object place, CM 3.1); for SD 4.6, **believed** the same of the danger's object record. At each new search (when
SD 5.2 step 1 does not reuse the previous result), before valuing, the **safe direction** is found:

1. The best becomes −1.
2. For *a* = 0, then *a* + π/180 (single precision) while *a* < 2π: the **windowed cover** *W*(*a*) of *V* (below);
   *a*\* is the first *a* with the greatest *W* (0 when none is greater than −1). The greatest *W* is kept apart
   from the best (starting at a −1 of its own) and never becomes it: the covers are valued against the best of −1
   that step 1 sets [C-78].
3. The safe direction **D** = (−sin *a*\*, 0, cos *a*\*), the direction whose heading in N 3.4's sense is *a*\*.

A cover *c* is then valued **D** · **v**, with **v** = *c* − *P* normalised (left as it is when |**v**|² is at most
1.1754944 × 10⁻³⁸), the sum taken z, then y, then x; it is taken when the value is at least the best (which becomes
the value). So the cover whose direction from *P* is nearest to the safe direction wins, ties going to the later one
(**derived**); *w* is not used.

The **windowed cover** *W*(*a*) of *V* [C-66], with *n*0 … *n*3 the vertex's four cover values divided by 15 (N 3.4,
LG 1.2), single precision: *a* lies in one of four segments of length π/2, each with a start value *C*, an end value
*E* and a previous value *Q* (the start of the segment before it):

| Segment | *C* | *E* | *Q* |
|---|---|---|---|
| 0 ≤ *a* < π/2 | *n*1 | *n*0 | *n*2 |
| π/2 ≤ *a* < π | *n*0 | *n*3 | *n*1 |
| π ≤ *a* < 3π/2 | *n*3 | *n*2 | *n*0 |
| 3π/2 ≤ *a* | *n*2 | *n*1 | *n*3 |

With *t* = *a* less the segment's start, *g* = 2/π, *e* = (*E* − *C*)·*g*, *q* = (*Q* − *C*)·*g*, *r* = (*n*3 −
*E*)·*g*, *b* = π/2 − *t* and *f* = (*t* + π/2) − π/2:

*W* = *b*·(*C*²/2 + *q*·*b*·(*C*/2 + *q*·*b*/6)) + ((*C*·(*e*·π²/8 + *C*·π/4) + *e*²·π³/48) +
*f*·(*E*²/2 + *r*·*f*·(*E*/2 + *r*·*f*/6))).

That is half the integral of the squared interpolated cover (N 3.4's interpolation over the segments) from *a* − π/2
to *a* + π/2, except that past the segment's end the cover is taken to run from *E* toward *n*3 at the slope *r*,
which matches the next segment only in the first (**derived**).

A vertex of −1 (a record without a level vertex) is not tested for: neither the detour (6.7) nor SD 4.6's search nor
the evaluator tests it, and the evaluator reads the cover values of "vertex −1", the 21 bytes before vertex 0 in the
`level.ai` file as it is read in place (LG 1.1, 1.2): its cover bytes 12–13 are the file's bytes 47–48, the eighth
and ninth bytes of the level identifier (OS 3) [C-79]. The four 4-bit values so read (*n*0 … *n*3 × 15), per
level (**measured**) [C-79]:

| Level | *n*0 … *n*3 | Level | *n*0 … *n*3 | Level | *n*0 … *n*3 |
|---|---|---|---|---|---|
| `l01_escape` | 12, 4, 0, 10 | `l04u_labx18` | 13, 4, 15, 11 | `l10_radar` | 5, 4, 13, 8 |
| `l02_garbage` | 11, 4, 13, 8 | `l05_bar` | 12, 4, 12, 11 | `l10u_bunker` | 15, 4, 10, 8 |
| `l03_agroprom` | 8, 4, 13, 8 | `l06_rostok` | 2, 4, 0, 11 | `l11_pripyat` | 15, 4, 11, 11 |
| `l03u_agr_underground` | 0, 4, 11, 10 | `l07_military` | 4, 4, 9, 11 | `l12_stancia` | 6, 4, 8, 8 |
| `l04_darkvalley` | 12, 4, 0, 11 | `l08_yantar` | 0, 4, 2, 11 | `l12_stancia_2` | 2, 4, 12, 9 |
| `l08u_brainlab` | 0, 4, 0, 8 | `l12u_control_monolith` | 7, 4, 15, 8 | `l12u_sarcofag` | 5, 4, 4, 9 |

The safe direction is then found from these as from any vertex's (**derived**).

## 6. The actions (static)

### 6.1 Get item to kill (12) and make item killing (14)

**Get item to kill.** Start [C-32]: look at the weapon to take (sight type 4, object, flags (1, 0, 0)); mental state
danger. Run, when a weapon to take is recorded: going to it (its level vertex, then its position as the desired
position); no desired direction; path type level, detail line; body state as it currently is (crouched stays
crouched; **believed**: the field read is the current body state); movement walk; idle with nothing. Finish: the
common finish, then the sight becomes type 1 (path direction), flags (0, 0), and the sight's own list of looks
(below) is emptied.

**Make item killing.** Start [C-32, C-62]: the sight's list of looks is emptied and gets two **looks**, each a
sight request (X 6.1) with a weight 1 and a kept time of 3,000 ms: look 0, sight type 1 (path direction), flags
(0, 0); look 1, sight type 3 (position) at the chosen enemy's own position (not its record's), flags (0, 0). Look 0
is the current one. The stalker's mental state is danger. Run, when ammunition to take is recorded: going to it as
above; body standing; movement walk; look 1's point becomes the enemy's position; idle with nothing. Finish as get
item to kill.

**Without a chosen enemy** (as in the 3 s after the last enemy that the enemy rule still counts, 3.1): the start, and
the run when ammunition to take is recorded, read the position of the chosen enemy without testing that there is
one, a read through a null object reference: a memory access fault [C-77]. Neither routine handles it, and the game
installs a handler for faults nothing else handles (its crash report); so the fault is **believed** fatal (that no
routine further out catches it is not established) [C-77].

**The looks** [C-62]. Each time the stalker's sight is updated (**believed**: at each of its updates, SMV 6.4, from
the routine that does it) the current look is chosen, then followed as the sight request:

1. When a look has been chosen since the list was filled and less than its kept time has passed since its **start
   time**, it stays.
2. Otherwise, with one look, that one. With more, a draw *r* of SP 3.4.1's core sequence *t* (0 … 32,767) gives the
   mark *r* × *S* × (1 / 32,767), single precision, *S* being the summed weights of the looks other than the current
   one; the first of those looks, in list order, at which their running sum of weights exceeds the mark becomes
   current. When none does (with two looks of weight 1: only *r* = 32,767) the current one stays.
3. A look that becomes current is started (its own start records now in a field of its own).

The start time that step 1 reads is not set by any routine of the game library: the looks are made without it and
starting a look records the time elsewhere [C-62]. Each look is a block of the engine's memory allocator (the core
library's pool, or the runtime's `malloc`), which neither clears the block nor sets that field, so it holds what the
memory held from an earlier use [C-76]: it is indeterminate, and which values it takes in the running game is
**unestablished**. Unless it holds a time less than 3,000 ms before now, step 1 never keeps a look, so the stalker
alternates between looking along its path and at the enemy at every sight update (but after a draw of 32,767),
beginning with look 1 (**derived**).

### 6.2 Get ready to kill (17) and to detour (18)

**Start** [C-33]: the stalker's current body state (**believed**, as 6.1) is kept and requested; no desired
direction; path type level, detail line; the stay request; mental state danger. The kill variant (17) also stores `in_cover`,
`looked_out`, `position_holded`, `enemy_detoured` false, and turns the see check of the enemy choice off (CM 5.3,
remembering its value). **Finish** (kill variant): the see check is restored [C-33].

**Run** [C-33], when the stalker has a best weapon and an enemy:

1. Movement run when the remaining path (SD 4.1's length) is at least 2 m, else walk; sight type 1 (path direction)
   when running, else 0 (current direction), flags (0, 0). Body standing (a second test, of a remaining length at most
   −10 m, never holds, **derived**).
2. The combat cover is refreshed against the record position (5.3). Without a cover: the root's in-cover flag is set,
   movement stand and the stay request. With one: going to it; the in-cover flag is set when the path is completed or
   the stalker is less than 1 m from the cover, else cleared.
3. Kill variant: aim by distance; detour variant: reload by distance.
4. When the path is completed, the cover is valid and not the last reached one: the change request is set.

### 6.3 Kill enemy (19), kill if not visible (29), kill if critically wounded (37)

**Start** [C-34]: no desired direction; path type level, detail line; the stay request; mental state danger; movement
stand; `looked_out`, `position_holded`, `enemy_detoured` false; the attack sound (5.5); the root's in-cover flag is set.

**Run** [C-34]: look at the enemy with sight type 9 (fire object), flags (1, 0, 0); fire when facing (5.2); when the
enemy has a record, the combat cover is refreshed against the record position.

### 6.4 Take cover (21)

**Start** [C-35]: the current body state is kept; movement walk; no desired direction; path type level, detail line;
mental state danger; `looked_out`, `position_holded`, `enemy_detoured` false. Then, when the enemy is human, no combat
member is talking, the enemy is less than 10 m away (squared distance below 100), the stalker sees it now and the
coordinator has more than one member: the sound kind `sound_backup` (8) with 0, 0, 6,000, 4,000, −1.

**Run** [C-35], when the enemy has a record:

1. Body standing (the alternative, for a remaining path of at most −10 m, never holds, **derived**).
2. The combat cover against the record position: none: the stay request and the in-cover flag set; otherwise going to
   it, the in-cover flag set when the path is completed and the stalker is less than 1 m from the cover, else cleared.
3. When the stalker **can fire** (below): fire when facing; otherwise aim by distance.
4. When the path is completed: the change request as in 6.2 step 4, and `in_cover` is stored true.
5. The sight: seen now: type 9 at the enemy, flags (1, 0, 0); otherwise look at the record position, flags (1, 0).

**Can fire** holds when the stalker has an enemy and [C-36]:

- the **reach** is at least the distance to the enemy − 2.5 and at least 2.5: with an item in the active slot, the
  reach is the largest value the line-of-fire test's rays give (SW 4.3, run at most once per frame; **believed**: how
  far each ray got); with none, max(50, distance + 1), so these tests hold (**derived**);
- the vertical distance (y) to the enemy is at most 2 m;
- the enemy is seen now and its seen record is not older than the stalker's last vision update (**believed** from
  the time compared), or its seen record is at most 10,000 ms old and the stalker's best weapon (brought up to date,
  while alive, SI 8.4; none fails the test), the weapon SW 4.1 reads, has weapon type 6 (`ef_weapon_type`, SW 4.1)
  [C-74]. The item in the active slot is read only for the reach.

### 6.5 Look out (22)

**Start** [C-37]: when at least 5,000 ms have passed since its last draw, `use_crouch_to_look_out` (24) is stored as
one draw of the action's own sequence (SD 4.4's kind: set from the performance counter when the action is made; the
draw time is 0 at first) and the draw time becomes now; no desired direction; path type level, detail line; mental
state danger; body crouch when 24 is stored true, else standing; movement walk; the stay request. Weapon: when the
stalker is ready to kill with more than half the magazine (SW 8 second form): aim by distance; otherwise reload by
distance and movement stand. Duration 1,000 ms; the in-cover flag is set.

**Run** [C-37], when the enemy has a record: look at the record position, flags (1, 0); the view ray (SD 4.4). The
view ray is the engine's ray query of PC 3.1 with mask 2: it tests only the level's static collision mesh (PC 3.2:
every triangle of `level.cform`, whatever its material), no object; its result is the distance of the nearest hit
below 10 m, 100 without one [C-63]. SD 4.4's look-out casts the same ray (this settles SD 4.4's open point). Result
≥ 3: the stay request and `looked_out` stored true. Otherwise a **plain search** with the far evaluator (5.6)
given the record position, 0, 170, 10, radius 10 m around the stalker's position: SD 5.2's steps 1 and 2 without the
reservation test, the enemy test, the weight and the reservation [C-37]. A result more than 0.001 m from the stalker
in some axis, or a path not completed, is used; otherwise the plain search is made again with radius 30 m. With a
cover, going to it; without, the stay request. Then the combat cover is refreshed against the record position.

### 6.6 Hold position (23)

**Start** [C-38]: no desired direction; path type level, detail line; the stay request; mental state danger; body
crouch when 24 is stored true, else standing; movement stand; aim by distance; duration 1,000 ms + ⌊*s* × 2,000 / 2³²⌋
after one draw of the shared sequence (SP 3.4.1); the in-cover flag is set. <!-- spec-lint: constant -->

**Run** [C-38], when the enemy has a record:

1. The view ray; result below 3: `looked_out` stored false.
2. Look at the record position, flags (1, 0).
3. When the duration has passed: unless the group is mostly detouring (SD 4.5) and the stalker can fire (6.4),
   `position_holded` is stored true and `in_cover` false.
4. When some member has its detour mark set: when the stalker can fire, the sound kind `sound_need_backup` (18) with
   3,000, 3,000, 10,000, 10,000, −1 and fire when facing; otherwise aim by distance. When none has: aim by distance.
5. The combat cover is refreshed against the record position.

### 6.7 Detour (25)

**Start** [C-39]: the stalker's detour mark is set (SD conventions); no desired direction; path type level, detail
line; mental state danger; body standing; movement run; aim by distance. When the stalker has a coordinator cover, a
cover danger location (SD 5.3) is added at it with interval 120,000 ms, radius 5 m and only this member in its mask;
then its coordinator cover becomes none. When the enemy is human and the coordinator has more than one member, the
sound kind `sound_detour` (9) with 0, 0, 0, 0, −1. **Finish**: the common finish; then, when alive, the detour mark
is cleared (this settles SD 4.6's open question) [C-39].

**Run** [C-39], when the enemy has a record: when the path is completed: the safe search (5.6) with the record position,
minimum 10, maximum the stalker's `eye_range`, third value 0 and the record's vertex, around its position, radius 10 m,
then 30 m, enemy test and reservation on; going to the result, or the stay request; then, when the path is completed,
`enemy_detoured` is stored true. In every case: look at the record position, flags (1, 0).

### 6.8 Search (26)

**Start** [C-40]: no desired direction; path type level, detail line; mental state danger; body standing; movement
walk; aim by distance; the coordinator cover becomes none. The action is made with the duration 120,000 ms.

**Run** [C-40], when the enemy has a record:

1. When the path is completed: when the record's level vertex is accessible (CP 3), the destination becomes it;
   otherwise the target and desired position are requested from the record position and vertex as SP 3.4's task
   request does (the nearest accessible place). Then, when the path is still completed: the search sound (5.5), and
   when the duration has passed, the enemy is disabled in the memory (X 7.3 `enable_memory_object(enemy, false)`; SD
   4.7). The sight: type 0 (current direction), flags (1, 0).
2. Otherwise: look at the record position, flags (1, 0).

So after reaching the last known place, the stalker searches for 2 minutes from the action's start, then forgets the
enemy (**derived**).

### 6.9 Retreat (20)

**Start** [C-41]: only the engine start and the sounds stopped. **Run** [C-41], when the stalker has an enemy: movement
run, path type level, detail line, mental state panic, body standing. The **retreat search**: the best-cover search (the
best evaluator, 5.6, given the record position, minimum 0, maximum 300, third value 0) around the stalker's position,
radius 30 m, then 50 m, enemy test and reservation on: the cover farthest from the record position that is farther from
it than the stalker is, within 300 m (**derived**, 5.6). With a cover: going to it, idle with nothing, sight type 1
(path direction), flags (0, 0). Without one: when the stalker sees the enemy, mental state danger, fire when facing and
sight type 9 at the enemy, flags (1, 0, 0); otherwise idle with nothing and sight type 5 (cover), flags (1, 0). Each run
ends with the panic sound (5.5). Its weight is 100 [C-11].

### 6.10 Hide from grenade (27)

**Start** [C-42]: `use_suddenness` stored false; no desired direction; path type level, detail line; mental state
danger; body standing; movement run; the danger-cover evaluator's previous result is forgotten (SD 3.1 step 2);
`in_cover`, `looked_out`, `position_holded`, `enemy_detoured` (18 – 21) false.

**Run** [C-42], with a chosen danger: the combat cover against the danger position; none: movement stand, body
crouch; otherwise going to it, movement run. Then: without an enemy, sight type 1 (path direction), flags (1, 1);
with an enemy that has a record: seen now: sight type 9 at it, flags (1, 0, 0), fire when facing; otherwise sight type
1, flags (1, 1), aim by distance. When the path is completed, body crouch.

### 6.11 Sudden attack (28)

**Start** [C-43]: no desired direction; path type level, detail line; mental state danger; aim by distance when there
is an enemy.

**Run** [C-43]: when there is more than one combat member, `use_suddenness` is stored false. With an enemy that has a
record: seen now: sight type 4 (object) at the enemy, flags (1, 0, 0); otherwise look at the record position, flags
(1, 0). The destination becomes the record's level vertex when accessible, else the nearest accessible place (as
6.8). With *d* the distance from the stalker to the record position:

| *d* | Body | Movement | Weapon |
|---|---|---|---|
| ≥ 15 | standing | run | (start's) |
| 8 ≤ *d* < 15 | standing | walk | |
| *d* < 8, and *d* ≥ 4 or the enemy not seen | crouch | run | |
| *d* < 4, seen | crouch | stand | fire when facing |

Then, when the enemy sees the stalker now (16's rule), `use_suddenness` is stored false [C-43].

### 6.12 Kill if player on the path (35)

**Start** [C-44]: mental state danger; movement stand; SMV 3.1's flag on; 18 – 21 false; the attack sound; the
in-cover flag set. **Run**: sight type 9 at the enemy, flags (1, 0, 0); fire when facing; the combat cover against the
record position; with a cover, the destination is its level vertex and the desired position its position (this
settles SMV's open point: the point is the combat cover). **Finish**: the common finish; the flag off [C-44].

### 6.13 Post-combat wait (34)

**Start** [C-45]: movement stand. Weapon: the action number is 8 (`idle`) when 33 is stored true in the combat
planner's set, else 11. When the item in the active slot is the stalker's best weapon (same object): that action on it,
queue −1, −1, intervals 300, 300. Otherwise, when slot 1 holds a weapon (**believed**: the pistol slot, player-state
3.3) that is the item in the active slot: that action on it, queue −1, −1, intervals 300, 300. Then, when 33 is
stored false and the stalker sees its last enemy (CM 5.3) now: sight type 9 at the last enemy, flags (1, 0, 0).
**Run**: nothing [C-45].

### 6.14 Critically wounded (36)

**Start** [C-46]: the in-cover flag cleared; movement stand; idle (action 8) on the best weapon, with the distance
rule's queue and intervals when there is an enemy, else −1, −1, 300, 300; sight type 0 (current direction), flags
(1, 1); the sound kind `sound_injuring` (2) with 0, 0, 0, 0, −1. **Run**: nothing. **Finish**: the common finish;
29 stored false in the combat planner's set (which no evaluator reads, 3.5) [C-46].

## 7. Killing wounded enemies (static)

### 7.1 The inner planner (33)

When added, it stores 27 false in its own set and builds [C-47]:

- evaluators: `enemy` (7) with the delay 0 (3.1); "enemy reached" (26): the coordinator's **wounded list** (8.5) has
  the enemy and assigns it to this stalker, and the enemy is within 3 m (squared distance ≤ 9); "prepared" (27),
  "aimed" (31), "pause after kill" (32): stored, its own set;
- actions:

  | Action | Preconditions | Effects |
  |---|---|---|
  | `reach_wounded_enemy` (30) | 32 f, 7 t, 26 f | 26 t |
  | "aim at wounded" (31), duration 1,000 ms | 32 f, 26 t, 31 f | 31 t |
  | `prepare_wounded_enemy` (32) | 32 f, 26 t, 31 t, 27 f | 27 t |
  | `kill_wounded_enemy` (33) | 26 t, 27 t, 31 t | 7 f |
  | "pause after kill" (38), duration 1,000 ms | 32 t | 32 f |

**Start**: 27, 31, 32 stored false in its own set, 33 stored true in the combat planner's set. **Update**: the general
update. **Finish**: its current action finished (W 8); when the stalker has an enemy, 33 is stored false in the combat
planner's set and the mental state becomes danger [C-47].

The **finishing weapon** is the weapon in slot 1 when that is a weapon that is usable (SI 8.4's test), else the best
weapon (while alive); with slot 1 empty, the best weapon while alive, else none [C-48].

The enemy is **free** for this stalker unless its wounded-list entry has its aimed mark set, or the entry assigns it
to another member (an assignment of none counts as free) [C-48].

### 7.2 Its actions

- **Reach** (30). Start: 27 and 31 stored false; no desired direction; path type level, detail line; body standing;
  mental state free; sight type 1 (path direction), flags (0, 0); movement walk; idle (8) on the finishing weapon with
  queue 0, 1 and intervals 1,000, 1,500. Run, with an enemy: when its entry is aimed: movement stand. Otherwise, with a
  record: the destination as 6.8; when free: movement walk; otherwise, when the entry has no member: movement stand;
  else stand when within 3 m of the record position, walk otherwise. Without a record: movement stand [C-49].
- **Aim at wounded** (31). Start: no desired direction; path type level, detail line; mental state danger; body
  standing; movement stand; action 11 on the finishing weapon, 0, 1, 1,000, 1,500; sight type 4 at the enemy, flags
  (1, 0, 0); the entry's aimed mark set; when the stalker does not see the enemy now, movement walk. Run: when the
  duration has passed and the enemy is free, the body's current and target headings differ by less than 10⁻⁵, the
  head's turn is done (**believed**, from the second comparison) and the stalker sees the enemy now: 31 stored true
  [C-49].
- **Prepare** (32). Start: no desired direction; path type level, detail line; mental state danger; body standing;
  movement stand; the sound kind `sound_kill_wounded` (20) with 0, 0, 0, 0, −1; action 11 on the finishing weapon,
  0, 1, 1,000, 1,500. Run, with an enemy: when not free, the stalker's sounds are masked (**believed**: silenced,
  CH-25) and nothing more; when the entry assigns it to this stalker: sight type 4 at the enemy, flags (1, 0, 0), and
  when the stalker is not talking, 27 stored true. Finish: the common finish, then the sound mask cleared [C-50].
- **Kill** (33). Start: 32 stored true; no desired direction; path type level, detail line; mental state danger; body
  standing; movement stand. Run, with an enemy: sight type 4 at the enemy, flags (1, 0, 0); action 6 (`fire1`) on the
  finishing weapon, 0, 1, 1,000, 1,500. Then, unless the stalker sees the enemy now, the line-of-fire test has the
  enemy mark, and either the stalker's queue of script animations is not empty or the test has no non-enemy mark, a
  **kill hit** is sent to the enemy as a hit event (EH 2): power 1, type 3 (`wound`), direction (0, 0, 1), position (0,
  0, 0), impulse 1, armour piercing 0, hitter the stalker, weapon the finishing weapon, a bone of the enemy's model
  (**believed**: its root bone) [C-51]. So a wounded enemy that cannot be shot cleanly is finished by a direct hit
  each run (**derived**).
- **Pause after kill** (38). Start: no desired direction; path type level, detail line; mental state danger; body
  standing; movement stand; action 11 on the finishing weapon, 0, 1, 1,000, 1,500; sight type 0, flags (1, 0). Run:
  when the duration has passed, 32 stored false [C-50].

## 8. The coordinator in combat (static)

### 8.1 The combat set and the update

A stalker is in its coordinator's combat set from its combat planner's start to its finish while alive (2.3) [C-12].
The coordinator is updated from the scheduled update of each living member (SP 5.1 step 1, "the group's periodic
update"), at most once every 1,000 ms: when now is after the last update and at least 1,000 ms after it [C-52]. A
coordinator is made when its group gets a stalker member while it has no coordinator, and removed when its last member
leaves; it is made with a last update of 0 [C-82]. So its first update comes at a living member's update once now is at
least 1,000 ms (**derived**). Each update [C-52]:

1. **Shared knowledge**: every seen, sound and hit record of the group's storage whose squad mask (CM 3.1) has a bit
   of the combat set gets the whole combat set added to it.
2. **Expired danger locations** are removed: a location that is no longer active (now is past its start + interval,
   **believed**: its own test) is removed, and first every member in its mask whose combat cover (or position) lies
   within its radius drops its combat cover's valid mark (5.3). This settles SD 5.3's open question. "Within" includes
   the radius: the squared distance (the sum of the three squared differences) is at most the radius times itself
   [C-83].
3. The coordinator's planner is updated (SD 6.1): kill enemy runs while a member has an enemy. The update is a
   planner's update (W 6.3) [C-86]: it plans again only when the planner is not actual (W 6.3 step 1: a property's
   evaluator now gives another value than the one kept from the last planning), so not at every update; and when the
   plan's first action differs from the current one, the current action's finish runs, then the new action's start.
   The planner has its own copy of the search (**believed** to work as W 7's; the copy was not compared) [C-86]. The
   coordinator's four actions [C-86]:

   | Action | Start | Each run | Finish |
   |---|---|---|---|
   | no orders | notes the start time and sets the first-execution flag (as W 5's default start) | clears the flag | empties the coordinator's list of reported objects (SD 6.2) |
   | gather items | as no orders | clears the flag | nothing |
   | kill enemy | as no orders, then empties the danger locations (SD 6.2) | clears the flag, then 8.2 | nothing |
   | react on danger | as kill enemy | clears the flag, then SD 6.2 | nothing |

   So kill enemy's finish leaves the enemy list, its masks and the wounded list as they are (**derived**).

### 8.2 Kill enemy

Its start empties the danger locations (SD 6.2). Each run [C-53]: when the combat set is not empty, the enemy list is
rebuilt and distributed (8.3 – 8.5); then the grenade alarms and reports of SD 6.2. When the rebuilt list is empty,
neither the distribution, wounded mode nor the sharing steps run [C-80].

The **redistribution** of CM 4 step 8 is the same routine on the stalker's coordinator: the rebuild (8.3), then the
distribution with its sharing steps (8.4) or wounded mode (8.5), without the grenade alarms and reports [C-80]. It runs
from the member's memory update, whatever action the coordinator's planner runs and without reading the planner
[C-80].

### 8.3 The enemy list

Each entry has an enemy, a mask of members that **know** it, a mask of members **assigned** to it, a **strength**, and
the newest known time and position of it (from the group's seen, sound and hit records) [C-53]. Rebuilding:

1. The list is emptied [C-81]. Every combat member's capacity becomes 1. For each combat member, every object of the
   enabled seen records its memory reads (CM 3.2; **believed**: the member's view of the group's seen records) that
   its enemy choice's candidate test accepts is added to the list, or the member's bit is added to its know mask
   [C-53]. The test asked is CM 5.1 without item 4 (items 1 – 3, 5 and 6), so nothing in the rebuild reads the list
   being rebuilt, and a member's test of an enemy another member already listed is not changed by that entry [C-81]. A new
   entry's know mask is the bit of the member that added it, its assigned mask is empty and its strength 1 [C-81].
   CM 5.1 item 4, asked by the members' own enemy choices (CM 4), reads the list as the last rebuild and distribution
   left it (**derived**).
2. Entries of the wounded list whose enemy left the list are removed [C-53].
3. **Wounded mode**: when every enemy is a `wounded` stalker, the mode is on; otherwise, when some enemies are wounded
   stalkers, those are removed from the list [C-53].

### 8.4 Distribution

Outside wounded mode [C-54]:

1. Each entry's strength is the greatest *v* (4.1) of a combat member against it (−1 when none); the list is sorted
   by strength, greatest first [C-84]. With at most 32 entries the sort is an insertion that moves an entry before
   another only when its strength is greater, so entries of equal strength keep their list order [C-84]; with more
   than 32 entries the order of equal strengths is **unestablished** (the sort then partitions the list first).
2. Repeatedly: the first entry (in list order) that has a knowing member whose capacity is still 1 (within 10⁻⁵) is
   given the one of those members with the greatest *v* against it (the members are tried lowest bit first, that is in
   the coordinator's member order, and a later one is taken only with a greater *v*, so of equal greatest values the
   first in member order is given; the search starts from −1, so a *v* of −1 or less is never taken) [C-85]; that
   member's bit joins the assigned mask, its
   capacity becomes that *v*, and the entry's strength is multiplied by (1 − *v*). Then the list is moved from its
   first entry, not from the entry just given a member: the entry at the first place is exchanged with the next
   while the next one's strength is greater, carried down place by place, and the moving stops at the first place
   whose next entry's strength is not greater (equal stops it) [C-75]. So an entry other than the first that was
   given a member is not moved, and an entry given a member is moved down only when it is the first (**derived**).
   The repetition starts again from the list's first entry. It ends when no entry has such a member [C-54, C-75].
3. A **swap pass** [C-69]. First, for each combat member (in the coordinator's member order): its **known list** is
   the entries, in list order, whose know mask has its bit; its **entry** is the last entry whose assigned mask has
   its bit; it is **done** when the enemy list is empty or no entry assigns it. Then the pass sweeps the combat members
   in order, repeating the sweep while a sweep made an exchange. A member *a* that is not done, with entry *e* and
   *d*a the distance between *a*'s position and *e*'s enemy's, looks at each entry *k* of its known list other than
   *e*, in order: with *d*1 the distance from *a* to *k*'s enemy, when *d*1 < *d*a, each member *b* whose bit is in
   *k*'s assigned mask (lowest bit first; the bit's index in the coordinator's members gives *b*) is tried. The two
   **exchange** when *e* is in *b*'s known list, *d*1 is less than *b*'s distance to *k*'s enemy, |*v*(*a*, the enemy
   of *b*'s entry) − *b*'s capacity| < 10⁻⁵ and |*v*(*b*, *e*'s enemy) − *a*'s capacity| < 10⁻⁵: each of the two
   entries' assigned masks loses its member's bit and gains the other's, the members' entries are swapped (their
   capacities and known lists stay), and the sweep goes on with the next member, *a* staying not done. A member that
   makes no exchange is marked done. Distances are between the objects' positions; *v* is 4.1's.
4. Every combat member that sees a listed enemy now (the visible mask of its seen record of the enemy has the member's
   bit, CM 3.2; **believed**: the bit read is the member's own) is added to that enemy's assigned mask.

The assigned masks are what CM 5.1 item 4 and CM 5.2's score 0 read. Then the **sharing steps** [C-70]:

5. Every listed enemy, in list order, is recorded as seen by every combat member, in the coordinator's member order,
   as X 7.3's `make_object_visible_somewhen` does (CV 6 with its review note: a new seen record when the group has
   none of the enemy; otherwise the member's bit added to the record's masks and the record enabled, without
   refreshing its time; the member's visible bit then put back as it was).
6. For each entry, the group's first seen record, first sound record and first hit record of its enemy (by object
   id, CM 3) each get the entry's assigned mask added to their squad mask (CM 3.1).

### 8.5 Wounded mode and the wounded list

The coordinator keeps a **wounded list** of (enemy, member, aimed mark) [C-55]. In wounded mode [C-55]:

1. The list is rebuilt from its previous entries: an entry is kept, with its member, when its enemy is still listed,
   its member is a combat member, and the member is within 3 m of the enemy (squared distance ≤ 9); that member joins
   the enemy's assigned mask.
2. Then, while fewer members are assigned than are in the combat set: among the enemies with at most *k* assigned
   members (*k* = 0, then 1; it ends when neither gives a pair) and their knowing members not yet assigned, the pair
   with the smallest squared distance is taken: the member joins the enemy's assigned mask and, unless the list
   already gives that enemy a member, the pair is listed.
3. Then the sharing steps of 8.4 (5 and 6) [C-70].

The inner planner of section 7 reads the list (7.1).

## 9. The scripted combat types (measured)

### 9.1 `xr_combat`

`xr_logic.enable_generic_schemes` calls `xr_combat.set_combat_checker` for every script-bound stalker with the value of
`on_combat` of the logic section [C-56]. When there is a combat section, or the stalker's section is `stalker_zombied`:
the scheme `combat` is bound, enabled, its switch conditions read, and `combat_type` read from the combat section; a
`stalker_zombied` stalker without it gets the type `zombied`; when a type is set, the combat type is chosen at once
[C-56].

**Choosing the combat type**: the stalker's script storage field `enemy` becomes `best_enemy()`; the condition list
picks a section name; `nil` and `monolith` count as none; the result is stored as the stalker's script combat type
[C-56].

The evaluator `script_combat` (`property_script` + 1110, SP 4.3) is true when the scheme is enabled and the stalker has
an enemy, the player exists, and: with an active scheme, after the overrides' `on_combat` condition list is evaluated
and when no switch of section happens, the overrides' `combat_type` chooses the type when present, else the combat
section's; without an active scheme, the combat section's; true when a type was chosen [C-56]. The root's combat
planner needs `script_combat` = false (SP 4.3). `disable_scheme` disables it [C-56].

### 9.2 The zombied type

Root actions added for every stalker with the `combat` scheme [C-57]: "zombie shoot" (`xr_actions_id.combat_zombied_base`;
preconditions alive, `combat_zombied` true (the script combat type is `zombied`), `script_combat` true; effect enemy
false) and "zombie go to danger" (+ 1; alive, `combat_zombied`, no enemy, danger; effect danger false). In the script's
own words [C-57]:

- **Shoot**: it remembers the enemy's position and vertex when it sees it; walks (level path) to the last seen place,
  or its nearest accessible vertex; farther than 3 m from it: state `raid_fire` at the enemy while seen, `raid_fire`
  at the last seen place for 5,000 ms after a hit by the enemy, else `raid`; within 3 m: `threat_fire` while seen,
  otherwise `threat_na`, after a hit toward the last seen place for 5,000 – 7,000 ms, else a random direction every
  3,000 – 5,000 ms. Its start sets the sound `zombied_fight_attack`.
- **Go to danger**: for a danger with an object that is not a grenade, it goes to the object's vertex (nearest
  accessible) in state `raid`; otherwise `threat_na` toward the danger; after a hit by an attacker, `raid_fire` toward
  it for 5,000 ms.

### 9.3 The camper type

"Shoot" (`combat_camper_base`; alive, enemy, no anomaly, `script_combat`, camper type, sees the enemy; effect enemy
false): state `hide_fire` looking at the enemy. "Look around" (+ 1; no anomaly, not seeing; effect seeing): state
`hide` toward the last seen position (the enemy's when none); every 2,000 – 4,000 ms after the first 15,000 ms a
direction turned by −60 … 60 degrees; after 30,000 ms the enemy is disabled in the memory. A hit by the enemy restarts
it toward the enemy [C-58].

### 9.4 The monolith type and `combat_ignore`

`monolith` counts as no type (9.1) and `xr_combat_monolith`'s binding is commented out, so it adds nothing
(SP 4.3) [C-58]. `xr_combat_ignore` (the `combat_ignore` scheme, bound when the logic section names a
`combat_ignore` section) sets the stalker's enemy callback (X 8.1) [C-58, C-71]: an enemy is accepted when the
stalker is critically wounded or the scheme is absent or disabled. Otherwise the enemy is first recorded in the
stalker's script storage field `enemy`; then it is disabled in the memory and refused when the overrides have
`combat_ignore_cond`, the player exists and that condition list picks a section; in every other case (also when no
player exists) it is accepted. The scheme's hit callback ignores a hit without a hitter or of amount 0; a hit by the
player disables the scheme unless the overrides' `combat_ignore_keep_when_attacked` is set (the hitter is compared
with the player without testing that the player exists; **believed**: a script error when it does not) [C-58,
C-71].

## 10. What a save holds (static)

The combat planner is part of the root's saved state (SP 6): its evaluators and actions write nothing of their own, and
its stored set is written with its properties [C-59]. Its load mark (2.3) keeps the stored properties and the
suddenness test from being reset at the first start after loading [C-13]. The combat cover, the coordinator's lists,
the group rating and the look-out sequence are not saved (**believed**: no save routine writes them) [C-59].

## 11. Worked example: a bandit attacks a novice at the campfire

A novice at a beginners' village campfire (SP 8; panic threshold 0, 1.2) with a shotgun as best weapon; a bandit 20 m
away becomes its chosen enemy and sees it (**derived** from the stated rules unless marked):

1. The root plans the combat planner (SP 1.3; the novice's logic has no `on_combat`, so `xr_combat` adds nothing, 9.1). The
   start: the bandit sees the novice, so `use_suddenness` is false; the novice joins the combat set; the bandit is
   human, so with another member present and nobody talking, `sound_alarm` plays (2.3).
2. Ready? The shotgun is strapped (not in the active slot), so 13 is false: get ready to kill (17) runs: aim by
   distance (SW 4.1: queue 1, interval 750 – 1,250 ms), which makes the item handler unstrap and aim; the novice runs
   or walks toward its combat cover against the bandit's position (5.3).
3. With 13 true and the bandit seen: take cover (21) until `in_cover`, then kill enemy (19): fire when facing (5.2),
   from the cover.
4. If the bandit hides: `see_enemy` turns false; the plan becomes look out, hold position (1 – 3 s), detour (after
   reloading, when the magazine is not more than half full: get ready to detour), search; 2 minutes after the search
   started, at the last known place, the bandit is forgotten (6.8).
5. Once there is no chosen enemy, post-combat wait runs for up to 3 s, then the combat planner ends: dangers are
   ignored for 3 s and the novice leaves the combat set (2.3).

## 12. Unestablished and believed

- Which values the start time read by the kept test of make item killing's looks takes (indeterminate memory), and
  that the looks are chosen at each sight update (6.1); that the fault without a chosen enemy is fatal (6.1).
- The tie rule of the danger-cover evaluator and the vertex of SD 4.6's safe search (5.6).
- That the bit the distribution's step 4 reads is the member's own (8.4).
- The order of entries of equal strength when the enemy list has more than 32 entries (8.4); that the coordinator's
  planner search is W 7's (8.1).
- That a hit by the player with no player present is a script error in the combat-ignore scheme (9.4).
- What fills the coordinator's reports (SD 6.2).
- That the flag of the group rating's members is "online", the enemies list read is the candidate list (4.1), the
  meaning of the killing item (3.3), the reach of the line-of-fire test and the seen-record time test (6.4), the
  slot-1 weapon (6.13, 7.1), the kill hit's bone (7.2), the sound values and talking (5.5), the deferred search (2.3).
- Everything here is static or read from the scripts and data: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binaries `bin\xrGame.dll`, `bin\XR_3DA.exe` (its ray query only), `bin\xrCore.dll` (its
  memory allocator only) and the other files of `bin\` (strings only).
- Data examined: the winning copies of `config\` (all `.ltx` files, `config\gameplay\*.xml`), `scripts\`
  (`xr_combat`, `xr_combat_zombied`, `xr_combat_camper`, `xr_combat_monolith`, `xr_combat_ignore`, `xr_logic`,
  `modules`, `mob_panic`, `lua_help`, `xr_evaluators_id`, `xr_actions_id`, every script searched for `selector_`) and
  the custom data of `spawns\all.spawn`, as extracted for the approved `pda-scope`; the 56-byte headers of the 18
  levels' `levels\<level>\level.ai`; the approved specifications listed above.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless read-only Ghidra decompilation and instruction
  listing made for earlier approved specifications, run-time type information, initial values read from the file):
  the combat planner and its evaluators and actions, the kill-wounded planner, the stalker's combat cover, the group
  rating, the coordinator's update, planner and its actions, its enemy distribution and the memory update's call of it, the readers of `panic_threshold`, the four cover
  evaluators, the sight's list of looks, `get_enemy`; of `bin\XR_3DA.exe`, the ray query's decompilation made for
  the approved `particle-collision`; of `bin\xrCore.dll`, its memory allocator's decompilation made for earlier
  investigations. No debugging or execution; the game was not run.
- Checks: `checks/stalker-combat/run_all.py` (with the `stalker-danger`, `stalker-planner`, `creature-hearing`,
  `creature-vision`, `game-object-basics`, `characters-scope` and `pda-scope` helpers; checks C-60 – C-71 in
  `fix1849.py`, C-72 – C-79 in `fix1879.py` and C-80 – C-86 in `fix1897.py`, run by it; C-87 in `fix1956.py`, run by it as a separate process), run with `python3 -I`; all
  pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- 8.4 step 2: what happens to an entry whose knowing members with capacity 1 all have a *v* of −1 or less: no member
  is taken, so the entry is passed over and the search goes on with the next entry in list order.
