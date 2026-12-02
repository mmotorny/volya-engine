# Removal of dropped weapons

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of when a weapon or a grenade
lying in the level is removed by time: the keys `weapon_remove_time` and `grenade_remove_time` (section 2), the
moment a weapon or grenade records when it leaves its holder (section 3), the removal test built on them
(section 4), when that test is asked (section 5), and a worked example (section 6). It is WP-21 of
`docs/behavior/weapons-scope.md` (section 3) and owns the two keys that section 5 there gives it.

Builds on (not repeated):

- `docs/behavior/weapons-scope.md` (cited as `scope`): the area's sections, single-player sections, class ids;
- `docs/behavior/item-physics.md` (cited as `PH-6`): an item, its holder (parent), the parent change (4.1),
  becoming independent (4.2) and being taken (4.3), lying in the level at spawn (3);
- `docs/behavior/object-visual-and-transform.md` (cited as `OV`): an object's spawn (coming online, 4.1);
- `docs/formats/ltx-config.md`: reading the configuration;
- `docs/behavior/console-commands.md` (cited as `console`): the integer console command `sv_remove_weapon` (its
  kind, range −1 … 1 and initial value 1).

Conventions:

- A **weapon** is an object of one of the 17 weapon class ids of the single-player sections (`WP_*` other than
  `WP_SCOPE`: `WP_AK74`, `WP_BINOC`, `WP_BM16`, `WP_GROZA`, `WP_HPSA`, `WP_KNIFE`, `WP_LR300`, `WP_PM`, `WP_RG6`,
  `WP_RPG7`, `WP_SHOTG`, `WP_SVD`, `WP_SVU`, `WP_USP45`, `WP_VAL`, `WP_VINT`, `WP_WALTH`); all of them read the
  weapon keys and share one removal test [C1]. A **grenade** is an object of `G_F1` or `G_RGD5`; both read the
  grenade keys and share the grenade test [C1b].
- The bolt (`II_BOLT`) and the rockets (`G_RPG7`, `G_FAKE`) read neither key and use the general item test of
  other items, outside this spec; the stationary gun (`W_STMGUN`) and the mounted weapon (`W_MOUNTD`) are not
  inventory items and have no such test [C1c].
