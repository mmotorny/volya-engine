# Weapon recoil

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the recoil of a weapon held
by the player: the camera's kick at each shot and its relaxation, from the keys `cam_dispersion`,
`cam_dispersion_inc`, `cam_dispertion_frac`, `cam_max_angle`, `cam_max_angle_horz`, `cam_step_angle_horz`,
`cam_relax_speed`, `cam_relax_speed_ai` and the silencer's `cam_dispersion_k`. It is WP-5 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-5.

Builds on (not repeated):

- `docs/behavior/weapon-firing.md` (cited as `WF`): firing kinds (1), the release of the trigger and "firing
  stops" (2.4), the shot loop and the counter *n* (2.1, 3.2), the shot (4.1), fire modes (5), the origin and
  direction of a shot (6.1), shot parameters and the silencer case (6.3).
- `docs/behavior/weapon-states.md` (`WS`): hand states, the entries that stop firing (4), the hidden state (4.5).
- `docs/behavior/view-projection.md` (`VP`): camera managers and how they apply their camera effects (1), the
  player's cameras and which manager draws the frame (3.1).
- `docs/behavior/script-api-effects-and-weather.md` (`ES`): the player's manager's list of camera effects, numbers,
  adding and removing (6.2, 6.3).
- `docs/behavior/world-coordinates.md` (`WC`): yaw, pitch and the direction they give (2).
- `docs/behavior/player-movement.md` (`PM`): the first-person camera's yaw and pitch and their limits (8.1).
- `docs/behavior/script-api-engine-services.md`: the frame time `f_time_delta` (3.3).
- `docs/behavior/original-determinism.md`: the random draw's formula (2.2).
- `docs/behavior/active-slot.md` (`AS`): how a press or release reaches the inventory (4.1).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **player**, **the weapon**, **hand state**, **firing kinds**, the **shot**, the **counter** *n* and the
  **current fire mode** are as in `WF`; a **firearm** is a weapon of one of the 16 firing kinds (every weapon class
  id but `WP_KNIFE`).
- The **player's manager** is the player's own camera manager (`WF` 6.1, `VP` 3.1). **Yaw** and **pitch** are the
  first-person camera's (`WC` 2, `PM` 8.1: positive pitch looks down).
