# Weapon firing

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of firing a weapon held by the
player: pulling and releasing the trigger (`wpn_fire`), the shot period (`rpm`), fire modes (`fire_modes`, the
preferred mode, `wpn_firemode_prev`, `wpn_firemode_next`), bursts, the empty click, the rounds spent per shot, the
double-barrel's second trigger (`anim_shoot_both`), the last shot, how the fire state (1) is left and what the empty
state (8) does; the shot's origin and direction and the parameters handed to a bullet. It is WP-2 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-2, with `preffered_fire_mode`
(section 5's note).

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): hand states, requests and event 19 (2), the busy flag (4),
  playing a motion with mixing and an end report (3.2), the entries of idle, reload, showing and hiding (4), the
  pistol's slide-open flag and its motions (5.2), the client update (conventions).
- `docs/behavior/active-slot.md` (`AS`): how a press or release reaches the item in the hands (4.1); single play is
  game type 1.
- `docs/behavior/player-movement.md` (`PM`): the sprint request (4.3).
- `docs/formats/sav.md` (`sav`): the weapons' saved state (7.4, and the magazine part of the static weapon parts).
- `docs/behavior/script-api-engine-services.md` (`ES`): the frame time `f_time_delta` (2, 3.3) and `time_global()`.
- `docs/behavior/console-commands.md`: `g_game_difficulty` (`gd_novice` 0, `gd_stalker` 1, `gd_veteran` 2,
  `gd_master` 3).
- `docs/behavior/player-hits.md`: hit type 8 is `fire_wound`.
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **player**, **the weapon**, its **hud section**, **hand state**, **request**, **busy**, **mixing** and
  **client update** are as in `WS`. Action numbers: `wpn_fire` 32, `wpn_zoom` 33, `wpn_firemode_prev` 38,
  `wpn_firemode_next` 39 (`WS` 4).
- **Frame time** *dt*: `f_time_delta` of `ES`, in seconds. **Shot clock**: `time_global()` in seconds (the same timer
  as `time_global()`'s milliseconds) [U1b].
- Owners of related behaviour: reloading and the magazine's contents WP-3 and PS-7, dispersion WP-4, recoil (the shot
  camera effect) WP-5, bullet flight and aimed bullets WP-6, hits WP-7, tracers WP-8, shot effects and the fire
  point WP-9, wear and misfires WP-10, zoom WP-11, launchers, the RPG-7's rocket and the RG-6's grenade WP-12, the
  knife WP-20, sounds S19, addons PS-15, the weapon panel HUD 5.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/weapon-firing/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Firing kinds

By class id, the weapons fire in three ways [K1, K1b]:

| Firing kind | Class ids | Fire entry (1) | A pull while the trigger is held | A release |
|---|---|---|---|---|
| automatic-capable | `WP_LR300`, `WP_VAL`, `WP_VINT`, `WP_AK74`, `WP_GROZA` | keeps the trigger (3.1) | does nothing | acts at once |
| pistol | `WP_PM`, `WP_HPSA`, `WP_USP45`, `WP_WALTH` | clears the trigger | pulls again | acts only once the timer is at or below 0 |
| single-shot | `WP_SVU`, `WP_BINOC`, `WP_SHOTG`, `WP_RG6`, `WP_BM16`; `WP_SVD`, `WP_RPG7` with additions (section 7) | clears the trigger | does nothing | acts only once the timer is at or below 0 |

Only the automatic-capable kind has fire modes (section 5); every other kind's current fire mode is 1 [K1]. All
kinds share the client update and the shot loop (section 3) and, but for the pistols, one shot routine (section 4)
[K1b]. The launcher-capable rifles (`WP_AK74`, `WP_GROZA`) behave so outside grenade mode; in grenade mode firing is
WP-12's [K1b]. The knife fires as WP-20 says; the binoculars' `wpn_fire` is the zoom action (`WS` 7), and their
magazine holds no rounds.

## 2. The trigger

### 2.1 Values

Each weapon keeps [U2, U2d, M1, F1, F1b]:

- the **timer** *τ* (seconds; 0 at creation) and the **period** *T* = 60 / `rpm` seconds (the weapon section's `rpm`,
  read as a float when the weapon is loaded);
- the **trigger** flag (held or not);
- the **owed shot** flag;
- the **queue** *q*: shots per burst, −1 for no limit (−1 at creation; section 5 sets it for the automatic-capable
  kind);
