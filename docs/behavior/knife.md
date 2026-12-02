# The knife

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the knife (`WP_KNIFE`,
section `wpn_knife`) in use: its two attacks, the first on `wpn_fire` and the second on `wpn_zoom`; their motions
(`anim_shoot1_start`, `anim_shoot1_end`, `anim_shoot2_start`, `anim_shoot2_end`) and how they time an attack; its
reach (`fire_distance`) and the hit each attack makes (`hit_power`, `hit_power_2`, `hit_impulse`, `hit_impulse_2`,
`hit_type` `wound`, `hit_type_2` `wound_2`). It is WP-20 of `docs/behavior/weapons-scope.md` (section 3) and owns
the names section 5 gives WP-20.

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): hand states, requests and event 19 (2), motion lists (3.1),
  playing a motion with mixing, its delay and the end report (3.2), the busy flag (4), the knife's idle, showing,
  hiding and hidden entries (6) and the telling of the holder when firing stops (4.5).
- `docs/behavior/weapon-firing.md` (`WF`): how presses and releases of `wpn_fire` reach the weapon (2.2), the
  trigger (2.1), the holder's origin and direction (6.1), the shot parameters and their reading (6.3), the power by
  difficulty (6.2).
- `docs/behavior/weapon-zoom.md` (`WZ`): the common handling of `wpn_zoom` and `zoom_enabled` (1, 2).
- `docs/behavior/weapon-reloading.md` (`WR`): `wpn_reload` (3.1) and `wpn_next` (5).
- `docs/behavior/bullet-flight.md` (`BF`): bullets, their state and flight (1 – 3), the pre-test (4), contacts (5).
- `docs/behavior/bullet-impacts.md` (`BI`): a bullet's values at a contact (1.2), the impact response (2), effects
  (4) and the hit (5).
- `docs/behavior/shot-effects.md` (`SE`): the second flame (5.5).
- `docs/behavior/player-hits.md`: the hit types (2).
- `docs/behavior/active-slot.md` (`AS`): how actions reach the item in the hands (4.1).
- `docs/behavior/original-determinism.md` (`OD`): the shared generator (2.2).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- **The knife** is an object of class `WP_KNIFE`; `wpn_knife` is the only single-player section of that class, and
  its hud section is `wpn_knife_hud` [K1]. **Hand state**, **request**, **busy**, **mixing**, **receiver**, **end
  report**, **end handler** and **client update** are as in `WS`; the **holder** is the object holding the knife
  (the player, or a character: CH-20). Action numbers: `wpn_next` 31, `wpn_fire` 32, `wpn_zoom` 33,
  `wpn_zoom_inc` 34, `wpn_zoom_dec` 35, `wpn_reload` 36, `wpn_firemode_prev` 38, `wpn_firemode_next` 39 (`WS` 4,
  `WZ` 2).
- A **draw** is one draw of the shared generator (`OD` 2.2); picking from a motion list is `WS` 3.2's (one draw).
- **Single play** is the level's game type 1. Owners of related behaviour: bullets in flight `BF`, contacts and
  hits `BI`, what a hit does to the player `player-hits`, to characters CH-21, to physics bodies PH-9; the knife
  held by characters CH-20; sounds S19 (`level-sound-scope`).
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/knife/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Reading the knife's section

### 1.1 When loaded

When the knife is loaded, after what every weapon reads (`WS`, `WF` 6.3, `WZ` 1), it reads [L1, L1b]:

1. `wm_size` from the knife's section (float, required): the mark size of its strikes (section 4).
2. From its hud section, the motion lists (`WS` 3.1) of `anim_idle`, `anim_hide`, `anim_draw` (`WS` 6), then
   `anim_shoot1_start`, `anim_shoot2_start`, `anim_shoot1_end`, `anim_shoot2_end`; each key is required and an
   empty list is an assertion failure (`WS` 3.1).
