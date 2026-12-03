# Trade window

Behaviour specification TR-1 of `docs/behavior/trade-scope.md` (section 4) for S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): the window in which the player character trades with its talk partner, as a part
of the talk screen: how it is reached and that nothing else opens it, what readying a speaker's trade at a talk
start does, its layout from `trade.xml` and `trade_16.xml` (backgrounds, the two character panels, the two bags,
the two money statics, the two offers, `desc_static`, `desc_frame_window`, the two buttons), what opening it does
(the information portion `ui_trade`, the callback `trade_start`), how it closes (its leave button and message 52,
the keys, the talk screen's own closing: the partner's death or departure, the player character's death, the
talk ending) and what closing does (`ui_trade_hide`, `trade_stop`), its update, saving while it is open, its
sounds, and what `trade_btn` is.

It builds on, without repeating, the approved specifications `ui-layout`, `text-and-fonts` (`docs/formats/`),
`talk-window` (cited as `TW`), `talk-window-input` (`TWI`), `talk` (DG-3), `pda-controls`, `save-load-screens`,
`inventory-screen` (`inv`), `info-portions`, `console-key-bindings`, `console-log`, `character-identity`,
`script-api-dialogs-and-trade` (`R`), `script-api-object-event-callbacks` (`O`), `talk-trade-switch`, `hud-scope` and
`trader-and-crows-scope` (`docs/behavior/`), cited by name and section.

