# Weapon states in the hands

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the states of a weapon
held by the player: drawing (showing), putting away (hiding), hidden, idle and its variants while aiming and
sprinting, and the firing, reloading and empty states as far as their motions and their changes go; which
first-person motion each state plays and how the motion's length times the state; the busy flag that blocks the
weapon actions; `sprint_allowed` and `control_inertion_factor`; the binoculars and the RPG-7 as weapons. It is
WP-1 of `docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-1.

Builds on (not repeated):

- `docs/behavior/active-slot.md` (cited as `AS`): the item in the hands, take out and put away (3.1), the hand-state
  request and event 19 (3.1), the inventory update.
- `docs/behavior/player-state.md` (`pstate`): slots (3.3; slot 6 holds the worn outfit), the weapons' state at
  creation (3.1).
- `docs/formats/skeletal-motions.md` (`SM`): motion sets, definitions (flags, stored speed), a motion's length
  *L* = *N* · f32(1/30) for *N* keys (5.1), the float-to-integer conversion.
- `docs/behavior/motion-playback.md` (`MP`): starting a cycle (3.1, 3.2), the stored speed *q* and its value
  f32(*q* · f32(0.0015259022)) (2.1), stop at end (flags bit 1, value 2), `time_global()` in milliseconds (4),
  the lookup of a cycle by name, last motion set first (3.4 and spec B 5.2 of
  `script-api-engine-services.md`).
- `docs/behavior/player-movement.md` (`PM`): the movement state and its sprint flag (3, 4.3), the look factor
  (8.1, 8.2).
- `docs/formats/sav.md` (`sav`): the Weapon state and Weapon update (7.4.1);
  `docs/formats/ltx-config.md`: reading keys (floats, booleans).
- `docs/behavior/script-api-class-ids-and-the-object-factory.md`: the weapon class ids.

Conventions:

- The **player** is the player's character; **the weapon** is an object of one of the 17 weapon class ids of
  `weapons-scope` 1.1. Its **hud section** is the one its `hud` key names; its **first-person model** is that
  section's `visual` (HUD 26 of `hud-scope` places and draws it).
- **Hand state**: a number 0 … 8 per weapon (section 2). **Request** and **event 19**: `AS` 3.1 (a request
  records the next state and sends event 19; the hand state changes when the event comes back, **believed**
  within the next frames).
- **Client update**: the weapon's update in each frame's pass over the game's objects (**believed** every frame
  while the game runs, as for other objects; not established for weapons in particular).
- Owners of related behaviour: firing WP-2, reloading WP-3, recoil WP-5, misfires WP-10, zoom WP-11, launchers
  WP-12, throwing WP-14, the knife's attacks WP-20, ammunition and firing state PS-7, addons PS-15, sounds
  S19 (`level-sound-scope`).
- An **assertion failure** ends the game with the error report of `console-log.md` (**believed**, as in the other
  specifications: the game was not run).
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run.
  Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/weapon-states/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Kinds

The 17 weapon class ids behave as eight kinds [K1, K1b, K1c, K1d, T2d]:

| Kind | Class ids | Sections |
|---|---|---|
| magazine weapon | `WP_LR300`, `WP_SVD`, `WP_SVU`, `WP_VAL`, `WP_VINT` | 15 |
| binoculars | `WP_BINOC` | 1 |
| RPG-7 | `WP_RPG7` | 1 |
| pistol | `WP_PM`, `WP_HPSA`, `WP_USP45`, `WP_WALTH` | 15 |
| launcher-capable rifle | `WP_AK74`, `WP_GROZA` | 21 |
| double-barrel | `WP_BM16` | 5 |
| shotgun | `WP_SHOTG`, `WP_RG6` | 7 |
| knife | `WP_KNIFE` | 1 |

All kinds but the knife share the magazine weapon's states, entries and timing (sections 2 – 4); the binoculars
and the RPG-7 are magazine weapons with the additions of section 7; pistols, the launcher-capable rifles and the
double-barrel differ in which motion they choose (section 5); otherwise the kinds differ only in firing and
reloading (WP-2, WP-3). The knife has its own (section 6).

## 2. Hand states

| Value | State | Entered by | Section |
|---|---|---|---|
| 0 | idle | the end of showing and of reloading (4.6), of the knife's showing and idle (6); other paths WP-2, WP-12 | 4.1 |
| 1 | fire | `wpn_fire` (WP-2); the knife's first attack (WP-20) | WP-2 |
| 2 | second fire | the knife's second attack (WP-20); no entry in the other kinds | WP-20 |
| 3 | reload | WP-3 | 4.2 |
| 4 | showing | take out | 4.3 |
| 5 | hiding | put away | 4.4 |
| 6 | hidden | the end of hiding | 4.5 |
| 7 | misfire | WP-10 (shows the `gun_jammed` message) | WP-10 |
| 8 | empty | WP-2 | WP-2 |

[S1, S1b] The launcher-capable rifles also use a state 9, switching to and from grenade mode (WP-12) [E2b].

When event 19 comes back with state *s*, the weapon's hand state becomes *s* and the **entry** of *s* runs
(section 4) [S1, S1c]. Requests are made by the weapon itself (the end handler, 4.6) and by the actions of other
specifications.

**Take out and put away** (`AS` 3.1, here with what else happens) [S2, S2b]:

- Take out: the addons' bones of the world model are updated (PS-15); any armed end report (3.2) is cancelled;
  showing (4) is requested; then the hand and next state are set to idle (0) at once, without an entry, and the
  first-person model's hidden mark is cleared.
- Put away: hiding (5) is requested (in single play; other game types request hidden, 6) and the weapon zooms out
  (WP-11); then the hand and next state are set to hidden (6) at once, without an entry, and the first-person
  model is marked hidden.

So a weapon taken out is idle until its showing request comes back, and one put away is hidden (free, `AS` 3.1)
until its hiding request comes back; then its hiding entry plays the hiding motion although it is no longer in
the hands, and the end of that motion requests hidden. (The hidden mark is **believed** to keep the first-person
view from drawing the model: HUD 26.)

**Creation and loading** [S2c]: a new weapon object starts hidden (hand and next state 6). When it comes online
its hand and next state become the weapon-state byte of its record (`sav` 7.4.1, Weapon state); no entry runs.
At a New Game every weapon record has 0 (`pstate`). The Weapon update's weapon-state byte is the hand state when
the update is written.

**Leaving the holder** (dropped, `item-physics`) [S2d]: the holder is told (4.5), the first-person model stops
being animated and is marked hidden, firing stops (WP-2), the busy flag is cleared, idle is requested and the
weapon is no longer zoomed.

## 3. Motions

### 3.1 Motion lists

The hud section's keys name motions of the first-person model. A key's value *v* gives a **motion list**: the
motion named *v*, then the motions named *v*`0`, *v*`1`, … *v*`7` (the digit appended), each in this order and
only if the model has a cycle of that exact name (`MP` 3.4); names not found are skipped. An empty list is an
assertion failure when the weapon is loaded [M1]. Every list the 66 weapon sections build has 1 to 8 motions
[M3]; for example `wpn_rg-6_hud`'s `anim_reload = reload` gives `reload`, `reload1`, `reload2`, `reload3` [T2c].

A missing key is an error of reading the configuration (`ltx-config`). Lists a kind builds [E1d, I2e, I3, I4,
M1b]:

| Kind | Keys (lists) |
|---|---|
| magazine weapon and all but the knife | `anim_idle`, `anim_reload`, `anim_draw`, `anim_holster`, `anim_shoot`; `anim_idle_sprint` only when the key exists; `anim_idle_aim` only when the weapon section's `zoom_enabled` is true |
| pistol, in addition | `anim_empty`, `anim_shot_last`, `anim_close`, `anim_draw_empty`, `anim_reload_empty`; then a second set from each of these five and of `anim_idle`, `anim_reload`, `anim_draw`, `anim_holster`, `anim_shoot` (and `anim_idle_aim` when zoom is enabled) with `_r` appended to the value (the **vehicle lists**) |
| double-barrel, in addition | `anim_reload_1`, `anim_shoot_1`, `anim_idle_1`, `anim_idle_2`, `anim_zoomed_idle_1`, `anim_zoomedidle_2` |
| launcher-capable rifle, in addition | the launcher lists (WP-12) |
| shotgun, in addition | the cartridge reload lists (WP-3) |
| knife | `anim_idle`, `anim_hide`, `anim_draw` and the attack lists (WP-20); not `anim_idle_sprint` |

Every weapon section but `wpn_knife` has `zoom_enabled` true [M3b]. The knife's hud section has
`anim_idle_sprint`, which nothing reads; `anim_idle_sprint` is otherwise read only for grenades and the bolt
(WP-14) [I4, I4c, T2]. `anim_draw_empty` exists only in the pistols' hud sections, `anim_hide` only in the
knife's, `anim_idle_1` and `anim_idle_2` only in the double-barrels' (`wpn_bm16_hud`, `wpn_shotgun_hud`) [T2b].
The hud sections without `anim_idle_sprint` are `wpn_binoc_hud`, `wpn_gauss_hud`, `wpn_rg-6_hud`,
`wpn_rpg7_hud`, `wpn_svd_hud`, `wpn_svu_hud` [T2].

### 3.2 Playing a motion and its end report

To play from a list, one of its motions is chosen at random: one draw *d* of the shared random generator
(`original-determinism.md` 2.2), the motion at position *d* mod (list length) [E1c, E1f]. Playing motion *m* with a
**mixing** choice and an optional **receiver** (the weapon, or none) [M2, M2b]:

1. The weapon's current hand state is recorded as the state to report.
2. If the first-person model is **active**, *m* is started as a cycle (`MP` 3.1, 3.2) with the given mixing,
   on channel 0, without a notification. Whether the model is active is decided when the weapon is taken by a
   holder: active when that holder is the player and is the level's current view object [M2e]; otherwise
   nothing is started, but steps 3 – 4 still happen.
3. The **delay** of *m*: 0 when its definition does not stop at end (flags bit 1 clear); otherwise
   floor(*L* / *s* · 1000 + 0.5) milliseconds, where *L* is the motion's length (`SM` 5.1) and *s* =
   f32(*q* · f32(0.0015259022)) its speed from the stored speed *q* (`MP` 2.1).
4. With a delay above 0, the **end report** is armed: due at `time_global()` + delay, to the given receiver
   (none: nothing will be told). With delay 0, the receiver is cleared and nothing will be told (a report armed
   earlier is thereby made silent).

In every client update of the weapon, if a report is armed and `time_global()` is above its due time (compared
as unsigned 32-bit numbers), it is disarmed and the receiver's **end handler** (section 4.6) gets the recorded
state; then the model's tracks are updated (`MP` 4) [M2c, M2d].

So a state timed by a motion ends in the first client update after its delay has passed, independently of the
model's own playback, and also when the model is not active. A motion played again, or another motion, replaces
the armed report. The delays are the same in 32-bit and 64-bit arithmetic for every hud motion [T1b].

The shows and hides of the data each have one motion [T1]:

| Hud section | Show (`anim_draw`), ms | Hide (`anim_holster`; knife `anim_hide`), ms | Pistol open: show / hide (`anim_draw_empty` / `anim_close`), ms |
|---|---|---|---|
| `wpn_abakan_hud` | `draw` 1201 | `holster` 367 | |
| `wpn_ak74_hud` | `draw_wo_gl` 667 | `holster_wo_gl` 367 | |
| `wpn_ak74u_hud` | `draw` 1201 | `holster` 367 | |
| `wpn_beretta_hud` | `draw` 1501 | `holster` 334 | 1501 / 334 |
| `wpn_binoc_hud` | `draw` 700 | `holster` 700 | |
| `wpn_bm16_hud` | `draw` 867 | `holster` 367 | |
| `wpn_colt1911_hud` | `draw` 1501 | `holster` 334 | 1501 / 334 |
| `wpn_desert_eagle_hud` | `draw` 1401 | `holster` 500 | 1401 / 500 |
| `wpn_fn2000_hud` | `draw` 334 | `holster` 334 | |
| `wpn_fort_hud` | `draw` 1201 | `holster` 334 | 1201 / 334 |
| `wpn_g36_hud` | `draw` 1501 | `shoot` 500 | |
| `wpn_gauss_hud` | `draw` 500 | `holster` 500 | |
| `wpn_groza_hud` | `draw` 1201 | `holster` 367 | |
| `wpn_hpsa_hud` | `draw` 1201 | `holster` 334 | 1201 / 334 |
| `wpn_knife_hud` | `draw` 1017 | `hide` 1017 | |
| `wpn_l85_hud` | `draw` 334 | `holster` 500 | |
| `wpn_lr300_hud` | `draw` 1367 | `holster` 367 | |
| `wpn_mp5_hud` | `draw` 1112 | `holster` 334 | |
| `wpn_pb_hud` | `draw` 1201 | `holster` 367 | 1201 / 367 |
| `wpn_pm_hud` | `draw` 1201 | `holster` 334 | 1201 / 867 |
| `wpn_rg-6_hud` | `draw` 953 | `holster` 500 | |
| `wpn_rpg7_hud` | `draw` 700 | `holster` 367 | |
| `wpn_shotgun_hud` | `draw` 1034 | `holster` 600 | |
| `wpn_sig220_hud` | `draw` 1501 | `holster` 334 | 1501 / 500 |
| `wpn_sig550_hud` | `draw` 1668 | `holster` 500 | |
| `wpn_spas12_hud` | `draw` 667 | `holster` 334 | |
| `wpn_svd_hud` | `draw` 1367 | `holster` 367 | |
| `wpn_svu_hud` | `draw` 1367 | `holster` 367 | |
| `wpn_usp_hud` | `draw` 1201 | `holster` 367 | 1201 / 367 |
| `wpn_val_hud` | `draw` 1367 | `holster` 367 | |
| `wpn_vintorez_hud` | `draw` 1367 | `holster` 367 | |
| `wpn_walther_hud` | `draw` 1201 | `holster` 367 | 1201 / 367 |
| `wpn_winchester1300_hud` | `draw` 667 | `holster` 334 | |

(For the launcher-capable rifles these are the lists without a launcher; with one, WP-12's.) For example
`wpn_pm_hud`'s `draw` has 36 keys, stop at end and stored speed 1: *L* = 1.2 s, *q* = 655, *s* = 0.99946594,
delay floor(1200.64 + 0.5) = 1201 ms; `wpn_binoc_hud`'s `draw` and `holster` have 21 keys each (700 ms) [T1d].

All idle, aiming idle and sprinting idle motions of the weapons loop (no stop at end), except `wpn_bm16_hud`'s
`idle` and `idle_aim`, `wpn_sig220_hud`'s `idle_aim` and `wpn_val_hud`'s `idle_aim`, which stop at end [T1c];
since idle plays with no receiver (4.1), their ends report nothing.

## 4. Entries and the end handler (all kinds but the knife)

The **busy** flag of a weapon is false at first. While it is set, a press of `wpn_next` (31), `wpn_fire` (32) or
`wpn_zoom` (33), and any `wpn_reload` (36), `wpn_firemode_prev` (38) or `wpn_firemode_next` (39), is refused by
the weapon (what they do otherwise is WP-2, WP-3, WP-11's); releases of `wpn_fire` and `wpn_zoom` still act
[E2c].

### 4.1 Idle (0)

The busy flag is cleared and the idle choice (section 5) is played, mixing, with no receiver: it never reports,
so idle lasts until another state is requested [E1, I1].

Idle is played again, without a request, in three cases:

- the end handler gets idle (4.6);
- the weapon zooms in or out (WP-11) while its hand state is idle [I1d];
- the player's sprint flag changes while the weapon is idle and in the active slot (5.1) [I1c].

### 4.2 Reload (3)

Firing stops (WP-2), the fire points are updated (below), the `snd_reload` sound plays (S19), the reload motion
is played (the list of WP-3's choice; for pistols, 5.2), mixing, with the weapon as receiver, and the busy flag
is set [E1, E1e]. Its end handler
fills the magazine (WP-3) and requests idle [E2].

### 4.3 Showing (4)

The weapon's fire points are updated (the positions of WP-9, computed at most once per frame), the `snd_draw`
sound plays (S19), the show motion is played (the `anim_draw` list; pistols and launcher-capable rifles: section
5), **without** mixing, with the weapon as receiver, and the busy flag is set [E1, E1c, E1e]. Its end handler
requests idle.

### 4.4 Hiding (5)

Firing stops, the fire points are updated, the `snd_holster` sound plays (S19), the hide motion is played (the
`anim_holster` list; pistols: 5.2), mixing, with the weapon as receiver, and the busy flag is set [E1, E1c,
E1e].
Its end handler requests hidden.

### 4.5 Hidden (6)

Firing stops; any armed end report is cancelled; if the weapon has a holder it is made invisible; the busy flag
is cleared; the first-person model is marked hidden; the holder is told [E1]. Telling the holder (also when
firing stops): for the player, the shot camera effect of WP-5 is ended; other holders do nothing [E1b]. The
hidden state is left only by a take out (section 2).

### 4.6 The end handler

The end handler gets the state recorded when the motion was played [E2, E2b]:

| Recorded state | Then |
|---|---|
| 0 idle | the idle entry runs again (4.1) |
| 3 reload | the magazine is filled (WP-3), then idle is requested |
| 4 showing | idle is requested |
| 5 hiding | hidden is requested; for a pistol, first the open slide is closed (5.2) |
| 1, 2, 7, 8 | nothing (the SVD kind's sections clear the busy flag after a shot's motion, WP-2) |
| 9 | the launcher-capable rifles request idle (WP-12) |

The shotgun kind handles reload's end itself (WP-3).

## 5. The idle choice and other choices by kind

### 5.1 Magazine weapon, binoculars, RPG-7, shotgun

The idle choice [I1, I1b]:

1. If the weapon is zoomed (WP-11): the `anim_idle_aim` list.
2. Otherwise, if its holder is the player, the player's movement state has the sprint flag (`PM` 3, 4.3: the flag
   that applies `sprint_koef`), and the `anim_idle_sprint` list is not empty: that list.
3. Otherwise the `anim_idle` list.

The sprint flag is tested in the player's movement state as left by the latest movement update. After each
movement update of the player (the level's controlled object), if the sprint flag differs from the one before that
update, the item in the active slot is told; a weapon of any kind but the knife whose hand state is idle plays
the idle choice again (4.1) [I1c]. So starting or stopping a sprint switches between `idle_sprint` and `idle` at
once; changes in other states have no effect until the next idle.

### 5.2 Pistol

A pistol has a **slide-open** flag. It is set at the start of showing when the magazine holds fewer than 1 round
(cleared otherwise); a shot with fewer than 2 rounds in the magazine sets it and any other shot clears it (WP-2);
reloading clears it; the end of hiding clears it [I2, I2d, E2b]. When the player is in a vehicle (`use` 8), the
vehicle lists (3.1) are used instead [I2, I2f]:

| State | Slide closed | Slide open |
|---|---|---|
| showing | `anim_draw` (vehicle: its `_r` list) | `anim_draw_empty` (`_r`) |
| idle | the choice of 5.1 (vehicle: `anim_idle_aim` `_r` when zoomed, else `anim_idle` `_r`) | `anim_empty` (`_r`); never the sprint list |
| hiding | `anim_holster` | `anim_close` (`_r`), with `snd_close` (S19) instead of `snd_holster` **Disputed in review:** not instead of: the hiding entry (4.4) starts `snd_holster` for every kind, the pistol included, and then the open pistol's hide starts `snd_close` as well, so both sounds start |
| reload | `anim_reload` (`_r`) | `anim_reload_empty` (`_r`) |

[I2, I2b, I2c, E1e] (Reloading and shots: WP-3, WP-2.) The pistols' hud sections name `anim_close` `holster` except
`wpn_pm_hud` (`close`, 867 ms) and `wpn_sig220_hud` (`shoot`, 500 ms), so an empty PM is put away in 867 ms
instead of 334 [T1]. `wpn_desert_eagle_hud` draws `draw` when open as well [T2b].

### 5.3 Double-barrel

The idle choice: step 2 of 5.1 first (only when not zoomed); then, by the rounds in the magazine (PS-7) 0, 1 or 2: not zoomed
`anim_idle`, `anim_idle_1`, `anim_idle_2`; zoomed `anim_idle_aim`, `anim_zoomed_idle_1`, `anim_zoomedidle_2`; with
more rounds nothing is played [I3]. (Zoom: WP-11; the zoomed names are WP-11's in `weapons-scope` 5.)

### 5.4 Launcher-capable rifle

The idle choice: step 2 of 5.1 first (only when not zoomed). Then without a grenade launcher (status 0, or status 2 with none attached;
PS-15) the lists of 5.1 for every state; with one (status 1, or status 2 attached), WP-12's lists [I3b].

## 6. The knife

The knife's entries [I4b]:

| State | Entry | End (handler) |
|---|---|---|
| idle (0) | the `anim_idle` list, mixing, with the knife as receiver; busy cleared | idle requested |
| showing (4) | the `anim_draw` list, without mixing, receiver the knife | idle requested |
| hiding (5) | the attack stops (WP-20); the `anim_hide` list, mixing, receiver the knife | hidden requested |
| hidden (6) | made invisible when it has a holder; busy cleared; first-person model marked hidden | |
| fire (1), second fire (2) | the attacks (WP-20) | WP-20 |

Showing and hiding do not set the busy flag. The knife's idle has no aiming or sprinting variant, and a change of
the sprint flag does nothing to it [I1c, I4]. `wpn_knife_hud`'s `idle` loops, so its idle never reports [T1c];
`draw` and `hide` take 1017 ms each [T1].

## 7. The binoculars and the RPG-7

**Binoculars** (`wpn_binoc`): a magazine weapon without ammunition (`pstate` 3.1). `wpn_fire` acts as the zoom
action (WP-11); the other actions as for a magazine weapon [I5]. Its hud section names `idle` for `anim_idle`,
`anim_idle_aim`, `anim_reload` and `anim_shoot`, `draw` and `holster` (700 ms each) for showing and hiding, and
no `anim_idle_sprint` [T1, T2]. At a New Game the binoculars are in the hands (`pstate` 3.3); their hand state is
0 from the record (section 2).

**RPG-7** (`wpn_rpg7`): a magazine weapon. After every state switch (section 2) the rocket's bone, named by
`grenade_bone` (WP-12), is shown or hidden: in the first-person model (only while held by the level's current
view object) shown while the magazine is not empty or the state is reload; in the world model shown while the
magazine is not empty [I5b]. `wpn_rpg7_hud`: show 700 ms, hide 367 ms [T1].

## 8. `sprint_allowed` and `control_inertion_factor`

Every inventory item reads both keys from its section: `sprint_allowed` (boolean, true when absent) and
`control_inertion_factor` (float, 1 when absent) [P1].

- **Sprinting.** The check "made by the character itself" of `PM` 4.3 (the last condition of the sprint test)
  passes when the item in the active slot, if any, and the item in slot 6 (the worn outfit), if any, both have
  `sprint_allowed` true [P1b]. `sprint_allowed = false` is set in `wpn_gauss`, `wpn_rg-6`, `wpn_rg6_m1`,
  `wpn_rpg7`, `wpn_svd`, `wpn_svd_m1`, `wpn_svu` and the outfits `exo_outfit`, `outfit_exo_m1`; no other
  single-player item section has the key [P2]. So with one of these weapons in the active slot, or an exoskeleton
  worn, the player does not sprint (the sprint request stays, `PM` 4.3). The item in the active slot is the one
  of `AS` (during a switch, still the old item).
- **Looking.** `c` of `PM` 8.1 and 8.2: the factor of the vehicle or mounted weapon when the player uses one,
  else the `control_inertion_factor` of the item in the active slot, else 1 [P1c]. 46 of the 66 weapon sections set
  it, between 1.0 and 2.2 (`wpn_svd`, `wpn_svd_m1` 2.2; `wpn_svu` 1.6); `wpn_rpg7`, the pistols other than
  `wpn_desert_eagle` and `wpn_eagle_m1` (1.3), the binoculars and the knife do not (1); no other single-player item
  section sets it [P2b, P2c, P2d].

## 9. Example

At a New Game the binoculars are in the hands with hand state 0. `wpn_5` (`AS` 4.3): put away requests hiding,
the hand state is 6 at once, the active slot becomes none at the next inventory update. When the hiding event
comes back, the binoculars' hiding entry plays `holster` with a 700 ms delay; at the first client update more
than 700 ms later, hidden is requested; when it comes back they become invisible.

`wpn_5` again: at the next inventory update they are taken out: showing requested, hand state 0. When the
showing event comes back at time *t*: draw sound, `draw` (no mixing), busy set; at the first client update with
`time_global()` > *t* + 700 the end handler requests idle; when it comes back: busy cleared, `idle` (they have no
sprint list; zoomed, `anim_idle_aim` = `idle`). Pressing `wpn_zoom` between *t* and then does nothing.

A PM with an empty magazine taken out plays `draw_empty` (1201 ms) and idles in `empty`; put away, it plays
`close` (867 ms) and its slide is closed when that ends. An AK-74u idling while the player starts to sprint plays
`idle_sprint` at once, and `idle` again when the sprint ends.

## 10. Unestablished and believed

- When event 19 comes back (`AS`: believed within the next frames).
- That the client update runs every frame for a weapon held by the player (believed).
- That the first-person model's hidden mark keeps it from being drawn (believed; HUD 26).
- That an assertion failure ends the game with the error report (believed).
- The meaning of states 1, 2, 7, 8 and 9 beyond their entries' owners (WP-2, WP-10, WP-12, WP-20).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections, their hud sections, `zoom_enabled`,
  `grenade_launcher_status`, `sprint_allowed`, `control_inertion_factor` of every section with a class), the hud
  sections' first-person models and their motion sets (definitions' flags and stored speeds, key counts), decoded
  after `skeletal-motions.md`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the weapon kinds' motion-list reading, the motion
  list construction, playing a first-person motion and its timed end report, the client update, the hand-state
  switch and every kind's entries and end handler, take out, put away, creation, coming online and the weapon
  update's state byte, leaving the holder, the idle choices (aiming, sprinting, the pistol's slide and vehicle
  lists, the double-barrel, the launcher-capable rifles, the knife), the player's sprint-flag notification, zoom's
  effect on idle, the busy flag's tests in the action handling, the binoculars' action, the RPG-7's rocket bone,
  the inventory item's reading of `sprint_allowed` and `control_inertion_factor` and the player's sprint check and
  look factor. Constants read from the binary. No execution or debugging; the game was not run.
- The checks in `checks/weapon-states/` reproduce every fact (`checks.py`; `data.py` and `motions.py` read the
  data).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- How the fire state (1) is left and the hand state returns to idle after a shot is deferred to WP-2, although the scope of this specification lists firing and its changes.
- The empty state's entry (8) is deferred to WP-2 although the scope lists the empty state and its changes: on entry the weapon zooms out (WP-11), and what follows (firing stopped or another action) is not specified.
