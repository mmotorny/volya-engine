# When explosives explode

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of what makes an explosive
explode: a thrown grenade's fuse (`destroy_time`), a grenade set off by a hit (`detonation_threshold_hit`), the
delayed fuse of explosive objects (`[delayed_action_fuse]`: the condition threshold, the burning time and its
particles), the explode event that every such trigger sends and what its arrival starts, and chains of explosions.
It is WP-15 of `docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-15. What an
explosion does (its blast and fragments, what they hit and by how much, how long it lasts) is WP-16's
(`explosion-damage`); its particles, light, marks, camera effect and the hiding of the exploded object are WP-17's
(`explosion-effects`); rockets and launched grenades exploding on contact or after `force_explode_time` are
WP-13's (`rockets`); the launch of a thrown object is PH-17's (`physics-scope`).

Builds on (not repeated):

- `docs/behavior/throwing-hands.md` (cited as `TH`): the throw (5.2), which sets the thrown grenade's destroy time,
  and the thrown grenade in the hands going hidden (6.2).
- `docs/behavior/player-hits.md` (`PH`): what a hit carries (2: type, power, source) and the numbering of hit types.
- `docs/behavior/script-api-physics-vehicles-helicopter-and-lamps.md` (`Y`): the script's `explode` (2.1), which
  sends the same explode event, and how its normal is found.
- `docs/behavior/level-placed-effects.md` (`LPE`) 5.2 and `docs/behavior/autosave-timing.md` (`AT`) 1, 2.3: the
  engine's scheduler, its passes and periods, and the world clock.
- `docs/behavior/weapon-states.md` (`WS`) 2: events sent to the game's server that come back to the object.
- `docs/behavior/script-api-engine-services.md` (`ES`): `time_global()` (milliseconds).
- `docs/formats/ltx-config.md`: reading keys; `docs/formats/sav.md` (`sav`) 7: what an item saves (its condition).

Conventions:

- An **explosive** is an object with an explosive part: the **grenades** (class ids `G_F1`, `G_RGD5`), the
  **explosive objects** (`II_EXPLO`) and the rockets (`G_RPG7`, `G_FAKE`) [C1, C1b]. The bolt (`II_BOLT`) is not
  an explosive. The two grenade class ids behave identically in everything below [C1c].
- An object's **position** is the origin of its transform; its **id** is its 16-bit object id. The id 65535 means
  "no object" (the initiator below starts with it) [E1c].
- **Local**: the object is controlled by this side of the game (**believed** always in single play, as in `WS`).
- The **game clock** is the world clock of `AT` 1 read in seconds (a 32-bit float), the same timer whose
  milliseconds are `time_global()`; both are taken once per frame [K1]. The **server time** is the level's server
  time: its client's timer in milliseconds plus two correction terms [K1b] (**believed** to run with
  `time_global()` in single play; their relation is **unestablished**).
- A hit is `PH` 2's: type *t* (numbered 0 … 10 as there: 6 `chemical_burn`, 7 `explosion`, 8 `fire_wound`, …),
  power *P*, source [F2c].
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll` and the
  game data); the game was not run. Inferred statements are marked **believed**; what could not be established is
  marked **unestablished**. Bracketed ids are checks in `checks/explosion-triggers/checks.py` of the dirty
  workspace (`python3 -I checks.py`).

## 1. The objects and their data

The single-player sections [D1, D3]:

| Section | Class id | Kind | In `all.spawn` |
|---|---|---|---|
| `grenade_f1`, `grenade_gd-05` | `G_F1` | grenade | 15 (`grenade_f1`), 0 |
| `grenade_rgd5` | `G_RGD5` | grenade | 3 |
| `explosive_barrel`, `explosive_barrel_low`, `explosive_dinamit`, `explosive_fuelcan`, `explosive_mobiltank`, `explosive_tank` | `II_EXPLO` | explosive object | 92, 16, 2, 17, 11, 1 |
| `wpn_rpg7_missile`, `helicopter_missile`, `wpn_fake_missile`, `wpn_fake_missile1`, `wpn_fake_missile2` | `G_RPG7`, `G_FAKE` | rocket (WP-13) | 0 |

Only explosive objects have the **delayed fuse** (section 4); grenades and rockets do not [C1b]. (The car has the
same fuse, set up from its own `time_to_explosion` in `car_definition`; it is outside this specification [V1].)

