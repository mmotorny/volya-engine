# Weapon launchers

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the weapons that launch
grenades and rockets, as held by the player: the launcher-capable rifles' grenade launcher (`wpn_func` switching to
grenade mode and back, what grenade mode changes, loading and firing launcher ammunition: `grenade_class`,
`launch_speed`, `grenade_vel`, `grenade_bone`, and the launcher motions), the RPG-7's rocket (`rocket_class`) and the
RG-6's grenades. It covers everything up to the moment the launched object is handed its start; the object's flight
and explosion are WP-13's. It is WP-12 of `docs/behavior/weapons-scope.md` (section 3) and owns the names section 5
gives WP-12.

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): kinds (1), hand states, requests and event 19 (2), motion lists,
  playing a motion with mixing, its delay and end report (3), the busy flag, the entries and the end handler (4),
  the launcher-capable rifle's idle choice (5.4), the RPG-7's rocket bone (7).
- `docs/behavior/weapon-firing.md` (`WF`): pulling and releasing the trigger (2.3, 2.4), the fire entries (3.1), the
  weapon update and the shot loop (3.2), the empty state (3.4), the shot (4), the holder's shot origin and direction
  (6.1), the firing kinds (1).
- `docs/behavior/weapon-reloading.md` (`WR`): ammunition types and the round description (1), boxes (2), the
  reload action and the attempt to reload (3), filling and returning rounds (4), `wpn_next` (5), adding rounds (6).
- `docs/behavior/weapon-zoom.md` (`WZ`): the zoom actions (2), the zoom factor and its setup (3.1), the scope picture
  (5), the aim offset and its prefixes (6).
- `docs/behavior/active-slot.md` (`AS`): how a press or release reaches the item in the hands (4.1).
- `docs/behavior/physics-world.md`: gravity 19.62 m/s² (1.2). `docs/behavior/particle-collision.md`: the engine's
  ray query and its mask (3.1).
- `docs/formats/sav.md` (`sav`): the weapons' saved parts (7.4 and the static weapon parts).
- `docs/formats/ltx-config.md`: reading keys (a missing key read without a default is a reading error).

Conventions:

- The **player**, **the weapon**, its **hud section**, **first-person model**, **hand state**, **request**, **busy**,
  **mixing**, **end report** and **client update** are as in `WS`. A **rifle** is a launcher-capable rifle (class ids
  `WP_AK74`, `WP_GROZA`, `WS` 1).
- A rifle's launcher is **fitted** when its `grenade_launcher_status` is 1 (permanent), or 2 (attachable) with a
  launcher attached (PS-15). With status 0 it never is.
- **Fire points** (WP-9 owns their keys): the **first fire point** is `fire_point`; the **second fire point** is
  `fire_point2`, or `fire_point` when the section has no `fire_point2`; both are the hud section's in the first-person
  view, otherwise the weapon section's, placed with the model each frame. The **fire direction** is the model's
  forward axis [F1c].
- A **launch object** is an object made to be launched: a fake grenade (class id `G_FAKE`) or the RPG-7's rocket
  (`G_RPG7`). A rifle, the RPG-7 and the RG-6 each keep an ordered list of **loaded objects** [K1]. What a launch
  object does on its own (its placement while loaded, its flight, its explosion) is WP-13's.
- **Single play** is game type 1; **local** and **the server side** are the game's object flag and network role (both
  **believed** always true for the player's weapons in single play, as in `throwing-hands`).
- Owners of related behaviour: the shot's sounds S19 (`snd_shoot_grenade`, `snd_reload_grenade`, `snd_switch` are
  read here and played as stated), the muzzle effects WP-9 (`grenade_flame_particles`), recoil WP-5, launched objects
  WP-13, addons PS-15, the weapon's saved state PS-14, the weapon panel HUD 5.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/weapon-launchers/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. The rifles and their data

