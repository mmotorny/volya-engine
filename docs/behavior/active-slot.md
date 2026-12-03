# The active slot, the item in the hands and quick use

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of how the player's **active
slot** changes in play and what the player holds: the slot keys `wpn_1` … `wpn_6`, the slot cycling of
`next_slot`, `prev_slot` and the mouse wheel, the switch from one item in the hands to another, the slot blocking
that puts the item away while dragging, climbing or driving and on scripts' request, the other inventory changes that move the active slot, how a save keeps it, and the quick-use actions
`use_medkit` and `use_bandage`, which use a medkit or a bandage without the inventory screen. It is PS-6 of
`docs/behavior/narrowed-specs-scope.md` (section 4.3). The first-person view of the held item (models, motions)
is other work: this specification covers the state, and says where that view decides timing.

Builds on (not repeated):

- `docs/behavior/player-state.md` (cited as `pstate`): the 11 slots, belt and backpack, where a taken item goes,
  the active slot at a New Game (3.3); the update interval (4.1); eating and medicines (5); what a save holds (6).
- `docs/behavior/inventory-screen.md` (`IS`): opening and closing (1), the moves between places (5.4), use and
  drop (5.7), addons (5.8).
- `docs/behavior/script-api-inventory.md` (`S`): the slots' properties *persistent* and *can be active* and the
  inventory's list of **all items** in the order taken (2.2); **the activation request** of 4.1 (its steps 1–8,
  cited as `S` 4.1 step *n*), the pending slot and the update that makes it active; the convention for **events**
  (requests that go to the game's server and come back to the level; the change happens when the event comes
  back, **believed** within the next frames).
- `docs/formats/sav.md` (`sav`): the client data and its inventory-owner block (8); the player update's
  "active weapon" byte (7.4.2).
- `docs/behavior/console-key-bindings.md` (`KB`): how a key press reaches the player (5);
  `docs/behavior/options-screens.md` (`OS`): actions, their kinds and keys (11.1, 11.2), the key-binding table
  (11.3); `docs/behavior/autosave-timing.md` (`AT`): the player-input switch (5.1).
- `docs/behavior/use-action.md` (`use`): the conditions under which the player handles a press (1.2), holders
  (8), dragging (7.1, 7.3).
- `docs/behavior/script-api-movement-sight-and-memory.md` (`X`): `hide_weapon` and `restore_weapon` (10.4), the
  bloodsucker's control of the player (11.2); `docs/behavior/climbing.md`: the climbing flag (3.6).
- `docs/behavior/script-api-in-game-interface-hud.md` (`G4`): custom statics (3.1, 3.4);
  `docs/formats/text-and-fonts.md`: string tables.

Conventions:

- The **player** is the player's character; its **inventory** is that of `pstate` 3.3. Slots are numbered 0 … 10;
  "no slot" is a value distinct from every slot. **Single play** is game type 1; a few rules below also hold for
  game type 0 (before any game), stated where they apply.
- The **item in the hands** is the item in the active slot; there is none when there is no active slot or the
  active slot is empty.
- A **request for slot *n*** is the activation request of `S` 4.1 (steps 1–8) for *n*; "no slot" may be requested.
  A request that reaches `S` 4.1 step 8 is **accepted**: *n* becomes the **pending slot**.
- An **update** is the inventory update of section 3.
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**, with why; what could not be established is marked **unestablished**.
- Bracketed ids are checks in `checks/active-slot/checks.py` (`python3 -I checks.py` runs all); AS-19, AS-19b and
  AS-20 are in `checks/active-slot/fix1951.py` beside it (`python3 -I fix1951.py`).

## 1. Actions and keys

