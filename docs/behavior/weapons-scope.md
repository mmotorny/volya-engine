# Weapons in use (scoping specification)

Scoping specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the area of issue #281:
everything the original does with weapons in single player once they are in use: weapons in the hands (drawing,
idling, firing, reloading, fire modes, zooming), the dispersion of shots and the camera's recoil, bullets in
flight and their hits, tracers and the effects of a shot, the wear and misfires of weapons, grenade launchers,
the RPG-7 and rockets, throwing grenades and the bolt, explosions (their damage, effects and triggers) and
explosive objects, the knife, weapons carried on bodies, and stationary guns. Section 1 states what produces
each in the original; section 2 what approved specifications and other scoping specifications already cover;
section 3 proposes the split into small specs, one behaviour each, with their scope, dependencies and size;
section 4 orders them and maps the open work that waits on them; section 5 assigns every configuration name of
the area to exactly one owner. It specifies no behaviour in full: the specs of section 3 do. What could not be
established is marked **unestablished**; what is inferred rather than read from the data or the program is
marked **believed**.

Builds on (not repeated): `docs/formats/ltx-config.md` (reading the configuration), `docs/formats/sav.md` (the
weapons' saved state, 7.4 and 15), `docs/behavior/player-state.md`, `docs/behavior/active-slot.md`,
`docs/behavior/player-hits.md`, `docs/formats/material-pairs.md`, `docs/behavior/console-key-bindings.md`, and
the scoping specifications `docs/behavior/level-sound-scope.md`, `docs/behavior/physics-scope.md`,
`docs/behavior/characters-scope.md`, `docs/behavior/hud-scope.md`, `docs/behavior/narrowed-specs-scope.md`.

Terms. "The program" is `bin\xrGame.dll`. Class ids and section names are those of the game's configuration
(the `config\system.ltx` tree). The **area's sections** are the single-player sections whose class id is a
weapon's (`WP_*` other than `WP_SCOPE`), ammunition's (`AMMO`, `A_*`), a grenade's (`G_F1`, `G_RGD5`), the
bolt's (`II_BOLT`), a rocket's (`G_RPG7`, `G_FAKE`), an explosive object's (`II_EXPLO`), an addon's (`WP_SCOPE`,
`W_SILENC`, `W_GLAUNC`) or a stationary gun's (`W_STMGUN`, `W_MOUNTD`); "single-player" excludes the sections
named `mp_…`. A weapon's **hud section** is the one its `hud` key names. Every fact carries the name of its
check, a function of `checks.py` in `checks/weapons-scope/` of the dirty workspace (`python3 -I checks.py` runs
them all; `--table` prints the table of section 5).

## 1. What produces each in the original

### 1.1 The kinds and their data

The area has 116 single-player sections: 66 weapons, 24 ammunition, 4 launcher ammunition, 3 grenades, the bolt,
5 rockets, 6 explosive objects, 5 addons and 2 stationary guns [D1]. The weapons use 17 class ids [D1b]:

| Class id | Sections | Class id | Sections |
|---|---|---|---|
| `WP_AK74` | 16 | `WP_VAL`, `WP_SVD` | 3 each |
| `WP_PM` | 11 | `WP_RG6`, `WP_WALTH` | 2 each |
| `WP_LR300` | 7 | `WP_RPG7`, `WP_KNIFE`, `WP_VINT`, `WP_HPSA`, `WP_USP45`, `WP_SVU`, `WP_BINOC` | 1 each |
| `WP_GROZA`, `WP_BM16`, `WP_SHOTG` | 5 each | | |

The others [D1c]: launcher ammunition `ammo_og-7b` (`A_OG7B`), `ammo_vog-25` and `ammo_vog-25p` (`A_VOG25`),
`ammo_m209` (`A_M209`); grenades `grenade_f1`, `grenade_gd-05` (`G_F1`) and `grenade_rgd5` (`G_RGD5`); `bolt`
(`II_BOLT`); rockets `wpn_rpg7_missile` and `helicopter_missile` (`G_RPG7`) and `wpn_fake_missile`,
`wpn_fake_missile1`, `wpn_fake_missile2` (`G_FAKE`); addons `wpn_addon_scope`, `wpn_addon_scope_susat`
(`WP_SCOPE`), `wpn_addon_silencer` (`W_SILENC`), `wpn_addon_grenade_launcher`,
`wpn_addon_grenade_launcher_m203` (`W_GLAUNC`); stationary guns `stationary_mgun` (`W_STMGUN`) and
`mounted_weapon` (`W_MOUNTD`). 38 multiplayer sections of the same kinds are outside the area [D1d].

How the weapon class ids group into kinds (knife, magazine weapon, weapon with grenade launcher, shotgun) and
what each kind saves is `sav.md` 7.4 and 15 [A1]. The object factory makes the RPG-7's rocket and the launched
grenade (`G_RPG7`, `G_FAKE`) one kind of object; the two grenade class ids share their simulation kind; the
stationary gun and the mounted weapon are different kinds [B14, B14b].

In `spawns\all.spawn` [D2, D2b, D2c, D2d]: 34 weapon records (`WP_AK74` 12, `WP_LR300` 8, `WP_PM` 3, `WP_BM16` 3,
`WP_RPG7` 3, and one each of `WP_WALTH`, `WP_GROZA`, `WP_RG6`, `WP_VINT`, `WP_BINOC`; no knife); 74 `AMMO`,
20 `A_VOG25`, 2 `A_OG7B`; grenades `grenade_f1` 15 and `grenade_rgd5` 3; 139 explosive objects
(`explosive_barrel` 92, `explosive_fuelcan` 17, `explosive_barrel_low` 16, `explosive_mobiltank` 11,
`explosive_dinamit` 2, `explosive_tank` 1); no record of the bolt, a rocket, a stationary gun or an addon. At a
New Game the player holds the binoculars (slot 4) and receives the bolt (slot 5) (`player-state` 3) [A1b]; the
slot keys, the grenade-type action and the zoom wheel are `active-slot`'s [A1c].

### 1.2 Weapons in the hands

**Actions.** The weapon actions and their default keys [D4]: `wpn_fire` (left mouse button), `wpn_zoom` (right
mouse button), `wpn_reload` (R), `wpn_next` (Y: the next ammunition type), `wpn_func` (V: believed the
grenade launcher's switch, 1.7), `wpn_firemode_prev` (9) and `wpn_firemode_next` (0).

**Hud sections.** Every weapon, grenade and the bolt names a hud section; 37 distinct ones exist [D13, D13b].
They hold the first-person model, its placement and the names of its animations per state. A magazine weapon
reads `anim_idle`, `anim_reload`, `anim_draw`, `anim_holster`, `anim_shoot`, `anim_idle_sprint` (optional) and
`anim_idle_aim`, and with them `dispersion_start`, `fire_modes` and `preffered_fire_mode` (each optional) [B3].
Shotguns with `tri_state_reload` (7 weapons) also read the cartridge-by-cartridge animations
(`anim_open_weapon`, `anim_add_cartridge`, `anim_close_weapon`) [D16b, B11b].

**Firing.** `rpm` is read [B2c]. `fire_modes` is absent in 34 weapons and is `1, -1` in 23,
`1, 2, 3, -1` in 4, `1, 2, -1` in 3 and `1, 3, -1` in 2 [D6] (believed: shots per pull, −1 automatic). The
binoculars read `vision_present` and `found_snd` (`hud-scope` 16) [B11c].

**The knife** reads a second attack, `hit_power_2`, `hit_impulse_2`, `hit_type_2` [B11]; its data: `hit_power`
and `hit_power_2` `1.80, 2.00, 2.20, 2.40`, `hit_type` `wound`, `hit_type_2` `wound_2` [D6c].

### 1.3 Shot parameters, ammunition and silencers

**Shot parameters.** One reader joins a given prefix to `hit_power`, `hit_impulse`, `fire_distance`,
`bullet_speed` and `use_aim_bullet`, and to `time_to_aim` only when `use_aim_bullet` is true [B1]; it reads
`fire_dispersion_base` without the prefix. `hit_power` is a list of up to four comma-separated values: the first
fills all four, each further one replaces one [B1b]; 57 weapons give four values and 9 one [D6b] (which value
applies when is **believed** to follow the game difficulty, four levels). `hit_type` is `fire_wound` in 64
weapons, `wound` in the knife and `explosion` in `wpn_rpg7` [D6d]. A second reader joins a prefix to the shot
light's `light_color`, `light_range`, `light_var_color`, `light_var_range` and `light_time` [B1d].

**Silencers.** One place uses the prefix `silencer_`: when the weapon's silencer status is 1, or 2 with the
silencer installed [B1e]. **Disputed in review:** incomplete: the prefix is used only when, besides the
status condition, a further test of the weapon also holds (its meaning **unestablished**); otherwise both readings
use no prefix. The magazine weapon reads `silencer_flame_particles` and `silencer_smoke_particles`
[B1f]. `silencer_status` is 0 in 45 weapons, 2 in 11 and 1 in 10; 40 weapons have `silencer_hit_power` and 42
`silencer_light_color` [D15, D15b]. Which prefixed readings (shot parameters, shot light) the silencer's case makes is
**unestablished** (believed both, from the data's `silencer_` keys); the silencer addon's own factors
(`bullet_hit_power_k`, `bullet_speed_k`, `fire_dispersion_base_k`, `cam_dispersion_k`) are named in the program
(section 5).

**Ammunition.** An ammunition section is read for `k_dist`, `k_disp`, `k_hit`, `k_impulse`, `k_pierce`, `k_ap`
(optional), `tracer_color_ID` (optional), `k_air_resistance` (only tested for presence), `tracer`, `buck_shot`,
`impair`, `wm_size` and `box_size` [B4]; a second reader also reads `explosive` and `can_be_unlimited` [B4b].
Every ammunition section has the first five factors, `impair`, `wm_size` and `box_size` [D7d]; `buck_shot` is 10
in `ammo_12x70_buck` and 1 in the other 23 [D7]; `tracer` is on in 17 [D7b]; `explosive` is on in 7
(`ammo_12x76_dart`, `ammo_12x76_zhekan`, `ammo_12x76_zhekan_heli`, `ammo_7.62x54_7h1`, `ammo_7.62x54_7h14`,
`ammo_7.62x54_ap`, `ammo_gauss`) [D7c].

### 1.4 Dispersion and recoil

`fire_dispersion_base`, `cam_dispersion` and `cam_dispersion_inc` are given in degrees: the program multiplies
them by π/180 [B1c]. A weapon also reads `fire_dispersion_condition_factor`, `cam_max_angle`, `cam_relax_speed`,
`cam_relax_speed_ai` (optional), `cam_max_angle_horz`, `cam_step_angle_horz`, `cam_dispertion_frac` (optional),
`min_radius`, `max_radius` and the optional `PDM_disp_base`, `PDM_disp_vel_factor`, `PDM_disp_accel_factor`,
`PDM_disp_crouch`, `PDM_disp_crouch_no_acc` [B2, B2c]; "optional" means tested for presence before reading
[B2d]. The weapon files give 28 lines each of `PDM_disp_base`,
`PDM_disp_vel_factor`, `PDM_disp_accel_factor`, `PDM_crouch` and `PDM_crouch_no_acc` [D14]: the last two are not
the names the program reads, and are named nowhere in it [B2b], so the program's defaults apply for them.

The player reads `disp_base` 0.8, `disp_aim` 0.04, `disp_vel_factor` 2.0, `disp_accel_factor` 2.0,
`disp_crouch_factor` −0.2 and `disp_crouch_no_acc_factor` −0.4 with its movement keys [B10, D11]. Characters'
dispersion keys (`disp_stand_stand` and others) and `hit_probability_factor` are read too; they are
`characters-scope` CH-20's [B10d].

The crosshair: `[hud_cursor]` is read for `cross_length` 0.015, `min_radius` 0, `max_radius` 1,
`radius_lerp_speed` 0.08 and `cross_color` 0.7, 0.7, 0.7, 1; its `disp_scale` 0.08 is named in no program file
[B9, B9b, D12]. Zoom inertia reads six keys, each from a given section with a prefix when present there, else
from `[zoom_inertion_effector]` (`camera_move_epsilon` 0.03, `disp_min` 0, `speed_min` 0, `zoom_aim_disp_k` 0,
`zoom_aim_speed_k` 0, `delta_time` 2000) [B11e, D12d]; which section and prefix are given is **unestablished**.

### 1.5 Bullets

`[bullet_manager]` is read in full [B5, D5]: `tracer_width` 0.08, `tracer_length_max` 10, `tracer_length_min` 2,
`gravity_const` 9.81, `air_resistance_k` 0.4, `time_step` 33, `min_bullet_speed` 3, `collision_energy_min` 0.8,
`collision_energy_max` 0.5, `hit_probability_max_dist` 10, `whine_sounds` (six sounds, `level-sound-scope` S20)
and `explode_particles` (three effects). Tracer colours are read from `[tracers_color_table]` as `color_0`,
`color_1`, … while present: five colours [B11j, D5b]; a weapon may name one with `tracers` and
`tracers_color_ID`, an ammunition with `tracer_color_ID` (each optional and absent from the data) [B2, B4, B13].

**Hit probability.** A weapon reads `hit_probability_<difficulty>` for the four difficulties, each optional with
a default [B10b]; the player reads `hit_probability_<difficulty>` and `actor_immunities_<difficulty>` for the
current difficulty [B10c]. What the probability decides (believed: whether another character's bullet may hit
the player) is **unestablished** (WP-6).

### 1.6 Wear and misfires

Every weapon has `misfire_probability` and `condition_shot_dec` [D16]; the program also reads
`misfire_condition_k` (optional) [B2]. Ammunition has `impair` [D7d] (believed a wear factor). The jammed
weapon's HUD icon, tutorial threshold and script event are `hud-scope` 7 and 18 and `sav.md` [A1d].

### 1.7 Launchers, rockets and launched grenades

A weapon with a grenade launcher reads `launch_speed`, `grenade_flame_particles`, the `_g` and `_gl`
animations (idle, reload, shoot, draw, holster, idle while aiming) and `anim_switch_grenade_on` and `_off`,
`grenade_vel`, `grenade_bone` and `grenade_class` [B8c]. `grenade_launcher_status` is 0 in 53 weapons, 2 in 7 and
1 in 6 [D8d]; `grenade_class` is `ammo_vog-25, ammo_vog-25p` in 9 weapons and `ammo_m209` in 12 [D8b]. Launcher
ammunition names its launched object with `fake_grenade_name`: `ammo_vog-25` `wpn_fake_missile`, `ammo_vog-25p`
`wpn_fake_missile1`, `ammo_m209` `wpn_fake_missile2`; `ammo_og-7b` none [D8]. `wpn_rpg7` uses `ammo_og-7b` and
names its rocket `wpn_rpg7_missile` with `rocket_class` [D8c]; both naming keys are read [B8d].

A rocket reads `engine_present`, `engine_work_time`, `engine_impulse`, `engine_impulse_up`, `lights_enabled`,
`trail_light_color`, `trail_light_range`, and the optional `engine_particles`, `fly_particles` and
`snd_fly_sound` [B8]; `force_explode_time` and `jump_height` are read [B8b]. `engine_work_time` is 3000 for the
RPG-7's rocket and 5000 for the helicopter's; `force_explode_time` 30000 for the RPG-7's rocket and 10000 for the
launched grenades [D9d]. The helicopter reads its own weapon keys (rockets and machine gun, `use_rocket`,
`use_mgun`) [B11g]; its combat is not this area's.

### 1.8 Throwing

One reader holds the throw keys `force_min`, `force_const`, `force_max`, `force_grow_speed`, `destroy_time` and
the throw animations (`anim_show`, `anim_hide`, `anim_idle`, `anim_playing`, `anim_throw_begin`,
`anim_throw_idle`, `anim_throw_act`, `anim_throw_end`) [B7, B7c] (**believed** common to grenades and the bolt,
which have the same keys). Grenades also read `grenade_remove_time` and `detonation_threshold_hit` (both
optional) [B7b]. The data: `destroy_time` 3000 for the bolt and 2500 for the grenades, `force_min` 10,
`force_max` 30, `force_grow_speed` 3 for the bolt and 15 for the grenades [D9]; `detonation_threshold_hit` 200 in
`grenade_f1` and `grenade_gd-05`, absent in `grenade_rgd5` [D9c].

### 1.9 Explosions

One reader (**believed** shared by grenades, rockets, launched grenades and explosive objects, which all have
its keys [V1]) reads `blast`, `blast_r`,
`blast_impulse`, `frags`, `frags_r`, `frag_hit`, `frag_hit_impulse`, `hit_type_blast`, `hit_type_frag`,
`up_throw_factor`, `wm_size`, `explode_particles`, `light_color`, `light_range`, `light_time`,
`fragment_speed`, `snd_explode`, `explode_duration`, the camera effect of `[explode_effector]`, and the optional
`hide_in_explosion`, `explode_hide_duration` and `dynamic_explosion_particles` [B6]. `[explode_effector]` names
`[effector_explode_hit]`: the camera animation `camera_effects\shell_shock.anm`, no post-process file [D12c].
`[explosion_marks]` is read (`wallmarks` `wm\wm_grenade`, `dist` 0.5, `size` 0.6, `max_count` 5) [B6b,
D12b]; the data's `wallmark_section` is named nowhere in the program [B6c].

Values (`blast`, `blast_r`, `frags`, `frags_r`, `frag_hit`) [D9b]: `grenade_f1` 2, 8, 12, 20, 1.5;
`grenade_rgd5` 1.5, 8, 12, 15, 1.5; `grenade_gd-05` all 0; `wpn_rpg7_missile` 5, 10, 8, 25, 1.5;
`wpn_fake_missile` 2, 5, 3, 20, 1.5; `explosive_barrel` 1.5, 8, 5, 15, 0.75; `explosive_dinamit` 2, 5, 5, 8, 0.55.

**Explosive objects.** All six explosive sections inherit `[delayed_action_fuse]`: `condition_to_explode` 0,
`time_to_explode` 1, `set_timer_particles` `vehiclefx\exhaust_1` [D10, D10b]; the program reads the three [B11d]
(believed: once its condition falls to the threshold, the object burns for the time and then explodes).

### 1.10 Weapons on bodies

The program reads `attach_bone_name`, `attach_angle_offset`, `attach_position_offset`, `strap_bone0`,
`strap_bone1`, `strap_position`, `strap_orientation`, `holder_range_modifier` and `holder_fov_modifier` [B11h],
and with every item `control_inertion_factor`, `sprint_allowed` and `can_take` [B11i]. A weapon reads
`hand_dependence` and `single_handed` [B2].

### 1.11 Stationary guns

The 6 vehicle records of `all.spawn` are armoured carriers (two models) [D3]; both carrier files name
`stationary_mgun` as their gun (`[mounted_weapon_definition]` `wpn_section`) [D3b]. No record and no script
names the stationary gun or the mounted weapon (`lua_help.script` lists the class only) [D3c]. When the carriers'
gun fires is the vehicles' and scripts' (`physics-scope` PH-21).

### 1.12 Names not read, and read but absent

Of the 362 names of section 5, 44 are named nowhere in the program (section 5, row X) [B12]; **Disputed in
review:** 38, not 44: the hud aim offset (`zoom_offset`, `zoom_rotate_x`, `zoom_rotate_y`) is read with a prefix,
`grenade_` while a grenade launcher's grenade mode is on and `grenade_normal_` in normal mode when a further
condition holds (believed: a launcher is attached), else none; so `hud:grenade_zoom_offset`,
`hud:grenade_zoom_rotate_x`, `hud:grenade_zoom_rotate_y`, `hud:grenade_normal_zoom_offset`,
`hud:grenade_normal_zoom_rotate_x` and `hud:grenade_normal_zoom_rotate_y` are read; five editor keys
(`$spawn`, `$npc`, `GroupControlSection`, `discovery_dependency`, `scheduled`) are named in none of
`xrGame.dll`, `XR_3DA.exe` and `xrCore.dll` [B12b]; `cform` is read by `XR_3DA.exe` [B12c]; every other name is
named in the program [B12d]. The readers of this section read 13 keys that no section of the area has, so their
defaults always apply: `flame_particles_2`, `preffered_fire_mode`, `PDM_disp_crouch`, `PDM_disp_crouch_no_acc`,
`tracers`, `tracers_color_ID`, `silencer_flame_particles`, `k_ap`, `tracer_color_ID`, `k_air_resistance`,
`snd_playing`, `fly_particles`, `ironsight_zoom_factor` [B13]. The scope reader reads `ironsight_zoom_factor`,
`scope_zoom_factor` and `scope_texture`, the binoculars `max_zoom_factor` [B11f].

## 2. What the approved specs and other scopes cover

| Need | Coverage | Missing |
|---|---|---|
| Weapons' saved state (magazine, ammunition type, fire mode, addons, zoom, grenade mode) | `sav.md` 7.4, 15 (layouts); `narrowed-specs-scope` PS-7, PS-14, PS-15 (meanings, not approved) [A1, A2e] | what firing, reloading, zooming and the launcher do in play |
| Starting weapons, slots | `player-state` 3 (binoculars, bolt), `active-slot` (slot keys, grenade type, zoom wheel) [A1b, A1c] | the items' own behaviour once in the hands |
| Fire key | `console-key-bindings` (`wpn_fire`) [A3c] | the other weapon actions' effects |
| Hits on the player | `player-hits` (applying a hit, `fire_wound`, armour piercing) [A3] | the hit a bullet or explosion makes |
| Bullet materials | `material-pairs` (the strings of bullet pairs, marks) [A3b] | when a bullet uses them |
| Sounds | `level-sound-scope` S18, S19, S20 (waiting on weapons, not approved) [A2] | — (S18 – S20 take the sounds) |
| Physics | `physics-scope` PH-9 (hit impulses), PH-17 (throwing and launching), PH-18 (explosion impulses), not approved [A2b] | the hit, throw and explosion events they move bodies by |
| Characters | `characters-scope` CH-20 (stalkers' weapon use), CH-21 (hits, wounds) [A2c] | the weapon behaviour CH-20 drives |
| HUD | `hud-scope` 5, 6, 15, 16, 23, 26 [A2d] | weapon panel's, crosshair's, zoom picture's, grenade indicator's, first-person model's weapon inputs |

No approved specification covers weapons, bullets, explosions, grenades, dispersion, recoil or the knife [A3d].

## 3. Proposed specs

Names `WP-n`; target files under `docs/behavior/`. "AI/scripts" says whether the spec's behaviour needs character
AI or the shipped scripts to be observed in play. Each spec owns the names section 5 gives it.

| # | Title (file) | Covers | Depends on | AI/scripts | Size |
|---|---|---|---|---|---|
| WP-1 | Weapon states in the hands (`weapon-states.md`) | the states of a weapon held by the player (drawing, holstering, idle, idle while sprinting or aiming, firing, reloading, empty) and their changes; which hud animation each plays and how its length times the state; `sprint_allowed`, `control_inertion_factor`; the binoculars and the RPG-7 as weapons | `active-slot`, `player-state`, PS-7; `skeletal-motions` | no | M |
| WP-2 | Firing (`weapon-firing.md`) | `wpn_fire` press and release, `rpm`, fire modes (`fire_modes`, the preferred mode, `wpn_firemode_prev`/`_next`), bursts, the empty click, rounds spent per shot, two barrels (`anim_shoot_both`), the last shot; the shot's origin and direction, the parameters handed to a bullet (shot parameters with ammunition factors, 1.3) | WP-1, PS-7 | no for the player | M |
| WP-3 | Reloading and ammunition types (`weapon-reloading.md`) | `wpn_reload`, `wpn_next`; taking rounds from the inventory by `ammo_class`, reloading an empty or part-filled magazine, shotguns' cartridge-by-cartridge reload (`tri_state_reload`), `auto_spawn_ammo`, `can_be_unlimited` | WP-1, PS-7 | no | M |
| WP-4 | Shot dispersion (`weapon-dispersion.md`) | the angle a shot leaves within: `fire_dispersion_base`, the condition factor, `k_disp`, the silencer's factor, `dispersion_start`, the `PDM_*` keys, the player's `disp_*` keys (movement, acceleration, crouching, aiming), `min_radius`, `max_radius`; the value the crosshair's radius follows (HUD 6) | WP-2; `player-movement` | no | M |
| WP-5 | Recoil (`weapon-recoil.md`) | the camera's kick per shot and its relaxation: `cam_dispersion`, `cam_dispersion_inc`, `cam_dispertion_frac`, `cam_max_angle`, `cam_max_angle_horz`, `cam_step_angle_horz`, `cam_relax_speed`, `cam_relax_speed_ai`, the silencer's `cam_dispersion_k` | WP-2; `player-movement` (camera) | no | S |
| WP-6 | Bullet flight (`bullet-flight.md`) | a bullet's motion (`bullet_speed`, `k_dist`, `fire_distance`, gravity, air resistance, time step, minimum speed, the silencer's variants), shot pellets (`buck_shot`), what a bullet is tested against (level mesh, objects, bodies), aimed bullets (`use_aim_bullet`, `time_to_aim`), hit probability (`hit_probability_*`, `hit_probability_max_dist`) | WP-2, WP-4; `level-cform` | no for the player; AI for others' shots | L; splits into motion and the hit test with hit probability |
| WP-7 | Bullet impacts and hits (`bullet-impacts.md`) | at a contact: piercing (`k_pierce`) and ricochet (`collision_energy_min`, `_max`) by material, the hit made (power from `hit_power` per difficulty and `k_hit`, the silencer's factor, impulse `hit_impulse` × `k_impulse`, type, armour piercing), explosive rounds (`explosive`, the bullet `explode_particles`), the mark (`wm_size` with the material pair's marks) and the pair's particles | WP-6; `material-pairs`, `player-hits` | no for the player | L; splits into piercing and ricochet, and the hit with its mark |
| WP-8 | Tracers (`bullet-tracers.md`) | which bullets show a tracer (`tracer`, the optional colour keys), its width, length and colour (`[tracers_color_table]`) | WP-6 | no | S |
| WP-9 | Shot effects (`shot-effects.md`) | the muzzle flame, smoke and ejected shells (`flame_particles`, `smoke_particles`, `shell_particles`, the silencer's and the launcher's variants) at the hud model's `fire_bone`, `fire_point`, `fire_point2`, `shell_point`; the shot light (`light_*`, `light_disabled`, the silencer's variants) | WP-2; `particles-and-lights-scope`, `dynamic-lights` | no | M |
| WP-10 | Wear and misfires (`weapon-misfires.md`) | the condition lost per shot (`condition_shot_dec`, ammunition `impair`), the misfire chance (`misfire_probability`, `misfire_condition_k`), the jammed state and what clears it | WP-2, PS-7 | no | S |
| WP-11 | Zoom and aiming (`weapon-zoom.md`) | `wpn_zoom`, `zoom_enabled`, the zoom factor with and without a scope (`scope_zoom_factor`, the binoculars' `max_zoom_factor`, `wpn_zoom_inc`/`_dec`), the hud model's aim offset (`zoom_offset`, `zoom_rotate_x`/`_y`), zoomed idle, zoom inertia (`[zoom_inertion_effector]`), `holder_fov_modifier`, `holder_range_modifier` | WP-1, PS-14; `view-projection` | no | M |
| WP-12 | Launchers (`weapon-launchers.md`) | the grenade launcher: `wpn_func` switching to grenade mode and back, loading and firing launcher ammunition (`grenade_class`, `launch_speed`, `grenade_vel`, `grenade_bone`), its animations; the RPG-7's rocket (`rocket_class`) | WP-1, WP-2, WP-3, PS-14, PS-15 | no | M |
| WP-13 | Rockets and launched grenades (`rockets.md`) | the object fired by a launcher (`fake_grenade_name`, `rocket_class`): its engine (`engine_present`, `engine_work_time`), lights and trail, `jump_height`, exploding on contact or after `force_explode_time`, the fly sound | WP-12; PH-17 (its motion) | no; the helicopter's rockets need AI | M |
| WP-14 | Throwing in the hands (`throwing-hands.md`) | grenades and the bolt in the hands: showing, hiding, idle, the throw (press, hold, release with `anim_throw_*`), what comes next into the hands; the launch itself (force growth, point, direction) is PH-17's | WP-1, `active-slot`; PH-17 | no | M |
| WP-15 | When explosives explode (`explosion-triggers.md`) | a thrown grenade's fuse from `destroy_time` (with PH-17), a grenade set off by a hit (`detonation_threshold_hit`), explosive objects' delayed fuse (`[delayed_action_fuse]`: condition threshold, burning time, its particles), chains of explosions | WP-14; `player-hits` | no | S |
| WP-16 | Explosion damage (`explosion-damage.md`) | the blast (`blast`, `blast_r`, `hit_type_blast`) and fragments (`frags`, `frags_r`, `frag_hit`, `fragment_speed`, `hit_type_frag`) over `explode_duration`: what is hit, by how much, what shelters | WP-15; `level-cform`; PH-18 (impulses) | no | M |
| WP-17 | Explosion effects (`explosion-effects.md`) | the particles (`explode_particles`, `dynamic_explosion_particles`), light (`light_color`, `light_range`, `light_time`), marks (`[explosion_marks]`, `wm_size`), the camera effect (`[explode_effector]`), hiding the exploded object (`hide_in_explosion`, `explode_hide_duration`) | WP-15; `particles-and-lights-scope`, `hud-scope` 20 | no | S |
| WP-18 | Weapons on bodies (`weapon-attachment.md`) | where a weapon sits on a character, the player's third-person body included: `attach_*`, `strap_*`, `position`, `orientation`, `direction`, `fire_point`, `shell_point`, `hand_dependence`, `single_handed`, `animation_slot` (the body animations a holder plays) | `stalker-motions`, `character-bodies`; CH-20 | AI for characters | M |
| WP-19 | Stationary guns (`stationary-guns.md`) | `stationary_mgun` as the armoured carriers' gun and `mounted_weapon`: their keys, firing, recoil, effects | WP-2 – WP-9; PH-21 | scripts and AI | M |
| WP-20 | The knife (`knife.md`) | the two attacks (`wpn_fire` and the second action believed `wpn_zoom`), their animations, reach (`fire_distance`), hit (`hit_power`, `hit_power_2`, types `wound`, `wound_2`, impulses) | WP-1, WP-7 | no | S |
| WP-21 | Removal of dropped weapons (`weapon-removal.md`) | when a weapon or grenade lying in the level is removed (`weapon_remove_time`, `grenade_remove_time`) | PH-6 | AI (dropped by the dead) | S |

## 4. Order and what waits

Order, each step after the ones it depends on:

1. WP-1; then WP-2 and WP-3 (independent). With them the player draws, fires and reloads, with no bullets yet.
2. WP-4, WP-5, WP-6, WP-10, WP-11 (WP-6 after WP-4).
3. WP-7, WP-8, WP-9.
4. WP-14, WP-12; then WP-15, WP-13; then WP-16, WP-17.
5. WP-20, WP-21; WP-18, WP-19 (they need characters and vehicles).

Work that waits on them:

| Issue | Needs |
|---|---|
| #142 S19 weapons in hand (sound) | WP-1, WP-2, WP-3, WP-11, WP-12 |
| #143 S20 bullet impacts (sound) | WP-6, WP-7 |
| #141 S18 explosions and grenades (sound) | WP-14, WP-15, WP-16 |
| #173 HUD 6 crosshair | WP-4 |
| #193 HUD 23 grenade indicator | WP-14, WP-16 (what drives it is **unestablished**) |
| #172 HUD 5 weapon panel | WP-2 (fire modes), WP-3, WP-12 |
| #251 PS-7, #252 PS-14, #253 PS-15 | WP-2, WP-3, WP-10; WP-11, WP-12; WP-9, WP-4 (the silencer's effects) |
| #970 CH-20 stalker weapons | WP-1 – WP-7, WP-14, WP-18 |
| PH-17 throwing (`physics-scope`) | WP-13, WP-14 |
| PH-18 explosion impulses | WP-16 |
| CH-21 hits and wounds | WP-7, WP-16 |

## 5. Coverage

The universe: every key of the area's sections (`key:`, inherited keys included) and of their hud sections
(`hud:`), every key of the sections the area's readers name (`[bullet_manager]`, `[tracers_color_table]`,
`[explosion_marks]`, `[hud_cursor]`, `[explode_effector]`, `[delayed_action_fuse]`, `[zoom_inertion_effector]`),
and the player's dispersion keys (`actor:`): 362 names. Each name, per group of sections that has it, has
exactly one owner: a spec of section 3, an approved spec, a proposal of another scoping specification (`PS-n`,
`S-n`, `HUD n`, `PH-n`), or a boundary (`items`: inventory and objects; `trade`; `item hits`: hits on items;
`evaluation`: characters' item choice, `characters-scope`; `multiplayer`; `editor`: keys no game program names;
`loading`: prefetching), or **X**, named nowhere in the program. A name whose groups have different owners
carries its groups in parentheses [V1, V1b, V1c].

| Owner | Count | Names |
|---|---|---|
| WP-1 | 11 | `hud:anim_draw`, `hud:anim_draw_empty`, `hud:anim_hide (weapon)`, `hud:anim_holster`, `hud:anim_idle (weapon)`, `hud:anim_idle_1`, `hud:anim_idle_2`, `hud:anim_idle_aim`, `hud:anim_idle_sprint`, `key:control_inertion_factor`, `key:sprint_allowed` |
| WP-2 | 7 | `hud:anim_empty`, `hud:anim_shoot`, `hud:anim_shoot_1`, `hud:anim_shoot_both`, `hud:anim_shot_last`, `key:fire_modes`, `key:rpm (weapon)` |
| WP-3 | 11 | `hud:anim_add_cartridge`, `hud:anim_close`, `hud:anim_close_weapon`, `hud:anim_open_weapon`, `hud:anim_reload`, `hud:anim_reload_1`, `hud:anim_reload_empty`, `key:ammo_class (weapon)`, `key:auto_spawn_ammo`, `key:can_be_unlimited`, `key:tri_state_reload` |
| WP-4 | 18 | `actor:disp_accel_factor`, `actor:disp_aim`, `actor:disp_base`, `actor:disp_crouch_factor`, `actor:disp_crouch_no_acc_factor`, `actor:disp_vel_factor`, `key:PDM_disp_accel_factor`, `key:PDM_disp_base`, `key:PDM_disp_vel_factor`, `key:disp_crouch_factor`, `key:disp_vel_factor`, `key:dispersion_start`, `key:fire_dispersion_base (weapon)`, `key:fire_dispersion_base_k`, `key:fire_dispersion_condition_factor (weapon)`, `key:k_disp`, `key:max_radius`, `key:min_radius` |
| WP-5 | 9 | `key:cam_dispersion (weapon)`, `key:cam_dispersion_inc`, `key:cam_dispersion_k`, `key:cam_dispertion_frac`, `key:cam_max_angle (weapon)`, `key:cam_max_angle_horz (weapon)`, `key:cam_relax_speed (weapon)`, `key:cam_relax_speed_ai`, `key:cam_step_angle_horz (weapon)` |
| WP-6 | 18 | `[bullet_manager]:air_resistance_k`, `[bullet_manager]:gravity_const`, `[bullet_manager]:hit_probability_max_dist`, `[bullet_manager]:min_bullet_speed`, `[bullet_manager]:time_step`, `key:buck_shot`, `key:bullet_speed (weapon)`, `key:bullet_speed_k`, `key:fire_distance (weapon)`, `key:hit_probability_gd_master`, `key:hit_probability_gd_novice`, `key:hit_probability_gd_stalker`, `key:hit_probability_gd_veteran`, `key:k_dist`, `key:silencer_bullet_speed`, `key:silencer_fire_distance`, `key:time_to_aim`, `key:use_aim_bullet` |
| WP-7 | 14 | `[bullet_manager]:collision_energy_max`, `[bullet_manager]:collision_energy_min`, `[bullet_manager]:explode_particles`, `key:bullet_hit_power_k`, `key:explosive`, `key:hit_impulse (weapon)`, `key:hit_power (weapon)`, `key:hit_type (weapon)`, `key:k_hit`, `key:k_impulse`, `key:k_pierce`, `key:silencer_hit_impulse`, `key:silencer_hit_power`, `key:wm_size (ammo, launcher ammo, weapon)` |
| WP-8 | 9 | `[bullet_manager]:tracer_length_max`, `[bullet_manager]:tracer_length_min`, `[bullet_manager]:tracer_width`, `[tracers_color_table]:color_0`, `[tracers_color_table]:color_1`, `[tracers_color_table]:color_2`, `[tracers_color_table]:color_3`, `[tracers_color_table]:color_4`, `key:tracer` |
| WP-9 | 20 | `hud:fire_bone (weapon)`, `hud:fire_point (weapon)`, `hud:fire_point2`, `hud:shell_point`, `key:flame_particles (weapon)`, `key:grenade_flame_particles`, `key:light_color (weapon)`, `key:light_disabled`, `key:light_range (weapon)`, `key:light_time (weapon)`, `key:light_var_color (weapon)`, `key:light_var_range (weapon)`, `key:shell_particles (weapon)`, `key:silencer_light_color`, `key:silencer_light_range`, `key:silencer_light_time`, `key:silencer_light_var_color`, `key:silencer_light_var_range`, `key:silencer_smoke_particles`, `key:smoke_particles (weapon)` |
| WP-10 | 4 | `key:condition_shot_dec (weapon)`, `key:impair`, `key:misfire_condition_k`, `key:misfire_probability (weapon)` |
| WP-11 | 16 | `[zoom_inertion_effector]:camera_move_epsilon`, `[zoom_inertion_effector]:delta_time`, `[zoom_inertion_effector]:disp_min`, `[zoom_inertion_effector]:speed_min`, `[zoom_inertion_effector]:zoom_aim_disp_k`, `[zoom_inertion_effector]:zoom_aim_speed_k`, `hud:anim_zoomed_idle_1`, `hud:anim_zoomedidle_2`, `hud:zoom_offset`, `hud:zoom_rotate_x`, `hud:zoom_rotate_y`, `key:holder_fov_modifier`, `key:holder_range_modifier`, `key:max_zoom_factor`, `key:scope_zoom_factor`, `key:zoom_enabled` |
| WP-12 | 20 | `hud:anim_draw_g`, `hud:anim_draw_gl`, `hud:anim_holster_g`, `hud:anim_holster_gl`, `hud:anim_idle_g`, `hud:anim_idle_g_aim`, `hud:anim_idle_gl`, `hud:anim_idle_gl_aim`, `hud:anim_reload_g`, `hud:anim_reload_gl`, `hud:anim_shoot_g`, `hud:anim_shoot_gl`, `hud:anim_switch_grenade_off`, `hud:anim_switch_grenade_on`, `hud:grenade_bone`, `key:grenade_bone`, `key:grenade_class`, `key:grenade_vel`, `key:launch_speed`, `key:rocket_class` |
| WP-13 | 10 | `key:engine_particles`, `key:engine_present`, `key:engine_work_time`, `key:fake_grenade_name`, `key:force_explode_time`, `key:jump_height`, `key:lights_enabled`, `key:snd_fly_sound`, `key:trail_light_color`, `key:trail_light_range` |
| WP-14 | 10 | `hud:anim_hide (bolt, grenade)`, `hud:anim_idle (bolt, grenade)`, `hud:anim_playing`, `hud:anim_show`, `hud:anim_throw_act`, `hud:anim_throw_begin`, `hud:anim_throw_end`, `hud:anim_throw_idle`, `hud:fire_bone (bolt, grenade)`, `hud:fire_point (bolt, grenade)` |
| WP-15 | 7 | `[delayed_action_fuse]:condition_to_explode`, `[delayed_action_fuse]:set_timer_particles`, `[delayed_action_fuse]:time_to_explode`, `key:condition_to_explode`, `key:detonation_threshold_hit`, `key:set_timer_particles`, `key:time_to_explode` |
| WP-16 | 9 | `key:blast`, `key:blast_r`, `key:explode_duration`, `key:frag_hit`, `key:fragment_speed`, `key:frags`, `key:frags_r`, `key:hit_type_blast`, `key:hit_type_frag` |
| WP-17 | 13 | `[explode_effector]:effect_sect_name`, `[explosion_marks]:dist`, `[explosion_marks]:max_count`, `[explosion_marks]:size`, `[explosion_marks]:wallmarks`, `key:dynamic_explosion_particles`, `key:explode_hide_duration`, `key:explode_particles`, `key:hide_in_explosion`, `key:light_color (explosive, grenade, rocket)`, `key:light_range (explosive, grenade, rocket)`, `key:light_time (explosive, grenade, rocket)`, `key:wm_size (explosive, grenade, rocket)` |
| WP-18 | 16 | `key:animation_slot`, `key:attach_angle_offset`, `key:attach_bone_name`, `key:attach_position_offset`, `key:direction`, `key:fire_point`, `key:fire_point2`, `key:hand_dependence`, `key:orientation`, `key:position`, `key:shell_point (weapon)`, `key:single_handed`, `key:strap_bone0`, `key:strap_bone1`, `key:strap_orientation`, `key:strap_position` |
| WP-19 | 27 | `key:ammo_class (stationary)`, `key:bullet_speed (stationary)`, `key:cam_dispersion (stationary)`, `key:cam_max_angle (stationary)`, `key:cam_max_angle_horz (stationary)`, `key:cam_relax_speed (stationary)`, `key:cam_step_angle_horz (stationary)`, `key:condition_shot_dec (stationary)`, `key:fire_dispersion_base (stationary)`, `key:fire_dispersion_condition_factor (stationary)`, `key:fire_distance (stationary)`, `key:flame_particles (stationary)`, `key:hit_impulse (stationary)`, `key:hit_power (stationary)`, `key:hit_type (stationary)`, `key:light_color (stationary)`, `key:light_range (stationary)`, `key:light_time (stationary)`, `key:light_var_color (stationary)`, `key:light_var_range (stationary)`, `key:misfire_probability (stationary)`, `key:rpm (stationary)`, `key:shell_particles (stationary)`, `key:shell_point (stationary)`, `key:smoke_particles (stationary)`, `key:snd_shoot (stationary)`, `key:tracer_width` |
| WP-20 | 7 | `hud:anim_shoot1_end`, `hud:anim_shoot1_start`, `hud:anim_shoot2_end`, `hud:anim_shoot2_start`, `key:hit_impulse_2`, `key:hit_power_2`, `key:hit_type_2` |
| WP-21 | 2 | `key:grenade_remove_time`, `key:weapon_remove_time` |
| PS-7 | 3 | `key:ammo_elapsed`, `key:ammo_mag_size`, `key:box_size` |
| PS-15 | 12 | `key:grenade_launcher_name`, `key:grenade_launcher_status`, `key:grenade_launcher_x`, `key:grenade_launcher_y`, `key:scope_name`, `key:scope_status`, `key:scope_x`, `key:scope_y`, `key:silencer_name`, `key:silencer_status`, `key:silencer_x`, `key:silencer_y` |
| S18 | 2 | `key:snd_checkout`, `key:snd_explode` |
| S19 | 18 | `key:found_snd`, `key:snd_add_cartridge`, `key:snd_close`, `key:snd_close_weapon`, `key:snd_draw`, `key:snd_empty`, `key:snd_holster`, `key:snd_open_weapon`, `key:snd_reload`, `key:snd_reload_1`, `key:snd_reload_grenade`, `key:snd_shoot (weapon)`, `key:snd_shoot_duplet`, `key:snd_shoot_grenade`, `key:snd_silncer_shot`, `key:snd_switch`, `key:snd_zoomin`, `key:snd_zoomout` |
| S20 | 1 | `[bullet_manager]:whine_sounds` |
| HUD 2 | 2 | `hud:zoom_hide_crosshair`, `key:zoom_hide_crosshair` |
| HUD 6 | 5 | `[hud_cursor]:cross_color`, `[hud_cursor]:cross_length`, `[hud_cursor]:max_radius`, `[hud_cursor]:min_radius`, `[hud_cursor]:radius_lerp_speed` |
| HUD 15 | 1 | `key:scope_texture` |
| HUD 16 | 3 | `key:vis_frame_color`, `key:vis_frame_speed`, `key:vision_present` |
| HUD 26 | 5 | `hud:allow_inertion`, `hud:orientation`, `hud:position`, `hud:visual`, `key:hud` |
| PH-6 | 1 | `key:ph_mass (weapon)` |
| PH-17 | 12 | `hud:throw_dir`, `hud:throw_point`, `key:destroy_time`, `key:engine_impulse`, `key:engine_impulse_up`, `key:force_const`, `key:force_grow_speed`, `key:force_max`, `key:force_min`, `key:ph_mass (rocket)`, `key:throw_dir`, `key:throw_point` |
| PH-18 | 3 | `key:blast_impulse`, `key:frag_hit_impulse`, `key:up_throw_factor` |
| active-slot | 1 | `key:slot` |
| items | 12 | `key:can_take`, `key:cform`, `key:class`, `key:description`, `key:inv_grid_height`, `key:inv_grid_width`, `key:inv_grid_x`, `key:inv_grid_y`, `key:inv_name`, `key:inv_name_short`, `key:inv_weight`, `key:visual` |
| trade | 1 | `key:cost` |
| item hits | 1 | `key:immunities_sect` |
| evaluation | 2 | `key:ef_main_weapon_type`, `key:ef_weapon_type` |
| multiplayer | 4 | `key:kill_msg_height`, `key:kill_msg_width`, `key:kill_msg_x`, `key:kill_msg_y` |
| editor | 5 | `key:$npc`, `key:$spawn`, `key:GroupControlSection`, `key:discovery_dependency`, `key:scheduled` |
| loading | 1 | `key:$prefetch` |
| X | 44 | `[hud_cursor]:disp_scale`, `hud:grenade_normal_zoom_offset`, `hud:grenade_normal_zoom_rotate_x`, `hud:grenade_normal_zoom_rotate_y`, `hud:grenade_zoom_offset`, `hud:grenade_zoom_rotate_x`, `hud:grenade_zoom_rotate_y`, `hud:shell_dir`, `key:// should be deleted after update`, `key:PDM_crouch`, `key:PDM_crouch_no_acc`, `key:ammo_current`, `key:ammo_limit`, `key:angle_offset`, `key:auto_attach`, `key:blast_impulse_factor`, `key:bone_name`, `key:disp_jump_factor`, `key:engine_f`, `key:engine_u`, `key:fire_dispersion`, `key:fire_dispersion_add`, `key:fire_dispersion_relax`, `key:fragment_tracer_max_length`, `key:lens_texture`, `key:lens_texture_h`, `key:lens_texture_w`, `key:lens_texture_x`, `key:lens_texture_y`, `key:normal`, `key:position_offset`, `key:rpm_empty_click`, `key:shell_dir`, `key:show_ammo`, `key:snd_gyro`, `key:snd_shoot1`, `key:snd_shoot2`, `key:snd_shoot3`, `key:snd_shoot_1`, `key:startup_ammo`, `key:tracer_start_length`, `key:tracer_trail_scale`, `key:wallmark_section`, `key:weapon_class` |

`snd_fly_sound` (the rocket's flight sound) is WP-13's: `level-sound-scope` S18 names no flight sound. The
keys read but absent from the data (1.12) belong to the spec that owns their reader's neighbours: `tracers`,
`tracers_color_ID`, `tracer_color_ID` WP-8; `k_ap`, `k_air_resistance` WP-7 and WP-6; `preffered_fire_mode`
WP-2; `PDM_disp_crouch`, `PDM_disp_crouch_no_acc` WP-4; `flame_particles_2`, `silencer_flame_particles` WP-9;
`ironsight_zoom_factor` WP-11; `snd_playing` WP-14; `fly_particles` WP-13.

**Disputed in review:** row X wrongly holds six names that are read (see 1.12): `hud:grenade_normal_zoom_offset`,
`hud:grenade_normal_zoom_rotate_x`, `hud:grenade_normal_zoom_rotate_y`, `hud:grenade_zoom_offset`,
`hud:grenade_zoom_rotate_x`, `hud:grenade_zoom_rotate_y`; they belong with the launcher's hud keys (WP-12) or the
aim offset (WP-11), and row X has 38 names.

## 6. Unestablished

- What each value of `hit_power` applies to (believed the four game difficulties) (WP-7).
- Which prefixed readings a silencer's case makes (believed the shot parameters and the shot light) (WP-2,
  WP-9).
- What the hit probability decides, and for whom (believed: whether others' bullets may hit the player) (WP-6).
- Which section and prefix zoom inertia's keys are read from before falling back to
  `[zoom_inertion_effector]` (WP-11).
- The meaning of a weapon's `min_radius` and `max_radius` (believed the crosshair's bounds) (WP-4).
- That grenades and the bolt share one reader of the throw keys (believed from their equal keys) (WP-14).
- The meaning of `fire_modes` values (believed shots per pull, −1 automatic) and of `impair` (believed a wear
  factor) (WP-2, WP-10).
- What `wpn_func` does and the knife's second attack's action (believed the launcher's switch, `wpn_zoom`)
  (WP-12, WP-20).
- How explosive objects' delayed fuse works (believed: burning for `time_to_explode` once the condition falls to
  `condition_to_explode`) (WP-15).
- What drives the grenade indicator (HUD 23).

## Gaps found in review

- The helicopter's weapons have no owner: `all.spawn` holds 27 helicopter records (`C_HLCP_S`), and the helicopter
  reads its own rocket and machine-gun keys (`use_rocket`, `use_mgun`, the attack distances, the time between
  rocket attacks); neither a WP spec nor another scope (PH-21 covers only its crash) takes their firing.
- The hud aim-offset reader also reads `zoom_rotate_time` (optional, absent from the data); it is missing from
  1.12's list of keys read but absent and from section 5's note on their owners (believed WP-11).
- `cam_dispersion_inc` is optional (0 when absent); 1.4 does not say so.
- Which spec owns the grenade launcher's prefixed aim offsets (`grenade_`, `grenade_normal_`) and when each
  prefix applies is not proposed (WP-11 or WP-12).

## 7. Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (later archives win); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCore.dll`.
- Data examined: the configuration tree from `config\system.ltx` (all sections of the area, their hud sections,
  `[bullet_manager]`, `[tracers_color_table]`, `[explosion_marks]`, `[hud_cursor]`, `[explode_effector]`,
  `[effector_explode_hit]`, `[delayed_action_fuse]`, `[zoom_inertion_effector]`, `[actor]`), the raw weapon files
  `config\weapons\*.ltx`, `config\default_controls.ltx`, the armoured carriers' files under
  `config\models\vehicles\`, `spawns\all.spawn` (all records), `scripts\*.script` (names searched); the approved
  specifications and scoping specifications listed above.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation with Ghidra, indexed by the string
  literals each function uses) of the readers of the area's configuration: weapons, magazine weapons, grenade
  launchers, scopes and silencers, shot parameters and the shot light, ammunition, bullets, tracers, explosives,
  throwables, grenades, rockets, the fuse, zoom inertia, the crosshair, the player's dispersion and difficulty
  keys, the knife, shotguns, binoculars, attachment, the helicopter; the object factory's class ids; constants
  read from the binary; the strings of `bin\xrGame.dll`, `bin\XR_3DA.exe` and `bin\xrCore.dll`. No execution or
  debugging; the game was not run. The checks in `checks/weapons-scope/` reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.