The 21 rifle sections [K1b]: `grenade_launcher_status` 1 in `wpn_abakan_m2`, `wpn_fn2000`, `wpn_fn2000_arena`,
`wpn_groza`, `wpn_groza_arena`, `wpn_groza_m1`; 2 in `wpn_ak74`, `wpn_ak74_arena`, `wpn_ak74_m1`, `wpn_lr300`,
`wpn_lr300_m1`, `wpn_sig550`, `wpn_sig_m2`; 0 in `wpn_abakan`, `wpn_abakan_m1`, `wpn_g36`, `wpn_g36_arena`, `wpn_l85`,
`wpn_l85_m1`, `wpn_l85_m2`, `wpn_sig_m1`. All 21 behave alike [K1]; with status 0 the launcher is never fitted and
the rifle behaves as a magazine weapon (but for `wpn_func`, 2.2), yet it still reads every key below.
**Disputed in review:** not only `wpn_func` differs: a status-0 rifle also writes and reads the mode and the kept
count in its saved part (section 7), and its test of which ammunition it uses covers the `grenade_class` types as well
(2.4).

A rifle keeps two **sets**, each made of an ammunition type list, a current type number, a shown name, a round
description and a magazine (`WR` 1): the **active set**, which everything of `WF` and `WR` uses, and the **kept
set**. In **normal mode** the active set is the rifle's own; in **grenade mode** it is the grenade set. A new rifle
is in normal mode, its kept magazine is empty and its kept type number is 0 [K1d].

### 1.1 Reading

When the rifle reads its section, after the magazine weapon's reading [R1, R1b, R1c, R1d]:

1. `launch_speed` (float, required) becomes the **launch speed**; the sounds `snd_shoot_grenade`,
   `snd_reload_grenade`, `snd_switch` and the effect name `grenade_flame_particles` are read. A rifle whose hud
   section's data is missing is an assertion failure.
2. From the hud section, as motion lists (`WS` 3.1, each required and not empty): `anim_idle_g`, `anim_reload_g`,
   `anim_shoot_g`, `anim_switch_grenade_on`, `anim_switch_grenade_off`, `anim_draw_g`, `anim_holster_g`,
   `anim_idle_gl`, `anim_reload_gl`, `anim_draw_gl`, `anim_holster_gl`, `anim_shoot_gl`; and, when `zoom_enabled` is
   true, `anim_idle_g_aim` and `anim_idle_gl_aim`.
3. With `grenade_launcher_status` 1, `grenade_vel` of the weapon section (float, required) becomes the launch speed.
4. The hud section's `grenade_bone` (required) names the first-person model's **grenade bone**.
5. `grenade_class` (required) is read as a comma-separated list, items trimmed, into the kept set's type list; the
   kept shown name becomes the `inv_name_short` value of its first type; the rifle's `ammo_mag_size` is remembered as
   the **rifle magazine size**.

**Launch speed with an attachable launcher** [R2, R2b]: whenever the addon state is set up (`WZ` 3.1: when the
section is read, when the rifle comes online, when event 22 changes its addons), a rifle with status 2 and a launcher
attached takes `grenade_vel` of its `grenade_launcher_name` section as the launch speed; attaching a launcher addon
(PS-15) sets it to the addon's `grenade_vel` (read by the addon from its own section), then the setup runs.

**Data** [R3, R4, R5]: every rifle has `zoom_enabled` true, `launch_speed` 0 and `grenade_class`; `grenade_class` is
`ammo_vog-25, ammo_vog-25p` in 9 rifles and `ammo_m209` in 12; the status-1 rifles have `grenade_vel` 76; the status-2
rifles name `wpn_addon_grenade_launcher` (`wpn_ak74`, `wpn_ak74_arena`, `wpn_ak74_m1`; `grenade_vel` 76) or
`wpn_addon_grenade_launcher_m203` (`wpn_lr300`, `wpn_lr300_m1`, `wpn_sig550`, `wpn_sig_m2`; `grenade_vel` 71). So
every rifle with a launcher fitted launches at 76, except the M203 rifles at 71. The 21 rifles use eight hud sections
(`wpn_abakan_hud`, `wpn_ak74_hud`, `wpn_fn2000_hud`, `wpn_g36_hud`, `wpn_groza_hud`, `wpn_l85_hud`, `wpn_lr300_hud`,
`wpn_sig550_hud`); each has all fourteen keys, each naming one motion, and a `grenade_bone` (`wpn_ak74_hud` and
`wpn_abakan_hud` `wpn_grenade`, `wpn_groza_hud` `grenade_0`, the others `grenade`) [R3c].

