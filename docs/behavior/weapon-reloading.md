# Reloading and ammunition types

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of how a weapon held by the
player is reloaded and how its ammunition type is changed: `wpn_reload` and `wpn_next`; the ammunition types a
weapon lists (`ammo_class`) and where the rounds come from (boxes in the inventory); reloading an empty or
part-filled magazine, and the rounds of another type going back to the inventory; the empty state's attempt to
reload; the reload motion each kind plays and how long it takes; shotguns' cartridge-by-cartridge reload
(`tri_state_reload`); `can_be_unlimited` and `auto_spawn_ammo`. It is WP-3 of `docs/behavior/weapons-scope.md`
(section 3) and owns the names section 5 gives WP-3.

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): the kinds (1), hand states, requests and event 19 (2), motion
  lists, playing a motion and its end report (3), the busy flag and the entries (4), the pistol's slide and
  vehicle lists (5.2), the RPG-7's rocket bone (7).
- `docs/behavior/active-slot.md` (`AS`): the inventory update (3).
- `docs/behavior/player-state.md` (`pstate`): the belt and the backpack, and where a new item is placed (3.3).
- `docs/behavior/script-api-inventory.md` (`SI`): event 3, an item dropped by its holder (its conventions).
- `docs/behavior/use-action.md`: single play is game type 1.
- `docs/formats/ltx-config.md`: reading keys; `docs/formats/sav.md` (`sav`): the weapons' saved magazine and
  ammunition type (7.4).

Conventions:

- The **player**, **the weapon**, its **hud section**, **hand state**, **request**, **busy flag**, **mixing**,
  **end report** and **end handler** are those of `WS`. The kinds are `WS` 1's: magazine weapon, binoculars,
  RPG-7, pistol, launcher-capable rifle, double-barrel, shotgun, knife.
- The **holder** is the object whose inventory holds the weapon (for this specification, the player).
- The **magazine** is the weapon's ordered list of loaded rounds; its **size** is the weapon section's
  `ammo_mag_size` and its **count** the number of rounds in it (`ammo_elapsed` at creation; the saved values:
  `sav`). Section 5 of `weapons-scope` gives `ammo_mag_size`, `ammo_elapsed` and `box_size` to PS-7; this
  specification states only how reloading uses them.
- A **box** is an ammunition item (class ids `AMMO`, `A_VOG25`, `A_M209`, `A_OG7B`); its **capacity** is its
  section's `box_size` and its **rounds** the count it holds (`box_size` when made from its section). A box is
  **usable** while its rounds are not 0.
- **Owners** of related behaviour: firing and the empty state's entry into play WP-2, misfires and the jammed
  state WP-10, zoom WP-11, grenade mode and launcher ammunition WP-12, launched objects WP-13, the weapon panel's
  ammunition text HUD 5, sounds S19 (`level-sound-scope`), the saved state PS-7.
- **Single play**: game type 1. Statements about other game types are given only where they decide single play.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run.
  Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/weapon-reloading/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Ammunition types and rounds

**Types.** Every weapon reads `ammo_class` as a comma-separated list of ammunition section names, each trimmed of
spaces; the position in the list is the type's **number** (from 0) [A1]. The weapon has a **current type** (a
number; at creation and loading, PS-7) and a **pending type** (a number or none; none when the weapon is created and
whenever it is taken by a holder) [N1d]. In the data every weapon section lists one to three types: 41 list two,
20 three and five one (`wpn_binoc`, `wpn_gauss`, `wpn_knife`, `wpn_rg6_m1`, `wpn_rpg7`); every listed name is an
ammunition or launcher-ammunition section [A1b, A1c]. The ammunition sections that no weapon lists are
`ammo_12x76_zhekan_heli`, `ammo_5.7x28_ap`, `ammo_5.7x28_fmj` and `ammo_9x18_pbp` [A1c].

**Rounds.** Each round in the magazine carries the section it came from, its type number and that section's
round parameters (the factors of `weapons-scope` 1.3, which WP-2 and WP-7 use) [A2, A3e]. The weapon also keeps a
description of a round of its current type, read from that type's section; it is read again whenever the current
type has changed before rounds are added (sections 4, 6) [F1d, T2f]. A new weapon's magazine is empty, it is not
jammed and its cartridge-by-cartridge flag (section 6) is off [A2b].

