# Shot dispersion

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the angle a shot leaves
within: the weapon's part (`fire_dispersion_base`, `fire_dispersion_condition_factor`, the round's `k_disp`, the
silencer's `fire_dispersion_base_k`), the player's part (`disp_base`, `disp_aim`, `disp_vel_factor`,
`disp_accel_factor`, `disp_crouch_factor`, `disp_crouch_no_acc_factor`, and the weapon's `PDM_*` factors), how a
bullet's direction is turned at random within the angle, `dispersion_start`, the weapons' `min_radius` and
`max_radius`, and the value the crosshair's radius follows. It is WP-4 of `docs/behavior/weapons-scope.md`
(section 3) and owns the names section 5 gives WP-4.

Builds on (not repeated):

- `docs/behavior/weapon-firing.md` (cited as `WF`): the shot loop and `dispersion_start` (3.2), the trace (4.2),
  the bullet's direction (6.2), the shot parameters and the silencer case (6.3), the holder.
- `docs/behavior/weapon-states.md` (`WS`): the weapon in the hands, zoomed or not (5.1), the client update.
- `docs/behavior/player-movement.md` (`PM`): the movement state and its flags (3), the run rule (4.1), crouching
  (4.2), the character body and its speed (3.1, 6, 9.1), the display frame time `dt_f` (3.2).
- `docs/behavior/view-projection.md` (`VP`): the projection matrix (1, 2), the zoom progress (3.1).
- `docs/behavior/original-determinism.md` (`OD`): the shared random generator (2.2), the C runtime's `rand` (4).
- `docs/behavior/active-slot.md` (`AS`): the active slot, holders (vehicles, mounted weapons) (4.1).
- `docs/behavior/console-commands.md`: `cl_dynamiccrosshair` (on by default).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- The **player**, **the weapon**, its **holder**, its **magazine**, **round**, **condition** (0 … 1) and
  **silencer case** are as in `WF`. Angles are in radians unless marked in degrees; keys "in degrees" are
  multiplied by π/180 (the single-precision value 0.017453292) when read.
- *θ* is the **dispersion**: the greatest angle, in radians, by which a bullet's direction leaves the shot
  direction.
- Arithmetic is in single precision unless said otherwise.
- Owners of related behaviour: the shot and its bullets WF; recoil WP-5; bullet flight WP-6; a bullet's change of
  direction at a contact WP-7; wear and the condition WP-10; zoom and its inertia WP-11; the crosshair's drawing
  HUD 6; stalkers' aiming CH-20.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run.
  Inferred statements are marked **believed**; what could not be established is marked **unestablished**.
  Bracketed ids are checks in `checks/weapon-dispersion/checks.py` of the dirty workspace (`python3 -I
  checks.py`).

## 1. The dispersion

### 1.1 The sum

The dispersion of a weapon is [W1]

    θ = W + H

where *W* is the **weapon's part** (1.2) and *H* the **holder's term** (1.4, 1.5): a sum, not a product.

### 1.2 The weapon's part

    W = ((1 − c) × fire_dispersion_condition_factor + 1) × B × k

[W1]:

- *c*: the weapon's condition;
- `fire_dispersion_condition_factor`: the weapon section's (read as a float when the weapon is loaded);
- *B*: the shot parameter `fire_dispersion_base` (`WF` 6.3), in degrees, times the silencer's
  `fire_dispersion_base_k` in the silencer case (`WF` 6.3);
- *k*: the weapon's **remembered `k_disp`** (1.3).

So a worn weapon spreads more: with the shipped factor 5, a weapon at condition 0.5 has 3.5 times the base
spread, at condition 0 six times.

Data [W3d, W3e, W3f, W3g]: `fire_dispersion_condition_factor` is 5 in every weapon section but `wpn_knife` (0.0);
`fire_dispersion_base` runs from 0.01 to 1.5 degrees (`wpn_ak74` 0.2, `wpn_lr300` 0.18, `wpn_val` 0.14, `wpn_pm`
0.4, `wpn_svd` 0.03, `wpn_bm16` 0.5, `wpn_toz34` 0.4, `wpn_rpg7` 1.5, `wpn_binoc` 0.1); `k_disp` of the 28
ammunition sections runs from 0.8 (`ammo_12x76_dart`) to 10 (`ammo_12x70_buck`): `ammo_5.45x39_fmj` 3,
`ammo_5.45x39_ap` 2.5, `ammo_9x18_fmj` 3, `ammo_9x39_sp5` 2, `ammo_7.62x54_7h14` 1, the launcher rounds 1;
`wpn_addon_silencer` has `fire_dispersion_base_k` 1.25.

### 1.3 The remembered `k_disp`

Each weapon remembers one `k_disp` value [W2]:

- 1 when the weapon object is created;
- when the weapon comes online with rounds in its magazine (`WS`), the `k_disp` of its current ammunition type;
- each time the dispersion is computed (the trace, 2.1; the crosshair and the zoom inertia, section 3): first, if
  the magazine holds rounds, the `k_disp` of the magazine's last round (the round fired next, `WF` 4.2); with an
  empty magazine the value is kept.

Nothing else changes it [W2]. Each round carries its ammunition section's `k_disp` (`WF` 4.2).

### 1.4 The holder's term

The weapon asks its holder for a term [W1, H1]: the player's is 1.5; a holder that has none adds 0; stalkers have
their own (CH-20). A weapon makes no shot without a holder (`WF` 3.2).

### 1.5 The player's term

Inputs, all of the player:

- **aiming**: the flag of `PM` 4.1 ("aiming down a weapon's sights") [A1b]. It is cleared early in each of the
  player's client updates and set later in the same update when the item in the active slot is a weapon that
  is zoomed (`WS` 5.1, WP-11) [A1].
- **the active weapon**: the item in the active slot (`AS`) when it is a weapon (every weapon class, the knife and
  the binoculars included), else none [H2b]. Its five factors (each 1 when there is no active weapon) are the
  weapon section's `PDM_disp_base` (*Pb*), `PDM_disp_vel_factor` (*Pv*), `PDM_disp_accel_factor` (*Pa*),
  `PDM_disp_crouch` (*Pc*) and `PDM_disp_crouch_no_acc` (*Pn*), each read as a float when the weapon is loaded and
  1 when the key is absent [W3].
- **the zoom progress** *r* of the active weapon (`VP` 3.1; 1.6).
- **crouched**: the movement state's crouch flag (`PM` 4.2; either height) [H4, H4b].
- **runs**: the run rule of `PM` 4.1 applied to the movement state and the aiming flag — (`g_always_run` XOR
  accel) AND NOT (lean-or-aim AND NOT exempt) — without the ability condition [H4c].
- **body speed** *v_b*: the speed of the player's character body that `PM` 3.1 and 9.1 compare with 0.2 m/s
  (the length of the velocity its character physics reports; **believed** the body's velocity after its last
  physics step, `PM` 6); 0 when created [H6, H6b].
- **camera speed** *v_c* (1.7).

The player's section gives (read when the player is loaded; `disp_base` and `disp_aim` in degrees) [H3]: `disp_base`
*Db*, `disp_aim` *Da*, `disp_vel_factor` *Kv*, `disp_accel_factor` *Ka*, `disp_crouch_factor` *Kc* and
`disp_crouch_no_acc_factor` *Kn*.

The term [H2]:

1. If aiming, the active weapon exists and its zoom progress *r* ≥ 1: **H = Da**. Nothing else applies.
2. Otherwise:

       H = Db × Pb
       H = H × (1 + v_c × 0.1 × Kv × Pv)
       H = H × (1 + v_b × 0.1 × Kv × Pv × (1 + Ka × Pa))     when runs
       H = H × (1 + v_b × 0.1 × Kv × Pv)                    when not
       H = H × (1 + Kc × Pc)                                 when crouched
       H = H × (1 + Kn × Pn)                                 when crouched and not runs

   The factor 0.1 is a constant of the program (single precision) [H2]. The multiplications are made in this order;
   within a line, left to right. **Disputed in review:** not left to right in the line for "runs": its product is
   formed as ((1 + *Ka* × *Pa*) × (*v_b* × 0.1)) × *Kv* × *Pv*, then 1 is added and *H* multiplied by the sum.

So the aiming value applies only once the zoom progress has reached 1; before that, aiming only makes the run test
false (unless crouched, jumping, landing or climbing), which drops the acceleration factor.

Data [H3b, W3c]: `[actor]` has `disp_base` 0.8, `disp_aim` 0.04 (degrees), `disp_vel_factor` 2.0,
`disp_accel_factor` 2.0, `disp_crouch_factor` −0.2, `disp_crouch_no_acc_factor` −0.4. `PDM_disp_base` is in 60
weapon sections (1.0 in 55, 1.25 in 2, 6.0 in 2, 4.0 in 1), absent in `wpn_binoc`, `wpn_gauss`, `wpn_knife`,
`wpn_rg-6`, `wpn_rg6_m1`, `wpn_rpg7`; `PDM_disp_vel_factor` and `PDM_disp_accel_factor` are in the same 60 (`wpn_ak74`
1.3 and 1.3, `wpn_pm` 0.7 and 0.7, `wpn_svd` 0.9 and 1.0, `wpn_bm16` 1.1 and 1.1, `wpn_toz34` 2.0 and 2.0).
`PDM_disp_crouch` and `PDM_disp_crouch_no_acc` are in no section, so *Pc* = *Pn* = 1 always. The data's
`PDM_crouch` and `PDM_crouch_no_acc` (1.0 in the same 60 sections) are named nowhere in the program and have no
effect [W3b, W3c]. `wpn_knife` and `wpn_binoc` have `disp_vel_factor` and `disp_crouch_factor` (0.9 and 0.75,
0.1 and 0.75); only the player's load reads these names, so they have no effect [H3, H3b].

### 1.6 The zoom progress

The zoom progress *r* of a weapon (`VP` 3.1) is 0 when the weapon is created. Each time the weapon's first-person
model is placed, *r* rises by `dt_f` / *T* while the player is aiming and falls by `dt_f` / *T* otherwise, and is
kept within 0 … 1; *T* is the hud section's `zoom_rotate_time` when present, else 0.25 s; no section of the data
has `zoom_rotate_time`, so *T* = 0.25 s [A2, A2b]. So the aiming value of 1.5 step 1 applies 0.25 s after the
player starts aiming. When the placement runs is WP-11's and HUD 26's (**believed** once per frame the
first-person model is drawn).

### 1.7 The camera speed

In each client update of the player while it is in no holder (`AS` 4.1), after its camera manager has been
updated [H5, H5b]:

    v_c = |p′ − p| / dt_f,   then p′ ← p

where *p* is the position of the player's first-person camera (`VP` 3.1) and *p′* the remembered one. When the
player is created *v_c* = 0 and *p′* = (0, 0, 1), so the first update yields a large speed (the distance from
(0, 0, 1) to the eye divided by one frame time) [H5]. *p* is **believed** to be the eye position before camera
effects (bobbing, landing; `PM` 9). In a holder the value is not updated.

## 2. Turning a bullet

### 2.1 Where

In each trace (`WF` 4.2), after the weapon's condition has fallen by the shot's wear (step 3), the dispersion θ
is computed once (step 4) and handed to every bullet of the trace (`buck_shot` of them); each bullet turns the
shot direction separately (2.2) [W1b, W1c]. This is the same for every firing class.

### 2.2 The deviation

Given the unit shot direction **d** and θ [R1, R1b, R2]:

1. **The angle** *α*: if θ = 0, *α* = 0 (no draw). Otherwise, with *s* = θ × 0.33333334, repeat:
   *u₁* = *g₁* / 32767 and *u₂* = *g₂* / 32767 with *g₁*, *g₂* two draws (0 … 32767) of the shared generator
   (`OD` 2.2), *e* = −ln *u₁*, until *u₂* ≤ exp(−(*e* − 1)² / 2). Then one draw *q* of the C runtime's `rand`
   (`OD` 4): *α* = 1.2539185 × *e* × *s* when *q* is odd, −1.2539185 × *e* × *s* when even. (*e* is kept in
   single precision; the logarithm, the exponential and the comparison are computed in extended precision, the
   products with *s* and 1.2539185 in single precision.) **Disputed in review:** (a) *u₁* and *u₂* are not
   quotients: each is *g* times 3.0518509 × 10⁻⁵ (the single-precision value of 1/32767), a product on the x87
   unit. (b) "Extended precision" is wrong for the x87 arithmetic: these instructions run under the engine's 24-bit
   precision control word (`docs/behavior/physics-library.md` 7.2), so the x87 multiplications and subtractions
   (*u*, *e* − 1, its square and the scaling by −0.5 and log₂ e inside the exponential) round to a 24-bit
   significand; only the logarithm and 2ˣ instructions themselves are unaffected by it. (c) *e* − 1 is formed from
   the unrounded logarithm and then stored in single precision, not from the stored single-precision *e*. (d) The
   products are formed as (*e* × *s*) × (±1.2539185).
2. **Limit**: *α* is limited to −θ … θ.
3. **The turn**: *φ* = *g₃* × π/32767 (the single-precision value 9.5876727 × 10⁻⁵), *g₃* a further draw of the
   shared generator (also made when θ = 0). Two unit vectors perpendicular to **d**: if |*d.x*| < |*d.y*|,
   **v₁** = (0, *d.z*, −*d.y*) / √(*d.y*² + *d.z*²), else **v₁** = (−*d.z*, 0, *d.x*) / √(*d.x*² + *d.z*²); and
   **v₂** = **v₁** × **d** (cross product, components (*a.y b.z* − *a.z b.y*, *a.z b.x* − *a.x b.z*, *a.x b.y* −
   *a.y b.x*)). Then

       t = tan α
       b = d + t × sin φ × v₁ + t × cos φ × v₂
       bullet direction = b / |b|

   (tan, sin and cos in extended precision, the sums in single precision; the length by a square root of the
   reciprocal of the squared length.) **Disputed in review:** (a) the sums are formed as **d** + (*t* sin *φ*
   **v₁** + *t* cos *φ* **v₂**), per component: the two offsets are added first, then **d**; each offset is
   (*t* × sin *φ*, rounded to single) × the vector's component. (b) The x87 products *t* × sin *φ*, *t* × cos *φ*,
   *g₃* × π/32767 and the square root run under the 24-bit precision control word (`docs/behavior/physics-library.md`
   7.2), rounding to a 24-bit significand; only tan, sin and cos themselves are unaffected by it.

So the bullet leaves at angle |*α*| from **d**, in a direction around **d** chosen uniformly (*φ* covers half a
turn and *α* carries the sign). The draws per bullet are, in order: the pairs (*g₁*, *g₂*) of each try, *q*, then
*g₃*. A *u₁* of 0 makes *e* infinite; it is kept only if *u₂* is 0 too, and then *α* is limited to ±θ.
**Disputed in review:** with *e* infinite the exponential's evaluation yields an undefined (not-a-number) result
under the masked x87 exceptions (`docs/behavior/physics-library.md` 7.2), and the comparison with it counts as
accepted, so a *u₁* of 0 is always kept, whatever *u₂*; *α* is then limited to ±θ.

### 2.3 The distribution

*e* accepted this way is distributed (up to the draws' steps of 1/32767) as the absolute value of a standard normal variable, so before the limit *α*
is normal with mean 0 and standard deviation 1.2539185 / 3 × θ = 0.41797 θ. The limit at θ (2.39 standard
deviations) is reached in 1.67 % of bullets; |*α*| / θ then has mean 0.3312 and root mean square 0.4116 [R3].

The same deviation (with its own angle) is used when a bullet changes direction at a contact (WP-7) [R2c].

## 3. Other uses of the dispersion

- **`dispersion_start`**: its only use is `WF` 3.2 (the burst's first direction) [W2b].
- **The crosshair** [X1, X1b]: in each client update of the player while it is the level's current entity, after
  aiming has been set (1.5), the crosshair is given a value *x*:
  - 0 when the active slot holds no weapon;
  - otherwise θ of the active weapon (computed as in section 1, which also updates its remembered `k_disp`) when
    `cl_dynamiccrosshair` is on (the default), else 0.02 (radians).

  The crosshair's **target radius** in pixels is then |*X* / *Y*| × *w* × 0.5, where (*X*, ·, ·, *Y*) is the
  point (0.2 sin *x*, 0, 0.2, 1) times the projection matrix last applied (`VP` 1, row-vector convention) and *w*
  the render target's width in pixels (**believed** the screen width). With the projection of `VP` 2 this is
  |sin *x*| × *a*/*T* × *w* / 2. How the drawn radius follows the target, with `[hud_cursor]`'s keys, is HUD 6's.
- **The zoom inertia**: while the active weapon is zoomed, θ is also handed to the zoom inertia effect (WP-11),
  computed before aiming is set in that update, so by 1.5 step 2 with aiming counted as off [A1].

## 4. `min_radius` and `max_radius`

Each weapon section's `min_radius` and `max_radius` are read as floats when the weapon is loaded [W4]. No other
access to them was found in the weapons' code, and the program's other reads of these names are of
`[hud_cursor]` (HUD 6) [W4]; their use is **unestablished** (**believed** none). Data [W4b]: `min_radius` is 0 in
29 weapon sections, 30 in 23, 5 in 6, 50 in 5, 20 in 2 and 100 in 1; `max_radius` 50 in 27, 100 in 23, 30 in 11
and 150 in 5 (`wpn_ak74` 30 and 100, `wpn_pm` 0 and 30).

## 5. Example

`wpn_ak74` (`fire_dispersion_base` 0.2, `PDM_disp_base` 1.0, `PDM_disp_vel_factor` and `PDM_disp_accel_factor`
1.3), loaded with `ammo_5.45x39_fmj` (`k_disp` 3), condition 1, no silencer [E1]:

- *W* = 0.2 × 3 = 0.6 degrees (0.010472 rad).
- Standing still, not aiming: *H* = 0.8 degrees, θ = 1.4 degrees (0.024435 rad). The crosshair's target radius at
  1024 pixels wide and *a*/*T* = 1.122454 (fov 67.5, 4:3, `VP` 2) is 14.04 pixels [X1c].
- Aiming, 0.25 s after starting: *H* = 0.04 degrees, θ = 0.64 degrees.
- Running (runs) with both speeds 3.57 m/s: *H* = 0.8 × (1 + 3.57 × 0.1 × 2 × 1.3) × (1 + 3.57 × 0.1 × 2 × 1.3
  × (1 + 2 × 1.3)) = 6.697 degrees, θ ≈ 7.30 degrees.
- Walking (Shift held, not runs) with both speeds 1.7 m/s: *H* = 0.8 × (1 + 0.442)² = 1.6635 degrees.
- Crouched and still in walk mode (low crouch): *H* = 0.8 × 0.8 × 0.6 = 0.384 degrees.
- At condition 0.5: *W* = (0.5 × 5 + 1) × 0.6 = 2.1 degrees.

A bullet of θ = 1.4 degrees leaves at most 1.4 degrees from the shot direction, on average 0.46 degrees (the mean
of |*α*|, 2.3).

## 6. Unestablished and believed

- When the weapon's first-person model placement, which advances the zoom progress, runs (believed once per drawn
  frame; WP-11, HUD 26), and whether it runs when the model is not drawn.
- That the body speed is the body's velocity after its last physics step (believed).
- That the camera position of the camera speed is the eye position before camera effects (believed).
- The order, within a frame, of the player's client update (aiming, camera speed) and the weapon's (the shot):
  the shot uses the values last set (unestablished whether of the same frame).
- The camera speed when `dt_f` is 0 (a paused game): believed never computed then.
- The use of the weapons' `min_radius` and `max_radius` (none found; believed none).
- The render target width used for the crosshair radius (believed the screen width).
- The order of these draws relative to other users of the shared generator and of `rand` on the same thread
  (`OD` 3.4).
- Stalkers' holder term (CH-20).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the 66 single-player weapon sections: `fire_dispersion_base`,
  `fire_dispersion_condition_factor`, the `PDM_*` keys, `min_radius`, `max_radius`, `disp_*` keys, `zoom_rotate_time`
  in all sections; the ammunition sections' `k_disp`; `wpn_addon_silencer`; `[actor]`'s `disp_*` keys).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information; raw scans of the code for stores to a field): the weapon's
  dispersion and its remembered `k_disp`, the trace's order, the bullet's direction and the deviation with its
  random draws, the weapon's and the player's loading of the keys, the holder's term and the player's own, the
  player's movement report, camera speed and aiming flag, the zoom progress, the crosshair's value and radius, the
  console mask of `cl_dynamiccrosshair`; the renderer's use of the projection matrix from the view-projection
  checks. Constants read from the binary. No execution or debugging; the game was not run.
- The checks in `checks/weapon-dispersion/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The thread, and so the x87 control word, in effect when the trace, the crosshair and the zoom inertia compute the
  dispersion and the deviation is not stated (believed the main thread with its 24-bit precision word,
  `docs/behavior/physics-library.md` 7.2).
