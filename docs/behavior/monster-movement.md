# Monster movement and motions

Behaviour specification CH-12 of `docs/behavior/characters-scope.md` (cited as `scope`; its sections 1.2, 1.6, 2.2, 5
and 8, with its "Gaps found in review", neither of which concerns this part), for S.T.A.L.K.E.R.: Shadow of Chernobyl
(Russian edition): how a monster moves, paths, turns and which motions it plays. It covers the movement keys of the
monster sections (`Velocity_*`, `Accel_*`, the movement factors, `MinSpeed`, `MaxSpeed`), the **velocity entries** made
from them and the travel table a monster's path is built with, each kind's **motion table** (the motions of the files
under `meshes\monsters\` and the visuals' own, by role), the choice of a motion for each **action** and speed (actions,
replacements, transitions, turning in place, speed chains), the monster's speed and its acceleration, the path a
monster follows and the velocity masks by action, the turning of its body (heading and pitch), how a chosen motion is
played, the giant's step effect (`step_effector_*`), and what the monster scripts (`mob_state_mgr` and the monster
schemes) ask of this part. The worked examples are a dog of the first level and the variant counts of the first level's kinds (section 13).

Builds on (not repeated; cited by name and section):

- `docs/behavior/stalker-movement.md` (cited as **SM**): the **travel entry** (a code, a speed, a path turn rate and a
  body turn rate, 2), the **detail path** with its wanted and allowed masks, candidates, shortest choice and points
  carrying travel codes (5), walking along it at a speed *v* (6.1), the heading and pitch conventions and the
  per-frame angle step (conventions, 6.4). A monster's path is built and walked by the same routines.
- `docs/behavior/character-paths.md` (**CP**): the path pipeline (6), the level path and accessibility (3 – 5).
- `docs/behavior/character-bodies.md` (**CB**): a walking creature's body (3; monsters walk by SM 6.1, 3.1).
- `docs/behavior/motion-playback.md` (**TC1**): starting a cycle on a partition with mixing (3), a playback's speed and
  time (2), the notification at a motion's end (5.2).
- `docs/formats/skeletal-motions.md` (**SKM**): motion definitions, their speed (2), partitions (4.3);
  `docs/formats/skeleton-ogf.md`: chunk 19 (the motion files a model uses) and chunks 14, 15 (its own motions).
- `docs/behavior/script-api-scripted-actions.md` (**V**): the monster moves `walk_fwd` 0, `walk_bkwd` 1, `run_fwd` 2,
  `drag` 3, `steal` 5, speed `force` 1 (its 3 and 4.2), the monster animations `stand_idle` 0 … `turn` 8 (4.5).
- `docs/behavior/original-determinism.md` 2.2: the shared random generator.
- `docs/formats/ltx-config.md`: reading a missing key is fatal; `docs/behavior/console-log.md` 3.8: a failed check is
  a fatal error.
- `docs/behavior/monster-behaviour.md` (**monster behaviour**, CH-22): the states that choose an action, a target,
  the acceleration and braking, and the special parameters.
- Not approved, cited by name: monster abilities CH-23 (invisibility, flying, the controller's own movement); script control CH-24; hits and death CH-21;
  stalker motions CH-11 (the step manager).

Conventions:

- **Monster**: an object of an `SM_` class id (`scope` conventions). **Kind**: its class id. `SM_DOG_P` (psy dog) and
  `SM_DOG_F` (its phantom) load as the pseudo-dog `SM_P_DOG` does [MM-7]. Rats are not monsters here: their sections
  (`m_rat_e`, `rat_group`) have the class ids `AI_RAT` and `AI_RAT_G`, and `spawns\all.spawn` has no record of
  either [MM-34].
- **Action** *n*: the movement-and-motion request a monster's behaviour (CH-22) or a script (V) makes, by number: 0
  stand idle, 1 sit idle, 2 lie idle, 3 walk, 4 walk backward, 5 run, 6 eat, 7 sleep, 8 rest, 9 drag, 10 attack,
  11 steal, 12 look around (names from V's mappings, 9.1) [MM-15].
- **Role** *n*: a slot of a kind's motion table (section 4); the role numbers are the program's, the glosses (walk,
  turn left, …) are readings of the prefixes and of the uses below.
- **Heading** and **pitch** as SM (conventions): the heading of a horizontal direction (*dx*, *dz*) is atan2(*dx*,
  *dz*); a positive pitch looks down. Angles in radians; "normalised" means brought into [−π, π].
- **Scheduled update**: the monster's AI update (when it is alive and its behaviour runs, CH-22); **frame**: each
  rendered frame of the online monster, *dt* its duration in seconds (from the frame time in milliseconds).
- **Path moving**: the monster's path building is switched on (section 8.1), its detail path has a current point that
  is not the last, and its movement is enabled (**believed**: SM's movement-enabled flag) [MM-16].
- Each fact is **static** (from static analysis of the shipped `bin\xrGame.dll`, 6,246,400 bytes, MD5
  `19938b4b9fa11e3b4b6462ce7e7a12ac`, and of `bin\xrCore.dll` for one reading rule; nothing was run), **measured**
  (from game data or the shipped scripts' text), **derived** (follows from stated facts), **believed** (with the reason)
  or **unestablished**. Every fact carries a check label [MM-*n*] of `checks/monster-movement/checks.py` in the dirty
  workspace.

## 1. Data (measured)

### 1.1 The keys of the sections

The 68 monster sections (`scope` 1.2) take their movement keys from 15 base sections, one per kind; no other
monster section sets a CH-12 key of its own [MM-1]. Values (the five numbers of a `Velocity_*` key as the program
reads them, 2.1: speed, body turn rate, path turn rate, minimum and maximum factor) [MM-1, MM-4]:

| Base section (kind) | `Velocity_Stand` | `Velocity_WalkFwdNormal` | `Velocity_RunFwdNormal` | `Velocity_WalkFwdDamaged` | `Velocity_RunFwdDamaged` | `Velocity_Steal` | `Velocity_Drag` | `Accel_Calm`, `Accel_Aggressive` |
|---|---|---|---|---|---|---|---|---|
| `m_dog_e` (SM_DOG_S) | 0, 2, 2, 1, 1 | 1.45, 3, 3, 0.2, 1.5 | 6.3, 2.6, 2.6, 0.21, 1 | 1.3, 1, 1, 0.2, 1 | 4.5, 1, 1, 0.18, 1 | 1.5, 3, 3, 1, 1 | 0.6, 3, 3, 1, 1 | 2.5, 14.5 |
| `m_pseudodog_e` (SM_P_DOG) | 0, 1.4, 1.4, 1, 1 | 5, 2, 2, 0.1, 1 | 6.6, 2, 2, 0.05, 1 | 2.2, 3, 3, 0.1, 2.2 | 4.3, 2, 2, 0.5, 1 | 1.6, 3, 3, 1, 1 | 0.6, 0.8, 0.8, 1, 1 | 2.5, 14.5 |
| `m_boar_e` (SM_BOARW) | 0, 1.4, 1.4, 1, 1 | 1.75, 2.5, 2.5, 0.02, 3 | 6.5, 3.5, 3.5, 0.4, 1 | 1.3, 2.5, 2.5, 0.2, 2 | 4.5, 3, 3, 0.2, 1 | 1.5, 3, 3, 1, 1 | −1, 1, 1, 1, 1 | 2.5, 6.5 |
| `m_flesh_e` (SM_FLESH) | 0, 1.79, 1.79, 1, 0 | 1.5, 2, 2, 0.2, 2 | 5.2, 2.5, 2.5, 0.2, 1 | 1.2, 1.14, 1.14, 0.2, 2 | 5.5, 3, 3, 0.3, 1 | 1.3, 2.14, 2.14, 1, 1 | 1.5, 2.14, 2.14, 1, 1 | 2.5, 8.5 |
| `m_bloodsucker_e` (SM_BLOOD) | 0, 3.05, 3.05, 1, 1 | 2.15, 3.5, 3.5, 0.2, 2 | 5.84, 4, 4, 0.5, 1 | 1.4, 4, 4, 0.2, 2 | 1.9, 3, 3, 0.5, 1 | 0.7, 3, 3, 1, 1 | 1.5, 3, 3, 1, 1 | 2.5, 20 |
| `m_burer_e` (SM_BURER) | 0, 6, 6, 0.2, 0.5 | 1.6, 3, 3, 0.02, 1.5 | 5, 2.5, 2.5, 0.2, 1 | 1, 3, 3, 0.5, 2 | 3.5, 3, 3, 0.2, 1 | 1.5, 3, 3, 1, 1 | 1, 3, 3, 1, 1 | 1.5, 200 |
| `m_cat_e` (SM_CAT_S) | 0, 3, 3, 1, 1 | 1.2, 1.5, 1.5, 0.2, 2 | 7.5, 2.5, 2.5, 0.2, 1 | 1.2, 2.14, 2.14, 0.2, 2 | 4.5, 3, 3, 0.2, 1 | 1.3, 2.14, 2.14, 1, 1 | 1.5, 2.14, 2.14, 1, 1 | 1.5, 4.5 |
| `m_chimera_e` (SM_CHIMS) | 0, 1.4, 1.4, 1, 1 | 2.3, 1.2, 1.2, 0.02, 3 | 10, 2.5, 2.5, 0.2, 1 | 2, 2, 2, 0.5, 2 | 5, 4, 4, 0.2, 1 | 1.5, 2, 2, 1, 1 | 1, 3, 3, 1, 1 | 3.5, 9.5 |
| `m_controller_e` (SM_CONTR) | 0, 2.4, 2.4, 1, 1 | 0.9, 6, 6, 0.02, 2 | 6, 4.6, 4.6, 0.25, 1 | 0.7, 6, 6, 0.5, 2 | 4, 4, 4, 0.2, 1 | 0.7, 1.3, 1.3, 1, 1 | −5, 0.01, 0.01, 1, 1 | 2.5, 12.5 |
| `m_gigant_e` (SM_GIANT) | 0, 6, 6, 1, 1 | 4.2, 4, 4, 0.1, 2.5 | 11, 4, 4, 0.2, 1 | 2.5, 3, 3, 0.5, 1.5 | 6, 4, 4, 0.2, 1 | 1.5, 3, 3, 1, 1 | 1, 3, 3, 1, 1 | 1.5, 15.5 |
| `m_fracture_e` (SM_IZLOM) | 0, 1.4, 1.4, 1, 1 | 0.9, 2.5, 2.5, 0.02, 2 | 3, 3.5, 3.5, 0.4, 1 | 0.7, 3, 3, 0.2, 2 | 5, 3, 3, 0.2, 1 | 1.5, 3, 3, 1, 1 | 1, 3, 3, 1, 1 | 2.5, 7.5 |
| `m_poltergeist_e` (SM_POLTR) | 0, 5, 5, 0.2, 0.5 | 1.7, 2, 2, 0.2, 2 | 4, 3, 3, 0.4, 1 | 1.5, 3, 3, 0.8, 2 | 2.5, 3.2, 3.2, 0.4, 1 | 1.5, 3, 3, 1, 1 | 0.6, 3, 3, 1, 1 | 2.5, 3 |
| `m_snork_e` (SM_SNORK) | 0, 2.4, 2.4, 1, 1 | 1.05, 1, 1, 0.02, 2 | 3.2, 3.5, 3.5, 0.4, 1 | 0.9, 1, 1, 0.02, 2 | 1.7, 2, 2, 0.2, 1 | 1.5, 3, 3, 1, 1 | 1, 1, 1, 1, 1 | 2.5, 12 |
| `m_tushkano_e` (SM_TUSHK) | 0, 3.5, 3.5, 1, 1 | 1, 7.5, 7.5, 0.02, 1.8 | 5, 3.5, 3.5, 0.3, 1 | 1, 4.5, 4.5, 0.2, 1.8 | 3, 3, 3, 0.5, 1 | 1.5, 3, 3, 1, 1 | 1, 3, 3, 1, 1 | 2.5, 7.5 |
| `m_zombie_e` (SM_ZOMBI) | 0, 1.4, 1.4, 1, 1 | 0.9, 0.6, 0.6, 0.02, 2 | 1.7, 3, 3, 0.4, 1 | 0.7, 3, 0.8, 0.2, 2 | 1.5, 3, 3, 0.2, 1 | 1.5, 3, 3, 1, 1 | 1, 3, 3, 1, 1 | 2.5, 7.5 |

`Velocity_Stand` of `m_flesh_e` is written `0, 1.79, 1.79 1, 1` (a comma missing): read as four items, its path turn
rate is 1.79 and its maximum factor 0 (2.1) [MM-4]. The chimera also has `Velocity_Walk_Upper = 0.5, 1.2, 1.2, 0.02,
2.0` and the controller `Velocity_MoveFwd = 5.0, 0.01, 0.01, 1, 1` and `Velocity_MoveBkwd = -5.0, 0.01, 0.01, 1, 1`
(2.3) [MM-1]. Every base section also has `Accel_Generic = 1.5`, `MinSpeed` (1.0 or 2.0) and `MaxSpeed` (1.5, 4.5 or
5.0) [MM-1]. The giant's base section has `step_effector_time = 0.5`, `step_effector_amplitude = 1.5` and
`step_effector_period_number = 5.0` (section 11) [MM-1].

### 1.2 Keys the program does not read

`Accel_Generic`, `MinSpeed`, `MaxSpeed` and the thirteen movement factors (`WalkFactor`, `WalkBackFactor`,
`RunFactor`, `RunBackFactor`, `WalkFreeFactor`, `RunFreeFactor`, `PanicFactor`, `CrouchFactor`, `DamagedWalkFactor`,
`DamagedRunFactor`, `DamagedWalkFreeFactor`, `DamagedRunFreeFactor`, `DamagedPanicFactor`) are not named in `xrGame.dll` (`scope`
conventions) [MM-2]; no composed reading of them was found (**believed** not read). The factors occur only in the
sections of `m_bandit.ltx`, `m_army.ltx`, `m_fraction.ltx` and `m_person.ltx` (stalker classes), not in any monster
section; `MaxSpeed` carries the comment "option for ALife Simulator" [MM-2].

### 1.3 Motion files

`meshes\monsters\` holds 9 motion files: `_dog_animation`, `bloodsucker_animations`, `burer_animation`,
`dog_animation`, `kontroller`, `psevdodog_animation`, `psevdogigant_animation`, `rat_animation`, `zombi_animation`
(`.omf`) [MM-32]. A monster's motions are its visual's own (chunks 14, 15) followed by those of the files its chunk 19
names. On the first level (`l01_escape`, `scope` 1.1) the records' visuals are `monsters\dog\dog` (33 dogs),
`dog_white` (10), `dog_red` (3), `dog_bulterier` (2); `monsters\mutant_boar\mutant_boar` (10 boars);
`monsters\flesh\flesh` (8 fleshes); `monsters\pseudodog\pseudodog` (2 pseudo-dogs) [MM-32]. Of these, `dog_red`,
`dog_white` and `dog_bulterier` name `monsters\dog_animation`; the others name no file and carry their motions themselves [MM-32].

## 2. Velocity entries (static)

### 2.1 Reading

When a monster's section is loaded, its movement reads eight keys, each giving one **velocity entry** with a code
[MM-3]:

| Code | Key | Code | Key |
|---|---|---|---|
| 0x10 | `Velocity_Stand` | 0x40 | `Velocity_RunFwdDamaged` |
| 0x08 | `Velocity_WalkFwdNormal` | 0x80 | `Velocity_Steal` |
| 0x04 | `Velocity_RunFwdNormal` | 0x100 | `Velocity_Drag` |
| 0x20 | `Velocity_WalkFwdDamaged` | 0x400 | `Velocity_RunAttack` (CH-22's key) |

<!-- spec-lint: constant -->

Each key is read only when present; a missing key gives the entry speed 0, turn rates 0 and factors 1 [MM-3]. A
present value is split at commas into items 0 … 4, each read as a number by the C library's `atof` (leading white space
skipped, the leading number taken, text after it ignored; no number: 0); an item past the last comma is empty and
reads 0 [MM-3, MM-4]. The entry is: **speed** = item 0, **body turn rate** = item 1, **path turn
rate** = item 2, **minimum factor** = item 3, **maximum factor** = item 4 (the sections' comment names them `linear |
angular_real | angular_path | min | max`) [MM-3, MM-1]. Then a ninth entry with code 0x02 is added: all zeros, factors 1
(the **zero entry**; no key) [MM-3].

### 2.2 Use

Every entry is stored twice [MM-3, MM-5]:

- in the monster's **travel table** (SM 2's kind of table) as a travel entry with that code, speed, path turn rate
  and body turn rate; the detail path's candidates and points (SM 5) are drawn from it;
- in the monster's velocity storage with all five numbers; the motion table (4.1) copies an entry's five numbers into
  each role that names its code.

### 2.3 Entries of single kinds

The chimera reads `Velocity_Walk_Upper` and the controller `Velocity_MoveFwd` and `Velocity_MoveBkwd` the same way but
without a presence test (a missing key is fatal) and keep them apart from the table [MM-10]; the chimera's role 54
(4.2) takes `Velocity_Walk_Upper`'s numbers. At their reinitialisation, by the reading of 2.1: the chimera adds
`Velocity_JumpGround` (code 0x4000), and a travel entry of code 0x2000 from numbers of its own (**unestablished**
which); the giant (`Velocity_JumpPrepare`, 0x2000, and `Velocity_JumpGround`, 0x4000) and the snork
(`Velocity_JumpGround`) under a condition of the monster's state that is **unestablished**; the bloodsucker and the poltergeist add an entry
of code 0x200 from `Velocity_Invisible_Linear` and `Velocity_Invisible_Angular` [MM-10]. Their use is CH-22's (jumps)
and CH-23's (invisibility, flying); 8.2 says how code 0x200 is selected.

### 2.4 Accelerations

Each kind reads `Accel_Calm` and `Accel_Aggressive` (without a presence test) as its **calm** and **aggressive**
acceleration (m/s²) [MM-6]. `Accel_Generic` is not read (1.2).

## 3. The scheduled update (static)

At each scheduled update of a monster that is alive and not held by a script (CH-24), in this order [MM-11]:

1. The **special parameters** (a set of bits the behaviour may set, 5.2) are cleared, and so are the flags
   **acceleration on** and **braking on** [MM-11].
2. The monster's memory is updated (CH-15) and its **damaged** flag is set: health below the monster's damaged
   threshold (CH-22's `DamagedThreshold`; **believed**: the value that key gives) [MM-13].
3. The behaviour (CH-22) runs: it sets the requested **action**, the path target (8.1), and may switch acceleration on
   with a type (calm or aggressive), braking on, and special parameters [MM-11].
4. The **velocity masks** are set from the action (8.2) [MM-11, MM-12].

A script holding the monster sets the action from its move or animation part (V; the mapping is section 9.1) and the
velocity masks are then set the same way (8.2) [MM-15].

## 4. Motion tables (static)

### 4.1 How a table is made

When a monster's section is loaded, its kind fills a table of **roles**: each has a motion **prefix**, a **variant**
(a fixed number, or random), a **position** (0 standing, 1 sitting, 2 lying, 3 upright: the chimera's stance on its hind
legs) and a velocity entry's five numbers (2.2) [MM-9]. A role set twice keeps the later [MM-9]. The kind also gives
[MM-9]:

- **actions → roles**: the role each action 0 … 12 plays;
- **replacements**: pairs (role *a* → role *b*) with a flag: while the flag is set, *a* is played as *b*. The flags are
  **damaged** (section 3) and **run-look left** and **run-look right** (5.6);
- **speed chains**: lists of roles among which the speed picks one (5.5); a kind's chains are given as pairs (first,
  second), each a list of two roles;
- **transitions**: (from, to, via, chained): from and to are each a role or a position; when the motion changes from
  one matching *from* to one matching *to*, the role *via* is played first (5.4).

At the monster's reinitialisation (each time it comes online) every role's **variant count** is set: the number of
motions named prefix + `0`, prefix + `1`, … present in the model, counting from 0 until the first missing number
[MM-9]. A role with none writes `Error! No animation: <prefix> for monster <section>` to the log and is a fatal error
(the failed check `count != 0`) [MM-9].

The table has 62 places, roles 0 … 61, each **empty** until the kind sets that role; the variant counting skips empty
places [MM-36]. Every role a kind's tables (4.2) name is below 62 [MM-36].

### 4.2 The tables

The tables list the roles in the order the kind adds them [MM-8]. The velocity column names the key of the entry the
role copies ("zero": the zero entry of 2.1).

#### `SM_DOG_S`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 26 | `stand_eat_` | random | standing | zero |
| 27 | `lie_sleep_` | random | lying | zero |
| 4 | `lie_idle_` | random | lying | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 20 | `stand_run_turn_left_` | random | standing | `Velocity_RunFwdNormal` |
| 21 | `stand_run_turn_right_` | random | standing | `Velocity_RunFwdNormal` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 46 | `stand_threaten_` | random | standing | zero |
| 12 | `sit_lie_down_` | random | sitting | zero |
| 7 | `stand_sit_down_` | random | standing | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 13 | `lie_to_sit_` | random | lying | zero |
| 39 | `stand_jump_left_` | random | standing | zero |
| 40 | `stand_jump_right_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 3, 2 → 4, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 27, 8 → 3, 9 → 29, 10 → 23, 11 → 35, 12 → 0.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged), 19 → 20 (run-look left), 19 → 21 (run-look right).
Speed chains: 15, 19, 15, 20, 15, 21, 42, 43.
Transitions: position sitting to position lying via 12; position standing to position sitting via 7; position sitting to position standing via 10; position lying to position sitting via 13.