## 2. Grenade mode

### 2.1 `wpn_func`

The rifle hands each action to the magazine weapon's handling first (`WZ` 2, `WR` 3.1, `WF` 2.2). An action that
handling does not take is then taken by the rifle when it is `wpn_func` (37) or `wpn_zoom` (33): a press requests
hand state **9** (switching); a release does nothing [S1]. The busy flag is not tested. `wpn_zoom` is taken by the
zoom handling whenever `zoom_enabled` is true, which holds for every rifle, so only `wpn_func` (default key V)
switches in the shipped game [S1b].

### 2.2 The switch

When event 19 brings state 9, the **switch** is tried [S2, S3]. It succeeds only when the hand state is idle (0),
hidden (6), misfire (7) or empty (8), the rifle is not busy and its launcher is fitted. Then:

1. the busy flag is set;
2. the sets are **exchanged** (2.3);
3. `snd_switch` starts at the first fire point (S19);
4. the **switch motion** is played: the `anim_switch_grenade_on` list when the rifle is now in grenade mode, else the
   `anim_switch_grenade_off` list; without mixing, with the rifle as receiver; its end report carries state 9 [S3b];
5. a cached count of the inventory's rounds for the rifle is marked stale (**believed**: the total the weapon panel
   shows, HUD 5) [S4c].

If the switch succeeds, the hand state becomes 9 (no entry runs for it) and the grenade bone is updated (2.5). If it
fails, idle (0) is requested instead and the hand state is left as it was [S2].

When the switch motion's end report comes (`WS` 3.2), the end handler requests idle (0) [S2c]; the idle entry then
clears busy and plays the new mode's idle (section 3). In hand state 9 the weapon update has no step (as for 2 and 6, `WF` 3.2) [S2c].

So `wpn_func` pressed in any other hand state or while the rifle is busy (reloading, showing, firing) still requests
state 9; the switch then fails and idle is requested, and the idle entry replaces the running motion's end report (`WS` 3.2): a reload in
progress is cut off without filling the magazine (`WR` 4.1). Pressed without a launcher fitted, it requests idle the
same way.

### 2.3 Exchanging the sets

The exchange [S4, S4b]:

1. The mode flips.
2. The magazine size becomes 1 in grenade mode, the rifle magazine size in normal mode.
3. The two sets' type lists, current type numbers, shown names and round descriptions are exchanged.
4. The magazines are exchanged: the active magazine's rounds are taken from its end, one by one, into a temporary
   list; the kept magazine's rounds are taken from its end into the active magazine; the temporary list's rounds are
   taken from its end into the kept magazine. So the magazine being put aside keeps its order, and the magazine
   being restored comes back in reverse order (each round trip reverses the rifle's magazine; the round fired is the
   last one, `WF` 4.2).
5. The magazine count becomes the active magazine's number of rounds.
6. With `zoom_enabled` true and a first-person model, the aim offset is read again with the prefix of `WZ` 6.

Everything that reads the weapon's magazine, types, shown name or round description (`WF`, `WR`, the weapon panel)
therefore sees the grenade set in grenade mode: in grenade mode `wpn_reload`, the empty state and `wpn_next` load
grenades of the `grenade_class` types into a magazine of size 1 (`WR` 3 – 5), and the pull fires the grenade
(section 4).

### 2.4 Other effects of grenade mode

