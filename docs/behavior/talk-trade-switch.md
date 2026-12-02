# From talk to trade

Behaviour specification DG-10 of the dialogue scoping specification (`docs/behavior/dialogue-scope.md`, sections
2.10 and 4) for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the dialogue side of trade. It covers the
trade-enabled flags of the player character and the partner (`enable_trade`, `disable_trade`,
`is_trade_enabled`: initial value, changes, readers, saving), when the talk window's trade button is shown and
usable, what a click on it does (message 45) and what `switch_to_trade` does, what the switch does to the talk,
and the return to the talk when the trade window closes (message 52). It also names the shipped scripts that set
the trade callbacks.

It builds on, without repeating, the approved specifications `talk-window` (cited as `TW`),
`talk-window-input` (`TWI`), `talk` (DG-3), `dialog-flow` (DG-4), `dialog-voices` (DG-8), `trade-window`
(TR-1), `script-api-dialogs-and-trade` (`R`), `character-talk-state` (CH-7), `info-portions` and
`trade-scope` (`docs/behavior/`), cited by name and section. The trade window itself (its layout, set-up, the
start and stop of trading with `trade_start` and `trade_stop`, `ui_trade`, `ui_trade_hide`, its closing), the
deal, the prices and the item lists are `trade-scope`'s (TR-1, TR-2, TR-3, PS-9); this specification refers to
them and does not restate them.

Conventions:

- Every fact carries its check, a script in `checks/talk-trade-switch/` of the dirty workspace: `c1` =
  `c1_data.py` (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), followed by the label of
  the assertion (e.g. c2 B3). `run_all.py` runs both (`python3 -I run_all.py`); all 29 pass.
- **Player character**, **partner**, **talk screen**, **talk window**, **trade window**: as `TWI` and TR-1. The
  partner of this specification is the talk screen's partner: the character the player character's side recorded
  as its partner when the talk started (DG-3 1; c2 B3).
- A **character** is the player character, a stalker or a trader (CH-7 1).
- Statements are static (from `bin\xrGame.dll`; the game was not run) or measured (from the game data), unless
  marked **believed** (with the reason) or **unestablished**.

## 1. The trade-enabled flag

Every character has a **trade-enabled flag** beside its talk-enabled flag (CH-7 2).

- **Initial value**: set when the character's online object is made, together with the talk-enabled flag
  (c2 B4, B6). As CH-7 2.1 states for the talk flag, an online object is made anew each time the
  character comes online, so **each time a character comes online its trade is enabled**, until a script disables
  it.
- **Changes**: only `enable_trade` (sets it) and `disable_trade` (clears it) (`R` 5.1). The engine has no other
  writer: not the talk, the switch, the trade window, the deal, death or relations (c2 B4). The routines behind
  the two members are called by no engine routine (c2 B4).
- **Readers**: only the switch to trade (section 4) and `is_trade_enabled` (`R` 5.1) (c2 B5). In particular the
  trade button's visibility and look, the talk's start and the trade window do not read it.
- **Saving**: not saved. The inventory-owner block of a character's client data neither writes nor reads it
  (c2 B6), and no other part of the save holds it (as CH-7 2.4 for the talk flag). After loading, every character
  coming online has trade enabled.
- **Changing it during a trade** does nothing to the trade in progress: only the switch reads it (c2 B5).
- **Shipped data**: no shipped script, configuration or dialog file calls `enable_trade`, `disable_trade`,
  `is_trade_enabled` or `switch_to_trade` (only the scripts' reference listing `lua_help.script` names them)
  (c1 D2). So in the shipped game both flags are always set at the switch, and the trade button switches to trade
  with every partner whose talk shows it (section 2) (consequence of the rules).

## 2. The trade button

The talk window's trade button is the `button` element of `talk.xml` and `talk_16.xml` (one each; (437, 726)
157 × 48, `ui_button_main01`, caption `ui_st_trade`; no accelerator) (c1 D1); its layout and looks are `TW` 8.