#### `SM_P_DOG` (also `SM_DOG_P` and `SM_DOG_F`)

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 26 | `stand_eat_` | random | standing | zero |
| 27 | `lie_sleep_` | random | lying | zero |
| 4 | `lie_idle_` | random | lying | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 44 | `stand_sniff_` | random | standing | zero |
| 45 | `stand_howling_` | random | standing | zero |
| 37 | `jump_glide_` | random | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 28 | `stand_die_` | random | standing | zero |
| 12 | `sit_lie_down_` | random | sitting | zero |
| 7 | `stand_sit_down_` | random | standing | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 6 | `lie_to_sleep_` | random | lying | zero |
| 14 | `lie_to_stand_up_` | random | lying | zero |
| 57 | `stand_psi_attack_` | random | standing | `Velocity_Stand` |
| 46 | `stand_howling_` | random | standing | zero |
| 20 | `stand_run_turn_left_` | random | standing | `Velocity_RunFwdNormal` |
| 21 | `stand_run_turn_right_` | random | standing | `Velocity_RunFwdNormal` |

Actions → roles: 0 → 0, 1 → 3, 2 → 4, 3 → 15, 4 → 16, 5 → 19, 6 → 26, 7 → 27, 8 → 3, 9 → 29, 10 → 23, 11 → 15, 12 → 44.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged), 19 → 20 (run-look left), 19 → 21 (run-look right).
Speed chains: 15, 19, 42, 43.
Transitions: role 4 to role 27 via 6; role 27 to position standing via 14; position sitting to position lying via 12; position standing to position sitting via 7; position sitting to position standing via 10.

