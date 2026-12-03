# Simulation objects made from a section: state at creation

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the state a simulation
object has when it is made from a configuration section rather than read from a record: the value of every field
of its spawn packet, object state and update data (`sav` 7.2–7.5) as the construction for the section, the
construction's reading of the section and the object's initialisation leave them, for every simulation kind of
`sav` 7.4.2; then what the later steps of a creation by section (spec K 7.1) change. It is the ground for scripts'
`create(section, …)` of kinds other than items (`scripts\se_respawn.script` creates stalkers and monsters this
way) and gives the PDA's fields when no supplies step sets them.

Builds on (not repeated): `docs/formats/sav.md` (cited as `sav`; 7.2 spawn packet, 7.3 update packet, 7.4
blocks and layouts per class id, 7.5 scripted additions, 10.3 objects created at run time),
`docs/behavior/script-api-simulation-registry-and-game-graph.md` (cited as K; 7.1 `create`, 7.4 registration),
`docs/behavior/script-api-class-ids-and-the-object-factory.md` (cited as C; 6 creation through the factory),
`docs/behavior/script-api-simulation-objects.md` (cited as J; 2.2 constructing, 5.4 `on_spawn`),
`docs/behavior/player-state.md` 3.1 (cited as `player`: the record of an item created by section),
`docs/behavior/character-identity.md` (cited as `identity`; 1.1 the Trader-like values, 4.4 objects created
during play), `docs/behavior/offline-simulation.md` (cited as `offline`; 5.4 the Monster-like update fields),
`docs/behavior/original-determinism.md` 2.2 (the shared random generator),
`docs/behavior/script-api-relations-community-and-ranking.md` (cited as Q; the `[monster_communities]` list),
`docs/formats/ltx-config.md`.

Conventions:

- **Kind** names and class ids are `sav` 7.4.2's; block names (Object, Visual, Skeleton, Creature, Creature
  update, Monster-like, Monster-like update, Trader-like, Item, Item update, Zone, Anomaly) are `sav` 7.4.1's. A
  scripted class id (`sav` 7.4.2 †) has the values of its kind; its script's additions are section 5.
- **Construction** is the making of the object for a section by the object factory (C 6), including the
  object's initialisation that follows it (J 2.2); **creation by section** is K 7.1 (and the supplies' creation
  that uses the same step, `player` 3.1).
- **Not set** means that no step of the construction stores the field: the object's memory comes from the
  engine's allocator, which does not clear it, so the value a record would carry is **unestablished** (whatever
  the memory held) [C2, C3].
- "The section's `k`" is key `k` of the section the object is made for, read with `ltx-config`'s rules (parents
  included). "Read without a test" means that a section lacking the key is the configuration reader's failure
  (a missing key is fatal: believed, the configuration reader was not examined here).
- Statements are static (read from the shipped `bin\xrGame.dll`, the shipped scripts and the data); the game was
  not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**.
- Bracketed labels are the assertions of `checks/state-at-creation/checks.py` in the dirty workspace
  (`python3 -I checks.py`), except [OS3] and [SC4], which are checks of `checks/conflicts-1979/run_all.py` in the dirty workspace (`python3 -I run_all.py`).

## 1. Scope

Every simulation kind of `sav` 7.4.2, i.e. every class id there, made by the factory from a section of that class
id. The values are those of the object right after the construction and creation steps named; once the object has
been online, or a record has been read into it, its fields are those it was given then (outside this
specification). Items are covered by `player` 3.1 and `sav` 10.3; section 4.14 adds only what those do not give.

The player's kind (`O_ACTOR`) is included for completeness; its object is made from its spawn record in the game
(`offline` 8.1), not by section.

## 2. Construction and creation

### 2.1 Construction

1. The factory makes the object of the section's class id (C 6): engine kinds by their own construction for the
   section; a scripted class id by its script class's constructor with the section, which builds the engine part
   with the same construction as the engine kind it derives from [F2, F3].
