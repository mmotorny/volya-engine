# Stalker weapons

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of how stalkers use the items in
their hands: the stalker's **item handler** (the planner that takes out, puts away, straps, aims, fires, reloads,
drops and throws), the fire queues by distance (`weapon_*_queue_*`), the dispersion a stalker adds to its shots
(`disp_*`, the rank factor of `[ranks_properties]`), the origin and direction of its shots and throws, its own shot
camera effect (recoil) and the bone turning it causes, its line-of-fire test, the ammunition it is given back,
the "ready to kill" test, the scripts `state_mgr_weapon.script` and the weapon part of `state_mgr.script`, and the
keys of `m_izgoy` and the aiming-bone keys. It is CH-20 of `docs/behavior/characters-scope.md` (section 5) and owns the
names section 8 of that specification gives CH-20. The novices at the Rookie Village campfire appear only as the
worked example (section 10).

Builds on (not repeated):

- `docs/behavior/script-api-action-planner.md` (`W`): world properties, evaluators, actions, a planner's update and
  its search (6.3, 7); `docs/behavior/stalker-planner.md` (`SP`): the stalker's root planner, its update (5), the
  random sequences (3.4.1).
- `docs/behavior/script-api-movement-sight-and-memory.md` (`X`): `set_item` (10.1), `set_queue_size`,
  `weapon_strapped()`, `weapon_unstrapped()`, `accuracy()` (10.2), the action constants of spec V
  (`docs/behavior/script-api-scripted-actions.md` 2: `object` `switch1` 0 … `use` 17).
- `docs/behavior/weapon-states.md` (`WS`): hand states (2), the busy flag (4); `docs/behavior/weapon-firing.md` (`WF`):
  the trigger, the queue *q* and the queue-done flag (1, 3.2, 5), the holder's origin and direction (6.1);
  `docs/behavior/weapon-reloading.md` (`WR`); `docs/behavior/weapon-dispersion.md` (`WD`) 1.1, 1.4;
  `docs/behavior/weapon-recoil.md` (`RC`): the shot effect (2), a shot (3), the kick (4), the relaxation (5), section 8;
  `docs/behavior/weapon-misfires.md` (`WM`) 5.1; `docs/behavior/shot-effects.md` (`SE`) 3.2: the fire point and fire
  direction; `docs/behavior/throwing-hands.md` (`TH`) 2, 5;
  `docs/behavior/bullet-flight.md` (`BF`) 4.3 (`hit_probability_factor`); `docs/behavior/weapon-attachment.md` (`WA`):
  the strapped mark and fact 2 (3), `weapon_bone0` … `weapon_bone2` (4.1).
