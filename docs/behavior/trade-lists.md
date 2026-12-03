# Trade item lists

Behaviour specification TR-2 of `docs/behavior/trade-scope.md` (section 4) for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): the four item lists of the trade window — the player character's bag, the partner's
bag and the two offers — which items the bag lists hold when the window opens and when they are filled again,
which of the player character's items are marked as not wanted by the partner, their cells, grouping and order,
selecting an item and what that shows in the item panel, moving items between a bag and its offer (double click,
drag and drop, other inputs; nothing crosses to the other side), how the lists change after a deal, the captions
of both offers, and the keyboard and mouse input on the lists.

It builds on, without repeating, the approved specifications `ui-layout`, `text-and-fonts` (`docs/formats/`),
`trade-window` (cited as `TW`), `inventory-screen` (`inv`), `script-api-inventory` (`S`),
`script-api-dialogs-and-trade` (`R`), `character-items` (`CI`), `player-state` (`pstate`) and `title-menu`
(`docs/behavior/`), cited by name and section.

Left to the other specs of `trade-scope`: what the item panel shows (TR-3, `trade-item-panel`); prices, the
totals' values, the money texts, the deal itself and its item and money transfers (PS-9, `trade-transfers`); the
window, its opening and closing (`TW`).

Conventions:

- Every fact carries its check, a script in `checks/trade-lists/` of the dirty workspace: `c1` = `c1_data.py`
  (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), followed by the label of the assertion
  (e.g. c2 B5). `run_all.py` runs both (`python3 -I run_all.py`); all 57 pass. File paths are archive paths of the
  winning copies; layout files are in `config\ui\`.
- **Player character**, **partner**, **trade window** and **trading** are `TW`'s. The four lists are named
  **player's bag list**, **partner's bag list**, **player's offer** and **partner's offer** (`TW` 2, elements
  13–16). The two bag lists are on one **side** each with their offers: the player character's side (its bag list
  and offer) and the partner's side.
- **List**, **grid**, **cell item**, **grouping**, **similar**, **first free room**, **placing at a position**,
  **drag picture** and **target list** are those of `inv` 3.2, 4.2, 4.3 and 5.3. An item's **weight** and the
  **carried weight** are `pstate` 3.4's.
- **Trade parameters**, their **buy part**, **sell part**, a part's **item list** and the **show list** are
  `R` 5.3's; the **default** parameters are those of `R` 5.2.
- Statements are static (from `bin\xrGame.dll`; the game was not run) or measured (from the game data), unless
  marked **believed** (with the reason) or **unestablished**.

## 1. The four lists

### 1.1 Layout

The four `dragdrop_list` elements of `trade.xml` (c1 D1):

| List | Rectangle (relative) | Absolute (`TW` 2) | Cells | Columns × rows | `group_similar` | `unlimited` |
|---|---|---|---|---|---|---|
| player's bag list | (29, 37) 266 × 410 | (49, 307) | 41 × 41 | 6 × 10 | 1 | 1 |
| partner's bag list | (18, 35) 262 × 410 | (723, 305) | 41 × 41 | 6 × 10 | 1 | 1 |
| player's offer | (31, 37) 303 × 164 | (369, 297) | 41 × 41 | 7 × 4 | 1 | 1 |
| partner's offer | (31, 37) 303 × 164 | (369, 517) | 41 × 41 | 7 × 4 | 1 | 1 |

No list has `custom_placement` or any other attribute, or children (c1 D1); `custom_placement` therefore takes
its default 1 (c2 B1).

### 1.2 What the lists are

Each list is an item list of the kind of `inv` 3.2, read by the same reader as the inventory screen's five lists
(c2 B1): its grid, growth (with `unlimited` 1 a row is added whenever no room is free), scroll bar, cell
backgrounds and the drawing of its cell items are as `inv` 3.2 and 4.2 say. The grid blocks at the starting rows
fit their lists: 246 × 410 units in the bag lists, 287 × 164 in the offers (c1 D2). A bag list shows its scroll bar
from 11 rows of cells on, an offer from 5 rows (c1 D2).

Cell items are made as in the inventory screen (`inv` 4.2: icon, size *w* · `cell_width` × *h* · `cell_height`,
weapon addons on the icon, count text) (c2 B7). Grouping (`group_similar` 1) and the test for similar items are
`inv` 4.3's (c2 B4); so two weapons of one section group only when they are in the same place (slot, belt or
backpack, `inv` 4.3).

## 2. What the bag lists hold

### 2.1 Filling

When the window is set up (`TW` 7.2 item 4), after the four lists are emptied (c2 B7):

1. The **player character's items** are collected: exactly the items it offers for trade by `S` 3.4 (backpack,
   then belt, then the slot items of `S` 3.4; each with `can_trade` true, `quest_item` false and allowed by the
   owner) (c2 B7). They are sorted by the backpack order of `inv` 4.3 (greater grid width first, then greater grid
   height, then for one section the greater object id first, then an order **unestablished** there) over all of
   them together, whatever their place (c2 B7). In that order each becomes a cell item, is marked when the partner
   does not accept it (section 3) and is added to the player's bag list without a position (grouping, else the
   first free room, `inv` 4.3) (c2 B4, B7).
2. Then the **partner's items** are collected the same way from the partner's inventory (the inventory `TW` 7.2
   item 3 takes), sorted the same way and added to the partner's bag list without a position, unmarked
   (c2 B7).

Both offers stay empty. The same filling of one side's bag list follows each refresh of that side (section 6).

### 2.2 Which items an owner offers

`S` 3.4 lists who allows what; this specification adds which item list its first rule asks: the rule that allows
every item whose section is in neither the owner's own nor the default parameters' item list asks the **sell
part's** item list (the list a `sell_condition` section fills, beside the sell factors), not the buy part's
(c2 B6). So:

- **The player character** offers every item of its backpack, belt and non-persistent slots (and the grenade of
  slot 3) that can be traded, is not a quest item and is in neither its own nor the default sell item list
  (`S` 3.4, c2 B6). No shipped script fills the default lists (no script calls the global `sell_condition`,
  `buy_condition` or `show_condition`, c1 D4); that nothing fills the player character's own lists is **believed**
  (the shipped scripts call the `game_object` forms on the partners whose logic names a trade file, `CI` 10).
- **A live stalker** offers every tradable item it does not keep for itself (`S` 3.4, `CI` 6; the kept items'
  open points are `CI`'s and #279's).
- **The trader** alive offers every tradable item but the PDA that is in neither its own nor the default sell
  item list (`S` 3.4, c2 B6).
- **A dead partner**: a stalker with health 0 or less offers the items its show list answers for and only the slot
  items while its slots still count (`S` 2.2, 3.4); the trader with health 0 or less offers every tradable item
  (`S` 3.4). The lists are filled only at the set-up and at a refresh (section 6), so a partner that dies while the
  window is shown keeps the items listed until its inventory next changes; the window closes when the talk ends
  (`TW` 9.2).

## 3. Items the partner does not accept

### 3.1 The acceptance test

An item of the player character **is accepted** by the partner when both hold (c2 B6):

1. its section is in neither the partner's own buy item list nor the default buy item list (the lists a
   `buy_condition` section fills, beside the buy factors; `R` 5.3) — the partner here is the talk partner given to
   the set-up (`TW` 7.2; the same character with the shipped talks);
2. *W* − *P* + *w* + *O* ≤ *M*, where *W* is the partner's carried weight (all items of its inventory, computed
   anew), *P* the weight of all items in the partner's offer, *w* the item's weight, *O* the weight of all items in
   the player's offer (grouped items included in *P* and *O*), and *M* the maximum weight stored in the partner's
   inventory (c2 B6). *W* and *M* are those of the inventory `TW` 7.2 item 3 takes for the partner (the same
   character as the talk partner with the shipped talks).

*M* is `[inventory] max_weight` when the inventory is made, replaced by a section's `inv_max_weight` when present
(c2 B6); `CI` 4 gives the shipped values (1000.0 for every stalker; the trader's is `max_item_mass` × 1000 =
10,000,000 for `m_trader`, c1 D4). **Disputed in review:** the rule above is incomplete: the trader's maximum
weight is written by a third source, its section's `max_item_mass` × 1000 when the trader loads its section
(`CI` 4); neither `[inventory] max_weight` nor `inv_max_weight` gives the 10,000,000 quoted here. Whether a worn outfit's addition (`CI` 4) is part of *M* here is
**unestablished**: the test adds nothing to the stored value (c2 B6).

The test is not made for the partner's items: the player character's carrying limit is not tested by the lists
(c2 B7, B4).

### 3.2 The mark

When the player's bag list is filled (2.1, section 6), each item that is not accepted at that moment gets the
**colour** (255, 100, 100) with alpha 255 on its cell item (c2 B7): the texture colour of `ui-layout` 5.1, which
multiplies the icon's texels, so the icon is drawn tinted red; other cell items keep opaque white (c2 B8). Nothing
sets the colour back, and nothing else sets it (c2 B8): the mark reflects the moment of filling, not later moves.
A marked item can still be moved to the offer when the test passes at the time of the move (4.2), and an unmarked
one is refused when it fails then.

## 4. Moving items

### 4.1 The moves

Exactly four moves exist (c2 B3, B4):

| From | To | Condition |
|---|---|---|
| player's bag list | player's offer | the item is accepted (3.1) at that moment |
| player's offer | player's bag list | none |
| partner's bag list | partner's offer | none |
| partner's offer | partner's bag list | none |

Each move takes **one item**: the moved cell item is taken out of its list without force, so a cell item that
groups *n* ≥ 2 items gives up one cell carrying one item (the item it showed), and the group stays with *n* − 1
items; a single item leaves its list (c2 B4, B5). The taken cell item is added to the target list without a
position: it joins a similar cell item there (grouping) or goes to the first free room, adding a row if needed
(`inv` 4.3, 3.2) (c2 B4). Then the totals are refreshed (PS-9) (c2 B4). A move changes no inventory: items change
hands only by the deal (PS-9, section 7). A refused move (the test fails) changes nothing and gives no feedback
(c2 B4); no move or selection plays a sound (c2 B14; `TW` 12).

No input moves an item to the other side's lists: dropping a cell item on a list of the other side does nothing
(c2 B3).

### 4.2 Double click

A double click (`title-menu` 4.4, as `inv` 5.2) on a cell item first selects it (section 5) and then makes the
move of the table from the cell item's list (c2 B3). Nothing else follows (no use or equip of the item, unlike
`inv` 5.5) (c2 B2, B3).

### 4.3 Drag and drop

Dragging is as `inv` 5.2–5.3: mouse movement with the left button held over a cell item selects it and starts a
drag (the trade window lets every drag start) (c2 B2, B3); the drag picture follows the cursor; the target list
is the list under the cursor (c2 B15). The left release selects the dragged cell item (section 5) and then, by
source list *S* and target list *T* (c2 B2, B3):

1. *T* is none (released outside the lists): nothing happens.
2. *T* = *S*: the whole cell item (with all the items grouped in it) is placed at the drop position in the same
   list, as `inv` 5.3 case 2 (custom placement is 1, section 1.1); no inventory and no total changes.
3. *T* ≠ *S* and (*S*, *T*) is a move of the table: that move (4.1), one item, added without a position (the drop
   position is not used).
4. *T* ≠ *S* otherwise (the other side's lists, or a bag list to the other bag list): nothing happens.

### 4.4 Other inputs

A right press on a cell item selects it and does nothing else (no context menu) (c2 B2, B3). A left press
selects it (`inv` 5.2). The wheel over a list scrolls it while its scroll bar is shown (`inv` 3.2). Keys move
nothing: the lists and the window only pass keys on (`TW` 10), and a cell item reacts to a key only when the key
equals its own key code, which is 0 when the cell item is made and set by no routine of the lists and cell
items (c2 B13); that no other routine sets it on a cell item is **believed** (the other writers of that field found
read buttons' `accel` or belong to other window kinds).

## 5. Selection

### 5.1 What selects

The **selected item** of the trade window is one cell item or none. A left press, a right press, a double click,
the start of a drag and the drop of a dragged cell item select that cell item (c2 B2, B3). It becomes none when the
window is shown (`TW` 7.3) and after the trade button's deal, carried out or refused for money (c2 B11). A
refresh (section 6) does not change it (c2 B10); what the item panel shows after a refresh removed the selected
cell item is **unestablished**. No highlight of the selected cell item was found (as `inv` 4.2).

### 5.2 What selecting shows

Only when the selection changes (c2 B9):

1. the item panel is set to the cell item's item — for a group, the item the cell item shows — or to nothing
   (TR-3 says what it then shows);
2. when there is an item and the panel has its price text (TR-3), that text becomes "*n* RU", where *n* is the
   price that the partner's trade gives the item (PS-9), asked for the player character's side when the cell item is
   in the player's bag list or offer and for the partner's side otherwise (c2 B9).

## 6. Refresh when an inventory changes

Every update of the trade window (`TW` 10, first step) compares each side's inventory change stamp with the
current frame number (c2 B10). An inventory's stamp is set to the frame number whenever it takes or drops an item
(`S` 2.2) (c2 B10). When the player character's inventory changed in the current frame, its side is refreshed;
when the partner's did, the partner's side; when both did, both (c2 B10). A refresh, in order (c2 B10):

1. empties the side's bag list and its offer (both sides' when both are refreshed, the player character's first);
2. refreshes the totals (PS-9);
3. fills the side's bag list again as in 2.1 (the player character's with the marks of section 3, then the
   partner's).

So any change of a side's inventory while trading — an item taken or dropped by the character, a transfer of the
deal — returns that side's offered items to its bag list. That a change made later in a frame than the trade
window's update (for example by the deal's transfer, PS-9) is never seen by this comparison is a consequence of the
rule; whether the deal's transfers are carried out before or after the trade window's update of their frame is
**unestablished** here (PS-9).

## 7. After a deal

When the trade button's deal (PS-9) finds both offers empty, nothing happens (c2 B11). When it is refused for
money, the lists stay as they are and the selection becomes none (c2 B11). When it is carried out (c2 B11):

1. while the player's offer has cell items, its first cell item gives up one item (as 4.1), the item is handed
   over to the partner (PS-9) and the cell is added to the **partner's bag list** without a position;
2. then likewise every item of the partner's offer goes to the **player's bag list**;
3. the selection becomes none.

Both offers are then empty and each item shows in the bag list of its new owner. Items moved this way keep their
cell items, so an item of the partner's offer that ends in the player's bag list is unmarked until the next filling
(section 3.2). When the transfers change the inventories, the refresh of section 6 rebuilds the bag lists (sorted,
marked) — subject to the frame comparison of section 6.

## 8. The captions of the offers

Each offer background carries a caption (`TW` 2, elements 11 and 12), both read from the one `price_mt_static` of
the file (`TW` 2): a caption of three **phrases**, each a text drawn with its top-left at the caption's top-left
plus the phrase's `x` and `y`; the caption draws no picture or text of its own (c1 D3, c2 B12). Each phrase's text
is the string-table translation of its element text (`text-and-fonts`), its font and colour those of the phrase
element (c2 B12):

| Phrase | `x`, `y` | Font, colour | Player's offer | Partner's offer |
|---|---|---|---|---|
| 1 | 0, 0 (`width` 170) | `graffiti22` (238, 153, 26) | `ui_st_your_items` «Вещи Меченого» | `ui_st_opponent_items` «Рюкзак» |
| 2 | 175, 0 | `graffiti22` (220, 185, 140) | `ui_st_price` «Цена» | `ui_st_price` «Цена» |
| 3 | 230, 0 | `graffiti22` (240, 215, 185) | the player's offer total, "*n* RU" (PS-9) | the partner's offer total, "*n* RU" (PS-9) |

(c1 D3; c2 B12.) The partner's first phrase is read as «Вещи Меченого» from the file and replaced by the
translation of `ui_st_opponent_items` at every set-up (`TW` 7.2 item 1) (c2 B12). The totals are written into the
third phrase of both captions whenever they are refreshed (PS-9) (c2 B12). Absolute phrase positions: x 373, 548
and 603 at y 270 (player's offer) and 490 (partner's offer) (c1 D3). How a phrase's text is placed relative to that
point (alignment, the role of `width`) is **unestablished** (believed: left and top, as a single-line text of
`ui-layout` 7.3).

## 9. Keyboard and mouse summary

| Input | On | Effect |
|---|---|---|
| left press | a cell item | selects it (5.1) |
| double click | a cell item | selects it, then its move (4.2) |
| left button held, mouse moved | a cell item | selects it and starts a drag (4.3) |
| left release while dragging | anywhere | selects the dragged item, then 4.3 |
| right press | a cell item | selects it (4.4) |
| wheel | a list | scrolls it while its scroll bar is shown (`inv` 3.2) |
| any key | — | nothing on the lists (4.4) |

There is no keyboard navigation or selection of items, and no gamepad input (`TW` 14).

## 10. The wide-screen variant

`trade_16.xml`'s lists differ only in size and grid (c1 D1): bag lists (29, 37) and (29, 35), 296 × 410; offers
(31, 37) 296 × 164; all with cells 31 wide and 41 high, 9 columns, 10 rows (bags) and 4 rows (offers),
`group_similar` 1 and `unlimited` 1, no other attribute (absolute positions `TW` 13). Grid blocks 279 × 410 and
279 × 164 (c1 D2). A cell item is *w* · 31 × *h* · 41 units, so icons are drawn narrower than in `trade.xml`
(`inv` 4.2). The captions are the same three phrases (c1 D3), at x 385, 560 and 615 (c1 D3, `TW` 13).

## 11. Worked example

The trader at a New Game uses `trade_trader.ltx` (`trade-scope` 1.6; c1 D4), whose `buy_condition` section
`trader_generic_buy` lists `mutant_flesh_eye` without a value (`;NO TRADE`) (c1 D4). Once the trade manager has
read it into the trader's buy part (`CI` 10; when is `CI`'s), suppose the player character carries one flesh eye
in its backpack (`mutant_flesh_eye`: `can_trade` on, no `quest_item`, grid 1 × 1, weight 0.2; c1 D4):

- it is in the player's bag list (the player character offers it, 2.2, believed its own sell list empty);
- its cell item is drawn tinted (255, 100, 100) (3.2), because the trader's buy item list names it (3.1 item 1);
  the weight condition alone would pass (the trader's maximum weight is 10,000,000, c1 D4);
- double-clicking it or dragging it onto the player's offer selects it but moves nothing (4.1);
- dragging it within the player's bag list moves it to the drop cell when that room is free (4.3 case 2).

## 12. Unestablished and believed

- That nothing fills the player character's own trade item lists (2.2, believed).
- Whether a worn outfit's addition to the carrying limit is part of the partner's maximum weight in the test (3.1).
- What the item panel shows after a refresh removed the selected cell item (5.1).
- That no routine sets a cell item's key code, so no key acts on items (4.4, believed).
- Whether the deal's transfers change the inventories before or after the trade window's update of their frame,
  and so whether section 6 rebuilds the bag lists after a deal (6, 7; PS-9).
- How a caption phrase's text is placed relative to its point (8; believed left and top).
- The internal order of different sections of equal grid size (2.1, from `inv` 4.3).

## 13. Coverage

The names `trade-scope` section 6 gives TR-2: `<dragdrop_list>@trade` (sections 1, 10), `cfg:quest_item` (2.1,
2.2: an item with `quest_item` true is in no bag list, `S` 3.4), `str:ui_st_opponent_items` (section 8). Both offers'
captions, including `ui_st_your_items` (the scope's review gap), are section 8's; their third phrases' values are
PS-9's.

## Gaps found in review

- 5.1 leaves open what the item panel shows after a refresh removed the selected cell item, while `trade-item-panel`
  section 6 states that the panel keeps the item it was filled with; what the trade window's selection refers to
  once its cell item has been removed by a refresh, and so whether selecting a newly made cell item always refills
  the panel, is not stated.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll` (6,246,400 bytes).
- Data examined: the winning copies of `config\` and `scripts\` (as extracted for the approved `pda-scope`):
  `trade.xml`, `trade_16.xml`, the string tables, `system.ltx` and its item sections, `trade_trader.ltx`,
  `esc_trader.ltx`, every script (for calls of the global trade-parameter functions).
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; the decompilation and instruction
  listing made for the approved `pda-controls`, `talk-window`, `talk-window-input` and `trade-window` work; class
  tables found by run-time type information): the trade window's set-up, list handlers, moves, acceptance test,
  selection, update refresh and deal aftermath; the item list's reader, message handling, adding, taking out and
  drag and drop; the cell items' making, colour and key handling; the multi-text caption's reader and drawing; the
  trade parameters' reading and item-list tests; the inventory's collection of offered items, weight and change
  stamp. No debugging or execution; the game was not run.
- Checks: `checks/trade-lists/c1_data.py`, `c2_binary.py` (with the `talk-window` and `talk-window-input`
  helpers and the `pda-scope` LTX reader), run with `python3 -I run_all.py`; all 57 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