| Action | Number | Kind | Default key | Key-binding screen (id, text) |
|---|---|---|---|---|
| `wpn_1` … `wpn_6` | 24 … 29 | 1 | `k1` … `k6` (DIK 2 … 7) | `kb_weapon1` … `kb_weapon6`, «Оружие 1» … «Оружие 6» |
| `next_slot` | 61 | 1 | none | `kb_next_slot`, «Оружие из следующего слота» |
| `prev_slot` | 62 | 1 | none | `kb_prev_slot`, «Оружие из предыдущего слота» |
| `use_bandage` | 73 | 3 | `kRBRACKET` (DIK 27) | `kb_use_bandage`, «Быстрое использ. бинта» |
| `use_medkit` | 74 | 3 | `kLBRACKET` (DIK 26) | `kb_use_medkit`, «Быстрое использ. аптечки» |

[AS-1, AS-1b, AS-1c, AS-2] Default keys are from `config\default_controls.ltx` (it has no line for `next_slot`
or `prev_slot`); the screen entries are those of `config\ui\ui_keybinding.xml` (the eight weapon-group entries in
the group `kb_grp_weapons`, the two quick-use entries in `kb_grp_inventory`), their texts from
`config\text\rus\ui_st_keybinding.xml`. Kinds are those of `OS` 11.1 (1 any game, 3 single player only).

The mouse wheel, which is no action, also cycles slots (section 5.2). Related actions used below: `artefact`
(30, kind 5, multiplayer), `wpn_next` (31), `wpn_zoom_inc` (34), `wpn_zoom_dec` (35) [AS-2].

## 2. The inventory's slot state

Besides what `pstate` 3.3 and `S` 2.2 give (slots with *persistent* and *can be active*, none active when made),
the inventory keeps [AS-13d]:

| Value | At first | Meaning |
|---|---|---|
| active slot | none | the slot whose item is in the hands |
| pending slot | none | the slot accepted by the last request (`S` 4.1 step 8) |
| request kind | 0 | the kind of the last accepted request: 1 for a slot requested by a slot key (4.2 step 4), 2 for the multiplayer request of section 8, 0 for every other |
| per slot: block count | 0 | above 0: the slot is **blocked** (section 6) |
| restore slot | none | the slot to take out again when blocking ends (section 6) |
| recorded slot, marked frame | none | the restriction of `S` 4.1 step 1 after a load (section 8) |

A slot is **available** when it can be active and its block count is not above 0 (`S` 4.1 steps 2 and 3).

The player also keeps a **take-restore slot** (none at first) for loading (section 8) [AS-15c].

### 2.1 Request details

`S` 4.1 leaves two cases of a request for "no slot" open: in the marked frame (step 1) and with no active slot
(step 6), the program tests the item of a slot record before the first one (a value outside the slot table), so
whether such a request is accepted is **unestablished** [AS-6c]. Outside the marked frame and with an active
slot, a request for "no slot" is refused only by step 5 (the pending slot is already "no slot" and the item in the
hands is putting itself away, section 3.1); otherwise the item in the hands is told to put itself away and "no slot" becomes pending.

## 3. The switch

The inventory update runs as the first step of every scheduled update of the player (`pstate` 4.1: interval
**unestablished**); it does not depend on the player being alive [AS-7b]. It does [AS-7]:

1. The item in the hands is **busy** when there is one and it is not **free** (3.1).
2. If the pending slot differs from the active slot and nothing is busy: if the pending slot holds an item, that
   item is told to **take itself out**; then the active slot becomes the pending slot.

So a request that is accepted changes the active slot at the first update at which the item in the hands is free.
Until then the active slot still names the old slot, and the item in the hands is the old item.

### 3.1 What items do

Each item kind answers four things (configuration classes of the slot items, `pstate` 3.3) [AS-8, AS-8b, AS-8c,
AS-8d, AS-8e]:

| Kind | Take out | Put away | Free when | Putting away when |
|---|---|---|---|---|
| weapons: knife `WP_KNIFE`, pistols, rifles, shotguns, launchers (slots 1, 2), binoculars `WP_BINOC` | requests its *showing* hand state, then its hand state becomes *idle* at once | requests its *hiding* hand state, then its hand state becomes *hidden* at once | hand state *hidden* | hand state *hiding* |
| grenades `G_F1`, `G_RGD5` | requests *showing*, then *idle* at once | requests *hiding*, then *hidden* at once | *hidden* | *hiding* |
| the bolt `II_BOLT` | requests *showing* only | requests *hiding* only | *hidden* | *hiding* |
| any other item | nothing | nothing | always | never |