3. The **strike sound** from its section: the sound named by `snd_shoot`, then those named by `snd_shoot1`,
   `snd_shoot2`, … for as long as such a key exists (the key name with 1, 2, … appended); with none, an assertion
   failure (how each is read and played is S19's).
4. The material `objects\knife` for its strikes' bullets.

### 1.2 The attacks' values

Whenever the shot parameters are read (`WF` 6.3: when loaded, and whenever the addon state is applied; their prefix
is always empty), the knife reads, after them [P1, P1b]:

| Value | From | Read as |
|---|---|---|
| first attack's powers | `hit_power`, as `WF` 6.2 and 6.3 read it | a copy of the four values, taken now |
| first attack's impulse | `hit_impulse` (`WF` 6.3) | a copy, taken now |
| first attack's hit type | `hit_type`, without prefix | a hit type name (below) |
| second attack's powers | `hit_power_2`, with the prefix | up to four comma-separated values, as `hit_power`: the first fills all four; the second, third and fourth, when present, replace the values for `gd_veteran`, `gd_stalker` and `gd_novice` (`WF` 6.2) |
| second attack's impulse | `hit_impulse_2`, with the prefix | float |
| second attack's hit type | `hit_type_2`, without prefix | a hit type name (below) |

Each key is required. A hit type name is turned into its number (`player-hits` 2) ignoring case: `burn` 0, `shock`
1, `strike` 2, `wound` 3, `radiation` 4, `telepatic` 5, `chemical_burn` 6, `explosion` 7, `fire_wound` 8, `wound_2`
9; any other name is a fatal error ("Unsupported hit type!") [P2].

### 1.3 Data

`wpn_knife` [D1]:

| Key | Value |
|---|---|
| `hit_power`, `hit_power_2` | 1.80, 2.00, 2.20, 2.40 each |
| `hit_impulse`, `hit_impulse_2` | 120 each |
| `hit_type`, `hit_type_2` | `wound` (3), `wound_2` (9) |
| `fire_distance` | 1.4 |
| `bullet_speed` | 1000 |
| `wm_size` | 0.10 |
| `snd_shoot` | `weapons\knife_1` (no `snd_shoot1`) |
| `use_aim_bullet`, `zoom_enabled` | false, false |
| `silencer_status`, `scope_status`, `grenade_launcher_status` | 0 each |

So both attacks have the same power and impulse in the shipped data and differ in hit type, motions and timing.

`wpn_knife_hud`'s attack motions (one motion per list; each stops at end, so each times its part, `WS` 3.2) [D2]:

| List | Motion | Keys | Stored speed | Delay, ms |
|---|---|---|---|---|
| `anim_shoot1_start` | `shoot1_start` | 19 | 2.0 | 317 |
| `anim_shoot1_end` | `shoot1_end` | 40 | 2.0 | 667 |
| `anim_shoot2_start` | `shoot2_start` | 30 | 2.0 | 500 |
| `anim_shoot2_end` | `shoot2_end` | 29 | 2.0 | 484 |

(`draw` and `hide` 1017 ms each and the looping `idle` are `WS` 6's.) The delays are the same in 32-bit and 64-bit
arithmetic.

## 2. Actions

The knife hands each action reaching it (`AS` 4.1; `wpn_fire` as `WF` 2.2 says) to the handling every weapon kind
shares first (`WZ` 2, `WR` 3.1 and 5); what that handling does not take goes to the knife's own [A1, A1b]:

| Action | Shared handling | The knife's own |
|---|---|---|
| `wpn_fire` press | not busy: the **trigger** (`WF` 2.1) is set and the first attack (hand state 1) is requested; busy: not taken | busy: not taken |
| `wpn_fire` release | the trigger is cleared and the holder is told that firing stopped (`WS` 4.5) | |
| `wpn_zoom` press | not taken (`zoom_enabled` is false, `WZ` 2) | the **second-attack flag** is set and the second attack (hand state 2) is requested, busy or not |
| `wpn_zoom` release | not taken | the second-attack flag is cleared; a looped second flame (`SE` 5.5) is removed if one plays (the knife never starts one) |
| `wpn_next` | `WR` 5 (the knife lists one ammunition type, so nothing changes) | |
| `wpn_zoom_inc`, `wpn_zoom_dec` | not taken (`WZ` 2) | not taken |
| `wpn_reload`, `wpn_firemode_prev`, `wpn_firemode_next` | not taken | not taken |

Nothing reads the second-attack flag [A2]. A held button does nothing more: an attack is requested only by a press
(**believed**: no other routine requests an attack for the player's knife) [A3].

## 3. An attack

### 3.1 The attack entries (hand states 1 and 2)

When the hand state becomes 1 or 2 (`WS` 2), the entry of that attack runs [E1, E1b]:

1. The knife's current **hit type**, **power** and **impulse** are set from the attack's values (1.2): the hit
   type; the power for the difficulty, chosen as `WF` 6.2 chooses a shot's (for the player in single play the value
   for `g_game_difficulty`, otherwise the first value of the key); the impulse.
2. If the knife is not busy: the attack's **start** list (`anim_shoot1_start` or `anim_shoot2_start`) is played
   (one draw), **without** mixing, with the knife as receiver; the knife's **swing mark** is set; busy is set.
   If it is busy, nothing more happens.

The entries of states 3, 7 and 8 do nothing for the knife; 0, 4, 5 and 6 are `WS` 6's [E1].

### 3.2 The end handler

The knife's end handler gets the state recorded when the motion was played (`WS` 3.2) [E2, E2b]:

| Recorded state | Then |
|---|---|
| 0 idle, 4 showing | idle is requested (`WS` 6) |
| 5 hiding | hidden is requested (`WS` 6) |
| 1 or 2, the swing mark set | the swing mark is cleared; the **end** list is played (one draw), with mixing, with the knife as receiver: `anim_shoot1_end` when the knife's hand state is now 1, otherwise `anim_shoot2_end`; then, if the knife has a holder, the **strike** (section 4) |
| 1 or 2, the swing mark clear | idle is requested |
| 3, 7, 8 | nothing |

Busy stays set through the end motion; the idle entry clears it (`WS` 6). Of the knife's own routines only an
attack's start sets busy, and the idle and hidden entries clear it; leaving the holder clears it too (`WS` 2)
[E3]. Showing and hiding do not set it (`WS` 6).

### 3.3 The sequence

So an attack runs, from the hand state's change (all times by the end reports of `WS` 3.2) [E1b, E2, D2]:

1. the start motion plays: `shoot1_start` 317 ms, `shoot2_start` 500 ms;
2. at its end report the end motion starts and the strike is made at once;
3. at the end motion's report (`shoot1_end` 667 ms, `shoot2_end` 484 ms) idle is requested; when it comes back the
   knife idles and is no longer busy.

Both attacks take 984 ms of motion; the first strikes 317 ms after its start, the second 500 ms after. While busy
a `wpn_fire` press is not taken (section 2), so attacks do not overlap.

A `wpn_zoom` press while busy still requests the second attack [A1, E1, E1b, E2], and its entry still sets the second attack's hit
type, power and impulse (3.1 step 1) without playing anything. During the start motion of either attack this
makes the strike that follows the second attack's: with `anim_shoot2_end` and the second attack's values. During
the end motion it changes only the hand state (to 2) and the values; idle follows as before.

A `wpn_fire` or `wpn_zoom` press during showing (not busy) starts the attack at once [A1, E1b, E3, X3]; its start motion replaces the
showing motion and its end report (`WS` 3.2), so the knife goes from the attack to idle directly.

Putting the knife away during an attack: the hand state becomes 6 at once and hiding is requested (`WS` 2) [X3, E2]. When
the hiding entry runs, it stops the attack as `WS` 6 says (the trigger is cleared and the holder told that firing
stopped) and the hide motion replaces the attack's motion and end report, so no strike follows. If the start
motion's end report comes before the hiding entry runs, the end handler finds the swing mark set and the hand state
6: it plays `anim_shoot2_end` and strikes with the current values (3.1).

## 4. The strike

### 4.1 Origin and direction

The strike's origin and direction are the holder's, given as for a shot (`WF` 6.1): for the player, the position
and direction of its own camera manager [S1]. They are taken at the strike, not at the press. A knife without a
holder makes no strike (the end motion still plays).

### 4.2 What it does

In this order [S2, S2b, S2c]:

1. While the knife's magazine holds fewer than 2 rounds, one copy of the strike's round (4.3) is added; then the
   magazine's count is set to the number of rounds it holds. (The knife never spends rounds: its count is 2 after
   its first strike if it was below.)
2. The **hit flag** is decided by the test a shot uses (`BI` 5.1, with the holder): in single play it is always set.
3. The strike sound (1.1) starts at the origin: one of its sounds, chosen by a draw (S19).
4. One bullet is made (`BF` 1), with:

| Bullet value | Value |
|---|---|
| origin, direction | 4.1's (the direction made a unit vector, `BF` 1.2; no dispersion) |
| speed, start speed | the shot parameter `bullet_speed` |
| power | the knife's current power (3.1) × 1 (the round's `k_hit`) |
| impulse | the knife's current impulse (3.1) × 1 (the round's `k_impulse`) |
| greatest distance | the shot parameter `fire_distance` × 1 (the round's `k_dist`) |
| hit type | the knife's current hit type (3.1) |
| holder's and weapon's ids | the holder's and the knife's |
| from the round (4.3) | piercing factor 1, armour piercing 0, air resistance 0, mark size the knife's `wm_size`, material `objects\knife`; no tracer, may not ricochet, not explosive |
| hit flag | step 2's |
| aimed | never |

Nothing else is done [S3]: the holder is not told of a shot (no shot camera effect, `WF` 4.1 step 2), no
dispersion grows, no shell, flame, smoke, shot effect or shot light is made (`SE`), the knife's condition does not
change and it cannot misfire; the shot period (`rpm`) plays no part. Each strike makes exactly one bullet.

### 4.3 The strike's round

The round the strike hands over (and adds to the magazine) has [S2b]: `k_dist`, `k_disp`, `k_hit`, `k_impulse`,
the piercing factor (`k_pierce`) and `impair` 1; armour piercing 0; air resistance 0; `buck_shot` 1; mark size the
knife's `wm_size` (1.1); material `objects\knife`; the tracer, ricochet and explosive flags clear. It is made anew
for each strike from these constants, not from an ammunition section.

## 5. The strike's bullet

What follows is `BF`'s and `BI`'s rules applied to the knife's values [X1, X1b, X1c]:

- **Reach.** The first step of the bullet is at most the greatest distance: `bullet_speed` × 0.033 s = 33 m is
  more than 1.4 m, so the bullet tests 1.4 m along the direction in its first step and ends then (`BF` 3.1, 3.5).
  Its holder is skipped (flown distance below 3 m, `BF` 4.1). Living stalkers and the player pass the pre-test
  as `BF` 4.4 and 4.5 say (for the player the knife's `hit_probability_gd_novice`, 0.20 in the data).
- **No piercing or ricochet.** With piercing factor 1, *P* = factor 0 × *r* (`BI` 2.2), and no material has factor 0
  above 1 (the largest is 1); so at the first contact whose factor 0 is not 1 the bullet stops (`BI` 2.6), and it
  never ricochets (may not ricochet, `BI` 2.3).
- **Power.** In the first step the speed is the start speed, so *r* = 1: the hit's power is the knife's current power
  and the contact's impulse is the knife's current impulse (`BI` 2.2, 2.6).
- **Effects.** Marks, sounds and particle effects come from the material pairs of `objects\knife` (`BI` 4); the pair
  exists with every material [D3]. The bullet is not explosive (no `BI` 4.7 effect) and, its hit type not being 8,
  requests no whine (`BF` 4.6).
- **Hit.** With the hit flag set, an object contact sends the hit event of `BI` 5 with type 3 (`wound`) for the first
  attack and 9 (`wound_2`) for the second; the player treats type 9 as 3 from `player-hits` 4.2 on.

Data [D3]: the pair `objects\knife` / `creatures\human` has two marks (`wm\wm_knife_horiz_blood1`,
`wm\wm_knife_horiz_blood`), two sounds (`monsters\flesh\flesh_attack_hit_0`, `monsters\flesh\flesh_attack_hit_1`)
and one particle effect (`hit_fx\hit_knife_flesh_00`).

## 6. Example

[X2, D1, D2, D3] The player at `gd_novice` (difficulty 0) holds the knife in idle and presses `wpn_fire`: the trigger is set and
attack 1 is requested. When it comes back at time *t*: hit type 3, power 2.40 (the fourth value), impulse 120;
`shoot1_start` plays without mixing, busy is set. At the first client update after *t* + 317 ms: `shoot1_end`
plays with mixing, the strike sound `weapons\knife_1` starts at the camera position, and a bullet of speed
1000 m/s, greatest distance 1.4 m, power 2.40 and impulse 120 leaves along the view direction. A stalker whose
`creatures\human` bone it reaches 1 m away stops it; at the next hand-over the stalker gets a hit of type 3, power
2.40, impulse 120. At the first client update after the second report (667 ms later) idle is requested; when it
comes back the knife idles and takes presses again. At `gd_master`, and for a character holding the knife, the
power is 1.80.

Pressing `wpn_zoom` instead plays `shoot2_start` (500 ms), then `shoot2_end` (484 ms) with a strike of type 9;
pressing it during `shoot1_start` turns that attack's strike into a type-9 strike with `shoot2_end`.

## 7. Unestablished and believed

- That no routine other than a press requests an attack for the player's knife (believed; section 2) [A3].
- [U1] The knife has a routine that starts a picked motion of its `anim_idle` list directly on the first-person model
  (mixing, no end report, only while that model is active); what calls it is **unestablished** (the magazine kinds
  have a like routine with their idle and aiming idle lists).
- When event 19 comes back (`WS`); the client update's frequency (`WS`).
- The power for a `g_game_difficulty` outside 0 … 3 (`WF` 6.2).
- The origin and direction a character gives (CH-20).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (`wpn_knife`, `wpn_knife_hud`, the class of every single-player section),
  the first-person model `weapons\knife\wpn_knife_hud` and its motions (definitions' flags and stored speeds, key
  counts, decoded after `skeletal-motions.md`), `gamemtl.xr` (the materials' factor 0 and the pairs of
  `objects\knife`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information): the knife's construction, loading and reading of its shot
  parameters, the hit type names, its action handling and the shared weapon action handling, its hand-state switch
  and attack entries, its end handler, the strike and the bullet it makes, the strike's round, the holder's origin
  and direction, the hit flag test, the hud sound loading and playing. Constants read from the binary; the motion
  delays computed by `WS` 3.2's rule. No execution or debugging; the game was not run.
- The checks in `checks/knife/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/` and
  `checks/bullet-impacts/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The end handler's table omits recorded state 6 (hidden): like 3, 7 and 8, it does nothing.
- Put away during an attack's end motion: when that motion's end report comes after the put-away but before the
  hiding entry runs, the swing mark is clear and idle is requested after the hiding request; what follows (the
  idle entry after hiding, with the knife no longer the item in the hands) is not described.
- The knife's current impulse is not a value of its own: the attack entries write it into the shot parameter
  `hit_impulse` itself, so a later reading of the shot parameters (1.2) resets it to `hit_impulse`, and whatever
  else reads the knife's shot `hit_impulse` sees the last attack's impulse.
- Starting the strike sound first stops any of its sounds still playing; when a flag of the knife's first-person
  part is set (**believed**: the first-person view) the sound is played relative to the listener at zero offset
  instead of at the origin (S19).
