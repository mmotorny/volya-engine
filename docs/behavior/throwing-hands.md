# Throwing in the hands

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of grenades and the bolt
held in the player's hands: their hand states (showing, hiding, hidden, idle and its occasional variant), the
throw as the keys drive it (press, hold, release, with the `anim_throw_*` motions), what is thrown and what is
handed to the launch, what comes into the hands after a throw, putting a grenade away in the middle of a throw,
and the force indicator the throw drives. It is WP-14 of `docs/behavior/weapons-scope.md` (section 3) and owns
the names section 5 gives WP-14. The launch itself (the throw position and direction, how the force moves the
thrown object) is PH-17's (`physics-scope`); when a thrown object explodes or is removed is WP-15's and PH-17's.

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): hand states, requests and event 19 (2), playing a motion and
  its end report (3.2), the busy flag (4), the client update and the first-person model being active (3.2).
- `docs/behavior/active-slot.md` (`AS`): the item in the hands, take out and put away, free and putting away
  (3, 3.1), how actions reach the item in the hands (4.1), the grenade type and the after-throw rule (7).
- `docs/behavior/script-api-inventory.md` (`SI`): the activation request (4.1, steps cited as `SI` 4.1 step *n*).
- `docs/formats/skeletal-motions.md` and `docs/behavior/motion-playback.md` (`MP`): motions, their lengths and
  stored speeds, the lookup of a cycle by name (3.4).
- `docs/behavior/script-api-engine-services.md` (`ES`): `time_global()` and `time_delta` (milliseconds).
- `docs/behavior/console-misc-settings.md` (`CMS`): the player's cameras (camera 0 is the first-person camera).
- `docs/behavior/creature-vision.md`: a living entity is alive while its health is above 0.
- `docs/formats/ltx-config.md`: reading keys; `docs/formats/sav.md` (`sav`): what an item's record holds (7).

Conventions:

- A **throwable** is an object of class id `G_F1`, `G_RGD5` (the **grenades**) or `II_BOLT` (the **bolt**). The
  **player**, **hand state**, **request**, **event 19**, **busy flag**, **mixing**, **end report**, **receiver**
  and **client update** are those of `WS`. Action numbers: `wpn_next` 31, `wpn_fire` 32, `wpn_zoom` 33 (`WS` 4).
- A throwable keeps a **force** (a float), a **throw flag** (a release is wanted), a **constant-force flag**, a
  **state time** (milliseconds, section 2) and at most one **held object** (the object that will fly, 5.1).
