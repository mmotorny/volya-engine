# PDA diary tab

Functional specification of the diary tab (tab 2, «Журнал») of the PDA window of S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition) in the single-player game: its layout, its filter of two views, the journal view
(the player character's articles of the journal type as a tree by group, with an article pane), the news
view (the player character's news list with date and picture), when each view is built again, the
information portion it gives, and the new-content marks it draws on its own filter buttons together with the
events that set and clear them.

It is PD-12 of `docs/behavior/pda-scope.md` (cited as `scope`) and builds on these approved specifications
without repeating them:

- `docs/formats/ui-layout.md` (cited as `layout`): layout files, windows, statics, texture ids and
  rectangles (5.2), picture geometry and `stretch` (5.3), text (7), scroll lists (9.1);
- `docs/formats/text-and-fonts.md` (cited as `text`): the string table (1.4: a missing key shows the key
  itself), a string's width (3.1), the line height *t* (3.6, 4.2), multi-line text with colour codes, `\n`
  and wrapping (4.3);
- `docs/behavior/pda-window.md` (cited as `pda`): the window, its tabs, switching tabs (3.3), the
  per-tab new-content flags and marks (2.4), the HUD flashing icon (2.5), the information portions (8);
- `docs/behavior/pda-controls.md` (cited as `controls`): frame windows and lines, buttons and hints, the
  tab control (5), the animated corner picture (7), which control each element of `events_new.xml` is read
  as and where it is attached (8), the tree fonts (9), the list window and its tree rows with their
  `+`/`-` signs, opening, closing, read state and highlight (10), scroll views and the `pda` scroll bar (11);
- `docs/behavior/game-news.md` (cited as `news`): the news list, its items (type, text, time, texture,
  rectangle) and how items are added (2.2) or made by talk (3);
- `docs/behavior/script-api-time.md` (cited as `time`): splitting a game time into date and time (2.2);
- `docs/formats/sav.md` (cited as `sav`): chunk 9 part 4, the player's known articles (receipt time, id,
  read flag, type).

What an article file holds and how the player character comes to know an article (information portions)
are `scope` PD-9 and PD-8, not yet specified; this specification states only what the diary reads of them
and, in 6.1, what receiving an article does to the marks.

Conventions:

- Coordinates are units of the 1024 × 768 UI space (`layout` 3); "absolute" positions assume the window
  layout of `pda` 2.1 (tab windows at absolute (113, 110)). The **player** is the player character. Text
  files are Windows-1251.
- Statements are static (read from the program and the data); nothing here was measured in a running game.
  **Believed** marks an inference with its reason; **unestablished** marks what could not be settled.
- Every statement carries the id of its check in brackets, scripts in `checks/pda-diary/` of the dirty
  workspace: `D…` = `c_data.py` (game data), `S…` = `c_static.py` (static analysis of `bin\xrGame.dll`).
  `run_all.py` runs both.

## 1. Files and building

The diary's window is built with the PDA window (`pda` 1) and reads, at that time only [S1, S2, S3, S4]:

| File | Elements read | Used for |
|---|---|---|
| `config\ui\events_new.xml` | `main_wnd` (the diary's own rectangle), `main_wnd:left_frame`, `…:left_frame_header`, `…:left_frame_header:filter_tab`, `…:left_frame_header:anim_static`, `…:left_frame:work_area`, `…:work_area:src_list` with its `tree_item_font` and `tree_root_font`, `main_wnd:right_frame`, `…:right_frame_header`, `…:right_frame:work_area`, `…:right_frame:work_area:scroll_view`, `updated_section_static`, `old_section_static` | the tab (section 2) |
| `config\ui\news.xml` | `list` (twice: the news view's own rectangle and its scroll view); for each item built, `news_item` or `talk_item` with `:image`, `:text_cont`, `:date_text_cont` and the `auto_static` children of `:auto` (none in the file) | the news view (section 5) |
| `config\ui\encyclopedia_item.xml` | `encyclopedia_wnd:objective_item` with `:image`, `:text_cont`, each time an article is shown | the article pane (4.4) |

- The two tree fonts are required: if either names no font an error is reported (`controls` 9) [S1, S7].
- `news.xml` and `encyclopedia_item.xml` are read again each time an item or an article is shown [S2, S3,
  S4] (believed without effect: the files do not change while the game runs).
- The filter's third child `_button` («Информация», key `pda_btn_info`; its hint key `pda_btn_info_hint`
  has no string) is not a `button` and is not read (`controls` 5) [D1, D2].
- The diary's set-up registers two notifications of its own: the filter's *tab changed* (`controls` 5)
  and the journal list's *list item clicked* [S1].

## 2. Layout

[D1, D3, D4, D5, D6]

| Element | Rectangle (relative) | Parent | Absolute | Content |
|---|---|---|---|---|
| `main_wnd` | (110, 90) 761 × 475 | PDA background | (113, 110) | the diary |
| `left_frame` | (0, 0) 298 × 475 | diary | (113, 110) | frame `ui_pda_frame_sub` with three line pictures |
| `left_frame_header` | (8, 17) 283 × 27 | `left_frame` | (121, 127) | frame line `ui_string_02` |
| `filter_tab` | (0, 6) 252 × 12 | `left_frame_header` | (121, 133) | the filter (3.1) |
| `anim_static` | (250, −3) 32 × 32 | `left_frame_header` | (371, 124) | corner animation `ui\ui_pda_anims_01` (`controls` 7) |
| `work_area` (left) | (8, 44) 290 × 475 | `left_frame` | (121, 154) | holds the journal list while the journal view is shown |
| `src_list` | (20, 10) 265 × 414 | left `work_area` | (141, 164) | the journal list: list window, `item_height` 20, scroll profile `pda` |
| `right_frame` | (313, 0) 448 × 475 | diary | (426, 110) | frame `ui_pda_frame_sub` with two line pictures |
| `right_frame_header` | (8, 17) 434 × 21 | `right_frame` | (434, 127) | frame line `ui_string_03`, no title |
| `work_area` (right) | (8, 33) 445 × 485 | `right_frame` | (434, 143) | holds the article pane or the news view |
| `scroll_view` | (0, 10) 434 × 426 | right `work_area` | (434, 153) | the article pane: scroll view, `right_ident` 10, profile `pda` |
| news view (`news.xml` `list`) | (0, 5) 434 × 426 | right `work_area` | (434, 148) | a window holding its scroll view |
| its scroll view (`news.xml` `list`) | (0, 5) 434 × 426 | news view | (434, 153) | `right_ident` 10, profile `pda` |
| `updated_section_static`, `old_section_static` | 9 × 11, `stretch` 1 | none | 6.2 | the diary's two marks |

- The frames, lines, filter, corner animation, list and scroll views are the controls of `controls` 8
  ("Diary"); the right header has no title, so the right frame shows no heading [D3].
- The journal list and the article pane are attached only while the journal view is shown, the news view
  only while the news view is shown (section 3) [S5, S6].
- The two scroll views occupy the same place, (434, 153) 434 × 426 [D3, D5, S2].

## 3. The filter and the two views

### 3.1 The filter

- `filter_tab` is a tab control (`controls` 5) with two buttons: index 0 `pda_btn_journal` «Журнал» (hint
  `pda_btn_journal_hint` «Показать записи игрока») and index 1 `pda_btn_news` «История» (hint
  `pda_btn_news_hint` «Показать историю сообщений»); `letterica18`, left aligned, 12 high, colours of
  `controls` 5 [D1, D2]. Index 0 is selected when the window is built (`controls` 5).
- When the window is built the filter is **laid out again** by the rule the PDA's tab bar uses (`pda`
  3.2), with the filter's own values: *x* starts at the first button's `x` (10), *y* = 0, the buttons'
  height *h* = 12 [S1]. So [D1]:
  - mark point *p*₀ = (10, 0) (*y* + ⌊(12 − 11) / 2⌋ = 0); the journal button is moved to *x* = 22 and its
    width becomes the width of «Журнал» in `letterica18` (*S* / *s*ₓ, `text` 3.1);
  - a grey `//` separator (`pda` 3.2) at *x*₁ = 22 + *w*(«Журнал») + 3, as wide as `//`;
  - mark point *p*₁ = (*x*₁ + *w*(`//`), 0); the news button at *p*₁.x + 12, as wide as «История».
  The file's `x` and `width` of the two buttons (10, 90; 70, 120) have no other effect.
- The filter's selection is kept while the tab is hidden and while the PDA is closed (nothing resets it)
  [S5, S21].

### 3.2 Which view is shown

The diary has one **current view**: none when it is built, then journal or news [S1, S5].

- **Showing the view of the filter's selection** (*i* = the selected index): first the current view is
  hidden (as below; nothing when there is none), then view *i* becomes current and is shown [S5]:
  - index 0, **journal view**: built and shown as in 4.1, which ends by clearing **every** new-content flag
    (6.3);
  - index 1, **news view**: attached to the right `work_area`, built and shown as in 5.1; then the diary's
    tab flag and the news flag are cleared (6.3).
- **Hiding** [S5]:
  - the journal view: the journal list is detached from the left `work_area`, emptied and hidden; the
    article pane is detached, hidden and emptied (and scrolled to its top); the loaded articles are
    dropped;
  - the news view: it is detached and hidden, and the program gives the player the information portion
    **`ui_pda_news_hide`** (`pda` 8) [S17].
- This happens:
  1. when the diary is shown: each time it becomes the PDA's active tab (`pda` 3.3, step 2) [S5];
  2. when the filter reports *tab changed*, i.e. a left press on the button not selected (`controls` 5)
     [S1, S5].
- Nothing else shows or hides the views: hiding the diary (another tab becomes active), opening and closing
  the PDA leave the current view as it is [S21]. Consequences:
  - becoming the active tab while «История» is selected hides the news view (giving `ui_pda_news_hide`)
    and shows it again;
  - switching to another tab or closing the PDA gives no portion;
  - the journal view is built again only on the occasions 1 and 2, never while it stays shown (6.1).
- The PDA gives `ui_pda_events` when the diary becomes the active tab (`pda` 3.3, 8); the diary itself gives
  only `ui_pda_news_hide` [S17].

## 4. The journal view

### 4.1 Building it

Showing the journal view does, in order [S6]:

1. drops the loaded articles; attaches the journal list to the left `work_area` and shows it; attaches the
   article pane to the right `work_area` and shows it (empty: it was emptied when the view was last hidden,
   and on the first showing it has never been filled);
2. takes the player's list of known articles (`sav` chunk 9 part 4: receipt time, id, read flag, type; 6.1
   states how an entry is made), in its order (the order of receipt), and for every entry whose **type is
   journal** (6.1): loads the article of that id and adds it to the tree (4.2). The entry's read flag and
   time are not used. An entry of another type is skipped;
