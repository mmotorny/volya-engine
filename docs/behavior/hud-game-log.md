# HUD: the game log and its news lines

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **game log** of the
in-level HUD (`docs/behavior/hud-scope.md`, spec 9): the column of **news lines** at the lower left of the screen,
one for each news item the player receives, each an icon and a text that stay for a show time, fade out and
disappear. It covers the log's window and layout data, how a news item becomes a line (its text, icon and size), how
the lines are stacked and dropped, their fade, when the log is drawn, which data the scoping spec named that the
log does not use, and what the shipped scripts send to it.

Builds on (not repeated):

- `docs/behavior/script-api-info-portions-tasks-news-and-map-spots.md` (`P`): `give_game_news` (7.1).
- `docs/behavior/script-api-time.md` (`T`): the split of a time value (2.2), the client game clock (3.2),
  `level.get_time_hours`, `level.get_time_minutes` (4.1), `time_global()` (6).
- `docs/formats/colour-animations.md` (`CA`): the entry evaluation (3), animations on interface elements, their
  interface clock, colour start and flags (4.1 to 4.3).
- `docs/formats/ui-layout.md` (`UL`): windows and their drawing order and clipping (4), statics, pictures,
  `stretch` (5), texture ids and paths (5.2, 6), text (7), the vertical scroll list (9.1).
- `docs/formats/text-and-fonts.md` (`TF`): string-table lookup (1.4), font variants (2.3, 2.7), line height (3.6,
  4.2), complex mode with colour codes, line breaks and wrapping (4.3).
- `docs/behavior/script-api-window-description-files-fonts-and-textures.md` (`WF`): texture descriptions and
  `get_texture_info` (5), the "has no entry" log line (6).
- `docs/behavior/pda-window.md` (`PW`): the PDA's new-content marks (2.4) and the HUD's flashing PDA icon (2.5).
- `docs/behavior/inventory-screen.md` (`IS`): what opening a screen over the level does to the HUD (1.3).
- `docs/behavior/options-screens.md` (`OS`): the vertical scroll bar of the `default` profile (4.8);
  `docs/behavior/save-load-screens.md` (`SL`): how its track and box pictures are drawn (3.5).
- `docs/formats/sav.md` (`SAV`): the level-change save and restart (1.2), loading a saved game (11.2).
- `docs/behavior/game-news.md` (`GN`): `send_tip` (5.1).
- `docs/behavior/pda-scope.md` PD-11 (`game-news`, not yet specified): the player's news list, which the same
  delivery fills; `docs/behavior/hud-scope.md` spec 2 (`hud-visibility`, not yet specified): the HUD flags and
  the indicators switch in general; spec 12 (`hud-pda-indicators`): the flashing PDA icon and new-contact sounds.

Conventions:

- A **news item** is what `give_game_news` makes (`P` 7.1): a text, a texture name, four rectangle numbers
  *n*₁ … *n*₄ (the `Frect` given, in its stored order x1, y1, x2, y2) and a show time in milliseconds.
- **Single play** is the game type the program tests as 1 or 0 for this window (**believed**: 1 is single player,
  as in `docs/behavior/sound-notifications.md` 4.1; 0 is not established).
- The **interface clock** *ms* and *M* (the single nearest to 0.001) are `CA` 4.2's.
- Positions are in units of the 1024 × 768 UI space (`UL` 3).
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements are
  marked **believed**, with why; what could not be established is marked **unestablished**.
- Bracketed ids are checks in `checks/hud-game-log/checks.py` (`python3 -I checks.py` runs them all).

## 1. Data

### 1.1 Used

- `config\ui\messages_window.xml`, element `sp_log_list` [L1]:

      <sp_log_list x="15" y="365" width="800" height="270" always_show_scroll="0" vert_interval="3" inverse_dir="1"/>