- **Shown**: at each talk start it is shown, unless the partner has the special mode (`TW` 9), when it is hidden
  (c2 B1). Nothing else shows or hides it, and nothing else of the talk windows refers to it (c2 B1). It is not
  shown or hidden by the trade-enabled flags.
- **Usable**: showing a window also enables it and hiding also disables it, and nothing enables or disables the
  button otherwise (c2 B1). So the button is enabled whenever it is shown, and its disabled look (`_d`) is never
  drawn. The button looks the same whether or not the flags are set; with a flag cleared a click does nothing
  (section 4).
- **Input**: the button is a push button activated by a left release over it after a press, while the game is not
  paused (`TWI` 3.4). It has no accelerator (c1 D1) and no key of the talk screen activates it (`TWI` 3.1); the
  original reads only the keyboard and the mouse (`TWI` 9).
- While the trade window is shown the talk window, and with it the button, is hidden (TR-1 7.1).

## 3. A click on the trade button

1. The button's *clicked* report (16) reaches the talk window, registered under the window name `trade_btn`
   (TR-1 6); the talk window registers only two reactions, this one and a question's (`TWI` 3.4) (c2 B2).
2. The talk window sends **message 45** (`TALK_DIALOG_TRADE_BUTTON_CLICKED`) to the talk screen (`TWI` 3.4)
   (c2 B2).
3. The talk screen runs the switch (section 4), then passes message 45 on to each of its enabled children
   (c2 B2). After a switch that acted, the trade window is enabled; it reacts only to its own buttons' *clicked*
   reports, so the message changes nothing there, and the hidden talk window gets nothing (c2 B2, B11).
   **Believed**: the trade window's own elements make nothing of it either (they react to their own messages,
   TR-2).

## 4. The switch to trade

### 4.1 What runs it

The switch is run by message 45 from the talk window (section 3) and by `switch_to_trade` on the player
character while the talk screen is shown (`R` 5.1), and by nothing else (c2 B7).

### 4.2 The test

The switch does anything only when **both** the player character's and the partner's trade-enabled flags are set
(section 1); otherwise it does nothing at all: the talk window stays shown, nothing is given, no sound is stopped
(c2 B3). The two characters tested are those the talk screen took at the talk start: the player character and
the partner its side recorded (c2 B3).

### 4.3 What it does

When the test passes, the steps of TR-1 7.1 run in order: the talk window is hidden (giving `ui_talk_hide`,
`TWI` 6), the trade window is set up, shown (giving `ui_trade`) and trading starts (a trader partner receives
`trade_start`), the trade window is brought to the top, and last the phrase voice is stopped (c2 B3, B10). The
voice stop is that of DG-8 5: the trader's speech sound when the partner is a trader, else the talk screen's
voice sound (c2 B10). The talk window's hide does nothing but give `ui_talk_hide`, hide it and disable it
(c2 B8).

What the switch leaves as it was (c2 B8, B9):

- **The talk**: both sides keep talking; the talk screen stays shown and keeps its opening effects (TR-1 10).
- **The dialog**: the current dialog and the talk's dialog lists are not changed (DG-4 7) (c2 B9).
- **The answer log and the question list**: not emptied and not added to; they are emptied only at a talk start
  and (the question list) by its refill (c2 B9).
- **The refill mark**: the switch does not set or clear it itself (c2 B9).

### 4.4 The talk while trading

- The talk screen's update goes on (`TWI` 4): it closes the whole screen, trade window included, on the closing
  conditions of `TWI` 4.1 (TR-1 9.2), and it refills a marked question list whether the talk window is shown or
  not (c2 B9).
- Giving a portion to the player character while the talk screen is shown marks the question list for a refill
  (`TWI` 4.3; c2 B9). At a switch from a talk the player character holds `ui_talk` and `ui_trade_hide` (given at
  the talk start, or by the last return, section 5), which disabled `ui_talk_hide` and `ui_trade`; so the switch's
  `ui_talk_hide` and `ui_trade` are newly given, the list is marked, and at the talk screen's next update the
  hidden question list is refilled (DG-4 5.1) (consequence of the rules of `TWI` 4.3, 6 and `info-portions` 3.4).