**Magazine sizes** (data, `ammo_mag_size`) [A1d]: e.g. `wpn_ak74` 30, `wpn_pm` 8, the double-barrels 2,
`wpn_spas12` 8, `wpn_winchester_m1` 5, `wpn_rpg7` 1, `wpn_binoc` and `wpn_knife` 0.

**The shown name.** The weapon keeps an ammunition name for the weapon panel (HUD 5). When the weapon reads its
section it is the `inv_name_short` value (untranslated) of the first listed type's section [A1]; each filling (section 4) sets it to the box's
short inventory name (the translated `inv_name_short`), or to none when no box was used [F1e].

## 2. Rounds in the inventory

**Finding a box of a type** [A3, A3b, A3c]: the holder's **belt** is searched first, then its **backpack**
(`pstate` 3.3), each in list order; the result is the first item whose section is the type's section and that is
usable. Items in slots are not searched. A box of a type **exists** when this search finds one.

**Taking a round** from a box [A3e, A4b]: when its rounds are 0, none is taken; otherwise the round gets the box's
section and parameters, the box's rounds drop by 1 and the inventory is recorded as changed.

**Emptied boxes** [A4]: when filling (section 4) or adding a cartridge (section 6) leaves the box it used with 0
rounds, the box is marked; at the next inventory update (`AS` 3, after its slot change) every marked item in the
slots, belt and backpack is unmarked and dropped by its holder (event 3, `SI`). Both the marking and the drop are
made only on the server side of the game (**believed**: always in single play, as in `SI`). What becomes of the
dropped empty box is not this specification's (**unestablished** beyond the drop).

**Box sizes** (data) [A3d, A3f]: `box_size` is 30 in nine ammunition sections (the 5.45×39, 5.56×45, 5.7×28 and 9×39
rounds), 20 in seven (the 9×18, 9×19 and 11.43×23 rounds), 10 in eight (the 12-gauge, 7.62×54 and gauss rounds)
and 1 in the four launcher ammunition sections.

## 3. `wpn_reload` and the attempt to reload

### 3.1 The action

A press of `wpn_reload` (36) is refused while the weapon is busy (`WS` 4); otherwise, if the magazine's count is
below its size or the weapon is jammed (WP-10: the state a misfire leaves, in which the weapon does not fire),
the weapon **tries to reload** (3.2); otherwise nothing happens. Releases do nothing [R1, R1c]. Every kind but the
knife handles it so; the knife does not handle `wpn_reload` [R1b]. (A launcher-capable rifle in grenade mode:
WP-12.)

### 3.2 The attempt

For every kind but the double-barrel and the shotguns, and for those without `tri_state_reload` [R2, R2b, R2c,
T2]:

1. The weapon zooms out (WP-11).
2. Without a holder's inventory: idle (0) is requested and the attempt fails.
3. If a box of the current type exists: **reload**.
4. Otherwise, if the weapon is jammed and its magazine is not empty: **reload** (with no box).
5. Otherwise, if ammunition is unlimited (section 7, never in single play): **reload**. Otherwise the types are
   tried in list order; the first with an existing box becomes the current type and **reload**; if none has one,
   idle (0) is requested and the attempt fails.

To **reload**: the busy flag is set and the reload state (3) is requested; its entry is `WS` 4.2 (section 4).
The attempt for the double-barrel and shotguns with `tri_state_reload` is section 6.

### 3.3 The empty state

The entry of the empty state (8), for every kind but the knife [R3, R3b]: the weapon zooms out (WP-11) and makes
the common attempt of 3.2 (steps 2 – 5, also for the double-barrel and the shotguns). If it fails, the `snd_empty`
sound plays (S19). If it succeeds, firing stops (WP-2). So a weapon that becomes empty reloads by itself whenever
a box of any of its types exists. (When the empty state is entered: WP-2.)

## 4. Reload and filling the magazine

### 4.1 The reload motion

