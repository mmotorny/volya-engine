# Monster behaviour

Behaviour specification CH-22 (`monster-behaviour`) of `docs/behavior/characters-scope.md` (cited as `scope`; its
section 2.4 item "Monster behaviour", section 5 row CH-22 and its "Gaps found in review", neither of which concerns this
part) for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the common decision machine of monsters (which
**state** a monster is in and how it changes), its states of rest, eating corpses, attack, panic, reacting to dangerous
and interesting sounds and to hits, its morale, the parts of squads (monster groups) the states use, the melee attack's
parameters, and the 50 keys `scope` 8 gives CH-22. It covers in full the machine of the four monster kinds on the first
level, `l01_escape`: the blind dog (`SM_DOG_S`), the boar (`SM_BOARW`), the flesh (`SM_FLESH`) and the pseudo-dog
(`SM_P_DOG`) (`scope` 1.1). Section 13 lists what is left to further specifications, among them the other kinds'
machines.

Builds on (not repeated; cited by name and section):

- `docs/behavior/creature-memory.md` (**CM**): the monster's enemy (8.5) with its remembered position and time, its
  enemy, sound, corpse and hit memories (8.1 – 8.4), the best sound (8.2), the corpse choice and a corpse's **food**
  (8.3), the anomaly detector (8.6), the enemy candidates (5.1, 5.3).
- `docs/behavior/creature-hearing.md` (**H**): the monster's hearing (4.1), the kind numbers of sounds (5).
- `docs/behavior/creature-vision.md` (**V**): `see` (6), the "seen now" of CM's conventions.
- `docs/behavior/creature-sounds.md` (**CS**): the monster's **state sound** of kind *k* (5.2; kinds idle 1, eat 2,
  aggressive 3, take damage 5, steal 10, panic 11) and its delays.
- `docs/behavior/creature-hits.md` (**CHT**): hits on monsters (3.2, 5), the hit kinds.
- `docs/behavior/stalker-combat.md` (**SC**): the **group rating** and its comparison (4.1).
- `docs/behavior/script-api-movement-sight-and-memory.md` (**X**): a monster's panic threshold (11.3).
- `docs/behavior/script-api-relations-community-and-ranking.md` (**Q**): a creature's team, squad and group (3).
- `docs/behavior/character-paths.md` (**CP**): accessibility of positions.
- `docs/behavior/stalker-danger.md` (**SD**): the common cover search (5.2).
- Parts of `scope` 2 cited by part: monster movement and motions (CH-12, `monster-movement`, written alongside this
  one: it owns how a monster moves to a target and which motion plays for an **action**), monster abilities (CH-23),
  script control (CH-24), online life (CH-26), condition (CH-5), relations (CH-3).

Conventions:

- **Monster**, **alive**, **now** (the global clock, ms), **seen now**: as CM. An **update** is one run of the
  monster's decision machine; when it runs (believed: at each of the monster's think updates while no script holds it,
  CH-24, CH-26) is **unestablished** here.
- **Kind**: one of the four classes above; "the dog" means `SM_DOG_S`.
- **Action** *n*: the movement-and-motion request a state makes, by its number (0 stand, 3 walk, 5 run, 6 eat, 8 rest,
  10 attack, 11 and 12 as used below); how each moves the monster and which motion it plays is CH-12's. The names are
  **believed** from the motions and keys of the kinds.
- **Home area**: the optional set of level vertices with a radius a monster may be given (by scripts and smart
  terrains, CH-24, CH-28); a point is **inside** it when it lies within the radius of one of its vertices, and every
  point is inside when the monster has none [MB-10].
- **Attack distance**: see 6.2.
- Arithmetic is single precision; times are unsigned 32-bit milliseconds.
- Each fact is **static** (from static analysis of the shipped `bin\xrGame.dll`, 6,246,400 bytes, MD5
  `19938b4b9fa11e3b4b6462ce7e7a12ac`), **measured** (game data), **derived** (follows from stated facts),
  **believed** (with the reason) or **unestablished**. No binary was run [MB-1].

