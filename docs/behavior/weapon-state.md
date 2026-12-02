# Weapon ammunition and firing state

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the ammunition, firing and
condition state of a weapon as far as a saved game holds it: the magazine and its rounds, the current ammunition type,
the fire mode and the condition a weapon loses per shot; the configuration keys `ammo_mag_size`, `ammo_elapsed` and
`box_size`; the copy of this state that the simulation keeps for every weapon (the Weapon state and Weapon update of
`docs/formats/sav.md` 7.4) and how the game keeps it current; what a save therefore holds and what a weapon has when it
comes online again, after loading a save among other times; the ammunition boxes' rounds. It is PS-7 of
`docs/behavior/narrowed-specs-scope.md` (4.3) and owns the names `docs/behavior/weapons-scope.md` section 5 gives PS-7.
What reloading, changing the ammunition type, the fire modes and the wear per shot do in play is specified by the
approved specifications below and not repeated.

Builds on (not repeated):

- `docs/formats/sav.md` (cited as `sav`): the Weapon state, Weapon update and Item update (7.4.1), the layouts per class
  id (7.4.2), `q8` (7.4.1), client data and its weapon parts (8), objects created at run time and their state at
  creation (10.3), the save request and the level-change save (1).
- `docs/behavior/weapon-states.md` (`WS`): kinds (1), hand states, requests and event 19, creation and loading (2).
- `docs/behavior/weapon-reloading.md` (`WR`): ammunition types, current and pending type, rounds, the shown name (1),
  boxes (2), `wpn_reload` (3), filling (4), `wpn_next` (5), the cartridge-by-cartridge reload (6).
- `docs/behavior/weapon-firing.md` (`WF`): firing kinds (1), the trigger (2), one round per shot (4.2), fire modes,
  their index, queue and counter (5).
- `docs/behavior/weapon-misfires.md` (`WM`): the condition and the wear per shot (2), the jam and its saving (5).
- `docs/behavior/weapon-zoom.md`, `docs/behavior/weapon-launchers.md`: the zoom byte and the launcher's saved state.
- `docs/behavior/player-state.md` (`pstate`): the weapons' state at a New Game (3.1).
- `docs/behavior/active-slot.md`: what a save holds of the active slot (6).
- `docs/behavior/script-api-inventory.md` (`SI`): an ammunition item's rounds (7.5), `set_ammo_elapsed` (7.3).
- `docs/behavior/level-loading.md`: the command that starts a single-play game.
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **online weapon** is the weapon object of the running level (a player's, a character's or one lying in the
  level); the **simulation's weapon** is its object in the simulation, whose state and update the save writes as the
  weapon's **record** (`sav` 7). The **client data** is `sav` 8's.
- **Magazine**, **count**, **size**, **current type**, **pending type**, **shown name**, **box**: `WR` 1, 2. **Hand
  state** and **event 19**: `WS` 2. **Fire-mode index**, **queue**, **counter**: `WF` 5. **Condition**: `WM`'s, a
  number 0 … 1. The **kinds** are `WS` 1's.