The reload entry (`WS` 4.2; for the launcher-capable rifles only outside grenade mode, else WP-12) plays the
reload motion, mixing, with the weapon told at its end [M1, M1b]:

| Kind | Motion list |
|---|---|
| magazine weapon, binoculars, RPG-7, shotgun (without `tri_state_reload`) | `anim_reload` |
| pistol | slide closed: `anim_reload`; slide open: `anim_reload_empty`; in a vehicle their `_r` lists (`WS` 5.2); then the slide is closed [M1c] |
| double-barrel | `anim_reload_1` when the magazine holds exactly one round, or when fewer than two rounds are available (below); otherwise `anim_reload` [M1d] |
| launcher-capable rifle | with a grenade launcher (status 1, or status 2 and attached; PS-15) WP-12's list; otherwise `anim_reload` [M1e] |

Two rounds **available** for the double-barrel [T2b]: ammunition is unlimited (never in single play), or the box
of the current type, or else of the first type in list order with an existing box, holds at least two rounds. When
no box of the current type exists, that first type becomes the current type. (The same test with one round is
section 6's.)

The motion's delay (`WS` 3.2) times the reload: at its end the end handler fills the magazine (4.2) and requests
idle (`WS` 4.6). A reload whose motion is replaced before it ends (for example by the hiding motion when the
weapon is put away, `WS` 2) is never filled [X1]. The data's reload motions (one per list; ms) [M2, M2b, M2c, M2d,
M2e]:

| Hud section | `anim_reload` | Other |
|---|---|---|
| `wpn_ak74_hud` | `reload` 1784 | |
| `wpn_abakan_hud` | `reload` 2000 | |
| `wpn_ak74u_hud` | `reload` 2336 | |
| `wpn_fn2000_hud` | `reload` 2335 | |
| `wpn_g36_hud` | `reload` 2835 | |
| `wpn_gauss_hud` | `reload` 3168 | |
| `wpn_groza_hud` | `reload` 2022 | |
| `wpn_l85_hud` | `reload` 2501 | |
| `wpn_lr300_hud` | `reload` 3368 | |
| `wpn_mp5_hud` | `reload` 1834 | |
| `wpn_rpg7_hud` | `reload` 4669 | |
| `wpn_sig550_hud` | `reload` 2501 | |
| `wpn_svd_hud` | `reload` 2427 | |
| `wpn_svu_hud` | `reload` 3035 | |
| `wpn_val_hud` | `reload` 3368 | |
| `wpn_vintorez_hud` | `reload` 2807 | |
| `wpn_bm16_hud` | `reload` 3974 | `anim_reload_1` `reload_left` 3067 |
| `wpn_shotgun_hud` | `reload` 3869 | `anim_reload_1` `reload_one` 3335 |
| `wpn_beretta_hud` | `reload_full` 2668 | `anim_reload_empty` `reload` 2668 |
| `wpn_colt1911_hud` | `reload_full` 2223 | `anim_reload_empty` `reload` 2223 |
| `wpn_desert_eagle_hud` | `reload_full` 2054 | `anim_reload_empty` `reload` 2054 |
| `wpn_fort_hud` | `reload_full` 2701 | `anim_reload_empty` `reload` 2668 |
| `wpn_sig220_hud` | `reload_full` 2835 | `anim_reload_empty` `reload` 2668 |
| `wpn_hpsa_hud`, `wpn_pb_hud`, `wpn_pm_hud`, `wpn_usp_hud`, `wpn_walther_hud` | `reload_full` 2701 | `anim_reload_empty` `reload` 2701 |
| `wpn_binoc_hud` | `idle` (loops: no end report) | |

Every pistol hud section names `anim_reload` `reload_full` and `anim_reload_empty` `reload` [M2]. The pistols'
vehicle lists exist (e.g. `wpn_pm_hud` `reload_full_r` 2668 ms, `wpn_desert_eagle_hud` 2054 ms) [M2e]. The
binoculars' reload motion loops, so a reload of theirs would never end; `wpn_reload` never reloads them
(magazine size 0) and `wpn_next` never finds another type (one type), sections 3.1, 5. `anim_close` is the open
pistol's hiding list (`WS` 5.2); reloading does not use it. The cartridge-by-cartridge shotguns' `anim_reload`
(`draw`; `wpn_rg-6_hud` `reload`, `reload1` … `reload3`) is never played (section 6).