2. Then the object's **initialisation** runs (and its result, the object itself, is required: an absent result is
   an assertion failure) [F1]. By kind it does [I1, I2]:
   - trader, stalker, player: replaces the Object block's custom data by its text followed by the characters
     CR LF `[game_info]` CR LF (exactly `<old text>\r\n[game_info]\r\n`; an empty custom data gives
     `\r\n[game_info]\r\n`); the text is formed in a buffer of 4,096 bytes (what a longer text does is
     **unestablished**);
   - monsters (every monster class id, the psy-dog phantom and the monster group included) and stalkers: apply the
     custom data's `[alife]` `terrain` key (`offline` 7.4) and make the object's offline brain; for a stalker the
     brain holds the preferences of 4.7;
   - online/offline group: clears state flag 0x80 (4.1);
   - the other kinds: nothing that a record holds.

No shipped script class overrides the initialisation (J 6).

### 2.2 Creation by section

K 7.1 steps 2–5 (and `player` 3.1 for supplies): the creation then sets the spawn packet's section to the section
asked for (the monster group's construction may have used another, 4.8), game type 1, the byte after it 255, the
id, parent id, phantom id 0xFFFF, the position, version 118 and the name, a weapon's magazine (`sav` 10.3), spawn id
0xFFFF, and the game vertex and level vertex given to it; it registers
the object (K 7.4), creates its supplies and calls its `on_spawn` [K1]. Section 7 gives what these later steps
change.

## 3. Spawn packet

Every kind [A1, A2, K1]:

| Field | Value at creation by section |
|---|---|
| section | the section asked for |
| name | as K 7.1 step 3 |
| game type, following byte | 1, 255 (the construction alone leaves 0, 254) |
| position | as given to the creation |
| angles | (0, 0, 0) |
| respawn time | 0 |
| id, parent id | as K 7.1 step 2 |
| phantom id | 0xFFFF |
| flags | 0 (a save adds 0x20 and 0x01, `sav` 7.2) |
| version | 118 |
| script version | written as 7 by every record writer (`sav` 10.3); the object's own value is 0 |
| client data | empty |
| spawn id | 0xFFFF |

No kind's construction changes a spawn-packet field after the common part [A2].

## 4. State and update by block and kind

### 4.1 Object block

| Field | Value |
|---|---|
| game vertex | 0xFFFF after construction; the creation's argument (K 7.1) |
| distance | 0 |
| direct control | 1 |
| level vertex | 0xFFFFFFFF after construction; the creation's argument |
| state flags | 0xFFFFFFBF (every bit but 0x40), except for the kinds below |
| custom data | the whole text of the file named by the section's `custom_data` (looked up in the game's configuration folder, the folder of `config\system.ltx`), else empty; if the file does not exist the log message `! cannot open config file <name>` is given (believed: with the name) and the custom data stays empty; then 2.1's initialisation for traders, stalkers and the player |
| story id, spawn story id | −1, −1 |

[O1, A1, I1]. State flags by kind [O2, O3, F2, I2]:

| Kinds | State flags |
|---|---|
| crow, phantom, the bolt (`II_BOLT`), vehicle, skeleton object, hanging lamp, breakable, the searchlight (`O_SEARCH`) | 0xFFFFFFBA (0x01 and 0x04 also clear) |
| helicopter | 0xFFFFFFB2 (0x01, 0x04, 0x08 also clear) |
| physics object (`O_PHYSIC`, `P_DSTRBL`, `O_PHYS_S`) | 0xFFFFFF3A (0x01, 0x04, 0x80 also clear) |
| zone, anomaly, visual anomaly, torrid zone, level changer, restrictor, smart zone, team base | 0xFFFFFF3E (0x01 and 0x80 also clear; 0x1000 set) |
| online/offline group | 0xFFFFFF3F (0x80 also clear, by the initialisation) |
| every other kind (player, stalker, trader, monster, monster group, climbable, every item kind but the bolt, `W_MOUNTD`, `SCRPTOBJ`, `O_INVBOX`, stationary gun) | 0xFFFFFFBF |

### 4.2 Visual block

- Model: the section's `visual` with everything from its last `.` removed and lower-cased (`player` 3.1's rule),
  when the section has the key; empty otherwise [V1]. A monster (every monster class id, the psy-dog phantom and the
  monster group) reads `visual` without a test [V2].
- Visual flags: 0 [V1].
- The construction gives the object's visual part a **startup animation** `$editor` [V1]; the Skeleton block and
  several kinds' animation fields write it (4.3, 4.12, 4.13).

### 4.3 Skeleton block

Every kind with it (player, stalker, monster, monster group, vehicle, helicopter, hanging lamp, physics object,
skeleton object) [S1]:

| Field | Value |
|---|---|
| startup animation | `$editor` (the visual part's, 4.2) |
| skeleton flags | 0, so no bone state follows (`sav` 7.4.1) |
| source id | 0xFFFF |

All 276 monster records of `spawns\all.spawn` carry these three values [S2].

### 4.4 Creature block and Creature update

| Field | Value |
|---|---|
| team, squad, group | 0, 0, 0 (team changed by `on_spawn`, section 7) |
| health | 1.0 |
| dynamic out-restrictions, dynamic in-restrictions | none (count 0 each) |
| killer id | 0xFFFF |
| death time | 0 |

[C1]. The section's `ef_creature_type` is read without a test (it is not part of the record) [C1].

Creature update: health 1.0; timestamp and flags byte **not set**; position the spawn packet's; model yaw, yaw,
pitch, roll 0; team, squad, group as the state's [C2].

### 4.5 Monster-like block and Monster-like update

| Field | Value |
|---|---|
| out-restrictions, in-restrictions | empty texts |
| smart-terrain id | 0xFFFF |
| smart-terrain task reached | 0 |

Update: next game vertex and previous game vertex 0xFFFF (copied from the Object block's game vertex while it is
still 0xFFFF), distance from the previous vertex 0, distance to the next vertex 0 [M1]; the values `offline` 5.4
reports for every stalker and monster record of `spawns\all.spawn`. The construction reads the section's
`MaxHealthValue`, `eye_range`, `going_speed` and `terrain` without a test, `hit_power`, `hit_type`,
`immunities_sect`, `retreat_threshold`, `current_level_going_speed` and `rank` when present, and
`[monsters_common] stay_after_death_time_interval` without a test; none of them is part of the record (the health
of 4.4 stays 1.0) [M1].

### 4.6 Trader-like block

| Field | Value |
|---|---|
| money | the section's `money`, else 0 |
| specific character | empty |
| trader flags | 0; 1 for a stalker (4.7) |
| character profile | the section's `character_profile`, else `default` |
| community | −1 |
| rank, reputation | −2,147,483,647 each |
| character name | empty |

[T1, T2]. These are `identity` 1.1's initial values; the trader flags are not given there. The construction reads
`max_item_mass` without a test (not part of the record) [T1]. In `spawns\all.spawn` 1,071 of the 1,073 stalker
records have trader flags 1 and 2 have 0; the trader record has 0 [T3]. What bit 0 of the trader flags means is
**unestablished**.

### 4.7 Stalker (`AI_STL`, `AI_STL_S`)

State (`sav` 7.4.2 order): Trader-like (4.6, trader flags 1); Monster-like with its Object, Visual and Creature
blocks (4.1–4.5); equipment preferences: count 5, then 5 bytes; main-weapon preferences: count 4, then 4 bytes;
Skeleton (4.3) [H1, H2, H3].

- Each preference byte is a draw of the shared random generator (`original-determinism` 2.2) modulo 3 (0, 1 or 2):
  the 5 equipment preferences first, in order, then the 4 main-weapon preferences, drawn when the initialisation
  makes the brain (2.1) [H1]. The counts are the maximum results of the equipment-type and main-weapon-type
  evaluation functions, which the program requires to be 5 and 4 (assertion "Recompile Level Editor and xrAI and
  rebuild file "game.spawn"!" otherwise) [H1].
- Update: the Monster-like update (4.5), then the start dialog: empty (the single byte 0) [H2].

### 4.8 Monster, psy-dog phantom, monster group

- **Monster** (every monster class id of `sav` 7.4.2, `SM_*` included) and **psy-dog phantom** (`AI_DOG_F`):
  Monster-like (4.1–4.5), Skeleton (4.3), special object id 0xFFFF; update: the Monster-like update [B1].
- **Monster group** (`AI_FLE_G`): its monster part is constructed for the section named by the section's
  `monster_section` (the section itself when it has no such key), so every part of its construction (custom data,
  Visual, Creature, Monster-like) reads that section; then the group part: flag 1, the `u16` 1, no members (count 0). Update: the
  Monster-like update, then the flag 1 [G1]. The creation then sets the spawn packet's section to the section
  asked for (2.2) [K1].
- No class id makes the zombie-monster kind of the engine's script interface; `AI_ZOM` is a plain monster [F4].

### 4.9 Crow, phantom

Creature (4.1–4.4, state flags 0xFFFFFFBA); update: the Creature update.

### 4.10 Trader (`AI_TRADE`, `AI_TRD_S`)

Object, Visual, Trader-like (4.6, trader flags 0); no update [P0]. Its custom data gains the `[game_info]` line
(2.1).

### 4.11 Player (`O_ACTOR`)

Creature (4.1–4.4), Trader-like (4.6, trader flags 0), Skeleton (4.3), holder id 0xFFFF. Update: the Creature
update, then the player block of `sav` 7.4.2 with acceleration and velocity zero vectors (each written as direction
0x0000 and length 0, `sav` 7.4.2's compressed direction), radiation 0, physics element count 0 (so nothing after
it); movement state and active-weapon byte **not set** [X1].

### 4.12 Zones and restrictors

- **Restrictor** (`SCRIPTZN`, `SPACE_RS`, `SPC_RS_S`), **smart zone** (`SMRTZONE`, `SMRTTRRN`, `RE_SPAWN`):
  Object, Shape with no shapes (the count byte 0), restrictor type 0 [Z1, L2].
- **Zone** (`Z_ZONE`): Object, Shape (none), restrictor type 0, maximum power = the section's `min_start_power`
  (read without a test), owner id 0xFFFFFFFF, enabled time 0, disabled time 0, start-time shift 0 [Z2].
- **Anomaly**: the Zone fields, then offline interactive radius 30, artefact spawn count 32, artefact position
  offset **not set** (nothing of the construction or of the anomaly's artefact spawning stores it) [Z3].
- **Visual anomaly**: the Anomaly fields, Visual (4.2), idle animation `$editor` (the visual part's startup
  animation), attack animation empty [Z5].
- **Torrid zone**: the Zone fields, motion empty [Z4].
- **Level changer**: Object, Shape (none), restrictor type 0, destination game vertex 0xFFFF, destination level
  node 0xFFFFFFFF, destination position (0, 0, 0), destination direction (0, 0, 0), destination level empty,
  destination graph point empty, silent 0 [L1].
- **Team base**: Object, Shape (none), restrictor type 0, team 0 [L2, F2].
- **Climbable**: Object, Shape (none) [Z1].

None of these has an update.

### 4.13 Physical and other objects

- **Physics object**: Object, Visual, Skeleton (4.3), physics type 3, mass 10.0, fixed bones empty [Q1].
- **Hanging lamp**: Object, Visual, Skeleton (4.3), then the lamp block [Q2]:

  | Field | Value |
  |---|---|
  | colour | 0xFFFFFFFF |
  | brightness | 1.0 |
  | colour animator | empty |
  | range | 10.0 |
  | light flags | 0x1C |
  | startup animation | `$editor` (4.2) |
  | fixed bones | empty |
  | health | 100.0 |
  | virtual size | 0.1 |
  | ambient radius | 10.0 |
  | ambient power | 0.1 |
  | ambient texture, light texture, light bone | empty |
  | spot cone angle | 2.0943952 (the single-precision value of 2π/3) |
  | glow texture | empty |
  | glow radius | 0.7 |
  | ambient light bone | empty |

- **Vehicle**: Object, Visual, Skeleton (4.3), health 1.0 [Q3].
- **Helicopter**: Object, Visual, motion empty, Skeleton (4.3), startup animation `$editor`, engine sound empty
  [Q3].
- **Breakable**: Object, Visual, health 1.0 [Q4].
- **Skeleton object**: Object, Visual, Skeleton (4.3).
- **Plain visual object** (`O_SEARCH`, `W_MOUNTD`, `SCRPTOBJ`, `O_INVBOX`): Object, Visual.
- **Stationary gun**: Object, Visual; update: working flag and aim direction **not set** [Q5].
- **Online/offline group**: Object, no members (count 0) [Q6].

Floating-point values are the single-precision values of the numbers given (0.1 and 0.7 as their nearest single
values).

### 4.14 Items

`player` 3.1 and `sav` 10.3 give the record of an item created by section. In addition:

- **PDA** made without a supplies step setting it (a script's `create` of `device_pda` or of another `D_PDA`
  section): original owner id 0xFFFF, specific character empty, info portion empty [N1]. (`player` 3.1's
  owner 0 and specific character `actor` are set by the player's supplies step.)
- **Ammunition**: rounds left = the section's `box_size` (read without a test), in the state and the update;
  `create_ammo` then sets it (K 7.2) [N2].
- **Item update** first byte: **not set** by the construction [N3] (`player` 3.1 leaves it unestablished).
- **Bolt**: state flags 0xFFFFFFBA (4.1) [N4].
- Item condition: 1.0, or the section's `condition` when present (`player` 3.1) [N3].

## 5. Scripted additions at construction

The script classes' constructors set the fields their state writers append (`sav` 7.5) [SC1, SC2]:

| Class ids | Appended at construction |
|---|---|
| `AI_STL_S` | job-online mode 2, was in a smart terrain 0, death items dropped 0 (bytes 02 00 00) |
| `SM_*` | job-online mode 2, was in a smart terrain 0 (bytes 02 00) |
| `SMRTTRRN` | duration end unset, idle end unset, working 0 (bytes 00 00 00) |
| `RE_SPAWN` | no spawned objects (byte 00) |
| `ZS_MBALD`, `ZS_GALAN`, `ZS_MINCE`, `ZS_BFUZZ` | no last artefact spawn (byte 00; single-player games only, `sav` 7.5) |

A smart terrain's registration of a character sets its "was in a smart terrain" to true (`scripts\smart_terrain.script`)
[SC3]. Its job-online mode is set when it begins a job, not when the job is given to it, and cleared (none) when
its job is freed (smart-terrain-jobs.md 4.4–4.6; `scripts\xr_gulag.script`) [SC4]; when these happen during a
creation is section 7.

## 6. Worked examples

From the sections the shipped respawners name: the 94 `RE_SPAWN` records of `spawns\all.spawn` name 118 sections
in their `[respawn] respawn_section` lists: 62 of class id `AI_STL_S` (59 with `custom_data =
stalker_custom_data.ltx`, whose file `config\stalker_custom_data.ltx` holds the text `; stalker_custom_data.ltx`,
and 3 naming files of `config\scripts\pri\`), 26 of `SM_*` class ids (none with `custom_data`), and 30 item sections
[W1].

**`agr_bandit_respawn_1`** (`AI_STL_S`; `visual = actors\hero\stalker_novice.ogf`, `money = 5000`,
`character_profile = sim_bandit_novice`, `custom_data = stalker_custom_data.ltx`) [W2], after construction:

- Trader-like: money 5000, specific character empty, trader flags 1, profile `sim_bandit_novice`, community −1,
  rank and reputation −2,147,483,647, name empty.
- Object: game vertex and level vertex from the creation, distance 0, direct control 1, state flags 0xFFFFFFBF,
  custom data `; stalker_custom_data.ltx\r\n[game_info]\r\n`, story ids −1.
- Visual: `actors\hero\stalker_novice`, flags 0. Creature: 0, 0, 0, health 1.0, no restrictions, killer 0xFFFF,
  death time 0. Monster-like: empty, empty, 0xFFFF, 0. Preferences: 5 and 4 draws modulo 3. Skeleton: `$editor`,
  0, 0xFFFF. Script: 02 00 00.
- Update: health 1.0, timestamp and flags not set, the position, 0, 0, 0, 0, team 0, squad 0, group 0, 0xFFFF,
  0xFFFF, 0, 0, start dialog empty.
- Its species is `human`, whose number is 255, so `on_spawn` leaves team 0 (section 7) [OS2].

**`dog_weak`** (`SM_DOG_S`; `visual = monsters\dog\dog`) [W2]: Object as above with custom data empty; Visual
`monsters\dog\dog`; Creature and Monster-like as above; Skeleton `$editor`, 0, 0xFFFF; special object id 0xFFFF;
script 02 00; its species `dog` has the number 43, so `on_spawn` sets its team to 43 [OS2].

## 7. What the later steps of a creation by section change

In K 7.1's order:

1. **Registration** (K 7.4): the scripts' `on_before_register` and `on_register`. A scripted stalker's
   `on_register` runs its brain update when it is alive and its smart-terrain id is 0xFFFF (K 7.4), which may give
   it a smart terrain and so change its smart-terrain id and the scripted fields of section 5 (believed; the smart
   terrains' choice is outside this specification).
2. **Supplies**: the objects the object carries (`player` 3.1 for the rules; `identity` 4.4 for a character: the
   choice of its specific character fills the Trader-like block's specific character, community, rank,
   reputation and name, and `identity` gives what else it sets).
3. **`on_spawn`** of every creature kind (crow, phantom, player, stalker, monster, psy-dog phantom; not the
   monster group) [OS1]:

   **Disputed in review:** the monster group is not excluded. Its `on_spawn` is the monster's: both dynamic
   restriction lists are emptied, the team and death-time steps below are skipped for a group (the step that
   excludes "a group" is this one), and then the monster's item step of J 5.4 runs, read from the section the
   object now has (the section asked for, 2.2), not from its `monster_section`.
   - both dynamic restriction lists are emptied;
   - the team becomes the number paired with the section's `species` in `[monster_communities] communities` of
     `config\creatures\game_relations.ltx` (Q), unless that number is 255 (then the team is unchanged); a species
     the list lacks: **unestablished**;
   - if health is ≤ 0, the death time becomes 0 (not the case at creation: health 1.0).

   The section's `species` is read without a test. This step runs for stalkers and the player too [OS1] (J 5.4).
   With the shipped data, of the 95 stalker sections (94 of class `AI_STL_S`, 1 `AI_STL`) 86 have species
   `human`, number 255 (team unchanged), and 9 have `zombie`, number 48 (`stalker_zombied`,
   `stalker_fresh_zombied`, `stalker_monolith`, `rad_zombied_respawn_1` … `_3`, `yan_zombied_respawn_1` … `_3`),
   whose team becomes 48; at a New Game this gives team 48 to 349 stalker records of `spawns\all.spawn` (263
   `stalker_monolith`, 86 `stalker_zombied`) [OS3]. Monsters then may create their item (J 5.4).

## 8. Verification facts

- All 276 monster records of `spawns\all.spawn`: startup animation `$editor`, skeleton flags 0, source id 0xFFFF,
  special object id 0xFFFF [S2].
- Trader flags in `spawns\all.spawn`: stalker records 1,071 × 1 and 2 × 0; the trader record 0 [T3].
- The records of `spawns\all.spawn` were not all made by this construction: 25 of the 1,073 stalker records end
  their custom data with `\r\n[game_info]\r\n`, 1,048 do not, nor does the trader record [T4].
- `[monster_communities] communities` has 20 entries; `human` 255, `dog` 43 [OS2], `zombie` 48 [OS3].
- The respawners' sections and the worked-example keys: [W1], [W2].

## 9. Unestablished

- The values of the fields marked **not set**: the Creature update's timestamp and flags byte (every creature
  kind), the player's movement state and active-weapon byte, the anomaly's artefact position offset, the
  stationary gun's update, the Item update's first byte. A writer that must write a record before the object has
  been online may write 0 for them (believed harmless: not examined).
- What a custom-data text longer than the initialisation's 4,096-byte buffer does (2.1).
- The meaning of trader flags bit 0 (4.6).
- The team of a creature whose `species` is not in `[monster_communities] communities` (7).
- That the configuration reader stops the game on a key read without a test that the section lacks (conventions).

## 10. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); archives `gamedata.db0` … `gamedata.dbd`;
  binaries `bin\xrGame.dll`, `bin\xrCore.dll` (its allocator).
- Data examined: `spawns\all.spawn` (stalker, trader, monster and respawner records), the `system.ltx` tree (the
  respawners' sections, `[monster_communities]`), `config\stalker_custom_data.ltx`, `config\scripts\pri\`
  respawn custom-data files, `scripts\se_stalker.script`, `se_monster.script`, `se_zones.script`,
  `se_respawn.script`, `smart_terrain.script`, `xr_gulag.script`, `utils.script`, `class_registrator.script`.
- Analysis: static analysis of `xrGame.dll` (Ghidra decompilation and disassembly): the object factory's engine
  entries and their creation functions, the construction of every simulation kind and of the script variants, the
  initialisation of each kind, the state and update writers of every block, the creation by section, the
  creatures' `on_spawn`, the stalker's offline brain construction and the species table; of `xrCore.dll`: the
  allocator. The program was not executed.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Section 1 says `player` 3.1 and `sav` 10.3 cover items, but `player` 3.1 gives the record of five item kinds
  only; not given at creation by section: the weapon-with-grenade-launcher update's grenade mode, the shotgun
  update's list of loaded-round ammo types, the document's info portion, the knife's state, and the Weapon state
  and update of weapon kinds other than the binoculars.