3. clears every new-content flag (6.3).

- The journal list starts empty each time (it was emptied when the view was hidden), so the tree is built
  from scratch: every group closed, every row unread (4.3), nothing selected, the article pane empty. Groups
  opened and rows read during an earlier showing are not remembered [S5, S6, S8].
- Articles received while the journal view is shown are not added until it is built again (3.2) [S6, S13].
- **Journal type.** An article's `article_type` attribute (default `encyclopedia`) is compared ignoring
  letter case with `encyclopedia`, `journal`, `task` and `info`; `journal` and `Journal` give the journal
  type [S12]. Any other value writes `incorrect article type definition for [%s]` to the log (with the article named, believed
  its id) and assigns no type: the article's type is then whatever the memory held, so whether such an article shows in the
  journal is **unestablished** [S12, S22]. The shipped files of `[encyclopedia]` have 429 articles: 37
  `journal`, 11 `Journal` (48 of the journal type), 6 with the value `1` [D7].

### 4.2 The tree

Each journal article is added to the journal list as a **leaf** under its **group** [S8]:

1. The article's `group` attribute is cut at every `/` into parts (the last part included); each part is
   passed through the string table (`text` 1.4).
2. The first part is looked for among the list's **top-level rows**, in list order: a row matches when its
   caption without its first character (the `+`/`-` sign of `controls` 10) equals the part. The first match
   is taken (each top-level row examined is closed first; without visible effect, as all groups are closed
   while the tree is built).
   **Disputed in review:** the scan stops at a matching top-level row only when a further part is not
   found below it (step 3 then creates the missing groups there); when every part is found, the scan goes
   on through the remaining top-level rows (closing each) and the last matching row is the one used. No
   visible difference results: a top-level group is created only when no top-level row matches, so two
   top-level rows never have equal captions.