A hand-state request records the state asked for and sends it as event 19; the hand state itself changes when the
event comes back [AS-8e]. So a weapon or a grenade being put away is free at once: the switch happens at the next
update, and when its *hiding* request comes back it enters *hiding* and plays its hiding motion (first-person view),
no longer as the item in the hands. The bolt is free only once its hiding has finished (its *hiding* request has
come back and its hiding motion has ended): how long that takes is the first-person view's (**dependent**). Outside
single play and game type 0 a weapon's put-away requests *hidden* directly instead of *hiding* [AS-8c]. (The state
names are **believed**, from what each state does: *hidden* makes the weapon invisible [AS-8e].) A grenade put away
in the middle of a throw first runs further throw handling (combat, out of scope; **unestablished** here).

No other kind holds an item of an activatable slot in single play (slot 10 holds only the multiplayer section
`mp_af_electra_flash`; food, with `slot = 4`, always goes to the backpack, `pstate` 3.3).

## 4. Slot keys `wpn_1` … `wpn_6`

### 4.1 Reaching the inventory

A press reaches the player by `KB` 5 (rule 6), so never while an in-game window is open, and is handled under the
conditions of `use` 1.2 (items 1–4); under a monster's control the filter of `use` 1.2 item 3 passes action 24
(`wpn_1`), so `wpn_1` keeps working then [AS-3d]. **Disputed in review:** the press of `wpn_1` reaches the
inventory, but it does not "keep working": the bloodsucker's control, which installs that filter, also blocks all
slots (section 6), so once that blocking event has come back its request for slot 0 is refused (`S` 4.1 step 2) and
`wpn_1` changes nothing; for any other control that installs the filter, the effect is unestablished. The press then goes to the inventory, unless the player is in a
holder: then the holder gets the press first, and the inventory gets it afterwards only for a car (a mounted or
stationary gun stops it) [AS-3, AS-3b, AS-3c].

The inventory first offers the action to the item in the hands; no shipped item kind takes actions 24–29, 61, 62,
73 or 74 [AS-4, AS-5]. Releases and holds of these keys change nothing here (a release reaches the inventory as
no press; a hold does not reach it) [AS-5b, AS-5e].

### 4.2 The inventory's handling

For `wpn_N`, with *s* = N − 1 (`wpn_1` slot 0 knife … `wpn_6` slot 5 bolt) [AS-5, AS-5b, AS-5c, AS-5d]:

1. `wpn_6` acts only in single play (and game type 0).
2. If *s* is the active slot and holds an item: in single play (and game type 0), a request for "no slot" (2.1):
   the key puts the item in the hands away (a toggle). Other game types handle it otherwise (multiplayer, out of
   scope).
3. If *s* is the active slot and is empty: nothing.
4. Otherwise: a request for *s*, with request kind 1.

So with an active slot, a key of an empty slot does nothing (`S` 4.1 step 7); with no active slot, `wpn_4` takes
the first grenade of the backpack into slot 3 when slot 3 is empty (`S` 4.1 step 6), and the key of any other
empty slot does nothing. Whatever happens, the press is not reported as taken, but no further handling of the
player acts on these actions [AS-3, AS-5d].

### 4.3 Example

At a New Game the binoculars are in the hands (`pstate` 3.3: slot 4); at the start position the shipped scripts soon
block all slots, which puts them away (`hud-first-person-model.md` 7.2), so this example is of a player who has
left that place. `wpn_5` (k5): "no slot" becomes pending, the
binoculars are put away (free at once), and at the next update the active slot is none. `wpn_5` again: slot 4 is
requested; with no active slot it becomes pending, and at the next update the binoculars take themselves out.
`wpn_6` (k6) then: the binoculars are put away, and at the next update slot 5 is active and the bolt takes itself
out. `wpn_6` again: the bolt is asked to put itself away; "no slot" is pending, but the bolt stays the item in the
hands until its hiding has finished. `wpn_1` with no knife: nothing.