- **Zoom** [Z1, Z1b]: with a launcher fitted and in grenade mode the zoom factor is the sight factor (`WZ` 3.1), and
  the rifle counts as having no scope picture (so none is drawn and the first-person model stays drawn, `WZ` 5). For
  every rifle of the data with a launcher fitted the sight factor in grenade mode is 50 (field of view 37.5 while
  zoomed), whether a scope is fitted or not (no section has `ironsight_zoom_factor`; the fitted rifles without a scope
  have `scope_zoom_factor` 50). The aim offset prefix is `WZ` 6's.
- **Leaving the holder** (dropped) [H1]: after the common steps (`WS` 2), busy is cleared; in grenade mode the hand
  state is also set to idle (0) at once, without an entry.
- **Detaching the launcher** (status 2, PS-15) in grenade mode [A1]: the active (grenade) magazine's rounds are
  returned to the inventory (`WR` 4.3, new boxes allowed), then the sets are exchanged back to normal mode (2.3; no
  switch motion, sound or busy flag); then the common detaching.
- **Which ammunition the rifle uses**: the test whether an ammunition section is one the weapon uses covers both
  sets' type lists [V1c].

### 2.5 The grenade bone

After every hand-state switch of a rifle (the common switch of `WS` 2, also for state 9), the first-person model's
grenade bone (with the bones below it) is shown when the magazine count is not 0 or the new state is reload (3),
and hidden otherwise; when the rifle comes online it is shown when the magazine count is not 0 [S2, S2b, L6]. This is
done only while the rifle's holder is the level's current view object. The count is the active magazine's, in either
mode.

## 3. Motions

A rifle without a launcher fitted plays the magazine weapon's lists for every state (`WS` 5.4). With a launcher
fitted [M1, M2, M3, M4, M5]:

| State | Normal mode | Grenade mode | Mixing |
|---|---|---|---|
| showing (`WS` 4.3) | `anim_draw_gl` | `anim_draw_g` | no |
| hiding (`WS` 4.4) | `anim_holster_gl` | `anim_holster_gl` | yes |
| idle, not zoomed (`WS` 4.1; after the sprint step of `WS` 5.4) | `anim_idle_gl` | `anim_idle_g` | normal yes, grenade no |
| idle, zoomed | `anim_idle_gl_aim` | `anim_idle_g_aim` | normal yes, grenade no |
| reload | `anim_reload_gl` (the reload entry of `WS` 4.2) | `anim_reload_g` (4.1) | normal yes, grenade no |
| shot | `anim_shoot_gl` | none (4.2) | yes |

Idle plays with no receiver (`WS` 4.1); the others report to the rifle. The shoot motion is chosen only by the
normal-mode shot, so `anim_shoot_g` is never played; `anim_holster_g` is read but never played [M6, M6b].

The data's launcher motions (one per list; ms, `WS` 3.2) [R5]:

| Hud section | switch on | switch off | show (grenade mode) | reload (grenade mode) | show (normal) | hide | reload (normal) |
|---|---|---|---|---|---|---|---|
| `wpn_abakan_hud` | `grenade_on` 1034 | `grenade_off` 1034 | `grenade_draw` 700 | `grenade_reload` 2201 | `draw_w_gl` 1201 | `holster_w_gl` 367 | `reload_w_gl` 2022 |
| `wpn_ak74_hud` | `switch_grenade` 689 | `switch_grenade_off` 689 | `draw_grenade_mode` 600 | `reload_grenade` 1868 | `draw_w_gl` 700 | `holster_w_gl` 367 | `reload_w_gl` 1784 |
| `wpn_fn2000_hud` | `switch_on` 1334 | `switch_off` 1668 | `draw_g` 334 | `reload_g` 1334 | `draw` 334 | `holster` 334 | `reload` 2335 |
| `wpn_g36_hud` | `switch_on` 500 | `switch_off` 667 | `switch_on` 500 | `reload_grenade` 2501 | `draw_w_gl` 1834 | `holster_w_gl` 500 | `reload_w_gl` 3335 |
| `wpn_groza_hud` | `switch_g` 1034 | `switch` 1034 | `draw` 1201 | `reload_g` 2201 | `draw` 1201 | `holster` 367 | `reload` 2022 |
| `wpn_l85_hud` | `switch_gl_on` 334 | `switch_gl_off` 334 | `draw_grenade` 500 | `reload_grenade` 2501 | `draw_with_gl` 334 | `holster_with_gl` 334 | `reload_with_gl` 2335 |
| `wpn_lr300_hud` | `switch_on` 334 | `shoot1_grenade` 334 | `draw_w_gl` 1367 | `reload_grenade` 2501 | `draw_w_gl` 1367 | `holster_w_gl` 367 | `reload_w_gl` 3368 |
| `wpn_sig550_hud` | `switch_on` 500 | `switch_off` 500 | `draw_grenade` 500 | `reload_grenade` 2501 | `draw_w_gl` 1668 | `holster_w_gl` 500 | `reload_w_gl` 2335 |