- `docs/behavior/stalker-motions.md` (`SM`): the motion slots, end notifications and functions registered on them
  (3.4, 3.5), the torso rules 6.2 – 6.5 (which read this specification's action numbers), the queue of script
  animations (8); `docs/behavior/stalker-movement.md` (`SMV`): body state, movement type, the path-building state 8
  (4), the head angles (6.4), the bone turning (6.5); `docs/behavior/creature-vision.md` (`CV`): the sight eye (3.1),
  the range factor test (3.2), `transparency_threshold`, the visibility factor (8).
- `docs/behavior/script-api-inventory.md` (`SI`): the best weapon (8.4), `get_ammo_total()` (7.2), the dropped mark
  (5.4), the useful flag (8.3); `docs/behavior/active-slot.md` (`AS`): the inventory's slot state (2),
  **the activation request** (`SI` 4.1), the switch (3); `docs/behavior/inventory-screen.md` (`IS`) 5.4: moving an item
  to the backpack or to its slot; `docs/behavior/player-state.md` 3.3: slots, belt, backpack.
- `docs/behavior/evaluation-functions.md` (`EF`): `ef_weapon_type`; `docs/behavior/state-at-creation.md` (`SC`) 4.6:
  the trader flags; `docs/formats/sav.md` 7.4.2; `docs/formats/ltx-config.md`: reading keys (a key read without a
  presence test that is missing is an error of reading the configuration).

Conventions:

- The **program** is `bin\xrGame.dll`. A **stalker** is an object of class id `AI_STL_S` or `AI_STL` (both make the same
  object). **Now** is the device's millisecond clock (`time_global()`). Arithmetic is IEEE single precision unless
  stated. dir(*a*, *b*) = (−sin *a* · cos *b*, sin *b*, cos *a* · cos *b*) (`RC` 5). *r* mod *n* draws use the core
  library's sequence of `SP` 3.4.1 (*t*, bits 16 – 30).
- A property is written *o*.*p* for property *p* of object *o* (a weapon or a missile the stalker holds), and none.*p*
  for the **none-object** (no object). An action is written the same way; **action number** is its low part *p*.
- Statements are static (read from the shipped binary, the game data and the shipped scripts); the game was not run.
  Inferred statements are marked **believed**; what could not be established is marked **unestablished**;
  **derived** marks a consequence of stated rules.
- Bracketed ids are checks: functions of `checks.py` in the dirty workspace's `checks/stalker-weapons/`
  (`python3 -I checks.py` runs them all).

## 1. Keys and data

### 1.1 Dispersion keys

The stalker's reload of its section (the step that also builds its root planner, `SP` 1.1) reads, each as a number
without a presence test: `disp_walk_stand`, `disp_walk_crouch`, `disp_run_stand`, `disp_run_crouch`,
`disp_stand_stand`, `disp_stand_crouch`, `disp_stand_stand_zoom`, `disp_stand_crouch_zoom` [K1]. Their use is 4.4.

| Sections | walk stand, crouch | run stand, crouch | stand stand, crouch | stand zoom stand, crouch |
|---|---|---|---|---|
| 86 `AI_STL_S` sections (`[stalker]` and most descendants) | 8, 4 | 14, 6 | 4, 2 | 1.5, 1.25 |
| 8 zombied sections (`stalker_zombied`, `stalker_fresh_zombied`, `rad_zombied_respawn_1` … `_3`, `yan_zombied_respawn_1` … `_3`) | 16, 16 | 16, 16 | 10, 5 | 1, 1 |
| `m_izgoy` (`AI_STL`) | 16, 16 | 16, 16 | 16, 16 | absent |

[D1]

`[ranks_properties]` (`config\creatures\game_relations.ltx`) has `dispersion_novice_k` 1.0 and
`dispersion_experienced_k` 0.1 [D4]; they are read the first time a stalker spawns in the run, without a presence test
[K3].

### 1.2 Queue keys

The same reload reads, from the stalker's section, as whole numbers without a presence test, for each distance band
far, medium, close: `weapon_min_queue_size_`*b*, `weapon_max_queue_size_`*b*, `weapon_min_queue_interval_`*b*,
`weapon_max_queue_interval_`*b* [K1]. All 94 `AI_STL_S` sections have [D2]:

| Band | queue size min, max | interval min, max (ms) |
|---|---|---|
| far | 1, 6 | 500, 1000 |
| medium | 4, 6 | 500, 750 |
| close | 4, 10 | 300, 500 |

Their use is 4.1.

### 1.3 Keys read nowhere

- `m_izgoy`'s `FireRandomMin` 1, `FireRandomMax` 5, `NoFireTimeMin` 200, `NoFireTimeMax` 750, `MinMissDistance` 6.0,
  `MaxMissDistance` 50.0, `MinMissFactor` 0.0, `MaxMissFactor` 0.0, `bone_head_weapon` `bip01_l_finger1`,
  `bone_torso_weapon` `bip01_r_hand` are in no other section and named in no shipped binary or script [D3].
- `bone_fire` (`bip01_head` in 68 monster sections, no stalker's) and `disp_jump_factor` (`m_izgoy`, `wpn_knife`,
  `wpn_binoc` and three multiplayer sections) are named in no shipped binary or script [D3].
- `disp_vel_factor` and `disp_crouch_factor` are read once each in the program, with the player's movement keys
  (`weapons-scope` 1.4); their values in `m_izgoy`, `wpn_knife` and `wpn_binoc` are not read [K2].
- `m_izgoy` lacks the queue keys and the zoom dispersion keys that a stalker's reload reads without a presence test
  (1.1, 1.2), so creating it would be an error of reading the configuration (**derived**); no record has its class id
  (`characters-scope` 1.1), so **believed** it is never created [D1, D2].

### 1.4 Keys owned here, specified elsewhere

`weapon_bone0`, `weapon_bone1`, `weapon_bone2`: `WA` 4.1 (looked up at the stalker's reinitialisation, 2.1 here) [H5].
`hit_probability_factor`: `BF` 4.3.

### 1.5 Weapon types

The queue choice of 4.1 reads the best weapon's `ef_weapon_type` (`EF` 5.3): 5 in the pistol classes (`WP_HPSA`,
`WP_PM`, `WP_USP45`, `WP_WALTH`), 7 in `WP_BM16` and `WP_SHOTG`, 8 in `WP_SVD`, `WP_SVU`, `WP_VINT`, 6 in the
rifles (`WP_AK74`, `WP_GROZA`, `WP_LR300`, `WP_VAL`), 9 in `WP_RG6` and `WP_RPG7`, 1 in `WP_KNIFE`, 0 in `WP_BINOC`
[D6].

## 2. The item handler

Each stalker has an **item handler**: an action planner of its own (`W` 6, 7), beside the root planner of `SP`. Its
world properties belong to the none-object and to each weapon and missile (grenades, the bolt) the stalker holds; its
goal is set by `set_item` (`X` 10.1) and by the engine's own actions (`SP` 3, and the combat and danger planners);
its current action number is the **handler state** that `X` 10.2 and `SM` 6.5 read [A8].

### 2.1 Set-up and update

**Set-up** runs at the stalker's reinitialisation (the step that also looks up `weapon_bone0` … `weapon_bone2`, `WA`
4.1) [H5]:

1. the planner is set up (`W` 6.5); the stored queue sizes and intervals and the time of the next queue change
   (2.2) become 0;
2. the stored **marks** 6, 7, 35, 2, 3 (2.3) become false;
3. the none-object gets property 0 (**hands free**: true when no slot is active or its item is free, `AS` 3.1, and,
   when the item is not free, true exactly while it is showing: hand state showing (4) for weapons, (1) for missiles)
   and property 20 (constant false), and the plain action none.8 (condition none.0 true, effect none.20 true);
4. the goal becomes idle with no object (2.2): none.20.

[H5]

**Update.** The handler's planner is updated (`W` 6.3: the goal, the search, then the current action's run) only
while the stalker's health is above 0 [U1]:

- in the stalker's client update (once per frame while it is online, **believed**), first thing; when a global
  flag of the program is set (bit 2 of a flag word; its value in play is **unestablished**) and the planner has
  run before, the update is instead queued to run later in the same frame (**believed**: on the device's per-frame
  list) [U1];
- in the stalker's scheduled update (`SP` 5.1), only until the planner has run once [U1];
- if an update fails with an error (**believed**: an exception raised inside it), the goal becomes idle with no object (queue −1, −1, intervals 300, 300) and the
  planner is updated once more [U1].

### 2.2 The goal

`set_item(action, obj, …)` and the engine's requests give an action number 0 … 17, an object (or none), and minimum
and maximum queue sizes and intervals [H6, H7]. The goal is the property (object, *p*) = true with *p* from
[H6]:

| Action | *p* | Action | *p* |
|---|---|---|---|
| 0 `switch1` | 4 | 9 `strap` | 21 |
| 1 `switch2` | 5 | 10 `drop` | 22 |
| 2 `reload`, 3 `reload2` | no entry (**unestablished** what happens; no shipped script uses them) | 11 | 25 |
| 4 `aim1` | 25 | 12, 13, 14 | 26, 27, 28 |
| 5 `aim2` | 9 | 15 `activate` | 20 |
| 6 `fire1` | 16 | 16 `deactivate` | none.20 |
| 7 `fire2` | 17 | 17 `use` | 34 |
| 8 `idle` | 20 | | |

- With no object, or for `deactivate`, the goal is none.20: no item in the hands (**derived**, 2.4) [H6].
- For a weapon that cannot be strapped (`WA` 1.2), `strap` (21) becomes `idle` (20) [H6].
- The object's part of the goal is its object id [H6]. Actions 18 – 22 (`turn_on` … `take`) have no conversion
  (**unestablished**).

**Queue and interval.** When the object is a weapon with a magazine (`X` 10.1), and any of the four numbers differs
from the stored ones, or now has reached the stored **next change**, then [H7]:

1. the four numbers are stored;
2. *q* = max(1, min) when min = max, else max(1, min + *r* mod (max − min)) (*r* one draw);
3. the interval *i* = min interval when the two intervals are equal, else min + *r* mod (max − min) (a second draw);
4. next change := now + *i*; the weapon's queue *q* := *q* (`WF` 5, `X` 10.2's `set_queue_size`);
5. the delays (2.5) of actions 21 and 22 of that weapon become *i*, or 300 when *i* is 0.

So the maximum is never drawn, and a goal repeated every update draws a new queue and interval each time the last
interval has run out (**derived**).

### 2.3 Properties

Per weapon *o* (added when the weapon is taken, 2.6) [H3, H4]:

| *p* | True when |
|---|---|
| 1 hidden | unless *o* is the item in the active slot and its hand state is not showing (4) |
| 2 strapped, 3 strap change | stored marks (section 3) |
| 4 | constant true |
| 5 | constant false |
| 6, 7 aimed | stored marks (aims, 2.5) |
| 8, 9 | constant false |
| 10 empty | its magazine holds 0 rounds |
| 12 full | its magazine holds its magazine size |
| 14 ready | not jammed (`WM`), rounds in the magazine, hand state not reload (3) |
| 18 spare rounds | its `get_ammo_total()` without the further count (`SI` 7.2) differs from the rounds in its magazine |
| 11, 13, 15, 19 | false (the evaluators of the second mode answer false) |
| 16, 17, 20, 21, 22, 25 – 28 | constant false (goals only) |
| 23, 24 queue | the weapon's queue-done flag (`WF` 1) is clear |

Per missile *o* [H9]: 1 hidden (hand state hidden, 0, `TH` 2); 29 hand state throw begin (3); 30 throw act (5); 31 throw
end (6); 2, 16, 20, 22, 25 constant false.

The none-object: 0 hands free and 20 constant false (2.1).

The marks are 2, 3, 6, 7 and 35, kept by the handler; 35 is cleared at set-up and by hiding (2.5), its other uses
are **unestablished** [H5, A3].

### 2.4 Actions

Every action has weight 1 (`W` 5: the initial weight; no kind of action here changes it) [A9]. Conditions and effects per weapon *o* (all on *o* unless written none.) [H1]:

| # | Kind | Conditions | Effects |
|---|---|---|---|
| 0 | show | 1, none.0 | ¬1, ¬none.0 |
| 1 | hide | ¬1, ¬2, ¬3, ¬none.0 | 1, none.0, ¬6, ¬7 |
| 2 | drop | ¬1, ¬2, ¬3 | 22, ¬6, ¬7 |
| 8 | plain (idle) | ¬1, ¬2, ¬3 | 20, ¬6, ¬7 |
| 3 | strapping | ¬1, ¬2 | 2, 3, ¬6, ¬7 |
| 4 | strapping to idle | ¬1, 2, 3 | ¬3 |
| 5 | unstrapping | ¬1, 2 | ¬2, 3 |
| 6 | unstrapping to idle | ¬1, ¬2, 3 | ¬3 |
| 7 | plain (idle strapped) | ¬1, 2, ¬3, ¬21 | 21 |
| 9 | aim (mark 6) | ¬1, ¬2, ¬3, 4 | 6, 8, ¬7 |
| 10 | aim (mark 7) | ¬1, ¬2, ¬3, 5 | 7, 9, ¬6 |
| 23 | aim (mark 6) | ¬1, ¬2, ¬3, 4, 14 | 6, 25, ¬7 |
| 24 | aim (mark 7) | ¬1, ¬2, ¬3, 5 | 7, 26, ¬6 |
| 11 | aim (mark 6) | ¬1, ¬2, ¬3, 4, 12, 14 | 6, 27, ¬7 |
| 12 | aim (mark 7) | ¬1, ¬2, ¬3, 5, 13, 15 | 7, 28, ¬6 |
| 21 | queue wait | ¬1, ¬2, ¬3, 4, ¬23 | 23, ¬7 |
| 22 | queue wait | ¬1, ¬2, ¬3, 4, ¬24 | 24, ¬6 |
| 17 | fire | ¬1, ¬2, ¬3, 4, 6, ¬10, 14, 23 | 16 |
| 18 | fire | ¬1, ¬2, ¬3, 5, 7, ¬11, 15, 24 | 17 |
| 13 | reload | ¬1, ¬2, ¬3, ¬14, 18 | ¬10, 14, ¬6, ¬7 |
| 15 | reload | ¬1, ¬2, ¬3, ¬12, 18 | ¬10, 14, 12, ¬6, ¬7 |
| 14 | reload | ¬1, ¬2, ¬3, ¬15, 19 | ¬11, 15, ¬6, ¬7 |
| 16 | reload | ¬1, ¬2, ¬3, ¬13, 19 | ¬11, 15, 13, ¬6, ¬7 |
| 19 | switch | ¬2, ¬3, ¬4, 5 | 4, ¬5, ¬6, ¬7 |
| 20 | switch | ¬2, ¬3, 4, ¬5 | ¬4, 5, ¬6, ¬7 |
| 25 | plain (get rounds) | ¬1, ¬2, ¬3, ¬18 | 18 |
| 26 | plain (get rounds) | ¬1, ¬2, ¬3, ¬19 | 19 |

