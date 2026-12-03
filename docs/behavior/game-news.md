# News

Functional specification of the player character's news list in S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian
edition): what a news item holds, every way an item is made and added (the script call `give_game_news` with
its delay and show time, its delay queue, the record a talk phrase makes, and the shipped scripts' tips, task,
article, treasure, item and money news), what `give_talk_message` adds (nothing), the list's length, order
and life across saving and loading, and what adding an item hands to the HUD and the PDA. It is proposal
PD-11 of `docs/behavior/pda-scope.md`.

It builds on (not repeated here):

- `docs/formats/sav.md` (cited as `sav`): chunk 9, part 5, the saved news list; 12, game time.
- `docs/behavior/script-loading.md`: the loadable scripts; only they are considered below.
- `docs/behavior/script-api-info-portions-tasks-news-and-map-spots.md` (cited as `P`): 7.1
  `give_game_news`, 7.2 `give_talk_message`.
- `docs/behavior/script-api-time.md` (cited as `time`): 2.2 splitting a time value, 3.1 the simulation clock, 3.2
  the client game clock.
- `docs/behavior/script-api-engine-services.md`: `time_global()`, the frame clock in milliseconds.
- `docs/behavior/talk-window.md` (cited as `talk`): 6.1 the phrase entry, whose step 4 makes the talk record
  of section 3, and 6.2 the iconed lines.
- `docs/behavior/pda-window.md` (cited as `pda`): 2.4 new-content marks, 2.5 the HUD's PDA flashing icon.

Readers of the list: the HUD's news lines (`docs/behavior/hud-scope.md` spec 9, `hud-game-log`) and the PDA
diary's news view (PD-12). How they draw is theirs; this spec states what they are handed.

Conventions:

- The **player** is the player character's object. The **list** is the player's news list.
- Bracketed ids name the checks backing the statement next to them, in the dirty workspace's
  `checks/game-news/run_all.py`: `B` ids are static analysis of `bin\xrGame.dll`, `D` ids read the game data
  (the winning copies of `config\ui\news.xml` and the `scripts\*.script` files). `N` ids are assertions of
  `checks/spec-conflicts-1973-1978/c_news_time.py` (static analysis of `bin\xrGame.dll`; `python3 -I run_all.py`
  there runs it).
- "Static" marks behaviour read from the program without running it; **believed** marks an inference the
  program does not show directly; **unestablished** marks what this investigation could not establish.

## 1. A news item

| Field | Value | Saved (`sav` 9 part 5) |
|---|---|---|
| type | 0: news (section 2); 1: talk record (section 3). No other value is made [B2, B7, B8] | yes, `u32` |
| text | a string; may hold the text-colour codes of the text renderer (`%c[...]`) and line breaks, as the scripts write them | yes |
| time | the client game clock's reading (`time` 3.2; a game time in the form of `sav` 12) when the item was added to the list (2.2, 3) | yes, `u64` |
| texture | the picture's texture name (may be empty) | yes |
| rectangle | four floats: x, y, width, height of the picture inside the texture, in texture pixels | yes |
| show time | milliseconds the HUD line stays (2.3); 5,000 unless the call gives another | **no** |
| one-line text | the HUD's text of the item (2.3), made on first use | no |

[B1, B2, B4, B7]

The show time matters only at the moment an item is added (2.3); an item loaded from a save gets 5,000 and
never shows a HUD line (4) [B1].

## 2. News: `give_game_news`

### 2.1 The call

`obj:give_game_news(text, texture, rect, delay, show)` (`P` 7.1) makes an item of type 0 with the given text,
texture and rectangle, and show time `show`, or 5,000 when `show` is 0. It goes to the player's list whatever
object it is called on. With `delay` 0 the item is **added** at once (2.2); otherwise it is **queued** (2.4)
[B2]. Whether the call works when no player exists is **unestablished** (the call reaches the player without
testing that one exists).

### 2.2 Adding

Adding an item, in this order (static) [B3]:

1. Its time is set to the client game clock's reading (`time` 3.2), not the simulation clock's (`time` 3.1),
   whether or not the simulation exists [N1, N2, N3, N5]. The client game clock is set from the server game's
   reading only when the server sends the state of the game (`time` 3.2).
2. It is appended at the **end** of the list. There is no length limit: the list grows by one with every
   add, and nothing in the program shortens it (section 4) [B3, B8].
3. If the in-game interface exists: the HUD is handed a news line (2.3).
4. If that interface is the single-player one: the PDA's diary new-content flag and the diary's own second
   flag are set and the HUD's PDA flashing icon is switched on (`pda` 2.4, 2.5) [B3].