- the **counter** *n*: shots fired since the last fire entry;
- the **queue-done** flag: set when *n* reaches *q* (section 3.2), cleared by every fire entry; nothing of the
  player's firing reads it (**believed** read by characters' weapon use, CH-20).

Data: `rpm` is 600 in `wpn_ak74`, 260 in `wpn_pm`, 120 in `wpn_svd`, 500 in `wpn_bm16`, 1000 in `wpn_toz34`, 200 in
`wpn_rpg7`, 30 in `wpn_gauss`, 1 in `wpn_binoc`; every weapon section has it, from 1 to 1000 [P2b].

### 2.2 Press and release

The player passes `wpn_fire` presses and releases to the inventory while its health is above 0 (in a holder as
`AS` 4.1 says), and the inventory offers them to the item in the hands (`AS` 4.1); a press also clears the sprint
request (`PM` 4.3) [T1b]. The weapon then [T1]:

- **release**: the trigger is released (2.4), whether busy or not;
- **press**: refused while busy; otherwise the trigger is pulled (2.3).

### 2.3 Pulling the trigger

A pull [T2, T2b]:

1. If the magazine is empty or the weapon is jammed (WP-10): unless the hand state is reload (3) or misfire (7), the
   **empty handling** runs: in idle (0) the **empty click** (the hud section's `snd_empty` starts at the fire point,
   S19, WP-9); in any other hand state, empty (8) is requested unless the next state is already 8 or reload (3).
   Nothing more.
2. If the trigger is already held and the kind does not pull again (table of section 1): nothing.
3. If the hand state is reload (3), showing (4), hiding (5) or misfire (7): nothing.
4. Otherwise the trigger is held and fire (1) is requested.

The RG-6 (`WP_RG6`) pulls only in idle with a grenade loaded in its launcher: then as above, followed by the
grenade's launch (WP-12); otherwise its pull does nothing, not even the empty handling [X2].

### 2.4 Releasing the trigger

A release [T2c]:

1. For the pistol and single-shot kinds: if *τ* > 0, nothing at all. Otherwise busy is cleared and the steps below
   follow.
2. The trigger is released and **firing stops**: the holder is told (for the player, the shot camera effect is
   told that firing stopped, WP-5).
3. If the magazine is empty, the holder is the player and the hand state is not reload (3): WP-3's reload step runs
   (the step `wpn_reload` runs; it zooms out first, except for weapons with `tri_state_reload`, WP-3).

## 3. The fire state

### 3.1 Fire entries

When event 19 brings fire (1) (`WS` 2) [F1, F1b, F1c]:

- **automatic-capable**: if the weapon has a holder: the queue-done flag is cleared, a shot is owed, *n* = 0. If
  the trigger is not held and the level is a network client (conditions **believed** never true in single play),
  the trigger is pulled again (2.3).
- **pistol**, **single-shot**: a shot is owed, the trigger is cleared, *n* = 0, the queue-done flag is cleared. The
  SVD also sets busy; its end handler clears busy when the recorded state is fire (1), and the idle entry clears it
  as well (`WS` 4.1, 4.6). The RPG-7 then launches its rocket if one is loaded (WP-12).
  **Disputed in review:** the RPG-7's fire entry sets *n* = 0, owes a shot and clears the trigger, but leaves the
  queue-done flag unchanged.

So a pistol or single-shot weapon fires exactly the owed shot per fire entry, and an automatic-capable weapon fires
while its trigger is held, up to its queue.

### 3.2 The weapon update

In each client update of the weapon, after the steps of `WS` (the end report), and only while no request is pending
(next state = hand state) [U1]:

| Hand state | Step |
|---|---|
| 0 idle, 3 reload, 4 showing, 5 hiding | *τ* ← *τ* − *dt*; if *τ* < 0 then *τ* ← 0 |
| 1 fire | the **shot loop** (below) if the magazine holds rounds; then if *τ* > 0: *τ* ← *τ* − *dt* (not floored); otherwise: if the magazine is empty, the empty handling (2.3 step 1); then **firing ends** (3.3) |
| 7 misfire | WP-10's step |
| 8 empty | nothing |
| 2, 6 | nothing |

Then, in every update, the weapon's playing sounds are moved to its fire point, at most once per frame (S19)
[U1d].

The **shot loop** [U2]:

1. Without a holder the loop does nothing [S2b]. The holder gives the shot's **origin** and **direction** (section
   6). If *n* = 0 they are also kept as the burst's first origin and direction.