Per missile *o* [H2]:

| # | Kind | Conditions | Effects |
|---|---|---|---|
| 0 | show | 1, none.0 | ¬1, ¬none.0 |
| 1 | hide | ¬1, ¬none.0 | 1, none.0 |
| 2 | drop | ¬1 | 22 |
| 8 | plain (idle) | ¬1, ¬16, ¬29, ¬30 | 20, 2, 25 |
| 27 | fire | ¬1, ¬29 | 29 |
| 28 | threaten | ¬1, 29, ¬30 | 30 |
| 29 | plain | ¬1, 30, ¬31 | 31 |
| 30 | plain | 31, ¬16 | 16 |

The none-object: 8 plain (none.0 → none.20) (2.1). The parenthesised names are **believed** meanings.

Since 4 is constantly true and 5 false, the second-mode actions (10, 12, 14, 16, 18, 22, 24, 26) and switch 19 can never
start; switch 20 can appear in a plan for a second-mode goal, but its run changes no property, so such a plan is
searched again at each update (**derived**). A goal the effects cannot reach (`use` 34; `strap` of a missile) has no
plan (`W` 7; **unestablished** what the stalker then does) (**derived**).

### 2.5 What the actions do

Each action has a start time and a **delay** (0 unless stated) [A1, H8]:

| Kind | Start | Each run | Finish |
|---|---|---|---|
| common start (plain, hide, show, strapping kinds, aim, switch, threaten, reload) | start time := now; marks 6 and 7 := false | | |
| plain | common | nothing | nothing |
| show | common; then the item occupying *o*'s slot (*o* itself included) is moved to the backpack and *o* into its slot (**believed**: the moves of `IS` 5.4 "to backpack" and "to slot"), with the activation request for that slot (`SI` 4.1) only when that slot is the active slot or no slot is active or pending | if *o* is the item in the hands: nothing. Otherwise, when there is no item in the hands or it has no first-person part: *o* into its slot as at the start; else, when the item in the hands is not busy (`WS` 4): the occupant of *o*'s slot to the backpack and *o* into its slot | nothing |
| hide | common | with an active slot, the activation request for no slot (`SI` 4.1 with its marked-frame restriction of step 1; refused when the pending slot is already none and the item in the hands is putting itself away, `AS` 2.1): the item in the hands is told to put itself away and no slot becomes pending; with no active slot nothing; then mark 35 := false | nothing |
| drop | common; when the stalker holds *o*: event 3 naming *o* (`SI` 5.1) | nothing | nothing |
| strapping kinds | section 3 | | |
| aim | common | once now ≥ start + delay (500 ms): its mark (6, or 7) := true, and *o*'s queue-done flag := clear | nothing |
| queue wait | start time := now | once now ≥ start + delay (2.2; 300 ms until set): *o*'s queue-done flag := clear | if now < start + delay: the flag := clear |
| fire | start time := now; then *L* (below): if the stalker's queue of script animations is empty (`SM` 8) and the line-of-fire test (4.3) found a non-enemy, `wpn_fire` (32) is released; else it is pressed | *L* again (released, and nothing more, on a non-enemy); otherwise, unless *o* is a weapon in hand state fire (1), `wpn_fire` is pressed **Disputed in review:** the test is on the item in the hands (the active slot's item), not on *o*: `wpn_fire` is pressed unless that item is a weapon in hand state fire (1); the two agree while fire's condition ¬1 holds | `wpn_fire` released |
| reload | common; `wpn_reload` (36) pressed | when *o* is not busy and its magazine is empty: `wpn_reload` pressed again **Disputed in review:** the busy and magazine tests are on the item in the hands (the active slot's item), not on *o*; with no item in the hands the run has no guard (what happens is unestablished) | nothing |
| switch | common | nothing | nothing |
| threaten | common | once now ≥ start + 2,000 ms: `wpn_fire` released | nothing |

[A1 – A5, H8] Presses and releases go to the stalker's inventory and from it to the item in the hands, as the player's
do (`WF` 2, `WR` 3, `TH` 5).

### 2.6 Items taken and lost

- **Taken** (any item entering the stalker's inventory): the inventory's own step, then, for a weapon, its properties
  and actions (2.3, 2.4) are added and the stalker's shot effect is set up from it (4.5); for a missile its own; other
  items add nothing [H1, U2].
- **Lost**: the inventory's own step, then the item's properties and actions are removed (**believed** from the
  routine's place); and the replacement of 6.2 [U2, U3].

### 2.7 Planning

The planner chooses and runs actions as `W` 6.3 and 7 describe. Some consequences (**derived** from 2.3 – 2.5):

- A weapon goal needs the weapon in the hands: when another item is there, hide (on that item, which makes none.0
  true) comes first, then show.
- Firing (goal 16) on a weapon in the hands, unstrapped: an aim (9, 23 or 11) until its 500 ms have passed, then fire
  (17). When the weapon's queue ends (`WF` 3.2 sets the queue-done flag), 23 turns false: queue wait 21 runs until its
  delay has passed and clears the flag, and fire starts again. With an empty magazine, reload 13 (or 15) runs first;
  with no spare rounds either, the plain action 25 stays current (nothing happens) unless the weapon's rounds come
  back (6.2).
- Fire's finish releases the trigger whenever the plan moves on (to a queue wait, a reload, another goal).

## 3. Strapping

Strapping uses marks 2 (**strapped**) and 3 (**strap change**) [A6, A7]:

1. **Strapping** (3) starts with the common start, sets mark 3 true and registers a function on the stalker's torso
   slot (`SM` 3.5). At the end notification of the torso slot that function sets mark 2 true and unregisters itself.
   If the action finishes before that, the function is unregistered and mark 2 stays as it was.
2. **Strapping to idle** (4): the common start and a function on the torso slot that at its end sets mark 3 false.
3. **Unstrapping** (5): as strapping, but its function sets mark 2 false.
4. **Unstrapping to idle** (6): as strapping to idle.

The handler states 3 – 6 are these four actions (`X` 10.2), and `SM` 6.5 plays T_norm(*s*, `strap_`, 0), `strap_`, 1,
`unstrap_`, 0 and `unstrap_`, 1 in them, so each step lasts its torso motion (**derived**) [A7, A8]. `SM` 6.2's strapped
test is outside these states, so during them the torso follows `SM` 6.3's "others" row and 6.5 (**derived**).

So `WA` 3's fact 2 is mark 2: true from the end of the `strap_` 0 motion until the end of the `unstrap_` 0 motion, and
false at set-up (2.1) [A6, A8]. A strap goal on a shown, unstrapped weapon plans 3, 4, 7; unstrapping (goal 20 on a
strapped weapon) plans 5, 6, 8 (**derived**). `SP` 3.2's "item handler does not hold its weapon strapped" is mark 2.

## 4. Firing

### 4.1 Queue by distance

When a combat action of the root planner (`characters-scope` CH-18) asks the handler to fire at its enemy, the
queue and interval it passes come from the distance *d* (single precision, between the stalker's and the enemy's
positions) [F1]:

| Best weapon (`SI` 8.4) `ef_weapon_type` | *d* > 30 | 15 < *d* ≤ 30 | *d* ≤ 15 |
|---|---|---|---|
| 5 (pistols) | 1 – 1, 1,000 – 1,250 ms | 2 – 4, 750 – 1,000 | 3 – 5, 500 – 750 |
| 7 (shotguns) | 1 – 1, 1,250 – 1,500 | 1 – 1, 750 – 1,250 | 1 – 1, 500 – 1,000 |
| 8 (sniper rifles) | 1 – 1, 3,000 – 4,000 | same | same |
| any other, or no best weapon (type 6 assumed) | the far keys (1.2) | the medium keys | the close keys |

Given as minimum – maximum queue size, minimum – maximum interval; 2.2 draws from them. The weapon type is read only
while the stalker is alive and has a best weapon (brought up to date first). With no enemy the request has queue −1,
−1 and intervals 300, 300 [F1]. Which combat actions use this, and with which action number, is CH-18's.

### 4.2 Origin and direction of a shot

The stalker gives the origin and direction of each shot (`WF` 6.1) and of the line-of-fire test (4.3) [F2, F3, M1]:

1. No item in the hands: its position and (0, 0, 1).
2. A missile in the hands: the throw position and direction (section 5).
3. Another item that is not a weapon: the sight eye's position and direction (`CV` 3.1), the direction turned by the
   shot effect (below).
4. A weapon, when the stalker's health is not above 0 or its queue of script animations is not empty (`SM` 8): the
   weapon's fire point and fire direction (`SE` 3.2: brought up to date first, at most once per frame; `WA` 5).
5. A weapon, the stalker crouched (body state 0) or its movement type stand (2): as 3.
6. Otherwise (a weapon, upright and walking or running): direction *d* = dir(−*h*, −*q*) with (*h*, *q*) the head's
   current heading and pitch (`SMV` 6.4), turned by the shot effect; origin = the stalker's centre (the object's
   centre query, **believed** the middle of its bounds) + 0.5 *d* + (0, 0.5, 0).

**Turned by the shot effect**: while the stalker's shot effect (4.5) is active, with *H*, *E* the heading and
elevation of the direction (`RC` 5 step 1) and *v*, *h* its offsets, the direction becomes dir(*H* + *h*, *E* + *v*)
[F3].

### 4.3 The line-of-fire test

Once per frame at most, when a fire action asks for it [F5]:

1. Both **marks** (enemy, non-enemy) are cleared; origin **p** and direction **d** are 4.2's.
2. The range is 50 when the stalker has no enemy (`X` 8.1 `best_enemy`), else max(50, distance to the enemy + 1).
3. A ray of that range is cast from **p** along **d** with the engine's object-space ray query (its two settings 1
   and 3; **believed**: dynamic objects and the level). For each hit in order: a value *k*, starting at 1, is
   multiplied by the hit's pass-through factor (**believed**: the transparency of what the ray passes, as in `CV`); a living object hit
   (an entity) sets the enemy mark when the stalker's relation to it is enemy (codes 2 or 3, `characters-scope` CH-3),
   otherwise the non-enemy mark, and the ray stops; another object, or the level's geometry, lets the ray go on
   while *k* is above the stalker's `transparency_threshold` (of its danger vision set when its mental state is
   danger, else of its free set, `CV`; **believed**: the owner of the visual memory the test reads is the stalker)
   and stops it otherwise.
4. Unless both marks are set, the same is repeated with the directions dir(*H* − π/16, *E*), dir(*H* + π/16, *E*),
   dir(*H*, *E* − π/16), dir(*H*, *E* + π/16) of **d**'s heading *H* and elevation *E*, stopping as soon as both marks
   are set. Marks accumulate over the rays.