### 2.3 The HUD line

The HUD's message log (`hud-game-log`) is handed: the item's one-line text, its texture, its rectangle and its
show time [B4]. The one-line text is the item's time as `hh:mm ` (hour and minute of `time` 2.2's split, two
digits each, then one space) followed by the item's text; it is made once, the first time it is asked for,
and kept with the item [B4]. Example: an item added at game time 63,471,533,400,000 (01.05.2012 05:30) with
text `abc` has the one-line text `05:30 abc`.

### 2.4 The delay queue

The player keeps a queue of items waiting to be added (static) [B5]:

- Queuing: the item is copied into the queue with a **due time** of `time_global()` at the call plus `delay`
  milliseconds (both unsigned 32-bit).
- Order: the queue is kept sorted by due time, latest first, and is taken from its other end. Among entries
  with the same due time, while the queue holds at most 32 entries, the one queued later is taken first; with
  more than 32 entries their order is **unestablished** [B5].
- Each update of the player (the update that also moves the player; believed once per frame), the entry with
  the earliest due time is taken while its due time is at most the current `time_global()`: it is added as in
  2.2 and removed. So every entry that has become due is added in the same update, earliest due first [B5].
- The queue is not saved: nothing but making, queuing, taking and freeing it touches it, and it is freed with
  the player object [B6]. Entries not yet due when the player object is destroyed (believed: on loading a
  save and on a level change) are lost (believed).

## 3. The talk record

Each phrase said in the talk window makes a record (`talk` 6.1, step 4) [B7]:

- type 1;
- text: the speaker's name, then ` >> ` (space, two `>`, space), then the phrase's text, as `talk` 6.1 states;
- texture and rectangle: the texture of the speaker's panel's `icon_static` and that static's texture
  rectangle, given as x, y, width, height (width = right − left, height = bottom − top);
- time: the client game clock's reading (`time` 3.2), as in 2.2 step 1 [N1, N3];
- show time 5,000 (unused).

It is appended at the end of the list directly: **no** HUD line, **no** new-content flags and **no** flashing
icon (2.2 steps 3 and 4 do not happen) [B7].

`give_talk_message` (`P` 7.2) adds a line to the talk window only; it makes no item (`talk` 6.2) [B8].

## 4. The list's life and order

- The list holds the items in the order they were added, oldest first (2.2, 3) [B3, B7].
- Saving writes every item in that order (`sav` 9 part 5). Loading empties the list, then reads the saved
  items in order and appends them, each with show time 5,000; loading hands nothing to the HUD or the PDA
  [B1].
- Items are made only by `give_game_news` (2), the talk record (3) and loading; the list is reached only by
  adding, the talk record, saving and loading, and the diary's news view, which only reads it. No item is
  ever removed during play (believed: no removing code reaches the list) [B8].
- The diary's news view (PD-12) shows the list newest first and stops after 50 items; an item of type 0 is
  built from `news.xml`'s `news_item`, one of type 1 from its `talk_item` [B9, D1].

## 5. What the shipped scripts add

Among the loadable scripts only `news_manager` calls `give_game_news` (8 calls); `give_talk_message` is
called by `news_manager` and `task_manager` [D2]. `mob_remark` sends its tips through `news_manager`'s tip
function (5.1) [D5]. The functions below are `news_manager`'s; their translated strings come from the string
table (`game.translate_string`). Their sounds (`device\pda\pda_tip`, `pda_objective`, `pda_news` and the
voice lines) are played by the scripts and are not part of the list [D6].

Where a function writes "the talk-or-news choice", it calls `give_talk_message(text, texture, rect,
"iconed_answer_item")` while the player is talking (no item, section 3) and otherwise `give_game_news(text,
texture, rect, 0, 3000)` [D4].

### 5.1 Tips

`send_tip(actor, news_id, timeout, sender, showtime, sender_id)` [D3]:

- With no `news_id` nothing is sent. With a `sender_id`, a sender (the simulation object with that story id)
  that is online and heavily wounded stops the tip. A second test, meant to stop a tip from a dead sender,
  compares `alive()` (a boolean) with the number 1, which is never equal in the script language, so it never
  stops one (`alive()`: `docs/behavior/script-api-simulation-objects.md`) [D3, D6].
- `timeout` defaults to 0 (seconds), `showtime` to 5,000 (milliseconds), `sender` to `default`. When
  `news_id` has its own voice line, `showtime` is raised to the voice line's length when that is longer
  (believed milliseconds) [D3].