3. With a match, each further part is looked for below the row found so far, depth first among all rows
   under it (each row, then the rows below it, in order), comparing captions with their leading spaces, `+`
   and `-` removed; the first row whose caption equals the part is taken, and the search for the next part starts from it. At the first part not found,
   that part and every part after it are created as **groups**, each a child of the one before (the first a
   child of the last row found).
4. Without a top-level match a new top-level group is created for the first part and appended at the
   **end** of the list, and the further parts are created as a chain of groups below it as in 3.
5. A leaf is created with the article's `name` passed through the string table as its caption, and added
   as the **last child** of the deepest group of its group path. It is created **unread** (4.3).

- Groups use the font and colour of `tree_root_font` (`letterica18`, (225, 225, 250)); leaves those of
  `tree_item_font` (`letterica16`, (255, 255, 255)) [S7, D3]. Only top-level rows are rows of the list
  until a group is opened (`controls` 10).
- Rows keep the order of the known-articles list: top-level groups in the order their first journal
  article was received, leaves within a group in order of receipt [S6, S8].
- An article whose group is empty, or two groups whose translated parts are equal, are not covered by the
  shipped data; what happens then is **unestablished** (believed from step 1 that an empty group fails: it
  gives no part).
- Shipped data [D7]: the 48 journal articles use 6 groups: `memuars` 26 («Личные заметки»), `Found_PDA` 13
  («Найденные КПК»), `LabX18_information` 5 («Информация из X-18»), `st_operation_agroprom` 2 («Операция
  "Аропром"»), `aes_military_task` 1 («Операция "Монолит"») and `Diary/Creatures` 1, the only two-level
  group, whose parts `Diary` and `Creatures` have no string and are shown as written. Two journal articles'
  names have no string either (`Pseudo dog`, `cit_killers_documents_name`) and are shown as written [D8].

