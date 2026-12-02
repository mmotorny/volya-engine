# Weapons on bodies

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of where a weapon sits on the
character that holds it, the player's third-person body included: the weapon's offsets in the hand and on the back
(`position`, `orientation`, `strap_bone0`, `strap_bone1`, `strap_position`, `strap_orientation`), when a weapon is
strapped, which of the holder's bones carry it, how its transform follows them each frame, the keys `hand_dependence`,
`single_handed`, `direction` and `animation_slot`, the weapon section's points (`fire_point`, `fire_point2`,
`shell_point`) and the attachment keys (`attach_bone_name`, `attach_angle_offset`, `attach_position_offset`) of the
area's sections, and the torso motions the player's body plays for the item in its hands. It is WP-18 of
`docs/behavior/weapons-scope.md` (section 3) and owns the names section 5 gives WP-18. Stalkers at the Rookie Village
campfire appear only as the worked example (section 9).

Builds on (not repeated):

- `docs/behavior/weapon-states.md` (cited as `WS`): the weapon kinds, the hand states (2), the hud section.
- `docs/behavior/stalker-motions.md` (`SM`): a stalker's motion slots, the torso rules by the item in the hands
  (6.2 – 6.5), the queue of script animations and its entries' flags *a*, *b* (8.1), the state animations (11.3),
  the campfire example (12).
- `docs/behavior/character-bodies.md` (`CB`): the stalker's body and its spawning; `docs/behavior/character-items.md`
  (`CI`): items shown on the body, the holder's list of attached items (8.4), the corpse-model flag (8.3), the
  holder's drawing (8.5); `docs/behavior/torch.md` (`torch`) 6: an attached item's transform.
- `docs/behavior/shot-effects.md` (`SE`): the weapon section's world points (2.1) and the fire-point update (3.2).
- `docs/behavior/item-physics.md` (`IP`): an item leaving its holder (4.2), the transform update of other items (5.1).
- `docs/behavior/script-api-movement-sight-and-memory.md` (`X`): `set_item` (10.1), `weapon_strapped`,
  `weapon_unstrapped` and the object handler's state numbers (10.2), `animation_slot()` (10.3).