- The item: text `%c[255,160,160,160]` + translation of `st_tip` + a line break + `%c[default]` +
  translation of `news_id`; texture `ui\ui_iconsTotal`; rectangle (x, y, 83, 47), where (x, y) is the
  sender's entry of the script's table of 15 senders (`default` (0, 658), `trader` (332, 893), …); delay
  `timeout` × 1,000; show time `showtime` (so a `showtime` of 0 gives 5,000 by 2.1) [D3].
  **Disputed in review:** the scripts write the "line break" here and in 5.2–5.4 as the two characters
  backslash and `n` (the script source has `"\\n"`), not a line-feed byte; the item's text (section 1)
  holds those two characters.
- Callers: `xr_effects` (effects of the logic conditions), `sr_tip` (a zone that sends its tip while the
  player is inside it and its conditions hold, once when the scheme's `single` is set), `mob_remark`
  (`send_tip(actor, tip)`), and the level task scripts `agroprom_tasks`, `darkvalley_tasks`, `escape_tasks`,
  `garbage_tasks`, `yantar_tasks` [D3, D5].

### 5.2 Task news

The player's task callback calls `send_task` when objective 0 of a task changes state (`fail`, `complete`,
otherwise `new`) or another objective changes while objective 0 is in progress (`update`) [D4]. The item:
text `%c[255,160,160,160]` + translation of `general_new_task`, `general_update_task`,
`general_complete_task` or `general_fail_task` + a line break + `%c[default]` + translation of the task's
title; texture and rectangle from the texture lookup of the id `ui_iconsTotal_<task id>` with
`ui_iconsTotal_locations` as its default id (the rectangle turned into x, y, width, height); then the
talk-or-news choice [D4, D6]. (The same function also puts the task's next objective on the HUD's `main_task` static; that is
`hud-scope`'s [D6].)

### 5.3 Article news

The player's article callback calls `send_encyclopedy("diary", …)` for articles of group `Diary` and
`send_encyclopedy("encyclopedy", …)` for the others, but `send_encyclopedy` acts only on the type `Diary`
(capital D), which no caller passes: the shipped scripts add **no** news for new articles [D4].

### 5.4 Treasures, items and money

- `send_treasure(name)` (`treasure_manager`): text `st_found_new_treasure` + the translated name, texture id
  `ui_iconsTotal_found_thing`; always `give_game_news(…, 0, 3000)` [D4].
- `relocate_item(actor, "in" | "out", section)` and `relocate_money(actor, "in" | "out", amount)`
  (`dialogs`): texts `general_in_item` / `general_out_item` with the
  item's translated `inv_name`, `general_in_money` / `general_out_money` with the amount; texture ids
  `ui_iconsTotal_found_thing` / `ui_iconsTotal_lost_thing` and `ui_iconsTotal_found_money` /
  `ui_iconsTotal_lost_money`; then the talk-or-news choice [D4, D6].

All of these texts start with `%c[255,160,160,160]` and put `%c[default]` after the line break, as in 5.1 [D6].

`task_manager`'s only call shows the random tasks a character offers as talk-window lines
(`iconed_trade_info`); it makes no item [D5].

## 6. Unestablished

- Whether `give_game_news` works with no player object (2.1).
- The order among queued entries with the same due time when the queue holds more than 32 (2.4).
- That the queue is lost on loading and level change (2.4; believed from its being freed with the player
  object and never saved).
- That the player update that drains the queue runs once per frame (2.4; believed).
- That nothing removes items during play (4; believed).
- The unit of a voice line's length in 5.1 (believed milliseconds).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); archives `gamedata.db0` …
  `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: `config\ui\news.xml`; every loadable `scripts\*.script` (winning copies), in particular
  `news_manager`, `bind_stalker`, `mob_remark`, `sr_tip`, `xr_effects`, `task_manager`, `treasure_manager`,
  `dialogs` and the level task scripts.
- Analysis: static analysis (disassembly and decompilation with Ghidra, headless) of the news item's saving
  and loading, the script call `give_game_news`, the player's adding of news, its delay queue and the player
  update that drains it, the talk window's news record, the HUD news line's text and the diary's reading of
  the list; reading of the scripts. The original was not run. Every bracketed claim is reproduced by the
  checks named in the conventions.
- Revised 2026-12-02 (the clock that stamps an item, 1, 2.2 and 3): the level's game object and the classes of
  its client and server games read from the same static evidence.

## Gaps found in review

- `news_manager`'s `send_tip_nosound` (used by three `xr_effects` effects) plays only the tip sound and returns the voice line; it adds no item. The spec does not say so.
- `send_tip` with a `sender` that is not one of the 15 table entries is not covered: the script indexes a missing entry and fails before any item is made (every sender written literally in the shipped scripts is in the table).