### 4.3 Row colours

Each row has an **unread colour**, 0xFF00FF00 (opaque green) for every row of the journal, and a **read
colour**, the font colour of 4.2: (225, 225, 250) for groups, (255, 255, 255) for leaves [S9, D3]. A row
shows its caption in the colour of its state (`controls` 10): a leaf is unread until it is clicked; a group
is unread while any child is unread. So each time the journal is built every row is green; a clicked leaf
turns white, and a group turns (225, 225, 250) once all rows below it have been clicked [S9]. Clicking marks
only the row: the article's read flag in the known-articles list is not changed, and the next building
shows it unread again [S6, S10].

### 4.4 The article pane

A *list item clicked* notification from the journal list (any row) [S10]:

1. empties the article pane and scrolls it to its top;
2. if the row is a group, nothing more (the group itself opens or closes, `controls` 10);
3. if the row is a leaf, a new article window is built from `encyclopedia_item.xml`
   `encyclopedia_wnd:objective_item` (390 × 10 at (0, 0); `image` at (170, 0) 5 × 5, `stretch` 1, no
   texture; `text_cont` at (0, 90) 390 wide, multi-line, `letterica18` white) [S4, D6], filled with the
   leaf's article and added to the pane (`layout` 9.1: at x = `right_ident` = 10, the only item) [S10].