#### `SM_BOARW`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 4 | `lie_sleep_` | random | lying | zero |
| 27 | `lie_sleep_` | random | lying | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_fwd_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 26 | `stand_eat_` | random | standing | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 8 | `stand_lie_down_` | random | standing | zero |
| 9 | `lie_stand_up_` | random | lying | zero |
| 6 | `lie_to_sleep_` | random | lying | zero |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 33 | `stand_idle_` | 2 | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 28 | `stand_idle_` | random | standing | zero |
| 39 | `stand_jump_left_` | random | standing | `Velocity_Stand` |
| 40 | `stand_jump_right_` | random | standing | `Velocity_Stand` |
| 20 | `stand_run_look_left_` | random | standing | `Velocity_RunFwdNormal` |
| 21 | `stand_run_look_right_` | random | standing | `Velocity_RunFwdNormal` |

Actions → roles: 0 → 0, 1 → 4, 2 → 4, 3 → 15, 4 → 29, 5 → 19, 6 → 26, 7 → 27, 8 → 4, 9 → 29, 10 → 23, 11 → 35, 12 → 33.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged), 19 → 20 (run-look left), 19 → 21 (run-look right).
Speed chains: 15, 19, 15, 20, 15, 21, 42, 43.
Transitions: role 8 to role 27 via 6; position standing to role 27 via 8 (chained); position standing to position lying via 8; position lying to position standing via 9.