- `docs/behavior/script-api-object-binders.md` (`OB`) 5.1: the steps of spawning an object.
- `docs/behavior/throwing-hands.md` (`TH`) 2: the hand states of grenades and the bolt;
  `docs/behavior/weapon-reloading.md` (`WR`) 6: the cartridge-by-cartridge step; `docs/behavior/weapon-zoom.md`
  (`WZ`): the zoomed flag; `docs/behavior/active-slot.md` (`AS`): the slots (slot 0 the knife's);
  `docs/behavior/player-movement.md` (`PM`) 3: the movement state; `docs/behavior/player-cycle-lengths.md` (S10) 2:
  finding a cycle by name.
- `docs/behavior/object-visual-and-transform.md` (`OV`): an object's transform; `docs/formats/ltx-config.md`: keys.

Conventions:

- Matrices are in the row-vector convention of `OV`: a point **p** is mapped by [**p** 1] · *M*, a direction by
  [**d** 0] · *M*; rows 0 – 2 are the axes, row 3 the translation. × is the cross product. Arithmetic is IEEE single
  precision unless stated; `f32(x)` is *x* rounded to single precision.
- The **holder** of a weapon is its parent object (the character whose inventory holds it). The **weapon's
  transform** *X* is its object transform (`OV`). A bone's **model matrix** is its current matrix in its model's
  space (its row 3 the bone's position).
- **Frame**: the engine's frame counter; "once per frame" means at most once for each value of it.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**; **derived** marks a
  consequence of stated rules.
- Bracketed ids are the checks reproducing a statement: functions of `checks.py` in the dirty workspace's
  `checks/weapon-attachment/` (`python3 -I checks.py` runs them all).

## 1. Keys

### 1.1 Read when the weapon is created

The common weapon load of every weapon class (`SE` 2.1) reads [B2]:

- `hand_dependence`, a whole number, required;
- `single_handed`, a boolean, true when absent.

A weapon answers both through its own queries; an item that is not a weapon answers `hand_dependence` 1 [B2b, B2c].
`hand_dependence` chooses the direction bone (4.2); no other reader was found (**believed** its only use). No reader of
a weapon's `single_handed` answer was found (**believed** unused) [B7c].

### 1.2 Read when the weapon is spawned

Every weapon class's own engine reload of its section (`OB` 5.1, step 2) does, in this order [B1, B1b]:

1. the item's reload: among other things the attachment keys (1.5);
2. the **strapped mark** is cleared and the **can-strap flag** set;
3. `strap_bone0`, when present, is kept as the first strap bone's name, else the can-strap flag is cleared;
   `strap_bone1` likewise as the second's;
4. `position` (three numbers) and `orientation` (three numbers, degrees) give the **hold offset** *O*h (section 2);
5. the **strap offset** *O*s is set to a copy of *O*h; then, only when both `strap_position` and `strap_orientation`
   are present, *O*s is made from them (section 2); otherwise the can-strap flag is cleared.

So a weapon can be strapped exactly when its section has all four strap keys (**derived**). A three-number key is
read as up to three comma-separated numbers, the missing ones 0 (`SE` 2.1). `position` and `orientation` are read
without a presence test (required); every weapon has both (1.7).

A new weapon object starts with the strapped mark and the can-strap flag clear [B5b].

### 1.3 The weapon section's points

`fire_point`, `fire_point2` and `shell_point` of the weapon section are its **world points** (`SE` 2.1): they are
mapped by the weapon's transform when the weapon is not seen in first person (`SE` 3.2). That transform is the one of
section 5 while the weapon is held.

### 1.4 `animation_slot`

Every item with a first-person part (weapons, grenades, the bolt, artefacts) reads `animation_slot` (a whole number,
required) when it loads its section; `animation_slot()` answers it (`X` 10.3) [B7, B7d, D10]. Food, drinks and medicines
have no first-person part, so their `animation_slot` is not read [D10]. It selects the torso motions of the holder:
a stalker's by `SM` 6.2 – 6.4 and 11.3, the player's by section 7.

### 1.5 Attachment keys in this area

`attach_bone_name`, `attach_angle_offset` and `attach_position_offset` are read for every item as `CI` 8.2 states
(grenades and the bolt by the same item reload as weapons) [B1b, B1e, D7]. In this area the binoculars `wpn_binoc`, the
three grenade sections and the bolt have them; only `wpn_binoc` is in a holder's `attachable_items` (the stalkers'
list, `CI` 1), so grenades and the bolt are never attached (**derived**) [D7]. While a weapon is attached to its
holder (`CI` 8.4), its transform is the attachment's (`torch` 6) and the update of section 5 leaves it alone [B3b].

### 1.6 `direction`

`direction` is never read from the configuration: the name occurs in the program only as script property names and in
a script constant table [B7b]. 57 weapons have `direction = 0, 0, 1` [D5].

### 1.7 Values in the data

Over the 66 single-player weapon sections (`weapons-scope` 1.1) [D1, D1b, D2, D3, D4, D6]:

| Key | Values |
|---|---|
| `position` | in all 66 (e.g. `wpn_bm16` −0.026, −0.096, 0.045); **Disputed in review:** not all are offsets of a few centimetres: components reach 0.215 in magnitude (`wpn_ak74u` −0.026, −0.215, 0) |
| `orientation` | 0, 0, 0 in 57; 0, 30, 0 in 5 (`hunters_toz`, `wpn_bm16`, `wpn_bm16_arena`, `wpn_toz34`, `wpn_toz34_arena`); 0, 0, 1 in 2 (`wpn_pm`, `wpn_pm_arena`); 0, 90, 0 in `wpn_knife`; 0, −90, 70 in `wpn_binoc` |
| strap keys | all four in 47 weapons, none in the other 19 (classes `WP_BINOC`, `WP_HPSA`, `WP_KNIFE`, `WP_PM`, `WP_RG6`, `WP_USP45`, `WP_WALTH`); `strap_bone0` always `bip01_spine2`, `strap_bone1` always `bip01_spine1` |
| `strap_orientation` | −10, −5, 10 in 21; −15, −9, 110 in 21; −10, −3, 10 in 2; −25, −189, 65 in 2; −15, −189, 110 in 1 |
| `hand_dependence` | 1 in all 66 |
| `single_handed` | 0 in 50; 1 in 16 (the classes `WP_HPSA`, `WP_KNIFE`, `WP_PM`, `WP_USP45`, `WP_WALTH`) |
| `fire_point`, `fire_point2`, `shell_point` | in 66, 27 and 66 weapons |

`animation_slot` by class [D4, D10]:

| Slot | Classes |
|---|---|
| 1 | `WP_HPSA`, `WP_PM`, `WP_USP45`, `WP_WALTH` |
| 2 | `WP_AK74`, `WP_GROZA` (2 sections), `WP_LR300`, `WP_SVD`, `WP_SVU`, `WP_VAL`, `WP_VINT` |
| 3 | `WP_BM16` |
| 4 | `WP_RPG7` |
| 5 | `WP_KNIFE` |
| 7 | grenades (`G_F1`, `G_RGD5`), the bolt |
| 8 | `WP_GROZA` (3 sections) |
| 9 | `WP_SHOTG` |
| 10 | `WP_RG6` |
| 11 | artefacts (`ARTEFACT` 25 sections, `SCRPTART` 4) |
| 13 | `WP_BINOC` |

No section has slot 0 [D10].

## 2. The offsets

For three angles (*o*₀, *o*₁, *o*₂) in degrees, each is multiplied by `f32(π/180)` (0.017453292); with sx = sin *o*₀,
cx = cos *o*₀, sy = sin *o*₁, cy = cos *o*₁, sz = sin *o*₂, cz = cos *o*₂ (each rounded to single precision), and the
translation **t**, the offset *O* is [B1c, B1d]:

    O[0] = ( cz·cx − sz·sx·sy,   −sz·cy,   sz·cx·sy + cz·sx,   0 )
    O[1] = ( cz·sx·sy + sz·cx,    cy·cz,   sz·sx − cz·cx·sy,   0 )
    O[2] = ( −cy·sx,               sy,     cy·cx,              0 )
    O[3] = ( t,                                                1 )

This is the rotation of `CI` 8.2 and `torch` 6, but with the angles in degrees. The hold offset *O*h uses
`orientation` and `position`; the strap offset *O*s uses `strap_orientation` and `strap_position` [B1b].

`wpn_bm16` (rounded) [N1, N1b]:

| | *O*h | *O*s |
|---|---|---|
| row 0 | 1, 0, 0 | −0.3684, −0.9281, −0.0535 |
| row 1 | 0, 0.8660, −0.5 | 0.8938, −0.3378, −0.2949 |
| row 2 | 0, 0.5, 0.8660 | 0.2556, −0.1564, 0.9540 |
| row 3 | −0.026, −0.096, 0.045 | −0.26, −0.11, 0.15 |

## 3. The strapped mark

The strapped mark says the weapon hangs on its holder's back. It is set and cleared [B4e, B5, B5b, B5d]:

- by a stalker's bone query (4.1), each time it runs with a weapon in the stalker's active slot: set when the
  stalker's object handler's fact 2 holds, cleared otherwise;
- by `weapon_strapped()`, `weapon_unstrapped()` (`X` 10.2) and the stalker's torso rule's strapped test (`SM` 6.2), for
  the weapon in the active slot when it can be strapped and the handler's state is not 3 – 6: set to fact 2;
- cleared at the weapon's reload (1.2) and when it leaves its holder (5.4).

Fact 2 is a property the stalker's object handler keeps (**believed**: "the weapon is strapped", the property the
handler's strapping and unstrapping keep; its upkeep is CH-20's). The player's and the trader's bone queries never
touch the mark, so a weapon is never strapped on them (**derived**) [B5d]. `weapon_strapped()` is therefore the mark, read
after the refresh (`X` 10.2's "whether the weapon is strapped").

A stalker strapping a weapon that cannot be strapped is **believed** not to arise (`X` 10.1: such a target is replaced);
what its bone query would then look up is **unestablished**.

## 4. The holder's bones

### 4.1 Three bones per holder

The update (section 5) asks the holder for three bones of its model: an **origin** bone, a **direction** bone and an
**alternative** bone [B3d, B4, B4b, B4c, B4d, B4e, B4f]:

| Holder | Origin | Direction | Alternative |
|---|---|---|---|
| player | `weapon_bone0` of its section | `weapon_bone1` | `weapon_bone2` |
| stalker, weapon not strapped | `weapon_bone0` | `weapon_bone2` when the stalker's queue of script animations is not empty and its front entry's flag *a* is set (`SM` 8.1), else `weapon_bone1` | `weapon_bone2` |
| stalker, weapon strapped (below) | the weapon's `strap_bone0` | the weapon's `strap_bone1` | the weapon's `strap_bone1` |
| trader | `bip01_r_hand` | `bip01_l_finger1` | `bip01_r_finger2` |

- The player looks up its three bones in its model each time its model is set (**believed**: the step that runs when
  the model changes) [B4b]; a stalker when it is reinitialised at spawning (`OB` 5.1 step 4) [B4d]; the trader's names
  are fixed and looked up at each query [B4c].
- The stalker's strapped row applies when the item in its active slot is a weapon and the handler's fact 2 holds; the
  query then also sets the strapped mark (section 3). The strap bones are looked up in the stalker's model when the
  weapon differs from the one they were last looked up for [B4e].
- Monsters answer no bones [B4]; no monster holds a weapon in the data (**believed**), and what the update would do for
  one is **unestablished**.
- Values: every stalker section and the player's have `weapon_bone0` `bip01_r_finger1`, `weapon_bone1`
  `bip01_l_finger1`, `weapon_bone2` `bip01_r_finger11`; all 182 models that list `actors\stalker_animation` first have
  these bones and `bip01_spine1`, `bip01_spine2`; the trader's model has its three [D8, D8b].

### 4.2 Which bone gives the direction

The alternative bone replaces the direction bone when any holds [B3d, B4g]:

- the weapon's `hand_dependence` is 1;
- the weapon's hand state is reload (3, `WS` 2);
- the holder's health is not above 0 (**believed** its health: the value the player's motion update treats as dead).