Filling the article window [S11, S12]:

- **Picture**, when the article has one (it has a `texture` child, read as a static's texture with its
  rectangle, `layout` 5.2; or an `ltx` child naming an item section, whose icon is the rectangle
  (`inv_grid_x` · 50, `inv_grid_y` · 50, `inv_grid_width` · 50, `inv_grid_height` · 50) of
  `ui\ui_icon_equipment`; believed for the `texture` child: the program tests a picture flag that the
  `ltx` path sets explicitly and the texture's reading is believed to set): `image` gets the picture's texture and rectangle, and its size becomes
  (max(*w*, 65), max(*h*, 65)), *w* × *h* being the rectangle's size; its x becomes max(0, (390 − its
  width) / 2), so it is centred in the window; its y stays 0. Drawn with `stretch` 1, the rectangle fills
  that size (believed from `layout` 5.3; a rectangle smaller than 65 is stretched up to 65).
- **Text**: the article's `text` passed through the string table becomes `text_cont`'s text, wrapped to 390
  (`text` 4.3); `text_cont`'s height becomes the text's height (5.2); then `text_cont` is moved to y =
  `image` y + `image` height (its x stays 0).
- **Window height** = `image` y + `image` height + `text_cont` height. Without a picture `image` keeps
  (170, 0) 5 × 5, so the text starts at y = 5 (the empty `image` draws nothing, believed: it has no texture).
- Shipped journal pictures [D8]: six articles have a `texture` (none an `ltx`): `six` (0, 300) 250 × 100 of
  `ui\ui_icon_equipment`; of `ui\ui_icon_photo` `storyline_fox_flash_info` (200, 650) 200 × 150,
  `agr_nii_security_plan` (400, 600) 300 × 300, `aes_soldier_info` (700, 600) 370 × 300,
  `cit_killers_documents_art` and `cit_deadcity_maps_art` (0, 0) 50 × 50 (shown 65 × 65 at x = 162.5).

## 5. The news view

### 5.1 Building it

Building the news view [S17]:

1. its scroll view is emptied and scrolled to its top;
2. if the player exists (believed: the program tests the player object), the player's news list (`news` 1, 4) is walked **from its last item backwards**,
   and an item window is added for each, stopping after **50**: the view shows the 50 newest items (all of
   them when there are fewer), newest at the top; items are stacked by the scroll view (`layout` 9.1: x =
   `right_ident` = 10, each below the previous one);
3. the view's *rebuild* mark is cleared.

The view is built [S17, S20]:

- each time it is shown (3.2);
- at its next update after its *rebuild* mark was set, while it is shown (an element is updated only while
  shown, `controls` 7; believed once per frame). The mark is set each time a news item is **added** (`news`
  2.2), whatever is shown; talk records (`news` 3) do not set it, so they appear at the next building for
  another reason.

So while the news view is open, a newly added item appears at the top within a frame and the view jumps
back to its top.

### 5.2 An item

An item of type 0 uses the template `news_item`, of type 1 (talk record) `talk_item`; no other type is made
(`news` 1) [S17, D5]. The item window is the template's window (400 × 100 at (0, 0)), with three statics
attached in this order (so drawn in this order): `image`, `text_cont`, `date_text_cont` [S3]:

| Static | `news_item` | `talk_item` |
|---|---|---|
| `image` | (0, 11) 49 × 29, `stretch` 1 | (0, 13) 61 × 40, `stretch` 1 |
| `text_cont` | (55, 10) 350 wide, multi-line, `letterica16` (255, 255, 250), left | (70, 30) 330 wide, multi-line, `letterica18` (255, 255, 250), left |
| `date_text_cont` | (280, 10) 120 wide, single line, `letterica16` (200, 200, 200), left | (65, 10) 160 wide, same |