**The fuse's keys** [D1b, D1c]. The six explosive objects take `condition_to_explode`, `time_to_explode` and
`set_timer_particles` from their parent section `[delayed_action_fuse]` (none sets them itself), and no other
section has them:

| Key | `[delayed_action_fuse]` |
|---|---|
| `condition_to_explode` | `0.f` |
| `time_to_explode` | `1.f` (seconds) |
| `set_timer_particles` | `vehiclefx\exhaust_1` |

**Grenades** [D1d]: `destroy_time` 2500 (milliseconds) in all three; `detonation_threshold_hit` 200 in
`grenade_f1` and `grenade_gd-05`, absent in `grenade_rgd5` (then 100, section 3).

**What the explosions' hits are** (WP-16 makes them; the types decide which explosive objects they light, section
5) [D1e]:

| Section | `hit_type_blast` | `hit_type_frag` | `immunities_sect` |
|---|---|---|---|
| `explosive_barrel`, `explosive_barrel_low`, `explosive_fuelcan`, `explosive_mobiltank`, `explosive_tank` | `explosion` | `burn` | `<section>_immunities_sect` |
| `explosive_dinamit` | `chemical_burn` | `burn` | `dinamit_immunities_sect` |
| `grenade_f1`, `grenade_rgd5` | `explosion` | `fire_wound` | `sect_identity_immunities` |
| `grenade_gd-05` | `strike` | `fire_wound` | `sect_identity_immunities` |