- The phrase voice stopped by the switch is not played again (DG-8 5).
- What a stalker or the trader does while trading is the characters' (CH-7 3, `trader-and-crows-scope`); the
  trader's reaction comes through the callbacks (section 6).

### 4.5 A switch while trading

The button cannot be clicked while trading (the talk window is hidden, section 2); only `switch_to_trade` can run
the switch then. It runs as in 4.3: the talk window is hidden again (giving `ui_talk_hide`, which the player
character already holds, so nothing new), the trade window is set up and shown again (its lists emptied and
refilled; `ui_trade` given again, already held) and trading starts again, so a trader partner receives a further
`trade_start` without a `trade_stop` between (TR-1 8.3) (c2 B3, B7). No shipped script calls `switch_to_trade`
(c1 D2).

## 5. Back to the talk

### 5.1 Message 52

The trade window's leave button sends **message 52** (`TRADE_WND_CLOSED`) to the talk screen (TR-1 9.1); nothing
else sends it (TR-1 9.1). On message 52 from the trade window the talk screen, in order (c2 B8):

1. shows the talk window: `ui_talk` is given (`TWI` 6), the talk window is shown and enabled, and each of its
   direct children is reset (c2 B8);
2. hides the trade window (TR-1 9.3: `ui_trade_hide`, trading stopped with `trade_stop` for a trader partner,
   the money messages removed, the lists emptied);
3. passes message 52 on to its enabled children; the talk window has no reaction registered for it (section 3)
   and the trade window is hidden by then, so nothing more happens (c2 B2, B8).

Nothing else is done (c2 B8): the talk is not set up again, the partner's opening dialog is not started again, no
phrase is said, the camera is not reset, no sound is played.

### 5.2 What the talk window shows

- **The reset**: every direct child of the talk window clears two of its fields (believed its captured mouse and
  keyboard state, as TR-1 7.3); the trade button also clears its state fields (c2 B8), so it is shown in its
  normal look, not pressed or highlighted as at the click (**believed**: the cleared fields are its pressed state
  and the cursor-over mark). The answer log's entries and the question list's entries are not reset (they are not
  direct children).
- **The answer log**: as it was at the switch (section 4.3), plus any entry added meanwhile: `give_talk_message`
  (`script-api-info-portions-tasks-news-and-map-spots` 7.2) adds its line whenever the talk screen is shown,
  trading or not (c2 B12); **believed**: no shipped script adds one during a trade (they call it from dialog
  actions, and no phrase is said while trading). **Disputed in review:** unbacked and doubtful: `news_manager`
  also calls `give_talk_message` while the player character is talking from the player character's task-state
  callback (`bind_stalker.script`, every new, updated, completed or failed task), and task objectives that are met
  by holding an item (random tasks of the artefact kind, `mil_tasks.mil_task_rg6_have`) are met when a deal gives
  that item; so a line can be added during a trade. Whether the engine
  evaluates the tasks' conditions during a trade, and which items the traders offer, is not established by this
  specification.
