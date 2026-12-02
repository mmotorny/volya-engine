# Bullet flight

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of bullets in flight: a
bullet's motion (`bullet_speed`, `k_dist`, `fire_distance`, gravity, air resistance, the time step, the minimum
speed, the silencer's variants), shot pellets (`buck_shot`), what a bullet is tested against (the level mesh,
objects and their bodies) and the contacts it makes, aimed bullets (`use_aim_bullet`, `time_to_aim`) and the hit
probability (`hit_probability_*`, `hit_probability_max_dist`). It is WP-6 of `docs/behavior/weapons-scope.md`
(section 3) and owns the names section 5 gives WP-6.

Builds on (not repeated):

- `docs/behavior/weapon-firing.md` (cited as `WF`): the shot, the trace and the round (4.2), the bullet's
  parameters (6.2), the shot parameters and the silencer case (6.3).
- `docs/behavior/weapon-dispersion.md` (`WD`): the bullet's direction (2).
- `docs/formats/level-cform.md` (`LC`): the level mesh, its bounding box (2.1), game materials and the triangle
  materials after loading (3).
- `docs/behavior/particle-collision.md` (`PC`): the front-side triangle test (3.2) and the objects a ray tests,
  with the bone-element tests of their collision forms (3.3).
- `docs/behavior/original-determinism.md` (`OD`): the frame loop and the secondary pass (3.1), the level jobs
  (3.3), the shared generator (2.2).
- `docs/behavior/active-slot.md`: single play is game type 1.
- `docs/behavior/console-commands.md`: `g_game_difficulty` (`gd_novice` 0, `gd_stalker` 1, `gd_veteran` 2,
  `gd_master` 3).
- `docs/behavior/script-api-engine-services.md`: `time_global()`, the device's global timer.
- `docs/formats/character-descriptions.md`: `hit_probability_factor`.
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- A **bullet** is one projectile made by `WF` 6.2 or by one of the other makers of 1.1. Its **holder** and
  **weapon** are the objects whose ids it carries (`WF` 6.2). The **player** is the player's character. A
  **stalker** is a character of the stalkers' kind (CH).
