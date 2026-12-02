# Stationary guns

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the guns that are not
carried: the **stationary gun** object (class id `W_STMGUN`, section `stationary_mgun`), the **mounted weapon**
object (`W_MOUNTD`, section `mounted_weapon`), and the **carriers' gun**, the gun part of a car whose model names
a gun section (the armoured carriers name `stationary_mgun`). It covers their keys, how they aim, fire, kick the
camera and show their shots. It is WP-19 of `docs/behavior/weapons-scope.md` (section 3) and owns the names
section 5 gives WP-19.

Builds on (not repeated):

- `docs/behavior/weapon-firing.md` (cited as `WF`): the shot period from `rpm`, the shot parameters and their
  reading (6.3), the round (4.2 step 1), the shot routine that makes a bullet (6.2).
- `docs/behavior/weapon-dispersion.md` (`WD`): how a bullet's direction is turned within an angle θ (2.2).
- `docs/behavior/weapon-recoil.md` (`WR`): the shot camera effect, its values, the kick, its processing and
  relaxation (2, 4, 5), the player's look angles (10).
- `docs/behavior/shot-effects.md` (`SE`): the shot effect, flame, smoke, shells and their placements (4, 5), the
  shot light (6).
- `docs/behavior/bullet-flight.md` (`BF`), `docs/behavior/bullet-impacts.md`, `docs/behavior/bullet-tracers.md`
  (`BT`): what a bullet does once made.
- `docs/behavior/use-action.md` (`UA`): how the player enters and leaves a holder (8); `docs/behavior/active-slot.md`
  (`AS`): a holder gets the player's presses first (4.1).
- `docs/behavior/view-projection.md` (`VP`): the cameras of vehicles and mounted weapons (3.2).
- `docs/behavior/player-movement.md` (`PM`): mouse sensitivity and the first-person camera's limits (8).
- `docs/behavior/torch.md` (`T`): the smoothing law of 7.4 step 2.
- `docs/behavior/script-api-physics-vehicles-helicopter-and-lamps.md` (`SY`): the holder and car members (6, 7).
- `docs/formats/bone-physics.md` (`BP`): a bone's joint limits (3.2, 7).
- `docs/formats/sav.md`: the stationary gun's saved update; `docs/formats/ltx-config.md`: reading keys.
- `docs/behavior/original-determinism.md` (`OD`): the shared random generator (2.2).

Conventions:

- **The player**, **frame time** *dt* (`f_time_delta`) and **the shared generator** are as in `WF` and `OD`.
- dir(*h*, *p*) = (−sin *h* · cos *p*, sin *p*, cos *h* · cos *p*): the direction of **heading** *h* and **pitch**
  *p* [O1c]. For a direction **d** = (*x*, *y*, *z*), its heading and pitch are computed as `WR` 5 step 1 computes
  *H* and *E* (with the same special cases and thresholds); "brought into [−π, π]" is the reduction of `T` 7.4
  step 2 [A2].
- Matrices are in the row-vector convention of `SE`; a bone's **transform** is its model-space transform, its
  **world transform** that times the object's transform; a bone's **z axis** is row 2 of its transform. A bone's
  **bind transform** is its model-space transform in the model's bind pose.
- f32(*x*): *x* rounded to single precision. Angles in radians unless degrees are named.
- The **user** of an object is the creature in it (only the player enters, `UA` 8); the **user as player** is the
  user when it is the player, none otherwise [H4].