Every launcher idle and aiming idle loops (no end report) [R3b]. `wpn_abakan_hud` serves `wpn_abakan`,
`wpn_abakan_m1`, `wpn_abakan_m2`; `wpn_ak74_hud` the three AK-74s; `wpn_groza_hud` the three Grozas;
`wpn_sig550_hud` `wpn_sig550`, `wpn_sig_m1`, `wpn_sig_m2` [R5].

## 4. Loading and firing a grenade (rifles)

### 4.1 Loading

**The reload entry** (`WS` 4.2) of a rifle [L1]: in normal mode as the magazine weapon's (the trigger is cleared,
firing stops, `snd_reload`, the reload motion of section 3, busy set). In grenade mode: the fire points are updated,
`snd_reload_grenade` starts at the second fire point (S19), the `anim_reload_g` list plays without mixing with the
rifle as receiver, and busy is set; firing is not stopped. Its end fills the magazine (`WR` 4.2) with grenades of the
active (grenade) types.

**Making the launch object** [L2, L3]: after every filling of a rifle, when the rifle is in grenade mode, its
magazine count is not 0 and it has no loaded object, an object of the `fake_grenade_name` section of the current
type is made. Making a launch object of a section, for any of the three weapons: only on the server side of the game,
an object of that section is created with the weapon as its parent and handed to the game's object creation
(**believed**: it comes online a short time later, as other created items do).

**Attaching it** [L4, L5]: when the weapon receives event 1 (taking an object) naming a launch object, the object
records the weapon's root holder, becomes the weapon's child and is added at the end of the weapon's loaded objects
(**believed**: the game sends event 1 when the created object comes online with the weapon as parent).

**Coming online** [L6]: a rifle coming online, after the common steps and the grenade bone (2.5), clears busy and
rebuilds the kept set's round description from its kept type; outside single play a rifle in normal mode with a
launcher fitted and no loaded object is first given a grenade in its kept magazine. Then, with no loaded object, an
object is made (as above) for the last round of whichever magazine holds the grenades: the active one in grenade
mode (when not empty), the kept one in normal mode (when not empty); its section is that round's
`fake_grenade_name`.
**Disputed in review:** outside single play that branch does more than give a grenade: it adds a round of the kept
round description to the kept magazine and at once makes an object of that round's `fake_grenade_name`; since that
object is not yet loaded, the step after it then makes a second object for the kept magazine's last round.

The data's grenades name their objects [R4b]: `ammo_vog-25` `wpn_fake_missile`, `ammo_vog-25p` `wpn_fake_missile1`,
`ammo_m209` `wpn_fake_missile2` (each `G_FAKE`). Since the object is made only when none is loaded, a reload that
replaces a loaded grenade by one of another type (`wpn_next`, `WR` 5) keeps the object made for the first type: the
grenade launched is then of the first type's section [L2].

### 4.2 Firing

A pull in grenade mode is `WF` 2.3 with the grenade magazine: with no grenade loaded, the empty handling (the empty
click in idle); otherwise the trigger is held and fire (1) is requested.