2. While the magazine holds rounds, *τ* ≤ 0, the trigger is held or a shot is owed, and *q* < 0 or *n* < *q*:
   *n* ← *n* + 1; the owed shot is cleared; *τ* ← *τ* + *T*; **the shot** (section 4); **the trace** (4.2) from the
   burst's first origin and direction if *n* ≤ `dispersion_start`, else from those of step 1.
3. If *n* = *q*, the queue-done flag is set.

`dispersion_start` (a name `weapons-scope` 5 gives WP-4; this is its only use) is the weapon section's (an
unsigned byte; 0 when absent); it is 2 in `wpn_abakan`,
`wpn_abakan_m1`, `wpn_abakan_m2` and absent elsewhere [U2c]. A further flag can disable the burst's first origin and
direction; nothing sets it, so it is always clear [U2b]. With 0, every shot uses the origin and direction of its
frame; with 2, the second shot of a burst leaves along the first's, even when fired in a later frame.

Several shots can fall in one frame when *T* is shorter than the frame time (*τ* stays at or below 0 after one
period is added).

### 3.3 Leaving the fire state

**Firing ends** [U1c]: busy is set, a looping muzzle flame is stopped (WP-9), idle (0) is requested and the trigger
is cleared. The idle entry (`WS` 4.1) then clears busy and plays the idle choice; the shoot motion's end report, if
still armed, is replaced by it (`WS` 3.2).

