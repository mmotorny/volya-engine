# The trade screen: scope and split

Scoping specification for trading in S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the window in
which the player character exchanges items and money with a partner (the trader or a stalker), reached from
a talk; its item lists, its item information panel, the deal (prices, money, the checks and messages), and
what the trade reports to scripts. It lists every part, the data each part reads, and proposes how to split
the area into small specifications, each covering one format or one behaviour, that can be investigated and
reviewed on their own; it states for each which approved specifications it builds on and which systems not
yet specified it waits on, and it re-scopes the open proposal PS-9 (#256) of `narrowed-specs-scope` so that
it fits this split. It specifies no behaviour itself.

It builds on the approved specifications `ui-layout`, `text-and-fonts`, `ltx-config`, `sav`, `db-archive`
(`docs/formats/`), `inventory-screen`, `talk-window`, `talk`, `pda-controls`, `save-load-screens`,
`console-key-bindings`, `player-state`, `character-items`, `character-identity`, `character-talk-state`,
`script-api-dialogs-and-trade` (cited as R), `script-api-inventory` (S), `script-api-object-event-callbacks`
(O), `hud-scope`, `dialogue-scope`, `trader-and-crows-scope`, `narrowed-specs-scope` (`docs/behavior/`), all
cited by name.

Conventions:

- **Named in `xrGame.dll`** means the exact text occurs in the shipped `bin\xrGame.dll` (6,246,400 bytes
  [B0]) as a printable string of 4 or more characters, or as one `:`-separated part of such a string. It
  shows that the program refers to that file, element, key or message; what it does with it is for the
  proposed spec to establish.
- The functional descriptions (what an element shows, what a list holds) are readings of the names in the
  data and the shipped scripts and are **believed** until the proposed spec establishes them; they fix what
  each spec must cover, not how the part behaves. **Unestablished** marks what this scoping work could not
  settle and leaves to the proposed spec.
- Every fact carries its check, an assertion of `checks/trade-scope/checks.py` or `coverage.py` in the
  dirty workspace, cited by label in brackets (e.g. [L1]); `run_all.py` runs both. File paths are archive
  paths of the winning copies (the later archive wins, `db-archive`); layout files are in `config\ui\`,
  string tables in `config\text\rus\`. "Script" means a file of `scripts\`, read outside comments; the
  shipped API listing `scripts\lua_help.script` is not counted as a script.
- "Player character" is the character the player controls; "partner" is the character it trades with.
  Positions and sizes are in the 1024 × 768 layout space of `ui-layout`.

## 1. Data

### 1.1 Layout files

| File | Named | Part (believed from names) |
|---|---|---|
| `trade.xml` | yes | the window (1.2) [B1] |
| `trade_16.xml` | (the `_16` variant, `ui-layout` 1.1) | the window on wide screens (1.3) |
| `trade_item.xml` | yes | the item information panel (1.4) [B1] |
| `trade_item_16.xml` | (`_16` variant) | the panel on wide screens (1.4) |
| `trade_character.xml`, `trade_character_16.xml` | yes | the character panels; already read by the talk window (`talk-window` 5) [B1, L11] |
| `trade_new.xml` | no | an older window with English literal texts and a `drop_button`; no configuration file, script or binary names it [B2, L14]: believed unused |
| `ui_custom_msgs.xml` | yes (`hud-scope` 1.3) | two on-screen messages of the trade (1.8) |

### 1.2 The window (`trade.xml`)

The 20 top elements, in this order [L1, L2, L2b, L3, L3b, L4, L5, L6]:

| # | Element | Position, size | Look | Part (believed) |
|---|---|---|---|---|
| 1 | `static_icon` | (27, 22) 200 × 218 | texture id `ui_charinfo_left` | the player character's panel |
| 2 | `static_icon` | (800, 22) 200 × 218 | `ui_charinfo_right` | the partner's panel |
| 3 | `main` | (0, 0) 1024 × 768 | — | the window |
| 4 | `top_background` | (0, 0) 1024 × 128 | `ui\ui_top_background` | |
| 5 | `bottom_background` | (0, 736) 1024 × 32 | `ui\ui_bottom_background` | |
| 6 | `button` | (350, 705) 157 × 48 | `ui_button_main01`; text `ui_st_trade`, `graffiti22` | performs the deal |
| 7 | `button` | (570, 705) 157 × 48 | `ui_button_main01`; text `ui_st_leave`, `graffiti22` | leaves the trade |
| 8 | `our_bag_static` | (20, 270) 290 × 450 | `ui\ui_dg_inventory_exchange_trade` | the player character's bag |
| 9 | `our_money_static` | (0, −17) 119 × 46 | `ui_hud_frame_moneyNumber`, centred `graffiti22` text | the player character's money (position believed relative to 8) |
| 10 | `dragdrop_list` | (29, 37) 266 × 410 | 41 × 41 cells, 10 rows × 6 columns | the player character's items |
| 11 | `others_bag_static` | (705, 270) 305 × 455 | the same texture, mirrored horizontally | the partner's bag |
| 12 | `other_money_static` | (168, −17) 119 × 46 | as 9 | the partner's money (relative to 11, believed) |
| 13 | `dragdrop_list` | (18, 35) 262 × 410 | as 10 | the partner's items |
| 14 | `static` | (338, 260) 347 × 212 | `ui\ui_trade_list_back` | background of the player character's offer |
| 15 | `dragdrop_list` | (31, 37) 303 × 164 | 41 × 41 cells, 4 rows × 7 columns | the items the player character offers |
| 16 | `static` | (338, 480) 347 × 212 | `ui\ui_trade_list_back` | background of the partner's offer |
| 17 | `dragdrop_list` | (31, 37) 303 × 164 | as 15 | the items the partner offers |
| 18 | `desc_frame_window` | (350, 22) 320 × 230 | frame `ui_frame_03` | not named in `xrGame.dll` [B2]: believed not shown |
| 19 | `desc_static` | (225, 22) 507 × 232 | `ui_hud_frame_buyM` | holds the item panel (1.4) |
| 20 | `price_mt_static` | (35, 10) 347 × 40 | three phrases: `ui_st_your_items`, `ui_st_price`, and an empty one | the caption and total price of an offer (relative to 14 and 16, believed) |

All four lists have `group_similar="1"` and `unlimited="1"` [L6]. The two buttons carry `hR`, `hG`, `hB`
and `highlight_text`, like the talk window's button (`talk-window` 8, where a button reads none of them) [L4b]. The element names, the
file name and the window's other files are named in `xrGame.dll`, except `desc_frame_window` [B1, B2];
`trade_btn` is named but occurs in no trade layout file [B2]. The four texture files exist, and the texture
ids are defined by the texture descriptions (`ui_charinfo_left`, `ui_charinfo_right` in `ui_inventory2.xml`;
`ui_hud_frame_moneyNumber`, `ui_hud_frame_buyM` in `ui_hud.xml`; the four looks of `ui_button_main01` and
the nine pieces of `ui_frame_03`) [L12, L13]. Neither window file names a sound [L8].

### 1.3 The wide-screen window (`trade_16.xml`)

The same 20 elements in the same order [L1]; 12 differ in position or size (the two panels 150 × 220 with
`stretch` at x 27 and 850, the trade button at x 360, the bags, lists, offer backgrounds and `desc_static` at
x 258), and its four lists have 9 columns of 31-wide cells [L7, L7b].

### 1.4 The item panel (`trade_item.xml`)

Top elements [L9]: `auto` (captions `st_weight`, `st_condition`), `static_name`, `static_weight`,
`static_cost`, `descr_list`, `condition_progress`, `wpn_params`, and `af_params` from the included
`ui\af_params.xml` (`_16`: `ui\af_params_16.xml`). Compared with the inventory screen's panel
(`inventory-screen` 4.6, `inventory_item.xml`) it has the `auto` captions and lacks `static_condition` and
`image_static` [L10]. Its element names are named in `xrGame.dll` [B1, coverage].

### 1.5 Strings

[T1]: `ui_st_trade` «Торговать», `ui_st_leave` «Уйти», `ui_st_your_items` «Вещи Меченого», `ui_st_price`
«Цена», `ui_st_opponent_items` «Рюкзак», `st_not_enough_money` «Недостаточно денег», `st_not_enough_money_npc`
«у НПС недостаточно денег», `st_weight` «вес», `st_condition` «состояние». Of these, `ui_st_opponent_items`
is named in `xrGame.dll` and the four layout texts `ui_st_trade`, `ui_st_leave`, `ui_st_your_items`,
`ui_st_price` are not [B3] (they are read from the layout). `ui_st_opponent_items` is believed the caption
of the partner's offer (the program's own text for the second `price_mt_static`).

### 1.6 Trade configuration

- **Defaults** (`config\system.ltx` `[trade]`): `buy_price_factor_hostile`, `buy_price_factor_friendly`,
  `sell_price_factor_hostile`, `sell_price_factor_friendly`, all 1 [C1] (R 5.2).
- **Trade files**: six `config\misc\trade_*.ltx` (`barman`, `dolg`, `ecolog`, `freedom`, `generic`,
  `trader`) [C2]. Each has `[trader]` with `buy_condition` and `sell_condition` and, in all but
  `trade_generic.ltx`, `buy_supplies`: condition lists naming sections of the same file [C2, C3, C3b]. Besides
  `[trader]` they have 7, 5, 5, 7, 2 and 5 sections [C4]: buy and sell sections of lines `item = a, b` and
  lines without a value (R 5.3 reads both), and supply sections of lines `item = count, probability`
  (S 5.6). 2,524 lines of the six files carry the comment `NO TRADE` [C6].
- **Which file a character uses**: the logic key `trade` names it in `config\scripts\esc_trader.ltx`
  (`trade_trader.ltx`), `bar_barman.ltx` (`trade_barman.ltx`), `bar_petrenko.ltx` (`trade_dolg.ltx`),
  `yan\yan_scientist.ltx` (`trade_ecolog.ltx`), `config\misc\gulag_mil_freedom1.ltx` and `_2.ltx`
  (`trade_freedom.ltx`) [C7]; every other character gets `misc\trade_generic.ltx` (`character-items` 10)
  [S5].
- **Item keys**: `cost` in 311 sections (e.g. `wpn_pm` 280, `device_torch` 100) [C11]; `can_trade` only in
  `device_torch`, `mp_device_torch` (true) and 8 mutant parts of `monster_items.ltx` (`on`), never false
  [C9]; `quest_item` true in 26 sections [C10] (S 2.2 reads the last two).
- **`trade_section`** is named in `xrGame.dll` [B4] but occurs in no configuration file [C14]; what reads it
  is **unestablished** (R 11 leaves open the section a character's own trade parameters are made from).
- **Information portions** `ui_trade` and `ui_trade_hide` disable each other (`info_portions.xml`) and are
  named in `xrGame.dll` [C13, B3].

### 1.7 Scripts and the script API

- **Callbacks** (O 4; numbers in the listing: `trade_start` 0, `trade_stop` 1, `trade_sell_buy_item` 2,
  `trade_perform_operation` 3 [S7]). Set by [S1, S2]: `mob_trade` (on a `script_trader` object: start,
  stop and perform-operation) and the player's binder `bind_stalker` (`trade_sell_buy_item`, which passes
  its money, added when its boolean is true and subtracted otherwise, to `game_stats.money_trade_update`);
  `monster_test` sets all four (a test script; whether it is loaded is `script-loading`'s).
- **The trader's reaction** [S3, S4]: `mob_trade` marks the trader as trading on start (and clears an
  "exchanged" mark), clears trading on stop and sets "exchanged" on a performed deal; the conditions
  `trading` and `trade_exchanged` of `xr_conditions` read the marks, and the trader's logic section
  `mob_trade@new` (`esc_trader.ltx`, `on_trade = mob_trade@new`, the only `on_trade` key [C8]) chooses one
  of three reaction sections with them.
- **Trade parameters over time**: `trade_manager` (`character-items` 10) applies the trade file's sections
  through `buy_condition`, `sell_condition` (R 5.2, 5.3) and `buy_supplies` (S 5.6) [S5].
- **Members** in the listing [S8]: `switch_to_trade`, `enable_trade`, `disable_trade`, `is_trade_enabled`
  (R 5.1), `buy_condition`, `sell_condition`, `show_condition` (R 5.2), `buy_supplies`, `money`,
  `give_money`, `transfer_money` (S 5.6, 6); window messages `TALK_DIALOG_TRADE_BUTTON_CLICKED` 45 and
  `TRADE_WND_CLOSED` 52 [S7].
- `dialogs.want_trade` and `dont_want_trade` are named only by `config\gameplay\dialogs old.xml`, which the
  `[dialogs]` list does not include [S6]: believed unused.
- `game_stats` counts the money of trades (`actor_money_trade` 5) [S9]; it only prints statistics
  (believed: a developer aid).

### 1.8 Messages and keys

- `ui_custom_msgs.xml` has `not_enough_money_mine` and `not_enough_money_other` at (100, 100) 800 × 60,
  `graffiti32`, with the texts `st_not_enough_money` and `st_not_enough_money_npc` [C12]; both names are
  named in `xrGame.dll` [B3]. Believed: shown when the player character's or the partner's money does not
  cover a deal.
- Diagnostic texts in `xrGame.dll` [B5]: "! Error: No object to reject/sell [%d]", "! Error: No object to
  take/buy [%d]", "trade for object does not init yet", "Cannot cast sctipt game object to trader!",
  "cannot transfer money for NULL object".
- The binary's action names include no trade action; `buy_menu` (default `kB`) is the multiplayer buy menu's
  [B6, B7]. So the trade window is reached only through the talk (believed; TR-1 establishes it).
- `ui_inv_not_enought_money` «Недостаточно денег» and `ui_inv_cant_buy_item` «Невозможно купить оружие» are
  named in `xrGame.dll`, but no layout file or script uses them [B8, B8b, T1]: believed the multiplayer buy
  menu's (the second speaks of buying a weapon; the trade has its own two money messages, above), not the
  trade window's.

### 1.9 Worked example: the trader at a New Game

The trader `escape_trader` uses `trade_trader.ltx` [C7]: buy section `trader_generic_buy` (190 lines, 146
with two factors, e.g. `af_medusa = 1, 0.3`, `wpn_pm = 0.3, 0.1`; 44 without a value), sell section
`trader_start_sell` until `esc_kill_bandits_quest_done` (11 lines with factors, 178 without), supplies
`supplies_start` (11 lines, e.g. `bandage = 5, 0.6`) [C3, C5, C5b, C15]. His money is 100,000 with
`infinitive="1"` [C15], so by S 6 it never falls. Trading with him exercises every proposed spec below.

## 2. What approved specifications already settle

- **The talk screen** holds the trade window: `talk-window` 2 (one screen), 5 (panels from
  `trade_character.xml`), 8 (the talk window's trade button); `talk` (DG-3) 1 (starting a side readies
  the speaker's trade with the other speaker; both flags start set), 3 (a talk's set-up hides the trade window)
  and 5.2 (hiding the talk window hides the trade window).
- **Trade members and parameters**: R 5.1 (the trade-enabled flag, `switch_to_trade`), 5.2 and 5.3 (default
  and own parameters, reading sections, the price formula), with what R 11 leaves to #284: the meaning of
  *v* and *c*, which part serves which direction, whose parameters, what a price 0 leads to, the section
  own parameters are made from, what the show list decides.
- **Items and money**: S 2.2 (`can_trade`, `quest_item`), 3.4 (which items an owner offers for trade, which
  items the player, stalkers and the trader allow), 5.6 (`buy_supplies`), 6 (money, `infinitive`);
  `character-items` 6 (what a live stalker keeps for itself), 7 (`cost` read only as a price), 10 (the
  trade manager's timers and saved state); `character-identity` (each character's money).
- **Callbacks**: O 4 (who receives the four trade callbacks; their arguments and the conditions of
  `trade_sell_buy_item` are unestablished there).
- **The inventory screen**: 1.1 (it does not open while the trade window is open), 4.2–4.3 (cell items,
  grouping), 4.6 (its item panel), 5.9 (the trade window is another screen).
- **On-screen messages**: `hud-scope` 1.3 and spec 8 (#175) own the statics of `ui_custom_msgs.xml`; when
  the two money messages are shown is this area's.

## 3. Boundary

- **Talk to trade** (DG-10, #908): the talk window's trade button, `switch_to_trade`, the trade-enabled
  flags, and what the talk does when message 52 reports the trade window closed. Closing the trade window
  itself is TR-1's.
- **The trader's logic** (`B-trader`): `mob_trade`'s marks and the reaction sections (scripts on the script
  API, `trader-and-crows-scope`); the trader members and callbacks 30–32 (R 6, O).
- **Body search and inventory boxes** (#293, `item-containers`): `carbody.xml`, `carbody_new.xml`; not
  trade.
- **Multiplayer** (`B-mp`): the buy menu (`mp_buy_menu.xml`, `buy_menu`, `kBUY`), money windows, ranks and
  game-type money keys (coverage).
- **HUD** (`hud-scope` spec 2): how opening a screen changes the HUD; spec 8 the message statics.
- **Saving**: the trade manager's state (`character-items` 10; CH-27 #977); the window keeps no saved state
  (believed). Starting money: #1200.
- **Other** (`B-other`): the evaluation file `common\EntityCost.efd` (characters' item choice), the script
  classes `cse_alife_trader`, `cse_alife_trader_abstract` (`script-usage`), `game_stats`.
- **Unused** (`B-unused`): `trade_new.xml`, `dialogs.want_trade`.

## 4. Proposed specs

Each entry: what; data; builds on (approved); waits on (not yet specified); scripts; order.

**TR-1 Trade window** (`trade-window`, behaviour). The window as part of the talk screen: how it is
reached (the switch from the talk, DG-10, and whether anything else opens it), what readying a speaker's trade
at a talk start (`talk` 1) does, its layout from `trade.xml` and `trade_16.xml` (1.2, 1.3: backgrounds, the two
character panels and their values, the two bag statics, the offer backgrounds, `desc_static`, whether
`desc_frame_window` is shown, the two buttons' looks), closing (the leave button, Escape and the menu key as
SL-3 #231 leaves it, the inventory and PDA keys, the partner's death or departure, the player character's
death, the talk ending), what opening and closing do (pause, console, cursor, character control, the
`ui_trade` and `ui_trade_hide` portions, `trade_start` and `trade_stop` with their receivers and order,
message 52), saving while it is open, sounds (none named in the layout, 1.2), and what `trade_btn` is.
Data: `trade.xml`, `trade_16.xml`, `trade_character.xml`, the textures of 1.2; `ui_st_leave`. Builds on:
`ui-layout`, `text-and-fonts`, `pda-controls`, `talk-window`, `talk`, `inventory-screen` 1, `save-load-screens`,
`console-key-bindings` 5, O. Waits on: DG-10 for the entry; SL-3 for the menu-key rule; information
portions (`pda-scope` PD-8) for giving the portions. Scripts: `mob_trade` (receives the callbacks). Order 1.

**TR-2 Trade item lists** (`trade-lists`, behaviour). The four lists: which items the player character's and
the partner's lists hold when the window opens (S 3.4 and `character-items` 6 as far as the window uses
them; slots, belt, quest items, `can_trade`; a dead partner), their cell items and grouping (`group_similar`,
`unlimited`, cell sizes, the `_16` columns), moving items between a bag and its offer (drag and drop, double
click, any other input; whether an item can go to the other side's lists), selection and what selecting
shows in the item panel, the captions of the offers (`ui_st_your_items`, `ui_st_opponent_items`), how the
lists are refilled after a deal, and keyboard and mouse input. Data: the lists of `trade.xml` and
`trade_16.xml`. Builds on: TR-1, `inventory-screen` 4.2, 4.3, 5.1–5.5, S 2.2, 3.4, `character-items` 6.
Waits on: nothing beyond TR-1 for the player character's side; a stalker partner's kept items are
`character-items` 6's, whose open parts are #279's. Scripts: none. Order 2.

**TR-3 Trade item panel** (`trade-item-panel`, format and behaviour). The panel of the selected item:
`trade_item.xml` and `trade_item_16.xml` (1.4), how it differs from `inventory-screen` 4.6 (the `auto`
captions, no picture, no condition text), which values it shows (name, weight, condition bar, the
description, weapon and artefact parameters) and which price `static_cost` shows (the item's `cost` as in
the inventory screen, or the trade price of PS-9), where it sits in `desc_static`, and what it shows with no
selection. Data: `trade_item.xml`, `trade_item_16.xml`, `af_params.xml`, `af_params_16.xml`. Builds on:
`inventory-screen` 4.6, `ui-layout`, `text-and-fonts`, TR-1. Waits on: PS-9 for the price, if it shows the
trade price. Scripts: none. Order 3.

**PS-9 Money and items from trading** (`trade-transfers`, behaviour; #256, re-scoped here). The deal: each
item's price in each direction (R 5.3's open points: *v*, *c*, which part serves buying and selling, whose
parameters, the item's `cost` and the case where the trader gives a cost instead, what a price 0 does, the
section a character's own parameters are made from, `trade_section`), the totals shown in `price_mt_static`,
the two money statics, what the trade button (`ui_st_trade`) does: the money checks and the two messages of
1.8, moving items and money between the two inventories (and `infinitive` money), what happens to both
offers after the deal, the callbacks `trade_sell_buy_item` (per item; its arguments and conditions, O 4) and
`trade_perform_operation` (its two numbers), and the diagnostic texts of 1.8. Data: `[trade]`, the six trade
files, item sections (`cost`), `ui_custom_msgs.xml`'s two statics, the four strings of 1.5 (**Disputed in review:** section 6 gives PS-9 five
strings of 1.5: `ui_st_trade`, `ui_st_your_items`, `ui_st_price`, `st_not_enough_money`,
`st_not_enough_money_npc`). Builds on: R 5,
S 3.4, 6, `character-items` 10, `player-state` 2.2, `inventory-screen` 5.9, TR-2. Waits on: the relations
between characters (*v*, believed; `characters-scope`, #279, API Q) and PS-6 (#250); `hud-scope` spec 8
(#175) for how the messages are drawn. Scripts: `bind_stalker` and `mob_trade` receive the callbacks;
`trade_manager` applies the sections. Order 4.

## 5. What can be built on approved specs alone

| Spec | Builds on approved specs alone | Waits on |
|---|---|---|
| TR-1 window | the layout, opening from a talk, closing | DG-10 (entry), SL-3 (menu key), PD-8 (portions) |
| TR-2 lists | the player character's side, moves, grouping | a stalker's kept items: #279 |
| TR-3 item panel | yes, except a trade price | PS-9 (price) |
| PS-9 deal | prices at a fixed attitude, transfers, money | relations (#279, API Q), PS-6, HUD 8 |

## 6. Coverage

Universe (`coverage.py` V1–V3): 148 names: the 93 strings of `xrGame.dll` matching the pattern of
`coverage.py` (trade, price, buy, sell, money, bag, cost and barter words), with 58 internal names left out
(class and member names of the program, source paths, prefixed variable names); the 22 distinct top
elements of `trade.xml` and `trade_item.xml` (`<element>@file`); 11 files (`file:`); 6 callbacks and
messages of the listing (`api:`, all present, V2); 7 string ids (`str:`); 3 configuration keys and the 2
information portions (`cfg:`, `ip:`); 4 scripts or script functions (`script:`). The parts' counts are V5. Each has exactly one owner
(V3), and every name given to an approved spec occurs in that spec's text (V4). Owners: TR-1 25, TR-2 3,
TR-3 11, PS-9 26, DG-10 6, approved R (`A-R`) 7, approved S (`A-S`) 5, approved `character-items` (`A-CI`)
2, approved `inventory-screen` (`A-INV`) 4, approved `talk-window` (`A-TW`) 2, B-trader 9, B-mp 43, B-other
4, B-unused 1. The table is `checks/trade-scope/coverage_table.md`, reproduced here:

| Owner | Count | Names |
|---|---|---|
| TR-1 | 25 | `<bottom_background>@trade`, `<button>@trade`, `<desc_frame_window>@trade`, `<desc_static>@trade`, `<main>@trade`, `<others_bag_static>@trade`, `<our_bag_static>@trade`, `<static>@trade`, `<static_icon>@trade`, `<top_background>@trade`, `api:trade_start`, `api:trade_stop`, `file:trade_16.xml`, `file:trade_new.xml`, `ip:ui_trade`, `ip:ui_trade_hide`, `others_bag_static`, `our_bag_static`, `str:ui_st_leave`, `trade.xml`, `trade_btn`, `trade_start`, `trade_stop`, `ui_trade`, `ui_trade_hide` |
| TR-2 | 3 | `<dragdrop_list>@trade`, `cfg:quest_item`, `str:ui_st_opponent_items` |
| TR-3 | 11 | `<af_params>@trade_item`, `<auto>@trade_item`, `<condition_progress>@trade_item`, `<descr_list>@trade_item`, `<static_cost>@trade_item`, `<static_name>@trade_item`, `<static_weight>@trade_item`, `<wpn_params>@trade_item`, `file:trade_item_16.xml`, `static_cost`, `trade_item.xml` |
| PS-9 | 26 | `<other_money_static>@trade`, `<our_money_static>@trade`, `<price_mt_static>@trade`, `api:trade_perform_operation`, `api:trade_sell_buy_item`, `cost`, `file:trade_barman.ltx`, `file:trade_dolg.ltx`, `file:trade_ecolog.ltx`, `file:trade_freedom.ltx`, `file:trade_generic.ltx`, `file:trade_trader.ltx`, `file:ui_custom_msgs.xml`, `not_enough_money_mine`, `not_enough_money_other`, `other_money_static`, `our_money_static`, `price_mt_static`, `str:st_not_enough_money`, `str:st_not_enough_money_npc`, `str:ui_st_price`, `str:ui_st_trade`, `str:ui_st_your_items`, `trade_perform_operation`, `trade_section`, `trade_sell_buy_item` |
| DG-10 | 6 | `api:TALK_DIALOG_TRADE_BUTTON_CLICKED`, `api:TRADE_WND_CLOSED`, `disable_trade`, `enable_trade`, `is_trade_enabled`, `switch_to_trade` |
| A-R | 7 | `buy_condition`, `buy_price_factor_friendly`, `buy_price_factor_hostile`, `sell_condition`, `sell_price_factor_friendly`, `sell_price_factor_hostile`, `trade` |
| A-S | 5 | `buy_supplies`, `can_trade`, `give_money`, `money`, `transfer_money` |
| A-CI | 2 | `cfg:trade`, `script:trade_manager` |
| A-INV | 4 | `bag_static`, `dragdrop_bag`, `money_static`, `st_move_to_bag` |
| A-TW | 2 | `file:trade_character_16.xml`, `trade_character.xml` |
| B-trader | 9 | `cfg:on_trade`, `script:mob_trade`, `set_trader_global_anim`, `set_trader_head_anim`, `set_trader_sound`, `trader`, `trader_global_anim_request`, `trader_head_anim_request`, `trader_sound_end` |
| B-mp | 43 | `ah_buy`, `artefacthunt_base_cost`, `btn_sell`, `buy_menu`, `buy_menu_item.xml`, `buy_menu_items_place`, `deathmatch_base_cost`, `item_color_restr_money`, `kBUY`, `lst_player_bag`, `message_box_buy_spawn`, `money_color_negative`, `money_color_positive`, `money_delta`, `money_for_round`, `money_min`, `money_respawn`, `money_start`, `money_wnd`, `money_wnd:money_bonus_list`, `money_wnd:money_bonus_list:font`, `money_wnd:money_change`, `money_wnd:money_indicator`, `money_wnd:money_indicator:total_money`, `mp_bonus_money`, `mp_buy_menu.xml`, `mp_players_bag`, `mp_press_to_buy`, `pressbuy`, `rank_aquire_money`, `spawn_cost`, `static_curr_items_money`, `static_money_change`, `static_player_money`, `static_preset_money_1`, `static_preset_money_2`, `static_preset_money_3`, `static_preset_money_def`, `static_preset_money_last`, `sv_startteammoney`, `teamdeathmatch_base_cost`, `ui_inv_cant_buy_item`, `ui_inv_not_enought_money` |
| B-other | 4 | `common\EntityCost.efd`, `cse_alife_trader`, `cse_alife_trader_abstract`, `script:game_stats.money_trade_update` |
| B-unused | 1 | `script:dialogs.want_trade` |

## 7. Unestablished

- Whether anything but the talk opens the trade window (1.8; TR-1).
- Whether `desc_frame_window` is shown, and what `trade_btn` is (1.2; TR-1).
- Where the money statics and `price_mt_static` sit (believed relative to the bag and offer statics; 1.2).
- Which price the item panel shows (TR-3), and every point of R 5.3 and R 11 left to #284 (PS-9).
- What reads `trade_section` (1.6; PS-9).
- Whether the two money messages of 1.8 are the trade's, and when each is shown (PS-9).
- Whether `ui_trade` and `ui_trade_hide` are given, and when (TR-1; also `dialogue-scope` 6).
- The arguments of `trade_sell_buy_item` and `trade_perform_operation` and the conditions of the first
  (O 4; PS-9).
- Sounds of the trade window (TR-1).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: winning copies of `config\` and `scripts\` and the archive listing, as extracted for the
  approved `pda-scope` (`checks/pda-scope/extract.py`); the shipped API listing `scripts\lua_help.script`.
- Analysis: searches of the layout, texture-description, string-table, trade, item, character-description,
  information-portion and logic files and the scripts; printable-string scans of `xrGame.dll` and of its run
  of action names. No disassembly, debugging or execution; the game was not run.
- Checks: `checks/trade-scope/checks.py` and `coverage.py`, run with `python3 -I` (`run_all.py` runs both),
  with the `dialogue-scope` helper `lib.py` and the `pda-scope` helpers `tree.py`, `ltx.py`; all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The captions of the two offers are given to two specs: TR-2 lists `ui_st_your_items` and `ui_st_opponent_items`
  as its captions, while section 6 gives `ui_st_your_items` and `price_mt_static` to PS-9 and
  `ui_st_opponent_items` to TR-2; one spec should own both captions.
- PS-9 does not list whether a deal checks either side's carrying limits (`character-items` 4) besides the money
  checks.
