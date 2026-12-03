# Trade item panel

Format and behaviour specification TR-3 of `docs/behavior/trade-scope.md` (section 4) for S.T.A.L.K.E.R.: Shadow
of Chernobyl (Russian edition): the panel inside the trade window's `desc_static` that shows the selected item:
its layout files `trade_item.xml` and `trade_item_16.xml` (with the included `af_params.xml` and
`af_params_16.xml`), how it is read, where it sits, which values it shows (name, weight, price, the two captions,
the condition bar, the description, the weapon and artefact parameter blocks), which price its cost line shows,
how it differs from the inventory screen's panel, and what it shows when no item is selected.

It builds on, without repeating, the approved specifications `ui-layout`, `text-and-fonts`, `ltx-config`
(`docs/formats/`), `trade-window` (TR-1, cited as `TRW`), `inventory-screen` (`inv`), `player-state`,
`script-api-engine-entry-points` (`EP`) and `trade-scope` (`docs/behavior/`), cited by name and section.

What it leaves to the other specifications of `trade-scope`:

- **Which item is selected** (the presses, clicks and drags on the lists that select a cell item, which item of a
  grouped cell is the cell's item, and whether a selection survives a refill of the lists) is TR-2's
  (`trade-lists`, #1481). This specification states only what the panel does when the selection changes, and the
  selection changes the trade window makes itself (section 6).
- **The price** of one item, in each of the two directions, is PS-9's (`trade-transfers`, #256). This
  specification states which item, which trade and which direction the panel asks the price for, and how the
  number is written (section 3.3).

Conventions:

- Every fact carries its check, a script in `checks/trade-item-panel/` of the dirty workspace: `c1` = `c1_data.py`
  (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), followed by the label of the
  assertion (e.g. c2 B4). `run_all.py` runs both (`python3 -I run_all.py`); all 64 pass. File paths are archive
  paths of the winning copies; layout files are in `config\ui\`, configuration sections in the `system.ltx`
  tree.
- "Element", "window", "static", the absolute rectangle, a picture at its pixel size, single-line and complex
  (multi-line) text, colour codes and the vertical scroll list are those of `ui-layout` 4, 5, 7 and 9.1.
  Positions and sizes are in units of the 1024 × 768 space; "absolute" gives a rectangle in that space.
- **Player character**, **partner**, the player character's **trade** and the partner's are `TRW`'s (conventions,
  7.2). The **lists** are the four lists of `TRW` 2: the player character's bag list, the partner's bag list,
  the player character's offer and the partner's offer. A **cell item** is a cell of a list (`inv` 4.2); its
  **item** is the inventory item it stands for (TR-2).
- **Weapon test** and the weapon parameter functions are `EP` 2.5's: an item whose section has the key
  `fire_dispersion_base` and is none of `wpn_addon_silencer`, `wpn_binoc`, `mp_wpn_binoc`.
- Statements are static (from `bin\xrGame.dll`; the game was not run) or measured (from the game data), unless
  marked **believed** (with the reason) or **unestablished**.

## 1. Files and reading

- The panel is made with the trade window: when the window reads its layout (`TRW` 1) it is attached to `desc_static` at (0, 0)
  with `desc_static`'s width and height, 507 × 232 (`TRW` 1, 2), and then read from `trade_item.xml`
  (c2 B1). The reader is the same one that reads the inventory screen's panel from `inventory_item.xml`
  (`inv` 4.6) (c2 B1); it loads the file from the `ui` folder, so the `_16` rule of `ui-layout` 1.1 applies
  and `trade_item_16.xml` is read on wide screens; if the file cannot be loaded the game stops with "xml file
  not found" (c2 B1).
- `trade_item.xml` includes `ui\af_params.xml`, `trade_item_16.xml` includes `ui\af_params_16.xml`
  (`ui-layout` 1.2) (c1 D1). The `text` child of `static_name` is written `b="23"complex_mode="0"`, without a
  space, which the parser accepts (`ui-layout` 1.3) (c1 D1).
- **Reading order** (c2 B1). The reader looks for these elements, each only if the file has it: `main_frame`
  (a rectangle replacing the panel's), `static_name`, `static_weight`, `static_cost`, `static_condition`,
  `condition_progress`, `descr_list` (and with it the two parameter blocks, sections 4 and 5, and the
  `only_text_info` attribute of `descr_list`, default 1), `image_static`; then every `auto_static` child of the
  element `auto`, in document order. Each part it finds is attached to the panel when read, so the parts are
  drawn in this order (c2 B1).
- The trade files have `auto`, `static_name`, `static_weight`, `static_cost`, `descr_list`,
  `condition_progress`, `wpn_params` and `af_params`; they have no `main_frame`, `static_condition` or
  `image_static`, and `descr_list` has no `only_text_info` (c1 D1). So the panel keeps the rectangle (0, 0)
  507 × 232, has no condition caption of its own and no item picture, shows the description (`only_text_info`
  1), and its parts are, in drawing order: name, weight, cost, condition bar, `descr_list`, then the two
  captions of `auto` (c1 D1, c2 B1).
- The `auto_static` children are read as statics with their own rectangles relative to the panel (the `auto`
  element itself has no rectangle and is not a window) (c2 B1, c1 D4).

## 2. Parts and rectangles

Relative to the panel, i.e. to `desc_static`'s top-left, which is (225, 22) with `trade.xml` (`TRW` 2); no part
has `stretch` or `alignment` (c1 D2, D12):

| Part | Rectangle | Absolute | Text or picture |
|---|---|---|---|
| `static_name` | (16, 13) 350 × 25 | (241, 35) | `graffiti22`, (238, 155, 23), left, single line (`complex_mode` 0) |
| `static_weight` | (215, 46) 80 × 18 | (440, 68) | `letterica18`, (240, 217, 182), left |
| `static_cost` | (455, 13) 110 × 18 | (680, 35) | `graffiti32`, (240, 215, 185), left |
| `condition_progress` | (450, 50) 110 × 8 | (675, 72) | bar, section 3.4 |
| `descr_list` | (16, 69) 545 × 130 | (241, 91) | scroll list, section 3.5 |
| caption 1 (`auto`) | (160, 45) 50 × 18 | (385, 67) | `st_weight` «вес», `letterica18`, (128, 128, 128), right aligned |
| caption 2 (`auto`) | (350, 45) 65 × 20 | (575, 67) | `st_condition` «состояние», `letterica18`, (128, 128, 128), left |

(c1 D2, D4, D8, D12.) All text offsets are (0, 0); texts are placed as `ui-layout` 7.3 says. `descr_list` reaches
x 786, past the panel's right edge (225 + 507 = 732), inside the picture of `desc_static` (to x 799, `TRW` 3);
nothing clips the panel's parts (`ui-layout` 4.3) (c1 D12).

The `text` children of `static_name`, `static_weight` and `static_cost` have no text in the file: the panel sets
them (section 3) (c1 D2). The two captions are fixed texts from the file and need no item (c1 D4).

## 3. What the panel shows

### 3.1 Drawing

The panel draws its parts only while it holds an item; with no item it draws nothing at all, neither values nor
the two captions, and only `desc_static`'s picture shows (c2 B3). (The panel has a second flag that would make it
draw without an item; it is cleared when the panel is made and nothing sets it for the trade window's panel,
c2 B3.)

### 3.2 Filling

When the panel is given an item (section 6) it records it and, in order (c2 B2):

1. **Name**: `static_name` gets the item's name, as `inv` 4.6 (the translation of the item's `inv_name`), drawn
   on one line (no wrapping, `complex_mode` 0).
2. **Weight**: `static_weight` gets the item's weight formatted `%3.2f kg`, as `inv` 4.6 (e.g. `0.30 kg`).
3. **Cost**: `static_cost` first gets `%d RU` of the item's own `cost`, as `inv` 4.6 (c2 B2); the trade window then replaces it at once (3.3), so the item's own `cost` is never seen here.
4. **Condition bar** (3.4).
5. **`descr_list`** (3.5).

The parts keep these values until the panel is given another item. The panel has no update of its own that
refills it: its parts are updated as children (a bar moving toward its value, 3.4), nothing is read again from
the item (c2 B3). When the panel is given no item it records that and changes nothing else; it is then not drawn
(3.1) (c2 B2).

### 3.3 The price in `static_cost`

Right after filling the panel with an item, the trade window writes into `static_cost` the text `%d RU` of the
**price of that one item** given by the **partner's trade** (`TRW` 7.2), in one of two directions chosen by the
list the selected cell item is in (c2 B4):

- **the player character's side** when the cell item is in the player character's bag list or offer;
- **the partner's side** when it is in the partner's bag list or offer.

The offer totals that `price_mt_static` shows (PS-9) add up the same price, asked of the same trade, with the
player character's side over the player character's offer and the partner's side over the partner's offer
(c2 B5). So the number in the panel is that item's share of the total of the offer it is in, or would be in after
a move to its side's offer. How the price is computed in each direction (the buy and sell parameters, the
relation, the item's `cost`, a price of 0) is PS-9's (#256); the panel writes the whole number it returns,
followed by a space and `RU`, in `graffiti32` (`graffiti22` with the wide file) (c2 B4, c1 D2, D3).

The price is asked once, when the selection changes (section 6); it is not asked again while the same cell item
stays selected, even if the offers or the inventories change (c2 B4, B6). For a grouped cell it is the price of
the cell's item only, not of the group (c2 B4; which item is the cell's is TR-2's).

### 3.4 The condition bar

`condition_progress`: horizontal, range 0–100, picture `ui_mg_progress_efficiency_full` (`ui\ui_hud` (161, 381)
120 × 17, so drawn 120 × 17 clipped to the filled part), colour from `min_color` (255, 0, 0) to `max_color`
(0, 255, 0), no background (c1 D2, D7). Its value is the item's condition (0–1, `inv` 4.6) × 100 + 1 − 0.00001,
clamped to 0–100 (c2 B2). It is drawn and animated as `inv` 4.7 says: it jumps to the new value when the bar was
not drawn in the previous frame (the first item after no selection), otherwise it moves toward it at the whole
range per second (`inertion` is not given, so 0) (c2 B7, c1 D2). So a full-condition item shows a full green bar.

### 3.5 `descr_list`

A vertical scroll list (`ui-layout` 9.1) at (16, 69) 545 × 130, `left_ident` 16, no `right_ident` (0),
`always_show_scroll` 0 (a scroll bar only when its content is taller than 130), font `letterica16`
(240, 217, 182) (c1 D2). Each fill empties it and then adds, top to bottom (c2 B2):

1. the **weapon parameter block** (section 4), only for an item that passes the weapon test;
2. the **artefact parameter block** (section 5), only for an item whose section has the key
   `af_actor_properties` (any value);
3. the **description**: a text in complex mode, the translation of the item's `description` (`inv` 4.6), in the
   list's font and colour, its height fitted to the text; its width is the list's width less the scroll bar's
   width when the bar is shown, less `right_ident` (0) and `left_ident` (16): 529 without a scroll bar
   (c2 B2, `inv` 4.6). **Disputed in review:** the scroll bar's width is subtracted only when, at the moment the
   description is made (after the blocks are added, before the description is), the list always shows its bar
   or its content is already taller than the list; a description that itself makes the content taller than 130
   keeps the width 529 (461 wide) although the bar is then shown.

No shipped artefact section has `fire_dispersion_base`, so no item gets both blocks (c1 D10). The entries are
placed as `ui-layout` 9.1 says: at x 0 (`right_ident`), one under the other with no gap, so the description
starts at y 70 under the weapon block, at the artefact block's height under it, or at y 0.

## 4. The weapon parameter block (`wpn_params`)

- **Reading** (c2 B7): a window read from `wpn_params`, (0, 0) 157 × 70, with eight parts read from it and
  attached in this order: the captions `cap_accuracy`, `cap_damage`, `cap_handling`, `cap_rpm`, then the bars
  `progress_accuracy`, `progress_damage`, `progress_handling`, `progress_rpm`. After reading, every bar's range is
  set to 0–100 (the file gives none) (c2 B7, c1 D5).
- **Parts** (c1 D5, D7, D8), relative to the block:

| Caption | Rectangle | Text | Bar | Rectangle |
|---|---|---|---|---|
| `cap_accuracy` | (0, 8) 121 × 8 | `ui_inv_accuracy` «Точность» | `progress_accuracy` | (0, 24) 121 × 8 |
| `cap_handling` | (142, 8) 121 × 8 | `ui_inv_handling` «Удобность» | `progress_handling` | (142, 24) 121 × 8 |
| `cap_damage` | (0, 39) 121 × 8 | `ui_inv_damage` «Повреждение» | `progress_damage` | (0, 55) 121 × 8 |
| `cap_rpm` | (142, 39) 121 × 8 | `ui_inv_rate_of_fire` «Скорострельность» | `progress_rpm` | (142, 55) 121 × 8 |

  Captions: `letterica16`, (124, 119, 115), left, single line (c1 D5). Bars: horizontal; picture
  `ui_buymenu_progBar` (`ui\ui_common` (302, 206) 151 × 7, drawn at that size clipped to the filled part) with
  colour (255, 255, 255, alpha 255), and a `background` child, the same picture with alpha 100, drawn first and
  unclipped (`inv` 4.7) (c1 D5, D7). The 142-unit column and the 121-unit width put the right column's ends at
  x 263, past the block's 157 (nothing clips them).
- **Values** (c2 B7): each fill sets the four bars from the weapon parameter functions of `EP` 2.5, called with
  the item's section name: the rate-of-fire bar from `GetRPM`, the accuracy bar from `GetAccuracy`, the damage bar
  from `GetDamage` when the client game's type is 1 (believed single player, `EP` 2.5) and from `GetDamageMP` otherwise,
  the handling bar from `GetHandling`; each value is clamped to 0–100. The bars jump or move as the condition bar
  (3.4) (c2 B7). What the shipped `ui_wpn_params.script` returns for a weapon is that script's.

## 5. The artefact parameter block (`af_params`)

- **Reading** (c2 B8): a window read from `af_params`, (0, 0) 257 × 1 (`af_params_16.xml`: 194 × 1), and 14
  line statics read from `af_params:static_<key>`, one per key below; the lines are not attached when read
  (c1 D6, c2 B8).
- **Lines** (c1 D6, D7): each static is (0, 0) 257 × 20 (wide: 194 × 20) with `complex_mode="1"` on the element
  (multi-line text with colour codes, `ui-layout` 5.1, 7.4), the picture `ui_inv_icon_<key>` (18 × 18 of
  `ui\ui_hud`, drawn at that size from the line's top-left), and a `text` child in `letterica16` at x 17 (wide:
  13), y 0, with no colour (white, `ui-layout` 7.1) and no alignment (left). In `af_params_16.xml` the
  chemical-burn line's picture is `ui_icons_newPDA_showpers_e` (15 × 15 of `ui\ui_common`) instead.
- **Keys, in order** (c2 B8, c1 D8): the line's key, where its value comes from, and its caption:

| # | Key | Value | Caption |
|---|---|---|---|
| 1 | `health_restore_speed` | item section, ÷ `satiety_health_v` | `ui_inv_health` «Здоровье» |
| 2 | `radiation_restore_speed` | item section, ÷ `radiation_v` | `ui_inv_radiation` «Радиация» |
| 3 | `satiety_restore_speed` | item section, ÷ `satiety_v` | `ui_inv_satiety` «Сытость» |
| 4 | `power_restore_speed` | item section, ÷ `satiety_power_v` | `ui_inv_power` «Выносливость» |
| 5 | `bleeding_restore_speed` | item section, ÷ `wound_incarnation_v` | `ui_inv_bleeding` «Кровотечение» |
| 6 | `burn_immunity` | absorption section | `ui_inv_outfit_burn_protection` «Ожог» |
| 7 | `strike_immunity` | absorption section | `ui_inv_outfit_strike_protection` «Удар» |
| 8 | `shock_immunity` | absorption section | `ui_inv_outfit_shock_protection` «Электрошок» |
| 9 | `wound_immunity` | absorption section | `ui_inv_outfit_wound_protection` «Разрыв» |
| 10 | `radiation_immunity` | absorption section | `ui_inv_outfit_radiation_protection` «Радиация» |
| 11 | `telepatic_immunity` | absorption section | `ui_inv_outfit_telepatic_protection` «Телепат.» |
| 12 | `chemical_burn_immunity` | absorption section | `ui_inv_outfit_chemical_burn_protection` «Хим. ожог» |
| 13 | `explosion_immunity` | absorption section | `ui_inv_outfit_explosion_protection` «Взрыв» |
| 14 | `fire_wound_immunity` | absorption section | `ui_inv_outfit_fire_wound_protection` «Пулестойкость» |

  The divisors are keys of `[actor_condition]`: `satiety_health_v` 0.0001, `radiation_v` 0.0001, `satiety_v`
  0.000015, `satiety_power_v` 0.000055, `wound_incarnation_v` 0.003 (c1 D10). The **absorption section** is the
  section named by the item section's `hit_absorbation_sect` (c2 B8). Every value is read as a float with
  `ltx-config`'s reading, which stops the game when the key is missing (c2 B8; believed: the reading is the one
  `ltx-config` specifies for a required float).
- **Filling** (c2 B8): the block is emptied; then for each key in order, in single precision:
  - keys 1–5: *v* = the item section's value; the line is shown only when |*v*| ≥ 0.0000001, with the number
    *n* = *v* / divisor × 100;
  - keys 6–14: *v* = the absorption section's value; the line is shown only when |*v* − 1| ≥ 0.00001, with
    *n* = (1 − *v*) × 100;
  - the unit is `%`, except for keys 2 and 4, whose *n* is multiplied by 0.01 and which have no unit;
  - the colour code is `%c[green]` when *n* > 0, else `%c[red]`; for key 5, *n* is first negated and the code is
    `%c[red]` when the negated *n* > 0, else `%c[green]`; for key 2 the code is `%c[red]` when *n* > 0, else
    `%c[green]` (c2 B8). `red` is (255, 0, 0), `green` (0, 255, 0) (`color_defs.xml`, c1 D9);
  - the line's text is the caption's translation, a space, the colour code, a space, *n* with its sign and no
    decimals (`%+.0f`), a space and the unit (so a line without a unit ends with a space) (c2 B8);
  - a shown line is placed at (its own x, the total height of the lines shown before it), i.e. at y 0, 20, 40, …,
    and attached to the block (c2 B8).

  At the end the block's height is set to the total height of its shown lines (20 per line), so `descr_list`
  places the description under the last line (c2 B8). The caption is drawn in the text's colour (white), the
  number and unit in the code's colour (`ui-layout` 7.4).
- **Data** (c1 D10): 30 sections have `af_actor_properties`; 29 of them (the artefacts) have the five keys and a
  `hit_absorbation_sect` naming a section with the nine; `af_base` has the key and none of the others
  (believed: never an item, as its own name says; if one were shown, the first float read would stop the game).
- **Examples** (c1 D11): `af_medusa` shows two lines, «Радиация %c[red] +5 » and «Пулестойкость %c[green] +2 %»
  (block height 40); `af_ameba_slime` «Кровотечение %c[green] -133 %», «Ожог %c[red] -10 %», «Хим. ожог %c[red]
  -10 %»; `af_drops` «Радиация %c[green] -10 », «Выносливость %c[red] -18 »; `af_blood` «Здоровье %c[green]
  +200 %», «Удар %c[red] -10 %», «Разрыв %c[red] -10 %», «Пулестойкость %c[red] -10 %» (the codes are shown as
  written, they colour what follows).

## 6. Which item it shows

The trade window keeps one **selected cell item** (or none) and is the only one to change it (c2 B6). A change
does nothing when the new cell item is the one already selected; otherwise, in order (c2 B4):

1. the new cell item (or none) is recorded;
2. the panel is given that cell item's item, or no item (section 3);
3. with an item, the price is written into `static_cost` (3.3).

The trade window changes the selection to **none** (c2 B6):

- when it is made and each time it is shown (`TRW` 1, 7.3), so a trade opens with an empty panel;
- after the trade button's deal (PS-9), both after a deal that went through and after one refused with a money
  message; a press with both offers empty does nothing and keeps the selection.

Every other change comes from the lists' handlers (TR-2, #1481). Neither the window's update, nor the refill of
the lists when an inventory changes (`TRW` 10), nor the totals touch the panel or the selection (c2 B6): the
panel keeps showing what it was filled with until the selection changes. What the selection refers to after
such a refill is TR-2's.

## 7. Compared with the inventory screen's panel

The same panel, read and filled by the same routines (`inv` 4.6; c2 B1, B2); its differences come from the file
and from the trade window (c1 D13):

- the two captions «вес» and «состояние» of `auto`, which `inventory_item.xml` lacks;
- no `static_condition` caption and no `image_static` (no item picture);
- `static_cost` shows the trade price of 3.3 instead of the item's `cost`;
- other rectangles and looks (section 2): the name on one line in `graffiti22`, the price in `graffiti32`, a
  wider and lower description list;
- the inventory screen's panel is drawn in `descr_static` (`inv` 4.6), this one in `desc_static` (`TRW` 2).

The weapon and artefact blocks, which `inv` 4.6 leaves dependent, are the same in both panels' files (both
include `ui\af_params.xml`, `ui-layout` 1.2) and are filled by the same routines (sections 4, 5) (c2 B2).

## 8. The wide-screen variant

`trade_item_16.xml` (read when `ui-layout` 1.1's `_16` rule applies; the panel is then in `desc_static` at
(258, 22), `TRW` 13) differs from `trade_item.xml` in (c1 D3, D4, D6, D12):

| Part | `trade_item.xml` | `trade_item_16.xml` | Absolute (wide) |
|---|---|---|---|
| `static_weight` | (215, 46) | (215, 43) | (473, 65) |
| `static_cost` | (455, 13), `graffiti32` | (390, 13), `graffiti22` | (648, 35) |
| `descr_list` | 545 wide | 477 wide (description 461 without a scroll bar) | (274, 91) |
| `condition_progress` | x 450 | x 383 | (641, 72) |
| caption 1 | (160, 45) | (160, 43) | (418, 65) |
| caption 2 | (350, 45) | (300, 43) | (558, 65) |
| artefact block and lines | 257 wide, text at x 17 | 194 wide, text at x 13; chemical-burn picture `ui_icons_newPDA_showpers_e` | |

`static_name` (absolute (274, 35)), the weapon block and all other attributes are as in `trade_item.xml`
(c1 D3, D5). No part has `stretch`.

## 9. Worked example

Trading, 1024 × 768, the player character clicks a cell item of `af_medusa` in its own bag list (how the click
selects is TR-2's). The panel (absolute (225, 22)) shows (c1 D11, D12, D14, c2 B2, B4):

- at (241, 35), `graffiti22` orange: «"Медуза"» (the string table's text includes the quotes);
- at (440, 68): `0.50 kg`; to its left, right-aligned in (385, 67) 50 × 18, «вес»; at (575, 67) «состояние»;
- at (680, 35), `graffiti32`: the price of one `af_medusa` from the partner's trade on the player character's side
  (PS-9), e.g. `1000 RU` if that price were the section's `cost` 1000 (the number is PS-9's);
- at (675, 72): the condition bar, full and green for an artefact in condition 1;
- from (241, 91): the artefact block with «Радиация %c[red] +5 » at y 0 and «Пулестойкость %c[green] +2 %» at
  y 20, then from y 40 the description «Образуется в аномалии «трамплин». …» wrapped to 529 units.

After the trade button is pressed with something offered, the panel is empty (section 6).

## 10. Unestablished and believed

- The price of 3.3 and so the number in `static_cost` (PS-9, #256).
- Which inputs select a cell item, which item of a grouped cell is shown, and what the selection refers to after
  the lists are refilled (TR-2, #1481).
- That a missing artefact key stops the game (section 5; believed from `ltx-config`), and that `af_base` is never
  an item (believed).
- What the shipped weapon parameter functions return (section 4; the script's).

## 11. Coverage

The names `trade-scope` section 6 gives TR-3: `trade_item.xml`, `file:trade_item_16.xml` (sections 1, 8);
`<static_name>@trade_item`, `<static_weight>@trade_item`, `<static_cost>@trade_item`, `static_cost`,
`<auto>@trade_item`, `<condition_progress>@trade_item`, `<descr_list>@trade_item` (sections 2, 3);
`<wpn_params>@trade_item` (section 4); `<af_params>@trade_item` (section 5). All the element names occur in
`xrGame.dll` (c2 B9).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll` (6,246,400 bytes).
- Data examined: the winning copies of `config\` (as extracted for the approved `pda-scope`): `trade_item.xml`,
  `trade_item_16.xml`, `af_params.xml`, `af_params_16.xml`, `inventory_item.xml`, `color_defs.xml`, the texture
  descriptions, the string tables, and the `system.ltx` tree (`[actor_condition]`, the artefact, absorption and
  item sections).
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; the decompilation and instruction
  listing made for the approved `pda-controls`, `talk-window` and `trade-window` work; class tables found by
  run-time type information): the item panel's reading, filling and drawing; the weapon and artefact blocks'
  reading and filling; the trade window's selection routine, deal, totals, update and refill; constants and
  strings read from the file. No debugging or execution; the game was not run.
- Checks: `checks/trade-item-panel/c1_data.py`, `c2_binary.py` (with the `talk-window`, `talk-window-input` and
  `pda-scope` helpers), run with `python3 -I run_all.py`; all 64 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