- `config\ui\maingame_pda_msg.xml`, the layout of one line [L1b]:

      <icon_static x="0" y="3" width="49" height="29" stretch="1"/>
      <text_static x="0" y="0" width="540" height="29" complex_mode="1">
          <text x="10" y="0" font="letterica16" r="255" g="255" b="255"/>
      </text_static>

  It has no `name_static` and no `texture` child.
- `lanims.xr` entry `ui_main_msgs_short` (1.3, 4).
- These names occur in `bin\xrGame.dll` and in no other shipped binary; `sp_log_list` and `messages_window.xml`
  are read only when the log window is set up, `maingame_pda_msg.xml` only when a line is set up [L2, L2d].

### 1.2 Named by the scoping spec but not used

- `sp_log_list2` (`x="15" y="655" width="800" height="100"`): no binary names it (ASCII or UTF-16), and no other
  file of the data names it [L1, L2, L2b]. Element lookup is by exact name (`UL` 1.4), so the one read of
  `sp_log_list` does not reach it. It is never read.
- `[maingame_ui] pda_msgs_max_show_time = 20000` and `info_msgs_max_show_time = 10000` (`config\system.ltx`): no
  binary and no script or other configuration file names either key; the only key of `[maingame_ui]` the program
  reads is `snd_new_contact` (spec 12's) [L1c, L2, L2b, L2c]. Neither limits anything. A line's show time comes
  only from its news item (3.2).
- `config\ui\news_templates.xml` (four `news_template` texts, e.g. `%s killed by %s`): no binary, script or other
  data file names it [L1d, L2, L2b]. It is never read.
- `config\ui\news.xml`: read only by the two set-ups of the PDA's news view (its list, and its items with text, date
  and picture: `pda-scope` PD-12); the log's code never calls them [L12e]. The log does not use it.

### 1.3 The animation `ui_main_msgs_short`

15 fps, 36 frames, keys at frame 0 (0xFFFFFFFF) and frame 35 (0x00FFFFFF); length *L* = single(36 / 15) =
2.4000001 s [L9]. Evaluated by `CA` 3, the alpha by frame is 255 (0), 218 (5), 182 (10), 145 (15), 109 (20), 72
(25), 36 (30), 7 (34), 0 (35); red, green and blue stay 255 [L9].

## 2. The log window

### 2.1 Set-up

When the HUD is made, it makes, besides the main HUD window, a separate **messages window**, a top-level window
with the rectangle (0, 0, 1024, 768) [L3]. Setting it up, the program makes the **log list**, a vertical scroll list
(`UL` 9.1), shows it and attaches it to the messages window, then [L3b]:

- in single play: sets the list up from `messages_window.xml` `sp_log_list` (`UL` 9.1 attributes) and makes nothing
  else;
- in other game types: sets it up from `mp_log_list` and also makes the chat lists (multiplayer, not covered).

So in single play the log list's absolute rectangle is (15, 365)–(815, 635): right_ident, left_ident, top_indent,
bottom_indent 0, vert_interval 3, inverse_dir 1, flip_vert 0, always_show_scroll 0 (the scroll bar only while the
lines are taller than the list), scroll_profile `default` (`UL` 9.1) [L1, L3d]. The log list lays out and draws
its lines as `UL` 9.1 says (lines are its items); its own behaviour is only its update (4) [L3c].

Setting the list up also makes its **scroll bar** (4.4): a vertical scroll bar of the profile `default`, as long
as the list is high (270) and as wide as the profile's `height` attribute (16 in `config\ui\scroll_bar.xml`), at
the list's right edge: (784, 0) in the list, absolute (799, 365)–(815, 635) [L15, L15b].

### 2.2 Drawing

Each time the HUD draws its windows [L11b]:

1. if the level has no current object, or it is not an entity (the player, characters and cars are; physics objects
   are not), the messages window is drawn [L11f] (**believed** not to occur during play);
2. otherwise, if the **indicators switch** is on and the HUD flags 0x10 and 0x400 are both set: the main HUD
   window is drawn, then the messages window (so the log lies over the indicators);