- **Single play** is game type 1. Unless said otherwise, arithmetic is in single precision.
- Owners of related behaviour: what happens at a contact (piercing, ricochet, stopping, the hit, the mark and
  effects) WP-7; tracers WP-8; the knife WP-20; explosions and their fragments WP-16; stationary guns WP-19; the
  whine sounds S20 (`level-sound-scope`); how a hit is applied to a creature CH and `player-hits`; stalkers'
  shooting CH-20.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll` and the game
  data); the game was not run. Inferred statements are marked **believed**; what could not be established is
  marked **unestablished**. Bracketed ids are checks in `checks/bullet-flight/checks.py` of the dirty workspace
  (`python3 -I checks.py`; `setup.py` there prepares the engine's decompiled code first).

## 1. Bullets

### 1.1 Who makes them

Bullets are made by three makers [B1b]:

- the shot routine of `WF` 4.2 and 6.2, used by the firearms and also by helicopters, stationary and mounted guns
  and car weapons;
- the knife's strike (WP-20);
- an explosion, which makes `frags` bullets (its fragments; WP-16).

Every bullet then flies as this specification says, whoever made it.

### 1.2 A bullet's state

A new bullet holds [B1]:

| Value | At creation |
|---|---|
| position | the origin handed |
| direction | the direction handed (`WF` 6.2), made a unit vector |
| speed, start speed | both the speed handed (for a shot: `bullet_speed`, `WF` 6.2 and 6.3) |
| flown distance | 0 |
| greatest distance | as handed (for a shot: `k_dist` × `fire_distance`, `WF` 6.2) |
| the holder's and the weapon's ids, the hit type, power, impulse, the round's values (`WF` 6.2) | as handed |
| aimed flag | as handed (`WF` 6.2; section 6) |
| firing frame | the device's frame number when the bullet is made |
| ricochet mark | clear (section 3) |

A shot's `buck_shot` bullets (`WF` 4.2) are independent bullets: each has its own direction (`WD` 2.1) and every
other value of the table alike; nothing else in the flight treats them as a group [D1e].

### 1.3 Settings

`[bullet_manager]` is read at the end of each level's loading, after the bullet list and the unhanded contacts
and removals are cleared [M1, M1b]:

| Key | Read as | Value |
|---|---|---|
| `time_step` | unsigned integer, milliseconds | 33 |
| `gravity_const` | float, m/s² | 9.81 |
| `air_resistance_k` | float | 0.4 |
| `min_bullet_speed` | float, m/s | 3.0 |
| `hit_probability_max_dist` | float, m | 10 |

## 2. The update

### 2.1 When it runs

Each frame the level's frame update does, in this order [M2b]:

1. **Hand-over**: the contacts and removals recorded by the previous bullet update are handed over (2.3, 5.4);
   then a copy of the bullet list is kept for drawing tracers (WP-8) [M3b].
2. Later in the same frame update the **bullet update** (2.2) is queued as one of the level jobs of the frame's
   secondary pass (`OD` 3.3; its AI flag 0x20 is set initially) and so runs on the secondary thread or, after
   drawing, on the main thread (`OD` 3.1). With the flag clear it runs in place instead.

So a contact found in frame *F* is handed to WP-7 at the start of frame *F* + 1's level update. Making a bullet
and the bullet update exclude each other (one lock) [M3].

### 2.2 Steps per frame

The bullet update [M2, M3]:

1. *t* = the milliseconds the device's global timer advanced in this frame (`time_global()`'s timer; 20 per frame
   in the device's fixed-step mode) + the kept remainder; *n* = *t* div `time_step`; the remainder *t* mod
   `time_step` is kept for the next update (unsigned integers).
2. The bullets are taken from the newest to the oldest. Each makes up to *m* steps (section 3), where *m* is
   - 1 when its firing frame is the current frame,
   - *n* − 1 when its firing frame is the previous frame and *n* > 0,
   - *n* otherwise.
3. A step that ends the bullet (3.5) records the bullet's removal; the bullet makes no further step.

So every bullet makes its first step in the frame it is fired, whatever the frame time; that step is taken back
from the next frame's count. Example [E3]: at a steady 16 ms per frame, *n* runs 0, 0, 1, 0, 1, … (one 33 ms step
about every second frame).

**Disputed in review:** the first step is taken back only when the next frame's *n* is above 0 (step 2's rule);
when that *n* is 0 nothing is taken back, and from the frame after on the bullet makes the full *n*, so it makes one
step more than its flight time accounts for.

### 2.3 Removal

A recorded removal takes the bullet out of the list at the next hand-over (2.1) [M3b]. When the level removes its
objects (leaving the level, loading a saved game), every bullet and every unhanded contact and removal is
discarded [M4], as when a level finishes loading (1.3); bullets are not saved (**believed**: nothing else of the bullet handling writes a saved game).

## 3. One step

### 3.1 The step's length

With *dt* = `time_step` × 0.001 s (0.033 s; the product formed in floating point and stored as single precision)
[S1]:

    s = speed × dt,  but at most  greatest distance − flown distance

### 3.2 The ray

The step first clears the bullet's ricochet mark, then casts one ray from the bullet's position along its
direction with length *s* [S1b, S2]:

1. **Level mesh**: every triangle of the level mesh the ray hits from its front side at a distance *t* with
   0 < *t* ≤ *s* (the test of `PC` 3.2, without its nearest-only choice: every such triangle counts) [S2b].
2. **Objects**: the objects `PC` 3.3 says a ray tests (collision forms of the skeleton kind; no object is
   excluded). Each is first offered to the **pre-test** of section 4; one that passes it adds a hit for every bone
   element the ray enters within *s* (the element tests of `PC` 3.3, every element entered, not only the nearest)
   [S2, S2c]. Every pre-test of the ray is made before any contact is handled [T1].
3. All hits are sorted by distance, nearest first (the order of equal distances is **unestablished**). Each in
   turn becomes a **contact**: it is added to the step's results and handled (section 5); after it, the next is
   taken only while the bullet's speed is at least `min_bullet_speed` and its ricochet mark is clear [S2, H4].

### 3.3 The distance moved

*a* = the distance of the last contact handled, when the step had contacts and that last contact was not an
ignored one (5.2); otherwise *a* = *s*. *a* is at least 0.001 m [S3].

So a bullet that pierces something (WP-7) moves in this step only up to the last thing it touched, not the whole
step; the step's time is spent all the same.

### 3.4 The stepped mark

After the ray the bullet is marked as having stepped (tracers are drawn only for such bullets, WP-8) [S3b]. If
WP-7 set the ricochet mark at a contact, the step ends here: the bullet does not move (its position and direction
are what WP-7 left), its flown distance does not grow, air resistance and gravity are not applied, and only 3.5's
speed test follows.

### 3.5 Motion

Otherwise, with **d₀** the direction at the start of the step [S4, S4b, S5, S5b, S5c]:

1. **position** ← position + **d₀** × *a* (the position as contacts of this step left it, WP-7);
   **flown distance** ← flown distance + *a*. If the flown distance is at or above the greatest distance, the
   bullet ends.
2. If the position is outside the level's bounding box (`LC` 2.1: the box of `level.cform`'s header) the bullet
   ends: *x* below the minimum or above the maximum, *y* below the minimum, *z* below the minimum or above the
   maximum. The maximum *y* is not tested: a bullet above the level does not end by the box.
3. **velocity** **v** = direction × speed (both as contacts of this step left them), then

       v ← v + v × (−(k × dt))
       v.y ← v.y − gravity_const × dt

   with *k* = `air_resistance_k` in single play. In other game types *k* = (the round's air resistance / start
   speed) × speed instead. The round's own air resistance (`k_air_resistance`, `WF` 4.2) is therefore unused in
   single play.
4. **speed** = √(*v.x*² + *v.y*² + *v.z*²) (the sum in single precision); **direction** = **v** / speed. The *x*
   component is divided by the root as held on the x87 unit, *y* and *z* by the stored single-precision speed
   (the same when the unit rounds to 24 bits; the precision on the secondary thread is **unestablished**).

Then, also after a ricochet (3.4): a speed below `min_bullet_speed` (strictly) ends the bullet [S5c].

So in single play each 33 ms step multiplies the speed by about 1 − 0.4 × 0.033 = 0.9868 and lets the bullet drop
under gravity, position first with the old velocity, then the velocity.

## 4. The pre-test and the hit probability

Every object the ray offers (3.2 step 2) passes this test or is skipped; a skipped object makes no contact in this
step.

### 4.1 The shooter

The object whose id is the bullet's holder id is skipped while the bullet's flown distance is below 3 m [T1].
(The test also requires the ricochet mark to be clear, which it always is here, 3.2.)

### 4.2 Which objects are tested further

Every other object passes at once, unless all of these hold [T1b]:

- it is a living creature (the player, a stalker, a monster or another creature kind) with health above 0;
- it is not the holder;
- its collision form is of the skeleton kind;
- it is the player (in single play), or it is a stalker.

Those (the living player and living stalkers) go on to 4.3.

### 4.3 The distance to the creature

The ray's line is tested against the bounding sphere of the creature's collision form (the sphere its bone test
checks first, `PC` 3.3), placed by the creature's transform [T1c]. If the line misses the sphere, or the sphere
lies wholly behind the ray's start, the creature is skipped. Otherwise *d* = the distance along the ray to the
point where it enters the sphere (where it leaves it, when the ray starts inside), at most *s*.

### 4.4 The player: hit probability

For the player [T2, T2b]:

1. *p* = the player's hit probability (below); *f* = 1, or the holder's `hit_probability_factor` when the holder
   is a stalker; *k* = 1.
2. If the bullet's weapon id names a weapon object (a firearm or the knife; stationary and mounted guns and
   helicopters are not): *p* = that weapon's `hit_probability_gd_novice` (whatever the difficulty) and
   *k* = min(1, (flown distance + *d*) / `hit_probability_max_dist`).
3. The **threshold** = (*k* × *p* + (1 − *k*)) × *f*. One draw *g* (0 … 32767) of the shared generator
   (`OD` 2.2): *u* = *g* × 3.0518509 × 10⁻⁵ (the single-precision value of 1/32767).
4. If *u* > threshold, the player is skipped: the bullet passes through it in this step.
5. Otherwise the player's bone elements are ray-tested at once, as 3.2 step 2 does: if the ray enters one, the
   player passes the pre-test (and is then tested again for its hits as every object is); if not, it is skipped.
6. A skip in step 4 or 5 requests a whine (4.6).

Values [T3, T3b, T3c, T3d]:

- A weapon reads `hit_probability_gd_novice`, `_gd_stalker`, `_gd_veteran` and `_gd_master` when it is loaded
  (each 1 when absent); this test reads only the `gd_novice` value. Every one of the 66 weapon sections has 0.20,
  0.30, 0.40 and 0.50.
- The **player's hit probability** is its section's `hit_probability_<difficulty>` for the current
  `g_game_difficulty` (`[actor]`: 0.20, 0.30, 0.40, 0.50 for `gd_novice` … `gd_master`), read when the player is
  loaded and whenever `g_game_difficulty` is set in single play. It applies only when the weapon id names no
  weapon.
- `hit_probability_factor` is the stalker's character value (`character-descriptions`, 1 when absent).

So the difficulty does not change the chance of a firearm's bullet reaching the player. Example [E2]: a stalker
(factor 1) firing any shipped weapon at the player: at flown distance + *d* = 0 the threshold is 1; with *d* = 5 m on the first step
it is 0.6; from 10 m on it is 0.2, so four bullets in five whose line crosses the player's sphere pass through.

### 4.5 Stalkers

For a living stalker other than the holder no probability applies: a whine is requested (4.6) and the stalker
passes the pre-test [T2c].

### 4.6 The whine

A whine is requested at the point bullet position + direction × *d*, with the holder as the sound's owner. It
plays only when `[bullet_manager]` lists whine sounds (six in the data), the bullet's own whine is not playing and
the bullet's hit type is 8 (`fire_wound`): one of the sounds, chosen by a draw of the shared generator, is played
there (the sound itself is S20's) [T4].

## 5. Contacts

### 5.1 The point

A contact's point is the bullet's position + its direction × the hit's distance, with the position and direction
as earlier contacts of the same step left them (WP-7) [H1].

### 5.2 Level triangles

A contact with a triangle of the level mesh uses the triangle's material (`LC` 3.3). When that material's
**factor 0** (the first float of its chunk 0x1003 in `gamemtl.xr`, `LC` 3.1) is 1 (|factor 0 − 1| < 10⁻⁵), the
contact is **ignored**: nothing is recorded and the bullet is not changed [H2]. Otherwise the contact is recorded
(5.4).

Data [H5]: factor 0 is 1 in `materials\glass`, `materials\water`, `materials\bush`, `materials\setka_rabica`,
`materials\fake`, `materials\fake_ladders` and `materials\death`, so bullets pass these unrecorded; for example
`materials\concrete` and `materials\metal` 0, `materials\grass` 0.2, `materials\tree_trunk` 0.6, `materials\wood`
0.7, `materials\wooden_board` 0.9, `materials\tin` and `materials\cloth` 0.98 (what the factor does at a recorded
contact is WP-7's).

### 5.3 Objects

A contact with an object's bone element uses the material of that bone (from the model's bone data). An object
without a skeletal model makes no contact (nothing is recorded, the bullet is not changed) [H3].

### 5.4 What is recorded

A recorded contact keeps the point, the triangle or the object and its bone, the material and a copy of the bullet
as it reached the contact; the impact response (WP-7) is applied at once and may change the bullet's speed,
direction and position, stop it (speed 0) or set its ricochet mark [H3, H3b]. The record is handed to WP-7's hit
and effects at the next hand-over (2.1) [M3b]. 3.2 step 3 says when the step's next contact follows.

## 6. Aimed bullets

The aimed flag is set by `WF` 6.2 (`use_aim_bullet` true, the holder is the player, and the first bullet or one at
least `time_to_aim` seconds after the weapon's previous bullet). The flight and the contacts never read it [A2b].
It travels with the hit the bullet makes (WP-7) in single play; in other game types the hit arrives without it
[A1]. Where the hit is applied [A1b]:

- the player's own hit handling clears it first (no effect);
- every other living creature's hit handling takes the factor of the hit bone for the hit's power from the
  **fourth** value of that bone's line in the creature's damage section (the section its `damage` key names), the
  first value when the line has fewer than four values, instead of the line's first value (what the factor does is
  CH's).

Data [A1c, A2]: `use_aim_bullet` is true in 50 weapon sections (each with `time_to_aim` 1.0) and false in 16
(among them `wpn_bm16` and `wpn_knife`). `stalker_damage` has four lines with a fourth value, `bip01_head` among
them, each `2.0, 0, 1.0, 5.0`: an aimed bullet in a stalker's head counts 5.0 instead of 2.0. Ten single-player
damage sections (stalkers' and monsters') have such lines; `actor_damage` has none.

## 7. Shot parameters used by the flight

- `bullet_speed` and `fire_distance` (shot parameters, `WF` 6.3) give the start speed and, with the round's
  `k_dist`, the greatest distance [D1c, D1d]. Data: `wpn_ak74` 900 m/s and 1000 m, `wpn_pm` 300 and 50,
  `wpn_svd` 850 and 1000, `wpn_bm16` 340 and 50, `wpn_toz34` 340 and 1000, `wpn_vintorez` 290 and 400,
  `wpn_gauss` 15000 and 1000, `wpn_knife` 1000 and 1.4; `fire_distance` is 50 in 20 weapon sections, 1000 in 16,
  400 in 12, 200 in 7, 100 in 4, 800 in 3, 600 in 2, 1.4 and 1 in one each. `k_dist` is 1 in 18 of the 28
  ammunition sections; `ammo_12x70_buck` 0.75, `ammo_12x76_dart` 2.5, `ammo_12x76_zhekan` and `ammo_9x18_pmm`
  1.5, `ammo_7.62x54_7h14` 1.25.
- **The silencer's variants**: `silencer_bullet_speed` and `silencer_fire_distance` (each in 40 weapon sections)
  are never read (`WF` 6.3) [D1]. In the silencer case the bullet speed is multiplied by the silencer's
  `bullet_speed_k` (`WF` 6.3; 0.8 in `wpn_addon_silencer`) and the greatest distance is unchanged [D1b].
- `buck_shot` is 10 in `ammo_12x70_buck`, 0 in the four launcher rounds and 1 in the other 23 ammunition sections
  [D1e]; each is one bullet (1.2).
- No ammunition section has `k_air_resistance` [D1d].

## 8. Examples

Single play, a shot level along +*x* with no contacts, step by step as section 3 (single-precision values) [E1]:

- `wpn_ak74` with `ammo_5.45x39_fmj` (900 m/s, greatest distance 1000 m): the first step moves 29.7 m and leaves
  888.12 m/s; the 45th step reaches 1000 m flown at *x* 999.945, *y* −8.550 (45 steps, 1.485 s of step time) and
  ends the bullet; its speed before that step was 501.68 m/s.
- `wpn_pm` (300 m/s, 50 m): the sixth step ends it at 50 m flown, 0.115 m below the line.
- `wpn_bm16` with `ammo_12x70_buck` (340 m/s, 0.75 × 50 = 37.5 m): each of the ten pellets ends with its fourth
  step.

## 9. Unestablished and believed

- Which objects the spatial pre-selection hands to the ray (`PC` 3.3: believed every collidable object whose
  region the ray passes).
- The order of contacts at exactly equal distances.
- The x87 precision on the secondary thread, which matters only for the rounding of the speed's square root and
  the *x* direction (3.5).
- That bullets are not saved (believed: only the level's removal of its objects touches the list besides the
  update and the hand-over).
- That a bullet fired in a frame is stepped in the same frame's update (believed: the bullet update runs after
  the main thread's frame update, in which shots are made, `OD` 3.1).
- What a recorded contact does to the bullet and what hit it makes (WP-7); the whine sounds (S20).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCDB.dll`.
- Data examined: the `system.ltx` tree (`[bullet_manager]`; the 66 single-player weapon sections' `bullet_speed`,
  `fire_distance`, `silencer_bullet_speed`, `silencer_fire_distance`, `use_aim_bullet`, `time_to_aim`,
  `hit_probability_gd_*`; the 28 ammunition sections' `k_dist`, `buck_shot`, `k_air_resistance`; `[actor]`;
  `wpn_addon_silencer`; the creatures' damage sections), `gamemtl.xr` (factor 0 of the 57 materials).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions and class layouts from run-time type information): the bullet handling's settings, making a
  bullet, the update and its step count, the step, the object pre-test with the hit probability, the contact
  handler, the hand-over, the level's frame update and object removal, the weapon's and the player's
  hit-probability reading, the character data's `hit_probability_factor`, the aimed flag in hits and the damage
  sections' reading; of `bin\XR_3DA.exe`: the object space's ray query, its result sort, the skeleton form's ray
  test, the object space's load (bounding box), the device's frame step; of `bin\xrCDB.dll`: the ray query's
  option-1 traversals and leaf. Constants read from the binaries. The flight examples were computed by emulating
  the step in single precision. No execution or debugging; the game was not run.
- The checks in `checks/bullet-flight/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The table of 1.2 omits the stepped mark (3.4): a new bullet starts with it clear, like every other mark (the aimed flag apart, which is set as handed).
