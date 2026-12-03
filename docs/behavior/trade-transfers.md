# Money and items from trading

Behaviour specification PS-9 of `docs/behavior/narrowed-specs-scope.md`, as re-scoped by
`docs/behavior/trade-scope.md` (section 4), for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the deal of
the trade window. It states each item's price in each direction (whose trade parameters, which part, the item's
`cost` and condition, the attitude, a price of 0, the section a character's own parameters are made from and
`trade_section`, the one case in which a trader gives a cost); the offer totals of `price_mt_static` and the two
money statics; what the trade button («Торговать») does: the money test, the two money messages and how long they
are shown, how items and money move between the player character and the partner (and `infinitive` money), the
order of these steps; whether a deal checks either side's carrying limit; the callbacks `trade_sell_buy_item` and
`trade_perform_operation` with their arguments; the diagnostic texts of `trade-scope` 1.8; and the data of the six
trade files.

It builds on, without repeating, the approved specifications `ui-layout`, `text-and-fonts`, `ltx-config`
(`docs/formats/`), `trade-scope`, `trade-window` (cited as `TW`), `talk-trade-switch`, `trade-lists` (`TL`),
`trade-item-panel` (`TIP`), `script-api-dialogs-and-trade` (`R`), `script-api-inventory` (`S`),
`script-api-relations-community-and-ranking` (`Q`), `script-api-object-event-callbacks` (`O`),
`script-api-game-object-basics` (`M`), `character-items`
(`CI`), `character-identity`, `player-state` (`pstate`), `inventory-screen` (`inv`), `hud-scope`, `console-log`,
`autosave-timing` and `use-action` (`docs/behavior/`), cited by name and section.