- **The question list**: the list as last refilled. The return gives `ui_talk` and `ui_trade_hide`, newly (the
  switch's portions disabled them), so the list is marked and refilled at the talk screen's next update
  (consequence, as 4.4). The choices are those of DG-4 5.1 at that moment: a dialog in progress at the switch
  goes on from where it was (DG-4 7), and the deal's changes (items, money) count for the choices' conditions from
  then on.
- **The panels, frame lines and their titles**: unchanged; the panels go on refreshing (`TW` 5).

### 5.3 Other ways out of the trade

Every other way out of the trade window closes the whole talk screen (TR-1 9.2: `use`, `quit`, the talk screen's
update, the player character's death, a talk starting); the talk is then over as `TWI` 5 says and there is no
return to it.

## 6. The scripts' trade callbacks

What the callbacks do and when the engine calls them is `trade-scope`'s (TR-1 8, PS-9) and the trader's logic
(`trader-and-crows-scope`). The shipped scripts that set them (c1 D3):

- `mob_trade`, a logic scheme that may only be used by traders (it stops the game with an error on any other
  object): `trade_start`, `trade_stop` and `trade_perform_operation`, cleared again when the scheme is disabled;
- the player character's binder (`actor_binder` in `bind_stalker.script`): `trade_sell_buy_item`;
- `monster_test.script` sets all four, but no script calls it.

## 7. Worked example: trading with the trader

The trader's and the player character's trade-enabled flags are set when they come online and no shipped script
clears them (section 1). In a talk with the trader (DG-3 8) the trade button is shown (he has no special mode) and
enabled (section 2). A click: message 45; both flags set; the talk window is hidden (`ui_talk_hide`), the trade
window shown (`ui_trade`), and the trader, a trader partner, receives `trade_start`, which his `mob_trade` scheme
receives when his logic uses it (section 6); his speech sound, if playing, is stopped. A click on the leave
button: message 52; the talk window shown again (`ui_talk`), the trade window hidden (`ui_trade_hide`, the
trader's `trade_stop`); the question list is refilled at the next update and the talk goes on in the dialog it
was in.

## 8. The original's set of choices

In a talk the trade is reached only through the trade button (a mouse click) or a script's `switch_to_trade`;
there is no key for it (section 2). From the trade window the player returns to the talk only with the leave
button; every other way out leaves the talk (5.3).

## 9. Unestablished and believed

- That the trade window's elements make nothing of message 45 passed on to them (section 3, believed).
- What the fields cleared by the talk window's reset are (5.2, believed: captured input state; for the button its
  pressed and cursor-over state).
- That no shipped script adds an answer-log entry during a trade (5.2, believed; **Disputed in review:** see 5.2).
- Whether the switch could run with a partner whose object was removed since the talk screen's last update (the
  talk screen keeps the partner it took at the talk start; its update closes the screen when the partner is gone,
  `TWI` 4.1): **unestablished**.

## 10. Coverage

The names `dialogue-scope` 2.10 gives DG-10: `enable_trade`, `disable_trade`, `is_trade_enabled` (section 1);
the partner's trade state (sections 1, 4.2); the trade button and its shown and usable state (section 2);
message 45 (`TALK_DIALOG_TRADE_BUTTON_CLICKED`) (section 3); `switch_to_trade` (section 4); message 52
(`TRADE_WND_CLOSED`) and the return to the talk (section 5); the scripts that set the trade callbacks, `mob_trade`
and `bind_stalker` (section 6). The data named by the scope's DG-10 line, the trade button of `talk.xml`
(section 2).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll` (6,246,400 bytes).
- Data examined: the winning copies of `config\` and `scripts\` (as extracted for the approved `pda-scope`):
  `talk.xml`, `talk_16.xml`, every script and every configuration and dialog file (for the trade members and the
  trade callbacks).
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; the decompilation and instruction
  listing made for the approved `pda-controls`, `talk-window`, `talk-window-input` and `trade-window` work; class
  tables found by run-time type information): the talk window's set-up, show, hide and trade-button reaction; the
  talk screen's talk start, update and message handling; the switch to trade; the script members of the trade
  flag; every write and read of the flag; the inventory owner's construction and client-data routines; the
  windows' show, enable, reset and message passing. No debugging or execution; the game was not run.
- Checks: `checks/talk-trade-switch/c1_data.py`, `c2_binary.py` (with the `talk-window` and `talk-window-input`
  helpers), run with `python3 -I run_all.py`; all 29 pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- `trade-window` 7.1 item 6 gives the switch's last step only for a trader partner; with any other partner the
  switch stops the talk screen's voice sound (4.3 here, `dialog-voices` 5), so the two specifications differ and
  `trade-window` 7.1 item 6 is incomplete.