### 4.2 Filling

At the end of a reload (every kind; the launcher-capable rifles and the RPG-7 then take their launcher steps,
WP-12) [F1, F1b, F1c, F1d, F1e, F1f, F1g]:

1. The jam is cleared (WP-10) and the shown name (section 1) becomes none.
2. Without a holder's inventory nothing more happens.
3. A pending type becomes the current type; the pending type becomes none.
4. Unless ammunition is unlimited: the box is the box of the current type (section 2). If none exists, the types
   are tried in list order and the first with an existing box becomes the current type, with that box. If still
   none: nothing more happens (the magazine keeps its rounds; the shown name stays none).
5. If the magazine is not empty and the box's section differs from the section of the magazine's last round (the
   one added last), the magazine is emptied back to the inventory first (4.3).
6. If the weapon's round description is not of the current type, it is read from the current type's section.
7. While the magazine's count is below its size, one round is taken from the box (section 2) and added at the end
   of the magazine with the current type's number; it stops when the box has no rounds.
8. The shown name becomes the box's short name (1). If the box now holds 0 rounds, it is marked to be dropped
   (section 2).
9. If the magazine's count is still below its size, filling runs again at once from step 1, except that step 4
   then never switches the type, step 5 is skipped and the shown name is not cleared first. So further boxes of
   the same type are used, in search order, until the magazine is full or none is left.

So a reload with rounds of the type already in the magazine tops the magazine up; a reload with another type
(a pending type from `wpn_next`, or because the current type has no box) first returns every round to the
inventory. A reload of a jammed weapon with no box clears the jam and changes nothing else.

### 4.3 Returning rounds

Emptying the magazine back to the inventory [F2, F2b, F2c, F2d]: every round is removed, from the end, and the
removed rounds are counted per section. Then for each section with a count *c* (the order of the sections is
**unestablished**; it decides only the order in which new boxes are made):

1. The first usable box of that section (belt, then backpack) gets min(*c*, capacity − its rounds) of them.
2. Unless ammunition is unlimited, the rest, if any, becomes new boxes of that section made as items of the
   weapon's holder: as many full boxes (`box_size` rounds) as fit and one box with the remainder. They are made
   through the game's object creation (**believed**: they appear in the holder's inventory, placed by `pstate`
   3.3, a short time later, as other created items do).

An emptied box (0 rounds) is not usable, so returned rounds never refill it. The RPG-7 then updates its rocket
bone (`WS` 7).

## 5. `wpn_next`

A press of `wpn_next` (31) when the weapon is not busy [N1, N1b, N1c] (in single play; **believed**: the further
test it makes, that this side of the game runs the server, holds in single play): starting after the current type
and wrapping around the list, each type is tried in turn until one has an existing box (or ammunition is
unlimited) or the current type is reached again. If the type found is not the current type, it becomes the pending
type and the weapon tries to reload (3.2, or section 6 for the cartridge-by-cartridge shotguns); the reload's
filling then makes it the current type (4.2 step 3) and returns the old rounds (4.3). If no other type has a box,
nothing happens. Releases do nothing; while the weapon is busy the press is refused (`WS` 4).

The knife and the binoculars handle `wpn_next` too, but list one type each, so it never finds another [N1c].

Event 19 (`WS` 2) carries, besides the state, the cartridge-by-cartridge step (section 6) and the pending type as
they were when the request was made; when it comes back both are set to those values before the state switch
[N1e].

## 6. Cartridge-by-cartridge reload (`tri_state_reload`)

The double-barrel and shotgun kinds read `tri_state_reload` from the weapon section (false when absent); with it
true they also read the sounds `snd_open_weapon`, `snd_add_cartridge`, `snd_close_weapon` (S19) and the lists
`anim_open_weapon`, `anim_add_cartridge`, `anim_close_weapon` from the hud section [T1]. The data sets it (`on`) in
the seven shotgun-kind sections `wpn_rg-6`, `wpn_rg6_m1`, `wpn_spas12`, `wpn_spas12_arena`, `wpn_spas12_m1`,
`wpn_wincheaster1300`, `wpn_winchester_m1`, and in no double-barrel [T1b]. Without it these kinds reload as in
sections 3 – 4.