- Owners of related behaviour: the cars' physics and when the carriers' scripts drive the gun (PH-21, `SY`, the
  `ph_car` scheme); bullets WP-6, WP-7, WP-8; sounds S19.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/stationary-guns/checks.py` of the dirty workspace (`python3 -I checks.py`).

## 1. The guns and their data

### 1.1 Three users of a gun section

| User | Made by | Section |
|---|---|---|
| stationary gun | an object of class id `W_STMGUN` | its own section |
| mounted weapon | an object of class id `W_MOUNTD` | its own section |
| carriers' gun | a car coming online whose model's user data has `[mounted_weapon_definition]` (a gun part of the car) | the one named by that block's `wpn_section` |

[K1, K2]. The two objects are holders (`SY` 2: they answer the kind holder) with a gun of their own; the carriers'
gun is only a gun part of its car. None of them is a weapon or an inventory item: no weapon state, magazine,
condition, fire mode, addon or hud model applies to them [K1b, O5].

`all.spawn` has no stationary gun or mounted weapon record, and no shipped script names either (the help listing
`lua_help.script` only lists the class) [D2]. It has 6 armoured carriers, whose models both name `stationary_mgun`
(1.3) [D2, D3]. So in the shipped game only the carriers' gun fires; the two objects are reachable only through
data or scripts not shipped (**believed**: never seen in single play).

### 1.2 The sections

[D1, D1b]:

| Key | `stationary_mgun` | `mounted_weapon` |
|---|---|---|
| `class` | `W_STMGUN` | `W_MOUNTD` |
| `visual` | `weapons\mounted_weapons\wpn_pkm_trenoga.ogf` | the same |
| `rpm` | 500 | 500 |
| `hit_power` | 0.60 | 0.60 |
| `hit_impulse` | 220 | 220 |
| `fire_distance` | 500 | 500 |
| `bullet_speed` | 500 | 500 |
| `fire_dispersion_base` | 1 | 1 |
| `use_aim_bullet` | false | absent |
| `cam_max_angle` | 8 | 8 |
| `cam_relax_speed` | 3.0 | 3.0 |
| `ammo_class` | `ammo_7.62x54_7h1` | `ammo_7.62x54_7h1` |
| `snd_shoot` | `weapons\pkm_shot` | `weapons\pkm_shot` |
| `flame_particles` | `weapons\generic_weapon_btr` | `weapons\generic_weapon08` |
| `smoke_particles` | `weapons\generic_shoot_00` | the same |
| `shell_particles` | `weapons\generic_shells00` | the same |
| `shell_point` | 0, 0, 0 | 0, 0, 0 |
| `light_color` | 0.9, 0.9, 0.5 | the same |
| `light_range`, `light_var_color`, `light_var_range`, `light_time` | 6, 0.05, 0.5, 0.3 | the same |
| `tracer_width`, `tracer_trail_scale`, `tracer_start_length` | 0.07, 0.15, 2 | absent |
| `cam_dispersion`, `cam_max_angle_horz`, `cam_step_angle_horz` | absent | 0.7, 9.0, 1.8 |
| `fire_dispersion_condition_factor`, `misfire_probability`, `condition_shot_dec` | absent | 5, 0.0001, 0.00003 |
| `hit_type` | absent | `fire_wound` |
| `inv_name`, `inv_name_short` | `Mounted Weapon` | absent |

Both sections also have `GroupControlSection`, `$spawn` and `cform`.

The round of both, `ammo_7.62x54_7h1`: `k_dist` 1, `k_disp` 1.5, `k_hit` 1, `k_impulse` 1, `k_pierce` 1.25,
`tracer` on, no `tracer_color_ID`, `buck_shot` 1, `explosive` on, `wm_size` 0.05, `impair` 1 [D6].

### 1.3 Models and the carriers' data

Each user reads the block `[mounted_weapon_definition]` of its model's user data:

- The gun model `wpn_pkm_trenoga` includes `models\weapons\mounted_wpn_pkm.ltx`: `fire_bone` `bone_fire`,
  `actor_bone` `bone_actor`, `rotate_x_bone` `bone_rotate_x`, `rotate_y_bone` `bone_rotate_y`, `camera_bone`
  `bone_camera`. Its bones: `link`, `bone_rotate_y`, `bone_actor`, `bone_rotate_x`, `bone_fire`, `wpn_body`,
  `bone_camera`, `wpn_body1`, `leg1`, `leg2`, `leg3`. The x limits of `bone_rotate_x` are −0.6109 … 0.6109
  (35°), the y limits of `bone_rotate_y` −π … π [D4].
- Both carrier models (`physics\vehicles\btr\veh_btr_u_01`, 1 record; `veh_btr_script_u_01`, 5 records) include
  `models\vehicles\veh_btr_u_01.ltx`: `fire_bone` `mashine_gun_fire_point`, `rotate_x_bone` `mashine_gun`,
  `rotate_y_bone` `mashine_gun_tower`, `min_gun_speed` 0.5, `max_gun_speed` 2.5, `wpn_section`
  `stationary_mgun` [D3]. The x limits of `mashine_gun` are −0.1396 … 0.5236 in `veh_btr_u_01` and
  −0.0698 … 0.5236 in `veh_btr_script_u_01`; the y limits of `mashine_gun_tower` ±2.5307 and ±π [D3b].

The two objects' cameras read `[mounted_weapon_cam]`: `lim_pitch` −0.5, 0.5; `lim_yaw` −2.0, 2.0; `rot_speed`
3.14, 1.0, 0 (3.5) [D5, O2].

## 2. Reading a gun section

When an object is loaded, or a carrier's gun part is made, its gun section is read with the weapons' **shooting
reading** [R1, R1b, R1c, R2]:

- `light_disabled` (the shot light is enabled when the key is absent), `rpm` (the **period** 60 / `rpm` seconds),
  the shot parameters with the empty prefix (`hit_power`, `hit_impulse`, `fire_distance`, `bullet_speed`,
  `use_aim_bullet`, `time_to_aim` when that is true, and `fire_dispersion_base` in degrees, kept in radians:
  `WF` 6.3), the shot light keys (`SE` 2.2), the shell keys (`shell_particles`, `shell_point`) and the flame and
  smoke keys (`SE` 2.1);
- `snd_shoot`, the shot sound (S19);
- `ammo_class`: the gun's **round**, read from that ammunition section as `WF` 4.2 step 1 reads a round.

The two objects then read `cam_max_angle` and `cam_relax_speed` (both required, degrees and degrees per second,
× f32(π/180)) [R1, R1b]. The carriers' gun reads no recoil key [R1c].

No reading of any of the three reaches `hit_type`, `cam_dispersion`, `cam_dispersion_inc`, `cam_max_angle_horz`,
`cam_step_angle_horz`, `fire_dispersion_condition_factor`, `misfire_probability`, `condition_shot_dec`,
`tracer_width`, `tracer_trail_scale` or `tracer_start_length`; `tracer_width` is read only from `[bullet_manager]`
(`BT` 4.2), and the last two are named nowhere in the program [R3, R3b]. `shell_point` is read but not used: the
guns start their shells at the fire point (4.3) [R4].

## 3. The two objects

### 3.1 Coming online and going offline

Each object, when made, gets a first-person camera of the kind the player's own is (`WR` 6), loaded from
`[mounted_weapon_cam]`, and the stationary gun an empty round holder that loading fills [O2].

**Stationary gun** coming online [O1, O1b]:

1. Its model must have user data (assertion `Empty WeaponStatMgun user data!`).
2. The bones named by `rotate_x_bone`, `rotate_y_bone`, `fire_bone` and `camera_bone` are looked up.
3. Its **pitch range** is the x limits (low *xl*, high *xh*) of the rotate-x bone, its **heading range** the y
   limits (*yl*, *yh*) of the rotate-y bone (`BP` 3.2, 7).
4. The **rest pitch** is the pitch of the rotate-x bone's bind z axis, the **rest heading** the heading of the
   rotate-y bone's bind z axis; the inverses of the two bind transforms are kept. The current pitch and heading
   become the rest ones.
5. The **aim direction** becomes dir(rest heading, rest pitch), turned into the world by the object's transform.
6. A physics shell is built for it (**believed**: from its model as `docs/behavior/physics-shells.md` builds one;
   PH-21); its processing is switched on, and it is made visible and enabled.

**Mounted weapon** coming online [O3]: the same assertion (`Empty MountedWeapon user data!`); the bones named by
`fire_bone`, `actor_bone`, `rotate_x_bone`, `rotate_y_bone`, `camera_bone`; its camera's pitch limits become the
x limits of the rotate-x bone and its yaw limits the y limits of the rotate-y bone (replacing
`[mounted_weapon_cam]`'s values; whether a limit applies is still decided by that section, `WR` 6); a physics
shell as above; made visible and enabled. Its processing is **not** switched on: it runs only while it has a user
(3.2). What `actor_bone` is used for is **unestablished** (no use found).

**Going offline** [O4]: the stationary gun switches its processing off; the mounted weapon releases its shot
light record.

### 3.2 Being used

**Entering and leaving** go through `UA` 8: the player enters when the holder's entry test passes and its
entering succeeds, and leaves through its leaving [H5]. Both objects' entry test passes whenever they have no user;
the positions and direction it is given are not used [O5].

- **Entering** the stationary gun: the user and the user as player are set; the two rotate bones start following
  the current pitch and heading (3.3); an operation of the physics shell runs with 0 (**unestablished** which);
  firing stops (4.1) [H4, A4].
- **Leaving** it: the user and the user as player are cleared; the bones stop following; the shell operation runs
  with 1; firing stops [H4, A4].
- The mounted weapon likewise (its bones follow its camera, 3.4), and entering also switches its processing on,
  leaving switches it off [H4b]. Entering it also runs a step on the player's own object when a value of the player
  is 0 (**unestablished** what).

**Keys** (through `UA` 8 and `AS` 4.1, the holder gets the press) [H1]: a press of `wpn_fire` (32) starts firing
(4.1), its release stops it; every other key and every hold does nothing. Presses and releases act only on a
**local** object (bit 27 of the object's flags; **believed**: set for every object in single play).

**Mouse** (each mouse motion *dx*, *dy* the holder is given; local objects only) [H3, H3b, C8], with
*s* = `mouse_sens` × the engine sensitivity scale × 0.02 (`PM` 8.1's *s* without its field-of-view and control
inertia factors):

- stationary gun: with *h*, *p* the aim direction's heading and pitch: when *dx* ≠ 0, *h* ← *h* − *dx* × *s* and the
  aim direction becomes dir(*h*, *p*); when *dy* ≠ 0, the aim direction becomes dir(*h*, *p* − *i* × *dy* × *s* ×
  0.75), *i* = −1 with `mouse_invert` on, else 1. Nothing limits the aim direction itself (the bones are limited,
  3.3).
- mounted weapon: its camera's yaw ← yaw + *dx* × *s* × *F* / 67.5 and pitch ← pitch + *i* × *dy* × *s* × 0.75 ×
  *F* / 67.5, *F* the camera's field of view (**believed** 67.5 while in use, `VP` 3.2); each change is the camera's
  move: a limited pitch is first brought into its limits by steps of 2π (as `WR` 6 step 1), then a limited yaw and
  a limited pitch are kept within their limits.

**Script calls** (`SY` 6.1) [H2]: the stationary gun's action with id 32 starts firing for value 1 and stops it
otherwise. The stationary gun also has a two-angle setter: with id 1 it sets the aim direction to dir(*h*, *p*)
of the two values given; `SY` 6.1 states that the scripts' `SetParam` does nothing on this gun, so which caller
uses the setter is **unestablished**. The mounted weapon's action is the holders' default (`SY` 6.1: nothing).

### 3.3 Aiming the stationary gun

Each client update of the stationary gun (its processing is always on) runs, after the object's own update and its
particles: the **aim step**, then the **fire step** (4.2), then the camera (3.5) [A1].

The aim step [A1, A2, A2b, A3]:

1. The fire bone's world transform is taken (its transform as last computed, times the object's transform); the
   **fire point** is its origin and the **fire direction** its z axis.
2. The aim direction is brought into the model's space (by the inverse of the object's transform) and then by
   each kept inverse bind transform: **d**ₓ by the rotate-x bone's, **d**ᵧ by the rotate-y bone's.
   **Disputed in review:** the two are chained, not taken side by side: **d**ₓ is the model-space aim direction
   turned by the rotate-x bone's inverse bind rotation (as a direction, no translation) and then normalised;
   **d**ᵧ is that normalised **d**ₓ turned by the rotate-y bone's inverse bind rotation and normalised. The
   carriers' gun (6.2) does the same.
3. The **pitch target** = rest pitch − pitch of **d**ₓ, brought into [−π, π], then kept within −*xh* … −*xl*; the
   **heading target** = rest heading − heading of **d**ᵧ, brought into [−π, π], then kept within −*yh* … −*yl*.
4. The current pitch moves toward its target, and then the current heading toward its, each by the smoothing law of
   `T` 7.4 step 2 with *v*_min 0.5, *v*_max 3.5, *R* = π/6 and *dt*.

A flag recording whether both targets were within 0.001 of their unlimited values is kept but never read [A2b].

While the gun has a user, its rotate-x bone is turned about its own x axis by the current pitch and its rotate-y
bone about its own y axis by the current heading, applied on the bone's own side of its transform with the
rotations of rows (1, 0, 0), (0, cos *a*, sin *a*), (0, −sin *a*, cos *a*) and (cos *a*, 0, −sin *a*), (0, 1, 0),
(sin *a*, 0, cos *a*) [A4, C4]. Without a user the bones stay as the model poses them, although the angles keep
following the aim.

### 3.4 The mounted weapon's aim

The mounted weapon's client update runs only while it has a user [C5]: the fire bone's world transform gives the
fire point and the fire direction as 3.3 step 1, then the fire step (4.2), then the camera (3.5). Its rotate-x bone
is turned about its x axis by its camera's pitch + the **pitch jitter** *j*ₚ, its rotate-y bone about its y axis by
its camera's yaw + the **heading jitter** *j*ₕ, with the rotations of 3.3 [C4]. The camera is moved only by
the mouse (3.2), so the gun points where its camera looks, offset by the jitter of its shots (4.3).

### 3.5 The camera

When the user is the player and is the level's current view entity (**believed**: in single play, always while
the player uses it), after the fire step: the object's camera step runs with *dt* and field of view 67.5; then the
player's camera manager is updated from the object's camera and applied with near 0.2 (`VP` 3.2) [C1].

The camera step [C2, C3]:

- **Stationary gun**: the camera's position becomes the camera bone's world origin; its yaw moves toward −heading
  and its pitch toward −pitch of the camera bone's world z axis, each by the smoothing law of `T` 7.4 step 2 with
  *v*_min 0.5, *v*_max 7.5, *R* = π/6 and *dt*.
- **Mounted weapon**: the camera's position becomes the camera bone's world origin; its angles are the mouse's
  (3.2).
- Both: the player's look angles (`WR` 10) become −yaw and −pitch of the camera; the camera is updated, and the
  level's camera manager is updated from it.

So the stationary gun's view trails its barrel, which trails the aim; the mounted weapon's barrel follows its view.
Whether the camera's own update applies `[mounted_weapon_cam]`'s limits to the stationary gun's camera is
**unestablished**.

## 4. Firing

### 4.1 Starting and stopping

**Start firing** [F1]: both jitter angles (*j*ₚ, *j*ₕ, 4.3) become 0; the **firing** flag is set.

**Stop firing** [F1b]: both jitter angles become 0; the firing flag is cleared; the flame stop (`SE` 5.2); when the
object has a user as player, the first camera effect of number 4 is removed from the player's manager (the recoil
effect, 4.5; `WR` 7).

### 4.2 The fire step

Both objects, in each client update that runs it (3.3, 3.4), with the **timer** *t* (made 0) [F2, F2b, F2c]:

1. *t* ← *t* − *dt*.
2. The flame placement (`SE` 5.2).
3. While the light record exists and its remaining time is above 0: the time falls by *dt*, and the record is
   switched off when it reaches 0 or less (`SE` 6.2).
4. Firing: if *t* ≤ 0, **one shot** (4.3) and *t* ← *t* + period; otherwise both jitter angles move toward 0 at 5
   rad/s: with *d* = 0 − *j* brought into [−π, π] once (2π added below −π, subtracted above π), if |*d*| ≥ f32(10⁻⁷)
   then *j* moves by min(|*d*|, 5 × *dt*) toward 0, and a result below 0 has 2π added, one above 2π has 2π
   subtracted.
5. Not firing: a negative *t* becomes 0.

So at most one shot per update: with the data's period 0.12 s, frames longer than that fire slower than 500 rounds
a minute; the timer carries the remainder.

### 4.3 A shot

In this order [S1, S1b, S1c, S2]:

1. **The bullet** (4.4).
2. The shot effect (`SE` 5.1: `shot_particles`, none in the data).
3. When the shot light is enabled, the light start (`SE` 6.1).
4. The flame start (`SE` 5.2).
5. The smoke start at the fire point (`SE` 5.3).
6. The shell start at the fire point with velocity (0, 0, 0) (`SE` 5.4).
7. The shot sound at the fire point, owned by the user; when the user is the level's current entity it plays
   head-relative at (0, 0, 0) (S19).
8. The recoil (4.5).
9. Two draws *g*₁, *g*₂ of the shared generator: *j*ₚ = −θ + *g*₁ × 2θ × f32(1/32,767) and
   *j*ₕ = −θ + *g*₂ × 2θ × f32(1/32,767), θ the gun's `fire_dispersion_base` in radians (products in this order,
   single precision; −θ is −0 − θ). Only the mounted weapon uses them (3.4); the stationary gun never reads them.

For the effects, the fire point is the fire bone's world origin and the effect transform (*E* of `SE` 4) is the
fire bone's world transform [C7]. Each draw of the object runs the shot light's draw step (`SE` 6.2) [C6].

A shot reads the user's object id unconditionally; a stationary gun made to fire by its action (3.2) without a user
is **believed** to fail there.

### 4.4 The bullet

One bullet per shot, made by the shot routine of `WF` 6.2 with [S1, S2, S4, S5]:

| Parameter | Value |
|---|---|
| origin | the fire point |
| direction | the fire direction turned within θ = `fire_dispersion_base` in radians (`WD` 2.2); no `k_disp`, condition or holder term |
| round | the gun's round (2), unchanged: it is not used up, and its tracer flag and colour index reach the bullet as read (`BT` 2.3) |
| holder id | the user's |
| weapon id | the object's own |
| power | `k_hit` × the first `hit_power` value (the routine counts these users as not the player) |
| aimed | never |
| the further flag of `WF` 6.2 | computed from the user |

`buck_shot` is not used (one bullet whatever it is); no wear, misfire, dispersion sum or tracer change of the
weapons' trace (`WF` 4.2) applies [S5]. Since the weapon id names no weapon object, the player's hit probability
does not use the gun's keys (`BF` 4.4).

### 4.5 Recoil

At each shot, only when the object has a user as player [S3, S3b]:

1. The player's manager is searched for a shot effect of number 4 (`WR` 3 step 1); if there is none, one is made and
   added with *M* = |`cam_max_angle`|, *R* = |`cam_relax_speed`| (both as converted, 2), *Mh* = 0.25, *Sh* = 0.01,
   *f* = 0.7 (`WR` 2).
2. The kick of `WR` 4 with *a* = f32(0.01) (a fixed value; no `cam_dispersion` is read).

The guns neither set the effect's mode flag nor seed it, so an effect they make stays with the mode flag clear and
the generator state it was made with: while active, the view is turned by the offsets *v*, *h* themselves (`WR` 5
step 2, mode flag clear), and they relax by `WR` 5. Stopping firing removes the effect (4.1).

## 5. Saving

The stationary gun's update writes its firing flag and its aim direction (`sav.md`: `bool8` working, `float3` aim
direction); reading one back sets the aim direction, then stops firing if the gun was firing and the flag is clear,
or starts firing if it was not and the flag is set. The mounted weapon writes and reads nothing [N1].

## 6. The carriers' gun

### 6.1 Making it

When a car comes online and its model's user data has `[mounted_weapon_definition]`, a gun part is made [K2, V1,
V1b]:

1. The bones named by `rotate_x_bone`, `rotate_y_bone`, `fire_bone`; `min_gun_speed` and `max_gun_speed` (radians
   per second).
2. Pitch and heading ranges, rest angles and inverse bind transforms as the stationary gun's (3.1 steps 3, 4); the
   current angles become the rest angles.
3. The aim direction becomes dir(rest heading, rest pitch) turned into the world by the car's transform.
4. The section named by `wpn_section` is read (2).
5. Its rotate bones follow its current pitch and heading as the stationary gun's (3.3), always.
6. Its **enabled** and **automatic** flags are clear; the car's processing is switched on.

### 6.2 Its update and aim

Each client update of the car runs the gun part's update; it does nothing while the part is not enabled [K2b, V2].
Otherwise: the **aim step**, the car's bones recomputed, then the **fire step**.

The aim step [V3]: as the stationary gun's (3.3 steps 1 – 4, with the car's transform), but the smoothing uses
*v*_min = `min_gun_speed`, *v*_max = `max_gun_speed` and *R* = π. A **can hit** flag is then set, and cleared
unless both current angles are within 5° (f32 of 5π/180) of their targets (strictly).

### 6.3 Firing and its shot

The fire step [V4]: as 4.2 steps 1 – 3; then, with the automatic flag set, firing starts when can hit is set and
stops when it is clear; then, firing and *t* ≤ 0: one shot and *t* ← *t* + period (no jitter); not firing: a
negative *t* becomes 0. Start firing sets the firing flag; stop firing clears it and stops the flame; neither
touches a camera effect.

The shot [V5]: the bullet as 4.4 from the gun part's fire point along its fire direction, with holder id and weapon
id both the car's and the further flag computed from the car; the shot effect; the light start when enabled; the
flame start; the smoke at the fire point. No shells, no recoil and no jitter. The shot sound at the fire point,
owned by the car, never head-relative. Each draw of the car runs the gun part's shot light draw step [C6].

### 6.4 Actions

The car passes these actions to its gun part (`SY` 6.2 gives the script calls and the constants) [V6]:

| Id (`SY` 7 name) | Value 1 | Other values |
|---|---|---|
| 3 (`eWpnFire`) | the part is enabled | the part is disabled and firing stops |
| 4 (`eWpnActivate`) | firing starts | firing stops |
| 5 (`eWpnAutoFire`) | automatic flag set | automatic flag cleared |
| 6 (`eWpnToDefaultDir`) | the aim direction becomes dir(rest heading, rest pitch) in world axes (not turned by the car) | the same |

`SY` 6.2's "firing on" for id 3 is this enabled flag; its first and second operations of id 4 are starting and
stopping firing. `lua_help.script` lists `eWpnActivate` 3 and `eWpnFire` 4, the reverse of the program's values,
which apply [V7]. The shipped `ph_car` scheme uses `eWpnActivate`, `eWpnFire`, `eWpnAutoFire`, `eWpnDesiredPos`,
`CanHit` and `HasWeapon` [D7]; when it does is the scripts' (PH-21).

## 7. Names of the area

The names section 5 of `weapons-scope` gives WP-19 [R1, R1b, R1c, R2, R3, R3b, R4]:

| Name | Use |
|---|---|
| `ammo_class (stationary)` | the round (2) |
| `bullet_speed`, `fire_distance`, `hit_impulse`, `hit_power`, `fire_dispersion_base` `(stationary)` | shot parameters (2, 4.4) |
| `rpm (stationary)` | the period (2, 4.2) |
| `cam_max_angle`, `cam_relax_speed` `(stationary)` | the recoil effect's *M*, *R* (4.5); the objects only |
| `cam_dispersion`, `cam_max_angle_horz`, `cam_step_angle_horz` `(stationary)` | not read (the kick and the horizontal values are fixed, 4.5) |
| `condition_shot_dec`, `misfire_probability`, `fire_dispersion_condition_factor`, `hit_type` `(stationary)` | not read (no wear, no misfire; hit type 8 of `WF` 6.2) |
| `flame_particles`, `smoke_particles`, `shell_particles` `(stationary)` | the shot's effects (4.3) |
| `shell_point (stationary)` | read, not used (4.3) |
| `light_color`, `light_range`, `light_time`, `light_var_color`, `light_var_range` `(stationary)` | the shot light (4.3) |
| `snd_shoot (stationary)` | the shot sound (4.3, S19) |
| `tracer_width` | not read from a gun section (`BT` 4.2 reads `[bullet_manager]`'s) |

Other keys of the two sections belong elsewhere (`weapons-scope` 5): `use_aim_bullet` (WP-6; read, but these
bullets are never aimed), `tracer_trail_scale` and `tracer_start_length` (named nowhere), `class`, `cform`,
`visual`, `inv_name`, `inv_name_short` (items), `GroupControlSection`, `$spawn` (editor).

## 8. Worked examples

- **Carrier at rest, then aimed** (`veh_btr_u_01`): pitch targets are kept within −0.5236 … 0.1396 and heading
  targets within −2.5307 … 2.5307 (3.3 step 3 with the limits of 1.3). A target 1 rad away is approached at
  *s* = 0.5 + |(2.5 − 0.5) / π × 1| = 1.137 rad/s at first; can hit is set once both angles are within 5° [D3b, V3].
- **A shot of `stationary_mgun`** (any user): period 60 / 500 = 0.12 s; θ = f32(1 × f32(π/180)) = 0.0174533; the
  bullet: speed 500, power 0.6 × 1 = 0.6, impulse 220 × 1, greatest distance 500 × 1, `k_pierce` 1.25, tracer on
  (colour index 0), explosive (`bullet-impacts` 4.7) [D1b, D6].
- **Recoil of the stationary gun used by the player**: *M* = f32(8 × f32(π/180)) = 0.139626, *R* = 0.0523599
  rad/s; each kick raises *v* by ((1 − 0.7) × *u*₁ + 0.7) × 0.01, between 0.004 and 0.01 rad; from *M* the view
  relaxes in 2.67 s [S3].

## 9. Unestablished and believed

- That the two objects never exist in single play (no record, no script; **believed**) [D2].
- Bit 27 of the object flags as the local flag set for every single-play object (**believed**) [H1].
- The physics shell the two objects build and the shell operation run with 0 and 1 on entering and leaving
  (**unestablished**; PH-21) [A4, H4].
- The use of the mounted weapon's `actor_bone`; the caller of the stationary gun's two-angle setter
  (**unestablished**) [O3, H2].
- Whether the camera's own update applies `[mounted_weapon_cam]`'s limits to the stationary gun's camera; the
  field of view *F* of the mounted weapon's camera while in use (**believed** 67.5) (**unestablished**) [C2, H3b].
- That the fire bone's transform used by the aim step is the one last computed (**believed**: the previous frame's)
  [A1, C5].
- A stationary gun firing without a user (**believed** to fail) (4.3).
- The level's current view entity and current entity being the player in single play (**believed**) [C1, S1b].

## Provenance

- Date: 2026-12-02. Game: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition, GOG edition.
- Data examined: `config\system.ltx` tree (`stationary_mgun`, `mounted_weapon`, `mounted_weapon_cam`,
  `ammo_7.62x54_7h1`), `config\models\vehicles\veh_btr_u_01.ltx`, `veh_btr_script_u_01.ltx`,
  `config\models\weapons\mounted_wpn_pkm.ltx`, the models `meshes\weapons\mounted_weapons\wpn_pkm_trenoga.ogf`,
  `meshes\physics\vehicles\btr\veh_btr_u_01.ogf`, `veh_btr_script_u_01.ogf` (bones, joint limits, user data),
  `spawns\all.spawn`, `scripts\ph_car.script`, `scripts\lua_help.script`.
- Analysis: static analysis of `bin\xrGame.dll` (decompilation and instruction listings, class hierarchies and
  virtual tables by run-time type information, the object factory, constants read from the binary); no run of the
  game.

## Gaps found in review

- The carriers' gun's aim direction is also set through `SY` 6.2's `SetParam(eWpnDesiredPos, point)`: it becomes
  `point` minus the gun part's fire point (as last computed by the aim step), normalised only when its squared
  length is above the smallest normal single-precision value; the spec does not tie `SY`'s "desired aim" to the
  aim direction of 6.1 – 6.2.