Left to others: the window, its opening and closing (`TW`); the lists, moving items between a bag and its offer, the
acceptance test and what the lists hold after a deal (`TL`); the item panel, which shows the price of section 1 for
the selected item (`TIP` 3.3); how the HUD draws its messages (`hud-scope` spec 8, #175); the relations that make up
the attitude (`Q` 4.4); when the trade manager applies a trade file's sections (`CI` 10).

Conventions:

- Every fact carries its check, a script in `checks/trade-transfers/` of the dirty workspace: `c1` = `c1_data.py`
  (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), `c3` = `c3_example.py` (the numbers of
  the worked examples, computed from the rules of this specification in single precision), followed by the label of
  the assertion (e.g. c2 B4). `run_all.py` runs all three (`python3 -I run_all.py`); all 67 pass. File paths are
  archive paths of the winning copies; configuration sections are in the `system.ltx` tree, trade files in
  `config\misc\`.
- **Player character**, **partner**, **trade** (the record every character that can talk keeps for trading, with
  its own kind: 1 trader, 2 stalker, 3 player character) and **trading** are `TW`'s. The window takes the player
  character's trade and the **partner's trade**, the trade of the character the player character's trade records
  as its partner (`TW` 7.2; with the shipped talks the talk partner). The partner's trade records the player
  character as its partner (`TW` 8.1).
- The four lists, the two **sides** and their names are `TL`'s: the player's bag list and offer (the player
  character's side), the partner's bag list and offer (the partner's side). *P* is the **player's offer total**
  and *Q* the **partner's offer total** (section 2).
- **Trade parameters**, their **buy part** and **sell part**, a part's **item list**, **factor table** and two
  **default factors**, the character's **own** parameters and the **default** parameters are `R` 5.2 and 5.3's.
- **Money**, its setting rule and `infinitive` are `S` 6's; **events** 1 (take), 3 (drop) and 32 (money) are
  `S`'s conventions. An item's **condition** is the value the item panel's condition bar shows (`inv` 4.6). The
  **attitude** of a character A towards a character B is `Q` 4.4's. The **world clock** is `autosave-timing` 1's.
- Statements are static (from `bin\xrGame.dll`; the game was not run) or measured (from the game data), unless
  marked **believed** (with the reason) or **unestablished**.

## 1. The price of one item

### 1.1 Which trade, which side, which part

Every price the trade window uses is asked of the **partner's trade**, for one item and one side (c2 B3):

| Asked by | Side |
|---|---|
| the player's offer total (section 2), and an item handed over from the player's offer (section 4) | the player character's side |
| the partner's offer total, and an item handed over from the partner's offer | the partner's side |
| the item panel (`TIP` 3.3) | the side of the list the selected cell item is in |

Nothing else asks a price (c2 B3). Because the partner's trade has the player character as its partner, the side
chooses the part (c2 B3):

- **the player character's side** (items the player character sells): the **buy part** of the partner's trade
  parameters;
- **the partner's side** (items the player character buys): the **sell part**.

(For a trade with no player character on either side the buy part would serve both sides; the trade window never
asks such a trade.) The parameters are the **partner's own** and the **defaults**, as `R` 5.3 combines them: the
item list test asks the own list and then the default list, the factors come from the own table entry, else the
defaults' entry, else the partner's own two default factors (c2 B3).

### 1.2 Where the partner's parameters come from

- A character's own parameters are made afresh whenever the character comes online (`R` 5.2), from the section that
  its section's key `trade_section` names, or from `[trade]` when its section has no such key (c2 B9). Each part's
  first default factor is that section's `*_price_factor_hostile`, the second its `*_price_factor_friendly`
  (`buy_` for the buy part, `sell_` for the sell part); the lists and tables start empty (c2 B9). No configuration
  file has a `trade_section` key (c1 D2), so every character's own parameters are made from `[trade]`, whose four
  factors are 1 (c1 D1). This settles what `R` 11 and `trade-scope` 1.6 leave open about `trade_section`.
- The defaults are made from `[trade]` too (`R` 5.2), so their default factors are 1; no shipped script fills them
  (`TL` 2.2).
- The trade manager fills the partner's own buy part from the section its trade file's `buy_condition` names and
  the sell part from the `sell_condition` section, with `buy_condition` and `sell_condition` of `R` 5.3 (`CI` 10).
  So, with the shipped data: the **buy section** of the partner's trade file prices what the player character
  sells, its **sell section** what the player character buys, and an item named in neither has both factors 1.

### 1.3 The formula

For an item of cost *k*, condition *c*, and the part's two factors *f*₁ (first) and *f*₂ (second) (c2 B3):

1. *k* is the item's `cost` (read as an unsigned whole number when the item loads, `CI` 7), turned into a
   single-precision number (c2 B3).
2. The condition term *p* = (0.9 · *c* + 0.1)^0.75, kept in single precision (c2 B3).
3. *v* is the **attitude of the player character towards the partner** (`Q` 4.4, A the player character, B the
   partner; the same sum `general_goodwill` returns) (c2 B3). The weight *t* = 0.5 + 0.0005 · *v*, computed in
   single precision and limited to 0 … 1; an attitude of exactly −2,147,483,647 gives *t* = 0, the same value the
   limit gives (c2 B3).
4. The factor *f* = *f*₂ + (*f*₁ − *f*₂) · *t*, computed as (*f*₂ − *f*₁)(1 − *t*) + *f*₁ when *f*₂ ≥ *f*₁ and as
   (*f*₁ − *f*₂) · *t* + *f*₂ otherwise, in single precision, then limited to the range between *f*₁ and *f*₂ (c2 B3).
   So *f* = *f*₁ at *v* ≥ 1000 and *f* = *f*₂ at *v* ≤ −1000.
5. The price is *f* · *p* (single precision) · *k* (single precision), **rounded down** to a whole number (c2 B3;
   the conversion is the floor, which for these non-negative products is the integer part).

With the shipped data every factor line of a buy section has *f*₁ > *f*₂ and every line of a sell section
*f*₁ < *f*₂ (c1 D3): a better attitude raises what the partner pays and lowers what it asks.

### 1.4 A price of 0

An item whose section is in the item list of the part asked (the partner's own or the default list; the lines
without a value, marked `;NO TRADE` in the files) has the **price 0** in that direction, whatever its cost (c2 B3,
`R` 5.3). The deal does not test for a price of 0 (section 3): such an item counts 0 in its total and changes hands
for nothing. What keeps such items out of the deal is elsewhere: the player character's items listed in the partner's
buy list fail the acceptance test (`TL` 3.1), and the trader does not offer items of its sell list (`TL` 2.2); a live
stalker offers what it does not keep (`CI` 6), so whether one of its offered items can be in its sell list is
`CI` 6's open point.

### 1.5 The trader's cost

In one case the cost *k* is asked of a trader instead of read from the item: when the trade asked is the player
character's **own** trade with a trader partner and the item is an artefact (c2 B3). The trader's answer is the
artefact's own `cost` (c2 B3), so the price is the same. The trade window asks only the partner's trade (1.1), so
this case is never reached (c2 B3). This settles `R` 5.3's "a cost the trader gives instead".

## 2. The totals and the money statics

The **totals** are refreshed at the window's set-up (`TW` 7.2), after each of the four moves (`TL` 4.1) and at each
refresh of a side when an inventory changed (`TL` 6), and at no other time (c2 B2). A refresh (c2 B2):

1. *P* = the sum of the prices (section 1, the player character's side) of every item in the player's offer —
   each cell item's item and every item grouped in it — as a whole number; *Q* likewise over the partner's offer on
   the partner's side;
2. the third phrase of the player's offer caption gets "*P* RU", that of the partner's offer caption "*Q* RU"
   (`TL` 8; the phrase is empty in the file, c1 D5);
3. `our_money_static`'s text gets "*m* RU" with *m* the player character's money, and `other_money_static`'s text
   "*m* RU" with the partner's money, or `---` when the partner's specific character has `infinitive` money (`S` 6)
   (c2 B2). The texts are empty in the file (c1 D5); their look is `TW` 3's.

The numbers are written with the format `%d RU`: as signed decimals, so a money above 2,147,483,647 would show as
negative (c2 B2). Since the refresh is not made at the deal (section 3), the money texts and totals show the old
values after a deal until the next refresh (consequence of the rules; when that is, see section 4.3).

## 3. The trade button: the deal

A click on the trade button (`TW` 5) makes the **deal**; nothing else makes it (c2 B1).

### 3.1 Empty offers

When neither offer holds a cell item, the deal does nothing: no message, no change of selection (c2 B1).

### 3.2 The money test

With *D* = *P* − *Q* (the totals as last refreshed, section 2), *m*ₚ the player character's money and *m*ₙ the
partner's, computed as signed 32-bit whole numbers (c2 B1):

| *m*ₚ + *D* | *m*ₙ − *D* | Result |
|---|---|---|
| ≥ 0 | ≥ 0 | the deal is **carried out** (3.4) |
| < 0 | ≥ 0 | refused: `not_enough_money_mine` («Недостаточно денег») |
| any | < 0 | refused: `not_enough_money_other` («у НПС недостаточно денег») |

(c2 B1; c1 D4.) So when both fail, the partner's message is shown. `infinitive` money does not change the test: a
trader with `infinitive` money still refuses a deal in which it would pay out, net, more than its money (c3 E5). No
other condition is tested: neither the acceptance test of `TL` 3.1 again, nor a price of 0, nor a carrying limit
(section 6) (c2 B1).

### 3.3 Refused: the money message

When the deal is refused (c2 B1):

1. The message's static (`not_enough_money_mine` or `not_enough_money_other`) is looked up among the HUD's
   messages by name; when it is not there it is read from `ui_custom_msgs.xml` and added (`hud-scope` 1.3, spec 8).
   Both are at (100, 100) 800 × 60, text `graffiti32` (240, 217, 182) centred, with no `ttl` (c1 D4).
2. It becomes the window's **pending money message**, with an end time of the world clock + **2 s** (the `ttl`
   attribute, absent here, would only have set an end time first) (c2 B1). The trade window draws the pending
   message after its children (`TW` 2).
3. The selection becomes none (`TL` 5.1); the lists stay as they are (`TL` 7) (c2 B1).

At each update of the trade window (`TW` 10), once the pending message's end time is not after the world clock, both
money messages are removed from the HUD's messages and nothing is pending (c2 B10). Showing or hiding the window also
forgets the pending message (`TW` 7.3, 9.3). A second refusal with the same message within the 2 s finds that
message and restarts its time; a refusal with the other message makes that one pending, and when its time ends both
are removed (consequence of the rules). Whether the HUD removes a message earlier by itself is `hud-scope` spec 8's.

### 3.4 Carried out

In order (c2 B1, B5):

1. When the partner is a trader, the trader receives `trade_perform_operation` (section 5.2).
2. The **player's offer** is handed over: while it holds a cell item, one item of its first cell item is taken out,
   handed over to the partner (section 4) and its cell added to the partner's bag list (`TL` 7). Then the
   partner's money and the player character's money are each set to their current value with event 32 (`S` 6),
   even when the offer was empty (c2 B5).
3. The **partner's offer** is handed over the same way to the player character, its cells added to the player's bag
   list, followed by the two settings with event 32 (c2 B5).
4. The selection becomes none (`TL` 5.1) (c2 B1).

The totals and money texts are not refreshed by the deal (section 2) (c2 B1).

## 4. Handing over one item

### 4.1 The steps

For one item handed over from a side (c2 B4):

1. Its price *n* on that side is asked anew (section 1); the totals of the money test are not used.
2. The **seller** (the player character for an item of the player's offer, the partner for one of the partner's)
   sends **event 16** naming the item, then its money is set to money + *n* (`S` 6's setting rule, without event
   32).
3. The **buyer** (the other one) sends **event 17** naming the item, then its money is set to money − *n* (the same
   rule, without event 32).
4. When the item is an artefact sold by the player character to a trader, the trader is asked about the artefact
   and its yes-or-no answer is or-ed into the further mark of the partner's (the trader's) trade (`TW` 8.1, the mark readying clears); the
   trader's answer is always no, so the mark is never set by a deal (c2 B4). What reads that mark is **unestablished**
   (`TW` 15).
5. The player character's object receives `trade_sell_buy_item` (section 5.1).

Nothing else is done for the seller or the buyer (c2 B4).

### 4.2 Money

Each item's money moves by itself, the seller's first (c2 B4). The sums are 32-bit and wrap (`S` 6), and the
`infinitive` rule keeps the larger value, compared as unsigned (c2 B6). So (consequences of the rules):

- the player character's money changes by +*P* − *Q* over the deal (when no sum wraps and the prices have not
  changed since the totals were refreshed); its sales come first, so it does not pass below 0 during a deal the
  test let through;
- a partner without `infinitive` money changes by −*P* + *Q*; it pays for the player character's items before it
  is paid for its own, so its money can pass below 0 in between, which wraps and wraps back;
- a partner with `infinitive` money never loses money: its payments leave it unchanged, its sales add to it; if a
  single payment were larger than its money, the wrapped value would be the larger and would be kept.

Event 32, sent after each offer (3.4 steps 2 and 3), carries each one's money to its simulation record (`S` 6)
(c2 B5, B6).

### 4.3 Items

Events 16 and 17 are the same requests as events 3 (drop) and 1 (take): the server handles 16 as 3 and 17 as 1, and
the player character, stalkers and the trader handle them the same way when they receive them (c2 B6). So an item
changes owner as `S` 5.3's `transfer_item` moves it (`use-action` 9.2's take), and a take the buyer refuses makes the
buyer drop the item (event 3) (`CI` 4, 5; c2 B6, B11).

The sending reaches the server at once (single player's direct connection), and the characters apply the events when
the level processes the game events it has received, in its frame (c2 B10). So the inventories do not change during
the click: the items' cells are moved between the lists at once (`TL` 7) while the inventories change later. Whether
the level applies them before or after the trade window's update of that frame, and so whether the refresh of `TL` 6
(which compares an inventory's change stamp with the current frame) rebuilds the bag lists and refreshes the totals
and money texts after a deal, is **unestablished** (believed: within the next frame or two, but the order of the
level's event processing and the trade window's update was not established).

## 5. Callbacks

### 5.1 `trade_sell_buy_item` (2)

Raised for every item handed over (4.1 step 5), after that item's money moved, on the **player character's object**,
with the arguments (O 4) (c2 B4):

1. the item (its script object);
2. a boolean: `true` when the item came from the player's offer (the player character sold it), `false` when from the
   partner's offer (the player character bought it);
3. the price *n* of 4.1.

It is raised only on the player character's object, whatever partner: a `trade_sell_buy_item` callback set on any
other object is never called by a trade (c2 B4). The shipped receiver is the player character's binder
(`bind_stalker`): it passes +*n* for `true` and −*n* for `false` to `game_stats.money_trade_update`, which only
counts statistics (`trade-scope` 1.7) (c1 D7).

### 5.2 `trade_perform_operation` (3)

Raised once per deal carried out, before any item is handed over, on the partner when its trade is a trader's (own
kind 1), with the arguments (O 4) (c2 B8):

1. *Q*, the partner's offer total (what the player character pays);
2. *P*, the player's offer total (what the trader pays);

both the totals of the money test (section 3.2). A stalker partner receives nothing. The shipped receiver is the
trader's `mob_trade` scheme, which only sets its "exchanged" mark (its arguments unused) (c1 D7;
`trader-and-crows-scope`).

## 6. Carrying limits

The deal checks no carrying limit (3.2) (c2 B1). The limits act in two other places:

- When an item is moved into the player's offer, the partner's weight is tested (`TL` 3.1); the player character's
  carrying is never tested by the trade window (`TL` 3.1).
- When the buyer takes a handed-over item (event 17, 4.3), `CI` 4's take test applies: a stalker or the trader whose
  carried weight plus the item's weight exceeds its limit refuses the take and drops the item; the player character
  is never refused for weight (c2 B11, B6; `CI` 4). The money has moved already (4.1). Since the player's offer is
  handed over first, the partner takes those items while it still carries its own offered items; the acceptance test
  of `TL` 3.1, which subtracts the partner's offer, does not guarantee these takes (consequence of the rules; with
  the trader's limit of 10,000,000 (`CI` 4) it never matters).

## 7. Diagnostic texts

The texts of `trade-scope` 1.8 (c2 B7):

- "! Error: No object to take/buy [%d]" and "! Error: No object to reject/sell [%d]": written to the log
  (`console-log`) by the player character's handling of a take (events 1 and 17) or a drop (events 3 and 16) whose
  object id names no object; `%d` is the id.
- "cannot transfer money for NULL object": `transfer_money` with no target (`S` 6); handed to the diagnostics
  routine that returns at once (M 2.3), so never shown.
- "Cannot cast sctipt game object to trader!": the trader members (`R` 6) and the trader members
  `external_sound_start`, `external_sound_stop` called on an object that is not a trader; handed to the same routine,
  never shown. Not part of the deal.
- "trade for object does not init yet": the set-up's failed check (`TW` 7.2).

## 8. Data

The six trade files (`trade-scope` 1.6; which character uses which, `trade-scope` 1.6 and `CI` 10): the sections
their `[trader]` keys `buy_condition` and `sell_condition` name, with the item sections each lists with two factors
and without a value (c1 D3):

| File | Buy section (with factors / without) | Sell sections (with factors / without) |
|---|---|---|
| `trade_barman.ltx` | `barman_generic_buy` 143 / 47 | `barman_after_brain_sell` 30 / 160, `barman_after_darkvalley_sell` 28 / 162, `barman_start_sell` 23 / 167 |
| `trade_dolg.ltx` | `dolg_generic_buy` 143 / 47 | `dolg_after_rg6_sell` 31 / 159, `dolg_start_sell` 19 / 171 |
| `trade_ecolog.ltx` | `ecolog_generic_buy` 151 / 39 | `ecolog_after_brain_sell` 23 / 167, `ecolog_start_sell` 17 / 173 |
| `trade_freedom.ltx` | `freedom_generic_buy` 149 / 39 | `freedom_sell_after_pavlik` 27 / 161, `freedom_sell_after_dolg` 23 / 165, `freedom_sell_start` 18 / 170 |
| `trade_generic.ltx` | `generic_buy` 50 / 140 | `generic_sell` 24 / 166 |
| `trade_trader.ltx` | `trader_generic_buy` 146 / 44 | `trader_after_fabric_sell` 21 / 168, `trader_start_sell` 11 / 178 |

Factor pairs used (c1 D3): in buy sections (1, 0.3) 365 times, (0.3, 0.1) 212, (0.9, 0.1) 100, (1, 0.5) 37,
(0.7, 0.2) 33, (1.5, 0.5) 27, (1.5, 1) 8; in sell sections (1, 3) 242, (3, 5) 22, (1, 2) 20, (5, 10) 6, (2, 4) 5.
Every item section the partner's two sections do not name is priced with factors 1 and 1 (1.2).

Strings (c1 D4): `ui_st_trade` «Торговать» (the trade button's caption, `TW` 5), `ui_st_your_items` «Вещи
Меченого» and `ui_st_price` «Цена» (the captions' first and second phrases, `TL` 8), `st_not_enough_money`
«Недостаточно денег», `st_not_enough_money_npc` «у НПС недостаточно денег».

## 9. Worked examples

The trader of the beginners' village (`escape_trader`, money 100,000 with `infinitive`, trade file
`trade_trader.ltx`; c1 D6), before `esc_kill_bandits_quest_done`, so with its buy part from `trader_generic_buy` and
its sell part from `trader_start_sell` once the trade manager has applied them (`CI` 10). **Disputed in review:**
the trader's money while online is not established to be 100,000: 100,000 is its specific character's `money`
(`min` = `max`) and so its record's money, but online it holds the larger of that and the money it had before
(`S` 6.1, unestablished at a New Game); the money figures below assume 100,000. Costs: `wpn_pm` 280,
`medkit` 150, `bandage` 20, `af_medusa` 1000 (c1 D6). Suppose the attitude of the player character towards the
trader is 0 (*t* = 0.5; the actual value is `Q` 4.4's):

- The player character sells a `wpn_pm` of condition 1: buy line `0.3, 0.1`, *f* = 0.2, price 56; of condition 0.5:
  35. A `medkit` (`1, 0.5`): 112 (c3 E1).
- The trader sells a `bandage` (`1, 3`, *f* = 2): 40; a `medkit`: 300 (c3 E1). It does not offer `wpn_pm` or
  `af_medusa`, which `trader_start_sell` lists without a value (`TL` 2.2; c1 D6).
- At an attitude of 1000 or more the PM fetches 84 and a bandage costs 20; at −1000 or less 28 and 60 (c3 E2). An
  item named in neither section and of condition 0 fetches 177 of a cost of 1000 ((0.1)^0.75 = 0.1778) (c3 E2).

A deal (c3 E3): the player character, with 500, offers a PM and a medkit (*P* = 168) and takes two bandages
(*Q* = 80). The captions show "168 RU" and "80 RU", the trader's money static `---`. The test passes (500 + 88 ≥ 0,
100,000 − 88 ≥ 0). The trader receives `trade_perform_operation` (80, 168). The PM is handed over: player 556, trader
stays 100,000; the player character's object receives `trade_sell_buy_item` (PM, `true`, 56); the medkit: 668 and
100,000, (medkit, `true`, 112); event 32 for both. Then each bandage: trader 100,040 then 100,080, player 628 then
588, each with (bandage, `false`, 40); event 32 for both. The player character ends with 588 (+88), the trader with
100,080.

A refused deal (c3 E4): with no money, offering nothing and taking a medkit (*Q* = 300): 0 − 300 < 0, the trader's
test passes, so «Недостаточно денег» is shown for 2 s and nothing moves.

## 10. Unestablished and believed

- Whether the characters apply a deal's item events before or after the trade window's update of that frame, and so
  whether the bag lists, totals and money texts are refreshed after a deal (4.3; believed yes, soon after).
- What reads the trade's further mark (4.1; it is never set by a deal).
- Whether a live stalker can offer an item of its own sell list, which would then cost 0 (1.4; `CI` 6).
- The value of the attitude in a given situation (`Q` 4.4); the examples assume 0.

## 11. Coverage

The names `trade-scope` section 6 gives PS-9: `<price_mt_static>@trade`, `price_mt_static` (section 2: the third
phrase; the first two are `TL` 8's), `<our_money_static>@trade`, `our_money_static`, `<other_money_static>@trade`,
`other_money_static` (section 2), `cost` (1.3, 1.5), `trade_section` (1.2), `file:trade_barman.ltx`,
`file:trade_dolg.ltx`, `file:trade_ecolog.ltx`, `file:trade_freedom.ltx`, `file:trade_generic.ltx`,
`file:trade_trader.ltx` (1.2, section 8), `file:ui_custom_msgs.xml`, `not_enough_money_mine`,
`not_enough_money_other` (3.2, 3.3), `str:st_not_enough_money`, `str:st_not_enough_money_npc`, `str:ui_st_trade`,
`str:ui_st_your_items`, `str:ui_st_price` (section 8), `api:trade_sell_buy_item`, `trade_sell_buy_item` (5.1),
`api:trade_perform_operation`, `trade_perform_operation` (5.2). The review gap of `trade-scope` on carrying limits is
section 6.

## Gaps found in review

- 1.3 step 2: the precision in which 0.9 · *c* + 0.1 and its power 0.75 are computed before the result is stored in
  single precision is not stated; at a product close to a whole number it can decide the rounded-down price.
- The offers' captions (`price_mt_static`): how each phrase's text is placed relative to its point (its rectangle,
  alignment, the role of `width`), which `TL` 8 leaves unestablished, is not established here either.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll` (6,246,400 bytes).
- Data examined: the winning copies of `config\` and `scripts\` (as extracted for the approved `pda-scope`):
  `system.ltx` and its item sections, the six `config\misc\trade_*.ltx`, `ui_custom_msgs.xml`, `trade.xml`,
  `trade_16.xml`, the string tables, `character_desc_escape.xml`, `esc_trader.ltx`, `bind_stalker.script`,
  `mob_trade.script`, `game_stats.script`.
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; the decompilation and instruction listing
  made for the approved `pda-controls`, `talk-window`, `talk-window-input`, `trade-window` and `trade-lists` work;
  class tables found by run-time type information): the trade button's handling, the money test, the money messages
  and their expiry; the offer totals and money texts; the price of an item, its parameters, factors, attitude and
  conversion; the item handover, money setting and the two callbacks; the server's and the characters' handling of
  the trade events; the making of a character's own trade parameters; the trader script members' diagnostics; the
  level's sending and its processing of received events. No debugging or execution; the game was not run.
- Checks: `checks/trade-transfers/c1_data.py`, `c2_binary.py`, `c3_example.py` (with the `talk-window` and
  `talk-window-input` helpers and the `pda-scope` LTX reader), run with `python3 -I run_all.py`; all 67 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.