**The explosive objects' immunity coefficients** (factors on a hit's power, section 4.2) [D2, F2b]: an item's eleven
coefficients, one per hit type, start at 1 and are read from the section its `immunities_sect` names (keys
`burn_immunity`, `shock_immunity`, `strike_immunity`, `wound_immunity`, `radiation_immunity`, `telepatic_immunity`,
`chemical_burn_immunity`, `explosion_immunity`, `fire_wound_immunity`, read without default; `physic_strike_wound_immunity`
optional, 1 when absent; `wound_2`'s is never read and stays 1). The values:

| Immunity section | `fire_wound` | `chemical_burn` | every other type |
|---|---|---|---|
| `explosive_barrel_immunities_sect`, `explosive_fuelcan_immunities_sect`, `explosive_mobiltank_immunities_sect`, `explosive_tank_immunities_sect` | 0.7 | 1 | 1 |
| `explosive_barrel_low_immunities_sect` | 5 | 1 | 1 |
| `dinamit_immunities_sect` | 0 | 1 | 0 (but `physic_strike` and `wound_2`: 1) |

(`immunities_sect` itself belongs to the item hits boundary of `weapons-scope` 5; it is shown here because the
fuse depends on it.)

## 2. The explode event

Every trigger of this specification ends by **sending the explode event**; an explosion starts only when the event
**arrives** [E1, E2]. The script's `explode` (`Y` 2.1) sends the same event.

### 2.1 Sending

The explosive finds a **normal** as `Y` 2.1 describes (a ray query from the object; (0, 1, 0) when it finds nothing
or finds an object) [E1]. Then, where the game is the server side (as `Y` 2.1: **believed** always in single play)
and only if the object is local, it sends **event 23** carrying [E1b]:

1. the **initiator**'s id: the id recorded in the explosive part if one is, else the object's own id;
2. the position given (each trigger below gives the object's position);
3. the normal;

and marks itself as having sent it. The recorded initiator starts as none (65535); recording an initiator stores
the id given [E1c].

### 2.2 Arrival

The game's server sends event 23 back to its clients (as event 19 of `WS` 2) [E1d]; when it comes back is
**unestablished** (**believed** within the next frames, as for event 19). The object's event handler passes it to
its explosive part (explosive objects and grenades alike) [E2c], which [E2, E2b]:

1. records the carried id as the explosion's initiator;
2. stores the position, raised by 0.1 in height, and the normal, and marks them as set;
3. starts the **explosion** (WP-16, WP-17);
4. sets the explosion's remaining time to the explosive's `explode_duration` (WP-16).

So the explosion is centred 0.1 above the position the trigger gave, and its initiator is the id the event carried.

## 3. Grenades

### 3.1 The thrown grenade's fuse

A grenade keeps a **destroy time** (milliseconds, compared with the server time), "none" unless set [G1, G1d]:

- **Set** at the throw (`TH` 5.2): to `time_global()` + `destroy_time` (2500 ms in the data), and the thrower's
  id is recorded as the explosion's initiator (section 2.1) [G1c].
- **Cleared** (none) when a holder takes the grenade, when the object is set up, and when a thrown grenade in the
  hands goes hidden (`TH` 6.2) [G1d]. So a fuse that has started is stopped by a holder taking the grenade; while
  the destroy time is set the grenade reports itself not useful (**believed**: so it is not offered to be taken)
  [G1e].

At each **scheduled update** of a grenade (section 6), after the general work of every item, if the grenade has no
holder, is visible, has a physics shell and the server time is at or past the destroy time [G1]:

1. the destroy time becomes none (so this happens once);
2. the grenade sends the explode event (2.1) with its own position [G1b].

The explosion's initiator is then the thrower (2.1, item 1). So a grenade explodes at the first scheduled update at
or after 2500 ms (server time) from the throw, once it is free (in flight or lying); a grenade still held or
taken back does not explode, and a grenade lying in the level without a throw (as those of `all.spawn`) has no
destroy time and never explodes by this rule.

**The bolt** shares this scheduled update and destroy time (`TH` 5.2 sets it to `time_global()` +
`destroy_time`, 3000 ms): at the same moment, under the same conditions, a local bolt asks for its own destruction
instead; it never explodes [G1, G1b] (what happens to it is PH-17's).

### 3.2 A grenade set off by a hit (`detonation_threshold_hit`)

`detonation_threshold_hit` is read when the grenade is loaded, optional, 100 when absent [G2c]. A hit arriving at
a grenade (a hit reaches an object's own hit entry [E2d]) is tested first [G2]: if all of

- its type is `explosion` (7),
- its power is above `detonation_threshold_hit` (strictly),
- no initiator is recorded, and
- the grenade's own id is 65535,

then the hit's source is recorded as initiator and the grenade sends the explode event at its position (as at the
end of its fuse, 3.1). Then the hit is handled as for any item.

The fourth condition tests the grenade's own object id [G2b]. Since 65535 is the id meaning no object, a grenade in
the level never has it (**believed**), so **a hit never sets a grenade off**: neither `grenade_f1`'s and
`grenade_gd-05`'s 200 nor `grenade_rgd5`'s default 100 has any effect.

A rocket's hit entry is the plain one of every physical object: a hit never sets a rocket off [G2d].

## 4. Explosive objects: the delayed fuse

### 4.1 The fuse and its set-up

The fuse of an explosive object has: **armed** and **burning** flags, a **time-only** flag, a **time** (seconds,
then the end time on the game clock), and a **threshold** (then a rate) (32-bit floats) [F1b].

When the object is loaded [F1]: the item's keys and the explosive's keys are read, the object's **condition** (its
item condition, 0 … 1, saved as `sav` 7) is marked as used, and the fuse is set up with *T* = `time_to_explode` and
*C* = `condition_to_explode` (both read without default). The set-up, which does nothing while the fuse is burning
[F1b]:

1. if |*T*| < 1e-7 (the 32-bit float `0x33D6BF95`): time 0 and threshold 0; otherwise time *T* and threshold *C*;
2. if |threshold| < 1e-7: the fuse is time-only;
3. the fuse is armed.

With the data (*T* = 1, *C* = 0) every explosive object's fuse is armed and time-only, with time 1 s and threshold
0.

### 4.2 Hits: the condition falls, the fuse is lit

A hit (type *t*, power *P*, source) arriving at an explosive object [F2, E2d]:

1. while the fuse is burning, *P* is taken as 0;
2. the hit is handled as for every physical object (its impulse and the rest: PH-9 and the item hits boundary),
   with that power;
3. the condition becomes condition − *I_t* · *P*, kept within 0 … 1 (*I_t* the object's immunity coefficient for
   *t*, section 1);
4. if the fuse is armed, not burning, and the condition is at or below the threshold, the fuse is **lit** (4.3).
   (The hit's source would be recorded as the initiator only when the object's own id is 65535, which it never
   is, **believed** as in 3.2; so the initiator stays none and the explosion's initiator is the object itself.)

With the data the threshold is 0, so the fuse is lit by the hit that brings the condition to 0, and also by any
later hit while the condition is 0 (even of power 0) and the fuse is armed and not burning.

### 4.3 Lighting and burning

Lighting the fuse, given the condition *c* [F1c]:

1. the fuse is burning;
2. the condition is changed by (threshold − *c*), kept within 0 … 1 (it becomes the threshold);
3. unless time-only, the rate becomes threshold / time;
4. the end time becomes the game clock + time (seconds, 32-bit float);
5. the fuse effect starts (4.5).

At each scheduled update of the object (section 6), after the general work of every item, while the fuse is
burning, the burning check runs with the current condition *c* [F3, F1d]:

- remaining = end time − game clock;
- time-only: due when remaining ≤ 0;
- otherwise: the condition is lowered to rate · remaining when it is above it (kept within 0 … 1), and the check is
  due when min(*c*, rate · remaining) ≤ 0 (that is, also when remaining ≤ 0, since hits no longer lower it);
- when due, the fuse is neither burning nor armed (it can never be lit again), and the object sends the explode
  event (2.1) with its own position, then stops every effect it started itself (4.5) [F3, F3b].

So with the data an explosive object explodes at its first scheduled update at or after 1 s (game clock) from the
hit that brought its condition to 0. While burning it ignores the power of further hits (their impulses still
apply) [F2].

### 4.4 Scheduling and saving

An explosive object stays scheduled while it is not destroyed, and also while destroyed if its fuse is burning
[F3e]. Besides the fuse's own steps above, the fuse's state is touched only when the object is made (all cleared),
in its hit entry, its scheduled update and that schedule test [F3f]: it is not part of what the object saves
(**believed**: `sav` 7 saves the condition, not the fuse), so after loading a save a fuse that was burning is
no longer burning: the object is made and loaded anew, which arms its fuse (4.1) (**believed**); an object saved
with condition 0 is lit by its next hit.

### 4.5 The fuse effect (`set_timer_particles`)

When the fuse is lit, `set_timer_particles` is read from the object's section (without default; with the data
`vehiclefx\exhaust_1`) and started on the object's particle player: direction up (0, 1, 0), with the object's own id
as sender, without a time limit [F3c]. The particle player plays it at each of its points: the bones (with
offsets) of the `particle_bones` section of the model's configuration, else one point at the model's root bone
[F3d]. When the fuse is due (4.3) every effect the object started with its own id as sender is stopped [F3, F3b].
How the effect looks and moves is WP-17's and the particle system's.

## 5. Chains of explosions

An explosion makes hits (WP-16: the blast of type `hit_type_blast`, the fragments of type `hit_type_frag`, with the
explosion's initiator). They reach explosives through their hit entries like any hit:

- **Explosive objects** lose condition by section 4.2 and, once at 0, explode 1 s later (4.3); their explosion's
  hits can light others in turn. A blast of type `explosion` or fragments of type `burn` lower the barrels', the fuel
  can's, the mobile tank's and the tank's condition by their full power (coefficient 1); `explosive_dinamit` (all
  coefficients 0 except `chemical_burn`, `physic_strike` and `wound_2`) loses condition only from those types, such
  as another `explosive_dinamit`'s blast (`chemical_burn`), never from bullets (`fire_wound`) or the other
  explosives' blasts and fragments [D1e, D2].
- **Grenades** and **rockets** are never set off by hits (3.2) [G2, G2d].

Each explosion of an explosive object in a chain has the object itself as initiator (4.2).

## 6. When the scheduled updates run

Grenades, the bolt and explosive objects are tasks of the engine's scheduler, with the general rule of `LPE` 5.2
[S1, S1b, S1c, S1d, S1e]:

- their configured interval is the default: minimum 20 ms, maximum 1000 ms; so *lo* = max(20, 30) = 30 and
  *hi* = (1000 + 1000) div 2 = 1000;
- the scale *s* = *d* · 0.005 (the 32-bit float `0x3BA3D70A`), *d* the distance from the camera position to the
  object's position;
- the period is *lo* + trunc((*hi* − *lo*) · *s*) (the product rounded to a 32-bit float, then truncated toward
  zero), kept within 30 … 1000 ms.

Test vectors [M1]:

| *d* (m) | 0 | 5 | 10 | 50 | 100 | 150 | 200 | 300 |
|---|---|---|---|---|---|---|---|---|
| period (ms) | 30 | 54 | 78 | 272 | 515 | 757 | 1000 | 1000 |

So a fuse that has run out is acted on up to one period late: up to 30 ms near the camera, up to 1 s at 200 m and
beyond.

## 7. Examples

**A thrown F1.** The player throws a `grenade_f1` at `time_global()` = *t* (`TH` 10): its destroy time is
*t* + 2500 and the player's id is its initiator. It flies and lands (PH-17). At the first scheduled update of the
grenade with server time ≥ *t* + 2500 (with the grenade 10 m from the camera, within 78 ms after) it sends event 23
with the player's id, its position and the normal; when the event comes back the explosion starts 0.1 above that
position, with the player as initiator (WP-16).

**A barrel shot** [M2]. An `explosive_barrel` (condition 1) takes three `fire_wound` hits of power 0.5 (power is
WP-7's): its condition becomes 0.65, 0.3, 0 (coefficient 0.7). The third hit lights the fuse: the
`vehiclefx\exhaust_1` effect starts, and the end time is the game clock + 1 s. At its first scheduled update at or
after that time the barrel sends event 23 with its own id as initiator, and the effect stops. An
`explosive_barrel_low` (coefficient 5) is lit by a single `fire_wound` hit of power 0.2 or more [M2b].

**A chain.** The barrel's blast (`explosion`) and fragments (`burn`) hit a neighbouring barrel; if they bring its
condition to 0 its fuse is lit and it explodes 1 s later, with itself as initiator. A grenade lying beside them is
not set off.

## 8. Relation to approved and scoping specifications

- `weapons-scope` 1.9 and 6 believe the fuse burns for `time_to_explode` once the condition falls to
  `condition_to_explode`: established (section 4), with the burning time on the game clock and the explosion at the
  next scheduled update [R1].
- `TH` 5.2 believes the holder's id passed to a thrown grenade is its explosion's initiator: established (3.1, 2.1)
  [R1b, G1c].
- `Y` 2.1 leaves what event 23 does unestablished: its arrival is section 2.2 [R1c].
- `weapons-scope` 1.8 and the WP-15 row name `detonation_threshold_hit` as a grenade set off by a hit: the test
  exists but never passes (3.2).
- `physics-scope`'s review gap ("their being set off by hits are assigned to no spec") is section 4 for explosive
  objects; their shells remain physics-scope's [R1e].

## 9. Unestablished and believed

- How the server time relates to `time_global()` in single play (believed equal) (conventions, 3.1).
- When event 23 comes back after it is sent (believed within the next frames) (2.2).
- That the event is sent where the game is the server side always in single play, and that the player's and the
  level's objects are local there (believed) (2.1).
- That no object in a level has the id 65535, so a hit never sets off a grenade and never records an explosive
  object's initiator (believed) (3.2, 4.2).
- That a grenade whose destroy time is set is not offered to be taken (believed) (3.1).
- That the fuse's state is not saved and how a burning fuse is left after loading (believed) (4.4).
- What the explosion itself does (WP-16, WP-17).

## Gaps found in review

- The car's fuse (the same delayed fuse, set up from `car_definition`'s `time_to_explosion`) is left outside this
  specification but assigned to no other: PH-21 (`vehicle-physics`) names `[car_definition]` without the car's
  explosion.
- What a thrown grenade's fuse does across saving and loading (whether its destroy time is kept, or cleared by the
  set-up of 3.1 so that a grenade in flight when saved never explodes) is not stated.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrNetServer.dll`.
- Data examined: the `system.ltx` tree (the sections of class `G_F1`, `G_RGD5`, `II_EXPLO`, the rockets,
  `[delayed_action_fuse]`, the immunity sections), `spawns\all.spawn` (record counts), the car's keys.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information): the object factory's classes, the explosive objects' and
  grenades' loaders, the fuse's set-up, lighting and burning check, the explosive objects' and grenades' hit entries
  and scheduled updates, the thrown objects' scheduled update and time-out, the destroy time's setters, the explode
  event's sending and arrival, the server's forwarding of events, the item immunities, the particle player's start,
  stop and points; of `bin\XR_3DA.exe` (decompilation): the device clocks, the object flags and id, the scheduler's
  default interval, scale and period; of `bin\xrNetServer.dll` (disassembly with objdump): the server time.
  Constants read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/explosion-triggers/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