- The **holder** is the object whose inventory holds the throwable. **Local**: the object is controlled by this
  side of the game (**believed** always for the player's items in single play: every request of `WS` needs it).
- Owners of related behaviour: the launch, the throw position and direction PH-17 (`physics-scope`); the fuse,
  `destroy_time`'s consequences and `detonation_threshold_hit` WP-15; `grenade_remove_time` WP-21; the
  indicator's layout and drawing HUD 23 (`hud-scope`); `snd_checkout` S18 (`level-sound-scope`); the grenade
  type (`wpn_next`) and the slot changes `AS` 7.
- An **assertion failure** ends the game with the error report of `console-log.md` (**believed**, as in `WS`).
- Statements are static (read from the shipped `bin\xrGame.dll` and `bin\XR_3DA.exe` and the game data); the
  game was not run. Inferred statements are marked **believed**; what could not be established is marked
  **unestablished**. Bracketed ids are checks in `checks/throwing-hands/checks.py` of the dirty workspace
  (`python3 -I checks.py`).

## 1. The items and their data

The object factory makes three kinds of objects for the class ids: `G_F1`, `G_RGD5` and `II_BOLT` [C1]. They
share one throwable behaviour; the two grenade kinds also share a grenade behaviour (with an explosive part), and
behave identically to each other; the bolt has a few differences of its own [C1b, C1c]. Everything below holds for
all three unless it names grenades or the bolt.

The single-player sections [C2]:

| Section | Class id | `slot` | Hud section |
|---|---|---|---|
| `grenade_f1` | `G_F1` | 3 | `grenade_f1_hud` |
| `grenade_gd-05` | `G_F1` | 3 | `grenade_gd-05_hud` |
| `grenade_rgd5` | `G_RGD5` | 3 | `grenade_rgd5_hud` |
| `bolt` | `II_BOLT` | 5 | `bolt_hud` |

**What is read** [R1, R1b, R1c]. From the item's section: `force_min`, `force_const`, `force_max`,
`force_grow_speed`, `destroy_time` (PH-17's, WP-15's), `snd_playing` only when the key exists; grenades also
`snd_checkout` (S18), `grenade_remove_time` and `detonation_threshold_hit` (WP-21, WP-15). From the hud section,
one motion name each (a single string, not a motion list as for weapons, `WS` 3.1): `anim_show`, `anim_hide`,
`anim_idle`, `anim_playing`, `anim_throw_begin`, `anim_throw_idle`, `anim_throw_act`, `anim_throw_end`. A missing
key is an error of reading the configuration (`ltx-config`). **Disputed in review:** not every listed key is
required: a missing `grenade_remove_time` gives 30000 and a missing `detonation_threshold_hit` gives 100.

A motion is played by looking up the cycle of that name in the first-person model (`MP` 3.4) and playing it as
`WS` 3.2 describes. Every hud section names `draw`, `holster_0`, `idle_0`, `idle_01`, `attack_0_begin`,
`attack_0_idle`, `attack_0_act`, `attack_0_end`, and every model has them [D1, D1b].

**Not read.** The hud sections' `fire_bone` and `fire_point` are read only when the hud item is a weapon, so
these items never read them (their other readers are the mounted guns' and the weapon section's own) [R2]. The
throwables read no `anim_idle_sprint` and have no sprinting idle; no throwable hud section has the key [R1, R3,
D1c]. No section of the data has `snd_playing` [D1c].

The data [D1d]:

| Section | `force_min` | `force_const` | `force_max` | `force_grow_speed` | `destroy_time` |
|---|---|---|---|---|---|
| `grenade_f1`, `grenade_gd-05`, `grenade_rgd5` | 10 | 25 | 30 | 15 | 2500 |
| `bolt` | 10 | 20 | 30 | 3 | 3000 |

## 2. Hand states

| Value | State | Motion (key) | Mixing | Busy flag | Section |
|---|---|---|---|---|---|
| 0 | hidden | none | | cleared | 3 |
| 1 | showing | `anim_show` | no | set | 3 |
| 2 | idle | `anim_idle` | yes | cleared | 3 |
| 3 | throw begin | `anim_throw_begin` | yes | set | 3, 5 |
| 4 | throw idle (holding) | `anim_throw_idle` | yes | unchanged | 3, 5 |
| 5 | throw act (letting go) | `anim_throw_act` | yes | set | 3, 5 |
| 6 | throw end | `anim_throw_end` | yes | set | 3, 6 |
| 7 | (no entry) | | | | |
| 8 | hiding | `anim_hide` | yes | set | 3 |
| 9 | playing | `anim_playing` | yes | unchanged | 3, 4 |

[S1, S1b, S1c] Every motion is played with the throwable as the receiver of its end report, and the report carries
the state that played it. The busy flag is the one of `WS` 4; no action handling of the throwables tests it [S1d].

**Switching** [S2]. When event 19 comes back with state *s* (`WS` 2), or when this specification says a state is
switched to **at once** (without a request or an event), the hand state becomes *s*, the **state time** becomes 0,
and the entry of *s* runs (section 3). A **request** (`WS` 2) records the next state and sends event 19 only when
the item is local and is not being destroyed [S2b]. The changes made at once by take out, put away and taking
by a holder (below) set the hand state without an entry and do not reset the state time [S3, S3c].

**Take out and put away** (`AS` 3.1, here with what else happens) [S3]:

| | Grenades | Bolt |
|---|---|---|
| Take out | any armed end report is cancelled; showing (1) is requested; then the hand and next state become idle (2) at once, without an entry, and the first-person model's hidden mark is cleared | showing (1) is requested; nothing else |
| Put away | section 7 first; then hiding (8) is requested (single play and game type 0; other game types hidden, 0); then the hand and next state become hidden (0) at once, without an entry, and the first-person model is marked hidden | hiding (8) is requested (other game types hidden, 0); nothing else |

A throwable is **free** when its hand state is hidden (0) and **putting away** when it is hiding (8) (`AS` 3.1)
[S3b]. So a bolt put away stays the item in the hands until its hiding motion has ended: 367 ms (`holster_0`,
section 8) after its hiding request has come back, at the first client update after that (section 4).

**Taken by a holder** (picked up, received): the throwable becomes invisible and disabled, and its hand and next
state become hidden (0) at once with the model marked hidden. When the object is set up (**believed**: each time
it is spawned) its hand state is hidden (0), the throw flag, the constant-force flag and the busy flag are
cleared, the force is 0 and it has no held object (section 5) [S3c]. Throwables save no hand state (`sav`:
grenades are saved as items, the bolt is never saved) [S3f]. Whether the first-person model is active is decided
as for weapons, when a holder takes the item (`WS` 3.2) [S3d].

**Sprinting** has no effect: a change of the player's sprint flag does nothing to a throwable (as for the knife,
`WS` 5.1) [S3e].