Such a weapon has a **step**: open (0), add (1) or close (2).

**Rounds available (*n*)** [T2b]: ammunition is unlimited, or the box of the current type, or else the box of the
first type in list order with an existing box (which then becomes the current type), holds at least *n* rounds.

**The attempt to reload** [T2]: if one round is available, the step becomes open and the reload state (3) is
requested; otherwise nothing happens. Unlike 3.2, the weapon does not zoom out and the busy flag is not set here.
(The empty state's entry still makes the common attempt, 3.3, which zooms out, sets the busy flag and leaves the
step as it was.)

**Entering the reload state** [T2c]: the hand state becomes 3 as for any state (`WS` 2), but the reload entry of
`WS` 4.2 does not run (no firing stop, no `snd_reload`). Instead:

1. If the magazine is full or no round is available, the **close** step's actions run and the step becomes close.
2. Then, by the step: open: if a round is available, the **open** actions; add: if a round is available, the
   **add** actions; close: the **close** actions (so when step 1 applied, they run a second time at once).

The actions [T2d]; each motion is played mixing with the weapon told at its end:

| Step | Actions |
|---|---|
| open | `snd_open_weapon`, the `anim_open_weapon` list, busy flag set |
| add | `snd_add_cartridge`, the `anim_add_cartridge` list, busy flag set |
| close | busy flag cleared, `snd_close_weapon`, the `anim_close_weapon` list |

**The end handler** for the reload state (other states as `WS` 4.6) [T2e]:

| Step | Then |
|---|---|
| open | the step becomes add; reload (3) is requested again |
| add | one round is added (below); if a round was available but could not be taken, the step becomes close; reload (3) is requested again (the entry's step 1 then closes when the magazine is full or no round is left) |
| close | the step becomes open; idle (0) is requested |

**Adding rounds** [T2f]: the jam is cleared (WP-10); a pending type becomes the current type; if one round is not
available nothing more happens. Otherwise the round description is read again if the current type changed, and
rounds are taken from the box (or, when unlimited, copied from the description) and added at the end of the magazine
one by one, up to the number asked for; the shown name and an emptied box are handled as in 4.2 step 8. The magazine
is never emptied back: rounds of different types stay mixed in it (the saved shotgun state lists the type of every
loaded round, `sav` 7.4.2 [T3]). The RG-6 (`WP_RG6`) also makes, for every round added, an object of the type's
`fake_grenade_name` section (WP-12, WP-13) [T2g].

**Firing during the add step** [T2h]: a press of `wpn_fire` that the common handling refuses (the weapon is busy
during the add motion), while the hand state is reload and the step is add, adds one round at once and makes the
step close; at the end of the running add motion the end handler then requests idle with no close motion and no
further round. A press during the open step does nothing; during the close step the weapon is not busy and the
common handling takes the press (WP-2).

So a reload is: open; then add once per round, each round entering the magazine at the end of its add motion,
until the magazine is full or no round is left; then close; then idle. While the close motion plays the weapon is
not busy. A jammed weapon whose magazine is full only plays close and stays jammed; a jammed weapon with no
round available does not reload.

The data's steps (one motion per list; ms) [T1c]:

| Hud section | open | add | close |
|---|---|---|---|
| `wpn_spas12_hud`, `wpn_winchester1300_hud` | `reload1` 500 | `reload2` 567 | `reload3` 267 |
| `wpn_rg-6_hud` | `reload1` 667 | `reload2` 834 | `reload3` 334 |

## 7. Unlimited ammunition (`can_be_unlimited`)

A round description's `can_be_unlimited` is true unless its section sets it false; the data sets it true in the
four launcher ammunition sections and leaves it absent elsewhere [A2, A2c]. Ammunition is **unlimited** for a
weapon when the current type's `can_be_unlimited` is true and either the game type is single play and a game
setting flag is on, or the game type is neither single play nor 7 [U1]. The flag starts off and nothing in the
program turns it on (no console command or other code sets it) [U1b]. So in single play ammunition is never
unlimited, and `can_be_unlimited` has no effect there. The test is made when trying to reload, filling, returning
rounds, testing rounds available and in one firing step (WP-2) [U1c]. **Disputed in review:** the list is
incomplete; the same test is also made by `wpn_next`'s search for another type (section 5) and when adding rounds
(section 6). What unlimited ammunition does outside single
play is not specified here.

## 8. `auto_spawn_ammo`

Every weapon reads `auto_spawn_ammo` (true when absent); the data sets it only in `wpn_rpg7`, to false [U2, U2b].
It is tested only by two actions of the player's character: one gives the player one full box of the weapon's
first listed type, the other removes one box of that type from the player's inventory [U2c]. No call of either
action was found in the program [U2d] (**believed**: neither ever runs, so `auto_spawn_ammo` has no effect in
single play).

## 9. Examples

An AK-74u (`wpn_ak74u`, magazine weapon, `ammo_5.45x39_fmj, ammo_5.45x39_ap`, size 30) with 12 FMJ rounds; the
backpack holds an FMJ box with 30 rounds and an AP box with 30 [X1b]. `wpn_reload`: 12 < 30, a box of FMJ exists:
zoom out, busy, reload requested; when the event comes back: firing stops, `snd_reload`, `reload` with a 2336 ms
delay. At the first client update after that: 18 rounds are taken from the FMJ box (12 left), the magazine holds
30 FMJ, the shown name becomes the FMJ box's short name, idle is requested.

`wpn_next` then: the AP type has a box, so it becomes pending; reload as before. At its end: AP becomes current; the
last round in the magazine is FMJ, the box AP, so the 30 FMJ rounds are returned: the FMJ box gets 18 (to 30) and
the other 12 make a new FMJ box of 12; then 30 AP rounds are taken (the AP box is emptied, marked and dropped at the
next inventory update).

A SPAS-12 with 6 of 8 rounds and a box of 10 buckshot: `wpn_reload`: step open, reload. Open 500 ms; add 567 ms,
one round (7); add 567 ms, one round (8, full); the next entry finds it full: close 267 ms (not busy); idle. The
reload takes about 500 + 2 × 567 + 267 ms plus the frames the requests take.

## 10. Unestablished and believed

- That the side of the game making `wpn_next`'s further test, and the marking of emptied boxes (section 2), is the
  server in single play (believed, as in `SI`).
- When new boxes made for returned rounds appear and where they are placed (believed: as other created items,
  `pstate` 3.3).
- The order in which returned rounds of several sections are handled.
- What becomes of an emptied box after it is dropped.
- That `auto_spawn_ammo`'s two actions never run (believed: no caller was found).
- Reloading in grenade mode and the launcher steps after filling (WP-12); how the weapon panel shows the rounds
  (HUD 5).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections' `ammo_class`, `ammo_mag_size`,
  `ammo_elapsed`, `tri_state_reload`, `auto_spawn_ammo`; the ammunition sections' `box_size`, `can_be_unlimited`,
  `inv_name_short`; the hud sections' reload, open, add-cartridge and close lists) and the hud models' motion
  sets (definitions' flags and stored speeds, key counts), decoded after `skeletal-motions.md`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the weapon's reading of its ammunition keys, the
  round description, the inventory search for boxes, taking rounds, the marking and dropping of emptied boxes,
  the reload and next-type actions, the attempt to reload per kind, the empty state's entry, the reload motion per
  kind, filling the magazine and returning rounds, the creation of boxes, the cartridge-by-cartridge reload (its
  reading, attempt, state switch, steps, end handler, adding rounds, the fire press), the unlimited test and every
  write of its setting flag, the reading and use of `auto_spawn_ammo` and the search for callers of its actions,
  and the fields event 19 carries. Constants read from the binary. No execution or debugging; the game was not
  run.
- The checks in `checks/weapon-reloading/` reproduce every fact (`checks.py`; the data through
  `checks/weapon-states/data.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- New boxes for returned rounds (4.3 step 2) are made only on the server side of the game, as the marking of emptied
  boxes (section 2; believed always in single play).
