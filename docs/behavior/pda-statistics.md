# PDA statistics tab

Functional specification of the statistics tab of the PDA (tab 5, «Данные») of S.T.A.L.K.E.R.: Shadow of Chernobyl
(Russian edition), single-player game: the window read from `actor_statistic.xml`, the player's panel and name, the
master list of `master_part` rows with their values (including the `foo` row), selecting a row, the detail list built
for the selected row from the captions of `stable_statistic_caption`, the communities list, how the shown numbers are
computed from the player's statistics records, and the boundary with the `scores` action. It is PD-17 of
`docs/behavior/pda-scope.md` (cited as `scope`); the scope's "Gaps found in review" apply. What the program counts and
when (the content of the statistics records) is PD-16's (`actor-statistics`); this specification says only how the tab
reads and shows those records.

It builds on these approved specifications without repeating them:

- `docs/formats/ui-layout.md` (cited as `layout`): layout files, window attributes, statics and their text (7), the
  scroll list (9.1), a missing required element (1.4);
- `docs/formats/text-and-fonts.md` (cited as `text`): string tables and the lookup (1.4: a missing id gives the id
  itself), fonts, simple and complex text (4.2, 4.3);
- `docs/behavior/pda-window.md` (cited as `window`): the window, the tab switch (3.3), opening (4), tutorials (7);
- `docs/behavior/pda-controls.md` (cited as `controls`): frame windows and lines, the animated picture, scroll views
  with the `pda` profile, which window each generic element of `actor_statistic.xml` is attached to (8), the elements
  not read (12);
- `docs/behavior/character-ratings.md` (cited as `ratings`): the character panel (3), the statistics tab's reputation
  and community-relation conversions (4);
- `docs/behavior/character-identity.md` (cited as `identity`): the online character's name (5);
- `docs/behavior/options-screens.md` (cited as `options`): the scroll view's wheel, dragging and scroll bar (4.7, 4.8);
- `docs/behavior/save-load-screens.md` (cited as `saveload`): the cursor-over flag and the double click (3.1, 3.2);
- `docs/formats/sav.md` (cited as `sav`): the statistics record (9.10), saved per object as part 9 of section 9.

Conventions:

- Coordinates are units of the 1024 × 768 UI space (`layout` 3), relative to the parent window unless called
  absolute. Layout files are in `config\ui\`, string tables in `config\text\rus\`. "The player" is the player
  character.
- The **text of** an id is its string-table lookup (`text` 1.4). **Set through the string table** means the text
  shown is the text of the value given; **set as is** means the value is shown unchanged.
- A **section** is one statistics record of the player (`sav` 9.10): a section id and a list of **details**. A detail
  has a **key**, two integers, called here the **count** (the first in `sav` 9.10) and the **points** (the second), and
  a **detail text** (the last string, possibly empty). The names count and points are believed from how the tab uses
  the numbers (it shows the first as `x<count>` and sums count × points); what they count is PD-16's.
- **Fatal** and **failed check** are as in `ratings` (a failed check whose consequence is not stated is believed fatal).
- Each statement is **static** (static analysis of `bin\xrGame.dll`), **measured** (game data), **believed** (with the
  reason) or **unestablished**. Nothing here was measured in a running game.

**Checks.** Every statement carries a tag: `S-n` (static) or `D-n` (data), all in one script in the dirty workspace,
`checks/pda-statistics/run_all.py` (`python3 -I run_all.py`), with `extract.py` (the data files, winning copies of
the 14 archives), `gh.py` and `evidence.py` (read-only headless static-analysis evidence) beside it. All checks pass
(45 PASS lines, 0 failures).

## 1. Names covered

The scope's PD-17 row has 18 names. `xrGame.dll` names `actor_statistic.xml`, `actor_stats_wnd`, `unknown_community`,
`character_info`, `detail_list`, `master_list`, `master_part`, `detail_part_def`, `text_0` … `text_3` and
`article_header_static`; it does not name `detail_part_5` or `_relation_communities_list` (it names `detail_part_%s`
and `relation_communities_list`), nor the element `r` as a separate string [S-2].
**Disputed in review:** the check finds only names of four or more characters, so it says nothing about `r`; the
one-character string `r` does occur in `xrGame.dll` as a terminated string, and whether the program reads the `r`
children through it is not established here (`ratings` 4 states that they are read).

| Names | Where |
|---|---|
| `actor_statistic.xml` (and `file:`), `main_wnd` of it | section 2 |
| `actor_stats_wnd`, `master_part`, `master_list`, `text_1`, `text_2` | section 4 |
| `detail_list`, `detail_part_def`, `detail_part_5`, `text_0` … `text_3` | section 6, 9 |
| `character_info` | section 3 |
| `_relation_communities_list`, `r`, `unknown_community` | section 8 (`ratings` 4) |
| `article_header_static` | not read (`controls` 12) |
| `foo` | section 9 |

## 2. Files and layout

- **File.** `config\ui\actor_statistic.xml`, read when the PDA window is built (`window` 1) and read again, in full,
  each time the master list or a detail list is built (sections 4 and 6). No other part of the program opens it
  [S-3, S-6, S-8]. There is no `_16` variant (`scope` 1.1).
- **Construction** [S-4, S-4b]: `main_wnd` gives the tab window's rectangle ((110, 90), 761 × 455; absolute (113, 110)
  per `window` 2.1); then, in this order, `chicon_frame_window` → tab, `chicon_frame_line` → `chicon_frame_window`,
  `a_static` → `chicon_frame_line`, `info_frame_window` → tab, `info_frame_line` → `info_frame_window`, `detail_list`
  (scroll view) → `info_frame_window`, `master_list` (scroll view) → `chicon_frame_window`, `character_info` (window) →
  `chicon_frame_window`, the **player panel** (section 3) → `character_info`, the `right_auto_static` group →
  `chicon_frame_window`, the `left_auto_static` group → `info_frame_window`. This is `controls` 8; the attachment order
  is the drawing order (`layout` 4.3).
- **Elements in this edition** [D-4, D-5, D-5b]:

| Element | Rectangle (relative) | Parent | Notes |
|---|---|---|---|
| `chicon_frame_window` | (0, 0) 298 × 475 | tab | the left half on screen |
| `chicon_frame_line` | (8, 16) 284 × 27 | `chicon_frame_window` | title at (15, 1) 250 × 27, `letterica25`, (225, 225, 250), no text in the file |
| `character_info` | (26, 58) 236 × 120 | `chicon_frame_window` | holds the player panel |
| `master_list` | (15, 200) 280 × 262 | `chicon_frame_window` | `can_select` 1, `always_show_scroll` 0, profile `pda` |
| `info_frame_window` | (313, 0) 448 × 475 | tab | the right half on screen |
| `info_frame_line` | (8, 17) 434 × 21 | `info_frame_window` | title at (10, 1) 435 × 18, `letterica16`, text `st_pda_detail_info` «Детальная информация» |
| `detail_list` | (20, 80) 423 × 380 | `info_frame_window` | `always_show_scroll` 0, profile `pda`, not selectable |

  Absolute: `master_list` (128, 310), `character_info` (139, 168), `detail_list` (446, 190).
- Not read: `list`, `article_header_static` («Статистика игрока»), `mask_frame_window` (`controls` 12), and
  `_relation_communities_list` (section 8).
- Both lists are scroll views (`controls` 11; `options` 4.7, 4.8): rows are placed one below the other as `layout`
  9.1 states, here with all indents and intervals 0, so row *j* is at x 0, y = the sum of the heights of the rows
  before it; the scroll bar shows only when the rows are taller than the list.

## 3. Filling the tab

### 3.1 When

The tab is filled **each time its window is shown**, and only then [S-5]: that is each time the tab becomes the active
tab (`window` 3.3: by its tab button, or by the tutorial value `pda_statistics`, `window` 7). Opening the PDA window
does not show its tabs again [S-5c], so when the window is opened while this tab is already active (possible only
through a tutorial item, as the three actions of `window` 4.1 switch to tabs 0, 1 or 3 first), the tab shows what it
showed when it last became active. Hiding the tab changes nothing in it. Nothing refreshes the lists while the tab is
shown, except selecting a row (section 5).

Filling does, in order [S-5]:

1. fills the player panel with the player's object id (3.2);
2. sets the title of `chicon_frame_line` to the player's name (3.3);
3. builds the master list (section 4), which ends by selecting a row and so builds its detail list (section 6).

### 3.2 The player panel

A character panel (`ratings` 3) read from `pda_dialog_character.xml`, sized to `character_info` (236 × 120) [S-4]. In
this edition it has `icon_static` (0, 0) 165 × 108 and, at x 165, `rank_caption` «ранг» (y 0) with `rank_static`
(y 15), `community_caption` «группа» (y 44) with `community_static` (y 59), `reputation_caption` «репутация» (y 90)
with `reputation_static` (y 104); no name or relation field. The `_16` variant has the same elements [D-9]. Filled
with the player's id, it shows the player's rank, community and reputation and picture as `ratings` 3.2 states for any
record (the player's simulation object's Trader-like block); `ratings` 3.3 (updates) applies, with nothing to do for
the relation (the layout has none).

### 3.3 The name title

The title of `chicon_frame_line` gets the player's **name**, set as is (no string-table lookup) [S-5]. The name is the
one the player character took from its simulation object's character name when it came online (`identity` 5, which
applies to the player as to any character with a Trader-like block: the same code copies it) [S-5b]. It is set again at
each filling, so a change of that name shows at the next filling (believed: nothing else sets the title).

## 4. The master list

### 4.1 Building

When the master list is built [S-6, S-6b, S-6e]:

1. the list is emptied (its rows are removed) and its scroll position set to its start;
2. for each `master_part` child of `actor_stats_wnd`, in document order, a **header row** is made from it and
   appended at the end of the list:
   - the row's window attributes (`x`, `y`, `width`, `height`) are the `master_part`'s;
   - `text_1` (the **caption**) and `text_2` (the **value**) are read as statics (`layout` 5, 7) and attached to the
     row; both are required: a missing one fails a check (`XML node not found`, `layout` 1.4) [S-8h];
   - the `auto_static` children of its `auto` child are read as statics, attached to the row and named
     `auto_static_<n>` (*n* from 0) [S-6b, S-8h] (this settles, for the statistics rows, the question `controls` 1
     leaves open);
   - the row's **id** is the `id` attribute;
   - the row keeps the **alpha** of its caption's text colour as read (`layout` 2), its **normal alpha**;
   - the row is not selected.
3. the value is set [S-6c]:
   - id `foo`: nothing (the value keeps the layout's text, if any);
   - id `reputation`: `ratings` 4 (reputation part);
   - any other id: the **points of the id** (section 7) as a decimal number (`%d`), or empty when they are −1, set
     through the string table (no string id of this edition is a number, so the number shows as written [D-7]).
4. the list then **selects its second row** (the row after the first) [S-6d]: every row is told whether it is the
   selected one (section 5). With the shipped file this is `stalkerkills`. With fewer than two rows, what is selected
   is **unestablished** (believed none: the list's end has no row).

### 4.2 Rows in this edition (measured)

The shipped `actor_stats_wnd` has five `master_part`s, in this order (two more, `reputation` and `artefacts`, are
inside comments and so not read) [D-1, D-2, D-2b]:

| Row | id | Size | Caption (`text_1`) | Value (`text_2`) | `auto` |
|---|---|---|---|---|---|
| 0 | `foo` | 250 × 55 | (0, 20) 200 × 20, `letterica25`, (230, 230, 200), alpha 230: `st_pda_statistic_score` «Статистика» | (0, 0) 0 × 0, nothing | none |
| 1 | `stalkerkills` | 250 × 25 | (0, 0) 200 × 20, `letterica18`, (170, 170, 170), alpha 160, highlight: `st_pda_stalker_kills` «Убийство сталкеров» | (210, 0) 25 × 20, right-aligned, `letterica18`, alpha 200 | a line `ui\ui_pda_horizontal_line` at (0, 20) 250 × 3 |
| 2 | `monsterkills` | 250 × 25 | as row 1: `st_pda_monster_kills` «Убийство мутантов» | as row 1 | as row 1 |
| 3 | `quests` | 250 × 25 | as row 1: `st_pda_quest_complete` «Выполненные квесты» | as row 1 | as row 1 |
| 4 | `total` | 250 × 45 | (0, 20) 200 × 20, `letterica18`, (180, 180, 180), alpha 230: `st_pda_total` «Всего» | (210, 20) 25 × 20, right-aligned, `letterica18`, alpha 200 | none |

Rows at y 0, 55, 80, 105, 130 of the list, 175 units in all, within its 262, so no scroll bar [D-4b]. The values'
colour is the layout's: no `r`, `g`, `b`, so each 255 (`layout` 2), alpha 200.

### 4.3 Look of a header row

- **Selected**: the caption's text colour gets alpha 255 (red, green and blue unchanged). **Not selected**: it gets
  the row's normal alpha [S-7]. So in this edition the selected counter's caption is opaque, the others at 160.
- **Highlight**: a caption with `highlight_text` non-zero is drawn, while the cursor is over the caption static and
  its text is not empty, in the highlight colour (`hA`, `hR`, `hG`, `hB`, each default 255) instead of its own colour
  [S-11, S-11b]. The three counter captions have it with (255, 255, 255, 255): they show opaque white under the
  cursor, selected or not [D-2]. The cursor-over flag is the static's own (`saveload` 3.2; believed: the flag the
  window's mouse handling keeps, which the highlight test reads).

## 5. Selecting a row

- **Mouse** [S-7b]: a left press (mouse button 337, `controls` conventions) on a header row whose id is not `total`
  selects that row in the master list. A press on `total`, or another button, does nothing. A left press counted as
  a double click (less than 250 ms after the previous left press, `saveload` 3.1) is not a left press and selects
  nothing. A press on the already selected row selects it again.
- **Selecting** a row (by a press, or by the build of 4.1 step 4) tells every row of the list, in order, whether it is
  the selected one [S-6d]: each other row gets its normal alpha (4.3); the selected row gets alpha 255 and **its
  detail list is built** (section 6) [S-7]. Selection happens only because `master_list` has `can_select` 1 (`layout`
  9.1) [D-4].
- So `foo` can be selected (by a press), `total` cannot.
- No key selects a row (believed: the tab's window adds no key handling; nothing found reads keys for it). The lists
  scroll by the wheel and dragging as scroll views (`options` 4.7).

## 6. The detail list

When a row with id *id* is selected [S-8, S-8b, S-8c, S-8d, S-8e, S-8f, S-8g]:

1. the detail list is emptied and its scroll position set to its start;
2. the **row element** is `detail_part_<id>` under `actor_stats_wnd`, or `detail_part_def` when there is no such
   element;
3. if *id* is `reputation`: the title of `info_frame_line` is set through the string table to
   `st_detail_list_for_community_relations` and the rows are the community relations of `ratings` 4, made from the row
   element; nothing more;
4. otherwise the title of `info_frame_line` is set through the string table to `st_detail_list_for_<id>`, and the
   section *id* of the player's statistics is found, or **created** empty when it does not exist (section 7);
5. for each detail of that section, in the section's order, with *n* = 0, 1, 2, … a **detail row** is made from the
   row element and appended to the list:
   - the row's window attributes are the element's; `text_0`, `text_1`, `text_2`, `text_3` are read as statics and
     attached to the row, each required (a missing one fails a check, `XML node not found`); the `auto_static`
     children of `auto` as in 4.1;
   - `text_0` = `<n>.` (the number *n* counted **from 0**, then a full stop), set as is;
   - `text_1` = the text of the detail's key, set through the string table (so the shown text is the text of the
     text of the key; in this edition no caption text is itself a string id, so this is the text of the key [D-8]);
   - `text_1` is laid out at its own width and its height becomes the height of its laid-out text (`text` 4.2, 4.3:
     in complex mode the wrapped lines);
   - when the detail text is empty: `text_2` = `x<count>` and `text_3` = `<points>` (decimal), both set through the
     string table; otherwise `text_2` = the detail text, set through the string table, and `text_3` empty;
   - the row's height becomes the greater of its own height and `text_1`'s y + `text_1`'s new height + 3; its width
     stays.

The detail list has no selection; its rows react to nothing. The title of `info_frame_line` keeps its last caption
until the next detail build (its layout text `st_pda_detail_info` shows only before the first) [D-5].

### 6.1 Detail rows in this edition (measured)

`detail_part_def` (390 × 25) [D-3]:

| Static | Rectangle | Text |
|---|---|---|
| `text_0` | (0, 0) 20 × 20 | `letterica18`, left, alpha 200 |
| `text_1` | (30, 0) 270 × 20 | `letterica18`, left, alpha 200, `complex_mode` 1 (wrapped at 270) |
| `text_2` | (290, 0) 30 × 20 | `letterica16`, right, alpha 200 |
| `text_3` | (330, 0) 60 × 20 | `letterica18`, right, alpha 200 |

with an `auto` line `ui\ui_pda_horizontal_line` at (0, 0) 390 × 3. The colours are white with alpha 200 (no `r`, `g`,
`b`). A row keeps its 25 units unless the caption's laid-out text is taller than 22.

`detail_part_5` has no `text_0`; it would be used only for a row with id `5`, which the shipped file has not; a row
element without `text_0` would fail a check (6, step 5) [D-3, S-8h].

Captions: the keys are looked up in the string tables; this edition's `stable_statistic_caption` (included through
`string_table_includes`) has 58 distinct ids, such as `bandit_novice` «бандит, новичок» and `dolg_experienced`
«"Долг", опытный» [D-8, D-11]. Which keys occur is PD-16's. A key without an entry shows as itself (`text` 1.4).

Section captions [D-6]: `st_detail_list_for_stalkerkills` «Убийство сталкеров», `st_detail_list_for_monsterkills`
«Убийство мутантов», `st_detail_list_for_quests` «Выполненные задания», `st_detail_list_for_artefacts` «Добытые
артефакты», `st_detail_list_for_community_relations` «Отношения с группировками». `st_detail_list_for_foo` has no entry,
so selecting `foo` shows the caption `st_detail_list_for_foo` itself. `total` is never selected.

## 7. Points and the total

The values of section 4 come from the player's statistics (the sections kept for the player's object id in the
simulation's statistics registry, the one saved as `sav` section 9 part 9; believed the player's: the lookup goes
through the player character) [S-9, S-9b, S-9c, S-9d]:

- **Points of an id** other than `total`: the section *id* is found, or created empty and appended to the player's
  sections; its points are the sum, over its details, of count × points; but **−1** when any of its details has a
  non-empty detail text. A section without details has 0 [S-9, S-9b].
- **Points of `total`**: the sum over **all** the player's sections, in their order, of each section's sum of count ×
  points, where a section is **left out** when any of its details has a non-empty detail text, or when its sum is
  exactly −1. The result is −1 (shown empty) when no section is counted at all (the player has no sections, or all
  are left out); a section without details is counted (as 0) [S-9]. No section is created for `total`.
- Integer arithmetic of 32-bit signed numbers (believed: the program's integer type; overflow is not checked).

Consequences:

- Building the master list creates the sections `stalkerkills`, `monsterkills` and `quests` (in this order, before
  `total` is computed) if the player has none of that id, and selecting `foo` creates a section `foo`; these empty
  sections are part of the player's statistics from then on, and so are saved (`sav` 9.10) and counted (as 0) in
  `total` (believed: the registry they are added to is the saved one) [S-9b, S-9d].
- `total` also counts sections that have no row in the master list (for example `artefacts`, whose row is commented
  out) [S-9].
- So in this edition `total` is never empty: the three counter sections exist when it is computed.

## 8. Reputation and the communities list

The tab's conversions for a `master_part` of id `reputation` and its detail list of community relations (read from
`relation_communities_list`, `r` children, `unknown_community` when an `r` cannot be read) are `ratings` 4. In the
shipped file the `reputation` part is inside a comment and the list is named `_relation_communities_list`, which the
program does not read; so neither is seen in this edition [D-1, S-2] (`ratings` 4). The nine `r` values of the file
(`stalker`, `monolith`, `military`, `killer`, `ecolog`, `dolg`, `freedom`, `bandit`, `zombied`) are therefore unused [D-5b].

## 9. `foo` and `detail_part_5`

- `foo` is an ordinary `master_part` id with two special cases: its value is never set (4.1), and it is the first
  row, so the build's selection (4.1 step 4) passes over it. It works as the list's heading «Статистика» (55 high,
  caption at y 20). It can still be selected by a press: its caption then turns opaque (alpha 255 from 230), the
  detail title shows `st_detail_list_for_foo`, the section `foo` is created and, being empty, no detail rows are shown
  (section 7) (believed: no part of the program or the scripts adds details to a section `foo`; PD-16).
- `detail_part_5` is not used (6.1).

## 10. What the player sees on opening the tab (this edition)

Each time the tab becomes active: the player's picture, rank, community and reputation; the player's name in the left
frame's title; the rows «Статистика», «Убийство сталкеров» *a*, «Убийство мутантов» *b*, «Выполненные квесты» *c*,
«Всего» *t* (*a*, *b*, *c* the points of the three sections, empty for −1; *t* the total); «Убийство сталкеров»
selected (opaque caption); on the right, the title «Убийство сталкеров» and one row per detail of the section
`stalkerkills` [S-6d, D-1, D-6].

## 11. Worked example

Values chosen for the example: the player has one section, `stalkerkills`, with two details, (`bandit_novice`, count 2,
points 10, no text) and (`dolg_experienced`, count 1, points 20, no text) [D-11].

- On becoming active, the master build creates `monsterkills` and `quests` (empty). Values: «Убийство сталкеров» 40
  (2 × 10 + 1 × 20), «Убийство мутантов» 0, «Выполненные квесты» 0, «Всего» 40.
- The second row, `stalkerkills`, is selected; the detail title is «Убийство сталкеров»; the rows are «0.»
  «бандит, новичок» «x2» «10» and «1.» «"Долг", опытный» «x1» «20», at y 0 and 25 of the detail list.
- A press on «Всего» changes nothing. A press on «Убийство мутантов» makes it opaque, «Убийство сталкеров» back to
  alpha 160, and the detail list empty under «Убийство мутантов».
- Had a detail of `stalkerkills` a text, the row would show that text in place of «x<count>» with an empty last
  column, the value of «Убийство сталкеров» would be empty, and that section would be left out of «Всего».

## 12. The `scores` action

The scope's gap asks which specification decides whether the statistics open on the action `scores` (default Tab,
action number 43). In the single-player game the in-game interface's key handling acts on `scores` by showing the
HUD's `main_task` static (believed from its name: the active task; `hud-scope`), and nothing there switches the PDA to this tab or opens it
[S-12]; the statistics layout is read only by this tab (2) [S-3]. So the statistics tab does not open on `scores`;
what `scores` shows is the HUD's specification's.

## 13. Unknown cases

| Case | Result |
|---|---|
| A `master_part` or detail row element without `text_1` / `text_2` (or `text_0` … `text_3`) | failed check `XML node not found` (4.1, 6) |
| No `detail_part_<id>` | `detail_part_def` (6) |
| No `st_detail_list_for_<id>` string | the id itself as the caption (6.1) |
| A key without a string | the key itself (6.1) |
| A section with a detail text | its value empty; left out of the total (7) |
| No section counted for the total | the total empty (7) |
| Fewer than two `master_part`s | the build's selection **unestablished** (4.1) |
| A `master_part` without `id` | **unestablished** (believed: an empty id, treated as any other id) |

## 14. Unestablished and believed

- Unestablished: what the build's selection does with fewer than two rows (4.1); a `master_part` without `id`.
- Believed: the names count and points (conventions); that the title of `chicon_frame_line` is set only by filling
  (3.3); that the cursor-over flag the highlight tests is the static's (4.3); that no key acts on the tab (5); that the
  statistics read are the player's and that created sections are saved (7); 32-bit arithmetic (7); that nothing adds
  details to `foo` (9).
- Not measured: everything (static and data only).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); `bin\xrGame.dll`
  (6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`) [S-1]; the configuration, layout files and string tables of
  the 14 archives (winning copies).
- Data examined: `config\ui\actor_statistic.xml`, `pda_dialog_character.xml` and its `_16` variant, the string tables
  of `config\localization.ltx` with their includes (`stable_statistic_caption`, `ui_st_pda`).
- Analysis: static analysis of `xrGame.dll` with Ghidra in headless read-only mode (decompilation and instruction
  listings of the tab's construction, showing, master and detail builds, header and detail rows, their selection and
  mouse handling; the scroll view's selection and emptying; the statistics records' lookup, points, total and save
  layout; the string-table lookup; the static's highlight drawing; the player character's name; the window opening;
  the in-game key handling of `scores`); string constants read from the file bytes. No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.
