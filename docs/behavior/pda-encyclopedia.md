# PDA encyclopedia tab

Functional specification of the encyclopedia tab of the PDA (tab 6, «Справка») of S.T.A.L.K.E.R.: Shadow of
Chernobyl (Russian edition): its layout, the index tree of the player's known encyclopedia articles grouped by
their `group`, the unread marks of the index, the article view (title line, article header, picture and text)
and the article item templates `events_wnd` and `encyclopedia_wnd` of `encyclopedia_item.xml`, which the tasks
and diary tabs use too.

It is PD-10 of `docs/behavior/pda-scope.md` (cited as `scope`) and builds on, without repeating:

- `docs/formats/ui-layout.md` (`layout`): rectangles relative to the parent (4.1), drawing order (4.3), statics
  and picture geometry (5), text (7), scroll views (9.1);
- `docs/formats/text-and-fonts.md` (`text`): the string table (1.4: a missing key shows the key itself),
  multi-line text and its height (4.3);
- `docs/behavior/pda-window.md` (`window`): the window, the tab bar, selecting tab 6, the new-content marks
  (2.4), the information portion `ui_pda_encyclopedia` (8), the window's lifetime (1);
- `docs/behavior/pda-controls.md` (`controls`): frame windows (2), frame lines and their titles (3), the
  animated corner picture (7), which element is attached to which window in this tab (8), the tree fonts (9),
  the list window and its tree rows (10: rows, the `+`/`-` sign, a click opening or closing a group or marking
  an article row read, the row colours, the highlight), scroll views and the `pda` scroll bar (11);
- `docs/formats/sav.md` (`sav`): the saved known-article list (9, part 4: time, id, read flag, type).