Fire (2.5) releases the trigger when the non-enemy mark is set.

### 4.4 The stalker's dispersion term

The term *H* of `WD` 1.1 for a stalker holder is [F6, K3]

    H = k × f × f32(π/180)

- *f*, the **dispersion factor**, set at the stalker's spawn (not at its reinitialisation) from its character's rank
  *r* (`characters-scope` CH-2): *f* = *e* + (*e* − *n*) × (1 − clamp(*r*, 0, 100) × 0.01), *n* =
  `dispersion_novice_k`, *e* = `dispersion_experienced_k`. With the shipped 1.0 and 0.1, *f* = 0.1 for rank 100 and
  above, and *f* < 0 for ranks below 89 (−0.8 at rank 0) (**derived**) [E2].
- *k*, by the stalker's current body state and movement type (`SMV` 3.4):
  - walking: `disp_walk_stand` upright, `disp_walk_crouch` crouched; running: `disp_run_stand`, `disp_run_crouch`;
  - otherwise (standing still; also, whatever the movement type, when the path-building state is 8 and its paths are
    up to date, `SMV` 4): when the **aiming test** holds, `disp_stand_stand` upright and `disp_stand_crouch` crouched;
    when it does not, `disp_stand_stand_zoom` and `disp_stand_crouch_zoom`.
- The **aiming test**: the stalker has an item in its active slot; it is standing still, or crouched, or its path is
  completed and up to date; and the handler state is one of 9, 10, 13 – 17, 21 – 24 (the aims, reloads, fire and queue
  waits, 2.4) [F6, A8]. This is also `CV` 3.2's test.

`accuracy()` (`X` 10.2) returns *H* [F6]. So a stalker aiming or firing while still has the larger `disp_stand_*`
values, and one idle while still the smaller `_zoom` values (**derived**). How `WD` uses a negative *H* is `WD`'s
(**unestablished** here).

### 4.5 The stalker's shot effect

Each stalker has a shot effect of its own, of the kind of `RC` 2 (the same values, flags and generator), made with the
stalker [F3, U2]:

- **Set-up**: each time a weapon is taken (2.6): *M* = |`cam_max_angle`|, *f* = |`cam_dispertion_frac`|, *Mh* =
  `cam_max_angle_horz`, *Sh* = `cam_step_angle_horz`, *R* = |`cam_relax_speed_ai`| (as converted, `RC` 1.1: the
  converted `cam_relax_speed` when absent) [U2].
- **A shot** (the holder told of the shot, `WF` 6.2 step 2): if its seed mark is 0, the generator state and the seed
  mark both become the stalker's **seed**, a value no code of the stalker writes (**unestablished**: whatever its
  memory holds); then the kick of `RC` 4 with *a* = *n* × `cam_dispersion_inc` + `cam_dispersion` of the firing
  weapon (*n* its counter, `WF` 3.2) [F4]. There is no mode flag handling: the effect stays active after each kick
  (**derived**).
- **Relaxation**: at the end of each client update of a living stalker, while the effect is active: `RC` 5's
  relaxation with *dt* the frame time [F4].
- **What it changes**: the direction of 4.2 (cases 3, 5, 6) and the bone turning: `SMV` 6.5's extra heading is −*h*
  and its extra pitch −*v* while the effect is active, 0 otherwise [F3].

## 5. Throwing

The stalker keeps a **throw target** **T**, set by the actions that throw (`SP` 3.6 and the combat actions of CH-18):
setting it keeps the computed throw valid only when the new target is within 0.1 m of the previous one [T1]. The
**throw** is brought up to date when the stalker's fire origin or force is asked for with a missile in the hands (4.2
case 2; `TH` 5 step 2): unless it is valid and the stalker's position and forward axis are each within 0.001 (per
component) of those of its last computation, then [T1]:

1. the position and forward axis are remembered and the throw marked valid;
2. **P** = the sight eye's position (`CV` 3.1); **D** = **T** − **P**; *g* = the physics world's gravity (**believed**);
3. *t* = √(2 |**D**| / *g*); **v** = (**D**.x / *t*, **D**.y / *t* + 0.5 *g t*, **D**.z / *t*);
4. the **force** = |**v**|, the throw direction = **v** / |**v**|, the throw position = **P**.

The stalker's force is this value (`TH` 5's "a holder that is not the player supplies a force of its own"; the
stalker answers no to the constant-force test) [T1]. How the throwable uses position, direction and force is `TH` 5
and PH-17's.

A missile goal 16 (`fire1` on a grenade or the bolt) plans show (when needed), fire 27, threaten 28, 29, 30 (**derived**,
2.4): fire presses `wpn_fire` until the throwable is in throw begin (3); its finish releases it; threaten releases it
again from 2,000 ms after its start; 29 waits for throw act (5) to be followed by throw end (6); 30 then stays current.
What the throwable does with the presses and releases is `TH` 3, 5's.

## 6. Reloading and ammunition

### 6.1 Reloading

Reloading is planned by 2.4 (13, 15) when the weapon is not ready (14 false: jammed, empty or reloading) or not full
(goal 27), and run by 2.5; the reload itself is `WR`'s. A jammed weapon is reloaded the same way (`WM` 5.1; **derived**).

### 6.2 Replacement ammunition

A stalker whose trader flags (`sav` 7.4.2, `SC` 4.6) have bit 0 set when it comes online gets ammunition back [U3]:
when, while it is alive, an ammunition box leaves its inventory (for example the empty box `WR` drops) and the box is
empty or lacks the useful flag (`SI` 8.3), then:

1. a new item of the box's section is created at the stalker's position and level vertex with the stalker as its holder
   (**believed**: a full box, as created from its section);
