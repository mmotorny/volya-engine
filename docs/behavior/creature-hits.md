# Hits, wounds and death of characters and monsters

Behaviour specification CH-21 (`creature-hits`) of `docs/behavior/characters-scope.md` (cited as `scope`: section 2.4
item "Hits, wounds and death", section 5 row CH-21, section 8 row CH-21; its "Gaps found in review" do not concern this
part) for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): what a hit does to a stalker, a monster or the trader
once it arrives, from its arrival to the changes of the conditions, by kind (invulnerability, the rank factor, the
models' immunities and bone protections, the wounded state, monsters in a jump); damage per bone (the `damage`
sections); immunities; critical wounds (`critical_wound_*`, the body parts, the critical-hit motions); what a hit
reports to memory, motions and sounds; death (when it happens, the killer, the death times, what dying does, the
Creature block's killer id and death time); killers (`killer_clsids`); the keys `hit_power`, `hit_type` and
`power_fx_factor`; and the shipped scripts `xr_hit`, `xr_death` and `mob_death`. The body after death is PH-15's
(`physics-scope`, not approved).

It owns the 19 names `scope` 8 gives CH-21: `body_parts_section_id`, `critical_wound_anim_head`,
`critical_wound_anim_legs`, `critical_wound_anim_torso`, `critical_wound_bones_head`, `critical_wound_bones_legs`,
`critical_wound_bones_torso`, `critical_wound_decrease_quant`, `critical_wound_threshold`, `critical_wound_weights`,
`damage`, `explosion_immunity`, `fire_wound_immunity`, `hit_power`, `hit_type`, `immunities_sect`, `killer_clsids`,
`power_fx_factor` and the files `meshes\actors\critical_hit_grup_*.omf`.

Builds on (not repeated; cited by name and section):

- `docs/behavior/player-hits.md` (**PH**): the hit types and their names (2), the bone factors and their table (4.3),
  the worn outfit (4.4), the changes by type (4.5), the wound a hit opens (4.6), wound records (5.1), the "can be
  harmed" test (6).
- `docs/behavior/environment-hits.md` (**env**) 2: the hit event (event 5), its fields and its arrival;
  `docs/behavior/bullet-impacts.md` (**BI**) 5: a bullet's hit and its aimed flag; `docs/behavior/explosion-damage.md`
  (**ED**) 4.2: an explosion's hit (bone 0); `docs/behavior/collision-damage.md` (**CD**) 5.2: a creature's own
  collision hit, handed directly to the creature's hit handling.
- `docs/behavior/creature-memory.md` (**CM**): the hit records and the last hitter (3.4), a monster's hit memory
  (8.4), the combat set (4, 5.4).
- `docs/behavior/stalker-motions.md` (**SMo**): the slots and their end notifications (3.4, 3.5), the global slot's
  critical-wound rule (4 rule 2).
- `docs/behavior/stalker-planner.md` (**SP**): the stalker's planner and its properties, the dying action (3.2).
- `docs/behavior/stalker-movement.md` (**SM**): the movement request and its body state (3.1).
- `docs/behavior/script-api-game-object-basics.md` (**GO**) 5.5 (`invulnerable`, `critically_wounded`, `wounded`),
  5.6 (`hit`); `docs/behavior/script-api-object-event-callbacks.md` (**OC**): script callbacks 8 `death` and 16 `hit`;
  `docs/behavior/script-api-movement-sight-and-memory.md` (**X**) 11.4 (`get_monster_hit_info`);
  `docs/behavior/script-api-relations-community-and-ranking.md` (**Q**) 4: relation codes `friend` 0, `neutral` 1,
  `enemy` 2 and 3; `docs/behavior/script-api-action-planner.md` (**AP**) 9: planner property and sound kind numbers.
- `docs/behavior/creature-vision.md` (**V**) 8: `[ranks_properties]` and a stalker's rank as read at its spawn.
- `docs/formats/character-descriptions.md` (**CH-1**): a specific character's `critical_wound_weights` and `visual`.
- `docs/formats/sav.md` (**sav**) 7.4: the Creature block (health, killer id, death time);
  `docs/behavior/offline-simulation.md` (**OS**) 6.4: the removal of dead bodies;
  `docs/behavior/state-at-creation.md` (**SC**) 4.5: the simulation object's construction.
- `docs/formats/ltx-config.md`: sections, inheritance, keys read without a default (a missing one is fatal).
- Not approved, cited by name: CH-4 relation changes, CH-5 condition and life state, CH-12 monster motions, CH-18
  stalker combat, CH-20 stalker weapons, CH-22 monster behaviour, CH-23 monster abilities, CH-25 sounds, CH-26 online
  life (`scope` 5); PH-15 ragdolls, PH-18 impulses (`physics-scope`).

Conventions:

- A **creature** is a stalker (class id `AI_STL_S`), a monster (an `SM_` class id) or the trader (`AI_TRD_S`); a
  **fighter** is a stalker or a monster (not the trader). "Its section" is the creature's configuration section; "its
  model" is the skeletal model it shows (for a stalker the specific character's `visual`, CH-1).
- A hit is PH 2's: type `t`, power `P`, bone `b` (or none), armour piercing `ap`, and with it the **aimed** flag
  (BI 5), the **hitter** (the object the hitter id names, or none), the direction `d`, the position and the impulse
  (env 2). Hit type numbers and names are PH 2's.
- `clamp(x, a, b)` limits `x` to `[a, b]`. Times in ms of the frame clock unless said; game time as `sav` keeps it.
- Statements are **static** (read from `bin\xrGame.dll` and the game data; the game was not run). Inferred statements
  are **believed**; what could not be established is **unestablished**.
- Bracketed ids are checks in the dirty workspace's `checks/creature-hits/checks.py` (`python3 -I checks.py` runs all):
  `B…` the program, `D…` the configuration and models, `S…` the scripts, `M1` the numbers of section 9 recomputed by
  `model.py` from this text.

## 1. Configuration

### 1.1 What is read, and from where

| Key | Where | Read | Use |
|---|---|---|---|
| `immunities_sect` | creature section | when the creature is loaded, without default [B5] | its immunity coefficients (2.2) |
| `[immunities]` `immunities_sect` | a stalker's model user data | at the stalker's spawn, when the model has the section [B5] | replaces them (2.2) |
| `[bone_protection]` `bones_protection_sect` | a stalker's model user data | at the stalker's spawn, when present [B5] | its bone protection table (3.4) |
| `immunities_novice_k`, `immunities_experienced_k` | `[ranks_properties]` | at the first stalker spawn of the run, without default [B4] | the rank factor (3.3) |
| `damage` | creature section | when loaded [B12] | the bone factors (5.2) |
| `critical_wound_threshold`, `critical_wound_decrease_quant` | fighter section | at each reinitialisation of a fighter, without default [B8c] | the critical-wound test (4.1) |
| `body_parts_section_id` | stalker section | with them, when the threshold is ≥ 0, without default [B9] | the stalker's body parts (4.2) |
| `critical_wound_anim_<p>`, `critical_wound_bones_<p>` (`<p>` = `head`, `torso`, `legs`) | monster section | with them, when the threshold is ≥ 0, each part only when its `_anim_` key exists [B10] | the monster's parts (4.3) |
| `killer_clsids` | fighter section | when a fighter is loaded, without default [B18c] | the death sound (6.4) |
| `corpse_remove_game_time_interval` | `[monsters_common]` | when a dead fighter comes online [B12c] | the corpse visual (5.2) |
| `condition_sect` and the condition keys | creature section | CH-5's | `health_hit_part` `H`, `power_hit_part` `Q`, `min_wound_size` (5.3) |

The **trader** reads `immunities_sect` and `damage` like any creature; it is not a fighter: it has no
invulnerability flag, no critical wound, no rank factor, no model reading and no `killer_clsids` [B23].

### 1.2 Names that do not take part

- `hit_power` and `hit_type` are read only when the simulation object of a stalker or monster is made (SC 4.5:
  without `hit_power`, power 0 and type 11), together with eleven immunity coefficients: for each hit type of PH 2,
  `<name>_immunity` from the section `immunities_sect` names (the creature's own section when the key is absent), 1
  when absent [B20]. No reader of these stored values as numbers was found [B20] (**believed** unused).
- `power_fx_factor` is read at a stalker's load and stored; nothing reads it [B20b].
- The section key `critical_wound_weights` is not read: the program names only the specific character's XML element
  of that name (CH-1) [B20c].
- `explosion_immunity` and `fire_wound_immunity` are read only as keys of an immunity section, the one an
  `immunities_sect` names [B20d]. The sections with a class id that carry immunity keys themselves are `burer_arena`,
  `m_crow` and `m_rat_e`; `burer_arena` names `burer_immunities` and no section names it, so its own keys are not read
  [D1c].

### 1.3 Values

From the 164 creature sections (all but `mp_*`) [D1, D5, D7]:

| Key | Values (sections) |
|---|---|
| `damage` | `stalker_damage` (95), 15 monster tables (68), absent in `m_trader` |
| `critical_wound_threshold` | 0.3 (85 `AI_STL_S`), 1.1 (9 `AI_STL_S`: the zombied and monolith sections), 0.4 (dog, boar, flesh 4 each, controller 6), −1 (every other monster kind), absent in `m_cat_e`, `m_chimera_e`, `m_fracture_e`, `m_izgoy`, `m_trader` |
| `critical_wound_decrease_quant` | 0 wherever present |
| `body_parts_section_id` | `critical_wound_body_parts_section` (94 `AI_STL_S`) |
| `critical_wound_anim_head`, `_torso`, `_legs` | in 24 sections of the bloodsucker, boar, controller, dog and flesh kinds: head `critical_hit_head_0` (12, boar, dog, flesh) or `critical_hit_torso_0` (12); torso and legs `critical_hit_torso_0` [D5b, D5c] |
| `killer_clsids` | `Z_MINCER,Z_GALANT,ZS_BFUZZ,ZS_MBALD,ZS_GALAN,ZS_MINCE` (162), absent in `m_izgoy`, `m_trader` [D1b] |
| `hit_power` | 10 (95), 20 (3), 50.0 (1), absent (65) |
| `hit_type` | `strike` (102), `wound` (57), absent (5) |
| `power_fx_factor` | 50.0 (94) |
| section `critical_wound_weights` | `100,50,10` (94; not read) |

Sections without `critical_wound_threshold` would be fatal at a reinitialisation; none of their class ids has a record
in `spawns\all.spawn` except the trader, which does not read it (`scope` 1.1, 1.2) [D5].

`[stalker_condition]` (the stalkers' `condition_sect`): `health_hit_part` 1.0, `power_hit_part` 0.0,
`min_wound_size` 0.01, `bleeding_v` 0.0 [D7]. `[ranks_properties]`: `immunities_novice_k` 1.0,
`immunities_experienced_k` 1.0; `[monsters_common]`: `corpse_remove_game_time_interval` 36 [D3c].

## 2. Immunities

### 2.1 The coefficients

Every creature has the eleven immunity coefficients `I_t` of PH 3 (all 1.0 at first), used by the changes of PH 4.5
[B5, B11b].

### 2.2 Where they come from

1. When the creature is loaded: from the section its section's `immunities_sect` names, with the keys and defaults
   of PH 2 (nine keys without default, `physic_strike_wound_immunity` 1.0 when absent) [B5].
2. A stalker, each time it spawns (comes online), then reads its model's user data: when it has a section
   `[immunities]`, the coefficients are read again, the same way, from the system configuration's section its key
   `immunities_sect` names [B5]. So a stalker's immunities are its model's when the model names some, else its
   section's.

There is no difficulty dependence (the difficulty sections of PH 3 are the player's). Values [D3, D3b, D4]:

- `stalker_immunities` (the stalker sections): every type 1.0 except `radiation` 0.0; `stalker_zombied_immunities`:
  `fire_wound` 1.0, every other type 0.0; `trader_immunities` and `stalker_immunities_sakharov`: all 0.0.
- 161 of the 254 actor and monster models have `[immunities]`: `low_resistance` 60, `no_resistance` 38,
  `medium_resistance` 33, `stalker_resist` 12, `bandit_resist` 6, `protect_resist` 4, `soldier_resist` 3,
  `exo_resist` 3, `high_resistance` 2 (all in `config\creatures\immunities.ltx`); for example `no_resistance` all 1.0;
  `low_resistance` `burn`, `shock`, `chemical_burn` 0.8, `radiation` 0.0, the rest 1.0; `exo_resist` `fire_wound`
  0.5, `explosion` 0.7. One monster model (`meshes\monsters\zombi\zombi_4.ogf`) has `[immunities]` too; among
  creatures only the stalker's spawn reads a model's `[immunities]` [B23b].
- Monsters: their section's `immunities_sect`; for example `dog_normal`: `dog_immunities_normal`, `fire_wound` 0.5
  [D7].

## 3. A hit's first steps, by kind

A hit event arriving at a creature is handed to its hit handling (env 2); for creatures the recording step that
precedes it for the player does nothing [B1, B1b]. A creature's own collision hit (CD 5.2) enters the same handling
directly. The kinds differ until the common part (section 5) [B1]:

### 3.1 Invulnerable fighters

A fighter whose invulnerability flag is set (GO 5.5 `invulnerable(true)`) ignores the hit entirely: nothing of this
specification happens [B2]. The trader has no such flag.

### 3.2 Monsters

1. A monster that is in a jump (from the jump's start to its end, CH-22) ignores `strike` (2) hits entirely [B3].
2. If it is alive (health > 0) and not critically wounded, the critical-wound test (4.1) runs with the hit's power and
   bone [B8b].
3. The common part (section 5) [B1].

The zombie, poltergeist and burer kinds have their own handling around this one (CH-23, **believed**: the burer
absorbs hits while a flag of its own is set, making an effect for `fire_wound` ones; the zombie, after the common
handling, feeds `fire_wound` hits to a rule of its own; the poltergeist first passes the hit to its ability) [B21].

### 3.3 Stalkers: the rank factor

At each spawn a stalker computes its **rank factor** `k = n + (e − n) × clamp(rank, 0, 100) × 0.01`, with `n` =
`immunities_novice_k`, `e` = `immunities_experienced_k` and the rank of its character (as V 8) [B4]. Every hit's power
is first multiplied by `k`: `P ← k × P` [B4]. With the shipped values `k` = 1 for every rank [D3c].

### 3.4 Stalkers: bone protection and the wounded state

A stalker whose model names a bone protection table (2.2's user data, `[bone_protection]` `bones_protection_sect`)
has the table PH 4.4 describes for outfits, read the same way (`hit_fraction` `F`, 0.1 when absent; the default entry
`K` 1, `A` 0, or `default`'s; per bone `K`, `A`; a bone name the model lacks is fatal) [B5b]. For a `fire_wound` (8)
hit, and only then [B6]:

- with `A_b` the hit bone's armour (the default entry's for a bone without one, or with no bone):
  `P ← F × P` when `F × P > P − A_b`, else `P ← P − A_b`; neither `ap` nor any condition takes part;
- then, if the stalker is **wounded** (its flag set by `wounded(true)`, GO 5.5), `P ← 1000`.

A stalker without a table skips both, so its wounded flag never changes a hit's power [B6]. Of the 254 actor and monster
models, 133 have `[bone_protection]`: `gilet_mask_damage` 55, `kombez_mask_damage` 22, `kurtka_mask_damage` 13,
`zombied_damage` 13 (one of them a monster model), and nine others with 1 to 6 each [D4]. For example
`kurtka_mask_damage`: `hit_fraction` 0.1, no `default`, body bones `1.0, 0.15`, head bones `1.0, 0.05` [D4c].

Setting the wounded flag also takes the stalker out of its group's combat set (CM 4) [B7].

### 3.5 Stalkers: the rest

Then, only if the stalker is alive (health > 0) [B15, B15b]:

1. It asks whether it is critically wounded (4.2; the asking clears a stale critical wound).
2. If it is not: when its entry in its group has a value set (**believed**: its current cover), the hit has a hitter
   other than itself, `|P| ≥ 1e−7` and a flag of its planner is set (which: **unestablished**), its group gets a
   danger mark of cover locations built from that value (time now, 120,000 ms, radius 3 m; **believed** CH-18's
   covers) [B15].
3. When the hitter is a living object, the stalker is not wounded and its relation to the hitter is `enemy` (2 or
   3, Q 4), the stalker plays its sound kind 2 (`sound_hit`, AP 9; CH-25) [B15b].
4. Its item handler is told of the hit (what it does: **unestablished**, **believed** CH-20's) [B15b].
5. If it is neither wounded nor critically wounded, the critical-wound test (4.1) runs with the power as now
   modified and the hit's bone [B8b]. When the test makes it critically wounded and the hitter is a stalker whose
   planner runs its combat planner (AP 9, action 58) in some of that planner's actions (which: **unestablished**), the
   hitter plays its sound kind 21 (`sound_enemy_critically_wounded`) [B15b]. Otherwise nothing further happens here
   (the program only queries the model) [B15c].

Then, unless the stalker became invulnerable meanwhile, the common part (section 5) runs with the modified power [B2].

### 3.6 The trader

The trader goes straight to the common part [B1].

## 4. Critical wounds

### 4.1 The test

A fighter keeps a **critical accumulator** `c` (0 at first), the time `τ` of its last test (none at first) and its
**critical wound**, a body part or none [B8, B8c]. At each reinitialisation all three are reset, `critical_wound_threshold`
(`θ`) and `critical_wound_decrease_quant` (`q`) are read, and, when `θ ≥ 0`, its body parts are loaded (4.2, 4.3)
[B8c]. A test with power `P` and bone `b` [B8]:

1. If `θ < 0`, nothing (and the test reports "no").
2. `Δ` = the seconds since `τ` (the frame clock's ms difference, taken modulo 2³², × 0.001), 0 when there was no
   test since the last reset; `c ← clamp(c + P − q × Δ, 0, θ)`; `τ` = now.
3. If `c ≥ θ`: `c` and `τ` are reset; then, if the fighter's kind allows it now (4.2, 4.3) and `b` is one of its
   listed bones, its critical wound becomes that bone's part, it starts (4.2, 4.3) and the test reports "yes".
4. Otherwise "no".

With `q` = 0 (all shipped sections) `c` never decays: a stalker of threshold 0.3 becomes critically wounded by the hit
that brings the sum of the powers tested since the last trigger to 0.3 or more, if allowed then; a trigger that is
not allowed still empties `c` [D5, M1].

`critically_wounded()` (GO 5.5) answers whether the critical wound is not none [B10c].

### 4.2 Stalkers

- **Parts** [B9]: the section named by `body_parts_section_id` has the keys `head`, `torso`, `hand_left`,
  `hand_right`, `leg_left`, `leg_right`, part numbers 4 to 9 in that order; each key's value names a section whose
  keys are the bone names of that part. A bone name the model lacks is not checked (**believed**: it lists the "no
  bone" value under that part). `critical_wound_body_parts_section` [D6]: head 26 bones (`bip01_head`, the eyes,
  `eyelid_1`, `jaw_1`, `bip01_neck` and both hands with their fingers), torso `bip01_pelvis`, `bip01_tail`,
  `bip01_spine`, `bip01_spine1`, `bip01_spine2`; each arm its clavicle, upper arm and forearm; each leg its thigh,
  calf, foot and toe.
- **Allowed** when [B9b]: the body state of its movement request is standing (1, SM 3.1); no function is registered
  on its global, head, torso or legs motion slot (SMo 3.5); its active slot holds a weapon whose animation slot is 1,
  2 or 3; and it is in its group's combat set (CM 4). Being allowed also resets one flag of its motion state
  (meaning **unestablished**).
- **Start** [B9c]: planner property 29 (`property_critically_wounded`, AP 9) becomes true, and a function is
  registered on the global slot's end notification. When the global slot's motion ends (SMo 3.5) that function sets
  property 29 false and removes itself. Meanwhile SMo 4 rule 2 plays the critical-hit motion of part `k` and
  animation slot `w` (the start guarantees an active weapon with `w` 1 to 3) chosen with the stalker's critical wound
  weights; the motions are in `meshes\actors\critical_hit_grup_*.omf` (SMo 2).
- **Critically wounded** [B9d]: a stalker counts as critically wounded while its critical wound is not none and
  property 29 is true; when asked with property 29 false, its critical wound is cleared.
- **Losing the weapon** [B9d]: when the stalker drops an item while critically wounded and alive, and that item is
  the active one (or it has no active item), property 29 becomes false (**believed**: "drops" is any removal of an
  item from its inventory).
- The critical wound weights the motion choice uses are **believed** to be the specific character's
  `critical_wound_weights` (CH-1, default `1`); where they are parsed was not found (**unestablished**).

### 4.3 Monsters

- **Parts** [B10]: for each part `<p>` of head (0), torso (1), legs (2) whose `critical_wound_anim_<p>` exists, the
  section named by `critical_wound_bones_<p>` lists the bones (its keys) and `critical_wound_anim_<p>` names the
  motion. A monster without any `_anim_` key has no parts and is never critically wounded. Example:
  `dog_critical_wound_bones_head`: `bip01_neck`, `bip01_head`, `bip01_ponytail2`; the legs section 18 bones [D6b].
- **Allowed** when its motion control allows it and its current motion's speed entry is below 1e−7 (**believed**:
  it stands) [B10b].
- **Start**: its critical-wound control is given the part's motion to play (CH-12); when that control ends, the
  critical wound becomes none [B10b].

## 5. The common part

### 5.1 Order

For every creature, with the hit as modified by section 3 [B11, B13]:

1. A `wound_2` (9) hit becomes `wound` (3).
2. The bone factors `h` (hit scale) and `w` (wound scale) are taken for the hit's bone and aimed flag (5.2).
3. The condition hit (5.3) changes the conditions and may open a wound.
4. When it opened or grew a wound: a `burn` (0) hit starts the creature's burn effect for it, a `wound` (3) or
   `fire_wound` (8) hit its blood drops (**believed** particles; not specified here) [B11].
5. Unless the hit is `telepatic` (5) or the creature shows its corpse visual (5.2), blood marks are made for it
   (**believed** marks on surfaces; not specified here) [B11].
6. The changes are applied at once (5.4).
7. If the hit has a bone, the creature's **hit signal** (5.5) gets the amount (5.4), the local direction, the hitter
   and the bone [B13].
8. If the creature is local (**believed** always in single play), its health is now ≤ 0 and it has neither a death
   time nor a killer: it is killed with the hitter's id as killer (6.1) [B13].
9. The hit is handed to the creature's physics part (impulse, direction, position: PH-18, and the dead body PH-15)
   [B13]. (A creature's own impulse step before step 6 does nothing [B13].)
10. If the creature is still alive after step 6, the game is single play and the hitter is another living object
    that is alive: the relations registry records the hit (CH-4) [B11].

The **local direction** is the hit direction expressed in the creature's frame and reversed: it points from the
creature toward where the hit came from [B13].

### 5.2 Bone factors

The table is the one PH 4.3 describes for the player, read from the creature section's `damage` key (all factors 1.0
without the key) [B12], with these points PH 4.3 leaves open:

- each entry is `h, motion number, w[, aimed h]`: an aimed hit uses the fourth number as `h`, or the first when the
  entry has three; the motion number is not used by hits [B12];
- a hit with no bone takes the default entry (aimed or not) [B12].

A creature that came online showing its section's `corpse_visual` (a dead fighter without story id whose death time
lies more than `corpse_remove_game_time_interval` (36) game hours back, CH-26) reads no table, so its factors are 1.0,
and gets no blood marks [B12c]. A model whose user data has `[damage_section]` would instead use the table named by
the configuration's `[damage_section]` `damage`; no model and no configuration file has that section [B12b, D4b].

`stalker_damage` (`config\creatures\m_stalker.ltx`, 45 keys) [D2]: `default` `1.0, -1, 1.0`; `bip01_head`,
`eyelid_1`, `eye_left`, `eye_right` `2.0, 0, 1.0, 5.0`; `bip01_neck`, `jaw_1` `1.0, 0, 1.0`; `bip01_pelvis`
`1.0, 2, 0.3`; `bip01_spine` `1.0, 2, 0.8`; `bip01_spine1`, `bip01_spine2` `0.5, 2, 0.8`; clavicles `1.0, 10, 0.7`
(left) and `1.0, 8, 0.7` (right), upper arms `1.0, 10|8, 0.6`, forearms `0.2, 10|8, 0.5`, hands `0.1, -1, 0.2`, the
18 fingers `0.0, -1, 0.1`; thighs `1.0, 4|6, 0.5`, calves `1.0, 4|6, 0.4`, feet `0.2, 4|6, 0.3`, toes `0.0, -1, 0.2`.
Ten of the 16 tables have entries with a fourth number (`stalker_damage` and the bloodsucker, boar, controller, dog,
flesh, giant, pseudodog, snork and tushkano tables) [D2c]; for example `m_dog_damage`: `default` `0.5, -1, 0.2`,
`bip01_spine` `1.0, -1, 0.5`, `bip01_head` `2.0, -1, 0.5, 10` [D2b].

### 5.3 The condition hit

It is PH 4.4 – 4.6 with the creature's own values [B11b]: the worn outfit is the item in slot 6 of the creature's
inventory, if it has an inventory and the slot holds one (whether a stalker ever has one there: **unestablished**);
`I_t` its immunities (2); `H` = `health_hit_part`, `Q` = `power_hit_part` of its `condition_sect` (or its section),
`h`, `w` from 5.2; health changes only while the creature can be harmed (PH 6). A wound opens or grows only while
health is above 0 (PH 4.6).

### 5.4 Applying at once

Unlike the player, a creature's changes take effect within the hit: the condition update of CH-5 runs once with time
step 0 while health is above 0, adding the hit's health, power, radiation and psy health changes (bleeding and
the other time terms contribute 0) and keeping health within −0.01 … its maximum [B11c]. For creatures nothing else
reacts to the health falling (no reaction hooks) [B11c].

The **amount** handed to the hit signal is the hit's health part as computed by PH 4.5 for types 0, 1, 2, 3, 7, 8 and
10 (`h × H × x` or `H × x`, before the "can be harmed" test). Types 4, 5 and 6 do not compute it: the amount is then
the one left by the latest earlier hit of another type since the condition was reset (0 at first) [B11c, B11d].

### 5.5 The hit signal

- **Stalker**: while alive and not being destroyed, the hit (amount, local direction, hitter, bone) enters its hit
  memory (CM 3.4, which raises script callback 16 `hit`) [B14].
- **Trader**: nothing [B14].
- **Monster**, while alive [B14b, B14c]:
  1. its hearing gets a sound of type 0x80200000 made by the hitter at the hitter's position, power 1 (CH-14's
     hearing; **believed** a hitter is required);
  2. it plays its sound kind 5 (`sound_take_damage`, CH-25);
  3. with a bone (always, as step 7 of 5.1 requires one): its **side** (5.6); the hit effect motion its current
     motion defines for that side is played, unless one was played less than 50 ms before (CH-12); its own hit
     memory (CM 8.4) records the hitter with the time now, the side and the monster's position; its morale is lowered
     by its `Morale_Hit_Quant` and kept within 0 … 1 (**believed**, CH-22); the hit enters its memory as CM 3.4 says
     for monsters; and a living hitter to which its relation is `neutral` (1) is entered as an enemy (CM 8).

### 5.6 The side of a monster hit

From the local direction (x, y, z) [B14c, M1]:

1. the **yaw**: 0 when `|x|` and `|z|` are both below 1e−7; else, when `|z| < 1e−7`, −π/2 for `x > 0` and π/2
   otherwise; else `−atan(x / z)` for `z ≥ 0` and `−(atan(x / z) − π)` for `z < 0`;
2. a yaw below 0 or above 2π is wrapped into [0, 2π);
3. side 2 when π/4 ≤ yaw ≤ 3π/4, else 1 when 3π/4 ≤ yaw ≤ 5π/4, else 3 when 5π/4 ≤ yaw ≤ 7π/4, else 0.

So side 0 is a hit from in front, 1 from behind, 2 from the left (−x), 3 from the right (+x): the sides X 11.4 turns
by 0, π, +π/2 and −π/2.

**Disputed in review:** "left" and "right" are unbacked: no check establishes which of −x and +x is the creature's
left. Established: side 2 is a local direction toward −x, side 3 toward +x.

## 6. Death

### 6.1 Killing

A creature is **killed** by a killer id [B16, B16b, B16c]:

- in the common part (5.1 step 8), by the hitter id the hit carries (env 2);
- by its scheduled update (CH-5's condition update over time) when it is local, its health is ≤ 0 and it has no
  death time: by the id of its condition's last hitter (the hitter of the last condition hit that had one), or by its
  own id when the last condition hit had no hitter [B16b];
- by the script `kill(who)`: by `who`'s id, its own when `who` is nil; a dead creature (death time set) is not killed
  again and the message "attempt to kill dead object %s" is printed [B16c].

Killing records, unless the killer id is the creature's own and it already has a killer [B16]:

1. its **killer id**, its **death time** (the frame clock, ms) and its **game death time** (the game time);
2. unless the creature is being destroyed: it sends the die event (event 6, carrying the killer id as `u16` and a
   `u32` 0) to the server, when the game runs a local server with a client (always in single play) [B16].

### 6.2 The server

On event 6 the server, in single play [B17c, B17d]:

1. records in the creature's simulation object the killer's id as the Creature block's killer id (`sav` 7.4);
2. when the simulation runs (always in a single-play game), the creature's death: the Creature block's death time
   becomes the game time now and its health −1; a stalker that has a smart terrain is released by it (**believed**,
   CH-28);
3. sends the event on to the clients, so it arrives back at the creature [B17c].

Event 7, sent by the dying creature in single play (6.3), sets the Creature block's killer id again to the killer's
id [B17c].

### 6.3 Dying

When event 6 arrives at a creature, the object with the carried id (none if there is no such object) is its killer
and it **dies** [B17, B17b]:

1. in single play, the relations registry records the kill (CH-4);
2. if it has no death time yet, it gets the frame clock and the game time; its health becomes −1; it leaves its
   group's bookkeeping;
3. script callback 8 `death` is raised with the creature and the killer (OC);
4. in single play it sends event 7 with the killer's id (6.2) [B17b].

Kind-specific additions:

- **Stalker** [B18, B22]: before that, a killer that is a stalker running its combat planner in some of its actions
  (as 3.5 item 5) plays its sound kind 22 (`sound_enemy_killed_or_wounded`); its sound player is reset (**believed**:
  its sounds stop); it plays its death
  sound: kind 1 (`sound_anomaly_death`) when the killer's class id is in its `killer_clsids`, else kind 0
  (`sound_death`) (6.4); the dying-fire flag is decided (SP 3.2). After it: every item of its inventory whose section
  is one of the ammunition sections of the weapon in its active slot is destroyed (event 8).
- **Monster** [B18b]: its death sound: kind 8 (`sound_die_in_anomaly`) when the killer's class id is in its
  `killer_clsids`, else kind 7 (`sound_die`); it leaves its squad (CH-22).
- **Trader**: nothing more [B17b].

### 6.4 Killers

`killer_clsids` is a comma-separated list of class ids [B18c]. A killer counts when there is one and its class id is
in the list. In the data every fighter section lists the anomaly zone class ids `Z_MINCER`, `Z_GALANT`, `ZS_BFUZZ`,
`ZS_MBALD`, `ZS_GALAN`, `ZS_MINCE` [D1]: a creature killed by such a zone dies with its "anomaly" sound; one killed by
a zone of class `Z_MBALD`, `Z_RADIO` or `Z_TORRID` (env 1.1) does not.

### 6.5 Coming online dead

When a creature comes online, its health and killer id are taken from its Creature block (its own id as killer
counts as none); a dead one (health ≤ 0) takes the block's death time as its game death time and the frame clock now
as its death time [B19]. So a dead creature coming online is not killed again (5.1 step 8 and 6.1 test the death time).

### 6.6 The Creature block

`sav` 7.4's health, killer id and death time are the fields 6.2 sets [B17d]: a creature killed in play is saved with
health −1, the killer's id and its game time of death (OS 6.4 then removes the body).

## 7. Scripts

- **Wiring** (`xr_logic`): a logic section's `on_hit` enables the scheme `hit` (`xr_hit`) for stalkers, monsters and
  helicopters; `on_death` enables `death` (`xr_death`) for stalkers and `mob_death` for monsters [S1b].
- **Binders**: the stalker binder passes the hit callback (OC 16) on to its active scheme, `combat_ignore`, `combat`
  and `hit` schemes, and, for an amount above 0, to `sr_territory` and `xr_wounded`; the death callback (OC 8): when
  the killer is the player, the kill statistics; the `death` and active schemes; `sr_territory`; `sr_light`; the
  smart terrain; `death_manager`'s item release [S4b]. The monster binder passes the hit to its `hit` scheme and the
  death to `mob_death` and its active scheme, tells the smart terrain, and then hits the dead monster itself:
  `fire_wound`, power 1, impulse 10, bone `pelvis`, direction from the monster toward the player, hitter itself [S4].
  Both read the killer's id without testing for a killer, so a death without killer raises a script error there
  [S4, S4b].
- **`xr_hit`** [S1]: a hit with amount 0 is ignored; otherwise the storage's `hit.who` becomes the hitter's id (−1
  without a hitter; that branch names an undefined variable and raises a script error); then, when the object has an
  active scheme, the hit scheme's switch conditions may switch its logic section.
- **`xr_death`** [S2]: the storage's `death.killer` becomes the killer's id (−1 without); with the player present, the
  `on_info` and `on_info2` condition lists of the `on_death` section are evaluated.
- **`mob_death`** [S3]: `death.killer` and `death.killer_name` become the killer's id and name (without a killer the
  branch indexes an undefined variable); then its switch conditions may switch the logic section.
- **Readers**: the conditions `hitted_by`, `hit_by_actor`, `killed_by`, `killed_by_actor`, `actor_enemy` and
  `esc_tutorial_flesh_died_in_anomaly` read these records [S4c].

## 8. Effects not specified here

Named so far as the program was read, each **believed**: the burn effect and blood drops of a wound and the blood
marks (5.1 steps 4, 5); the physics of a hit and the dead body (PH-18, PH-15); the danger mark (3.5); the item
handler's reaction (3.5); the monster's side motion, morale and squad (5.5, 6.3; CH-12, CH-22); the sounds (CH-25);
the relations registry (CH-4); the kinds of CH-23.

## 9. Verification facts and worked examples

Computed from this specification (shipped values unless said) [M1]:

| Case | Power after section 3 | Health change | Other |
|---|---|---|---|
| E1: novice with model `green_stalker_2` (`no_resistance`, `kurtka_mask_damage`), `fire_wound` 0.5 at `bip01_spine` | 0.35 (0.5 − 0.15) | −0.35 | power 0 (`Q` 0); wound type 8 size 0.28, amount 0.14 … 0.42 |
| E2: the same at `bip01_head` | 0.45 | −0.9; aimed −2.25 (dies) | |
| E3: the same at `bip01_spine1` | 0.35 | −0.175 | |
| E4: `fire_wound` 0.1 at `bip01_spine` | 0.01 (the `hit_fraction` floor) | −0.01 | |
| E5: the E1 stalker wounded, any `fire_wound` | 1000 | | |
| E6: an explosion's hit 0.5 (bone 0) on a stalker of model immunity `explosion` 1.0 | 0.5 | −0.5 (`h` not used) | wound 0.5 |
| E7: `dog_normal` (`dog_immunities_normal` `fire_wound` 0.5; `m_dog_damage`), `fire_wound` 0.5 at `bip01_spine` | 0.5 | −0.25 | power −0.25; wound 0.125; aimed at `bip01_head`: −2.5 |

- Critical accumulator, threshold 0.3, decrease 0: powers 0.2 then 0.2 → the second triggers and `c` is 0 after;
  one power 0.35 triggers; threshold 1.1 (zombied): 0.35 three times never triggers. With a synthetic decrease of
  0.05 per second: 0.2, then 0.2 2.001 s later gives 0.29995, no trigger; 0.2, then 0.15 3 s later gives 0.2.
- Monster sides for local directions (0, 0, 1) 0; (0, 0, −1) 1; (−1, 0, 0) 2; (1, 0, 0) 3; (0.3, 0, 1) 0;
  (1, 0, −1) 1; (−1, 0, 0.5) 2.
- Rank factor with a synthetic `n` 0.5, `e` 1.0: rank 50 → 0.75, rank 330 → 1.0; with the shipped values 1.0.
- E1's 0.35 alone reaches 0.3: the stalker becomes critically wounded with part torso (5) if allowed (4.2), and plays a
  motion of global list 5 + 6w − 6 (SMo 4).

## 10. Settlements

- SMo 3.5: functions are registered on the global slot by the critical wound (4.2); SMo 4 rule 2's case without an
  active item does not arise at a critical wound's start (the start requires a weapon with animation slot 1 to 3),
  but the item can be lost later (4.2 "losing the weapon").
- CM 8.4: the value a monster's hit record holds is the hit's side (5.6).
- X 11.4: which side a hit gets is 5.6.
- GO 5.5: `invulnerable` makes a fighter ignore hits (3.1); `wounded` affects hits as 3.4, 3.5 and 4 say.
- CD 5.2: what a collision hit then does to a creature is sections 3 – 6.

## 11. Unestablished and believed

- What the killer id is for a hit made without a hitter (6.1: the carried id).
- The planner flag of 3.5 item 2; the item handler's reaction (3.5 item 4); which combat-planner actions make the
  hitter's or killer's sound (3.5 item 5, 6.3).
- The flag of the stalker's motion state that being allowed resets (4.2); what "losing an item" covers (4.2).
- Where a stalker's critical wound weights are parsed (4.2).
- The monster's "allowed" test beyond the speed entry (4.3) and what its critical-wound control does (CH-12).
- Whether a stalker or the trader ever wears an outfit in slot 6 (5.3).
- A bone name of a part's section that the model lacks (4.2).
- That the creature is always local in single play (5.1, 6.1).
- The monster hearing's need for a hitter (5.5).
- That `hit_power`, `hit_type` and the simulation object's immunities are never used (1.2).
- The burer, zombie and poltergeist rules (3.2, CH-23).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the creature sections, `config\creatures\m_stalker.ltx` and the monster
  files, `immunities.ltx`, `damages.ltx`, `[ranks_properties]`, `[monsters_common]`, the critical-wound bone
  sections); the user data of the 254 actor and monster models and of every model (`[damage_section]`); the scripts
  `xr_hit`, `xr_death`, `mob_death`, `xr_logic`, `xr_motivator`, `bind_monster`, `xr_conditions`.
- Analysis: static analysis of `bin\xrGame.dll` (a headless whole-binary decompilation and instruction listing with
  Ghidra, tables of virtual functions from run-time type information, constants read from the binary): the hit event's
  arrival, the stalkers', monsters' and trader's hit handling, the common living-object and entity parts, the
  condition hit and update, the bone factor table, the immunity and bone protection loaders, the spawn of a stalker,
  the critical-wound test, parts, start and end for both kinds, the hit signals, killing, the die event on client and
  server, the dying steps, the Creature block's writer, the script functions `invulnerable`, `wounded`,
  `critically_wounded` and `kill`; the numbers of section 9 recomputed by a throwaway model written from this text.
  The program was not executed.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Section 7, monster binder: on death it also adds to the kill statistics when the killer is the player, and passes
  the death to its active scheme only while it has an active section.