- The **server clock** is the game's network clock, read as an unsigned 32-bit count; the keys are in its units
  (**believed** milliseconds, from the size of the defaults, 60000 and 30000; whether it follows the game's time
  factor is **unestablished**).
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**; what could not be established is marked **unestablished**.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/weapon-removal/` (`python3 -I checks.py` runs them all; `python3 -I checks.py K1 A2` runs the named ones).

## 1. Summary

In single player no weapon and no grenade lying in the level is ever removed by time. The program reads both keys
and keeps the moment each weapon and grenade left its holder, and its removal test compares the time since then
with the key; but the only place that asks any object's removal test does so only in multiplayer game types, and a
single-player game's type is never one of them (section 5). An implementation reads the keys (they are valid
configuration) and removes nothing by them.

## 2. The keys

| Key | Read from | Kind | Absent |
|---|---|---|---|
| `weapon_remove_time` | a weapon's section, when the weapon's configuration is read | unsigned 32-bit integer | 60000 |
| `grenade_remove_time` | a grenade's section, when the grenade's configuration is read | unsigned 32-bit integer | 30000 |

Both are optional (read only if the line exists) and held as 64-bit values (the read value as the low half, zero as
the high half). Nothing else in the program reads either key [K1, K2].

In the data [D1]: of the 66 single-player weapon sections, only `wpn_knife`, `wpn_pm` and `wpn_pm_arena` give
`weapon_remove_time` (5000); the other 63 take 60000. Of the 3 grenade sections, `grenade_f1` and `grenade_gd-05`
give `grenade_remove_time` 60000; `grenade_rgd5` gives none and takes 30000.

## 3. The independence moment

Each weapon and grenade keeps an **independence moment**: a server-clock value, or **none** (zero).

- After it becomes independent (leaves its holder, `PH-6` 4.1, 4.2: dropped, given out, thrown), it sets the moment
  to the server clock's value at that time [T1].
- It sets the moment to none when it becomes a child (is taken by a holder, `PH-6` 4.3; a weapon before the parent
  is set, a grenade after) [T2], and when it spawns (comes online, `OV` 4.1) [T2, T2b].
- Nothing else sets or reads it: it is not saved and not restored from a save, so a weapon or grenade that comes
  online, from a save, a level start or the simulation, starts with none [T3]. A weapon or grenade placed in the level
  (spawned without a parent, `PH-6` 3) therefore has none until it has been taken and left a holder again.

## 4. The removal test

The **age** of a weapon or grenade: 0 while it has a parent, and 0 while its moment is none; otherwise the server
clock's value now minus the moment, as an unsigned 64-bit difference [A1, A1b].

The **removal test** answers yes or no:

- a grenade: yes exactly when its age is greater than its `grenade_remove_time` [A2];
- a weapon [A3]:
  1. no while it has a parent;
  2. otherwise by the console command `sv_remove_weapon` (`console`): −1: no; 0: yes (at once, whatever its
     age); any other value (1, the initial value [A4]): yes exactly when its age is greater than its
     `weapon_remove_time`.

So a weapon placed in the level (moment none, age 0) would answer yes only with `sv_remove_weapon` 0. Besides the
weapon test, only a multiplayer object's test reads `sv_remove_weapon` [A4].

## 5. When the test is asked

- Only through the objects' tables of virtual functions: no direct call of the tests or ages exists, and no other
  stored pointer to them [N1]. Every weapon and grenade answers the game object's own **destroy test** with its
  removal test of section 4 (a game object that does not answer it says no) [N1b]. The engine program's object
  class does not have that entry, so the engine never asks it [N1c].
- Every call in the program through the entry of the removal test, or of the destroy test, is on another kind of
  object or passes arguments (the tests take none), except one [N2, N3]: the game object's **scheduled update**.
- The scheduled update asks the destroy test only when the game type is neither 1 nor 0 (and under a further
  condition on the game's network role, not examined: it matters only in multiplayer). On a yes it writes a line to
  the log and asks for the object's destruction (multiplayer behaviour, outside this spec) [N4].
- The game type is set at every game start from the second `/`-separated token of the server options (lower-cased):
  `single` 1, `deathmatch` 2, `teamdeathmatch` 6, `artefacthunt` 7, anything else 0 [N5]. Single player starts every
  game with `single`: the shipped scripts' new game and load, and the program's quick load [N6].

Hence in single player the scheduled update never asks the destroy test of any object, and no weapon or grenade is
removed by `weapon_remove_time`, `grenade_remove_time` or `sv_remove_weapon`. The shipped scripts name neither key
nor the console command [N7]. Weapons dropped by the dead, by the player or given out of a box lie in the level until
something outside this spec removes them (what else can remove a lying item belongs to the specs of those systems).

## 6. Worked example: the player drops a pistol

The player drops a `wpn_pm` (class id `WP_PM`, `weapon_remove_time` 5000) [C1, D1]. On leaving the player's
inventory the pistol sets its independence moment to the server clock's value *t* [T1]. Its age then grows as the
server clock advances; once it exceeds 5000 (believed 5 seconds), the pistol's removal test would answer yes with
`sv_remove_weapon` at its initial 1 [A3, A4]. In a single-player game (game type 1) nothing asks the test [N4 – N6]:
the pistol stays where it lies. If the player picks it up, the moment is set to none [T2]; if the game is saved and
loaded, the pistol comes online with none [T3].

## 7. Unestablished and believed

- **Believed**: the server clock counts milliseconds; **unestablished**: whether it follows the game's time factor
  (moot in single player, section 5).
- **Unestablished**: the further network-role condition of the scheduled update and what the destruction request does
  (multiplayer only).

## 8. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: `config\system.ltx` and its includes (every single-player section of a weapon or grenade class id,
  the two keys with inheritance), the shipped scripts (`scripts\*.script`: the keys, the console command and the
  server options of new game and load).
- Analysis: static analysis of `bin\xrGame.dll` (whole-binary headless Ghidra decompilation and instruction
  listing; a byte scan of its code for every call through the two table entries; its run-time type information for
  the tables of virtual functions and the class hierarchies; the object factory's table and the scripts' class
  registrations) of the weapons' and grenades' configuration readers, spawn, parent-change steps, ages and removal
  tests, every call that could reach them, the game object's scheduled update, the game-type setting and the
  console command's registration; of `bin\XR_3DA.exe` (Ghidra decompilation; its run-time type information) for the
  engine's object class and the server options' split at game start. Constants read from the binary. No execution or
  debugging; the game was not run. The checks in `checks/weapon-removal/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.