**Checks.** Every claim carries a tag [MB-*n*]. The checks are one script in the dirty workspace,
`checks/monster-behaviour/run_all.py` (`python3 -I run_all.py`), reading the full read-only decompilation and the
instruction listing of the game library made for earlier specifications, its symbol listing, run-time type information
and initial values, and the winning copies of `config\`, `scripts\` and `spawns\all.spawn`. All 72 checks pass.

## 1. Data (measured; readers static)

### 1.1 The 50 keys

Of `scope` 8's 50 CH-22 keys, 41 are named in `xrGame.dll` and 9 are not: `Max_Satiety`, `Min_Satiety`,
`Velocity_Jump_Stand`, `Velocity_Run_Attack`, `jump_max_dist`, `jump_min_dist`, `jump_trace_dist`,
`squad_attack_algorithm`, `weapon_usage` [MB-2]. No reader of the 9 was found (**believed** unread: no composed name
was found either). The named keys are read as follows [MB-2b]:

| Keys | Read |
|---|---|
| `DamagedThreshold`, `DayTime_Begin`, `DayTime_End`, `distance_to_corpse`, `satiety_threshold`, `eat_freq`, `eat_slice`, `eat_slice_weight`, `RunAttack_PathDistance`, `RunAttack_StartDistance` | with the monster's **base parameters** (1.2) |
| `MinAttackDist`, `MaxAttackDist`, `as_min_dist`, `as_step` | when the monster's section is loaded; required (a missing key is fatal) [MB-4b] |
| the six `Morale_*` keys | when the section is loaded; required [MB-4b] |
| `Melee_Rotation_Factor` (1.5 when absent), `berserk_always` (false when absent) | when the section is loaded [MB-4b] |
| `attack_params` | names the section of the melee parameters (section 11) |
| `actor_hit_effect` | by the melee hit on the player (section 11) |
| `actor_restrictor` | by the creature's body: a token `actor` 4, `medium_monster` 2, `stalker` 0, `none` 3, kept when present (the body's use is PH-22's) [MB-17] |
| `anger_hunger_threshold`, `anger_loud_threshold` | by the pseudo-dog's load, into two values whose use was not found (**unestablished**) [MB-17b] |
| `Run_Attack_Delay`, `Run_Attack_Dist` | by the run-attack control (section 13) |
| `jump_build_line_distance`, `jump_delay`, `jump_factor`, `jump_ground_trace_range`, `jump_hit_trace_range`, `jump_max_angle`, `jump_max_distance`, `jump_max_height`, `jump_min_distance` | by the jump control (section 13) |
| `Velocity_JumpGround`, `Velocity_JumpPrepare`, `Velocity_RunAttack` | by movement code of the jump and run-attack controls and of other kinds (CH-12, section 13) |

### 1.2 Base parameters

The base parameters are read when the monster's section is loaded, each without a presence test (a missing key is
fatal), except that `RunAttack_PathDistance` and `RunAttack_StartDistance` are read only for a kind that has the
**run-attack** ability (6.1) [MB-4]. At spawning, when the record's custom data has a section `[settings_overrides]`,
each base parameter present there replaces the section's value for this monster (the same rule as H 4.2 for
`SoundThreshold` and `max_hear_dist`, which are read with them) [MB-4]. No reader of the stored `DayTime_Begin`,
`DayTime_End`, `satiety_threshold` or `eat_slice` was found by this work (**unestablished** whether any part uses them);
`as_min_dist` and `as_step` likewise (**unestablished**).

### 1.3 Values on the first level

The 68 monster records of `l01_escape` use 8 sections: `dog_weak` 41, `dog_strong` 4, `dog_normal` 3, `boar_weak` 9,
`boar_normal` 1, `flesh_weak` 7, `m_flesh_e` 1, `pseudodog_weak` 2 [MB-3]. Their values (columns in that order of
kinds: dog weak, normal, strong; boar weak, normal; flesh weak, `m_flesh_e`; pseudo-dog weak) [MB-3b]:

| Key | dog ×3 | boar ×2 | flesh weak | `m_flesh_e` | pseudo-dog |
|---|---|---|---|---|---|
| `MinAttackDist` / `MaxAttackDist` | 1.9 / 2.4 | 2.6 / 3.2 | 2.3 / 2.9 | 2.3 / 2.9 | 1.6 / 2.0 |
| `as_min_dist` / `as_step` | 1.2 / 0.4 | 1.4 / 0.5 | 1.3 / 0.4 | 1.3 / 0.4 | 1.0 / 0.2 |
| `Melee_Rotation_Factor` | 2.6 | 2.2 | 2.6 | 2.6 | 2.6 |
| `Morale_Hit_Quant` | 0.2 | 0.02 | 0.1 | 0.1 | 0.1 |
| `Morale_Stable_Speed` | 0.01 | 0.05 | 0.01 | 0.01 | 0.01 |
| `Morale_Despondent_Threashold` | 0.4 | 0.5 | 0.5 | 0.5 | 0.5 |
| `distance_to_corpse` | 1.3 | 2.1 | 0.9 | 0.9 | 1.8 |
| `DayTime_Begin` | 0 | 0 | 6 | 6 | 0 |
| `panic_threshold` (X 11.3) | 0.2 | 0.5 (weak), 0.2 (normal) | 0.2 | 0.1 | 0.5 |

In all 8: `DamagedThreshold` 0.2, `DayTime_End` 21, `Morale_Attack_Success_Quant`, `Morale_Take_Heart_Speed` and
`Morale_Despondent_Speed` 0.1, `eat_freq` 5.0, `eat_slice` 0.01, `eat_slice_weight` 10.0, `satiety_threshold` 0.5,
`weapon_usage` 0, `actor_hit_effect = effector_monster_hit`; `actor_restrictor = medium_monster` in the dog and boar
sections only; `Max_Satiety`, `Min_Satiety` in all but the boar's; `squad_attack_algorithm = 1` in the dog and
pseudo-dog sections; the boar's have `Run_Attack_Delay = 1000, 3000` and `Run_Attack_Dist = 3.5, 4.0`; the dogs'
have `jump_delay` 4000, `jump_factor` 1.7, `jump_max_angle` 0.5 and the unnamed `jump_max_dist`, `jump_min_dist`,
`jump_trace_dist`; the pseudo-dog's have nine named `jump_*` keys; the pseudo-dog's have `anger_hunger_threshold` 0.1,
`anger_loud_threshold` 0.7; no other CH-22 key is present [MB-3b]. Their `attack_params` sections hold one line per
motion name with 11 comma-separated numbers (the dogs' `stand_attack_0` … `_3`, the boar's three `stand_attack_*`
and `stand_attack_run_0`, the pseudo-dog's `stand_attack_0` and `run_jamp_1`) [MB-3c].

## 2. The machine (static)

### 2.1 States

A state has a **start time** (now when it starts), may have **sub-states** (states of its own, each under a number
unique within it), a **current** and a **previous** sub-state (none at start), and answers two questions: whether it
**may start** and whether it is **done** (by default: may start, not done) [MB-6b]. A state **runs**; one with
sub-states runs as its own rule says or, by default, as follows [MB-6b]:

1. it applies its **forcing** rule, if it has one (which may switch the sub-state);
2. if no sub-state is current, it applies its **choosing** rule;
3. it runs the current sub-state and records it as the previous one;
4. if the current sub-state is done, it is **finished** and none is current.

**Switching** to a sub-state *s* does nothing when *s* is current; otherwise the current one (if any) is **cut short**,
*s* becomes current, the parent **prepares** *s* (passes it targets and settings, given per state below) and *s* starts
[MB-6]. Finishing and cutting short both end a state; where the two differ it is said below.

A sub-state **may run** (the test the choices below use): when it was the previous sub-state, while it is not done;
otherwise when it may start [MB-6c].

### 2.2 Inputs renewed at each memory update

After its memories (CM 8), at each memory update while alive, the monster sets [MB-8, MB-8c]:

- **enemy** (CM 8.5) with its remembered position and time; and the **assessment**: when there is an enemy, the
  group rating of SC 4.1 for the monster, with the monster's panic threshold (X 11.3) as *T*, members within 30 m of
  it, and no keeping time (renewed at every ask); **attack** when the rating is 0, else **panic**; with no enemy,
  **none** [MB-8]. The members test of SC 4.1 step 1 about the coordinator's combat set is **believed** not to apply to
  monsters (they have none).
- the enemy's **movement flags**, comparing the enemy with the previous update's: a new enemy; not updated in this
  update; the previous enemy dead; the enemy not seeing the monster (**believed** from the test's use); the distance to
  the monster changed by 0.2 m or more, then moving away or closer, and slowly when by less than 1.2 m; changed by
  less than 0.2 m (standing); standing and not seeing [MB-8b].
- **dangerous sound** / **interesting sound**: when the sound memory is not empty, whether the best sound's kind
  (CM 8.2) is below 8 or not; both false otherwise [MB-8c]. With H 5 and CM 8.2, dangerous sounds are shots, reloads,
  bullet hits, empty clicks and monster attacks; interesting ones are monster deaths, injuries, steps and talk
  (**derived**).
- **damaged**: health below `DamagedThreshold`; **danger**: a dangerous sound, or a non-empty enemy memory (CM 8.1;
  **believed**: the count read is that memory's), or a non-empty hit memory [MB-8c]. Both are read by CH-12
  (**believed**).
- **hit**: the hit memory (CM 8.4) is not empty [MB-7d].
- **enemy seen since**: while there is an enemy, the time from which it has been seen without a break: when the enemy is
  seen now (V `see`) and the time is 0 it becomes now; when the enemy is not seen it becomes 0; with no enemy it is left
  as it is [MB-24]. No reader of it was found in the states of the four kinds; its only reader found belongs to another
  kind's machine (section 13, item 1) [MB-24b].
- **help sound**: H 4.1's note to step 4 stores the time and source of a sound whose type has all of the bits
  0x20002000, 0x20010000 and 0x20020000, when none is stored [MB-8d]. No routine clearing it was found
  (**unestablished**). Since no AI sound type of this edition has those bits (H 4.1), none is ever stored (**derived**).
- **controlled**: the dog, boar and flesh are controlled while a controller holds them (CH-23) [MB-7d].

### 2.3 The top-level choice

At each update the machine picks one top-level state by the first matching row, switches to it (2.1) and runs it
[MB-7b, MB-7c]. Dog, boar and flesh share one choice [MB-7a]:

| Order | Condition | State |
|---|---|---|
| 1 | controlled | **controlled** (section 10) |
| 2 | an enemy, assessment attack | **attack** (section 6) |
| 2 | an enemy, assessment panic | **panic** (section 7) |
| 3 | hit | **hit** (8.3) |
| 4 | the help state may run | **help sound** (8.4) |
| 5 | interesting sound | **interesting sound** (8.2) |
| 6 | dangerous sound | **dangerous sound** (8.1) |
| 7 | a chosen corpse (CM 8.3) and eat may run | **eat** (section 5) |
| 8 | otherwise | **rest** (section 4) |

The pseudo-dog's choice is the same without rows 1 and 4 [MB-7c]. With an enemy the assessment is attack or panic
(never none), so row 2 always picks a state (**derived**). The top level checks no state's "done" except through
"may run" (rows 4 and 7). The dog, boar and flesh have nine top-level states, the pseudo-dog seven [MB-5]; every state
and sub-state of this specification behaves the same in the four kinds, which differ only in their data, their
top-level choice and the abilities of 6.1 [MB-5b, MB-5c, MB-5d].

### 2.4 Scripts (measured)

`scripts\modules.script` loads 13 monster schemes: `mob_remark`, `mob_walker`, `mob_combat`, `mob_death`, `mob_trade`,
`mob_kicker`, `mob_eluder`, `mob_jump`, `mob_camp`, `mob_home`, `mob_fake_death`, `mob_panic`, `mob_trader` [MB-27].
Six of them (`mob_camp`, `mob_eluder`, `mob_jump`, `mob_kicker`, `mob_remark`, `mob_walker`) take the monster over
through `xr_logic`'s capture (`script(true, …)`); what the engine does while a script holds a monster, and so whether
this machine runs then, is CH-24's [MB-27]. Besides capture, the schemes reach this machine only through X's members:
`mob_home` sets and removes the home area (`set_home`, `remove_home`), `mob_panic` sets the panic threshold of 2.2
(`set_custom_panic_threshold`, `set_default_panic_threshold`), `mob_camp` also sets `skip_transfer_enemy` (its use is CM's),
`mob_combat` reads the enemy (`get_enemy`); `mob_death` calls no member of the monster, `mob_fake_death` the zombie's
fake death (CH-23), `mob_trade` and `mob_trader` the trader's trade and talk callbacks [MB-27]. `mob_state_mgr` acts
only on a bloodsucker (its invisibility); for any other monster a non-empty state it is given is fatal (the script
aborts) [MB-27]. The scripts run as shipped; this specification adds nothing to them.

## 3. Common pieces (static)

- **Move to a point**, **look to a point**, **look at an unprotected area**, **hide from a point**, **custom action**:
  sub-states that a parent prepares with a target and settings and that ask CH-12 for an action toward or away from
  the target; their movement is CH-12's. A custom action holds an action for a given time (0: until cut short), with a
  state sound kind and its delay [MB-9c, MB-10c].
- **Home point** sub-states (rest, attack, panic, dangerous sound and hit each have one) move the monster back into its
  home area; when each may start and its details are **unestablished** here (section 13).

## 4. Rest (static)

At each update rest picks, by the first that may run or matches [MB-9]:

1. the **smart-terrain task** sub-state; 2. the **restrictor** sub-state; 3. the **home point** sub-state (all three
   **unestablished** here, section 13);
4. when the monster's squad (11) gives it the **rest** command: **squad rest** (**unestablished** in detail);
5. when the squad gives it the **follow** command: **squad follow** (**unestablished** in detail);
6. otherwise by the **walk mark** *t*: **idle** while now < *t* + 60,000; **walk the graph** while now < *t* + 90,000;
   else *t* becomes now and **idle**.

When rest starts, *t* is now or 0 by an even/odd random draw (**unestablished** which generator), and the monster's
anomaly detector (CM 8.6) is turned on; it is turned off when rest ends [MB-9b]. So a resting monster idles 60 s and
then walks 30 s in turn [MB-18]: when *t* is now, starting with a full idle; when *t* is 0, by the clock alone: it idles
while now < 60,000, walks the graph while 60,000 ≤ now < 90,000, and from now ≥ 90,000 takes a new mark (an idle)
(**derived**).

Rest also holds a **sleep** and a **fun** sub-state, which its choice never picks, so they never run [MB-19].

**Idle.** When it starts, a cover point is sought by the cover search (SD 5.2) with the monster's own evaluator
(**unestablished** rule) between 5 and 10 m, else between 10 and 30 m; the point found is reserved in the squad
[MB-9c]. Then: with a point and nothing yet current, **move to** it (walk, action 3); after that (or with no point),
**look** for 2,000 ms to a point 10 m from the monster in a random direction (**unestablished** which draw); then a
custom action **rest** (action 8) with no time limit and the idle state sound (CS 5.2) [MB-9c].

**Walk the graph.** Action 3 along the game graph (the choice of vertices is CH-12's) [MB-9d].

## 5. Eat (static)

**May start** when: there is a chosen corpse; its position is inside the monster's home area; no meal ended in the last
20,000 ms (or none yet); and no other member of the monster's squad has the corpse reserved [MB-10]. **Done** when the
chosen corpse is no longer the one eat started with, or a meal ended at most 20,000 ms ago [MB-10b]. While eat runs the
corpse is reserved in the squad; it is released when eat ends either way [MB-10b].

Its sub-states, chosen when none is current [MB-10c]:

1. **approach**: move to the corpse running (action 5); the target is the corpse's position, or, when the corpse has
   an active physics shell, a point taken from a model (**unestablished** which);
2. after approach: **check**: a custom action 0 for 1,500 ms with the eat state sound;
3. after check: **drag** when the kind drags corpses (all four do [MB-10e]; the drag's movement is CH-12's); after check
   (non-draggers) or drag: **eating** when it may start, else **approach again** (move to the corpse walking, action 3);
   after approach again: the same test;
4. after eating ends: the meal's end time becomes now; then **approach again** when no meal end is set or it is more
   than 20,000 ms ago, else **move away** (hide from the corpse's position); after move away: **rest** (a custom action
   8 for 8,500 ms with the idle state sound) [MB-20, MB-20b]. The end having just been set, eating is always followed
   by move away, never by approach again (**derived**).

**Eating** may start when the distance from the monster to the corpse's target point (as in 1) plus 0.5 is below
`distance_to_corpse`; it is done after 20,000 ms from its start, when the chosen corpse changed, or when that distance
exceeds `distance_to_corpse` + 0.5 [MB-10d]. While it runs: action 6, the eat state sound, and every 1000 / `eat_freq`
ms the corpse's food loses `eat_slice_weight` [MB-10d].

Eat chooses only when no sub-state is current (the default of 2.1), and its done is read only by the top-level choice,
before eat runs [MB-20, MB-20c]. Eating is finished at the update in which it is done; at the next update eat is not yet
done, chooses, sets the meal's end and starts move away; at the update after, eat is done (2.3 then picks another
state) [MB-20c]. So move away runs for one update and the rest step never runs (**derived**). With the first level's
values a monster eats for up to 20 s, taking 10 food every 200 ms, and may start another meal 20 s after (**derived**).

## 6. Attack (static)

### 6.1 Abilities

Three kind abilities enter the attack: **camp**, **run attack** and **drag**. The four kinds have neither camp nor run
attack, and all four drag (5) [MB-11j]. So for them `RunAttack_PathDistance` and `RunAttack_StartDistance` are not read
(1.2), and the camp and run-attack sub-states never run (**derived**).

### 6.2 Distances

The **attack distance** to the enemy is the distance between the two positions when above 6 m; within 6 m it is the
range at which a ray of 6 m from a point of the monster (**unestablished** which) toward the enemy's centre first meets
an object, when that object is the enemy, else the positions' distance [MB-11d]. When attack starts, the monster's
**near distance** is set to `MinAttackDist` (no other change of it was found, so near = `MinAttackDist`, **derived**);
the **far distance** is `MaxAttackDist` − (`MinAttackDist` − near) = `MaxAttackDist` [MB-11b, MB-11c].

### 6.3 The choice

At each update attack picks by the first that applies [MB-11]:

1. the **home point** sub-state, when it may run;
2. **steal**, when no sub-state ran at the previous update and steal may start, or steal ran then and is not done;
3. **camp**, the same way;
4. **find enemy**, when the enemy's remembered time is more than 6,000 ms ago;
5. **hide** (morale), when the morale rule below holds;
6. **run attack**, when the kind has the ability and it may run;
7. **melee** or **run**: when melee was the previous sub-state: run when melee is done, else the facing rule; otherwise
   the facing rule when melee may start, else run. The **facing rule** picks hide when it holds (below), else melee.

When the sub-state picked is not melee, the facing timer is cleared [MB-11]. After running the sub-state, when the
monster is in a squad its goal there becomes **attack** on the enemy at its remembered place (11) [MB-11].

**Run** is done when the attack distance is below the near distance, and may start beyond the far distance; **melee**
may start below the near distance while the enemy is seen now, and is done beyond the far distance [MB-11c]. So a
monster runs at its enemy until closer than `MinAttackDist` and keeps hitting until it is farther than `MaxAttackDist`
(**derived**).

**Run** (attack run): action 5 toward the enemy and the aggressive state sound; when the squad gives the monster the
command **lateral** the target is a squad-given point instead (**unestablished** which) [MB-11k].

**Melee**: action 10; the monster faces the enemy with the settings (800, 0) when the enemy lies within 60° of its
heading, else (0, 0.2618) (**unestablished** what the two settings are; the facing is CH-12's); the aggressive state
sound [MB-11e]. The hits themselves are section 11's.

**Facing rule** (hide while in melee): when no timer runs and the enemy is outside 120° of the monster's heading, the
timer starts (now). While it runs, each test first clears it to 0 when the enemy is inside 90°, then, when now is at
least the timer's value + 2,000 ms, the monster **hides** for 3,000 ms (the rule holds during that time) and the timer
is cleared [MB-11f, MB-21]. So the hide starts 2,000 ms after the timer started, or at once (once now ≥ 2,000 ms) when
the enemy comes back within 90° while the timer runs: coming back does not cancel it (**derived**).

**Morale rule**: never while a facing hide is under way. When hide is the previous sub-state, it holds while hide is
not done, whoever the enemy is and whatever the morale; when hide is done it does not hold and sets a pause of
10,000 ms [MB-11g, MB-22]. Otherwise it holds when the enemy is not the player, the morale (section 9) is below
`Morale_Despondent_Threashold` (or the morale mode is 2) and no pause is running [MB-11g, MB-22]. Attack has one hide
sub-state, which both this rule and the facing rule pick [MB-22b]; so a hide the facing rule started is also held by
this rule while it is the previous sub-state and not done (**derived**). A monster despondent toward another creature
(not the player) breaks off to hide, and resumes after hiding (**derived**).

**Steal** may start when: the enemy is seen now; the monster remembers fewer than 2 enemies; the enemy is new, or it is
standing and not seeing the monster but not moving away slowly; no dangerous sound; the hit memory is empty; and the
attack distance is between 4 and 15 m [MB-11h]. Steal: action 11 (**believed** toward the enemy) with the steal state
sound (CS 5.2) [MB-11h]; when it is done is **unestablished**.

**Camp** may start (for kinds with the ability) when the enemy's remembered position is 20 m or more away and a cover
point between 10 and 30 m is found [MB-11i].

**Find enemy**: runs, looks around, threatens and walks about the enemy's last place (four sub-states: run, look,
**angry**, walk around) [MB-26]; their rules are **unestablished** here (section 13). The angry sub-state asks CH-12
for action 0 with the special parameter that plays the threaten motion (CH-12 5.2: role 46, `stand_threaten_`, for the
dog, the pseudo-dog and the flesh; the boar's kind has no handling of it), with state sounds of kinds 4 and 3 (CS 5.2)
[MB-26].

**Threatening.** The angry sub-state is the only threatening found in the four kinds' machines: the only other routine
found asking for that special parameter is another kind's state [MB-26b], and no state of the four kinds plays the
threaten state sound (kind 9), which only a scripted action's sound (`script-api-scripted-actions.md`, its `threaten`
sound; CH-24) and another kind's state ask for [MB-26]. Other kinds' threats are section 13's (item 1).

## 7. Panic (static)

Panic chooses, when nothing is current: the **home point** sub-state when it may start; otherwise **run away**, or,
after run away, **look** at an unprotected area [MB-12]. While looking, when the enemy is seen now (its remembered time
is now) or the last hit is less than 5,000 ms old, it switches back to run away [MB-12]. Look holds action 0 for
3,000 ms with the panic state sound [MB-12].

**Run away**: action 5 away from the enemy's remembered position, with the panic state sound; done when the monster is
15 m or more from that position and the enemy has not been seen for 15,000 ms [MB-12b].

## 8. Reactions (static)

### 8.1 Dangerous sound

Chooses, when nothing is current: the **home point** sub-state when it may start; else **hide** (action 5, the panic
state sound) from the point 1 m from the monster on its far side from the best sound's position, with the distances
10, 20, 30 and 40 m as its settings (**unestablished** which is which; the movement relative to the point is CH-12's);
after hide, **look** at an unprotected area for 2,000 ms; then **stand** (a custom action 0, no time limit), both with
the panic state sound [MB-13].

### 8.2 Interesting sound

Chooses, when nothing is current: **move** (walk, action 3) to a point near the best sound (**unestablished** which)
when it may start; else **look** (action 12) in a random direction [MB-13b].

### 8.3 Hit

May start (as the top-level hit) whenever the hit memory is not empty (2.3). Chooses, when nothing is current: the home
point sub-state when it may start; after **hide** comes **move out**; otherwise **hide** [MB-13c]. **Hide** may start
when the hit memory is not empty and there is no enemy; it runs (action 5) away from the monster's own position at the
last hit (CM 8.4) with the panic state sound, and is done 15 m or more from it (and at least 3 ms after its start)
[MB-13c]. **Move out** goes back toward that position, with action 11 within 10 m of it, else walking (action 3); it is
done when a hit newer than its start is remembered, or within 3 m of the position [MB-13c].

Being hit while alive also makes the monster hear a shot from the hitter at power 1 (H 4.1), play the take-damage state
sound, enter the hitter in its hit memory and lower its morale (section 9) [MB-13d].

A **near bullet hit** (H 4.1 step 6) enters the sound's source in the hit memory (CM 8.4) as a hit does, with the value
0 [MB-23]. So it counts as a hit wherever this specification reads the hit memory: 2.2's hit and danger, 2.3 row 3,
steal (6.3) and this state (**derived**); the take-damage sound and the morale loss are the hit's only.

### 8.4 Help sound

May start when a help sound was stored less than 10,000 ms ago and, when the monster has a home area, a point
(**unestablished** which) is inside it; done when no sub-state is current; its two sub-states move to a point and look
(**believed** toward the sound) [MB-8d, MB-5c]. With this edition's data it never runs (2.2).

## 9. Morale (static)

Each monster has a **morale** (0 … 1) and a **mode** [MB-14]:

- At each schedule update of *dt* ms the morale changes by *dt* · *v* / 1000, with *v* = `Morale_Stable_Speed` in mode
  0, `Morale_Take_Heart_Speed` in mode 1, −`Morale_Despondent_Speed` in mode 2 and 1 in any other mode; then it is
  clamped to 0 … 1 [MB-14].
- A hit while alive subtracts `Morale_Hit_Quant` (8.3); a melee hit on its enemy adds `Morale_Attack_Success_Quant`;
  both clamp [MB-13d, MB-14b].
- No routine of the monsters found sets the mode or the initial morale (**unestablished** their starting values, and so
  the speed that applies) [MB-14b].
- Its only reader found in the machine is the attack's morale rule (6.3) (**believed** the only one).

## 10. Controlled (static)

The dog, boar and flesh have a **controlled** state with two sub-states, an attack (the attack of section 6) and a
follow (move to a point, custom action) [MB-5c]; what the controller asks and when is CH-23's (**unestablished** here).

## 11. Melee parameters and hits (static)

`attack_params` names a section whose lines are *motion name* = 11 numbers: the first three are **believed** a time
within the motion, the hit power and the impulse; then a direction (three numbers, normalised when read), four angles
(each clamped to −1.5698 … 1.5698; **believed** left, right, down and up limits of where the enemy must be) and a
distance [MB-15b]. A line whose motion the monster's model lacks is skipped [MB-15b].

A melee hit is made only by an alive monster on its current enemy (an object not being destroyed); it is a hit of kind
3 (CHT) with the given power and impulse; when the enemy is the player, the hit also shows the claw marks and runs the
camera effect named by `actor_hit_effect` (`player-hits`) [MB-15]. When in the motion it happens, and how the numbers
are tested, is **unestablished** (section 13).

## 12. Squads (static)

The monsters of one team, squad and group (Q 3) form a **squad**, which keeps a **goal** per member (set by the member's
states) and gives each a **command** [MB-16]. At each squad update every command is reset, the goals of members whose
target is gone are marked, attackers' goals are grouped by their enemy and each group's attackers share the full turn
(2π / *n*) around their enemy (**believed**: a surround; command **lateral**), and the leader's rest or move goal places
the others around it (**believed**: points 20 m in front, behind and to the sides; commands **rest** and **follow**)
[MB-16, MB-16b]. The squad also counts, for CS 5.2, the other living members within 20 m of a monster, and keeps the
reserved corpses (5) and cover points (4) [MB-16]. Who leads, the exact placement, and when the squad updates are
**unestablished** (section 13).

A monster that dies (CHT 6.3) leaves its squad: its goal is removed; when it had a goal, its command is removed; when it
had both and was the leader, another member holding a goal becomes the leader (**unestablished** which), or none when no
goal remains; and when no goal remains, the squad's reserved cover points and corpses are all released [MB-25].
**Disputed in review:** the leader change and the release both happen only when the monster had both a goal and a
command; a monster with a goal but no command leaves only its goal, and then nothing is released even when no goal
remains.

## 13. Not covered: proposed further specifications

Each item below names a part of this behaviour or a key family that this specification leaves; the clean side may make
each a specification of its own:

1. The decision machines of the other kinds (bloodsucker, burer, cat, chimera, controller, fracture, giant,
   poltergeist, psy dog, snork, tushkano, zombie): their top-level choices and own states.
2. The melee hit's timing and tests (`attack_params` numbers, `Melee_Rotation_Factor`, `berserk_always`).
3. The jump control (`jump_*` keys, `Velocity_JumpGround`, `Velocity_JumpPrepare`): which kinds use it and how.
4. The run-attack control (`Run_Attack_Delay`, `Run_Attack_Dist`, `Velocity_RunAttack`; the boar's keys).
5. Squads in full: leader, goals, commands, attack and rest placement, update.
6. Finding the enemy, stealing and camping: the find-enemy (with its angry sub-state's threat), steal and camp
   sub-states.
7. The home point, restrictor and smart-terrain task sub-states of rest, attack, panic, dangerous sound and hit.
8. The monster's cover evaluator (idle and camp searches).
9. The pseudo-dog's anger thresholds.

## 14. Verification facts

- A dog of `dog_weak` with no enemy, no sound and no hit, and no corpse: rest; it idles for 60 s and walks 30 s in turn
  (4) (**derived**).
- The same dog seeing the player with its group rating 0: attack; when no earlier rule of 6.3 applies, it runs at the
  player until the attack distance is below 1.9 m, then attacks in melee until it exceeds 2.4 m (6.2, 6.3)
  (**derived**).
- A boar of `boar_weak` (panic threshold 0.5) whose group loses SC 4.1's comparison at *T* = 0.5: panic; it runs
  away until 15 m from the enemy's remembered place and 15 s unseen, then looks for 3 s (7) (**derived**).

## 15. Unestablished

- When the machine runs (the update cadence, CH-26) and how scripts take it over (CH-24).
- The readers of `DayTime_Begin`, `DayTime_End`, `satiety_threshold`, `eat_slice`, `as_min_dist`, `as_step`, the
  pseudo-dog's anger thresholds; whether the 9 unnamed keys are read.
- The morale's mode and starting value.
- The monster's cover evaluator; the random draws of rest and of the idle look.
- Whether anything clears the help-sound note.
- Which member leads a squad after its leader dies.
- The sub-states listed in section 13; the details marked in sections 6 – 12.
- Everything here is static: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: the winning copies of `config\` (`config\creatures\`), `scripts\` (the monster schemes) and
  `spawns\all.spawn`, as extracted for the approved `pda-scope`.
- Analysis: static analysis of `xrGame.dll` (a full decompilation and instruction listing made earlier with Ghidra in
  headless mode, its symbol listing, run-time type information and initial values); reading of the configuration and
  of the spawn records. No debugging or execution; the game was not run.
- Checks: `checks/monster-behaviour/run_all.py` with its helpers `x.py`, `mbvt.py`, `ctor.py`, `cmpkinds.py`,
  `keys.py`, `strref.py`, run with `python3 -I`; all 72 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