- **Single play**: game type 1. **f32(*x*)**: the 32-bit float nearest to *x*.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/weapon-state/checks.py` of the dirty workspace
  (`python3 -I checks.py`).

## 1. Keys

| Key | Read by | Reading | When absent |
|---|---|---|---|
| `ammo_mag_size` (weapon) | the online weapon, with its section | integer: the magazine's size | error of reading the configuration |
| `ammo_mag_size` (weapon) | the simulation's weapon, when a weapon is created by section | 16-bit number: the record's magazine count at creation (`sav` 10.3) | 0 |
| `ammo_elapsed` (weapon) | the online weapon, with its section | integer: the count | error of reading the configuration |
| `box_size` (ammunition) | the simulation's box when it is made, the online box with its section | integer, kept as 16 bits: the simulation's box starts with that many rounds left; the online box's capacity and its rounds | error of reading the configuration |

[K1, K1d, K2]

**`ammo_elapsed` has no effect.** An online object is made from its section, which it reads first, and only then comes
online from its record [K1c]; coming online sets the count from the record (section 4) and makes that many rounds, so
the count `ammo_elapsed` gave is replaced before any use. Nothing else in the program reads `ammo_elapsed` [K1b].
(`WR` 1's "its count … (`ammo_elapsed` at creation)" holds only between these two moments.) The magazine a weapon
starts with is the record's: `ammo_mag_size` for a weapon created by section (`sav` 10.3), the record's value for one
made from a record of the spawn file.

**Data** [D1, D2]: all 66 single-player weapon sections have `ammo_mag_size` and `ammo_elapsed`. `ammo_mag_size` is 30
in 25 sections, 0 in 2 (`wpn_binoc`, `wpn_knife`) and at most 30. `ammo_elapsed` differs from it in 25 sections and
exceeds it in 7 (`wpn_beretta`, `wpn_colt1911`, `wpn_colt_m1`, `wpn_desert_eagle`, `wpn_eagle_m1`, `wpn_rpg7` with
12 against a size of 1, `wpn_sig220`). `box_size` is 30 in 9 ammunition sections, 20 in 7, 10 in 8 and 1 in the 4
launcher ammunition sections.

## 2. The state and where it is kept

What a weapon's ammunition, firing and condition state consists of, and which of it the record (section 3) and the
client data (`sav` 8) carry:

| Value | Record | Client data | Section |
|---|---|---|---|
| count and magazine | the count (Weapon state and update, one field) | the count | 3, 4 |
| type number of each round | shotguns and double-barrels only, in the update | — | 3.2, 4 |
| current type | the ammo type (state and update, one field) | yes | 3, 4 |
| pending type, shown name | — | — | 4 |
| hand state | the weapon state (state and update, one field) | — | 3.3, 4 |
| condition | the Item block's condition (and its `q8` in the update, the same field) | yes (item block) | 3.1, 4 |
| fire-mode index | the fire mode (update, every kind but the knife) | queue, counter and index (`sav` 8, magazine part) | 3.2, 5 |
| trigger held, busy, jam, cartridge-by-cartridge step | — (the trigger and busy feed the flags byte) | — | 3.2 |
| installed addons, zoom, grenade mode | yes (PS-15, `weapon-zoom`, PS-14) | yes | — |

The **reserve** (`u16` ammo in reserve of the Weapon state) is 90 whenever the simulation makes a weapon object and is
read and written only with the state: nothing else in the simulation's or the server's code reads or changes it [S5b].
**Believed**: it has no meaning in single play. The records of all.spawn all hold 90 (`pstate` 7, [D3]).

## 3. The simulation's copy

### 3.1 Fields

The simulation's weapon keeps one field each for the count, the hand state, the addons and the current type; the
Weapon state and the Weapon update write and read the same fields, so in a record the two packets always agree on them
[S1, S1b]. The update's condition byte sets the item condition the state writes as a float: a byte *b* becomes
*b* · f32(0x3b80807d) <!-- spec-lint: constant --> (about 1/255; one single-precision multiplication), so 255 becomes
0.99999958 (0x3f7ffff9) <!-- spec-lint: constant --> and 254 becomes 0.996078 [S1c]. The flags byte and the zoom exist
only in the update; the reserve only in the state.

Evidence: every one of the 34 weapon records of all.spawn holds the condition 0x3f7ffff9 <!-- spec-lint: constant -->
with update byte 255, as do the 44 outfit records (whose update also carries a `q8` condition) [D3, D3b].

### 3.2 The online weapon's update

The update an online weapon hands to the simulation (the Weapon update of `sav` 7.4.1, with the additions per kind of
7.4.2) holds [S2, S2b]:

| Field | Value |
|---|---|
| Item update | `sav` 7.4.1 |
| condition | `q8(condition, 0, 1)` |
| weapon flags | 1 or 0, below |
| ammo in magazine | the count |
| addons | the installed addons (PS-15) |
| ammo type | the current type |
| weapon state | the hand state (not the requested next state) |
| zoom | the zoomed flag (`weapon-zoom`) |
| fire mode (every kind but the knife) | the fire-mode index |
| count and ammo types (double-barrel, shotguns) | the count as a byte, then each round's type number, from the first round of the magazine to the last |
| grenade mode (launcher-capable rifles, first) | 1 in grenade mode, else 0 (`weapon-launchers`) |

The pistols, the binoculars and the RPG-7 write the magazine weapon's update (with the fire mode); the knife the common
part only [S2b].

**Weapon flags** [S2c]: 1 when the weapon is the item of its holder's active slot, its trigger is held (`WF` 2), it is
busy (`WS` 4), or it is visible (an object is made visible when it comes online and when it leaves its parent, and
invisible by the steps of `WS` that hide it); otherwise 0. The simulation reads the byte only to decide whether the
server sends the weapon's own update on to its clients (flags 1) [S5]; **believed**: that has no effect in single play
(`WF` 5.2: the main update message is not applied on the server's own level).

**Fire-mode index** [S2d]: only weapons whose section has `fire_modes` set it (to the last entry when the section is
read, `WF` 5.1); for the others it is not set when the weapon is made, so the byte written is **unestablished** (a
value left in the object's memory).

### 3.3 When the copy is brought up to date

**The network step** [S3, S3b, S3c, S3d]. The level's network step (**believed**: once per frame) sends the online
objects' updates to the simulation:

1. In single play it acts only when the **bandwidth test** passes: more than the **update interval** has passed since
   the test last passed (and a further state of the connection is clear; **unestablished**; **believed** clear while
   connected). The interval is 1,000 ms while the network flag 0x01 is set, otherwise 1,000 / the client update rate
   (30 by default) ms. In single play every creation of an online object sets the flag; a step of level loading
   clears it for a while (**unestablished** which). So in single play the step acts at most about once a second.
2. When this side of the game runs the server with a client (as in single play), it then writes, for every online
   object that is **exported**, the object's id, the length and its update (3.2) into messages of type 0, as many as
   needed, and sends them.
3. An object is exported while it is **local** and not being destroyed. It is local when the spawn message that made it
   online carried flag 0x01, which the server sets in the message it sends to the client that owns the object
   (**believed**: in single play the only client, so every online object is exported).
4. A single-play game starts its server with options that contain `/single` (`level-loading`), which makes the
   connection **direct** unless the command line has `-no_direct_connect`. Over a direct connection a sent message is
   handed to the server's message handler at once; a message of type 0 runs, for each named object, the simulation's
   update reading (3.1).

So in single play the record follows the online weapon with a delay of up to about one interval (**believed**: about
1 s): a shot, a reload or a type change made after the last step reaches the record only at the next.

**Saving** [S3e]: the save request and the level-change save (`sav` 1) both run the network step, then collect the
client data. The step is subject to the bandwidth test as at any other time, so a save made less than an interval
after the last step carries the record as that step left it (**believed**: the delay of a value at a save is therefore
at most about one interval).

**Event 19** [S4]: every event a weapon sends reaches the simulation's object before it goes back to the online
objects; event 19 (a hand-state request, `WS` 2) stores its requested state in the weapon-state field at once. The
weapon-state field therefore holds the last requested state or the hand state of the last update, whichever came last.

**Creation**: the record of a weapon created by section is `sav` 10.3's (count `ammo_mag_size`, ammo type 0, weapon
state 0, the creating line's condition, 1.0 by default, fire mode 0, an empty round list).

## 4. Coming online

A weapon comes online from its record (when its level is loaded, after loading a save, when it is created, and when the
simulation brings an offline weapon online). Every kind takes the common steps; the binoculars, the RPG-7, the RG-6 and
the launcher-capable rifles add their own after them (`weapon-zoom`, `weapon-launchers`) [L1]. In order [L1b, L2]:

1. The client data, if the record has a non-empty block (`sav` 8): the item block's condition, the count, the addons,
   the current type and the zoom are stored (no rounds are made), and the other parts (the magazine part's queue,
   counter and index, `WF` 5.2; the launcher part) are applied [L2b].
2. The condition becomes the record's (3.1), replacing the client data's.
3. The count, the addons, the current type and the hand and next state (`WS` 2) become the record's, replacing the
   client data's.
4. The round description of the current type is read from the section at that position of the weapon's `ammo_class`
   list; the program does not test that the position exists (a record with a type beyond the list: **unestablished**).
5. The magazine becomes *count* rounds, each of the current type, with the current type's number.
6. The addons' bones of the model are updated (PS-15); then every kind but the knife reads its addon parameters
   (`scope_zoom_factor`, `scope_name` and the like, PS-15) [L1c].

Not set when a weapon comes online: the pending type (none, as for any new weapon, `WR` 1), the jam (none, `WM` 5.3),
the cartridge-by-cartridge step, and the shown name, which stays the first listed type's short name read with the
section (`WR` 1) until the next filling [L2c]. No kind but the launcher-capable rifles (PS-14, `weapon-launchers` 7)
reads the record's fire mode, grenade mode or round list when it comes online [L2d].

The network reading of a weapon's update, which would also set the count and type, is **believed** not to be applied in
single play (`WF` 5.2, 9) [L3].

## 5. What a save holds

From sections 3 and 4, for a weapon that comes online after loading a save:

| Value after loading | Comes from |
|---|---|
| count and magazine | the record's count, all rounds of the current type |
| current type | the record's ammo type |
| condition | the record's condition: the `q8` byte of the last update read back (3.1); when no update was read since the record was made or loaded, the value it was made or loaded with |
| hand state | the record's weapon state (`WS` 2); the player's active slot is requested again on loading (`active-slot` 6) and its weapon's state is replaced when it is taken out (`WS` 2) |
| fire mode | the client data's queue, counter and index when the client data survives loading (`sav` 8: the player's level, or a kind that keeps it); otherwise the last entry of `fire_modes` (`WF` 5.1) |
| pending type, jam, shown name, trigger, busy, cartridge step | not saved: as section 4 |

Consequences:

- **Delay**: the record holds the state of the last network step before the save (3.3); rounds fired, a reload or a
  type change in the interval before the save are lost on loading (**believed**: up to about one second of play).
- **Mixed rounds**: a double-barrel's or shotgun's magazine holding rounds of several types (`WR` 6) comes back as
  that many rounds of the current type; the record's round list is not read.
- **Condition**: an update rounds the condition to the nearest of the 256 values *b* · f32(0x3b80807d) <!-- spec-lint: constant -->
  (3.1, `q8` of `sav` 7.4.1), and loading brings that value back: a weapon comes back with at most about 0.00196 (half
  a step of about 1/255) more or less condition than it had, a new weapon with 0.99999958 rather than 1.0. With
  `condition_shot_dec` from 0.00001 to 0.0017 (`WM` 6), one step is about 2 to 400 shots of an `impair` 1 round [X2].
- **The client data's values of count, type, addons and condition** have no effect on loading (section 4 replaces
  them); the record's values decide.

## 6. Ammunition boxes

The simulation's box keeps one rounds-left field, written and read by both its state and its update (`sav` 7.4.2,
ammunition row) [A1]. The online box writes its rounds in its update, which the network step (3.3) hands to the
simulation; coming online it takes the record's rounds left, cut to its capacity (`box_size`), in the record too
(`SI` 7.5) [A1b]. Its client data (physics flag and item block) holds no rounds [A1b]. So a box's rounds after loading
are the record's, as of the last network step before the save, as for a weapon's count (section 5). The 96 ammunition
records of all.spawn hold rounds left equal to their section's `box_size`, in the state and in the update [D3].

## 7. Actions

The default bindings (`config\default_controls.ltx`) [D4]: `wpn_reload` R (action 36, `WR` 3), `wpn_next` Y (31,
`WR` 5), `wpn_firemode_prev` 9 (38) and `wpn_firemode_next` 0 (39, `WF` 5.2). What each does is the cited section's; what
of the result a save holds is section 5's.

## 8. Example

An AK-74 (`wpn_ak74`, types `ammo_5.45x39_fmj, ammo_5.45x39_ap`, size 30, `fire_modes` `1, -1`, `condition_shot_dec`
0.0001) created by section: its record holds count 30, ammo type 0, condition 1.0 (`sav` 10.3). It comes online with
30 FMJ rounds and the fire-mode index at the last entry (automatic). The player fires 30 single shots of FMJ
(`impair` 1): the condition falls to about 0.997 (`WM` 2). At the next network step the record gets count 0, condition
byte 254, ammo type 0 and the weapon's hand state. After saving and loading, the weapon comes online with an empty
magazine of current type FMJ and condition 0.996078; its fire mode comes from the client data. Had it fired 5 shots
(about 0.9995), the byte would be 255 and the condition after loading 0.99999958 [X1].

A SPAS-12 (`wpn_spas12`, cartridge-by-cartridge) holding 6 buckshot rounds and, after a type change, 2 slugs
(`ammo_12x76_zhekan`, type 1, now the current type): its update lists the types 0, 0, 0, 0, 0, 0, 1, 1. After saving
and loading it holds 8 slug rounds [X3].

## 9. Unestablished and believed

- That the network step runs once per frame (believed); what the further state of the connection tested with the
  interval is (believed clear while connected); which loading step clears the network flag, and for how long.
- That in single play every online object is owned by the only client, so every online weapon and box is exported
  (believed).
- The resulting delay between play and the record (believed: up to about one second), also at a save.
- That the flags byte and the reserve have no effect in single play (believed).
- The fire-mode byte of a weapon without `fire_modes` (not set by the weapon).
- What coming online does with a record whose ammo type is beyond the weapon's type list.
- That the network reading of a weapon's update is not applied in single play (believed, `WF` 9).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections' `ammo_mag_size`, `ammo_elapsed`,
  `ammo_class`, `fire_modes`, `condition_shot_dec`; the ammunition sections' `box_size`, `impair`),
  `config\default_controls.ltx`, `spawns\all.spawn` (every weapon and ammunition record, state and update).
- Analysis: static analysis (headless decompilation and instruction listings with Ghidra; tables of virtual functions
  from run-time type information; the export table of `bin\xrNetServer.dll`): the online weapon's and box's reading of
  their sections, coming online, update writing and reading, client-data writing and reading; the simulation's weapon
  and box: construction, state and update reading and writing, event handling, the reading of `ammo_mag_size`; the
  server's update, save-collection and event handling and its update to clients; the level's network step and the
  engine's export of the object list; the network library's bandwidth test, connection and its settings' initial
  values; the save request and the level-change save; object creation from a section. Constants read from the
  binaries. No execution or debugging; the game was not run.
- The checks in `checks/weapon-state/` reproduce every fact (`checks.py`, reusing `checks/use-action/`,
  `checks/weapon-states/`, `checks/weapons-scope/` and `sav/tools/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Which step clears the network flag (3.3, 1): removing all of the running level's objects clears it (repeatedly,
  while the removal runs); the next creation of an online object sets it again. When that removal runs (loading a
  save, a level change) is not stated.
- The level's sending of a message has a further state of its client under which the message is dropped instead of
  sent; what that state is, and that it is clear in single play, is not examined (3.3, 4).
- Whether a weapon or box that goes offline within a level (leaving the online radius, being destroyed) hands a last
  update to its record, or its record keeps the values of the last network step, is not examined.