#### `SM_FLESH`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 4 | `lie_idle_` | random | lying | zero |
| 27 | `lie_idle_` | random | lying | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 24 | `stand_attack_back_` | random | standing | zero |
| 30 | `stand_eat_` | 1 | standing | zero |
| 26 | `stand_eat_` | random | standing | zero |
| 28 | `stand_die_` | random | standing | zero |
| 8 | `stand_lie_down_` | random | standing | zero |
| 9 | `lie_stand_up_` | random | lying | zero |
| 35 | `stand_crawl_` | random | standing | `Velocity_Steal` |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 31 | `stand_scared_` | random | standing | zero |
| 46 | `stand_threaten_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 4, 2 → 4, 3 → 15, 4 → 16, 5 → 19, 6 → 26, 7 → 27, 8 → 4, 9 → 29, 10 → 23, 11 → 35, 12 → 31.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: 15, 19, 42, 43.
Transitions: position standing to position lying via 8; position lying to position standing via 9.

#### `SM_BLOOD`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 41 | `stand_damaged_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 27 | `lie_sleep_` | random | lying | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 20 | `stand_run_turn_left_` | random | standing | `Velocity_RunFwdNormal` |
| 21 | `stand_run_turn_right_` | random | standing | `Velocity_RunFwdNormal` |
| 31 | `stand_scared_` | random | standing | zero |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 26 | `sit_eat_` | random | sitting | zero |
| 28 | `stand_idle_` | random | standing | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 25 | `stand_attack_run_` | random | standing | `Velocity_RunFwdNormal` |
| 33 | `stand_look_around_` | random | standing | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 5 | `sit_sleep_down_` | random | sitting | zero |
| 7 | `stand_sit_down_` | random | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 46 | `stand_threaten_` | random | standing | zero |
| 47 | `stand_to_aggressive_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 3, 2 → 3, 3 → 15, 4 → 16, 5 → 19, 6 → 26, 7 → 27, 8 → 3, 9 → 16, 10 → 23, 11 → 35, 12 → 33.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged), 0 → 41 (damaged), 19 → 20 (run-look left), 19 → 21 (run-look right).
Speed chains: 15, 19, 15, 20, 15, 21, 42, 43.
Transitions: role 7 to role 27 via 5; position standing to role 27 via 7 (chained); position standing to position sitting via 7; position standing to position lying via 7; position sitting to position standing via 10; position lying to position standing via 10.

#### `SM_BURER`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 41 | `stand_idle_dmg_` | random | standing | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_fwd_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 28 | `stand_die_` | random | standing | zero |
| 31 | `stand_scared_` | random | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 26 | `sit_eat_` | random | sitting | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 30 | `sit_check_corpse_` | random | sitting | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 7 | `stand_sit_down_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 3, 2 → 3, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 3, 8 → 3, 9 → 15, 10 → 23, 11 → 35, 12 → 31.
Replacements: 0 → 41 (damaged), 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: 15, 19.
Transitions: position sitting to position standing via 10; position standing to position sitting via 7.