Every weapon has `hand_dependence` 1 (1.7), so the direction bone is always the alternative (**derived**): from
`bip01_r_finger1` toward `bip01_r_finger11` for the player and unstrapped stalkers, from `bip01_r_hand` toward
`bip01_r_finger2` for the trader, from `bip01_spine2` toward `bip01_spine1` for a strapped weapon.

## 5. The transform update

### 5.1 When it runs

The weapon's transform update runs [B6, B6b, B6c, B5b]:

- when the weapon is drawn, before anything else: as its holder's item in the hands (`CI` 8.5) or as an object of its
  own;
- in the fire-point update, before the points (`SE` 3.2; this settles `SE`'s **believed**);
- in the launcher's grenade-point update (WP-12);
- when the weapon leaves its holder (`IP` 4.2 step 1; 5.4 here).

### 5.2 The steps

[B3, B3b, B3c, B3d]

1. If the frame is the one of the weapon's last update, nothing happens. Otherwise the frame is recorded.
2. Without a holder, nothing more happens.
3. A holder that is not a living being (an inventory box, a vehicle): in the single-player game (game type 1, and in
   type 0) nothing more happens; in other game types *X* := *O* · *X*holder, with *O* as in step 8.
4. A holder that is a stalker with the corpse-model flag set (`CI` 8.3): nothing more happens (the player and the
   trader never have it) [B5c].
5. A weapon in its holder's list of attached items (`CI` 8.4): nothing more happens.
6. The holder's three bones are asked for (4.1), the direction bone is chosen (4.2), and the holder's model's bones
   are computed.
7. With **p**o and **p**d the positions of the origin and direction bones in the model's space, **j** row 1 of the
   origin bone's model matrix, and *X*holder the holder's transform, the **hand matrix** *M* is made [B3e, B3f]:
   - **d** = **p**d − **p**o; if |**d**| < 10⁻⁷: *M* is *X*holder with its row 3 replaced by (**p**o, 1) (the
     model-space position, not carried into the world);
   - otherwise: **d** := **d** · sqrt(1 / (**d** · **d**)); **n** = **j** × **d** (not normalised);
     **u** = **d** × **n**, then **u** := **u** · sqrt(1 / (**u** · **u**)); the model-space matrix with rows
     (**n**, 0), (**u**, 0), (**d**, 0), (**p**o, 1) is carried by *X*holder: *M* = that matrix · *X*holder.
8. *X* := *O* · *M*, with *O* = *O*s while the strapped mark is set, else *O*h [B3g].

So the weapon's own z axis (its third row) runs along the line from the origin toward the direction bone, turned by
the offset's rotation, and its origin sits at the origin bone moved by the offset's translation (**derived**).

### 5.3 Consequences

- Only the update's callers move a held weapon: a weapon in a slot or the backpack that is not drawn keeps the
  transform it had last (**derived**).
- Steps 1 – 2: a second call in the same frame changes nothing, even when the mark changed in between (**derived**).

### 5.4 Leaving the holder

When a weapon leaves its holder, the item's leaving step runs first, whose transform update (`IP` 4.2 step 1) is this
section's (and uses the strapped mark as it stands); then the strapped mark is cleared and the update is asked again,
which in the same frame changes nothing (**derived**) [B5b]. So a strapped weapon a stalker drops starts from the
strap transform (**derived**). This settles `IP` 5.1.1 for weapons.

## 6. A stalker's torso by the item

The stalker's torso motions follow `SM` 6.2 – 6.5 with *s* the item's `animation_slot` (1.4), and its state
animations' weapon slot `SM` 11.3. The strapped test of `SM` 6.2 is the mark of section 3. Flag *a* of the script
animation entries, which `SM` 8.2 believed unused, chooses the direction bone (4.1) [B4f].

## 7. The player's torso by the item

The player's motion update picks the torso motion of the player's model from the item in its hands [P1 – P4]. It runs
in the player's scheduled update and when the player's model is set [P4]. Legs and head motions other than those named
here, and what is played while the player is dead, are not part of this specification.

### 7.1 The tables

For each posture prefix *p* — `norm` (standing), `cr` (crouched), `cl` (climbing) — the update keeps a **slot
table** for each slot *s* = 1 … 13, of 18 entries, each the cycle of that name in the model, or none (S10 2) [P1, P1b]:

| Entry | Name |
|---|---|
| 0 – 3 | *p*`_torso_`*s*`_aim_1`, `_aim_2`, `_aim_3`, `_escape_0` (the **movement row**) |
| 4 | *p*`_torso_`*s*`_aim_0` |
| 5, 6, 7 | `_holster_0`, `_draw_0`, `_drop_0` |
| 8, 9, 10 | `_reload_0`, `_reload_1`, `_reload_2` |
| 11, 12, 13, 14 | `_attack_1`, `_attack_0`, `_attack_1`, `_attack_2` |
| 15, 16, 17 | *p*`_all_`*s*`_attack_0`, `_attack_1`, `_attack_2` (**whole body**) |

and a **default torso** *p*`_torso_0_aim_0`.

### 7.2 The choice

The table set is `cr` when the movement state is crouched, else `cl` when it is climbing, else `norm` (`PM` 3) [P2].
The **movement index** *m* is 0 when the state has none of forward, back, left, right; otherwise 1 walking or 2 running
(**believed**: the same walk and run split as the legs motion's); 3 while sprinting [P2d]. The player is **still** when
the legs keep the posture's idle (no direction flag and none of the jump, fall and landing flags, **believed**) [P2d].
"By movement" below means entry *m*.

The item in the hands with a first-person part gives the slot table of its `animation_slot` [P2]. While climbing with
a direction flag, the torso first takes the climbing table's motion for that direction when the model has one, and the
rules below are skipped (**believed**; the legs tables are not part of this specification). Then, by the item [P2b, P2c]:

| Item | Hand state → torso entry |
|---|---|
| a weapon, the active slot being slot 0 (the knife's, `AS`) | 0 by movement; 1 still: whole body 15, else 12; 2 still: whole body 16, else 13; 3: 8; 4: 6; 5: 5; others by movement |
| any other weapon | 0: 4 when zoomed (`WZ`), else by movement; 1, 2: 12 when zoomed, else 11; 3: with `tri_state_reload` by its step (`WR` 6) open 8, add 9, close 10, without 8; 4: 6; 5: 5; others by movement |
| a grenade or the bolt (states of `TH` 2), still | 1: 6; 2: by movement; 3: whole body 15; 4: whole body 16; 5, 6: whole body 17; 7: 4; 8: 5; 0, 9: 6 |
| a grenade or the bolt, moving | 1: 6; 2: by movement; 3: 12; 4: 13; 5, 6: 14; 7: by movement; 8: 5; 0, 9: 6 |
| an artefact | 0: by movement; 1: 6; 2: 5; 3: by movement; 4: 4; others by movement (the meanings of its states are **unestablished**) |

A whole-body entry is also given to the legs and to the third motion the update keeps, whose default is the head's
`head_idle_0` (**believed**: the head's) [P2d, P1b]. With no item with a first-person part, or when the
chosen entry is none, the torso is the default torso [P2d]. A torso motion different from the one playing is started
as a cycle (S10; `motion-playback` 3.1); the same one goes on [P2d].

A further rule plays entry 7 (`_drop_0`, with the message `! drop animation for %s` and the default torso when the
model lacks it) and holds it until it ends; its condition needs a value of the player that only its construction sets,
to 0, so it is **believed** never to hold [P3].

### 7.3 The player's model

The player's model `actors\hero\stalker_novice` uses `actors\stalker_animation` only [D9]. Its `norm` tables have
(x present, . none; entries 0 – 17) [D9b]:

| Slot | Entries | Slot | Entries |
|---|---|---|---|
| 1 – 4, 8 | `xxxxxxxxx..xxxx...` | 9, 10 | `xxxxxxxxxxxxxxx...` |
| 5 | `xxxxxxxx...xxxxxx.` | 11 | `xxx.xxxx...xxxx...` |
| 6 | `xx.xxxxx...xxxxxxx` | 12 | `....xxx.x...x.....` |
| 7 | `xxxxxxxx...xxxxxxx` | 13 | `x...xxxx..........` |

The `cr` tables are the same except that entry 3 is none in every slot and slot 6 has entry 2 [D9c]; every `cl` table is empty, and the three
default torsos exist [D9b]. So with the knife (slot 5) the player's standing whole-body attacks are
`norm_all_5_attack_0` and `_1` (**derived**); a grenade (slot 7) thrown while still plays `norm_all_7_attack_0` … `_2`.

## 8. Settlements

- `SE` 3.2: the weapon's transform is brought up to date before the points (5.1), by section 5.
- `IP` 5.1.1, weapons: section 5 (the whole transform, rotation and position, from the holder's bones).
- `SM` 8.2: flag *a* is read by the stalker's bone query (4.1).
- `X` 10.2: "whether the weapon is strapped" is the strapped mark, refreshed from the handler's fact 2 (section 3).

## 9. Worked example: novices at the Rookie Village campfire

The novices of class `esc_stalker_novice` (`SM` 12) carry `wpn_bm16` (four of the eight characters) or `wpn_pm` (the
other four) first in their supplies [D10b]; all have `weapon_bone0` … `weapon_bone2` as in 4.1 and models
`actors\novice\green_stalker_2` … `_5` with the spine and finger bones [D8, D8b].

1. **The shotgun in the hands** (unstrapped, as away from the campfire). The `wpn_bm16` sits on the right hand: origin
   `bip01_r_finger1`, direction `bip01_r_finger11` (`hand_dependence` 1), offset *O*h of section 2 (the barrel tilted
   30° about the hand line's x axis).
2. **Strapping.** The campfire states have weapon mode `strapped` (`SM` 12); once the stalker's object handler holds
   fact 2, the next bone query sets the strapped mark, and the update uses `bip01_spine2` as origin, `bip01_spine1` as
   direction and *O*s. The PM has no strap keys and cannot be strapped (1.7); what the novice then does with it is CH-20's.
3. **Sitting** (`sit_1_idle_0`, `SM` 12 step 3; at time 0 of that motion, model space of `green_stalker_2`, rounded)
   [N2]: `bip01_spine2` at (−0.178, 0.626, −0.024), `bip01_spine1` at (−0.064, 0.277, −0.131); the strapped shotgun's
   origin at (0.038, 0.604, −0.258), its z axis (0.357, −0.934, 0.016) (muzzle down along the back), its fire point
   (`fire_point` 0, 0.136, 0.39) at (0.174, 0.241, −0.116). Had it not been strapped, the same pose would put its
   origin at (0.112, 0.465, 0.423) and its fire point at (−0.146, 0.186, 0.262). The world transform is these times the
   novice's transform.
4. The script animations queued while sitting have flag *a* set (`SM` 8.1), which would make the direction bone the
   alternative; with the strapped weapon both are `bip01_spine1`.
5. **Drawn.** Each frame the novice is drawn, the update runs before the shotgun is drawn (5.1); the shotgun follows the
   spine as the sitting motions move it.

## 10. Unestablished and believed

- That `single_handed` is unused and that the direction bone is `hand_dependence`'s only use (1.1).
- That fact 2 is "the weapon is strapped" and its upkeep (3); a stalker strapping a weapon without strap keys (3).
- When the player's bones are looked up (4.1); monsters as holders (4.1).
- That the health test is the holder's health (4.2).
- The walk and run split of the movement index, the "still" test, the climbing torso (7.2); the meanings of an
  artefact's hand states (7.2); that the drop rule never holds (7.2).

## Gaps found in review

- The climbing torso of 7.2 is not a table of its own: it is the motion the legs take for that direction from the
  posture's table set (the walk or run row the legs' directional motions come from, chosen as for the legs); whether
  the player's model has those motions in its `cl` set is not stated.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binary `bin\xrGame.dll`.
- Data examined: the `system.ltx` tree (the weapon, grenade, bolt, artefact, item, stalker, player and trader
  sections), `config\gameplay\character_desc_escape.xml` (the novice characters' supplies), the models under
  `meshes\actors\` (bone lists, motion-file lists) and `actors\stalker_animation.omf` (motion names; the motion
  `sit_1_idle_0` evaluated after `skeletal-motions.md`).
- Analysis: static analysis (headless decompilation and instruction listings with Ghidra; tables of virtual functions
  from run-time type information) of the weapons' load and reload, the weapon's transform update and offset
  application, the bone queries of the player, the stalker (its inventory part and script-animation queue), the trader
  and the monsters, the stalker's strapped tests and corpse-model flag, the weapon's drawing, fire-point update and
  leaving the holder, the first-person part's load and script query, the script registrations naming `direction`, the
  player's motion tables and motion update with their jump tables. Constants read from the binary. No execution or
  debugging; the game was not run.
- The checks in `checks/weapon-attachment/` reproduce every fact (`checks.py`, with `pmot.py`, reusing
  `checks/weapon-states/`, `checks/skeletal-motions/` and `checks/use-action/`).
- No leaked source code, derived projects or third-party documentation of the engine were used.