**The launch** [F1]: whenever a rifle in grenade mode requests fire (1) while its hand state is idle (0) and it has a
loaded object, the launch is made at once, at the request (before the fire state is entered):

1. **Point and direction** [F1b]: the second fire point and the fire direction; then, when the rifle has a holder,
   the holder's shot origin and direction (`WF` 6.1: for the player, the camera's); then, in single play, the point is
   set back to the rifle's second fire point. So the player's grenade leaves from the rifle's second fire point along
   the camera's direction *d*.
2. **Placement** [F3]: forward row *d*; second row *u* = (0, *d*z, −*d*y) / √(*d*y² + *d*z²) when |*d*x| < |*d*y|,
   else (−*d*z, 0, *d*x) / √(*d*x² + *d*z²); first row *u* × *d*; position the point.
3. **Aiming** [F2, F2b, F2c, F2d]: when the rifle is zoomed (`WZ` 1) and its holder is the player (class id
   `O_ACTOR`), the holder and the rifle are disabled, a ray query (`particle-collision` 3.1) is cast from the point
   along *d* with length 300 and mask 2 (the level's static mesh only), and both are enabled again. On a hit at
   distance *t*, with the target (*x*, *y*, *z*) = *d* · *t*, launch speed *v* and gravity *g* = 19.62
   (`physics-world` 1.2): *h* = √(*x*² + *z*²), *D* = 1 − (2 *y* *v*² + *h*² *g*) · *g* / *v*⁴. When *D* ≥ 0, the
   direction becomes (*x*, *k* *h*, *z*) made a unit vector, with *k* = (1 − √*D*) · *v*² / (*h* · *g*), the tangent of
   the flatter of the two elevations that reach the target. When *D* < 0, or nothing is hit, or the rifle is not
   zoomed, *d* stays.
4. **Velocity** [F3b]: the direction made a unit vector × the launch speed.
5. **Handing over** [F3b]: the last loaded object gets the placement (step 2, so its forward row is *d* before
   aiming), the velocity and an angular velocity of zero, and the holder's object id (**believed**: as the one who
   fired it, WP-13, WP-16); it is kept as launched.
6. A local rifle on the server side sends event 47 naming the object. When it comes back, the object is removed from
   the rifle's lists, its launch flag is set and it stops being the rifle's child [L4, L5]; what it then does is
   WP-13's. (Event 3 releases a loaded object the same way with the launch flag clear.)

For example a VOG-25 aimed at level ground 50 m ahead at *v* = 76 leaves 4.889° above the horizontal [F2e].

**The fire state in grenade mode** [F4, F4b]: the fire entry is the automatic-capable kind's (`WF` 3.1). In each
weapon update in fire (1) with rounds in the magazine (`WF` 3.2), instead of the shot loop:

1. *τ* ← *τ* − *dt* (afterwards the weapon update's own step of `WF` 3.2 still follows: while *τ* > 0 it falls by
   *dt* again).
2. While *τ* ≤ 0, the magazine holds rounds and the trigger is held or a shot is owed: *n* ← *n* + 1, *τ* ← *τ* + *T*,
   and the **grenade shot**: `snd_shoot_grenade` starts at the second fire point (S19), the holder is told of the shot
   (for the player the shot camera effect, WP-5), and the `grenade_flame_particles` effect starts at the second fire
   point (WP-9). No shoot motion plays (section 3); no trace is made (no bullet, no wear, no misfire test, WP-10); the
   owed shot is not cleared. A local rifle then removes the round: the count falls by 1, and at 0 the magazine-empty
   step of `WF` 3.2 runs (empty (8) is requested from fire).
3. The playing sounds are moved (S19). If *n* = *q*, the trigger is released as by `wpn_fire`'s release (`WF` 2.4).

So one press launches one grenade and empties the grenade magazine; the empty state (`WF` 3.4) then zooms out and
tries to reload a grenade (`WR` 3.3), and with *q* = 1 the release's reload step (`WF` 2.4 step 3) does the same. The
grenade itself left at the request; the fire state only spends the round, plays the sound and the effect.