The articles themselves (the files of `[encyclopedia]`, the `article` element, how an article becomes known to
the player, its picture's source) are PD-9 (`scope` 4, `encyclopedia-articles`, not yet approved); this
specification uses only the fields it names in 3.1 and 5.4 and cites PD-9 for them.

Conventions:

- Coordinates are units of the 1024 × 768 UI space (`layout` 3). "The tab" is the encyclopedia tab's window;
  "the index" is its list window `idx_list`; "the view" is its scroll view `info_list`. Text files are
  Windows-1251; layout files are in `config\ui\`.
- "T(*k*)" is the text of the string-table key *k* (`text` 1.4: the key itself when the table has none).
- A **row** is a row of the index (`controls` 10): a **group row** or an **article row**. A row's **depth**
  is a number the program keeps with it (3.3).
- The player's **known-article list** is the list of the player's known articles, each entry holding time,
  id, read flag and type (`sav` 9 part 4; PD-9). An entry's **type** is 0 for `encyclopedia`, 1 `journal`,
  2 `task`, 3 `info` (the article's `article_type`, default `encyclopedia`, letter case ignored) (c2 B4).
- Every statement carries its check, a script in `checks/pda-encyclopedia/` of the dirty workspace: `c1` =
  `c1_data.py` (game data), `c2` = `c2_binary.py` (static analysis of `bin\xrGame.dll`), `c3` =
  `c3_examples.py` (the worked examples, computed from the data with the rules), followed by the label.
  **Believed** marks an inference with its reason; **unestablished** what could not be settled.

## 1. Files and lifetime

- The tab is built once, with the PDA window (`window` 1), from `encyclopedia.xml`; a missing file is an error
  report ("xml file not found") (c2 B1). At that time its index is empty, its own article list is empty and
  its count of examined known-list entries is 0 (c2 B1, 3.1).
- `encyclopedia_item.xml` is read again each time an article item is built (5.1); a missing file is an error
  report (c2 B12).
- What an error report does is `layout` 1's.

## 2. Layout

The tab window is `main_wnd` (110, 90) 761 × 455 (absolute top-left (113, 110), `window` 2.1) (c1 D1). The
elements, their parents (`controls` 8) and absolute top-lefts (c1 D1, c3 X6):

| Element | Rectangle (relative) | Parent | Absolute | Content |
|---|---|---|---|---|
| `right_frame_window` | (0, 0) 298 × 475 | tab | (113, 110) | frame `ui_pda_frame_sub` (`controls` 2) — the left one on screen |
| `right_frame_line` | (8, 16) 284 × 27 | `right_frame_window` | (121, 126) | frame line `ui_string_02`; title (15, 1) 270 × 27 at (136, 127): T(`Encyclopedia`) = «Справка», `letterica25` (225, 225, 250) |
| `a_static` | (250, −3) 32 × 32 | `right_frame_line` | (371, 123) | animated `ui\ui_pda_anims_04` (`controls` 7) |
| `idx_list` | (35, 55) 258 × 415 | `right_frame_window` | (148, 165) | the index (section 3); `item_height` 20, profile `pda`, `font` `letterica16` |
| `right_auto_static` × 3 | (8, 52) 4 × 420; (269, 52) 4 × 420; (8, 48) 262 × 2 | `right_frame_window` | | lines (`controls` 1) |
| `left_frame_window` | (313, 0) 448 × 475 | tab | (426, 110) | frame `ui_pda_frame_sub` — the right one on screen |
| `left_frame_line` | (8, 17) 434 × 21 | `left_frame_window` | (434, 127) | frame line `ui_string_03`; title (10, 1) 435 × 18 at (444, 128): the **title line** (4), `letterica16` white, single line, no text in the file |
| `article_header_static` | (22, 48) 298 × 22 | `left_frame_window` | (448, 158) | the **article header** (4): `letterica25` (225, 225, 250), single line, no text in the file, no picture |
| `info_list` | (20, 41) 422 × 428 | `left_frame_window` | (446, 151) | the view (section 5): `right_ident` 5, `top_indent` 47, profile `pda` |
| `left_auto_static` × 3 | (8, 41) 4 × 430; (416, 41) 4 × 430; (14, 40) 405 × 2 | `left_frame_window` | | lines |

- The element order of the file and of the set-up is that of the table read top to bottom by `controls` 8;
  frames carry `a="80"`, which has no effect (`controls` 2) (c1 D1, c2 B1).
- `tree_root_font` (`letterica18`, (225, 225, 250)) and `tree_item_font` (`letterica16`, white) are read as
  fonts; both must name a font (`controls` 9) (c1 D1, c2 B5). Their text `Encyclopedia` is not read.
- Not read: `mask_frame_window` (`controls` 8), the view's `item_height` 15 (a scroll view does not read it,
  `controls` 11, `layout` 9.1) (c1 D1).
- The frames are 475 high in a tab window 455 high; nothing clips them (`layout` 4.3).
- The set-up also gives the title line's static two values (1 and 20) that no routine of that static was found
  to read; their effect is **unestablished** (believed none) (c2 B1).

## 3. The index

### 3.1 Which articles, and when

- The index shows the known-list entries of **type 0 (encyclopedia)** (c2 B3). With the shipped data these
  are the articles without `article_type` (166) or with `encyclopedia` (21): 187 of the 429 articles, in 17
  groups (c1 D3). The 6 articles with the value `1` get no type from it (a log message is written, c2 B4); the
  type such an article ends up with is PD-9's (**unestablished** here).
- **When the index is brought up to date.** Showing the tab (it becoming the active tab, `window` 3.3) marks
  the index **stale**; so does a reset of the in-game interface (when that occurs is not traced here). Hiding
  the tab does not (c2 B3). At the tab's next update while it is stale (an element is updated only while
  shown, `controls` 7), the tab (c2 B3):
  1. takes the known-list entries from its examined count onwards, in list order; for each entry of type 0 it
     adds the article (3.2) with the entry's read flag; entries of other types are skipped;
  2. sets the examined count to the known list's length and clears the stale mark;
  3. then updates its children as any window does.
- So an article that becomes known while the tab is shown appears only after the tab is shown again (switching
  to another tab and back). Opening the PDA window on an already active tab 6 (possible only through a
  tutorial's `pda_encyclopedia`, `window` 7) does not mark it stale: the window's opening resets only its
  direct children, and the tab is a child of the background (`window` 2.2) (c2 B3).
- **Adding an article** (c2 B5): if the tab's own article list already holds its id, nothing happens (its row
  keeps its read state). Otherwise the article is loaded by id (PD-9) and appended to the tab's article list;
  its **article index** is its position there (0 for the first). Its row is then built (3.2).
- The tab's article list and the index live as long as the tab (section 1): nothing removes rows.

### 3.2 Group path and rows

The article's `group` is split at each `/` into **levels**; each level's text is T(level) (c2 B6). An empty
`group` is an error report; every shipped encyclopedia article has a group of one or two levels
(c1 D3). Then (c2 B6):

1. **Top level.** The rows of the index are examined in list order. Each examined row is first **closed**
   (if it is an open group: its open sub-groups are closed first and its children's rows removed,
   `controls` 10) (c2 B7); then its caption without its first character (the sign) is compared, exactly,
   with T(first level).
2. **On a match**, each further level is looked for under the matching row: a level is found among a row's
   children by comparing T(level) with each child's caption with its leading run of spaces, `+` and `-`
   removed; a child that is a group is searched through (depth first) before the next child, so a match deeper
   down counts (c2 B6). If every level is found, the examination **goes on** through the remaining top-level
   rows (closing each); if a level is missing, a group row is created for it and for each level after it, each
   the child of the one before, under the last found row, and the examination **stops** there.
3. **No match** in any row: a new group row for the first level is appended at the **end** of the index's
   rows, with group rows for the further levels below it, each the child of the one before.
4. **The article row** is created with the caption T(`name`) and the article index, and is added as the
   **last child** of the deepest group of the path; then it is given the read flag (3.4).

- So a new article closes every top-level group row up to the one its path starts in, and all of them when
  the whole path already existed or the first level is new (c3 X4). Rows of open groups after the matching
  one stay as they are when a level had to be created.
- A group row's font is `tree_root_font`'s font, an article row's `tree_item_font`'s (c2 B5, B6). The index's
  own `font` element is not used for rows.
- Top-level group rows appear in the order their first article was added; within a group, children appear in
  the order they were added (sub-groups when first needed, article rows in arrival order) (c2 B6, B7).
- Comparisons use the texts, not the keys: two levels with the same text are one group. In the shipped data
  the first-level texts are distinct, no level or article name text begins with a space, `+` or `-`, and no
  article name text equals a second-level text, so the depth-first search finds only the intended groups
  (c1 D3).

### 3.3 Captions

- A row keeps a **depth**. A row added as the child of another gets depth (its own, 0) + (the parent's depth)
  + 1 (c2 B7).
- **Setting a row's caption** makes its leading run of spaces, `+` and `-` exactly *depth* characters long:
  spaces are added at the front, or characters removed from the front (c2 B7). Every caption is set this way,
  and set again when the row is added as a child.
- **Making a row a group** (done right after its caption is set): if the caption does not begin with a space,
  the depth grows by 1 and a space is put in front; then the character just before the first non-space becomes
  `+` (c2 B7). Opening and closing a group turn the first `+` or `-` of its caption into `-` (open) or `+`
  (closed) (`controls` 10) (c2 B7).
- Resulting captions (c3 X1–X3):

  | Row | Depth | Caption (closed) |
  |---|---|---|
  | first-level group | 1 | `+` + text |
  | second-level group | 2 | one space, `+`, text |
  | article row under a first-level group | 2 | two spaces, text |
  | article row under a second-level group | 3 | three spaces, text |

### 3.4 Unread marks (row colours)

- Every row has an **unread colour**, opaque (0, 255, 0) (green), and a **read colour**: an article row
  `tree_item_font`'s colour (255, 255, 255), a group row `tree_root_font`'s colour (225, 225, 250) (c2 B6, B8;
  c1 D1). Its caption is drawn in the one matching its read state (`controls` 10).
- An article row's read state is the read flag it was given (the known-list entry's flag when it was added, or
  read after a click, 4). Setting it re-evaluates every group above it, upwards: a group is read when none of
  its children (article rows and sub-groups) is unread, otherwise unread (c2 B8).
- The index's read states are not refreshed from the known list later: an entry marked read elsewhere (another
  tab) does not change a row already built (c2 B5, believed from 3.1: nothing else sets a row's flag).
- The encyclopedia tab never gets a new-content mark in the tab bar: no event sets tab 6's flag (`window` 2.4).

## 4. Clicking a row

A left click on a row (`controls` 10 for what counts as a click) reaches the tab first: the index reports the
clicked row to the tab (list item clicked, 32) and only then passes the click to its rows, so the tab sees the
row in its state before the click (c2 B9). Other messages are passed on as by any window (c2 B10).

- **Article row** (c2 B10, B11): with *a* the article of the row's article index,
  1. the title line's text becomes `# /` + T(*a*'s `group`) + `/` + T(*a*'s `name`): `#`, a space, `/`, the
     text of the whole group key (a two-level key such as `Weapons1/Ammo` has no string, so the key itself is
     shown), `/`, the name's text (c3 X3);
  2. the view shows *a* (section 5);
  3. if the row is **unread**, the read flag of the **first** known-list entry of type 0 with *a*'s id is set
     (this is the flag that is saved, `sav` 9 part 4);
  4. the article header's text becomes T(*a*'s `name`);
  5. then the row itself handles the click: it becomes read (3.4).