2. the stalker records the section and its `box_size`; this record is `SI` 7.2's "further count": `get_ammo_total()`
   with the further count adds that `box_size` while the record is set;
3. the record is cleared when the stalker takes an ammunition box of that section that has rounds and the useful flag.

So stalkers with bit 0 never run out of rounds of a type they have used (**derived**). In `spawns\all.spawn` 1,071 of
the 1,073 stalker records have bit 0 set (`SC` 4.6), which this settles as **believed** "ammunition is replaced".

## 7. Changing weapons

The best weapon is `SI` 8.4's. A goal on a weapon other than the one in the hands plans hide on the item in the hands,
then show on the new one (2.7); the torso plays the holstering and drawing of `SM` 6.3 (hand states 5, 4) (**derived**).
The stalker's planner actions that renew the best weapon are `SP` 3's and CH-18's.

## 8. Ready to kill

The stalker is **ready to kill** when it has a best weapon (as last chosen, not renewed), that weapon is the item in its
active slot, and the weapon passes `WM` 5.1's first readiness test (not jammed, rounds in the magazine, hand state 0, 1
or 2) [F7]. A second form also requires more than half the magazine (rounds > magazine size / 2, whole-number
division) [F7]. Both are read by the root planner's combat side (**believed**: the evaluators of `W` 9's `property_ready_to_kill`
and of a similar property; CH-18's) [F7]. This settles `WM` 5.1's first test.

## 9. Scripts

### 9.1 `state_mgr_weapon.script`

Each state of `state_lib.script` names a weapon mode: `strapped` (42 states), `unstrapped` (25), `fire` (9),
`sniper_fire` (2), `none` (15), `drop` (5), or none (4) [X2]. The state manager's planner (`state_mgr_goap.script`,
property 11 "weapon" and properties 12 – 20) uses these evaluators and actions of the script [X1]:

- **strappable weapon**: a weapon of the script class ids `wpn_vintorez_s`, `wpn_ak74_s`, `wpn_lr300_s`,
  `wpn_shotgun_s`, `wpn_bm16_s`, `wpn_svd_s`, `wpn_svu_s`, `wpn_rpg7_s`, `wpn_val_s`, `wpn_groza_s`.
- **weapon** (property 11) holds when the target state has no weapon mode, or the best weapon is not a weapon; or the
  mode is `strapped` and either the best weapon is strappable and `weapon_strapped()`, or it is not strappable and the
  stalker has no active item; or the mode is `unstrapped`, `fire` or `sniper_fire`, `weapon_unstrapped()` holds and
  the active item is the best weapon; or the mode is `none` or `drop` and there is no active item.
- **weapon locked** (12): neither `weapon_unstrapped()` nor `weapon_strapped()`; it locks the state manager.
- **strapped now** (14): the best weapon is not a weapon, or `weapon_strapped()`, or it is not strappable and there is
  no active item; **unstrapped now** (16): `weapon_unstrapped()` and the active item is the best weapon; **none now**
  (18): no active item.
- **unstrap** action: `set_item(s, w)` with *s* = `aim1` when the target state's mental state is danger, its movement
  stand and it has no animation, else `idle`; *w* the item in the state's `weapon_slot`, or the best weapon.
- **strap** action: `set_item(strap, w)` for a strappable *w*, else `set_item(idle, nil)` (all items put away).
- **none** action: `set_item(idle, nil)`; **drop** action: `set_item(drop, w)` for a strappable *w*, else
  `set_item(idle, nil)`.
- `get_queue_params` returns 3 and 1,000 [X1].

### 9.2 The weapon part of `state_mgr.script`

Its end action, each run, when the best weapon is a weapon [X1]:

- mode `fire` or `sniper_fire`, with a look object that the stalker sees and that is not a stalker or is an enemy, and
  is alive: `fire`: `set_item(fire1, best, 3, 1000)` (queue 3, interval 1,000 ms); `sniper_fire`:
  `set_item(fire1, best, 1, max(1500, distance × 20))` (interval in ms; at or below 1,500 the value 1,500). A look
  object that does not qualify: `set_item(idle, best)`. A look object that no longer exists is forgotten.
- with a look position and no look object: as above with interval 3,000 for `sniper_fire` and 3, 1,000 for `fire`;
- otherwise `set_item(fire1, best)` (the defaults of `X` 10.1) for the state `psy_shoot`, else `set_item(idle, best)`;
- mode `unstrapped`: `set_item(s, best)` with *s* as for the unstrap action.

Other shipped scripts call `set_item` too (`xr_assistance`, `xr_bodyguard`, `xr_comm_ptr`, `xr_rest`, `xr_robbers`,
`xr_sos`); what they ask is their schemes' [X1].

## 10. Worked example: novices at the Rookie Village campfire

The novices of class `esc_stalker_novice` carry `wpn_bm16` (animation slot 3, strap keys) or `wpn_pm` (slot 1, no
strap keys) (`WA` 9) [E1]. The campfire states (`sit`, `sit_ass`, `sit_knee`, `eat_*`, `guitar`, …) have weapon mode
`strapped` (`SM` 12) [X2].

1. **Shotgun in the hands** (after a state with weapon mode `unstrapped`). The state manager's strap action asks `set_item(strap, bm16)`; the goal
   is bm16.21. The plan is strapping (3), strapping to idle (4), idle strapped (7). Action 3: mark 3 true, the torso
   plays `norm_torso_3_strap_0` (20 keys at speed 1, **derived** about 0.67 s); at its end mark 2 becomes true, so
   `weapon_strapped()` and `WA`'s strapped mark follow (`WA` 3, 5: the shotgun moves to the back). Action 4 plays
   `norm_torso_3_strap_1` (25 keys, about 0.83 s); at its end mark 3 is false; action 7 then stays current.
   `weapon_strapped()` is false during 3 and 4 (states 3, 4), true after, and the state manager's "weapon" property
   (9.1) then holds [A6, A8, X1, E1].