## 5. The RPG-7

`wpn_rpg7` (`WP_RPG7`) is a magazine weapon (`WS` 7) of the single-shot kind (`WF` 1) with one type, `ammo_og-7b`,
and a magazine of 1. When it reads its section, after the magazine weapon's reading [P1]: `launch_speed` (the launch
speed), `max_zoom_factor` (`WZ` 3.1), `grenade_bone` of the weapon section (the world model's rocket bone) and of
the hud section (the first-person model's), and `rocket_class` (the launch object's section). The bones' showing is
`WS` 7.

**Loading** [P1b]: when the RPG-7 comes online (after its rocket bone update) and after every filling, a rocket of
`rocket_class` is made (4.1) when the magazine count is not 0 and no object is loaded. Returning rounds (`WR` 4.3)
leaves a loaded rocket in place [R5b].

**Firing** [P2]: its fire entry (`WF` 3.1) also launches: when the hand state is fire (1) and an object is loaded,
the point and direction are the first fire point and the fire direction, then the holder's (for the player, the
camera's position and direction; no single-play reset); the placement is built as in 4.2 step 2; there is no aiming
correction; the velocity is the unit direction × the launch speed; the last loaded object is handed the placement,
the velocity, a zero angular velocity and the holder's id; on the server side (no local test) event 47 is sent. The
shot and trace then run as `WF` 7 says.

Data [R4b]: `launch_speed` 5, `rocket_class` `wpn_rpg7_missile` (`G_RPG7`), `grenade_bone` `grenade` (weapon) and
`grenade_0` (`wpn_rpg7_hud`) [R3c].

## 6. The RG-6

`wpn_rg-6` and `wpn_rg6_m1` (`WP_RG6`) are shotguns (`WS` 1) with cartridge-by-cartridge reload (`WR` 6) and a
magazine of 6. The RG-6 reads `launch_speed` before the shotgun's reading [G1]. It holds one loaded object per round
(**believed** in steady play; the counts are kept separately):

- **Adding rounds** (`WR` 6) makes one object per round added, of the current type's `fake_grenade_name` [G4].
- **Coming online** with rounds and no object loaded makes one object per round in the magazine, all of the **first
  listed** type's `fake_grenade_name`, whatever the rounds' types [G3].
- Returning rounds removes no object [G4].

**The pull** (`WF` 2.3) [G2]: only in idle (0) with an object loaded; otherwise nothing at all. Then the common pull
runs, and the launch follows at once, whatever the pull did: point and direction as the RPG-7's (first fire point and
direction, then the holder's), the placement of 4.2 step 2, the aiming of 4.2 step 3 (zoomed, held by the player),
the velocity, the hand-over to the last loaded object and event 47 on the server side; then that object is taken off
the loaded list at once. So with an object loaded and an empty magazine (for example after its rounds were returned)
a pull plays the empty click and still launches. The event's release then finds the object only among the launched
(**believed**: it is released as for the others).

Data [R4b]: `launch_speed` 76; `wpn_rg-6` uses `ammo_vog-25, ammo_vog-25p`, `wpn_rg6_m1` `ammo_m209`.

## 7. Saved and network state

**Saved game** (`sav`, static weapon parts) [V1]: after the magazine weapon's part, a rifle writes its mode and the
number of rounds in its kept magazine. On load, after the magazine weapon's part: if the saved mode differs from the
rifle's, the switch of 2.2 is tried (with its conditions, motion and sound); then the kept magazine is filled with
rounds of the kept set's type list at the kept type number until it holds the saved count. In grenade mode the kept
magazine is the rifle's own, so the saved count is then the rifle rounds. How this combines with the magazine
weapon's restore of the active magazine is PS-14's.

**Network update** [V1b]: the rifle's update carries its mode first; the import switches (2.2) when it differs
(**believed** not applied in single play, `WF` 5.2).

## 8. Example

An AK-74 (`wpn_ak74`, `wpn_ak74_hud`) with a GP-25 attached, idle in normal mode, a VOG-25 box in the backpack:

1. `wpn_func`: state 9 requested. When it comes back: busy, the sets exchanged (magazine size 1, types `ammo_vog-25`,
   `ammo_vog-25p`, count 0), `snd_switch`, `switch_grenade` (689 ms, no mixing); the grenade bone hidden. After 689
   ms: idle requested; the idle entry clears busy and plays `idle_grenade`.
2. `wpn_reload`: 0 < 1, a VOG-25 box exists: busy, reload. The entry plays `snd_reload_grenade` and `reload_grenade`
   (1868 ms); the bone shows (state 3). At its end one grenade is taken (the box, `box_size` 1, is emptied and
   dropped, `WR` 2), and `wpn_fake_missile` is made; when it comes online it is attached.
3. `wpn_fire`: the trigger is held and fire requested; the grenade is handed its start at once: from the second fire
   point along the camera direction (or, zoomed at a wall within 300 m, along the flatter ballistic path), at 76 m/s.
   In the next update the fire state plays `snd_shoot_grenade` and the flame and spends the round; empty is
   requested; the empty entry zooms out and, with no grenade left, requests idle with the empty click.
4. `wpn_func` again (idle, not busy): `switch_grenade_off` (689 ms); the rifle's rounds come back in reverse order.

## 9. Unestablished and believed

- When events 1, 19 and 47 come back (believed within the next frames, `AS`), and that event 1 arrives when a
  created launch object comes online with the weapon as parent (believed).
- That the player's weapons are local and on the server side in single play (believed).
- What the reset cached count is for (believed: the weapon panel's total, HUD 5).
- That the holder's id handed to the launched object is the one credited with its explosion (believed; WP-13,
  WP-16).
- That the RG-6's launched object is released by event 47 as the others are (believed), and that it holds one
  object per round in steady play (believed).
- How the saved grenade mode and kept count combine with the magazine weapon's saved part on load, and when the
  saved part is applied relative to coming online (PS-14).
- Everything the launched object does after the hand-over (WP-13).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the 21 rifle sections' `grenade_launcher_status`, `grenade_launcher_name`,
  `grenade_class`, `launch_speed`, `grenade_vel`, `zoom_enabled`, `scope_status`, `scope_zoom_factor`, `ammo_class`;
  the two launcher addons' `grenade_vel`; `wpn_rpg7`'s and the RG-6s' launcher keys; the launcher ammunition's
  `fake_grenade_name`; the launch objects' and the player's class ids; every section for `launch_speed`,
  `grenade_vel`, `grenade_bone`, `rocket_class`), the eight rifle hud sections' launcher keys and `grenade_bone`, and
  their first-person models' motion definitions, decoded after `skeletal-motions.md`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information): the rifles', the RPG-7's and the RG-6's section reading, the
  rifle's action handling, hand-state switch, switch, set exchange, end handler, motion choices, reload entry,
  filling, fire step and grenade shot, the launch at the request and its aiming solution, coming online, leaving the
  holder, addon attach and detach, saved and network state; the launch-object list handling (making, attaching,
  launching, releasing, events 1, 3, 47); the RPG-7's fire entry, filling and coming online; the RG-6's pull, coming
  online and adding rounds; the fire point update and its keys; the zoom factor and scope-picture tests. Constants
  read from the binary. No execution or debugging; the game was not run.
- The checks in `checks/weapon-launchers/` reproduce every fact (`checks.py`; the data through
  `checks/weapon-states/data.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Where the launcher sounds play after they start: each update in which the rifle moves its playing sounds, it moves
  `snd_shoot_grenade`, `snd_reload_grenade` and `snd_switch` to the first fire point, so the two started at the
  second fire point (4.1, 4.2) follow the first fire point from the next update on; 4.2 step 3 says only "moved".
- What becomes of a weapon's loaded launch objects when the weapon is dropped, goes offline or is destroyed is not
  stated.