- **Group row** (c2 B10): with *a* the article of the article index of the group's **first child row** (a
  group row's own article index is 0, so a group whose first child is a sub-group uses the tab's first added
  article) (c2 B9),
  1. the title line's text becomes `# /` + T(*a*'s `group`);
  2. the article header's text becomes T(*a*'s `group`);
  3. the view is emptied (section 5);
  4. then the group opens if closed, closes if open (`controls` 10).
- The texts are drawn single-line (`complex_mode` 0, left, top; `layout` 7.3) and not clipped; a long title or
  header runs past its element (c1 D1).
- Nothing else sets these texts: they are empty until the first click and keep their last values while the tab
  is hidden and shown again; the view keeps its article too (c2 B2, B10).
- Example (c3 X1–X3): known list, in order, `weapons1_ammo_ammo-9x18-fmj` (unread), `weapons1_wpn-pm`
  (unread), `about_enciclopedia` (read). The index shows `+Оружие` (green) and `+Об энциклопедии`
  ((225, 225, 250)). Clicking `Оружие` sets the title `# /Weapons1/Ammo` and the header `Weapons1/Ammo` (its
  first child is the group `Боеприпасы`, so article 0, the ammo, is used) and opens it: `-Оружие`,
  ` +Боеприпасы`, `  ПМм`. Opening `Боеприпасы` adds `   Патроны 9х18 мм`; clicking that row sets the title
  `# /Weapons1/Ammo/Патроны 9х18 мм` and the header `Патроны 9х18 мм`, shows the article, marks it read
  (white) and `Боеприпасы` read; `Оружие` stays green because `ПМм` is unread.