2. **Pistol.** The PM is not strappable (script and `WA` 1.2): the strap action asks `set_item(idle, nil)`; the goal is
   none.20; the plan is hide (1) on the PM, then none.8. Hide asks for no slot; the PM puts itself away and the active
   slot becomes none at the next inventory update (`AS` 3, 3.1); "weapon" holds once there is no active item [H6, A3,
   X1].
3. **Dispersion.** A novice with rank 140 (`esc_stalker_novice_default1`) has *f* = 0.1; standing still with the
   aiming test holding (4.4), its term is 4 × 0.1 × π/180 = 0.0069813; still and not aiming 1.5 × 0.1 × π/180 = 0.0026180. A rank-40 character walking
   upright has *f* = −0.44 and the term −0.0614356 [D5, E2].
4. **If a bandit appears 20 m away** and combat takes over (CH-18): with the shotgun (type 7) the request is queue 1 – 1,
   interval 750 – 1,250 ms (4.1); the handler plans unstrapping (5, 6), an aim (500 ms), then fire (2.7).

## 11. Settlements

- `WA` 3: fact 2 is mark 2 (section 3); its upkeep is section 3.
- `X` 10.2: the handler states 3 – 6 are strapping, strapping to idle, unstrapping, unstrapping to idle (2.4).
- `SM` 6.3 – 6.5: the action numbers are this specification's (2.4); 9, 10, 23, 24, 11, 12 aim, 17, 18 fire, 21, 22
  queue waits, 13 – 16 reloads.
- `CV` 3.2: the 11 ids are the aims 9, 10, 23, 24, the reloads 13 – 16, fire 17 and the queue waits 21, 22.
- `SMV` 6.5: the extra heading and pitch are the stalker's shot effect's −*h* and −*v* (4.5).
- `WF` 1: the queue-done flag is read by the handler's queue properties (2.3) and cleared by aims and queue waits (2.5).
- `WF` 6.1, `WD` 1.4, `RC` 8, `TH` 5 step 2: sections 4.2, 4.4, 4.5, 5.
- `WM` 5.1: the first test is section 8's.
- `SI` 7.2: the further count is section 6.2's record.
- `SC` 4.6: bit 0 of the trader flags turns on 6.2 (**believed** its only use).

## 12. Unestablished and believed

- What `reload` (2, 3) and actions 18 – 22 do as `set_item` goals; what the stalker does with an unreachable goal (2.2,
  2.4).
- The value and meaning of the global flag that defers the handler's update (2.1); that the client update runs once
  per frame.
- Mark 35's other uses (2.3).
- The ray kinds and the pass-through factor of the line-of-fire test (4.3).
- The stalker's shot seed (4.5); how `WD` treats a negative term (4.4).
- That *g* in 5 is the physics world's gravity.
- That the replacement box is full, and that the trader-flags bit has no other use (6.2).
- That removal of an item's entries happens as 2.6 says.
- That `m_izgoy` is never created (1.3).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binary `bin\xrGame.dll` (and the names of all shipped binaries searched for the keys of 1.3).
- Data examined: the `system.ltx` tree (stalker, monster and weapon sections, `[ranks_properties]`), the character
  descriptions of `config\gameplay\`, the scripts `state_mgr_weapon`, `state_mgr`, `state_mgr_goap`, `state_lib` and the
  other callers of `set_item`, `actors\stalker_animation.omf` (key counts and speeds).
- Analysis: static analysis (headless decompilation and instruction listings with Ghidra; tables of virtual functions
  from run-time type information) of the stalker's reload and spawn, the item handler's planner (its set-up, the
  evaluators and actions added per weapon and missile, their conditions, effects and delays read from the instruction
  listing with a stack tracker), the goal conversion, its update path, the actions' start, run and finish, the
  stalker's fire origin and direction, dispersion term, shot effect, throw computation and line-of-fire rays, the
  queue choice of the combat actions, the item take and loss steps, the ready-to-kill tests. Constants read from the
  binary. No execution or debugging; the game was not run.
- The checks in `checks/stalker-weapons/` reproduce every fact (`checks.py`, with `plan.py`, `emu.py`, `mot.py`,
  reusing `checks/use-action/` and `checks/weapons-scope/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Item lost (2.6): when the lost item is the goal's object (**believed** from the comparison of the goal's object id
  with the item's id), the handler also sets marks 6, 7, 35, 2 and 3 false and sets the goal to idle with no object,
  queue sizes and intervals 0, before removing the item's entries; 2.6 and the mark-35 list (2.3) omit this.
- Item taken and lost (2.6): a torch entering the inventory of a living stalker is switched on, and the loss step
  runs the same switch with off while the stalker is alive (whether it takes effect after the inventory's own step
  has removed the torch is unestablished); 2.6's "other items add nothing" omits this.
- `state_mgr.script` (9.2): when the target state changes from one with weapon mode `fire` or `sniper_fire` to one
  without, `set_item(s, w)` is called at once, with *s* and *w* as for the unstrap action (9.1) of the new state.
- `state_mgr_weapon.script` (9.1): the target-mode evaluators (13 strapped, 15 unstrapped or `fire` or
  `sniper_fire`, 17 none, 19 drop, 20 `fire` or `sniper_fire`: each true when the target state's weapon mode is
  that) are not listed; the state manager's lock also holds, whatever the weapon, while its own `combat` or `alife` mark is set.
- `SM` 6.3's reload kind (which value of the weapon selects `reload_` 0, 1 or 2), deferred to this specification, is
  not settled.
