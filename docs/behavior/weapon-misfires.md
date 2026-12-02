# Weapon wear and misfires

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the wear and misfires of a
weapon: the condition a weapon loses per shot (`condition_shot_dec`, the ammunition's `impair`), the chance of a
misfire (`misfire_probability`, `misfire_condition_k`), the misfire test, the misfire state (7), the jam it leaves
and what clears it. It is WP-10 of `docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives
WP-10: `condition_shot_dec` (weapon), `impair`, `misfire_condition_k`, `misfire_probability` (weapon).

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): hand states, requests and event 19 (2), the end handler (4.6),
  creation and loading (2).
- `docs/behavior/weapon-firing.md` (`WF`): firing kinds (1), pulling and releasing the trigger and the empty
  handling and click (2.3, 2.4), the weapon update and its per-state steps (3.2), the empty state (3.4), the trace
  (4.2), the counter *n* (2.1) and `preffered_fire_mode` (5.1, 5.2).
- `docs/behavior/weapon-reloading.md` (`WR`): `wpn_reload` and the reload attempt (3), filling (4.2), adding
  rounds (6).
- `docs/behavior/original-determinism.md`: the shared random generator (2.2).
- `docs/behavior/player-hits.md`: the local-server test (6).
- `docs/formats/sav.md` (`sav`): the Weapon state and Weapon update (7.4).
- `docs/behavior/hud-scope.md`: HUD 8 (messages, among them `gun_jammed`); `docs/formats/ltx-config.md`: reading
  keys.

Conventions:

- The **player**, **the weapon**, **hand state**, **request**, **busy** and **client update** are as in `WS`;
  the **trace**, the **empty handling**, the **empty click** and the **firing kinds** as in `WF`. The **firing
  kinds** are the 16 weapon class ids other than `WP_KNIFE`; the knife makes no trace (WP-20), so nothing here
  applies to it.
- The weapon's **condition** is a number 0 … 1: the item condition the Weapon update writes as
  `q8(condition, 0, 1)` (`sav` 7.4) [W2]. How it is set at creation and by hits on the item is not part of this
  spec.
- **f32(*x*)**: the 32-bit float nearest to *x*.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run.
  Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/weapon-misfires/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Keys

When a weapon is loaded, every firing kind reads from its section [K1, K1b]:

| Key | Reading | When absent |
|---|---|---|
| `misfire_probability` | float | error of reading the configuration (`ltx-config`) |
| `misfire_condition_k` | float | 1.0 |
| `condition_shot_dec` | float | error of reading the configuration |

Each round of the magazine carries its ammunition section's `impair` (a float, read when the round's description
is read, `WF` 4.2 step 1; a missing key is an error of reading the configuration) [K1c].

## 2. Wear per shot

In every trace (`WF` 4.2 step 3), before the dispersion is computed, the condition *c* falls [W1, W1b]:

*c* ← *c* − *wear* · `impair`

with `impair` the fired round's (the last round of the magazine), computed on the x87 unit and stored as a
32-bit float; then *c* below 0 becomes 0 and *c* above 1 becomes 1.

The **wear** of a shot is the weapon's `condition_shot_dec`, except when the weapon has fire modes (`WF` 5.1),
`preffered_fire_mode` is not −1 and the current fire mode, read as an unsigned number (so −1 is the largest), is
above `preffered_fire_mode`: then it is `condition_shot_dec` × *n*, the counter of shots since the last fire entry
(`WF` 2.1; it already counts this shot) [W1c, W1d]. No single-player weapon section has `preffered_fire_mode`, so
for every single-player weapon the wear is `condition_shot_dec` [W1e].

So every trace costs one shot's wear, whatever its `buck_shot`: the double-barrel's second fire, which makes two
traces (`WF` 7), costs two. The wear applies to every holder, not only the player.

## 3. The misfire

### 3.1 The chance

The **misfire chance** *P* for the weapon's condition *c* (after this shot's wear) [P1, P1b]:

1. If *c* > f32(0.95): *P* = 0.
2. Otherwise *P* = `misfire_condition_k` · (1 − *c*)³ + `misfire_probability`, computed on the x87 unit (the
   cube by a general power function) and stored as a 32-bit float; if *P* < 0 then *P* = 0; if *P* > f32(0.99)
   then *P* = f32(0.99).

### 3.2 The test

The **misfire test** is the last step of every trace (`WF` 4.2 step 8, after the round is removed); the trace
does nothing with its outcome [P2, P2d]:

1. The test is made only when the game runs its own local server with at least one client connected, which a
   single-player game always does; during the playback of a recorded demo another state of the level decides
   instead (the same test as `player-hits` 6) [P2, P2c]. Otherwise there is no misfire.
2. One value *k* (0 … 32767) is drawn from the shared generator (`original-determinism` 2.2) and
   *r* = f32(*k* · f32(1/32767)), in single precision: 0 … 1, both ends included [P2, P2b, D3c].
3. The chance *P* is computed (3.1). If *P* > *r* there is a **misfire**; otherwise nothing more.
4. A misfire: the trigger is released (`WF` 2.4, with all its steps for the weapon's kind), the weapon becomes
   **jammed**, and misfire (7) is requested [P2, P2e].

Since *P* ≤ f32(0.99) < 1 and *r* can be 0, a draw of 0 misfires whenever *P* > 0, and no draw misfires when
*P* = 0 (a condition above 0.95).

The release comes before the request: for the automatic-capable kind it stops firing and, with an emptied
magazine and the player as holder, runs `WF` 2.4 step 3 (its reload step) before misfire (7) is requested; for the
pistol and single-shot kinds a release while their timer is above 0 does nothing (`WF` 2.4 step 1), which is so
right after a shot (**believed**: the timer has just been raised by the period, `WF` 3.2). The shot loop then ends
because the trigger is no longer held and the owed shot was cleared (`WF` 3.2).

## 4. The misfire state (7)

**Entry** (when event 19 brings 7, every firing kind) [E1, E1b, E1c]: if the holder is the player (the level's
current entity and the player's character), the HUD message `gun_jammed` is added (HUD 8 of `hud-scope`: its
layout and display time `ttl` come from `ui_custom_msgs.xml`). Nothing else: no motion, no sound, busy unchanged.

**Step** (in the client update while the hand state is 7 and no request is pending, `WF` 3.2) [E2, E2b, E2c, E2d]:

1. the empty click (`WF` 2.3: the hud section's `snd_empty` starts at the fire point);
2. idle (0) is requested;
3. the weapon becomes jammed;
4. the weapon's playing sounds are moved to its fire point (as `WF` 3.2's last step).

So the step runs once (its idle request is then pending), and the idle entry (`WS` 4.1) follows when the event
comes back. A motion recorded in state 7 has no end step (`WS` 4.6) [E2e]. The update has no step for empty (8)
[E2].

So a misfire, seen by the player: the shot is fired and its round spent; the HUD shows `gun_jammed`; then the
empty click plays and the weapon goes to idle, jammed.
**Disputed in review:** this holds only when nothing else is requested after misfire (7) in the same update. The
fire state's step (`WF` 3.2) goes on after the shot loop in that update: if *τ* ≤ 0 after the misfiring shot
(several shots in one frame), it runs the empty handling when the magazine is empty and then firing ends
(`WF` 3.3), which requests idle (0) after misfire (7). The misfire entry then runs (the `gun_jammed` message),
but the next state is already idle, so the misfire step does not run and no empty click plays; the idle entry
follows; the weapon stays jammed.

## 5. The jam

### 5.1 What it does

While jammed [J2b, J2c, J2d, J4, J4b]:

- a pull of the trigger is `WF` 2.3 step 1: unless the hand state is reload (3) or misfire (7), the empty
  handling runs (in idle the empty click; in another hand state empty (8) is requested unless 8 or reload is
  already the next state), and nothing is fired. The entry of empty (8) then runs the reload attempt (`WF` 3.4);
- `wpn_reload` acts even when the magazine is full (`WR` 3.1), and the reload attempt reloads a jammed weapon
  whose magazine is not empty even without a box of rounds (`WR` 3.2 step 4);
- two readiness tests answer "not ready": one requires the weapon not jammed, rounds in the magazine and the hand
  state idle, fire or second fire (0, 1, 2); the other (a condition of the characters' action planning) requires
  not jammed, rounds in the magazine and the hand state not reload (3). What uses the first is **unestablished**
  (**believed**: characters' weapon use, CH-20).

### 5.2 What clears it

The jam is cleared only by [J1, J1b, J1c, J1d, J2]:

- the start of filling at the end of a reload (`WR` 4.2 step 1), whether or not rounds are then added; so a
  reload of a jammed weapon with no box clears the jam and changes nothing else (`WR` 4.2);
- the start of adding rounds in a cartridge-by-cartridge reload (`WR` 6, adding rounds); a jammed weapon whose
  magazine is full only plays close and stays jammed (`WR` 6);
- a reset of the weapon that also clears the busy flag, the installed-addons byte and the zoom byte; what makes
  that reset happen is **unestablished**.

A new weapon object is not jammed [J1c]. Nothing else sets the jam than the misfire test (3.2) and the misfire
step (4) [J1].

### 5.3 Saving

The jam is not saved, not in the Weapon state nor in the Weapon update (`sav` 7.4) [J3]. A loaded weapon is
therefore not jammed, unless its record's weapon-state byte is 7: then it comes online with hand and next state 7
and no entry (`WS` 2), so at its first update the misfire step (4) runs and jams it again (without the
`gun_jammed` message) [J3b].

## 6. Data

The 66 single-player weapon sections all have `misfire_probability` and `condition_shot_dec` [D1]:

- `misfire_probability`: 0.003 in 40 sections, 0.005 in 22, 0.0001 in 3 (`wpn_binoc`, `wpn_gauss`, `wpn_rpg7`),
  0 in `wpn_knife` [D1b].
- `misfire_condition_k`: 0.05 in 55 sections; absent (so 1.0) in 11: `wpn_abakan`, `wpn_abakan_m1`,
  `wpn_abakan_m2`, `wpn_beretta`, `wpn_binoc`, `wpn_hpsa`, `wpn_knife`, `wpn_rg-6`, `wpn_rg6_m1`, `wpn_rpg7`,
  `wpn_toz34` [D1c].
- `condition_shot_dec`: from 0.00001 (`wpn_gauss`, `wpn_rg6_m1`) to 0.0017 (`wpn_toz34`); `wpn_knife` 0 [D1d].

| Section | `misfire_probability` | `misfire_condition_k` | `condition_shot_dec` |
|---|---|---|---|
| `wpn_ak74` | 0.003 | 0.05 | 0.0001 |
| `wpn_pm` | 0.003 | 0.05 | 0.0003 |
| `wpn_svd` | 0.005 | 0.05 | 0.0002 |
| `wpn_abakan` | 0.005 | (1.0) | 0.0001 |
| `wpn_toz34` | 0.005 | (1.0) | 0.0017 |
| `wpn_gauss` | 0.0001 | 0.05 | 0.00001 |
| `wpn_rpg7` | 0.0001 | (1.0) | 0.00003 |

[D1e]

The 24 ammunition types the weapons name all have `impair` [D2]: 1 for `ammo_5.45x39_fmj`, `ammo_5.56x45_ss190`,
`ammo_9x18_fmj`, `ammo_9x19_fmj`, `ammo_11.43x23_fmj`, `ammo_12x70_buck`, `ammo_7.62x54_7h1`, `ammo_m209`,
`ammo_vog-25`, `ammo_vog-25p`; 1.02 `ammo_5.45x39_ap`; 1.05 `ammo_5.56x45_ap`, `ammo_7.62x54_ap`, `ammo_9x39_ap`;
1.15 `ammo_11.43x23_hydro`, `ammo_9x19_pbp`, `ammo_12x76_zhekan`, `ammo_og-7b`; 1.2 `ammo_12x76_dart`; 1.25
`ammo_7.62x54_7h14`, `ammo_9x39_sp5`; 1.5 `ammo_9x18_pmm`; 0.7 `ammo_9x39_pab9`, `ammo_gauss`.

## 7. Example

`wpn_ak74` with `ammo_5.45x39_fmj` (`impair` 1): each shot lowers the condition by 0.0001, so about 1000 shots take
it from 1.0 to 0.9 [D3b]. Until the condition falls to 0.95 the misfire chance is 0. At 0.95 it is
0.05 · 0.05³ + 0.003 = 0.00300625; at 0.5, 0.05 · 0.125 + 0.003 = 0.00925 (about one misfire in 108 shots); at 0,
0.053 [D3]. `wpn_abakan` (no `misfire_condition_k`, so 1.0) at 0.5: 1.0 · 0.125 + 0.005 = 0.13 [D3]. `wpn_pm` with
`ammo_9x18_pmm` (`impair` 1.5) loses 0.0003 · 1.5 = 0.00045 per shot [D3b].

An automatic `wpn_ak74` that misfires on its 12th round of a burst: the round is spent; the trigger is released
(firing stops), the weapon is jammed and misfire (7) requested; when the event comes back the player sees
`gun_jammed`; at the next update the empty click plays and idle is requested. Pulling the trigger in idle now only
clicks; `wpn_reload` reloads (with a box: the magazine is topped up; without one: only the jam is cleared), and the
jam is cleared when the reload's filling starts.

## 8. Unestablished and believed

- What makes the reset of 5.2 (third item) happen (unestablished).
- Who uses the first readiness test of 5.1 (unestablished; believed characters' weapon use, CH-20).
- The exact bits of the chance (3.1) and the wear (2): computed on the x87 unit and stored as 32-bit floats; per
  operation f32 rounding holds if the unit runs at 24-bit precision, as the core library sets it at start-up
  (`particle-appearance-actions.md`); that this mode holds on the thread that fires is believed.
- That right after a shot a pistol's or single-shot weapon's release does nothing because its timer is above 0
  (believed, 3.2).
- What the demo-playback branch of the local-server test decides (not specified; never in single play).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections: `misfire_probability`,
  `misfire_condition_k`, `condition_shot_dec`, `preffered_fire_mode`, `ammo_class`; the ammunition sections'
  `impair`); `config\ui\ui_custom_msgs.xml`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the weapon's loading of the keys, the round's and
  the ammunition item's reading of `impair`, the trace's wear step and the wear per shot, the misfire chance and
  test (its constants read from the binary), the random draw, the state switch's misfire entry and the HUD message,
  the update's misfire step, every access to the jammed state (construction, reset, reload filling, adding rounds,
  the reload action and attempt, the trigger pull, readiness tests), the Weapon update writer. No execution or
  debugging; the game was not run.
- The checks in `checks/weapon-misfires/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/` and
  `checks/weapon-firing/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- A misfire on the shot that empties the magazine of an automatic-capable weapon held by the player: the
  release's reload step (`WF` 2.4 step 3) may request reload (3) before misfire (7); which entries then run, whether
  the reload completes (and so clears the jam) and what the player sees are not worked out.
- The double-barrel's second fire makes two traces, each with its own misfire test; what follows when the first
  trace misfires (the second trace and its test still run) is not worked out.