## 5. The article view and the article item

### 5.1 Showing an article

Showing an article in the view, or emptying it (c2 B11):

1. the view is scrolled to its start (its scroll position becomes its minimum) and all its items are removed
   (`controls` 11);
2. for an article (never for a group), one **article item** is built from the template
   `encyclopedia_wnd:objective_item` of `encyclopedia_item.xml` (5.2), filled with the article (5.3) and added
   to the view.

The view lays the item out as `layout` 9.1 states: at (`right_ident`, `top_indent`) = (5, 47) in the view, i.e.
absolute (451, 198), and scrolls it with the `pda` scroll bar when it is taller than the view less its top
indent (`controls` 11) (c1 D1, c3 X6).

### 5.2 The templates

`encyclopedia_item.xml` has two templates (c1 D2):

| Template | Item | `image` | `text_cont` |
|---|---|---|---|
| `encyclopedia_wnd:objective_item` | (0, 0) 390 × 10 | (170, 0) 5 × 5, `stretch` 1, no texture | (0, 90) 390 × 10, `complex_mode` 1, `letterica18` white |
| `events_wnd:objective_item` | (0, 0) 365 × 10 | (170, 32) 5 × 5, `stretch` 1, no texture | (0, 90) 365 × 10, `complex_mode` 1, `letterica18` white |

- The item is read as a window from the template element; its `image` and `text_cont` are read as statics
  (`layout` 5) and attached to the item in that order (c2 B12).
- Users (c2 B12): `encyclopedia_wnd` by this tab and by the diary tab's journal (PD-12); `events_wnd` by the
  tasks tab for the articles of type `task` (PD-7). The item behaves the same in all of them (5.3); when each
  tab builds one is that tab's specification.

### 5.3 Filling the item

With *a* the article (c2 B12, B13):

1. **Picture.** If *a* has a picture (5.4): the `image` static gets *a*'s picture texture and texture rectangle
   and the size of *a*'s **picture box** (5.4); its x becomes (item width − box width) / 2, or 0 if that is
   negative; its y stays the template's (0 or 32). The texture offset stays 0. With `stretch` 1 the picture is
   drawn at the box size (`layout` 5.3), so a rectangle smaller than 65 on a side is stretched to the box. If
   *a* has no picture the `image` keeps its template rectangle and has no texture, so nothing is drawn.