3. otherwise the messages window is drawn alone, except in single play while the PDA window is shown (then the log
   is not drawn) [L11b, L11c].

The indicators switch is the one `IS` 1.3 calls the hidden on-screen indicators: opening a screen over the level
clears it and closing restores it [L11d]. So while the inventory, talk, trade or body-search screen is open the
log is still drawn without the other indicators; while the PDA is open it is not. Which other events set the switch
and the two HUD flags, and what the flags mean, is spec 2's.

The log list draws as `UL` 9.1: its lines clipped to its rectangle, and its scroll bar only when always_show_scroll
is set or the lines are taller than the list [L11e]. The scroll bar is drawn after the lines, so over them [L15e].

### 2.3 Update

The messages window, and so the log list (4), is updated on every update of the HUD, whatever is drawn and
whichever screen is open [L11]. (**Believed** once per frame, as the HUD's update is its per-frame step.)

### 2.4 Lifetime: loading and level changes

The HUD, and with it the messages window and the log list, outlives the level:

- Loading a level uses the HUD that exists and makes one only when there is none [L16]. Loading a HUD that
  already has its interface keeps that interface, the messages window included, and only connects it to the new
  level's game [L16b]. The messages window is made only when the HUD's interface is made (2.1) [L16b].
- The HUD is destroyed only when the program ends, and when a game is started whose **game type** differs from
  the previous game's: the game type is the second part of the server options split at `/` (lower-cased), e.g.
  `single` in `all/single/alife` and in `<name>/single/alife/load` [L16c, L16d] (**believed** for the game
  library, which was searched for a destruction of the HUD and has none [L16e, L16g]).
- Leaving a game (back to the title menu) destroys the level, not the HUD [L16e]. A level change restarts the
  server with options of game type `single` (`SAV` 1.2); loading a saved game either does the same or reloads in
  place without starting a game (`SAV` 11.2) [L16h]. The in-place reload's removal of the level's objects sets up
  again the main HUD window and the single-play screens, not the messages window [L16e].
- Nothing removes the log's lines except the log list's update (4.2): no routine of the messages window empties
  the list [L16f].

So in single play the log's lines survive loading a saved game (both ways), changing level, and leaving for the
title menu and then starting or loading a single-play game. They keep their places in the list, and their fade
(4.1) runs on the interface clock, which goes on during the loading (`CA` 4.2) [L16h]: a line whose show time and
fade ended meanwhile is removed by the log's first update afterwards (4.2). Whether the log is updated or drawn
while the title menu or the loading screen is shown is not established here.

## 3. From news item to line

### 3.1 Delivery

`give_game_news` with delay 0 delivers the news item to the player at once; with another delay it queues it with a
**due time** = the global timer that `time_global()` returns (`T` 6) at the call + delay [L4, L4b]. On every
per-frame update of the player, while the queue holds an item whose due time is at most the global timer, the
earliest due is delivered (and removed), then the next [L4d]. Among items due at the same time, with up to 32
queued, the one queued later is delivered first; with more, their order is **unestablished** [L4c]. The global
timer stops while the game is paused (`T` 6), so queued news waits during a pause.

Delivering a news item, in this order [L5]:

1. sets the item's **news time** to the client game clock's reading (`T` 3.2);
2. adds it to the player's news list (PD-11);
3. if the HUD exists: makes its line in the log (3.2);
4. in single play: sets the PDA's diary mark and shows the HUD's flashing PDA icon (`PW` 2.4, 2.5).

Delivery is the only way a line is made from a news item [L4e]. Nothing re-adds lines from the news list, e.g. on
loading a saved game.

### 3.2 The line's content

- **Text.** The **line text** is `HH:MM ` followed by the news text, where `HH` and `MM` are the hours and minutes of
  the split (`T` 2.2) of the news time, each as two decimal digits with a leading zero, then one space [L5b, L5c]:
  the same values `level.get_time_hours()` and `level.get_time_minutes()` (`T` 4.1) give at delivery. The text
  shown is the string-table lookup (`TF` 1.4) of the whole line text [L6c]; no string id of the Russian tables
  begins with two digits, a colon, two digits and a space, so it is the line text itself [L14] (and may write the
  "has no entry" log line, `WF` 6). The news text is used as given: `give_game_news` does not look it up; the shipped
  scripts translate their texts themselves (6).
- **Icon.** The news item's texture name, as a texture id if the texture descriptions have it, otherwise as a texture
  path (`UL` 5.2), with shader `hud\default`; then the picture's texture rectangle is set to (*n*₁, *n*₂) –
  (*n*₁ + *n*₃, *n*₂ + *n*₄) pixels, replacing any rectangle of the id [L7, L5d]. So the four numbers are read as
  x, y, width, height (`WF` 5.2: `get_texture_info` gives them in that form).
- **Icon without a texture name.** When the news item has no texture name, the icon is given none [L17]. On
  hardware with pixel shader model 2.0 or higher (the test `UL` 6.3 states for the choice of `hud\movie`), setting
  up the icon's texture first looks for `textures\<name>.ogm`, and that lookup reads the characters of the absent
  name through a null pointer [L17b]: an access violation, which crashes the program (**believed**: no handler for it was traced;
  the game was not run). On other hardware the outcome is **unestablished**. Whether a script can give
  `give_game_news` no texture name is **unestablished**; every shipped call gives `ui\ui_iconsTotal` [L17c].
- **Show time.** The news item's show time *S* in milliseconds (`P` 7.1: 5,000 when `give_game_news` was given 0),
  converted to a single [L6].

### 3.3 The line's elements and size

A line is a static element (`UL` 5) with no picture and no text of its own. It is made at (0, 0) with width
*W* = the list's width (800), less the scroll bar's width (16, 2.1) when always_show_scroll is set or the lines
currently laid out are taller than the list, less right_ident and left_ident (both 0); height 10 [L6b, L15c]. It is set up from
`maingame_pda_msg.xml`, attaching three statics in this order (`UL` 4.3: later on top) [L6d]:

1. `icon_static`: (0, 3), 49 × 29, `stretch` on, so the icon's texture rectangle is drawn at 49 × 29 (`UL` 5.3);
2. `name_static`: absent from the file, so it is hidden;
3. `text_static`: 540 × 29, complex mode, text in `letterica16`, offset (10, 0), colour (255, 255, 255).

Then [L7b, L7c]:

- the text static is moved to x = the icon's width (49), keeping its y (0);
- its text is wrapped to the text static's width (540; `TF` 4.3) and the text static's height becomes the text's
  height *H* = *n* · (*t* + *g*) − *g* for *n* lines, *t* the line height of `TF` 4.2 and *g* the extra line gap
  (0 by default);
- the line's height becomes max(29, *H*), the icon's height and the text static's.

The line's width *W* does not change after it is made. With the shipped data, *W* = 800, or 784 for a line made
while the scroll bar is shown (4.3).

The text is drawn in complex mode (`TF` 4.3): its colour codes and `\n` sequences apply; the text static's colour is
white, so text before the first code and after `%c[default]` is white.

### 3.4 Into the list

The line gets the colour animation `ui_main_msgs_short`, played once (not cyclic), on the alpha only, for both its
texture colour and its text colour (`CA` 4.1 flags: `la_cyclic` 0, `la_alpha`, `la_texture`, `la_text` on), with a
**delay** of *S* milliseconds (`CA` 4.2's per-element delay) [L6b, L8b]. It is appended after the list's existing
lines, and the list's layout is redone (`UL` 9.1) [L6b, L10e]. So the list's lines are in delivery order, the oldest
first.

## 4. Life of a line

### 4.1 Fade

A line's colour animation acts through its children: the line's texture colour goes to the icon's picture and the
line's text colour to the text static's text, each with the red, green and blue of the line's own colours (opaque
white, never changed) and the animation's alpha [L8, L8b, L8c]. By `CA` 4.2 and 4.3, with *ms*₀ the interface clock
at the line's first update:

- the colour start is single(single(*ms*₀ + *S*) × *M*);
- until then the icon and the text keep their layout colours (opaque);
- from then on the icon's alpha and the text's alpha follow the alpha of `ui_main_msgs_short` (1.3): from 255 down
  to 0 over 2.4 s, in whole frames of 1/15 s. Colour codes in the text keep this alpha (`TF` 4.3).

So a line is fully visible for *S* ms after it appears, then fades out over 2.4 s. The interface clock does not stop
while the game is paused (`CA` 4.2): lines keep fading and disappearing during a pause.

### 4.2 The list's update

On each update of the log list (2.3), in this order [L10, L10b, L10c]:

1. If its layout is pending, it is redone (`UL` 9.1).
2. Its children are updated (`CA` 4.2), then each line in list order: the line is updated (its colour animation,
   4.1), and it is **removed** if its colour start is set and *ms* × *M* − colour start ≥ 36 / 15 (the end of the
   animation). These two values are computed in the x87 unit without rounding to single precision (**believed**:
   the unit's precision setting at run time was not established); at worst the removal comes one update before or
   after the animation's own end test (`CA` 4.3).
3. If any line was removed, the layout is redone.
4. Every line whose rectangle is not wholly inside the list's rectangle (both corners, the edges counting as inside)
   is removed; then, if any was, the layout is redone.

A removed line is destroyed.

### 4.3 Stacking

By `UL` 9.1 with these attributes, the lines form a block whose bottom is the list's bottom (inverse_dir): the
newest line's bottom is at y = 635, each older line lies 3 units above the next newer one, and the block is 3 units
taller than the lines and gaps between them. Line *i* (heights *h*ⱼ) therefore lies inside the list exactly when the
lines from *i* to the newest satisfy Σ (*h*ⱼ + 3) ≤ 273; so step 4 of 4.2 drops the oldest lines once the newer ones
need more than that. With every line 32 high, at most 7 lines are shown (7 × 35 = 245; 8 × 35 = 280 > 273).

The block can be up to 273 units high while the list is 270, i.e. taller than the list by up to 3 units (e.g.
three lines of 29 and five of 32: 271). Then the scroll bar is drawn (`UL` 9.1, always_show_scroll 0; 4.4), and a
line made while it is so is narrower by the scroll bar's width, 16 (3.3).

The icon extends 3 units below its line when the line's height is 29 (icon at y 3 to 32); the newest such line's
icon is then cut at the list's bottom by the list's clipping (`UL` 4.3, 9.1) (**believed**, from `UL`; with
`letterica16` at 1024 × 768 every shipped news line has two text lines, *H* = 32, so it does not arise there). **Disputed in review:** that every shipped news line has exactly two text lines is unbacked: the shipped texts have a title, a line break and a text, so at least two (*H* ≥ 32, and the conclusion holds), but the wrapping of the text after the break was not checked, and long tip texts (e.g. `tips_esc_trader_about_anomalies`, about 80 characters) may wrap to more lines.

### 4.4 The scroll bar

The log list's scroll bar (2.1) is the vertical scroll bar of the profile `default` that `OS` 4.8 describes, with
*t* = 16 and *H* = 270: arrows `ui_scroll_btn_up` at its top and `ui_scroll_btn_down` at its bottom, the track
`ui_scroll_back` between them and the box `ui_scroll_box` (their pictures drawn as `OS` 4.8 and `SL` 3.5 state)
[L15, L15b]. It is shown while the block of lines (4.3), of height *B*, is taller than the list (2.2).

Its value model is `OS` 4.8's, set after every layout of the list [L15d]: minimum 0, maximum trunc(*B*), page
trunc(270) = 270, step 27; the position is how far the block reaches above the list's top, trunc(*B* − 270), or 0
when the block is not taller than the list (it is kept within [0, maximum − page + 1]). The box's length and
place follow from these by `OS` 4.8. Example: a block of 273 gives maximum 273 and position 3, the largest
position allowed being 4. The lines are placed by the layout (4.3), not by the position.

Whether the scroll bar's arrows, box or the mouse wheel do anything during play is **unestablished**.

## 5. Other kinds of lines

The program has three further kinds of log line (plain text lines, kill messages, chat lines). Kill and chat lines
and the multiplayer game types' text lines are made only by the multiplayer game types [L12, L12b]. The base game
type's text line, which single play inherits, is made only by the anti-cheat service's client and server messages
[L12c, L12d] (**believed**: the calls were searched as reads of the level's game type followed by a call to that
line maker; and that service is believed to be the network game's, so never active in single play). So in single play the log
shows only news lines.

## 6. What the shipped scripts send

`give_game_news` is called in `news_manager.script` (8 calls) and once in `_test.script` (a test script); the calls
in `test_heli_2.script` and `mob_remark.script` are commented out, and `lua_help.script` only lists the function
[L13]. `mob_remark` sends its tips through `news_manager.send_tip` [L13b].

`news_manager` builds every text as `"%c[255,160,160,160]" .. <title> .. "\\n" .. "%c[default]" .. <text>`, the
title and text each through `game.translate_string` [L13b]. In the log this gives, after the white `HH:MM `, the title
in grey (160, 160, 160), a line break, then the text in white (`TF` 4.3).

| Function | Title (Russian table) | Icon | Delay | Show time |
|---|---|---|---|---|
| `send_tip` | `st_tip` `Сообщение` | `ui\ui_iconsTotal`, (*x*, *y*, 83, 47) by sender | its timeout × 1,000 (default 0) | 5,000, or the length of the tip's voice sound when that is longer **Disputed in review:** the show time is the caller's `showtime` argument (5,000 only when it is omitted; shipped callers also pass e.g. 10,000 and 0, and `sr_tip` passes its configured value), replaced by the voice sound's length when that is longer; a 0 left so becomes 5,000 in `give_game_news` (`P` 7.1) |
| `send_task`, `send_encyclopedy` (`Diary` articles), `send_treasure`, `relocate_item`, `relocate_money` | e.g. `general_new_task` `Новое задание:`, `st_found_new_treasure` `Информация о схроне`, `general_in_money` `Получены деньги:` | `get_texture_info` of an id of `ui_iconstotal.xml` (`WF` 5.2) | 0 | 3,000 |

[L13b, L13c, L13e]. The tip senders' icon corners (`tips_icons`, 15 senders) are e.g. `default` (0, 658), `trader`
(332, 893), `ecolog` (498, 0) [L13c]. While the player is talking, the calls of the second row other than `send_treasure`'s
call `give_talk_message` instead (the talk screen's, `hud-scope` 1.7) and add no line [L13g].

`send_tip(actor, news_id, timeout, sender, showtime, sender_id)` sends nothing, adds no line and plays no sound
(it returns false before its sounds) [L18]:

- when it is given no `news_id`;
- when it is given a `sender_id`, the simulation has a story object with that story id, that object is online and
  the scripts' wound check finds it heavily wounded (its wounded logic has a current wound state) [L18];
- when, for such a story object (online or not), its `alive()` equals the number 1 [L18]. `alive()` gives a
  boolean, which never equals a number in the script language, so this test never stops a tip, a dead sender's
  included (`GN` 5.1) [L18b].

Without a `sender_id`, or when the simulation or the story object is missing, these tests are skipped [L18]. The
`sender` argument (the icon's sender, `default` when absent) is not tested.

## 7. Worked example

`send_treasure` (called by `treasure_manager`) at 1024 × 768 [L13d, L13e, L13f]: news text
`%c[255,160,160,160]Информация о схроне\n%c[default]<name>`, texture `ui\ui_iconsTotal`, numbers (0, 94, 83, 47)
(`ui_iconsTotal_found_thing`), delay 0, show time 3,000. Delivered at game time 05:30:

- Line text `05:30 %c[255,160,160,160]Информация о схроне\n%c[default]<name>`; drawn as `05:30 ` (white) and
  `Информация о схроне` (grey) on the first text line and the name (white) on the second, assuming neither needs
  wrapping in 540 units.
- `letterica16` at 768 pixels high uses its 1024 variant, line height 16 (`TF` 2.3, 2.7), so *H* = 32 and the line
  is 32 high.
- Alone in the log: the block is 35 high, at y = 270 − 35 = 235 in the list, so the line is at (15, 603)–(815, 635);
  the icon at (15, 606), 49 × 29, showing pixels (0, 94)–(83, 141) of `ui\ui_iconsTotal`; the text static at
  (64, 603), 540 × 32, its text starting at x = 74.
- Fully visible for 3 s after its first update, then fading over 2.4 s, then removed.
- A second line arriving moves it up by the new line's height + 3.

## 8. Unestablished and believed

- What game type 0 is (conventions).
- That the level always has an entity as its current object during play (2.2).
- What the HUD flags 0x10 and 0x400 mean, and what other than screens sets the indicators switch (2.2; spec 2).
- That the HUD's update runs once per frame (2.3).
- The delivery order of more than 32 queued news items due at the same time (3.1).
- The x87 precision of the removal test (4.2).
- That a line's icon can be cut at the list's bottom (4.3).
- That the anti-cheat messages never occur in single play (5).
- That the game library never destroys the HUD (2.4).
- Whether the log is updated or drawn while the title menu or the loading screen is shown (2.4).
- That an icon without a texture name crashes the program on hardware with pixel shader model 2.0 or higher; its
  outcome on other hardware; whether a script can give no texture name (3.2).
- Whether the scroll bar reacts to the mouse or the wheel during play (4.4).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view); binaries of `bin\` (`xrGame.dll`, `XR_3DA.exe` and `xrCore.dll` analysed; all searched for
  names).
- Data examined: `config\ui\messages_window.xml`, `maingame_pda_msg.xml`, `news.xml`, `news_templates.xml`,
  `ui_iconstotal.xml`, `scroll_bar.xml`; `config\system.ltx` (`[maingame_ui]`); the string tables of
  `config\text\rus\`; `lanims.xr` (`ui_main_msgs_short`); the shipped scripts (`news_manager`, `mob_remark`,
  `treasure_manager`, `xr_wounded`, `_g`, `_test`, `test_heli_2`, `lua_help`); the archive listing.
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  vtables from its run-time type information; imports from its import table): the HUD's construction, load,
  disconnect step, update and drawing; the messages window's set-up and routines; the scroll list's attribute
  reading, scroll bar set-up, layout, scroll range, update and drawing and the log list's own update; the scroll
  bar's set-up; the news item's construction, delivery, queue and its sort; the line text's construction; the
  line's construction, set-up, icon, text and size; the icon's texture set-up; a static's colour-animation update
  and the line's colour forwarding; the other log line makers and their owners; the readers of `news.xml`; the
  level's network messages that restart or reload the game; the removal of a level's objects. Static analysis of
  `bin\XR_3DA.exe` (the level's load, the game start and disconnect, the HUD's global and its destruction) and of
  `bin\xrCore.dll` (the file lookup with an extension). Constants read from the binaries. No execution or
  debugging; the game was not run.
- The checks in `checks/hud-game-log/` (`checks.py`) reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Leaving a game (2.4) also clears a flag of the HUD without which the HUD's update (2.3) and its drawing (2.2) do nothing, so the log is neither updated nor drawn from then on until the flag is set again; when it is set again (believed: when the next level's game is connected) is not described.