- **dt**: the frame time `f_time_delta`, in seconds [R1c].
- **f32(*x*)**: the 32-bit float nearest to *x*. Angles below are in radians unless degrees are named.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe` and the game data); the game was
  not run. Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/weapon-recoil/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. Keys

### 1.1 Reading

When a weapon is loaded, its section is read (every weapon class id, the knife included) [K1, K1b]:

| Key | Unit | Reading | When absent |
|---|---|---|---|
| `cam_max_angle` | degrees | × f32(π/180) | error of reading the configuration (`ltx-config`) |
| `cam_relax_speed` | degrees per second | × f32(π/180) | error of reading the configuration |
| `cam_relax_speed_ai` | degrees per second | × f32(π/180) | the converted `cam_relax_speed` |
| `cam_max_angle_horz` | degrees | × f32(π/180) | error of reading the configuration |
| `cam_step_angle_horz` | degrees | × f32(π/180) | error of reading the configuration |
| `cam_dispertion_frac` | a number | as read | f32(0.7) |

With the shot parameters, each time they are read (`WF` 6.3: at loading and whenever the addon state is applied),
every firing kind first reads [K2, K2b]:

| Key | Unit | Reading | When absent |
|---|---|---|---|
| `cam_dispersion` | degrees | × f32(π/180) | error of reading the configuration |
| `cam_dispersion_inc` | degrees | × f32(π/180) | 0 |

In the silencer case (`WF` 6.3), after that reading both `cam_dispersion` and `cam_dispersion_inc` are multiplied
by the silencer section's `cam_dispersion_k`, which is 1 when absent and otherwise kept within 0 … 1 [K3]. Outside
the silencer case they keep the values just read.

`cam_relax_speed_ai` is never used by the player's recoil; characters' own shot effect uses it (section 8) [X1].

### 1.2 Data

All 66 single-player weapon sections (`weapons-scope` 1.1) have `cam_dispersion`, `cam_max_angle`,
`cam_relax_speed`, `cam_max_angle_horz` and `cam_step_angle_horz`; `cam_dispersion_inc` and `cam_dispertion_frac`
are in 60 of them, absent from `wpn_binoc`, `wpn_gauss`, `wpn_knife`, `wpn_rg-6`, `wpn_rg6_m1` and `wpn_rpg7`;
`cam_relax_speed_ai` is only in `wpn_svu` (120.75) [K4]. `cam_dispertion_frac` takes the values 0.4 (`wpn_mp5` and
its variants), 0.75 (`wpn_groza` and its variants), 0.9, 0.95 (`wpn_g36`) and 1.0; every one of the 15 pistol
sections has `cam_dispersion_inc` 0.0 and `cam_dispertion_frac` 1.0 [K4b]. The silencer section
`wpn_addon_silencer` has `cam_dispersion_k` 0.8 [K4d].

| Section | `cam_dispersion` | `cam_dispersion_inc` | `cam_dispertion_frac` | `cam_max_angle` | `cam_max_angle_horz` | `cam_step_angle_horz` | `cam_relax_speed` |
|---|---|---|---|---|---|---|---|
| `wpn_ak74` | 0.15 | 0.3 | 0.9 | 10.0 | 20.0 | 1.1 | 5 |
| `wpn_pm` | 0.4 | 0.0 | 1.0 | 20.0 | 5.0 | 1.0 | 8 |
| `wpn_svd` | 2.0 | 0.5 | 1.0 | 15.0 | 3.0 | 0.25 | 4.5 |
| `wpn_spas12` | 5.0 | 0.5 | 1.0 | 12.0 | 30.0 | 6.0 | 8.0 |
| `wpn_desert_eagle` | 6.0 | 0.0 | 1.0 | 90.0 | 10.0 | 1.5 | 6.0 |
| `wpn_bm16` | 4.0 | 4.0 | 1.0 | 8.0 | 20.0 | 2.5 | 7.0 |
| `wpn_rpg7` | 6.0 | absent | absent | 8 | 5.0 | 0.5 | 2.0 |
| `wpn_binoc` | 1.5 | absent | absent | 7 | 10.0 | 1.5 | 1.5 |

[K4c]

## 2. The shot effect

The recoil is a camera effect of number 4 in the player's manager (`ES` 6), the **shot effect**. It holds
[E1c]:

- five values fixed when it is made: *M* = |`cam_max_angle`|, *R* = |`cam_relax_speed`|,
  *f* = |`cam_dispertion_frac`|, *Mh* = `cam_max_angle_horz`, *Sh* = `cam_step_angle_horz` (as converted, 1.1) of
  the weapon whose shot made it;
- the vertical and horizontal **offsets** *v* and *h* (made with *v* = f32(−10⁻⁷), *h* = 0);
- the vertical and horizontal **deltas** *dv* and *dh* (made 0);
- the **active** flag, the **delta** flag and the **mode** flag (made clear);
- its own random **generator state** (made 1) and a **seed mark** (made 0).

It is valid as long as it exists: its life is 100,000 and its processing (section 5) never lowers it [E1d]. It
leaves the manager only when removed (section 7; the mounted guns also remove it, section 8). While inactive, its processing does nothing.

**Draws.** A draw from the shot effect sets *s* ← (*s* · 214,013 + 2,531,011) mod 2³² on its own generator state
*s* and returns (*s* ≫ 16) AND 32,767: the formula of the shared generator (`original-determinism` 2.2), on a
separate state [S1d]. Its state is set only when the effect is made and when it is seeded (section 3), and only
the kick (section 4) draws from it [S1e].

## 3. A shot

At each shot of a weapon held by the player (`WF` 4.1 step 2; also the grenade launcher's shot in grenade mode,
WP-12), in this order [E1, E1b, E2, E2b, E2c, E2d]:

1. The player's manager is searched for a shot effect of number 4. If there is none, one is made with the values of
   the firing weapon (section 2) and added to the manager. The search sees only effects already in the manager's
   list; an added effect enters it at the end of the update in which it was added (`ES` 6.2) [E1e].
2. For a firearm: if the mode flag is set, the deltas are **moved into the camera** (section 6). Then the mode flag
   is set when the weapon's current fire mode is 1 and cleared otherwise (only automatic-capable weapons have other
   modes, `WF` 1, 5).
3. If the seed mark is 0, the generator state and the seed mark both become the player's **shot seed** (section 9).
4. The **kick** (section 4) with the angle *a* = *n* × `cam_dispersion_inc` + `cam_dispersion` (the weapon's
   current values, 1.1; *n* the counter, which already counts this shot, `WF` 3.2; computed in 32-bit floats).
5. For a firearm whose current fire mode is not 1: the active flag is cleared and the deltas are moved into the
   camera (section 6).

So in fire mode 1 (every pistol, single-shot, double-barrel, shotgun, RPG-7 and SVD-kind weapon, and an
automatic-capable weapon switched to single fire) the effect stays active and turns the view temporarily
(section 5); in any other mode (bursts and automatic fire) each kick turns the camera itself at once and the
effect stays inactive, so its offsets keep growing from shot to shot until firing stops (section 7).

A weapon whose shot made the effect leaves its five values in it; a later shot of another weapon uses that
weapon's `cam_dispersion` and `cam_dispersion_inc` but the effect's five values, until the effect is removed
(section 7).

Several shots in one update (`WF` 3.2) made before the effect is in the list each make a new effect; **believed**
(from `ES` 6.2, adding replaces an effect of the same number) that the last one made remains.

## 4. The kick

With the angle *a* (section 3), in 32-bit floats, each operation rounded [S1, S1b, S1c]:

1. *v*₀ = *v*, *h*₀ = *h*.
2. Draw *r*₁; *u*₁ = *r*₁ × f32(2/32,767) − 1 (so −1 … 1). *v* ← ((1 − *f*) × *u*₁ + *f*) × *a* + *v*. The kick
   is thus between (2*f* − 1) × *a* and *a*, upward for *f* ≥ 0.5.
3. *v* is kept within −*M* … *M* (a value below −*M* becomes −*M*, above *M* becomes *M*).
4. If |*v* − *M*| < f32(10⁻⁷): draw *r*₂; *v* ← (*r*₂ × *c* + f32(0.9)) × *v*, so a factor 0.9 … 1.1 [M1g];
   *c* is the 32-bit float of bits 0x36CCCE6A (about 0.2/32,767). <!-- spec-lint: constant -->
5. Draw *r*₃; *h* ← (*v* / *M*) × *Sh* × (*r*₃ × f32(2/32,767) − 1) + *h*, then kept within −*Mh* … *Mh*.
6. *dv* = *v* − *v*₀, *dh* = *h* − *h*₀; the active flag and the delta flag are set.

Every kick makes three draws, or four at the upper vertical limit *M*. Positive *v* turns the view up and positive
*h* to the left (section 5).

## 5. Each camera update

The player's manager applies its camera effects each update (`VP` 1 step 3); the shot effect gets the manager's
direction *d* = (*x*, *y*, *z*) [P1]. While the effect is active [P1b, P1c]:

1. From *d*: the heading *H* = −atan(*x*/*z*) when *z* ≥ 0 and π − atan(*x*/*z*) when *z* < 0; when |*z*| < 10⁻⁷:
   −π/2 for *x* > 0, π/2 otherwise; when |*x*| and |*z*| are both below 10⁻⁷: 0. The elevation
   *E* = atan(*y* / √(*x*² + *z*²)); when that root is below 10⁻⁷ (or |*x*|, |*z*| both are): π/2 for *y* > 0,
   −π/2 for *y* ≤ 0 (or 0 when |*y*| < 10⁻⁷ as well). (Constants 10⁻⁷ as f32.)
2. With the mode flag set: if the delta flag is set, *d* becomes dir(*H* + *dh*, *E* + *dv*); otherwise *d* is left
   as it is. With the mode flag clear: *d* becomes dir(*H* + *h*, *E* + *v*). Here
   dir(α, β) = (−sin α · cos β, sin β, cos α · cos β).
3. The **relaxation** (below).

The effect is always kept (its processing reports success). Since *H* and *E* are −yaw and −pitch of the direction
(`WC` 2), the view direction becomes that of yaw − *dh*, pitch − *dv* (or yaw − *h*, pitch − *v*): the view is
turned up by *dv* and to the left by *dh* [P1e]. Only the direction changes (**believed**: the effect touches no
other value of the manager). With the mode flag set and the delta flag clear the view is the camera's own. After a
firearm's shot an active effect always has the mode flag set (section 3 steps 2 and 5), so the mode-flag-clear case
arises only from the mounted guns' use (**believed**, WP-19).

The player's manager draws the first-person view, and its direction is the direction of the player's shots (`VP`
3.1, `WF` 6.1) [P1f]: while the kick lasts, later shots leave along the turned view. With an orbiting camera
active the frame is drawn from the level's manager, so the effect is not seen there (`VP` 3.1); section 10 says
what it changes then.

**Relaxation** (only while active) [R1, R1b]:

1. *t* = |*v*| / *R*; *kh* = |*h*| / *t*, or 0 when |*t*| < 10⁻⁷. *td* = |*dv*| / *R*; *kdh* = |*dh*| / *td*, or 0
   when |*td*| < 10⁻⁷ (rates such that *h* reaches 0 together with *v*, and *dh* together with *dv*).
   **Disputed in review:** *t* and *td* are not divisions by *R*: the reciprocal 1/*R* is first rounded to a 32-bit
   float, then *t* = |*v*| × f32(1/*R*) and *td* = |*dv*| × f32(1/*R*) (each stored as a 32-bit float); *kh* and
   *kdh* are divisions by the stored *t* and *td* as written.
2. *h* moves toward 0 by *dt* × *kh* (added when *h* < 0, subtracted otherwise; it may pass 0).
3. With the delta flag: *dh* likewise by *dt* × *kdh*.
4. *v* moves toward 0 by *dt* × *R* (added when *v* < 0, subtracted otherwise); if it passes 0 to the other sign
   (not when it lands on exactly 0), the active flag is cleared.
5. With the delta flag: *dv* likewise by *dt* × *R*; if it passes 0, the delta flag is cleared.
6. If the active flag is now clear: *v* = *h* = 0, the seed mark is 0 and the delta flag is cleared. If the delta
   flag is clear: *dv* = *dh* = 0.

The values are 32-bit floats; *t*, *kh*, *td* and *kdh* are computed on the x87 unit and stored as 32-bit floats.

## 6. Moving the deltas into the camera

Moving the deltas changes the player's **first-person camera** (`actor_firsteye_cam`), whichever camera is active
[T1, T1b]:

1. If its pitch is limited (`lim_pitch` not 0, 0), the pitch is first brought within the limits: 2π is added while
   it is below the lower limit, then subtracted while it is above the upper one.
2. pitch ← pitch − *dv*; yaw ← yaw − *dh*.
3. If yaw is limited (`lim_yaw` not 0, 0), yaw is kept within `lim_yaw`; if pitch is limited, pitch within
   `lim_pitch`.

The deltas themselves are left as they are. With `[actor_firsteye_cam]`'s `lim_pitch` −1.5, 1.5 and `lim_yaw` 0, 0
(`PM` 8.1), yaw is not limited and pitch is kept within −1.5 … 1.5. So the camera turns up by *dv* and to the left
by *dh*, and keeps that turn.

## 7. Firing stops; the weapon is hidden

- **Firing stops** (the holder told of it: `WF` 2.4, and the entries that stop firing, `WS` 4): if the shot effect
  exists and is inactive, it is reset: *v* = *h* = 0, seed mark 0 (the active flag stays clear). An active effect
  is left as it is [F1].
- **Hidden** (6) (`WS` 4.5): if the shot effect exists, is active and its mode flag is set, its deltas are moved
  into the camera; then the manager's first effect of number 4 already in its list is removed and deleted (`ES`
  6.3) [F1b, F1c].

The shot effect is found or changed only by these two steps, the shot (section 3) and the look angles of section
10, and by the two mounted gun kinds (WP-19) [F1d]. **Believed**: it is not part of a saved game (none of those
steps saves it).

## 8. Other holders and weapons

- **Characters** have a shot effect of their own, which a character sets up from `cam_max_angle`,
  `cam_relax_speed_ai`, `cam_dispertion_frac`, `cam_max_angle_horz` and `cam_step_angle_horz` and kicks by the same
  angle *a*; what it changes is CH-20's [X1].
- **Mounted guns** (WP-19): the two mounted gun kinds read recoil keys of their own sections, use the same kind of
  shot effect and remove camera effect number 4 from the player's manager [X1b, F1d].
- **The knife**: no routine of the knife's own tells the holder of a shot; **believed**: its strike makes no kick
  (WP-20) [X2].
- **Binoculars**: their `wpn_fire` is the zoom action (`WF` 1), so they never kick.

No step of sections 3 – 7 depends on aiming, crouching or the player's movement.

## 9. The shot seed

The player holds a **shot seed** (32 bits). Every `wpn_fire` (32) press or release that reaches the inventory of the
player (`AS` 4.1) sets it, before the item in the hands gets the action, to the level's network client's
asynchronous server time [D1]. The player's action event (24), when the level gets one for `wpn_fire`, sets it from
the event or, when the event carries 0, from the same time [D1b]. That time's value in single play is
**unestablished** (**believed**: a clock in milliseconds); a reimplementation may use any value that differs from
press to press.

A shot effect takes the seed when its seed mark is 0 (section 3 step 3): at its first shot, and at the first shot
after a relaxation ended (section 5 step 6) or a reset (section 7). A seed of 0 leaves the mark 0, so the next shot
takes the seed again.

## 10. The player's look angles in an orbiting camera

Each player update takes look angles from the active camera: a yaw value (the camera's yaw, negated) and its pitch
(`PM`). When the item in the hands is a firearm whose current fire mode is 1 and the active camera is not the
first-person one, the shot effect's deltas are applied to them: the yaw value gets −*dh* and the pitch −*dv*
added (with no shot effect, nothing is added) [B1, B1b]. A second path of the player update adds the same amounts
in every camera; when that path is taken is **unestablished** [B1c]. **Believed**: these are the angles the
third-person body turns toward (`PM`, CH); what the player sees of it is **unestablished**.

## 11. Worked examples

- `wpn_ak74`, first shot of a burst (*n* = 1): *a* = 0.15 + 1 × 0.3 = 0.45°; with *f* = 0.9 the vertical kick is
  0.36° … 0.45° [M1]; the horizontal change at most (0.45 / 10) × 1.1 = 0.0495° either way [M1e]. The 10th shot of
  a burst: *a* = 3.15°, kick 2.52° … 3.15° [M1b].
- `wpn_ak74` in automatic fire: the effect is inactive after each kick and the camera itself turns up by each
  kick; the offset *v* reaches *M* = 10° at the 8th shot with the largest kicks and at the 9th with the smallest
  [M1c]. From then on each kick brings *v* to *M* and then to 0.9 … 1.1 times *M* (section 4 steps 3, 4), so the
  camera's vertical turn per shot is that change, between −2° and +2°, and can be downward. Releasing the trigger
  resets the offsets; the turn of the camera stays.
- `wpn_pm`: *n* is 1 at every shot and `cam_dispertion_frac` 1, so every kick is exactly 0.4° upward; the view then
  returns at 8°/s, within 0.05 s [M1d]. A second shot inside those 0.05 s first moves the part of the kick not yet
  returned into the camera. With a silencer the kick is 0.32° (× 0.8) **Disputed in review:** `wpn_pm` has
  `silencer_status` 0, so it is never in the silencer case and always kicks 0.4°; `wpn_usp` (`silencer_status` 2, so in the
  silencer case when its silencer is attached) kicks 0.48° with it [M1f].

## 12. Unestablished and believed

- The value of the network client's asynchronous server time in single play (section 9; believed a clock in
  milliseconds).
- When the second path of the player update that offsets the look angles is taken, and what the player sees of
  the offsets in an orbiting camera (section 10).
- That several effects made in one update leave the last one made (section 3, believed from `ES` 6.2).
- That the effect changes only the manager's direction (section 5, believed).
- That the shot effect is not saved (section 7, believed).
- That the knife's strike makes no kick (section 8, believed; WP-20).
- The exact bits of the relaxation rates (section 5): computed on the x87 unit and stored as 32-bit floats; per
  operation 32-bit rounding holds if the unit runs at 24-bit precision, which is believed for the thread that
  updates the camera.
- Whether every way a weapon leaves the player's hands passes the hidden state, which removes the effect (`WS`).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll` and `bin\XR_3DA.exe`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections' recoil keys, the silencer section
  `wpn_addon_silencer`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the weapon's and the shooting parameters' reading of
  the keys, the silencer factors, the player's handling of a shot, of firing stopping and of the hidden weapon, the
  shot effect's construction, kick, processing and relaxation, the move into the first-person camera, the shot
  seed's setting, the player's look angles, the characters' and mounted guns' use of the keys and of effect number
  4; constants read from the binary. Of `bin\XR_3DA.exe`: its export table, the camera's reading of `lim_yaw` and
  `lim_pitch`, the camera manager's search, adding, removing and application of effects and the camera effects'
  validity test (instruction listings). No execution or debugging; the game was not run.
- The checks in `checks/weapon-recoil/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`,
  `checks/weapon-firing/` and the `bin\XR_3DA.exe` listing of `checks/dynamic-lights/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