2. **Text.** The `text_cont` text becomes T(*a*'s `text`), laid out multi-line (`text` 4.3) at the
   `text_cont`'s width (390 or 365); its height becomes the text's height.
3. **Positions.** The `text_cont` is moved to y = image y + image height (x stays 0); the item's height becomes
   text height + image height + image y.

Examples (c3 X5): no picture: the text starts at y 5 (`encyclopedia_wnd`) or 37 (`events_wnd`). Picture box
65 × 65: image at (162.5, 0), text at y 65. Box 100 × 65: image at (145, 0). Box 165 × 108: image at
(112.5, 0), text at y 108.

### 5.4 The picture box

The picture and its box come from the article (PD-9's to specify); as the view uses them (c2 B13):

- **Source.** If the article has an `ltx` value, the picture is the inventory icon texture `ui\ui_icon_equipment`
  with the rectangle (`inv_grid_x` × 50, `inv_grid_y` × 50, `inv_grid_width` × 50, `inv_grid_height` × 50) of
  that section of the game's settings; otherwise its `texture` child, if any, read as a static's texture
  (`layout` 5.2). Either makes the article "have a picture" (c2 B13).
- **Box.** Each side of the texture rectangle smaller than 65 is widened to 65; the box is the result (c2 B13).
- Shipped encyclopedia articles: 95 pictures by `ltx`, 60 by `texture`, 32 none (c1 D4). Examples:
  `ammo_9x18_fmj` (1 × 1 cells) → rectangle (550, 600) 50 × 50 → box 65 × 65; `ammo_11.43x23_fmj` (2 × 1) →
  100 × 50 → box 100 × 65; `mutant_flesh_general` (`ui_npc_monster_flesh`, 165 × 108) → box 165 × 108 (c1 D4,
  c3 X5).

## 6. Input, sounds, saving

- **Input.** The tab handles no keys and no mouse input of its own: apart from its set-up it differs from a
  plain window only in its update (3.1), its handling of the index's report (section 4), its showing (3.1) and
  its reset (3.1) (c2 B2). Its controls behave as `controls` states (the index's rows, scrolling of the index
  and the view, the scroll bars).
- **Sounds.** None (neither file names one, `scope` 1.1).
- **Information portion.** Selecting the tab gives `ui_pda_encyclopedia` (`window` 8); the tab gives none.
- **Saving.** Only the known-list read flag set in 4 is part of the game's state (`sav` 9 part 4). The index,
  its open groups and the shown article are not saved; they are rebuilt from the known list when the tab is
  next shown after the level's interface is built (believed: the tab lives as long as that interface,
  `window` 1, and keeps nothing else).

## 7. Unestablished and believed

- Static only: nothing here was measured in a running game.
- The effect of the two values the set-up gives the title line's static (2) (believed none).
- When the in-game interface's reset runs (3.1); its only effect here is marking the index stale.
- The type of an article whose `article_type` is not one of the four names (3.1; PD-9).
- How the index scrolls and how many rows it shows (`controls` 10 leaves list scrolling unestablished).
- Believed: rows are never refreshed from later changes of the known list's read flags (3.4); nothing is saved
  beyond the read flag (6).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binary `bin\xrGame.dll`.
- Data examined: the winning copies of `config\` (as extracted by `checks/pda-controls/extract.py` with the
  project's archive tool): `config\ui\encyclopedia.xml`, `encyclopedia_item.xml`, `ui_npc_monster.xml`, the
  eight article files of `[encyclopedia]` in `config\system.ltx`, the string tables of
  `config\localization.ltx`, the item sections of `config\system.ltx` with its includes.
- Analysis: static analysis of `bin\xrGame.dll` with Ghidra 12.2 (headless; decompilation and instruction
  listings of the whole binary): the tab's construction, set-up, update, showing, reset and message handling;
  the article item's set-up and filling; the index rows' building, captions, depth, opening and closing,
  read states and colours; the list window's click reporting; the scroll view's scroll-to-start; the article
  loader's type and picture handling; the known-list entry; the PDA window's and in-game interface's resets.
  Reading of constants from the binary. No debugging or execution.
- Checks: `checks/pda-encyclopedia/c1_data.py`, `c2_binary.py`, `c3_examples.py`, run with `python3 -I` from
  that directory (`run_all.py` runs them); they use the extraction and helpers of `checks/pda-controls/` and
  the Ghidra outputs of the `pdactl` project; all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Section 2 omits that the set-up enables the index's scroll bar to be shown or hidden (a list's scroll bar ignores showing otherwise) and applies the list's rule for showing it once, while the index is empty; how that rule decides is not stated here or in `controls` 10.
- Not stated: the examined count (3.1) is never lowered when entries leave the known list (`article_disable`, `info-portions` 3.4), so after a removal the next additions are not examined until the list is longer than the count, and then only the entries from the count's position on are; the rows of removed articles stay, and clicking one marks no known-list entry read.