[D5]. Filling, in this order [S18]:

1. **Text**: the item's text passed through the string table (`text` 1.4: news texts are not keys, so
   a text that is not a key is shown as it is) becomes `text_cont`'s text, wrapped to its width with colour codes and `\n`
   (`text` 4.3); `text_cont`'s height becomes the text's height [S18, S19]: *t* for one line, *n* · *t* + (*n*
   − 1) · *g* for *n* lines, *t* the line height of `text` 4.2 and *g* the static's line gap (no element of
   `news.xml` sets one; believed 0).
2. **Date**: the item's time split as `time` 2.2 gives the text `DD/MM/YYYY HH:MM` (day, month, year with
   four digits, hours, minutes; all others two digits, zero-filled), which becomes `date_text_cont`'s text;
   its height becomes the text's height (*t*) [S18].
3. **Picture**: `image` gets the item's texture (a texture id or path, `layout` 5.2) and the item's
   rectangle as its texture rectangle (x, y, x + width, y + height of the item's rectangle); with `stretch` 1
   the rectangle fills the static's size (`layout` 5.3) [S18, D5]. What an item with an empty texture name
   shows is **unestablished**.
4. **Height**: the item window's height becomes the largest of `text_cont` y + its height, `date_text_cont`
   y + its height and `image` y + its height [S18].

- In `news_item` the date (280 … 400) lies over the right part of the text's first line (55 … 405); the
  date is drawn after the text [D5, S3].
- Example: a `news_item` added at game time 63,471,533,400,000 (01.05.2012 05:30, `news` 2.3) with a text
  of 3 lines has the date text `01/05/2012 05:30` and the height max(10 + 3*t*, 10 + *t*, 40), i.e. 10 + 3*t*
  when 3*t* ≥ 30 [S18].

## 6. New-content marks

### 6.1 The flags

The PDA keeps one new-content flag per tab (`pda` 2.4). The diary uses the **diary tab flag** (tab 2's) and
two flags of its own, the **news flag** and the **journal flag**; a third, the **information flag**, is set
but read by nothing [S13, S15, S16]. They are set by:

- **a news item added** (`news` 2.2 step 4): the diary tab flag and the news flag (and the HUD flashing icon,
  `pda` 2.5) [S20];
- **an article received** by the player (the article is new to the player and the in-game interface
  exists): after the entry (receipt time = the current game time, read by the same clock as a news item's
  time, `news` 2.2; id; read flag clear; the article's type)
  has been appended to the end of the known-articles list and the script callback `article_info` called
  (`scope` 1.5), by the article's type [S13, S14]:

  | Type | Flags set | Also |
  |---|---|---|
  | journal | diary tab flag, journal flag | HUD flashing icon on |
  | info | diary tab flag, information flag | HUD flashing icon on |
  | encyclopedia | the encyclopedia tab's flag (tab 6) | a mark of the encyclopedia tab's window set (its meaning is PD-10's); HUD flashing icon on |
  | task | the tasks tab's flag (tab 0) | a mark of the tasks tab's window set (its meaning is PD-7's); HUD flashing icon on |

  An article already known is not added again and sets nothing [S13].
- `pda` 2.4 lists only tasks and news as setting flags and states that no event sets tab 6's flag; the
  article events of this table add to that list [S14].

### 6.2 Drawing

Each frame the diary is drawn (it is the active tab and the PDA is shown), after the diary's own elements
[S16]:

- at the filter's absolute top-left (121, 133) plus *p*₁ (3.1), before the news button: `updated_section_static`
  when the diary tab flag or the news flag is set, otherwise `old_section_static`;
- at (121, 133) plus *p*₀, i.e. (131, 133), before the journal button: `updated_section_static` when the
  diary tab flag or the journal flag is set, otherwise `old_section_static`.

Both statics are 9 × 11 with `stretch` 1, texture ids `ui_pda_m_noupdate` (the "updated" one) and
`ui_pda_m_update`: (670, 998) and (680, 998), 9 × 11 of `ui\ui_common`, as the PDA's own marks (`pda` 2.4)
[D4, S16]. They are updated, then drawn, each frame.

### 6.3 Clearing

- The diary tab flag when the diary becomes the active tab (`pda` 3.3 step 4).
- Showing the journal view (3.2) clears **every** flag: all seven tab flags and the diary's own [S6].
- Showing the news view clears the diary tab flag and the news flag [S5].
- Nothing else clears the journal, news or information flag [S15].

So the diary's marks can show "updated" only for events that arrive while the diary is the active tab:
becoming the active tab clears the flags they test (`pda` 3.3 the diary tab flag; the journal view all
flags; the news view the diary tab and news flags). Such an event (a news item, a journal or an info
article) lights both marks through the diary tab flag. Showing the news view then puts out the news mark,
and the journal mark too unless a journal article arrived (journal flag); showing the journal view puts out
both.

## 7. Input

The diary takes no keys of its own (believed: none of its parts reads a key; the filter has no
accelerators, `controls` 5). Mouse input reaches its controls: the filter (3.1), the journal list's rows and
scroll bar (`controls` 10, 11), the scroll views' bars and wheel (`controls` 11). Hints of the filter buttons
as `controls` 6.

## 8. Unestablished and believed

- Believed: an article's `texture` child gives it a picture (4.4).
- The type, and so the journal membership, of an article whose `article_type` is not one of the four values
  (the six with `1`) (4.1).
- An empty article group; equal translated group parts (4.2).
- What a news item with an empty texture name shows (5.2).
- Believed: the line gap of the news texts is 0 (5.2); an article picture smaller than 65 is stretched to 65
  and a picture-less article's 5 × 5 `image` draws nothing (4.4); the news view's update runs once per frame
  (5.1); the diary takes no keys (7); re-reading `news.xml` and `encyclopedia_item.xml` for each item has no
  effect (1).
- Not measured: everything (static only).

## Provenance

- Date: 2026-12-02. Game: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), owned by the user;
  data from `gamedata.db0`–`gamedata.dbd` resolved by archive precedence with the project's archive tool
  (`checks/pda-window/extract.py`).
- Data examined: `config\ui\events_new.xml`, `news.xml`, `encyclopedia_item.xml`, `ui_common.xml`, the
  string tables of `config\localization.ltx`, `config\system.ltx` `[encyclopedia]` and its 8 article files
  with their includes.
- Binary analysis: static analysis with Ghidra (headless; disassembly and decompilation) of the shipped
  `bin\xrGame.dll`: the diary's construction, showing and hiding, its filter and list notifications, its
  drawing of the marks; the journal's building and the shared tree-branch routine with the tree rows' read
  state; the article window and the article's loading; the news view, its items and its update; the
  receiving of articles and news and the routine that sets the new-content flags (decoded from its bytes);
  a byte scan of every reference to the flag word and of every call to that routine.
- Execution: none.
- Checks: `checks/pda-diary/c_data.py`, `c_static.py` (run with `python3 -I`; `run_all.py` runs them), with
  `ghidra.py` and `gh.py` re-creating the Ghidra dumps they read, and `../pda-window/ghidra.py` the full
  decompilation.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The numeric article type values, as stored in the known-articles entries (`sav` chunk 9 part 4) and tested when the journal is built (4.1), are not stated: `encyclopedia` 0, `journal` 1, `task` 2, `info` 3; only type 1 enters the journal.
- What a reset of the in-game interface (the reset that sets the contacts tab's reload mark, `pda-contacts` 4.1) does to the diary is not stated: the diary has no reset of its own, so its current view, filter selection, journal tree, news view and flags are unchanged by it.