## 5. Cycling

### 5.1 `next_slot` and `prev_slot`

A press reaches the player as in 4.1 (not in a holder: there the holder gets it and the player's own handling is
skipped) and is offered to the item in the hands, which never takes it [AS-3, AS-4]. Then, with the **cycle**
0, 1, 2, 3, 4, 10 (the knife, pistol, rifle, grenade, binocular and artefact slots; the bolt's slot 5 is not in it)
[AS-9]:

1. The **current** slot is the active slot; if there is none, the restore slot (section 6); if that is none too,
   slot 0.
2. If the current slot is not in the cycle (the bolt), nothing.
3. `next_slot`: the first slot after the current one in the cycle that holds an item; `prev_slot`: the first one
   before it, searching backwards. The cycle does not wrap: past either end, nothing.
4. The player handles a press of the found slot's key as a new press, by section 4: `wpn_1` … `wpn_5` for slots
   0 … 4, `artefact` for slot 10 (multiplayer; in single play slot 10 is always empty).

Since the current slot is the active one, not the pending one, two presses before the switch of the first has
happened select the same slot. With nothing in the hands and no restore slot, `next_slot` starts after the knife
and `prev_slot` does nothing.

### 5.2 The mouse wheel

The level passes the wheel to the player when the player-input switch (`AT` 5.1) is off, no in-game window is
open, the game is not paused and the level has its game (**believed**: always while playing) [AS-9c]; it goes to
the level's controlled object, the player (the game type's interface may also take it, **believed** never in single
play). Each mouse update with a non-zero total wheel movement gives one wheel event
with that total [AS-9d]. The player then, with no further test [AS-9b]:

1. offers the item in the hands `wpn_zoom_dec` for a positive total, `wpn_zoom_inc` for a negative one; a weapon
   takes it while it is zoomed with a zoom that can change (weapon modes, PS-14);
2. if not taken: `next_slot` for a positive total, `prev_slot` for a negative one, as 5.1 from step 1.

The total is DirectInput's wheel axis, passed unchanged; DirectInput documents a positive value for the wheel
turned away from the user (**believed**, from that documentation; not measured).

## 6. Blocking slots

The player's slots are blocked and unblocked by **event 40**, which carries a 32-bit slot mask (only its low 16
bits are used; bit *n* is slot *n*) and a flag on/off; the server sends it back to the level, where the player's
inventory handles it [AS-10, AS-12]:

1. For every slot 0 … 10 in the mask: its block count rises by 1 (on) or falls by 1 (off); counts are not limited
   and nest.
2. If no masked slot changed between available and not available, nothing more.
3. Otherwise, with no active slot: if the restore slot is not none and is available, it is requested (request
   kind 0, `S` 4.1); when that request is accepted (the slot holds an item) the restore slot becomes none. When the
   restore slot is 3 and empty, the first backpack grenade is put into slot 3 instead (`S` 4.1 step 6) and the
   restore slot stays [AS-10b, AS-10c].
4. Otherwise, with an active slot that is not available any more: "no slot" is requested (2.1); when accepted, the
   restore slot becomes the active slot. An active slot that is still available is left alone.

So blocking the slot in the hands puts the item away and remembers its slot; unblocking takes it out again, if it
is still there. While a slot is blocked, requests for it are refused (`S` 4.1 step 2).

Every sender but the controller's attack sends it through the player, which sends it only while alive and while it
is the level's controlled object [AS-11]; the controller's attack sends it directly. Senders [AS-11b – AS-11g, AS-19]:

| When | Mask | On / off |
|---|---|---|
| the inventory screen opens / closes (`IS` 1.1, 1.2), only outside single play and game type 0 | all slots | on / off (multiplayer) |
| a drag starts / is released (`use` 7.1, 7.3) | all slots | on / off |
| `hide_weapon()` / `restore_weapon()` (`X` 10.4) | all slots | on / off |
| the movement state's climbing flag is set / cleared (`climbing` 3.6) | slot 2 | on / off |
| the player enters / leaves a holder (`use` 8) | slot 2 | on / off |
| the bloodsucker's control of the player starts / ends (`X` 11.2) | all slots | on / off |
| a controller's psy attack starts / ends (monsters, **dependent**) | all slots | on / off |
| the multiplayer trade window opens / closes | all slots | on / off (multiplayer) |

The masks are fixed in the program [AS-11b].

In single play (and game type 0) the inventory screen blocks no slot: opening and closing it send no event 40, so
the item in the hands stays in the hands while the screen is open, as `IS` 1.3 says [AS-19, AS-19b]. The screen's
own requests (the request after "to slot", `IS` 5.4, sent as event 33, section 7; the re-activation after an addon
change on closing, `IS` 1.3, 5.8) are therefore not refused by a block of the screen [AS-12b, AS-12c]. In the other
game types the screen blocks all slots while it is open, and its re-activation on closing is made before it sends
the unblocking event [AS-11d, AS-12c] (section 10).

## 7. Other changes of the active slot

- **An item put into its slot** (a take by `pstate` 3.3, `IS` 5.4 "to slot", 4.2's grenade): the slot is
  requested (kind 0) when it is the active slot (so an item put into an empty active slot is taken out at once,
  `S` 4.1 step 4) or when there is neither an active nor a pending slot (`pstate` 3.3) [AS-13].
- **The item in the hands leaves its slot** (moved to the backpack or the belt, `IS` 5.4; dropped, `IS` 5.7): "no
  slot" is requested (2.1), then the slot is emptied [AS-13b]. At the next update an empty active slot is not busy,
  so the active slot becomes the pending one ("no slot" when the request was accepted, or when it was refused by
  `S` 4.1 step 5).
- **The pending slot's item leaves**: nothing at once; at the next update the empty slot becomes the active slot
  and nothing is taken out (section 3).
- **Event 33** carries a slot number: a request for it, kind 0, when it comes back; the inventory screen sends it
  after putting an item into its slot (`IS` 5.4) [AS-12, AS-12b].
- **Scripts**: `activate_slot(n)` (`S` 4.1).
- **Grenade type** (action `wpn_next`, 31, with a grenade in the hands, after the grenade's own handling did not
  take it): on a press, the first item of the backpack that is a grenade of another section replaces it: the
  grenade in the hands goes to the backpack (which requests "no slot", as above), the active and the pending slot
  become none at once, and the other grenade is put into slot 3, which requests slot 3; at the next update it is
  taken out [AS-14]. Without another grenade section, nothing (the press is taken either way).
- **After a throw**: when a thrown grenade reaches its *hidden* hand state (its hand-state change runs the rule), it
  moves itself to the backpack, and the inventory takes the first backpack grenade of the same section, else the
  first backpack item whose section's slot is 3; if one is found, it is put into slot 3 and slot 3 becomes the
  active and the pending slot [AS-14b]. Moving the thrown grenade to the backpack requests "no slot" but leaves the
  active slot 3, so putting the next grenade into slot 3 requests slot 3 (the first item of this section) while slot
  3 is still the active slot: that request takes the next grenade out (`S` 4.1 step 4: it requests *showing* and
  becomes *idle* at once, 3.1) and is not accepted; then slot 3 becomes the active and the pending slot [AS-20].
  (When this side of the game runs the server: **believed** always in
  single play.) The throw itself is combat (out of scope).
- **The player going offline** (`sav` 8): the active and the pending slot become none [AS-13c].
- Using up an eatable (`pstate` 5) never changes the active slot: no eatable is in an activatable slot.

## 8. Saving and loading

- **Saving.** The inventory-owner block of the player's client data (`sav` 8) starts with the active slot as a
  byte, 0xFF for none: the active slot, not the pending one, so a switch in progress saves the old slot [AS-15].
  (This settles `pstate` 6 and `sav` 8, which gave it as believed.)
- **Loading.** When the player comes online with a non-empty client-data block (`sav` 8), the byte *b* is read
  [AS-15b, AS-15d]:
  - *b* = 0xFF: the active and the pending slot become none;
  - otherwise: the recorded slot becomes *b* and the marked frame the current frame (the restriction of `S` 4.1
    step 1: in that frame every request other than for *b* is refused, and the request for *b* is accepted only if
    slot *b* holds an item, which ends the restriction).

  In both cases the player's take-restore slot becomes *b* (255 for 0xFF, which no item's slot equals).