#### `SM_CAT_S`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 41 | `stand_idle_dmg_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_fwd_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 26 | `stand_eat_` | random | standing | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 33 | `stand_look_around_` | random | standing | zero |
| 4 | `lie_idle_` | random | lying | zero |
| 9 | `lie_stand_up_` | random | lying | zero |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 8 | `stand_lie_down_` | random | standing | zero |
| 39 | `stand_jump_ls_` | random | standing | zero |
| 40 | `stand_jump_rs_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 0, 2 → 4, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 4, 8 → 4, 9 → 29, 10 → 23, 11 → 35, 12 → 33.
Replacements: 0 → 41 (damaged), 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: 15, 19, 42, 43.
Transitions: position lying to position standing via 9; position standing to position lying via 8.

#### `SM_CHIMS`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 4 | `lie_sleep_` | random | lying | zero |
| 27 | `lie_sleep_` | random | lying | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_fwd_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 26 | `stand_eat_` | random | standing | zero |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 29 | `stand_drag_` | random | standing | `Velocity_Drag` |
| 33 | `stand_idle_` | 2 | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 28 | `stand_idle_` | random | standing | zero |
| 46 | `stand_threaten_` | random | standing | zero |
| 25 | `stand_run_attack_` | random | standing | `Velocity_RunFwdNormal` |
| 49 | `stand_up_idle_` | random | upright | zero |
| 50 | `stand_up_turn_ls_` | random | upright | `Velocity_Stand` |
| 51 | `stand_up_turn_rs_` | random | upright | `Velocity_Stand` |
| 52 | `stand_upper_` | random | standing | zero |
| 53 | `stand_up_to_down_` | random | upright | zero |
| 54 | `stand_up_walk_fwd_` | random | upright | `Velocity_Walk_Upper` |
| 55 | `stand_up_threaten_` | random | upright | zero |
| 56 | `stand_up_attack_` | random | upright | `Velocity_Stand` |

Actions → roles: 0 → 0, 1 → 4, 2 → 4, 3 → 15, 4 → 29, 5 → 19, 6 → 26, 7 → 27, 8 → 4, 9 → 29, 10 → 23, 11 → 35, 12 → 33.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: 15, 19, 42, 43.
Transitions: position standing to position upright via 52; position upright to position standing via 53.

#### `SM_CONTR`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 41 | `stand_idle_dmg_` | random | standing | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 26 | `sit_eat_` | random | sitting | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 19 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 43 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 28 | `stand_die_` | random | standing | zero |
| 7 | `stand_sit_down_` | random | standing | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 27 | `sit_sleep_` | random | sitting | zero |

Actions → roles: 0 → 0, 1 → 3, 2 → 3, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 27, 8 → 3, 9 → 0, 10 → 23, 11 → 35, 12 → 0.
Replacements: 0 → 41 (damaged), 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: none.
Transitions: position standing to position sitting via 7; position sitting to position standing via 10.

#### `SM_GIANT`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 4 | `stand_sleep_` | random | lying | zero |
| 3 | `sit_idle_` | random | sitting | zero |
| 27 | `stand_sleep_` | random | lying | zero |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 43 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 26 | `stand_eat_` | random | standing | zero |
| 23 | `stand_attack_` | random | standing | zero |
| 33 | `stand_idle_` | random | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 28 | `stand_idle_` | random | standing | zero |
| 8 | `stand_lie_down_` | random | standing | zero |
| 6 | `lie_to_sleep_` | random | lying | zero |
| 20 | `stand_run_left_` | random | standing | `Velocity_RunFwdNormal` |
| 21 | `stand_run_right_` | random | standing | `Velocity_RunFwdNormal` |

Actions → roles: 0 → 0, 1 → 3, 2 → 4, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 27, 8 → 27, 9 → 15, 10 → 23, 11 → 35, 12 → 0.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: none.
Transitions: role 8 to role 27 via 6; position standing to role 27 via 8 (chained); position standing to position lying via 8.

#### `SM_IZLOM`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 41 | `stand_idle_dmg_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 42 | `stand_walk_fwd_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 43 | `stand_run_dmg_` | random | standing | `Velocity_RunFwdDamaged` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 28 | `stand_die_` | 0 | standing | zero |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 35 | `stand_crawl_` | random | standing | `Velocity_Steal` |
| 3 | `sit_idle_` | random | sitting | zero |
| 10 | `sit_stand_up_` | random | sitting | zero |
| 7 | `stand_sit_down_` | random | standing | zero |
| 33 | `stand_look_around_` | random | standing | zero |
| 26 | `sit_eat_` | random | sitting | zero |

Actions → roles: 0 → 0, 1 → 3, 2 → 3, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 3, 8 → 3, 9 → 0, 10 → 23, 11 → 35, 12 → 33.
Replacements: 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: 15, 19, 42, 43.
Transitions: position standing to position sitting via 7; position sitting to position standing via 10.

#### `SM_POLTR`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 19 | `stand_run_fwd_` | random | standing | `Velocity_RunFwdNormal` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 28 | `stand_idle_` | 0 | standing | zero |
| 47 | `fall_down_` | random | standing | zero |
| 48 | `fly_` | random | standing | zero |
| 30 | `stand_check_corpse_` | random | standing | zero |
| 26 | `stand_eat_` | random | standing | zero |
| 33 | `stand_look_around_` | random | standing | zero |
| 42 | `stand_walk_dmg_` | random | standing | `Velocity_WalkFwdDamaged` |
| 43 | `stand_walk_dmg_` | random | standing | `Velocity_RunFwdDamaged` |

Actions → roles: 0 → 0, 1 → 0, 2 → 0, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 0, 8 → 0, 9 → 0, 10 → 23, 11 → 15, 12 → 33.
Replacements: 15 → 42 (damaged), 19 → 43 (damaged).
Speed chains: 15, 19.
Transitions: none.

#### `SM_SNORK`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 41 | `stand_idle_damaged_` | random | standing | zero |
| 42 | `stand_walk_damaged_` | random | standing | `Velocity_WalkFwdDamaged` |
| 43 | `stand_run_damaged_` | random | standing | `Velocity_RunFwdDamaged` |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 28 | `stand_die_` | 0 | standing | zero |
| 33 | `stand_look_around_` | random | standing | zero |
| 35 | `stand_steal_` | random | standing | `Velocity_Steal` |
| 26 | `stand_eat_` | random | standing | zero |
| 30 | `stand_check_corpse_` | random | standing | zero |

Actions → roles: 0 → 0, 1 → 0, 2 → 0, 3 → 15, 4 → 15, 5 → 19, 6 → 26, 7 → 0, 8 → 0, 9 → 0, 10 → 23, 11 → 35, 12 → 33.
Replacements: 0 → 41 (damaged), 19 → 43 (damaged), 15 → 42 (damaged).
Speed chains: none.
Transitions: none.

#### `SM_TUSHK`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_left_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_right_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |

Actions → roles: 0 → 0, 1 → 0, 2 → 0, 3 → 15, 4 → 15, 5 → 19, 6 → 0, 7 → 0, 8 → 0, 9 → 0, 10 → 23, 11 → 0, 12 → 0.
Replacements: none.
Speed chains: 15, 19.
Transitions: none.

#### `SM_ZOMBI`

| Role | Prefix | Variant | Position | Velocity |
|---|---|---|---|---|
| 0 | `stand_idle_` | random | standing | zero |
| 1 | `stand_turn_ls_` | random | standing | `Velocity_Stand` |
| 2 | `stand_turn_rs_` | random | standing | `Velocity_Stand` |
| 15 | `stand_walk_fwd_` | random | standing | `Velocity_WalkFwdNormal` |
| 19 | `stand_run_` | random | standing | `Velocity_RunFwdNormal` |
| 23 | `stand_attack_` | random | standing | `Velocity_Stand` |
| 28 | `stand_die_` | 0 | standing | zero |

Actions → roles: 0 → 0, 1 → 0, 2 → 0, 3 → 15, 4 → 15, 5 → 19, 6 → 0, 7 → 0, 8 → 0, 9 → 0, 10 → 23, 11 → 15, 12 → 0.
Replacements: none.
Speed chains: 15, 19.
Transitions: none.

## 5. Choosing the motion (static)

### 5.1 Each frame

Each frame, unless the monster's motion is **locked** (5.8), in this order [MM-16]:

1. While path moving, the target heading is set from the path (7.1).
2. The action (5.2) gives a role through the kind's actions → roles; the kind's special-parameter handling runs
   (5.2).
3. If the role differs from the role being played and a transition applies (5.4), the transition starts and steps 4
   – 5 are skipped. Otherwise a replacement may change the role (5.3), then turning in place may (5.6).
4. The speed is set from the role (section 6) and a speed chain may change the role and gives the playback speed
   (5.5).
5. If the role differs from the role being played, the new role is played (section 10).

**A role the kind does not set.** The only actions whose role (4.2's actions → roles) has an empty place in the kind's
table are the pseudo-dog's action 4, the flesh's action 4 and the bloodsucker's actions 4 and 9, all giving role 16;
no replacement pair of any kind starts from an empty place [MM-36]. When step 2 gives role 16 there and the kind's
special-parameter handling (5.2) does not set another role, step 3 reads that role's entry: the transition scan
(5.4) reads it when the motion sequence is free to start, and otherwise the turn choice (5.6) does, after the
replacements leave the role unchanged [MM-36]. An empty place holds no entry, so this read is an **access violation**
(a read of memory the process cannot access: the lowest 64 KB of a Windows process's address space never are,
documented by Microsoft); what the program does then is not part of this spec (**believed**: it ends) [MM-36].

### 5.2 The action and special parameters

The action is the requested one (section 3), except while path moving: then it comes from the travel code of the
current point of the detail path [MM-17]:

| Code | Action | Code | Action |
|---|---|---|---|
| 0x10 | 0 stand idle | 0x80 | 11 steal |
| 0x08, 0x20 | 3 walk | 0x100 | 9 drag |
| 0x04, 0x40, 0x200 | 5 run | other | the kind's own choice; every kind but the chimera: 0 (stand idle) |

<!-- spec-lint: constant -->

At a stand point (code 0x10) that is not the path's last, while the body's heading is more than 0.01745 (1°) from its
target heading (section 7), the stand action is kept (the monster turns in place first); once within, the next point's
code gives the action [MM-17]. The chimera's own choice is **unestablished** here [MM-17].

The special parameters are bits the behaviour sets (CH-22) [MM-35, MM-12, MM-16]. Bit 0x01 (also set by the drag
action, 8.2) means moving backward (7.1). The kinds' handling, run after the action gives the role [MM-35]:

- dog: bit 0x04 starts a one-motion sequence (5.4's kind; **unestablished** of which role), bit 0x40 sets role 46;
- pseudo-dog (psy dog, phantom): bit 0x1000 starts a one-motion sequence, bit 0x40 sets role 46;
- flesh: bit 0x02 sets role 29, bits 0x04 and 0x80 start one-motion sequences, bit 0x40 sets role 46;
- boar, burer, giant, poltergeist, zombie, tushkano: nothing;
- bloodsucker, chimera, controller and cat (one handling), fracture and snork (one handling): their own
  (**unestablished**).

### 5.3 Replacements

The kind's replacement pairs are tried in order; the first whose *a* is the role and whose flag is set replaces the
role by *b* (one replacement at most) [MM-19]. So a damaged monster walks and runs with its damaged roles (42, 43; and
idle 41 where the kind has the pair).

### 5.4 Transitions

When the new role differs from the role being played, and the monster's motion sequence is free to start (it is not
already playing one, **believed**), the kind's transitions are scanned in order: an entry matches when its *from* is
the role being played (or that role's position) and its *to* the new role (or the new role's position). On a match,
the *via* role (its variant chosen as in 10.1) is added to a sequence; for a chained entry the scan restarts from the
first entry with *via* as the role being played; otherwise the scan ends. If anything was added, the sequence takes
over the monster's motion until it ends, and the new role is not played meanwhile (**believed**: the sequence holds the
global motion; when it ends the choice of 5.1 resumes and plays the new role) [MM-18]. A transition entry's second
flag (set on some entries) is not read by this scan [MM-18].

So a dog asked to lie down from standing (action 2, role 4, lying) has no standing-to-lying entry: it lies down at once;
from sitting it plays `sit_lie_down_` first (the dog's table) [MM-8, derived].

### 5.5 Speed chains and the playback speed

Unless the speed follows the path (the forced-velocity flag, 8.2), when the role has a speed (|speed| ≥ 10⁻⁷), the
**actual speed** *s* is taken [MM-22]: when the monster's character body (CB) is active, the dot product of the body's
horizontal velocity with its moving direction (**believed** from the fields read), set to 0 when at most 0.001 and
limited to [0, 15]; otherwise the monster's current speed (section 6). Then the speed chain containing the role being
chosen is found (the kind's chains in order; none: no change, playback speed −1, "the motion's own"). Each role *m*
of the chain has the range [min factor · speed, max factor · speed] of its entry [MM-22]. Going through the chain in
order, *m* **fits** when *lo* ≤ *s* + 0.001 and *s* ≤ *hi* + 0.001, or when *s* < *lo* and *m* is the first, or when
*hi* ≤ *s* + 0.001 and *m* is the last. The best is the last fitting role up to and including the chosen role; if none
fits up to it, the first fitting role after it. No fitting role at all is a failed check ("probably incompatible
speed ranges"; fatal, 4.1) [MM-22]. The best role replaces the chosen one, and the **playback speed** is
*p* = (the definition's speed of the best role's variant 0, TC1 2.1) / (the best role's speed) · *s*, plus 0.5 when *p*
is below 0.5 [MM-22].

So with walk and run in one chain and overlapping ranges, a monster walking keeps walking until *s* leaves the walk's
range, and a monster running keeps running down to the run's lower end (derived; worked example 13.1).

### 5.6 Turning in place and run-look

After the replacements, with *d* the target heading minus the body's heading (both normalised, the difference
normalised), the kind's turn choice is called [MM-20]:

- when the role has speed 0 (|speed| < 10⁻⁷), position standing, and |*d*| ≥ 10⁻⁷; or
- while path moving, when |*d*| > π/6 (0.5236).

The turn choice of every kind but the chimera sets role 2 (turn right: `stand_turn_rs_` and the like) when *d* > 0
(toward larger heading), else role 1 (turn left) [MM-20]. Both roles carry `Velocity_Stand` (speed 0, 4.2), so the
monster stops while it turns (section 6); the chimera's choice is its own (**unestablished**).

The run-look flags are cleared and set again at each scheduled update, right after the behaviour (section 3, step 3)
[MM-14]: while its behaviour is in a state marked for it (CH-22; **believed**: the attack states), it has an enemy and is path moving, let *e* be the
angle between the current path direction and the direction to the enemy; when π/3 < |*e*| < 5π/6, one of run-look
left and right is set by the enemy's side (**unestablished** which side sets which). With it, the kinds having the
pairs (dog, pseudo-dog, boar, bloodsucker) run with roles 20 or 21.

### 5.7 The kinds' own choices

The kinds' special-parameter handling, the chimera's turn and code choices, and the roles outside walking, running,
turning and the actions → roles tables (attacks, jumps, threats, eating sequences) are chosen by CH-22 and CH-23 through
the same play (section 10) [MM-35].

### 5.8 Lock and end of a motion

Playing role 23 (attack) locks the choice: while locked, 5.1 does nothing [MM-24]. At the end notification of the
played motion (TC1 5.2), the role is played again with a newly chosen variant and the lock is cleared [MM-24]. So a
looping role changes variant at each end (random roles), and an attack plays to its end before anything else.

## 6. Speed and acceleration (static)

From the chosen role (after 5.3 – 5.6, before 5.5), each frame [MM-21]:

- **Path speed** (the forced-velocity flag set, 8.2): the target speed is |speed| of the travel entry of the current
  point (or, at a stand point with a next point once the body heading is within 10⁻⁵ of its target, of the next
  point), the acceleration chosen as below;
- otherwise with the role's |speed| < 10⁻⁷: target speed 0 and an unlimited acceleration (the speed drops at once);
- otherwise: if braking applies (below), target 0 with the braking acceleration; else target |speed| of the role.

**Acceleration** [MM-21]: when the target is below the current speed, braking on decides, otherwise acceleration on;
when the flag deciding is off, the acceleration is unlimited; when on, it is the aggressive acceleration for type
aggressive and the calm one otherwise (2.4). Braking toward 0 uses the same rule with braking on.

**Braking** applies when braking on, the detail path has a current point that is not the last and movement is enabled
(path moving's conditions but one: whether path building is switched on is not read here) [MM-21, MM-38], and with *a*
the acceleration by type, *s₀* the current speed (or the role's speed once braking has started) and *v* the role's
speed: *b* = *s₀* · *v* / (2*a*) − 2; braking starts when either test is met [MM-21]:

1. **The rest of the path**: not met while the monster's path is not up to date (marked to be rebuilt, CP 6, or a
   part its path type uses out of date); met while it is up to date and its path-building state is 8 (CP 6.1: the
   destination reached); otherwise met when the rest of the path (from the monster to the next point, then point to
   point) is shorter than *b* [MM-21, MM-38].
2. **The run to the next stand point**: met when the summed lengths of the path's segments from the current point up
   to the next point of code 0x10 are shorter than *b* [MM-21].

Otherwise braking stops.

**The speed ramp**, each frame [MM-23]: with *c* the current speed, *t* the target, *a* the acceleration and *dt* the
frame time (from whole milliseconds): when |*t* − *c*| ≥ 10⁻⁵, then if *c* < *t*: *c* ← min(*c* + *a* · *dt*, *t*);
else *c* ← max(*c* − *a* · *dt*, 0) (not limited at *t*: a slowing monster overshoots below its target and accelerates
back next frame). *c* is the monster's speed: the speed SM 6.1 walks it with, and its reported speed [MM-23].

## 7. Turning (static)

### 7.1 Target heading

While path moving, the target heading is the heading of the current path direction (the unit vector from the current
point to the next; (0, 0, 1) without one), plus π when special parameter 0x01 is set (moving backward: the monster faces
away) [MM-26]. A direction whose heading is within 10⁻⁷ of 0 leaves the target unchanged [MM-26]. The behaviour may
instead face a position (CH-22) [MM-26].

**Facing a position** takes a minimum interval *t* (ms) and an offset *o* (radians) [MM-37]:

1. The request is ignored when now (the global clock in milliseconds, as `monster-behaviour`'s conventions; unsigned
   32-bit) is less than the time of the last accepted request plus *t* [MM-37].
2. Otherwise, with *h* the heading from the monster's position to the given one (conventions; 0 when both horizontal
   differences are within 10⁻⁷ of 0) and *e* = *h* minus the body's heading (7.2), normalised: the target heading
   becomes *h* + *o* when *e* > 0, else *h* − *o*, brought into [0, 2π) [MM-37].
3. Now becomes the time of the last accepted request [MM-37].

Facing an object is facing its position [MM-37]. The time of the last accepted request is set to 0 when the monster's
direction control is reset, which also sets the target heading to the movement's target body angle (**believed**: at
the reinitialisation as it comes online, 4.1, as that setting suggests) [MM-37]. The controller faces positions by
the same rule [MM-37].

Melee (`monster-behaviour`'s melee) faces the enemy with *t* = 800 and *o* = 0 when the enemy lies within 60° of the
monster's heading, else with *t* = 0 and *o* = 0.2618 (15°) [MM-37]. So, derived: while the enemy is in front, the
target heading is set to the enemy's direction at most every 0.8 s; otherwise at each request, 15° beyond the enemy,
on its far side as seen from the body's heading.

### 7.2 Each frame

Each frame [MM-27]:

- **Turn speed**: the role's body turn rate (2.1), times `Melee_Rotation_Factor` (CH-22's key) for action 10, is the
  target turn speed (with the forced-velocity flag: the travel entry's body turn rate). When the monster's current and
  target speeds are both at least 10⁻⁷ in size, the turn speed is current speed · target turn speed / (target speed +
  0.001) (turning slows with the speed); otherwise it moves to the target turn speed by the turn acceleration (unlimited
  by default) [MM-27].
- **Heading**: the body heading moves toward the target heading by at most turn speed · *dt*, the shorter way,
  snapping when closer (SM 6.4's step) [MM-27].
- **Pitch speed**: 4 · |target pitch − pitch|, limited to [π/6, 5π/6]; the pitch moves toward the target pitch the
  same way [MM-27].
- A finished turn (heading within 10⁻⁵ of its target after being farther) is notified to the behaviour [MM-27].
- The body heading and pitch become the movement's current and target body angles (SM's), and, unless the monster's
  body is a ragdoll (**believed**), its world rotation: forward (cos *q* sin *h*, −sin *q*, cos *q* cos *h*), up (sin *h*
  sin *q*, cos *q*, cos *h* sin *q*), right (cos *h*, 0, −sin *h*) for heading *h* and pitch *q*; the position is kept
  [MM-27].

### 7.3 Target pitch

For every kind but the bloodsucker, the zombie and the controller (which leave it unchanged, **believed** 0) [MM-28]:
while path moving with a next point farther than 1 m from the current point, the pitch of that segment (−atan(*dy* /
horizontal length)); otherwise the pitch, along the monster's forward direction, of the plane of its level vertex
(CH-8) [MM-28].

## 8. Paths (static)

### 8.1 The path builder

A monster's path is built by CP 6's pipeline and SM 5's detail path [MM-29]. The behaviour (CH-22) gives a target
position (and level vertex), optionally a desired direction at the end, switches building on or off, and chooses the
path type (level path by default); the velocity masks come from 8.2 [MM-29]. The detail path's shortest choice is off
unless the behaviour switches it on [MM-29]. The search for an accessible target when the given one is not (up to five
tries around it, random directions, 30 m) is **unestablished** in detail [MM-29].

### 8.2 Velocity masks by action

The wanted and allowed masks (SM 5.1) by action [MM-12]:

| Action | Wanted | Allowed | Damaged: wanted | Damaged: allowed |
|---|---|---|---|---|
| 3 walk | 0x18 | 0x08 | 0x30 | 0x20 |
| 5 run | 0x1C | 0x04 | 0x70 | 0x40 |
| 9 drag (sets special parameter 0x01) | 0x110 | 0x100 | same | same |
| 11 steal | 0x90 | 0x80 | same | same |
| 4 walk backward | 0 | 0 | same | same |
| 0, 1, 2, 6, 7, 8, 10, 12 | building switched off | | | |

<!-- spec-lint: constant -->

Then: with the **forced-velocity** flag (set by CH-23's invisibility and flying states) wanted 0x210, allowed 0x200;
with the script's speed `force` (V) wanted becomes the allowed mask (no stand entry) [MM-12]. Action 4 has no
candidate, so its detail path cannot be built (derived, SM 5.1). The giant uses 0x18 / 0x08 (damaged 0x30 / 0x20) for
both walk and run, with the speed `force` rule but without the forced-velocity one (its run role 19 is its walk motion
with the walk entry, 4.2) [MM-12].

So a walking monster's candidates are its walk entry and its `Velocity_Stand` entry (stand points where it turns on the
spot), and only the walk entry is allowed for the straight pieces (SM 5.3) (derived).

## 9. Scripts (measured)

### 9.1 The scripted actions

A script's move part sets the action: `walk_fwd` 3, `walk_bkwd` 4, `run_fwd` 5, `drag` 9, `steal` 11 (`jump` none); its
animation part: `stand_idle` 0, `sit_idle` 1, `lie_idle` 2, `eat` 6, `sleep` 7, `rest` 8, `attack` 10, `look_around`
12 (`turn` none) [MM-15]. The speed `force` sets the flag of 8.2 [MM-15].

### 9.2 The monster schemes

`mob_state_mgr` handles only the states `invis` and `vis` of bloodsuckers (`set_invisible`), accepts an empty state
and aborts on any other [MM-31]. `mob_walker` moves along its `path_walk` with `move.run_fwd` when the point asks to
run, `move.steal` when it asks to crouch, else `move.walk_fwd`, and stands with `anim(anim.stand_idle …)` (or the
point's animation) for the point's wait time; `mob_camp` and `mob_eluder` use `move.run_fwd`; `mob_kicker` uses
`move.run_fwd` and `anim.turn`; the other monster schemes use none of these [MM-31].

## 10. Playing a role (static)

### 10.1 The motion

A role is played by name: prefix + variant number, the variant being the role's fixed one or, when random, (the shared
random generator's draw) mod the variant count (4.1) [MM-24]. The motion starts as a cycle on its definition's
partition, or on the partition named `default` when the definition gives 0xFFFF, with mixing, on channel 0 (TC1 3),
with the monster as the end notification's receiver [MM-25].

### 10.2 Time and speed

If the monster's previous motion is still playing (not stopped at its end), the new one starts at the same phase: its
time is its length times the fraction of the previous motion's time (taken modulo its length) over that length
[MM-25]. Each frame the playback's speed is the playback speed of 5.5 when above 0, else the speed the playback started
with (the definition's, TC1 2.2) [MM-25].

## 11. The giant's step effect (static)

At each of the giant's footsteps (**believed**: the step manager's step event, CH-11), if the player character is
within 60 m (distance *d* from the giant), a camera effect is added with *k* = (60 − *d*) / 72: duration
`step_effector_time`, amplitude `step_effector_amplitude` · *k*, period count `step_effector_period_number`, power *k*
[MM-30]. Each frame its remaining time drops by *dt*; it ends when below 0 [MM-30]. With *t* = 1 − remaining / duration,
*D* = (1 − power) + *t* + 0.001, ω = *t* · periods · 2π and *A* = (amplitude · π/180) / (10 *D*²), the camera's
direction and up vector are turned by the rotation with heading 0.5 *A* sin ω, pitch *A* cos(ω / 2) and bank 0.25 *A*
sin(ω / 4) (**believed**: that order of the three angles); the position is unchanged [MM-30].

## 12. Other events (static)

When the monster's movement speed changes by a factor of more than 1.5 between frames, an event is sent to its
behaviour (**believed**: speed change) [MM-24]. A finished turn sends one (7.2).

## 13. Worked examples

### 13.1 A dog walking, then running

A `dog_weak` of `l01_escape` (`m_dog_e`'s keys; visual `monsters\dog\dog`) is sent walking by its behaviour (action 3,
no acceleration switched on) and later running with aggressive acceleration [MM-33]:

1. Masks: wanted 0x18, allowed 0x08 (8.2). Candidates: walk 1.45 m/s (path turn rate 3.0: turning radius 0.483 m) and
   stand 0 m/s; the straight pieces use the walk entry.
2. Motion: action 3 → role 15 `stand_walk_fwd_`; the dog has one variant, `stand_walk_fwd_0` (definition speed 1.0,
   TC1 2.1: 0.99946594).
3. Speed: target 1.45 with unlimited acceleration: 1.45 at once.
4. Chain (15, 19): walk's range [0.29, 2.175]. At *s* = 1.45: walk, playback speed 0.99946594 / 1.45 · 1.45 =
   0.99946594.
5. Turning: target turn speed 3.0 rad/s; while walking at 1.45: 1.45 · 3.0 / 1.451 = 2.998 rad/s.
6. Running (action 5, aggressive 14.5 m/s², masks 0x1C / 0x04): role 19 `stand_run_0` (definition speed 1.6: 1.5991455);
   the speed climbs by 14.5 · *dt* per frame (0.29 at *dt* = 0.02) toward 6.3. Run's range [1.323, 6.3]. While *s* is
   below 1.323 the chain plays walk (at *s* = 1.0: playback 0.6893); between 1.323 and 2.175 it plays run, having
   chosen run (at *s* = 1.5: 0.3807, plus 0.5: 0.8807); at 6.3: 1.5991.

### 13.2 Variants on the first level

Variant counts in the first level's visuals (4.1) [MM-32]:

| Kind, visual | Roles with more than one variant (role: count) |
|---|---|
| `SM_DOG_S`, `monsters\dog\dog` | 0: 2, 23: 4, 29: 2; every other role 1 |
| `SM_DOG_S`, `monsters\dog\dog_white` | 0: 2, 23: 4, 29: 2; every other role 1 |
| `SM_DOG_S`, `monsters\dog\dog_red` | 0: 2, 23: 4, 29: 2; every other role 1 |
| `SM_DOG_S`, `monsters\dog\dog_bulterier` | 0: 2, 23: 4, 29: 2; every other role 1 |
| `SM_BOARW`, `monsters\mutant_boar\mutant_boar` | 0: 3, 26: 2, 23: 3, 33: 3, 28: 3; every other role 1 |
| `SM_FLESH`, `monsters\flesh\flesh` | 0: 3, 4: 2, 27: 2, 23: 3, 30: 4, 26: 4; every other role 1 |
| `SM_P_DOG`, `monsters\pseudodog\pseudodog` | 0: 3, 26: 2, 4: 3, 3: 3, 57: 2; every other role 1 |

## 14. Unestablished and believed

- The kinds' own choices (5.2 code choice and turn of the chimera, special-parameter roles, 5.7); which side sets which
  run-look flag (5.6).
- The order of the per-frame updates of motion choice, speed, turning and playing relative to each other (5.1 is the
  motion choice's own order).
- That the sequence of a transition holds the motion and the choice resumes after it (5.4); the use of the
  transitions' second flag.
- The source fields of the actual speed (5.5); the ragdoll exception of the world rotation (7.2); the three kinds'
  target pitch (7.3).
- What the program does at the access violation of a role the kind does not set (5.1); when the direction control's
  reset runs (7.1).
- The accessible-target search of the path builder (8.1); when the behaviour switches the shortest choice on.
- The step event that triggers the giant's effect and the composition of its three angles (11).
- The speed-change event's meaning (12).
- Everything here is static or read from the data: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); binaries `bin\xrGame.dll`
  (6,246,400 bytes) and `bin\xrCore.dll` (the list-item reading of 2.1).
- Data examined: the winning copies of `config\` (`creatures\m_*.ltx`, `creatures\monsters.ltx`), `scripts\`
  (`mob_*.script`, `class_registrator.script`, `lua_help.script`) and `spawns\all.spawn` as extracted for the approved
  `pda-scope`; the monster models under `meshes\monsters\` and the 9 motion files.
- Analysis: static analysis of `bin\xrGame.dll` (the full headless Ghidra decompilation made for earlier approved
  specifications; read-only headless instruction listings, symbol and run-time type information, initial values read
  from the file): the monsters' section loading, velocity reading, motion tables, scheduled and frame updates, motion
  choice, speed chains, speed ramp, turning, path builder, velocity masks, motion playing, the scripted monster actions
  and the giant's step effect; for the revision of 2026-12-02, the role table's places, the facing request and
  the braking test's path tests; of `bin\xrCore.dll` the list-item reader. No debugging or execution; the game was not
  run.
- Checks: `checks/monster-movement/checks.py` (with `tables.py`, `gen.py`, `data.py`, `ev.py` beside it and the
  `stalker-planner`, `characters-scope`, `stalker-motions` and `skeletal-motions` helpers), run with `python3 -I`; all
  pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