What the window holds is left to the other specs of `trade-scope`: the four item lists, their captions, moving
items and the keys and clicks on items (TR-2, `trade-lists`); the item panel inside `desc_static` (TR-3,
`trade-item-panel`); the deal, the prices, the totals, the money statics' texts, the trade button's action, the
two money messages and the callbacks `trade_sell_buy_item` and `trade_perform_operation` (PS-9,
`trade-transfers`). The talk window's trade button, the trade-enabled flags and `switch_to_trade` are DG-10's
(#908); this specification states the switch as far as the trade window goes.

Conventions:

- Every fact carries its check, a script in `checks/trade-window/` of the dirty workspace: `c1` = `c1_data.py`
  (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), followed by the label of the
  assertion (e.g. c2 B5). `run_all.py` runs both (`python3 -I run_all.py`); all 76 pass. File paths are archive
  paths of the winning copies; layout files are in `config\ui\`. The revision's facts carry `c3` =
  `checks/fix-1916-2012/run_all.py` (`python3 -I run_all.py`; all 27 pass), e.g. c3 F2.
- "Element", "window", "static", the absolute rectangle, a picture's size with and without `stretch`, and the
  drawing order are those of `ui-layout` 4 and 5. Positions and sizes are in units of the 1024 × 768 space;
  "absolute" gives a rectangle in that space.
- **Player character** and **partner** are those of `trade-scope`; the partner is the player character's talk
  partner (DG-3 1). The **talk screen** is `TWI`'s: the in-game window holding the talk window and the trade
  window (`TW` 2). **Trading** is the state between the start of section 8 and its stop.
- A **trade** is the record every character that can talk (the player character, a stalker, the trader) keeps
  for trading; its **own kind** is 1 for a trader, 3 for the player character and 2 for a stalker (c2 B9).
- Statements are static (from `bin\xrGame.dll`; the game was not run) or measured (from the game data), unless
  marked **believed** (with the reason) or **unestablished**.

## 1. Creation and files

- The trade window is made once, when the talk screen is made with the level's single-player interface (`TW` 1),
  right after the talk window; it is attached to the talk screen after the talk window, so it is drawn after it
  (c2 B1). At once it reads its layout (below), is hidden (section 9; believed to give no portion then, as
  portions go only to a player character under control, c2 B8, which the level has not yet when its interface
  is made) and has no item selected (TR-3) (c2 B1).
- Its set-up loads `trade.xml` from the `ui` folder, so the `_16` rule of `ui-layout` 1.1 applies at that moment
  and `trade_16.xml` is loaded instead on wide screens; if the file cannot be loaded the game stops with "xml
  file not found" (c2 B1).
- The character panels load `trade_character.xml` (`trade_character_16.xml`) as the talk window's do (`TW` 1, 5;
  c2 B2); the item panel loads `trade_item.xml` (`trade_item_16.xml`), TR-3's.
- Pictures (c1 D3): `textures\ui\ui_top_background.dds` and `ui_bottom_background.dds` (1024 × 32 pixels),
  `ui_dg_inventory_exchange_trade.dds` (512 × 512), `ui_trade_list_back.dds` (512 × 256); the texture ids
  `ui_charinfo_left` (0, 0, 210 × 218) and `ui_charinfo_right` (813, 0, 211 × 218) of `ui\ui_inventory2`
  (1024 × 1024); `ui_hud_frame_moneyNumber` (905, 746, 119 × 46) and `ui_hud_frame_buyM` (450, 792, 574 × 232)
  of `ui\ui_hud` (1024 × 1024, `ui_hud.xml`); the button looks of section 5 in `ui\ui_common` (1024 × 1024).

## 2. Elements and drawing order

`trade.xml` and `trade_16.xml` have the same 20 top elements in the same order: `static_icon` (twice), `main`,
`top_background`, `bottom_background`, `button` (twice), `our_bag_static`, `our_money_static`, `dragdrop_list`,
`others_bag_static`, `other_money_static`, `dragdrop_list`, `static`, `dragdrop_list`, `static`,
`dragdrop_list`, `desc_frame_window`, `desc_static`, `price_mt_static` (c1 D1).

The window reads them in the following order, whatever their order in the file (c2 B2). The window itself
takes its rectangle from `main`: (0, 0) 1024 × 768 (c1 D1, c2 B2); `main` has no children. After `desc_static`
the window reads the `auto_static` children of the root (`ui-layout` 4.2; there are none, c1 D1).

| # | Element (index) | Read as | Attached to | Rectangle | Absolute |
|---|---|---|---|---|---|
| 1 | `top_background` | static | window | (0, 0) 1024 × 128 | (0, 0) |
| 2 | `bottom_background` | static | window | (0, 736) 1024 × 32 | (0, 736) |
| 3 | `static_icon` 0 (left picture) | static | window | (27, 22) 200 × 218 | (27, 22) |
| 4 | `static_icon` 1 (right picture) | static | window | (800, 22) 200 × 218 | (800, 22) |
| 3a | left panel | panel, section 4 | left picture | (0, 0) 200 × 218 | (27, 22) |
| 4a | right panel | panel | right picture | (0, 0) 200 × 218 | (800, 22) |
| 5 | `our_bag_static` (player character's bag) | static | window | (20, 270) 290 × 450 | (20, 270) |
| 6 | `others_bag_static` (partner's bag) | static | window | (705, 270) 305 × 455 | (705, 270) |
| 7 | `our_money_static` | static (PS-9) | player character's bag | (0, −17) 119 × 46 | (20, 253) |
| 8 | `other_money_static` | static (PS-9) | partner's bag | (168, −17) 119 × 46 | (873, 253) |
| 9 | `static` 0 (player character's offer background) | static | window | (338, 260) 347 × 212 | (338, 260) |
| 10 | `static` 1 (partner's offer background) | static | window | (338, 480) 347 × 212 | (338, 480) |
| 11 | `price_mt_static` (caption of the player character's offer) | multi-text static (TR-2, PS-9) | offer background 0 | (35, 10) 347 × 40 | (373, 270) |
| 12 | `price_mt_static` again (caption of the partner's offer) | multi-text static | offer background 1 | (35, 10) 347 × 40 | (373, 490) |
| 13 | `dragdrop_list` 0 (player character's bag list) | list (TR-2) | player character's bag | (29, 37) 266 × 410 | (49, 307) |
| 14 | `dragdrop_list` 1 (partner's bag list) | list | partner's bag | (18, 35) 262 × 410 | (723, 305) |
| 15 | `dragdrop_list` 2 (player character's offer) | list | offer background 0 | (31, 37) 303 × 164 | (369, 297) |
| 16 | `dragdrop_list` 3 (partner's offer) | list | offer background 1 | (31, 37) 303 × 164 | (369, 517) |
| 17 | `desc_static` | static | window | (225, 22) 507 × 232 | (225, 22) |
| 17a | item panel (`trade_item.xml`, TR-3) | item panel | `desc_static` | (0, 0) 507 × 232 | (225, 22) |
| 18 | `button` 0 (trade button) | button, section 5 | window | (350, 705) 157 × 48 | (350, 705) |
| 19 | `button` 1 (leave button) | button | window | (570, 705) 157 × 48 | (570, 705) |

(c1 D2, D3; c2 B2.) Both captions are read from the one `price_mt_static` of the file, its first occurrence
(c1 D5, c2 B2): three phrases at x 0 (170 wide), 175 and 230, `graffiti22`, with the texts `ui_st_your_items`,
`ui_st_price` and none; what the partner's caption and the third phrases show is TR-2's and PS-9's.

- **Drawing order.** The window draws nothing of its own: it draws its children in attachment order, then a
  shown money message of the deal (PS-9) (c2 B2). The window's children, in attachment order: both
  backgrounds, both pictures, both bags, both offer backgrounds, `desc_static`, the trade button, the leave
  button (c2 B2). A picture carries its panel; a bag carries its money static, then its list; an offer
  background carries its caption, then its list; `desc_static` carries the item panel (c2 B2). So each money
  static is drawn under its bag's list, and the buttons over everything else.

## 3. Pictures

Statics without `stretch` in `trade.xml` (c1 D2), so each picture is drawn at its pixel size from the
element's top-left plus its `texture_offset` (`ui-layout` 5.3):

- `top_background`, `ui\ui_top_background`: 1024 × 32 at (0, 0) (not the element's 128). `bottom_background`,
  `ui\ui_bottom_background`: 1024 × 32 at (0, 736) (c1 D2, D3).
- The pictures: `ui_charinfo_left` with `texture_offset` (−11, 0), drawn 210 × 218 from (16, 22);
  `ui_charinfo_right`, no offset, 211 × 218 from (800, 22), reaching x 1011 (c1 D2, D3).
- The player character's bag, path `ui\ui_dg_inventory_exchange_trade` with no texture rectangle: the whole
  512 × 512 picture from (20, 270), reaching (532, 782), past the screen's bottom and under the offer
  backgrounds drawn after it (c1 D2, D3).
- The partner's bag, the same path; its `texture` child has `width` 305 and `height` 455 (and no `x`, `y`), so
  the texture rectangle is (0, 0, 305 × 455) (`ui-layout` 5.2): drawn 305 × 455 from (705, 270) to (1010, 725)
  (c1 D2). The child's `mirror="h"` is not read (no text "mirror" occurs in `xrGame.dll`), so the picture is
  **not** mirrored: it shows the same top-left part of the texture as the player character's bag (c1 D2, c2 B3).
- The money statics, id `ui_hud_frame_moneyNumber`: 119 × 46 from (20, 253) and (873, 253). Their `text` child:
  centred, `y` 10, `graffiti22` (238, 155, 23), single line, no text in the file; the text is PS-9's (c1 D5).
- The offer backgrounds, path `ui\ui_trade_list_back` with no rectangle: the whole 512 × 256 picture from
  (338, 260) and from (338, 480), reaching x 850 and y 516 and 736; the second is drawn over the lower part of
  the first (c1 D2, D3).
- `desc_static`, id `ui_hud_frame_buyM`: 574 × 232 from (225, 22), reaching (799, 254), wider than its 507-unit
  element; the item panel keeps the element's 507 × 232 (c1 D3, c2 B2).

## 4. Character panels

Each picture element carries a panel: a window at (0, 0) with the picture element's own width and height
(200 × 218; with `trade_16.xml` 150 × 220), attached to it and read from `trade_character.xml`, the same panel
as the talk window's, with the same elements, reading, fill and update (`TW` 5; c2 B2). Its elements are
relative to the picture element's top-left (27, 22) or (800, 22), not to the offset picture: `icon_static` at
(45, 57) / (818, 57), `name_static` (50, 29) / (823, 29), the rank, community and relation lines at y 172, 186
and 199, x 50 / 823 (c1 D9).

At each switch to trade (section 7) the left panel is filled with the player character and the right one with
the partner, as at a talk start (`TW` 5; c2 B7); the refresh of `TW` 5 follows (so the right panel shows the
relation line and the left one does not). The values are #279's and `pda-scope` PD-14's, as in `TW` 5.

## 5. Buttons

Both `button` elements are push buttons read by the same reader as the talk window's trade button (`TW` 8,
`pda-controls` 4, `save-load-screens` 3.2) (c2 B4): base `ui_button_main01`, so the looks `_e` (0, 470), `_t`
(0, 518), `_d` (0, 422), `_h` (0, 566), each 157 × 48 of `ui\ui_common`, drawn at pixel size from the element's
top-left; caption `graffiti22` (238, 153, 26), centred; no `text_color`, accelerator, sound or hint (c1 D3, D4).

| Button | Rectangle | Caption | Click (left release over it after a press) |
|---|---|---|---|
| trade button | (350, 705) 157 × 48 | `ui_st_trade` «Торговать» | the deal (PS-9) (c2 B5) |
| leave button | (570, 705) 157 × 48 | `ui_st_leave` «Уйти» | back to the talk (section 9.1) (c2 B5) |

(c1 D4.) `highlight_text="1"` and `hR`, `hG`, `hB` on both are not read, as on the talk window's button (c1 D4,
c2 B4).

## 6. Not read or without effect

- `desc_frame_window` (frame `ui_frame_03`, (350, 22) 320 × 230): not read and not named in `xrGame.dll`, so it
  is never shown (c1 D1, c2 B3).
- `mirror="h"` of the partner's bag (section 3).
- `highlight_text`, `hR`, `hG`, `hB` of the buttons (section 5).
- The root element's own attributes in `trade_16.xml` (`x`, `y`, `w`, `h`, `r`, `g`, `b`, `texture`): the
  window's rectangle comes from `main` (c1 D1, c2 B3); that nothing reads the root's attributes is **believed**
  (the set-up reads only named elements).
- `trade_btn`: it occurs in no layout file; it is the window name the talk window gives its own trade button,
  under which it registers that button's click (`TWI` 3.4) (c1 D8, c2 B13). The trade window's two buttons have
  no name; the window recognises them by itself (c2 B5).

## 7. Reaching the window

### 7.1 The switch

The trade window is shown only by the **switch to trade**, which runs when the talk screen receives message 45
from its trade button (`TWI` 3.4) and when a script calls `switch_to_trade` on the player character while the
talk screen is shown (`R` 5.1), whether or not the talk window is shown, so also while trading (7.4)
(c2 B6, c3 F1). Nothing else shows, sets up or starts the trade window (c2 B6: no other
call of its show, set-up or start was found; only the talk screen makes a trade window). So a trade is reached
only from a talk (the binary's actions include none for trade, `trade-scope` 1.8). The switch does nothing
unless both the player character's and the partner's trade-enabled flags are set (`R` 5.1, `TWI` 3.4;
c2 B6); it tests nothing else, in particular not whether the talk window or the trade window is shown (c3 F1).
Then, in order (c2 B6):

1. the talk window is hidden, giving `ui_talk_hide` (`TWI` 6);
2. the trade window is set up for the player character and the partner (7.2);
3. the trade window is shown (7.3);
4. trading starts (section 8);
5. the trade window is brought to the top: at each level up to the root it is moved to the end of its
   parent's children (c2 B6). It is already the talk screen's last child (section 1), so this changes no
   drawing order (**believed**: the talk screen's own place among the in-game windows is the in-game
   interface's, `inv` 1);
6. if the partner is a trader that is playing a trader sound (`R` 6), the sound is stopped, the same stop as
   the talk screen's closing makes (`TWI` 5 item 1) (c2 B6).

The talk screen itself stays open: its opening effects stay in force (section 10).

### 7.2 Set-up

In order (c2 B7):

1. The first phrase of the partner's offer caption gets the string-table translation of `ui_st_opponent_items`
   («Рюкзак»; TR-2) (c2 B7, c1 D4).
2. The left panel is filled with the player character, the right one with the partner (section 4).
3. The window takes the player character's items and the partner's items (their inventories; TR-2), the player
   character's trade and the partner's trade. The partner's trade is the trade of the character that the player
   character's trade records as its partner (8.1), not looked up from the talk; with the shipped talks it is the
   talk partner, recorded when the player character's side started (DG-3 1). Fatal checks (`console-log` 3.8):
   "trade for object does not init yet" when the player character or that recorded character has no trade; a
   further failed check when the player character's trade records no partner (c2 B7). Every character makes its
   trade when it comes online, if it has none (`character-identity` 5; c2 B9), so neither occurs for a partner
   that can talk (believed: no talk partner lacks one). The partner's items (item 4) are likewise the
   inventory of that recorded character, not looked up from the talk; only the right panel (item 2) is filled
   with the talk partner the talk screen holds (c3 F4). With the shipped talks the two are the same character.
4. Both bags and both offer backgrounds are enabled; the four lists are emptied; the totals and the money texts
   are set (PS-9); the player character's items are listed in its bag list, then the partner's in the partner's
   bag list (TR-2) (c2 B7).

### 7.3 Showing

In order (c2 B8): `ui_trade` is given to the player character (as `info-portions` 7.3: single player, while the
controlled object is the player character; c2 B8); the window is shown and enabled; no item is selected (the
item panel shows nothing, TR-3); each child is reset (two of its fields cleared; **believed** its captured mouse
and keyboard state) (c2 B15); a pending money message of the deal (PS-9) is forgotten.

### 7.4 A switch while trading

The switch also runs while the trade window is shown: the talk window's trade button cannot be clicked then
(the talk window is hidden), but a script's `switch_to_trade` acts whenever the talk screen is shown (7.1, `R` 5.1) (c3 F1). None of
its steps tests whether trading is going on, so they all run again, in the order of 7.1 (c3 F2):

1. the talk window is hidden again, giving `ui_talk_hide` again (`TWI` 6; the player character already holds
   it, so nothing new is received, `talk-trade-switch` 4.5);
2. the trade window is set up again (7.2): the readied trades and the panels are taken again, the four lists are
   emptied and both sides' items listed again in the bag lists (c3 F2);
3. it is shown again (7.3): `ui_trade` is given again (already held), no item is selected, the children are
   reset, a pending money message is forgotten;
4. trading starts again (8.2): a trader partner receives a further `trade_start` without a `trade_stop`
   between; the window keeps its record that trading has started;
5. it is brought to the top again and a trader partner's trader sound is stopped (7.1 steps 5, 6).

No shipped script calls `switch_to_trade` (c3 F3), so with the shipped data this never happens.

## 8. Trading: start and stop

### 8.1 Readying a trade at a talk start

When a side of a talk starts (DG-3 1: the partner on accepting, the player character after it) that speaker's
trade is readied with the other speaker; nothing else readies a trade (c2 B10). Readying (c2 B10):

1. records the other speaker as the trade's partner, with its kind: 1 when it is a trader, else 3 when it is the
   player character, else 2 when it is a stalker; a speaker of none of these kinds, or the trade's own
   character, is not recorded, and the earlier record (if any) stays;
2. sets the trade's trading mark, keeps the server time as its start time and clears a further mark of the
   trade, one that the deal's item transfer sets (PS-9) (c2 B16).

Which routines read the trading mark and the start time is **unestablished**.

### 8.2 Start

After the window is shown (7.1 step 4), for the player character's trade and then the partner's: when the
trade's own kind is 1 (a trader), the trader is marked as trading and receives the callback `trade_start`
(number 0, no arguments; `O` 4) (c2 B9). The player character's own kind is never 1, so only a trader partner
receives it; a stalker partner receives nothing. The window then records that trading has started (c2 B9).

### 8.3 Stop

When the window is hidden (section 9) and trading has started: for the player character's trade and then the
partner's, when its own kind is 1, the trader's trading mark is cleared and the trader receives `trade_stop`
(number 1, no arguments; `O` 4); the window records that trading has stopped (c2 B8, B9). Nothing else stops
trading (c3 F2). So a hide without a start gives no `trade_stop`, and a hide after one or more starts gives
exactly one: each switch while trading (7.4) gives a further `trade_start`, and the next hide gives one
`trade_stop` for all of them (c3 F2). No shipped script calls `switch_to_trade` (c3 F3), so with the shipped
data each `trade_start` is followed by exactly one `trade_stop`.

No trader routine, and no routine that treats an object as a trader, refers to the trader's trading mark except
the start and the stop, which write it (c2 B16); what it is for is **unestablished** (believed none; the
trader's reaction to a trade is `mob_trade`'s, through the callbacks, `trader-and-crows-scope`).

## 9. Closing

### 9.1 The leave button

A click on the leave button sends message 52 (`TRADE_WND_CLOSED`) to the window's parent, the talk screen (the
window has no other message target: none is set, c2 B5) (c2 B5). The talk screen then shows the talk window
again (giving `ui_talk`, `TWI` 6) and hides the trade window (9.3) (c2 B5, `TWI` 3.4). The talk goes on: the
talk window shows its answer log and question list as they were (believed: nothing of the switch or the return
empties them; their refill is `TWI` 4.2's). What the talk does after 52 beyond this is DG-10's.

### 9.2 Every other way

The trade window has no other closing of its own; it is hidden whenever the talk screen sets up a talk or
closes (c2 B6), so it closes with the talk screen (`TWI` 5), on:

- a press of the key bound to `use` (default F) or to `quit` (default Esc), as `TWI` 3.1 and 3.2 say: they close
  the whole talk screen, not only the trade window, and `quit` opens no menu (the rule `narrowed-specs-scope`
  SL-3 leaves to the talk screen); with a partner of the special mode (`TW` 9) `use` never acts, paused or not
  (`TWI` 3.1 item 1), and `quit` acts only while the game is paused (`TWI` 3.2) (c3 F5);
- the talk screen's update (`TWI` 4.1): the player character no longer talking, either speaker gone, or the two
  more than 3 m apart (not with a special-mode partner). So the **partner's death** ends the trade when the
  talk ends by DG-3 5.3 (the partner's side stops at its scheduled update, then the player character's, then
  the screen closes); trading goes on until then. The **partner's departure** (its object removed, or more than
  3 m away) closes the screen at its next update;
- the **player character's death** (`inv` 1.2 item 4, `TWI` 5 item 4);
- a talk starting while the talk screen is open (`TWI` 7.3).

The keys bound to `inventory` and to the PDA's actions do nothing while the talk screen is open (`TWI` 3.1, 7.1),
and the inventory screen does not open over the trade window (`inv` 1.1).

### 9.3 What hiding does

In order (c2 B8):

1. `ui_trade_hide` is given to the player character (as 7.3);
2. the window is hidden and disabled;
3. if trading has started, it stops (8.3: `trade_stop`);
4. a pending money message of the deal is forgotten, and both money messages (`not_enough_money_mine`,
   `not_enough_money_other`) are removed from the HUD's messages (`hud-scope` spec 8), whether shown or not;
   this removal is made only when the level's HUD has its game interface (c2 B8, c3 F7). At the hides made at
   the window's creation (section 1) it has none: the single-player interface, and with it the talk screen and
   the trade window, is made before the HUD records it as its game interface (a reload of the interface first
   drops the old one), so those hides remove no message (c3 F7);
5. the four lists are emptied.

Hiding happens at every talk start and every closing of the talk screen, trading or not, so `ui_trade_hide` is
given then too (`TWI` 6); it does not touch the player character's talk (`TWI` 5 does).

## 10. While the trade window is shown

- **The talk screen stays the topmost in-game window**, so its opening effects hold (`TWI` 1.2, 2): the game
  is not paused; the HUD indicators are hidden; the menu cursor is shown; the player character does not move or
  act; the console opens as usual (`TWI` 3.6). The trade window adds no effect of its own (c2 B6, B8).
- **Pause**: while the game is paused the talk screen takes no mouse or key input except `use` and `quit`
  (`TWI` 3.1, 3.6), so the trade window's buttons and lists do not react then.
- **Keys** reach the trade window through the talk screen (`TWI` 3.1 item 4): the window passes them to its
  elements; of these only buttons (their accelerator, none here) and the items in the lists (their own key,
  TR-2) take one (c2 B12). With a special-mode partner the talk screen takes every key itself (`TWI` 3.1).
- **Mouse**: presses, releases, movement and the wheel go to the enabled elements under the cursor as `TWI` 3.4
  and 3.5 say; the hidden talk window gets none. The buttons react as section 5; the lists are TR-2's.
- **Update** (c2 B11): every update of the talk screen updates its shown children, so the trade window is
  updated once per update of the talk screen while it is shown. The trade window's update, in order: the
  prices are refreshed (PS-9) when the player character's inventory or the partner's (the inventory listed in
  the partner's bag, 7.2 item 3) changed in the current frame: each inventory records the number of the frame
  of its last change (an item taken in, dropped or moved within it), and the refresh runs when either record
  equals the current frame's number; nothing about the lists is tested (c3 F6); its elements are updated (the panels' refresh of
  `TW` 5 among them); the player character's camera is turned toward the partner by the turn of `TWI` 4.2 (the
  same law and constants); an expired money message is removed (PS-9).
- **Two turns per update.** The talk screen updates its children before its own camera turn (`TWI` 4.2), so
  while trading the turn of `TWI` 4.2 is applied twice in each update, first by the trade window and then by
  the talk screen, each with the frame time (c2 B11). The view therefore drifts toward the partner at up to twice
  the talk's speed (consequence of the rules).

## 11. Saving and loading

- The rules of `TWI` 8 hold while trading: the periodic automatic save is written; F6 and F7 do nothing; the menu
  cannot be opened; the console's `save` writes a save.
- The trade window keeps no state in a save: of its own it has only its drawing, update and message handling
  and its set-up, show and hide, nothing that saves or loads (c2 B15), and is believed to write nothing (the
  save's contents are `sav`'s). The characters' trades (8.1) are `character-items` 10's and CH-27's (#977). After loading, the talk screen and
  with it the trade window are believed closed (`TWI` 8).

## 12. Sounds

The trade window plays no sound: neither window file names one, its buttons have none, and no routine of the
window refers to a sound (c1 D4, D8, c2 B14). The switch stops a trader partner's trader sound (7.1 step 6).

## 13. The wide-screen variant

`trade_16.xml` differs from `trade.xml` in 13 elements (c1 D6, D9):

| Element | `trade.xml` | `trade_16.xml` |
|---|---|---|
| `static_icon` 0 | (27, 22) 200 × 218 | (27, 22) 150 × 220, `stretch`: picture 150 × 220 from (16, 22) |
| `static_icon` 1 | (800, 22) 200 × 218 | (850, 22) 150 × 220, `stretch` |
| trade button | (350, 705) | (360, 705) |
| `our_bag_static` | (20, 270) 290 × 450 | (15, 270) 333 × 450, `stretch`, texture rectangle (0, 0, 305 × 455) |
| `others_bag_static` | (705, 270) 305 × 455 | (680, 270) 333 × 455, `stretch`, rectangle (0, 0, 305 × 455), `mirror` (not read) |
| bag lists | (29, 37) 266 × 410; (18, 35) 262 × 410 | (29, 37) and (29, 35), 296 × 410: absolute (44, 307), (709, 305) |
| offer backgrounds | (338, 260), (338, 480), 347 × 212 | (350, 260), (350, 480), 333 × 212, `stretch`, rectangle (0, 0, 350 × 210) |
| offer lists | (31, 37) 303 × 164 | (31, 37) 296 × 164: absolute (381, 297), (381, 517) |
| `desc_static` | (225, 22) | (258, 22), `stretch`: drawn 507 × 232 |
| `desc_frame_window` | — | adds `stretch` (not read, section 6) |

The four lists have 31-wide cells and 9 columns (TR-2). The money statics are at (15, 253) and (848, 253), the
captions at (385, 270) and (385, 490) (c1 D9); the backgrounds, the leave button, the money statics' and
captions' own rectangles, fonts and colours are as in `trade.xml` (c1 D6). The panels are then 150 × 220 and read
`trade_character_16.xml` (section 4); the item panel reads `trade_item_16.xml` (TR-3).

## 14. The original's set of choices

The original reads only the keyboard and the mouse (`TWI` 9). What the trade window itself offers is: **leave
the trade** and return to the talk (the leave button, 9.1); **leave the talk** altogether (`use`, `quit`, 9.2);
**make the deal** (the trade button, PS-9). Moving items and choosing the item shown in the panel are TR-2's and
TR-3's. Pause and the console act as in a talk (`TWI` 3.6).

## 15. Unestablished and believed

- That the hide at the window's creation gives no portion (section 1, believed).
- That nothing reads the root element's attributes of `trade_16.xml` (section 6, believed).
- That bringing the window to the top changes nothing (7.1 step 5, believed).
- That no talk partner lacks a trade, so the fatal checks of 7.2 never fire (believed).
- What reads a trade's trading mark and start time (8.1), and what the trader's trading mark is for (8.3).
- That the talk window's log and questions are unchanged by a switch and a return (9.1, believed).
- That nothing of the trade window is saved and that it is closed after loading (section 11, believed).
- Whether the trade window's update (and so its camera turn) runs while the game is paused (as `TWI` 11 leaves
  for the talk screen).

## 16. Coverage

The names `trade-scope` section 6 gives TR-1: `trade.xml`, `file:trade_16.xml` (sections 1, 13); `<main>@trade`,
`<top_background>@trade`, `<bottom_background>@trade`, `<static_icon>@trade`, `<static>@trade`,
`<our_bag_static>@trade`, `our_bag_static`, `<others_bag_static>@trade`, `others_bag_static`,
`<desc_static>@trade` (sections 2, 3, 4); `<desc_frame_window>@trade` (section 6); `<button>@trade`,
`str:ui_st_leave` (sections 5, 9.1); `trade_btn` (section 6); `api:trade_start`, `trade_start`,
`api:trade_stop`, `trade_stop` (section 8); `ip:ui_trade`, `ui_trade`, `ip:ui_trade_hide`, `ui_trade_hide`
(sections 7.3, 9.3; `config\gameplay\info_portions.xml` declares each disabling the other, and no script or other
configuration file names either, c1 D7); `file:trade_new.xml` (believed unused, `trade-scope` 1.1: the trade window
loads only `trade.xml`, c2 B1).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll` (6,246,400 bytes).
- Data examined: the winning copies of `config\` and `scripts\` (as extracted for the approved `pda-scope`) and of
  `textures\ui\` (as extracted for the approved `pda-controls`): `trade.xml`, `trade_16.xml`,
  `trade_character.xml`, the texture descriptions `ui_inventory2.xml`, `ui_hud.xml`, `ui_common.xml`,
  `ui_old_textures.xml`, the DDS headers of the pictures, the string tables, `info_portions.xml` and every script,
  dialog and configuration file (for the portions' names).
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; the decompilation and instruction
  listing made for the approved `pda-controls`, `talk-window` and `talk-window-input` work; class tables found
  by run-time type information): the trade window's construction, set-up, drawing, update, message handling,
  show and hide; the switch to trade and its callers; the start and stop of trading; a trade's construction and
  readying; the talk screen's construction, update and message handling; the key handlers of the element
  kinds; byte searches of `xrGame.dll` for strings. No debugging or execution; the game was not run.
- Checks: `checks/trade-window/c1_data.py`, `c2_binary.py` (with the `talk-window` and `talk-window-input`
  helpers), run with `python3 -I run_all.py`; all 76 pass.
- Revised 2026-12-02 (the switch while trading, 7.1, 7.4, 8.3; the partner's items, 7.2; `use` with a
  special-mode partner, 9.2; the money messages at creation, 9.3; the price refresh, section 10): the same
  static evidence re-read (the script method's test, the switch and its steps, the trade window's update, the
  inventory's change record, the HUD's game interface and its making, the talk screen's key handling) and
  `scripts\` read as text; checks `checks/fix-1916-2012/run_all.py`, all 27 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
