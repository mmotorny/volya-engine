# Smart terrains in the offline simulation

Behaviour specification OS-5 of `docs/behavior/narrowed-specs-scope.md` (section 3.3), for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): how a stalker or monster comes to belong to a smart terrain (the creature's agreement,
the smart terrain's acceptance, the suitability that chooses among smart terrains, and the joining), the task the
smart terrain gives it, and the job-online value that decides whether it is online. It settles the open items of
`docs/behavior/offline-simulation.md` 7.2 (acceptance, suitability, joining) and 6.5.4 (whether jobs bring
characters online before the first frame), and gives the verification facts asked for: which characters of
`l01_escape` join which smart terrain at a New Game, and which are online in the first frame.

The acceptance, suitability and joining are defined by the shipped scripts `smart_terrain`, `xr_gulag`, the level
scripts that `xr_gulag` lists, `se_stalker`, `se_monster`, `smart_terrain_params`, `ranks` and `xr_logic`, run on
the runtime of `script-environment`. What this specification states about them is a static reading of them, given so
that the engine side can be built and checked; the engine's part is section 3.

Builds on (not repeated; cited by name and section):

- `docs/behavior/offline-simulation.md` (`OS`): 6.5 (the switch rule and its scripted replacements), 7.1
  (scheduling), 7.2 (the look and the joining as the engine does them), 7.3 (finding the smart terrain, the task),
  8.1 and 8.3 (New Game order, the look during the post-registration step), 9.1 (online objects at the start of a
  New Game on `l01_escape`).
- `docs/behavior/offline-path-cases.md` (`OPC`): 3 (unusable tasks).
- `docs/behavior/smart-terrain-jobs.md` (`SJ`): the jobs, their assignment, beginning and leaving, the push-out and
  release (4.4 – 4.7), the gulag's state (4.2).
- `docs/behavior/script-api-simulation-objects.md` (`J`): 3 (members), 5.3 (registration order), 5.7, 5.9.
- `docs/behavior/script-api-simulation-registry-and-game-graph.md` (`K`): 2, 5, 10, 11, 12.1, 15.
- `docs/behavior/character-identity.md` (`CI`): community and rank of a character at a New Game (4.2), a monster's
  section `rank` (6).
- `docs/behavior/script-loading.md`, `docs/behavior/script-environment.md`: the runtime.
- `docs/behavior/info-portions.md` (`IP`): 7.2 (the first portions given to the player).
- `docs/formats/ltx-config.md`, `docs/formats/sav.md` (7.5: the scripted parts of a creature's state).

Conventions:

- **Static** facts come from reading the shipped data and scripts; nothing was run in the game. **Computed** facts
  (section 10) come from running the shipped scripts unchanged on a stand-in of the engine side written from the
  approved specifications above (the look and joining of `OS` 7.2, the post-registration step of `OS` 8.3, the
  registration order of `J` 5.3, the identity choices of `CI` 4.2), with the shipped `spawns\all.spawn`,
  `game.graph` and configuration. **Believed** marks a reading with its reason; **unestablished** what could not be
  settled.
- A *creature* is a stalker (`AI_STL_S`) or monster (`SM_*`). A *smart terrain* is an object of class id
  `SMRTTRRN`; a *member* one that has joined it (its smart-terrain id, Monster-like block, names it). The *level* of
  an object is the level of its game vertex (`OS` 1.3).
- Every fact carries its check, an assertion of `checks/smart-terrains/checks.py` in the dirty workspace, cited by
  label in brackets (e.g. [ST-1]).

## 1. The split with smart-terrain-jobs

`SJ` 1 splits the smart terrain between the two specifications: everything a member's job is belongs to `SJ`; how a
creature comes to belong to a smart terrain, the task for offline travel, the job-online value and what switching
does with it, and the New Game facts of `l01_escape` belong here. Where the joining acts on jobs (the gulag update it
runs, the push-out) this specification names the step and `SJ` gives it.

## 2. Data

### 2.1 Smart-terrain records

The 282 smart-terrain records each have a `[smart_terrain]` or `[gulag1]` section in their custom data (`SJ` 2.1).
The keys that concern joining [ST-1]:

| Key | Records | Use |
|---|---|---|
| `type` | 282 | the gulag type: selects the type check (6, step 6) and the jobs (`SJ` 2.3) |
| `capacity` | 255 | the most members (`SJ` 2.1); with the exclusive places, the non-exclusive capacity (4) |
| `cond` | 153 | a condition list; while it does not hold, the smart terrain accepts no one (6) and its free places do not count in suitabilities (7) |
| `communities` | 148 | a list of names; when given, only creatures whose community (2.5) is listed are accepted |
| `preset` | 1 | the preset section (2.3); default: the name of the smart terrain's level. Only `esc_killers` has one: `l01_escape_killers` |

The keys `respawm`, `capactiy` and `community` (singular) occur once each and are read by nothing, so their
records take the defaults [ST-1]. In `communities`, the names `controllers` (2 smart terrains) and `giant` (1) are no
community or monster kind (2.5), so those smart terrains accept no creature of the kind meant (`controller`,
`pseudo_gigant`) [ST-2].

### 2.2 The creature's `[smart_terrains]` section

A creature record may have a `[smart_terrains]` section in its custom data. Each line is a key, the name of a smart
terrain or `none`, and a value, a condition list (`script-api` condition lists: `true`, or information portions
required `+` or forbidden `-`). In the shipped `spawns\all.spawn`, 1,237 records have the section: 1,000 stalkers,
232 monsters, and five other objects, where it has no effect (four restrictors with `none = true`, and the smart
terrain `rad_antenna_specnaz`, naming itself) [ST-5]. Their 1,282 entries are 1,144 `true` and 138 lists of
information portions only: none uses a function, a probability or sets a portion [ST-5]. **Disputed in review:**
not all 138 are lists of information portions only: 123 are; 3 (the `gar_angar` entry of `gar_seryi`,
`gar_seryi_drug2`, `gar_seryi_drug3`) are `{+agroprom_military_case_done} never, {+gar_seryi_change_st} never,
true`, whose alternatives select the section `never`, which does not hold; 5 (`none = yan_st_stalker1` in
`yantar_stalker_zombied_0028`, `…_0034` … `…_0037`) select a section name, which holds as `true` does; 7 are the scheme
settings of `gar_seryi_drug2` and `gar_seryi_drug3` below. A condition list holds when the first alternative whose
portion tests pass selects a section other than `never`. None uses a function, a probability or sets a portion. `none` occurs in 436
stalker and 95 monster records, never together with another key [ST-5]. Two records,
`gar_seryi_drug2` and `gar_seryi_drug3`, hold scheme settings (`active = walker`, `meet = …`) under this section;
their keys name no smart terrain [ST-5].

The section is read when the creature registers (4); each entry's condition list is evaluated whenever the
agreement (5) is asked.

### 2.3 Presets and ranks

`config\misc\smart_terrain_presets.ltx` has 18 sections [ST-3]. 14 are named after levels; there is none for
`l12_stancia`, `l12_stancia_2`, `l12u_control_monolith` and `l12u_sarcofag`; `ai_test`, `chugai_test`,
`k01_darkscape` and `l01_escape_killers` are no level's name [ST-3]. Each line is a community or monster kind and a
list of rank names. A rank name means an interval from `[game_relations]` of `config\creatures\game_relations.ltx`:
`rating = novice, 300, experienced, 600, veteran, 900, master` gives novice 0 … 300, experienced 300 … 600, veteran
600 … 900, master 900 … 10,000; `monster_rating = weak, 400, normal, 800, strong` gives weak 0 … 400, normal
400 … 800, strong 800 … 10,000 (a stalker rank name is looked up first) [ST-3, ST-3b]. A line allows the ranks from
the smallest lower bound to the greatest upper bound of its names, both included [ST-3b].

A creature **passes a preset** when the preset section does not exist, or it has a line for the creature's
community (2.5) and the creature's rank lies in that line's range [ST-3b]. Example, `[l01_escape]`: `stalker` and
`bandit` novice, experienced (0 … 600); `military` novice … veteran (0 … 900); `boar`, `flesh`, `dog` weak, normal
(0 … 800); `pseudodog` weak (0 … 400) [ST-3].

### 2.4 Level groups

`smart_terrain` puts the 18 levels into two groups: the four levels `l12_stancia`, `l12u_sarcofag`,
`l12u_control_monolith`, `l12_stancia_2` form one, the other 14 levels the other [ST-4]. A smart terrain accepts only
creatures whose level is in the same group as its own (6).

### 2.5 A creature's community and rank

- A stalker's **community** is its community (`J` 3.7; at a New Game `CI` 4.2: the supplies choice); its **rank** is
  its rank (`CI` 4.2: the spawn-file choice).
- A monster's **community** is its kind, from its class id [ST-2]: `SM_BLOOD` bloodsucker, `SM_BOARW` boar,
  `SM_BURER` burer, `SM_CAT_S` cat, `SM_CHIMS` chimera, `SM_CONTR` controller, `SM_P_DOG` pseudodog, `SM_DOG_P`
  psy_dog, `SM_DOG_S` dog, `SM_FLESH` flesh, `SM_IZLOM` fracture, `SM_POLTR` poltergeist, `SM_GIANT` pseudo_gigant,
  `SM_SNORK` snork, `SM_TUSHK` tushkano, `SM_ZOMBI` zombie; its **rank** is its section's `rank` (`J` 3.6, `CI` 6).

## 3. The engine's part

### 3.1 What the engine does

The engine's part is specified already; this specification adds no engine behaviour:

- the look and the joining (`OS` 7.2): every smart zone in increasing id is asked `enabled(obj)` and, if it agrees,
  `suitable(obj)`; the greatest suitability (first of equals) is taken, and `register_npc(obj)` is called on it;
- when a creature looks: a stalker during its post-registration step when alive and without a smart terrain
  (`OS` 8.3), any stalker or monster at its scheduled update (`OS` 7.1), and online creatures as `SJ` 5.1 and 5.2
  say;
- registration (`J` 5.3): `on_before_register` runs when an object is registered; at a New Game and on load every
  object is registered before any `on_register` runs, and the `on_register` calls follow in increasing id;
  **Disputed in review:** `J` 5.3 gives the increasing-id order of the `on_register` calls, and `OS` 7.2 the
  increasing-id order of the smart terrains asked, as believed, not established;
- the task (`OS` 7.3, `SJ` 3.2) and its unusable cases (`OPC` 3);
- the switch rule and its scripted replacements (`OS` 6.5.4), which consume the job-online value (9).

The engine reads none of the data of section 2 (`SJ` 2.6 for the smart-terrain configuration; the creature's
`[smart_terrains]` section, the presets and the level groups are read only by the scripts) [ST-6, ST-9].

### 3.2 Engine members the joining scripts call

Besides those of `SJ` 3.4, the acceptance, agreement, suitability and joining reach the engine only through members
already specified: `alife():level_name(id)` (K 5), `game_graph():vertex(v):level_id()` (K 10), the simulation
object's `m_game_vertex_id`, `clsid()`, `community()`, `rank()`, `set_rank()`, `profile_name()`, `g_group()`,
`g_squad()`, `g_team()`, `spawn_ini()` (J 3), and `alife():has_info(0, id)` (K 15), through which every condition
list tests a portion as held by the player (object id 0), whatever object it is evaluated for [ST-9, ST-13, ST-14].
Setting portions from a condition list with no player online is fatal (`TRYING TO SET INFOS THEN ACTOR IS NIL`);
no list of section 2.2 sets any [ST-14, ST-5].

## 4. Exclusive places

When a creature registers (its `on_before_register`), every key of its `[smart_terrains]` section counts one place
for the smart terrain of that name, whatever the condition list and whether the creature is alive [ST-6]. A smart
terrain takes the count for its name once, when it is first initialized (its first `on_register` or `enabled`,
whichever comes first), and its **non-exclusive capacity** becomes its capacity (`SJ` 4.1) minus that count
[ST-6]; places counted after its initialization are never taken [ST-13b]. After the gulag is removed (`SJ` 4.7) its
non-exclusive capacity is again the capacity minus the same count [ST-6]. When a dead member is released and one of
its entries holding at that moment names this smart terrain, the count drops by one and the non-exclusive capacity
grows by one [ST-6].

At a New Game and on load every creature registers before any smart terrain is initialized (3.1), so each smart
terrain's count is the number of creature records naming it (`SJ` 6: 11 for `esc_lager`).

## 5. The creature's agreement

For a creature and a smart terrain *S*, the **agreement** is one of *refuses*, *agrees*, *exclusive* [ST-8]:

- a creature without `[smart_terrains]` agrees;
- otherwise its entries are taken in the runtime's table order (its `pairs` traversal); for each, the condition list
  is evaluated: if it holds and the key is `none`, the creature refuses; if it holds and the key is *S*'s name, the
  agreement is exclusive; if it does not hold and the key is *S*'s name, the creature refuses; the first of these
  decides. If none decides, the creature agrees.

So a creature with `none` holding refuses every smart terrain; a creature with an entry for *S* that holds is
exclusive to *S* and agrees to every other smart terrain unless another entry decides first; one whose entry for *S*
fails refuses *S*. The order matters only when more than one entry would decide; no shipped record has `none`
together with another key (2.2).

## 6. Acceptance (`enabled`)

A smart terrain asked `enabled(obj)` [ST-7, ST-9, ST-10, ST-11]:

1. refuses if it has no configuration (neither `[smart_terrain]` nor `[gulag1]`; no shipped record, `SJ` 2.1);
2. registers itself in its level's list (7) and is initialized (4), if this has not happened yet;
3. refuses if its `cond` is given and does not hold, or its population is locked (by a script; never at a New
   Game);
4. refuses if the creature refuses (5);
5. refuses unless the agreement is exclusive or its non-exclusive population (members that joined non-exclusively)
   is below its non-exclusive capacity (4);
6. refuses unless the creature's level and its own level are in the same level group (2.4); refuses if it has
   `communities` and the creature's community is not listed; refuses, unless the agreement is exclusive, if the
   creature does not pass its preset (2.3); refuses unless its type accepts the creature (below);
7. otherwise accepts exactly when there is a **suitable job**: a job of its current state's job list (`SJ` 4.2)
   whose predicate accepts the creature's information (or that has none) and that is available (`SJ` 4.3), and
   that is free, or, for an exclusive creature, held by a member that joined non-exclusively [ST-11].

**The type's acceptance** [ST-10]: for a stalker, the types `test`, `test1`, `test_restr_changer`, `test_out`
accept every stalker; `campers`, `walkers`, `rest`, `search` accept every stalker whose community is not `military`;
any other type is accepted when one of the 16 level scripts listed by `xr_gulag` accepts it (each tests the type
and, for most types, the community; `esc_specnaz` tests the profile `esc_soldier_specnaz`). For a monster, the types
`test_mob` and `test_mob1` accept every monster; otherwise a level script must accept it.

The creature's information that the predicates see holds its name, section, class id, story id, community (2.5),
profile (stalkers only), rank, group, squad and team, and whether `sniper` occurs in its profile and in its name
[ST-13b].

## 7. Suitability (`suitable`)

A smart terrain's suitability for a creature is [ST-12]:

- 100,000 if the creature's agreement (5) is exclusive, else 0;
- plus, over every smart terrain of its level that has registered itself (6 step 2, or its `on_register`) and whose
  `cond` holds or is absent, its capacity (`SJ` 4.1) minus its population (all members).

So every smart terrain of one level offers the same value to a non-exclusive creature, and the engine's rule
(first of equals, `OS` 7.2) takes the lowest-id smart terrain of the level with the most free places among the
smart terrains that accept it; an exclusive smart terrain that accepts the creature wins over all others. Only smart
terrains registered by then are counted: at a New Game, during the first looks, those whose `on_register` or first
`enabled` has already run.

## 8. Joining (`register_npc`)

When the engine calls `register_npc(obj)` on the chosen smart terrain (`OS` 7.2), the smart terrain [ST-13]:

1. records the creature's group and squad (from `g_group()`, `g_squad()`) as those from before it joined, and
   whether it joins exclusively (its agreement, 5, asked again);
2. if its gulag is working and no free job suits the newcomer (the test of 6 step 7 with free jobs only, even for
   an exclusive newcomer), pushes a member out (`SJ` 4.6);
3. raises a stalker's rank (`SJ` 2.5);
4. marks the creature as having been in a smart terrain (saved, `sav` 7.5) [ST-13b];
5. sets the member's stay end (`SJ` 4.8);
6. starts the gulag working if it was idle (`SJ` 4.7);
7. adds the member: not arrived, never begun a job; offline unless `level.object_by_id` finds its game object, which
   then is set up online (`SJ` 4.5); the population grows by one, the non-exclusive population too when not
   exclusive;
8. runs a gulag update (`SJ` 4.7): the job distribution may give the newcomer a job at once and, if it is already
   within its job's arrival distance (`SJ` 4.5), it begins the job at once, which sets its job-online value (9).

Then (`OS` 7.1 step 3, 8.3) the engine asks the smart terrain for the task (`SJ` 3.2): point 0 of the member's job
path; a member left without a job is released at once and given `simulation_default_path`.

## 9. The job-online value and switching

A stalker's or monster's **job-online value** is none, true, false or a condition list [ST-15]. It is set when the
member begins a job, to the job's `online` field (absent: none), and cleared when its job is freed (`SJ` 4.5, 4.6).
Of the 1,374 job tables, 324 have `online`: 192 `true`, 81 `false`, 46 condition lists, and 5 a value computed by the
script (three `onlineid[i]`, two `online_cond[i]`) [ST-16]. A condition-list value is evaluated anew each time
the switch rule asks for it, and counts as true when the list holds [ST-15]. It is saved in the creature's scripted
state as a byte: 0 true, 1 false, 2 none, 3 followed by the list's text [ST-15].

The switch rule uses it as `OS` 6.5.4 states: while set, *off* is its negation and *on* is it, before any
`[spawner]` condition. A member whose value is true therefore switches online at the next switch pass whatever its
distance, and one whose value is false is never online while it holds.

**Before the first frame** (the question of `OS` 6.5.4): yes. At a New Game a stalker's look during the
post-registration step (`OS` 8.3) joins, is given a job and begins it at once when its record's position is within
the job's arrival distance of the job's point (8 step 8), all before the first switch pass; so the first switch pass
already sees its job's online value (10.3).

## 10. New Game: verification facts (computed)

### 10.1 The state at the post-registration look

When the stalkers look during the post-registration step (`OS` 8.3): every creature has registered, so every smart
terrain's exclusive count is complete (4); no game object exists, so every member is set up offline and measured
from its record's position (`SJ` 4.4); the player has no game object yet, so no gulag's state function runs (`SJ`
4.2: only while the player exists) and every gulag is in state 0; the player holds no information portion (believed:
the first are given by the player binder when it comes online, `IP` 7.2). Smart terrains register into their level's
list as they are asked (6 step 2), so all are registered after the first look.

### 10.2 Stalkers of `l01_escape`

All 54 living stalkers of `l01_escape` (their records' health above 0) join a smart terrain of `l01_escape` during
the post-registration step, each is given a job at once and begins it at once; each one's task is point 0 of its job
path [ST-17]. Every one has an entry for that smart terrain in `[smart_terrains]`, so it joins exclusively (2.2)
[ST-19b]. Dead stalkers do not look (`OS` 8.3). No stalker of another level joins a smart terrain of
`l01_escape`, and no push-out occurs [ST-25, ST-26].

| Smart terrain | Members (job's logic section; job-online value) |
|---|---|
| `esc_lager` | `esc_lager1` (`logic@esc_lager_zoneguard1`), `esc_lager2` (`…zoneguard2`), `esc_lager3` (`…walker4`), `esc_lager4` (`…walker3`), `esc_lager5`, `esc_lager6`, `esc_lager7` (`logic@esc_lager_kamp1`), `esc_wolf` (`…volk`), `esc_stalker_fanat` (`…fanat`): none; `esc_shustryi` (`logic@esc_lager_shustryi`): **true** |
| `esc_corps` | `esc_vagon_wounded` (`logic@esc_corps_wounded`): false |
| `esc_assault` | `esc_novice_attacker1` (`logic@esc_assault3`), `…2` (`…assault2`), `…3` (`…assault1`): false |
| `esc_fabrika_bandit` | the seven factory bandits (`esc_factory_bandit1`, `3` … `6`, `esc_factory_bandit_7`, `esc_factory_prisoner_guard`): none |
| `esc_ambush` | `esc_gar_bandit1` (`logic@esc_ambush2`), `esc_gar_bandit2` (`…ambush1`): none |
| `esc_stalker_camp` | `esc_fox` (`logic@esc_stalker_fox`): none; `esc_provodnik` (`logic@esc_stalker_camp_provodnik`): false |
| `esc_bridge` | `esc_bridge_soldier1` … `5`, `esc_bridge_soldier1_0000`: none |
| `esc_specnaz` | `esc_specnaz1` … `6`: **true** |
| `esc_blokpost` | `esc_blokpost_soldier1` … `9`, `esc_blokpost_commander` (`logic@esc_blockpost_commander_day`): **true** |
| `esc_killers` | `esc_killer1` … `4`, `6` … `8`: false |

[ST-19]

The result does not depend on the random identity choices (`CI` 4.2): every living stalker of the level has an
exclusive entry (so presets do not apply), its profile gives one community whatever specific character is chosen,
and the 31 job predicates of `gulag_escape` compare only the name or profile (one also two portions) [ST-18, ST-20].
Equal distances in the job distribution (`SJ` 4.4) never occur among members of a smart terrain of `l01_escape`
[ST-25].

### 10.3 Online in the first frame

At the first switch pass, 17 of these stalkers have the job-online value true, 12 false [ST-21]. Of those with true,
16 (`esc_specnaz1` … `6`, `esc_blokpost_soldier1` … `9`, `esc_blokpost_commander`) are online in `OS` 9.1 anyway;
`esc_shustryi`, 392.4 m from the player and absent in `OS` 9.1, **comes online** [ST-21]. None of the 12 with false
is online in `OS` 9.1 [ST-21]. So, with `OS` 9.1's other assumptions, the first switch pass gives 672 online objects,
33 of them stalkers (`OS` 9.1's 32 and `esc_shustryi`). This corrects `OS` 9.1's assumption that every job-online
value is unset at the start.

### 10.4 Monsters of `l01_escape`

Monsters look first at their scheduled update (`OS` 7.1), after the first switch pass. At their first look, in
increasing id, with the smart terrains as the post-registration step left them, 59 of the level's monsters join,
57 of them beginning their job at once; the result is the same whether the player is present or not (it decides
whether the gulags' state functions run, `SJ` 4.2) [ST-22]:

| Smart terrain | Monsters | Job-online value |
|---|---|---|
| `esc_boars_dogs` | 8 (`esc_bd_…` dogs and two boars) | false |
| `esc_dogs_to_fox` | `esc_dog_weak`, `…_0000`, `…_0001`, `…_0003`, `…_0004` | false |
| `esc_dogs_swarm` | `esc_dog_swarm_0001`, `…_0002`, `…_0004`, `…_0007` | **true** |
| `esc_flesh_1`, `esc_flesh_2` | 2 each | none |
| `esc_bridge_boar` | 2 | none |
| `esc_small_home1` … `6` | 2, 2, 3, 2, 2, 2 | none |
| `esc2_dogs_lair`, `esc2_dogs_exit`, `esc2_dogs_zamost`, `…2`, `…3` | 5, 8, 3, 2, 3 | none |
| `esc_boar_most1` | `esc_boar_weak_0006` (not yet at its job) | none |
| `gar_nest_flesh` (`l02_garbage`) | `esc_flesh_normal_0001` (no `[smart_terrains]`; not yet at its job) | none |

[ST-22, ST-22c] Not joining: `esc_bd__m_boar_e_0007` and `esc_dog_weak_0002`, `…_0006`, `…_0007` (dead), `esc_dog_normal`,
`…_0000`, `esc_pseudodog_weak`, `esc_pseudodog_strong` (`none = true`), and `esc_suicidal_flesh` (online, and its
state flags lack the bit 0x08 of `OS` 7.1) [ST-22, ST-22b, ST-22c].

The four swarm dogs, about 700 m from the player and offline in `OS` 9.1, begin a job whose online value is true, so
they come online at the switch pass that follows their first scheduled update [ST-22, ST-23]. Before them in
increasing id stand 36 offline living stalkers and monsters of `l01_escape` [ST-23]; if the schedule starts at its
lowest id (where it starts is `OS` 7.1's, believed), they are served in the fourth simulation update and come online
at the fifth update's switch pass. Whether that is before the first visible frame depends on how many simulation
updates run while the loading image is shown (believed: one per frame, `OS` 6.2, over the 30 frames of
`level-loading` 2.3, so they would be online in the first visible frame) — **believed**.

### 10.5 Respawners called at the first beginning

The first time a member begins a job, its smart terrain's respawner is called (`SJ` 4.5). During the
post-registration step this reaches a registered respawner on `l01_escape` only once: `esc_bridge_soldier1_0000`
(record 570) begins its job after `esc_respawn_inventory_box_0003` (record 554) has registered; the members of
`esc_lager`, `esc_fabrika_bandit` and `esc_blokpost` begin theirs before their respawners (records 546, 553, 552)
register, and the call then does nothing [ST-24]. What the respawner creates is drawn at random and is the
respawner's own behaviour, not specified here.

### 10.6 The whole game

During the post-registration step 1,013 stalkers look; 561 join a smart terrain, three of them one on another level
(`gar_stalker_0006` and `gar_stalker_0007` of `l02_garbage` join `val_rob` of `l04_darkvalley`; `sim_stalker_umnik` of
`l05_bar` joins `mil_lager` of `l07_military`); 548 begin a job at once, setting the job-online value true for 39,
false for 65 and a condition list for 74 [ST-26]. These counts are for one identity choice (`CI` 4.2); outside
`l01_escape` they were not checked for independence from it.

## 11. Unestablished and believed

- The runtime's table order (`pairs`) and sort of equal keys: the agreement takes the first deciding entry (5), the
  push-out the first member found (`SJ` 4.6), the job distribution sorts equal distances in the runtime's order.
  The computed facts of section 10 were obtained on LuaJIT 2.1; for `l01_escape` no case depends on the order (no
  record has two deciding entries, no push-out, no equal distances) [ST-5, ST-25].
- The computed facts depend on the approved specifications the stand-in follows (section 3.1); the monsters of 10.4
  assume their first looks in increasing id with the smart terrains as the post-registration step left them
  (believed: the stalkers' scheduled updates and other levels' smart terrains served in between do not change the
  smart terrains of `l01_escape`).
- Where the schedule starts and how many simulation updates run before the first visible frame (10.4).
- That the player holds no information portion during the post-registration step (10.1; believed).
- What a respawner creates when called (10.5).
- Everything here is static or computed: nothing was observed in the running game.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG).
- Data examined: the winning copies of `config\`, `scripts\` and `spawns\all.spawn`, and `game.graph`, as extracted for
  earlier specifications (`pda-scope`, the level objects); the approved specifications listed above.
- Analysis: static reading of the shipped scripts named in the introduction and of the configuration; reading of the
  spawn records, their custom data and the patrol paths with readers written from `sav` 7 and `OS` 1 and 4; a replay
  of the New Game post-registration step and of the monsters' first looks running the shipped scripts unchanged
  (LuaJIT 2.1, with the comment rule of `script-loading` 1.5 and Lua 5.1's compatibility functions) on a stand-in
  of the engine side written from the approved specifications. No binary was examined for this specification;
  nothing was run in the game.

## Gaps found in review

- No shipped script locks a smart terrain's population: the lock (6 step 3) is false at creation and otherwise only
  read back from a save, so it never refuses a creature in the shipped game.
- A monster whose class id has no kind in 2.5 (`SM_DOG_F`, the psy-dog phantom, which uses the monster script class
  and is created only during play) has no community: a `communities` list never accepts it, and a preset section
  never passes it unless the agreement is exclusive.
- On load the exclusive count (4) is taken again from the creatures registered then, so places returned by dead
  members before saving are counted again while those creatures remain in the simulation.