- **Taking items** [AS-15c]. After each item the player takes has been placed (`pstate` 3.3, 6), if the
  take-restore slot is set and equals the slot of the item's section, that slot is requested (kind 0) and the
  take-restore slot becomes none, whether or not the request was accepted. Items of other slots leave it set.

  So the saved slot becomes active again when its item is taken back: in the marked frame the placement rule of
  `pstate` 3.3 cannot activate another slot first, and in a later frame a slot it activated is put away for the
  saved one. Whether the player's items are taken in the frame of the mark is **unestablished**.
- The player update's "active weapon" byte (`sav` 7.4.2) is applied, as a request of kind 2, only on a level that
  has no server of its own or whose server has no client, so **believed** never in single play (the game runs its
  own server for its one client); a kind-2 request is refused while a request of kind 1 is pending [AS-6, AS-6b].
- **New Game**: `pstate` 3.3 (slot 4); then the block of section 6 by the start position's script
  (`hud-first-person-model.md` 7.2).

## 9. Quick use

`use_bandage` and `use_medkit` [AS-3, AS-16, AS-16b, AS-16c, AS-16d]:

1. The press reaches the player as in 4.1, not in a holder, and is offered to the item in the hands, which never
   takes it.
2. Only in single play (and game type 0); otherwise nothing.
3. The item used is the first item of the inventory's list of all items (`S` 2.2: in the order taken, every place
   counted) whose object class is `II_BANDG` (`use_bandage`) or `II_MEDKI` (`use_medkit`) and that is **usable**:
   its take flag is set (its section's `can_take`, true when absent; no medkit or bandage section has the key) and
   it has portions left (`pstate` 5 item 8: not 0). With none, nothing happens.
4. The player uses it exactly as `pstate` 5 (the same routine as the inventory screen's use, `IS` 5.7, but without
   a sound: quick use plays none).
5. The message: the custom static `item_used` (`G4` 3.1) is looked up by name (the first entry with that name);
   if there is none, one is added as `G4` 3.1 step 2 (its element in `config\ui\ui_custom_msgs.xml` has no `ttl`,
   so its end time is −1). Either way its end time becomes the current global seconds plus 3, and its text the
   translation of `st_item_used`, then `: `, then the item's **name** (the translation of its section's
   `inv_name`). It is removed by `G4` 3.4 after 3 seconds.

Sections of these classes [AS-17, AS-17b, AS-17c]:

| Section | Class | `inv_name` | Name (Russian) |
|---|---|---|---|
| `medkit` | `II_MEDKI` | `Medkit` | «Аптечка» |
| `medkit_army` | `II_MEDKI` | `Medkit_army` | «Армейская аптечка» |
| `medkit_scientic` | `II_MEDKI` | `Medkit_scientific` | «Научная аптечка» |
| `bandage` | `II_BANDG` | `bandage` | «Бинт» |
| `mp_medkit` | `II_MEDKI` | `Medkit` | «Аптечка» (multiplayer) |

All have `eat_portions_num = 1`. `st_item_used` is «Использовано»: `use_medkit` with a medkit shows
«Использовано: Аптечка». `use_medkit` takes whichever medkit kind was taken first, not the weakest or strongest.