## 3. Entries

[S1b, S2c]

- **Hidden (0)**: any armed end report is cancelled and the first-person model is marked hidden; if it has a
  holder, the throwable is made invisible and disabled; the busy flag is cleared. Before this, a grenade that
  has been thrown runs section 6.2 [N1].
- **Showing (1)**: busy set; the show motion, without mixing.
- **Idle (2)**: busy cleared; the idle motion.
- **Throw begin (3)**: busy set; the **force** becomes `force_min`; the begin motion. A grenade first starts its
  `snd_checkout` sound at its centre (S18).
- **Throw idle (4)**: the throw idle motion.
- **Throw act (5)**: busy set; the throw flag is cleared; the act motion.
- **Throw end (6)**: busy set; the end motion.
- **Hiding (8)**: busy set; the hide motion.
- **Playing (9)**: the `snd_playing` sound starts at the throwable's position (none in the data, so nothing is
  heard); the playing motion.

## 4. The end handler and the client update

**End handler** (the end report of `WS` 3.2 arriving with the state that played the motion) [E1, E1b, E1c]:

| Reported state | Then |
|---|---|
| 1 showing | the throwable is made visible; idle (2) at once |
| 9 playing | idle (2) at once |
| 3 throw begin | a held object is spawned if needed (5.1); then throw act (5) is requested when the throw flag is set, else throw idle (4) |
| 5 throw act | the throw (5.2); then throw end (6) at once |
| 6 throw end | bolt: showing (1) at once (the next bolt is shown, 6.1); grenades: hidden (0) is requested (6.2) |
| 8 hiding | the throwable is made invisible; hidden (0) at once |
| 0, 2, 4 | nothing |

The idle and throw idle motions of every throwable loop (no stop at end), so they never report (section 8).

**Client update** of a throwable, in this order [U1, U1b]:

1. The state time grows by `time_delta` (`ES`, milliseconds of the frame).
2. An armed end report that is due is delivered (`WS` 3.2).
3. In idle (2) with a state time above 10000 ms: playing (9) at once. So after 10 s of idle the playing motion
   runs once (1501 to 1534 ms, section 8), then idle starts again with a new state time.
4. In throw idle (4): if the throw flag is set, throw act (5) is requested, in every client update until the
   request's event comes back (each one that comes back runs throw act's entry again, restarting its motion;
   how many is **unestablished**, as `WS` leaves when event 19 comes back); otherwise, if the holder is the
   player, the force grows by `time_delta` · `force_grow_speed` · 0.001 (32-bit float arithmetic, the
   milliseconds converted as an unsigned number) and is then kept within `force_min` … `force_max`. A holder
   other than the player does not change the force.

## 5. The keys and the throw

### 5.1 The actions

`wpn_fire` and `wpn_zoom` reach the item in the hands as `AS` 4.1 describes (presses and releases; the inventory
offers every action to the item in the active slot whatever its hand state) [A1c]. A throwable takes both and no
other action (a grenade then handles `wpn_next`, `AS` 7) [A1, A1b]:

| Action | Constant-force flag | Then |
|---|---|---|
| `wpn_fire` press | set | the throw flag is set; in idle (2), throw begin (3) is requested |
| `wpn_fire` release | set | nothing more |
| `wpn_zoom` press | cleared | the throw flag is cleared; in idle (2), throw begin (3) is requested; in throw idle (4), the throw flag is set again |
| `wpn_zoom` release | cleared | in idle (2), throw begin (3) or throw idle (4): the throw flag is set, and in throw idle (4) throw act (5) is requested; in other states nothing |

So:

- **`wpn_fire`** throws at once: begin, then (the throw flag being set at begin's end) act, at `force_const`.
- **`wpn_zoom`** throws by holding: its press starts the begin motion; held past the begin motion's end, the
  throwable waits in throw idle while the force grows from `force_min` toward `force_max`; its release lets go
  with the force reached. Released during the begin motion, it lets go at begin's end with `force_min`.
- Pressing `wpn_fire` while holding `wpn_zoom` in throw idle lets go at once with `force_const`.
- The constant-force flag stays as the last of these actions left it: it decides only the force of the next
  throw (5.2).

**The held object** (the object that will fly) [E1b, E1d, T2, T2b]. At the end of throw begin, if the throwable has no
held object, its holder is not itself a throwable, and it has no holder, or its holder is not a living entity, or
its holder is alive (health above 0), a new object of the throwable's own section is spawned with the throwable
as its parent; when that object comes to the throwable (event 1), it becomes the held object. The spawn happens
only while the item is not being destroyed and the game's server has a client (**believed** always in single
play) [T2c]. When the held object arrives is **unestablished** (the spawn goes through the game's server;
**believed** within the next frames, before the act motion ends).

### 5.2 The throw

At throw act's end [T1, T1b, T1c, T1d]:

1. **Bolt**: only with a held object (else the throw does nothing): the held object's destroy time becomes
   `time_global()` + `destroy_time` (WP-15, PH-17: what happens then) (divided by a factor that starts at 1 and
   that the program only ever sets to 1). **Grenades**: only with a held object and when the grenade has not been
   thrown yet (else nothing): the held grenade's destroy time becomes `time_global()` + `destroy_time` (its fuse,
   WP-15) and the holder's object id is passed to the held grenade's explosive part (**believed**: as the
   initiator of its explosion, WP-16).
2. The throw position and direction (PH-17) are handed to the held object, with its **force**: when the holder
   is the player, `force_const` if the constant-force flag is set, else the throwable's current force; any other
   holder supplies a force of its own (characters, CH-20). The throwable's force becomes `force_min`.
3. A local throwable with a holder sends event 3 for the held object; when it comes back, the object is no longer
   the held object and leaves the throwable (its launch: PH-17) [T2]. (Only on a side of the game whose server has
   no client is its destroy time set again there, to `time_global()` + `destroy_time`; **believed** never in
   single play [T2c].)
4. Grenades: the grenade is marked **thrown** (and its held grenade starts being processed). Bolt: a new held
   object is spawned at once (5.1, the same conditions as at the end of throw begin). **Disputed in review:** the
   bolt's spawn after a throw does not test the conditions of the end of throw begin (no held object, the holder
   not a throwable, the holder alive); only the spawn's own conditions apply (the item not being destroyed and the
   game's server having a client). The previous held object is still the held object at that moment (event 3 has
   not come back yet).

Then throw end (6) at once (section 4).

## 6. What comes next into the hands

### 6.1 The bolt

The bolt stays in the hands: throw end's end switches to showing (1) at once, which shows it again (the
`anim_show` motion, then idle); its next held object was spawned at the throw [E1, T1d].

### 6.2 Grenades

Throw end's end requests hidden (0). When a grenade that has been thrown enters hidden [N1, N1b, N1c, N1d, N1e]:

1. Its own destroy time is cleared (WP-15), and with a holder the after-throw rule of `AS` 7 runs: the grenade
   goes to the backpack (event 36 to the server), and the first backpack grenade of the same section, else the
   first backpack item whose section's `slot` is 3, if it is a grenade, is put into slot 3 (event 34 to the
   server); then slot 3 becomes the active and the pending slot.