So the fire state ends in the first update, after the last shot, in which *τ* ≤ 0 and no further shot is made:
for an automatic-capable weapon when the trigger has been released, the queue is complete or the magazine is empty;
for the other kinds one period after their shot (unless a pistol's new pull meanwhile owes another shot).
**Disputed in review:** not only a pistol's: the fire entry of every pistol and single-shot weapon clears the
trigger and, but for the SVD, leaves the weapon not busy, so a new pull in the fire state holds the trigger and
requests fire (1) again (2.3); a request of the current state brings its entry again, which owes another shot,
fired once *τ* ≤ 0. This holds for all of them except the SVD (busy), the RG-6 (it pulls only in idle) and the
binoculars (`wpn_fire` zooms). With an
empty magazine the empty handling first requests empty (8) (the next state then is still fire), then firing ends
requests idle; both events come back in the order sent (**believed**, `AS` 3.1), so the empty entry runs, then the
idle entry.

The timer keeps counting down in idle, reload, showing and hiding, floored at 0, and stands still in the other
states: a new pull cannot shoot before the period since the last shot has passed.

### 3.4 The empty state (8)

The entry of empty (8) [U3, U3b]: the weapon zooms out (WP-11); then WP-3's reload attempt runs:

- if a reload can start (WP-3), busy is set and reload (3) is requested; then the trigger is cleared and firing
  stops (2.4 step 2);
- otherwise idle (0) is requested and the empty click plays.

The empty state has no step of its own in the update; it is left by those requests.

## 4. A shot

### 4.1 The shot

In the order [S1, S1b, S2]:

1. The **shot sound** starts at the fire point (WP-9): the hud section's `snd_shoot`, or `snd_silncer_shot` in the
   silencer case (6.3) (S19).
2. The holder is told of the shot (for the player: the shot camera effect, WP-5).
3. The **shoot motion** plays, with the weapon as receiver (`WS` 3.2):
   - automatic-capable (outside grenade mode, without a launcher; WP-12 otherwise), single-shot, RPG-7, SVD: the
     `anim_shoot` list, mixing;
   - pistol: with fewer than 2 rounds in the magazine (the **last shot**) the `anim_shot_last` list (in a vehicle
     its `_r` list, `WS` 5.2) and the slide-open flag is set; otherwise `anim_shoot` (in a vehicle `_r`) and the flag
     is cleared; without mixing. An open pistol idles in `anim_empty` (`WS` 5.2);
   - double-barrel (`WP_BM16`): with 1 round in the magazine the `anim_shoot_1` list, otherwise `anim_shoot`,
     mixing.
4. The ejected shell, flame and smoke effects (WP-9; the pistols leave out one of them).

The magazine count at the shot includes the round being fired, so "fewer than 2" and "1 round" mean the shot
empties the magazine. Data: `wpn_pm_hud` names `shoot1` (367 ms) and `shoot_last` (367 ms); `wpn_ak74_hud` `shoot`
(167 ms); `wpn_bm16_hud` names `shoot_left` for `anim_shoot`, `shoot_right` for `anim_shoot_1` [X1c, X2b].

### 4.2 The trace

The trace from origin *o* and direction *d* [S3, S3b, S3c]:

1. The round fired is the last one in the magazine (WP-3 and PS-7 fill it). Each round carries its ammunition
   section's `k_dist`, `k_disp`, `k_hit`, `k_impulse`, `k_pierce`, `k_ap` (0 when absent), a tracer colour
   (`tracer_color_ID`, 0 when absent), an air resistance (`k_air_resistance`, else `[bullet_manager]`
   `air_resistance_k`), `buck_shot`, `impair`, `wm_size`, and the flags `tracer` and `explosive`.
2. The round's tracer flag is kept only if the weapon's own tracer flag is set as well; a weapon tracer colour, when
   set, replaces the round's (WP-8).
3. The weapon's condition falls by its wear for this shot times the round's `impair`, kept within 0 … 1 (WP-10).
4. The dispersion angle is computed (WP-4; it uses the round's `k_disp`).
5. `buck_shot` bullets are made, each with the parameters of section 6.2.
6. The shot's particle effect and light (WP-9).
7. The round is removed and the magazine count falls by 1: **one round per shot**, whatever `buck_shot` is.
8. The misfire test (WP-10), which may release the trigger, jam the weapon and request misfire (7).

The launcher rounds `ammo_og-7b`, `ammo_vog-25`, `ammo_vog-25p` have `buck_shot` 0, so the RPG-7's and the RG-6's
shots make no bullet (their rocket and grenade are WP-12's); `ammo_12x70_buck` has 10 [P2c].

## 5. Fire modes

### 5.1 The list

`fire_modes` is a comma-separated list of integers (shots per burst; −1 for no limit, i.e. automatic fire). When
the weapon section has it, the weapon has fire modes and the **index** starts at the last entry; the current fire
mode is the entry at the index. `preffered_fire_mode` is read as a signed 16-bit number (−1 when absent) [M1].

Data: `fire_modes` is in exactly the sections of the automatic-capable class ids: `1, -1` in 23, `1, 2, 3, -1` in 4
(`wpn_mp5`, …), `1, 2, -1` in 3 (`wpn_abakan`, …), `1, 3, -1` in 2 (`wpn_lr300`, `wpn_lr300_m1`); every list ends
with −1; 34 sections have none [M2]. No single-player section has `preffered_fire_mode` (only `mp_wpn_vintorez`)
[M2].

### 5.2 Setting the queue

The queue is set [M1b, M1c, M1d]:

- when a weapon with fire modes is taken by a holder: the player gets *q* = the current fire mode, any other holder
  *q* = −1;
- by `wpn_firemode_next` (39) and `wpn_firemode_prev` (38) presses, refused while busy (`WS` 4): with fire modes and
  the hand state idle (0), the index becomes (index + 1) mod *k* or (index − 1 + *k*) mod *k* (*k* entries) and *q*
  the new current mode; otherwise nothing;
- when a saved game is loaded: the queue, the counter and the index are restored from the weapon's magazine part
  (`sav`);
- by the network update of a weapon (its fire-mode byte, `sav` 7.4, becomes the index and *q* the mode). The level
  applies the main update message to its objects only when it is not the server; a further update message is
  applied always, and whether it reaches a single-play level is **unestablished**. **Believed**: in single play
  neither applies, so a weapon created in single play keeps the last mode (automatic in every list of the data)
  until the player changes it.

Setting the queue also sets the fire-mode label: " (A)" for −1, otherwise " (*n*)"; the weapon panel shows it after
the ammunition name for weapons with fire modes (HUD 5) [M1b, M3b].

`preffered_fire_mode` is used only by the wear per shot (WP-10): when it is not −1 and the current fire mode, read as
an unsigned number (so −1 is the largest), is above it, the wear is multiplied by the counter [M2b, M3].

## 6. Origin, direction and the bullet

### 6.1 Origin and direction

The holder gives the origin and direction of each shot loop. For the player they are the position and the direction
of its own camera manager, the one that holds the shot camera effect of WP-5 (**believed**: the first-person eye and
look direction with camera effects applied) [O1]. Other holders give their own (CH-20).

### 6.2 The bullet

Each bullet of a trace is handed [B1, B1b, B1c]:

| Parameter | Value |
|---|---|
| origin | *o* |
| direction | *d* turned at random within the dispersion angle (WP-4), each bullet separately; made a unit vector |
| speed | the shot parameter `bullet_speed` |
| power | `k_hit` × the shot parameter `hit_power` for the difficulty: for the player in single play (the level's game type 1, the type `g_game_difficulty` tests [U1e]) the value for `g_game_difficulty` (below); for any other holder or game type the first value |
| impulse | `k_impulse` × `hit_impulse` |
| greatest distance | `k_dist` × `fire_distance` |
| hit type | 8, `fire_wound`, always: the weapons' `hit_type` key is not read by the firearms |
| from the round | `k_pierce`, `k_ap`, the air resistance, `wm_size`, the tracer colour and flags (WP-6 – WP-8) |
| the holder's and the weapon's object ids | |
| aimed | set when `use_aim_bullet` is true, the holder is the player, and either no bullet was made before or at least `time_to_aim` seconds of the shot clock have passed since the weapon's previous bullet; every bullet then records the clock (WP-6) |
| a further flag | from the game type and the holder (its use is WP-7's; meaning **unestablished**) |

Bullet flight and hits are WP-6 and WP-7's. Power by difficulty: `hit_power` lists up to four values *v1*, *v2*, *v3*,
*v4*; *v1* fills all four, and *v2*, *v3*, *v4*, when present, replace the values for `gd_veteran`, `gd_stalker` and
`gd_novice` [P1]:

| `g_game_difficulty` | `gd_novice` 0 | `gd_stalker` 1 | `gd_veteran` 2 | `gd_master` 3 | others |
|---|---|---|---|---|---|
| value | *v4* | *v3* | *v2* | *v1* | *v1* |

**Disputed in review:** the "others" column is wrong: the difficulty indexes the four values directly, so a value
outside 0 … 3 (settable only through `level.set_game_difficulty`, which no shipped script calls) selects none of
*v1* … *v4*; what it selects is unestablished.

Data: `hit_power` has four values in 57 weapon sections and one in 9; `wpn_pm` 0.30, 0.34, 0.37, 0.40 (0.40 for the
player at `gd_novice`, 0.30 at `gd_master` and for characters); `wpn_ak74` 0.35, 0.39, 0.42, 0.45; `wpn_spas12`
0.8, 0.79, 0.85, 0.90 [P2].

### 6.3 Shot parameters and the silencer

The **shot parameters** are read from the weapon section, each key name with a prefix: `hit_power`, `hit_impulse`,
`fire_distance`, `bullet_speed`, `use_aim_bullet`, and `time_to_aim` only when `use_aim_bullet` is true;
`fire_dispersion_base` (WP-4) is read with them, without the prefix, in degrees [P1]. The **shot light** keys are
read likewise (WP-9). They are read when the weapon is loaded and again whenever its addon state is applied (PS-15),
always with the empty prefix for the shot parameters [P1b].

The **silencer case** holds when the weapon's `silencer_status` is 2 and a silencer is attached (the test admits
status 1 as well, but a second test requires status 2, so a weapon with status 1 never is in it). In the silencer
case [P1b, P1c]:

- the shot sound is `snd_silncer_shot` (4.1);
- the shot parameters are read with the empty prefix, so the `silencer_hit_power`, `silencer_hit_impulse`,
  `silencer_bullet_speed` and `silencer_fire_distance` keys are never read; the shot light is read with the prefix
  `silencer_` (WP-9);
- then the silencer section's factors apply (each 1 when absent): every `hit_power` value × `bullet_hit_power_k`, the
  `hit_impulse` and the `bullet_speed` × `bullet_speed_k` (both factors clamped to 0 … 1), `fire_dispersion_base` ×
  `fire_dispersion_base_k` (WP-4), and the recoil's factor `cam_dispersion_k` (WP-5); `fire_distance` is unchanged.

Outside the silencer case the shot sound is `snd_shoot` and both readings use the empty prefix.

## 7. Kind additions

- **SVD** (`WP_SVD`): busy from its fire entry (3.1), so presses are refused until the fire state is left, the
  shoot motion ends, or a release comes once the timer is at or below 0 (2.4).
- **RPG-7** (`WP_RPG7`): its fire entry launches the loaded rocket (WP-12); its shot (4.1) and trace (4.2) then run
  as for the others, making no bullet and removing the round.
- **RG-6** (`WP_RG6`): the pull launches the loaded grenade (2.3, WP-12); its shot makes no bullet.
- **Double-barrel and shotguns** (`WP_BM16`, `WP_SHOTG`, `WP_RG6`): a **second trigger** is bound to `wpn_zoom` (33),
  but it is offered only an action the weapon's general handling did not take, and with `zoom_enabled` true —
  every shotgun section has it — that handling takes `wpn_zoom` for zooming; so the player never pulls the second
  trigger [X1]. If pulled (not busy): an empty magazine requests empty (8); otherwise, with the trigger not held and
  the hand state not reload, showing or hiding, the trigger is held and **second fire** (2) is requested when the
  magazine is full, else fire (1). Second fire's entry, when *τ* ≤ 0: with a full magazine the hud section's
  `snd_shoot_duplet` and the `anim_shoot_both` list (without mixing) instead of the shot's sound and motion (else the
  shot of 4.1), then two traces from the same origin and direction (two rounds), and *τ* ← *τ* + 2*T*; the update has
  no step for state 2 [X1b]. Every shotgun-class hud section names `anim_shoot_both` (`wpn_bm16_hud` `shoot`,
  `wpn_shotgun_hud` `shoot1`) [X1c].

## 8. Example

`wpn_ak74` (automatic-capable, `fire_modes = 1, -1`, `rpm` 600, *T* = 0.1 s) held by the player in idle with 30
rounds, its mode automatic (*q* = −1), *τ* = 0, at a steady *dt* = 1/60 s:

1. Press: not busy, rounds present, trigger not held: the trigger is held, fire (1) requested.
2. When the event comes back: the fire entry owes a shot, *n* = 0.
3. Next update: the shot loop takes the origin and direction (kept as the burst's first), fires shot 1 (*n* = 1,
   *τ* = 0.1, `snd_shoot`, `shoot` motion, one bullet of `ammo_5.45x39_fmj` (`k_hit` 1) with power 0.35 at
   `gd_master`, 29 rounds left) [P2d]; then *τ* > 0: *τ* = 0.1 − 1/60.
4. *τ* falls by 1/60 in each update; the first update that finds it at or below 0 fires again: about one shot every
   0.1 s (six or seven frames, by the float rounding).
5. Release: the trigger is cleared, the shot camera effect is told. The next update with *τ* ≤ 0 makes no shot:
   firing ends (busy set, idle requested); the idle entry clears busy.

In single mode (*q* = 1, after `wpn_firemode_next`) the same press fires one shot; holding the trigger fires no
more. `wpn_pm` (`rpm` 260, *T* ≈ 0.231 s): each press fires one shot; a press during the period pulls again and its
shot comes when *τ* reaches 0; the shot that leaves the magazine empty plays `shoot_last` and leaves the slide open.

## 9. Unestablished and believed

- That the conditions under which the automatic-capable fire entry pulls the trigger again never hold in single
  play (believed: they describe a network client).
- Whether a weapon's network update (with its fire mode) is applied in single play: the main update message is not
  applied on the server, and whether the further update message reaches a single-play level is unestablished; so a
  weapon's fire mode after creation is believed to be its last mode.
- The order in which events 19 come back when empty (8) and idle (0) are requested in one update (believed: as
  sent).
- That the player's camera manager position and direction are the first-person eye and look direction with camera
  effects (believed).
- The meaning of the bullet's further flag decided from the game type and the holder (unestablished; WP-7).
- That nothing of the player's firing reads the queue-done flag (believed: characters' weapon use reads it).
- The scope (`weapons-scope` 3) names the RPG-7's rocket in WP-12 but not the RG-6's grenade launch, which is the
  same kind of launch (believed WP-12's).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections: `rpm`, `fire_modes`,
  `preffered_fire_mode`, `dispersion_start`, `hit_power`, `use_aim_bullet`, `zoom_enabled`, `ammo_class`; their hud
  sections' shoot motion keys; ammunition sections' `buck_shot`), the hud models' motion definitions, decoded after
  `skeletal-motions.md`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information): the player's press and release handling of `wpn_fire`, the
  weapons' action handling, pulling and releasing the trigger per kind, the fire, second-fire and empty entries, the
  client update's per-state steps, the shot loop, the shot per kind, the trace, the round's reading, the bullet's
  making and initial values, the shooting parameters' and silencer factors' reading, the addon state's shot-sound
  and prefix choice, the fire modes' reading, actions, holder change, save loading and network import, the
  level's update message handling, the player's fire origin; `bin\XR_3DA.exe`'s frame step (the timers). Constants
  read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/weapon-firing/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- A `wpn_fire` press refused while busy (2.2) is then offered to the shotguns' own handling (`WP_SHOTG`, `WP_RG6`,
  `WP_BM16`), which, for a weapon with `tri_state_reload` in reload (3) at one stage of its cartridge-by-cartridge
  reload, acts on it (believed: ends that reload, WP-3); the spec does not say so.