## 10. Multiplayer-only paths (out of scope)

The other game types' handling of a slot key on the slot in the hands (4.2 step 2), their automatic slot choice
after a take or a drop [AS-18], the slot-10 artefact and `artefact` action, the player update's active-weapon byte
(section 8) and the request kind 2, and the blocking by the inventory screen and by the multiplayer trade window
(section 6) are not used in single play.

## 11. Verification facts

From the game data:

- `config\default_controls.ltx`: `bind wpn_1 k1` … `bind wpn_6 k6`, `bind use_medkit kLBRACKET`,
  `bind use_bandage kRBRACKET`; no `next_slot`, `prev_slot` line [AS-1].
- `config\ui\ui_custom_msgs.xml`: `item_used` at x 100, y 730, without `ttl` [AS-17c].
- `config\text\rus`: `st_item_used` «Использовано»; `Medkit` «Аптечка» (each id once in the listed string
  tables) [AS-17b].

Invariants (static):

- In single play the active slot changes only in the update (section 3), in a load with byte 0xFF, when the player
  goes offline, and by the grenade rules of section 7 [AS-7, AS-13c, AS-14, AS-14b, AS-15b].
- After the update, if the pending slot differs from the active slot, the item in the hands is busy.
- A blocked slot never becomes the pending slot by a request.
- The cycle of 5.1 never selects slot 5.

## 12. Unestablished and believed

- A request for "no slot" in the marked frame or with no active slot (2.1): unestablished.
- The update interval (3, `pstate` 4.1): unestablished. How long the bolt's hiding takes (3.1): dependent.
- The hand-state names (3.1): believed.
- Whether the game type's interface takes the wheel in single play (5.2): believed not. The physical wheel
  direction of a positive total (5.2): believed.
- That the thrown-grenade rule runs in single play (7): believed.
- Whether the player's items are taken in the marked frame after a load (8): unestablished.
- That the player update's active-weapon byte is never applied in single play (8): believed.

## 13. Relation to approved specifications

- `IS` 1.3 (opening and closing the inventory screen do not change the item in the hands, except after an addon
  change) agrees with section 6: in single play the screen blocks no slot.
- `S` 4.1 step 1 (the marked frame, believed) and `X` 10.4 (what the player does with the event, unestablished):
  established in sections 8 and 6. `use` 7.1 (the item put away while dragging, believed): established in section
  6. `climbing` 3.6's open question (what the message sent when the climbing flag changes causes): section 6.
- `pstate` 3.3 (the placement rule's activation) is extended by section 7's first item (the empty active slot).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`.
- Data examined: `config\default_controls.ltx`, `config\ui\ui_keybinding.xml`,
  `config\text\rus\ui_st_keybinding.xml`, `config\ui\ui_custom_msgs.xml`, `config\localization.ltx` and the string
  tables it lists, the `system.ltx` tree (`[inventory]`, item sections, their `slot`, `class`, `inv_name`,
  `can_take`, `eat_portions_num`).
- Analysis: static analysis (headless decompilation and instruction listings with Ghidra; vtables and class layouts
  from run-time type information) of `bin\xrGame.dll`: the key-action table, the player's key press, release and
  wheel handling, the level's wheel dispatch, the inventory's action handling, activation requests and update, the
  item kinds' take-out, put-away, free and putting-away answers and their hand-state requests, the slot cycling,
  the slot blocking event and every sender of it and the inventory screen's game-type test for it, the server's forwarding of events 33 and 40, the placement,
  drop and backpack moves, the grenades' type switch and after-throw rule, the inventory-owner block's writing and
  reading and the take-time restore, the quick-use search, use and message; of `bin\XR_3DA.exe`: the mouse
  update's wheel total. Constants read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/active-slot/` reproduce every fact (`checks.py`; AS-19, AS-19b and AS-20 in `fix1951.py`; `vt.py` lists the item kinds' answers,
  `cfg.py` reads the configuration).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

None.