2. Putting the next grenade into slot 3 happens while slot 3 is still the active slot (moving the thrown grenade
   to the backpack does not change the active slot), so it requests slot 3 (`AS` 7, first item), which takes the
   next grenade out (`SI` 4.1 step 4): it requests showing and becomes idle at once (section 2).
3. A local thrown grenade then writes the log line `Destroying local grenade[<id>][<frame>]` (its object id and
   `frame` of `ES`) and asks for its own destruction (event 8).

The server sends events 34 and 36 back to its client; when event 34 comes back the next grenade is put into its
slot again, which, while slot 3 is still active, takes it out once more (another showing request) [N1e].

So with grenades left, the next one is shown: its showing motion (`anim_show`, 367 ms for `grenade_f1`, 534 ms
for the others) and idle. Without a grenade in the backpack nothing is put into slot 3; the active slot stays 3
with an empty slot until the next inventory update makes the pending slot ("no slot") active (`AS` 3, 7):
the hands are empty.

## 7. Putting a grenade away during a throw

When a grenade is put away (`AS` 3.1) while it is local, not being destroyed and in throw begin (3), throw idle (4)
or throw act (5), and it has a held grenade, it is thrown first (5.2, so it is marked thrown): with the
force and constant-force flag as they are, except that when its owner is the player and the player is not alive
(health 0 or less) the constant-force flag is cleared and the force is 0 [P1, P1b]. Then the put away of section
2 follows. (Before that, any armed end report is cancelled, so throw act's end never comes; the thrown grenade
reaches hidden through its hiding motion, which then runs 6.2: the slot outcome is `AS` 7's.)

The bolt has no such rule: a bolt put away during a throw keeps its held object and is not thrown.

## 8. Motions and their timing

End-report delays (`WS` 3.2: 0 for a motion that does not stop at end) [D1b]:

| Hud section | show | hide | idle | playing | throw begin | throw idle | throw act | throw end |
|---|---|---|---|---|---|---|---|---|
| `grenade_f1_hud` | 367 | 367 | loops | 1534 | 850 | loops | 100 | 200 |
| `grenade_gd-05_hud` | 534 | 367 | loops | 1501 | 850 | loops | 317 | 434 |
| `grenade_rgd5_hud` | 534 | 367 | loops | 1501 | 850 | loops | 317 | 434 |
| `bolt_hud` | 567 | 367 | loops | 1534 | 334 | loops | 250 | 763 |

(milliseconds; the same in 32-bit and 64-bit arithmetic.)

## 9. The force indicator

The in-game window's drawing (**believed** each frame), while the current view object is the player, its active
camera is camera 0 (`CMS`), and, when the player uses a holder (a vehicle or a mounted gun), that holder passes two
tests of its own (**unestablished** which), lets the item in the player's active slot draw its interface [I1c, I1d].
A throwable does so only in throw idle (4) with the throw flag clear and held by the player: it sets the indicator's
progress to (force − `force_min`) / (`force_max` − `force_min`) (32-bit floats) and draws it [I1]. The indicator is
made once, at its first use, from the element `progress` of `config\ui\grenade.xml` (a missing file is an assertion
failure); its layout and appearance are HUD 23's [I1b, D1e]. So it shows the force growing from 0 (at `force_min`)
to 1 (at `force_max`) while `wpn_zoom` is held, and is not drawn in any other state, nor after the release (throw
flag set).

## 10. Example

The player holds a `grenade_f1` (idle). `wpn_zoom` press at time *t*: throw begin is requested; when the event
comes back, `snd_checkout` starts, the force is 10, `attack_0_begin` plays (850 ms). At its end a held grenade is
spawned and, `wpn_zoom` still held, throw idle is requested: `attack_0_idle` loops, the force grows by 15 per
second (with 16 ms frames, 0.24 per update) and the indicator fills; after 1.33 s it is 30 and stays there.
`wpn_zoom` release: throw act is requested, `attack_0_act` plays (100 ms); at its end the held grenade's fuse is
set to `time_global()` + 2500, it is launched with force 30 (PH-17), the force is 10 again, and `attack_0_end`
plays (200 ms). At its end hidden is requested; when it comes back the next F1 from the backpack is put into
slot 3 and taken out (`draw`, 367 ms, then `idle_0`), and the thrown grenade's item is destroyed.

The bolt with `wpn_fire`: throw begin (`attack_0_begin`, 334 ms); at its end throw act is requested at once
(the throw flag); `attack_0_act` (250 ms); the bolt is launched with force 20, its next held object spawned;
`attack_0_end` (763 ms); then `draw` (567 ms) and idle.

## 11. Relation to approved specifications

- `AS` 7 ("After a throw") says slot 3 becomes active and pending "without a request and without a take-out":
  the placement of the next grenade itself requests slot 3 while slot 3 is still active, which takes it out
  (6.2); and the take out repeats when the server returns event 34.
- `AS` 3.1 gives the bolt's hiding duration as dependent: it is its `holster_0` motion, 367 ms (section 2).
- `AS` 3.1 leaves a grenade put away mid-throw unestablished: section 7.
- `WS` 3.1 says `anim_idle_sprint` is otherwise read only for grenades and the bolt: the two other readers are
  the artefacts' (they read `artefact_spawn_zones` and `anim_activate`); throwables never read it [R3].
- `weapons-scope` 1.8 and 6 believe grenades and the bolt share one reader of the throw keys: established
  (section 1) [R1c]. `hud-scope` 23 leaves what drives the grenade indicator unestablished: section 9.

## 12. Unestablished and believed

- When event 19, event 1 and event 34 come back (`WS`, `AS`: believed within the next frames); how many throw act
  requests are sent before the first comes back (4).
- That the player's items are local in single play, and that the game's server has a client there (believed).
- What the in-game window's two tests of a holder are, and that its drawing runs every frame (believed) (9).
- That setting up a throwable happens each time it is spawned (believed) (2).
- That the holder's id passed to a thrown grenade is its explosion's initiator (believed) (5.2).
- That an assertion failure ends the game with the error report (believed).
- What happens to a thrown object after its launch (PH-17, WP-15).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`.
- Data examined: the `system.ltx` tree (the sections of class `G_F1`, `G_RGD5`, `II_BOLT` and their hud
  sections), the hud models' motion definitions (flags, stored speeds, key counts) decoded after
  `skeletal-motions.md`, `config\ui\grenade.xml`.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the object factory's classes for the three class
  ids, the throwables' and grenades' configuration readers, the hud value reader, the hand-state switch and every
  entry, the end handler, the client update, the action handling, take out, put away and taking by a holder, the
  spawn of the held object, the events that take and release it, the throw and its bolt and grenade variants, the
  thrown grenade's hidden state and the next grenade's placement, the inventory's action offer, activation and
  placement, the server's event forwarding, the force indicator and the in-game window's call of it; of
  `bin\XR_3DA.exe`: the object flags. Constants read from the binaries. No execution or debugging; the game was not
  run.
- The checks in `checks/throwing-hands/` reproduce every fact (`checks.py`; the data through
  `checks/weapon-states/data.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- What is read (section 1): the throwables' reader also reads `throw_point` and `throw_dir` from both the item's
  section and the hud section (PH-17's), and `ef_weapon_type` from the item's section when the key exists (−1
  when it does not); a grenade also has its explosive part read its keys from the item's section (WP-15, WP-16).
- Hidden entry of a thrown grenade (sections 3, 6.2): before step 1 of 6.2, the grenade's own physics shell, if
  it has one, is taken out of the simulation and deleted (`item-physics`).
- Client update (section 4): after step 2, every update also places the first-person model from the player's
  camera; this step is not described.
- Bolt held objects (5.1, 5.2): event 1 makes the arriving object the held object without testing for an existing
  one, and event 3 releases the named object whether or not it is still the held object (it clears the held
  object only when it is). So when the bolt's next object arrives before the thrown one's event 3 comes back, the
  thrown one is still released and the new one stays held; the order of the two is not established.
