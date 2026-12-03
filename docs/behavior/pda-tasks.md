# PDA tasks tab

Behaviour specification of the tasks tab of the PDA of S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition):
the list of the player's tasks and their objectives with their pictures and state pictures, the filter of
active, accomplished and failed tasks, the right-hand pane that shows either the task's articles (the
description) or the map, switching between the two, showing an objective's place on the map, choosing the
active objective by the list, the time texts of a task, and which elements of the tab's files the program
never reads. It is spec PD-7 (`pda-tasks`) of the approved scoping spec `pda-scope` (section 4).

It builds on, without repeating, these approved specifications, cited by name and section:

- `docs/formats/ui-layout.md` (cited as `layout`): layout files, windows, statics, texture ids, text and the
  multi-line text height *H_t* (7.4), the scroll list (9.1);
- `docs/formats/text-and-fonts.md` (cited as `text`): the string table lookup (1.4);
- `docs/formats/colour-animations.md`: colour animations of statics;
- `docs/formats/game-tasks-format.md` (cited as `PD-5`): tasks, objectives, the icon (5.1), the task file's
  articles;
- `docs/behavior/pda-scope.md` (cited as `scope`), `docs/behavior/pda-window.md` (cited as `PD-1`),
  `docs/behavior/pda-controls.md` (cited as `PD-2`), `docs/behavior/pda-map.md` (cited as `PD-4`);
- `docs/behavior/script-api-info-portions-tasks-news-and-map-spots.md` (cited as `API P`): the player's tasks,
  their order, objective states, received time and time limit, the active task and objective, map spots,
  the player's known articles;
- `docs/behavior/script-api-time.md` (cited as `time`): splitting a game time into a date (2.2);
- `docs/behavior/save-load-screens.md` (cited as `saveload`): push buttons and the double click (3.1, 3.2);
- `docs/behavior/hud-scope.md` (spec 11, map locations);
- `docs/formats/sav.md` (the known articles, 9 part 4), `docs/behavior/info-portions.md` (articles made known
  by information portions) and `docs/behavior/console-log.md` (failed checks, 3.8).

The scope's PD-6 (the player's tasks as behaviour) is not approved; this spec uses the task facts API P
states, and names PD-6 where a fact belongs to it.

Conventions:

- Coordinates are units of the 1024 × 768 UI space (`layout` 3); positions in a table are relative to the
  parent named (`layout` 4.1). Layout files are in `config\ui\`; text files are Windows-1251.
- "The player" is the character the player controls; "the player's tasks" are the tasks of API P section 4
  in their order (API P 4.1 step 3: by priority). "Objective *n*" is the *n*-th objective of a task, from 0;
  objective 0 stands for the task (API P 3.2). A task's **state** is its objective 0's state: in progress,
  completed or failed (API P 3.1).
- The **right pane** shows one of two panes at a time: the **map pane** (PD-4's map window built from this
  tab's file) or the **description view**. The tab is in **map mode** or **description mode** accordingly.
- Every statement is static (read from the program and the data); nothing was measured by running the game.
  **Believed** marks an inference with its reason; **unestablished** marks what could not be settled.
- Every fact carries its check, a script in `checks/pda-tasks/` of the dirty workspace: `c1` = `c1_data.py`
  (game data and string scans of the shipped binaries), `c2` = `c2_binary.py` (static analysis of
  `bin\xrGame.dll`, and `bin\xrCore.dll` for B16f), `c3` = `c3_examples.py` (worked examples computed by the
  rules stated here), `c4` = `c4_open_key.py` (static analysis of `bin\xrGame.dll`: opening and closing the PDA,
  the objective's article key), followed by the label of the assertion (e.g. c2 B7). `run_all.py` runs all four.

## 1. Files and set-up

- The tab is built once with the PDA window (PD-1 1) and kept by it (c2 B1b). Its set-up reads
  `pda_events.xml`; if the file is missing the game stops with a failed check "xml file not found" naming
  the file (`console-log` 3.8) (c2 B1). It reads, in this order: `main_wnd` (the tab's own window), `main_wnd:left_frame` (frame
  window, attached to the tab), `left_frame_header` (frame line, attached to `left_frame`) with its
  `anim_static`, `main_wnd:right_frame` (window, attached to the tab), the map pane from
  `main_wnd:right_frame:map_wnd` (PD-4 1.1), the description view (below), `main_wnd:left_frame:list`
  (scroll view, attached to `left_frame`), `main_wnd:left_frame:filter_tab` (tab control, attached to
  `left_frame`); then it opens `job_item.xml` and keeps it for building the list's items (c2 B1). How each
  control is read and drawn is PD-2's (sections 2–5, 8, 11).
- **The description view** (c2 B2): `main_wnd:right_frame:task_descr_view` read as a window; its
  `main_frame` read as a frame window and attached to the view; `main_frame:header_frame_line` read as a frame
  line and attached to `main_frame`; `main_frame:scroll_view` read as a scroll view and attached to
  `main_frame`. (This settles the attachment PD-2 section 8 left believed.)
- **Initial state** (c2 B3): the filter is 0 (active tasks, section 4); the map pane is attached to
  `right_frame` and the description view is not, so the tab starts in **map mode**; the list is empty. The
  tab handles the filter's *tab changed* (18) notification (section 4).
- The tab lives as long as the PDA window, so its mode, filter and the description view's content are kept
  while the PDA is closed and while other tabs are shown, until the level's interface is built again (PD-1
  1).

## 2. Layout

From `pda_events.xml` (c1 D4); absolute positions follow from the tab window at absolute (113, 110) (PD-1
2.1).

| Element | Rectangle (relative) | Parent | Absolute top-left | Content |
|---|---|---|---|---|
| `left_frame` | (0, 0) 340 × 475 | the tab | (113, 110) | frame `ui_pda_frame_sub` with three `auto_static` lines (PD-2 1, 2) |
| `left_frame_header` | (8, 17) 325 × 27 | `left_frame` | (121, 127) | frame line `ui_string_02` with title `Tasks` «Задания» (`letterica25`, (225, 225, 250)) and the corner animation (PD-2 3, 7) |
| `list` | (0, 48) 334 × 421 | `left_frame` | (113, 158) | scroll view, `right_ident` 10, `bottom_indent` 42, profile `pda` (PD-2 11): the task list (section 3) |
| `filter_tab` | (15, 450) 293 × 18 | `left_frame` | (128, 560) | the filter (section 4) |
| `right_frame` | (352, 0) 409 × 475 | the tab | (465, 110) | the right pane |
| map pane | (0, 0) 409 × 475 | `right_frame` | (465, 110) | PD-4 (its rectangles in PD-4 1.1) |
| `task_descr_view` | (0, 0) 409 × 475 | `right_frame` | (465, 110) | the description view |
| `main_frame` | (0, 0) 409 × 475 | `task_descr_view` | (465, 110) | frame `ui_pda_frame_sub` with three `auto_static` lines |
| `header_frame_line` | (8, 17) 395 × 21 | `main_frame` | (473, 127) | frame line `ui_string_03`, title `st_pda_task_detail_information` «Детальная информация о задании» (`letterica16`, white) |
| `scroll_view` | (8, 45) 394 × 425 | `main_frame` | (473, 155) | scroll view, `right_ident` 10, profile `pda`: the articles (section 7) |

The texts of the layout are string ids passed through the string table (`layout` 7, `text` 1.4) (c1 D7).

## 3. The task list

### 3.1 When it is rebuilt

The list is emptied and filled again (3.2) [c2 B5, B5b, B5c, B6, B13, B20]:

1. each time the tab is **shown**, which happens only when it becomes the PDA's active tab (a switch from
   another tab or from none, PD-1 3.3), also when an opening of the PDA switches to it from another tab.
   Opening the PDA on the tab that is already active does not show it again: an opening's switch to the
   active tab does nothing (PD-1 3.3), and the opening itself makes only the PDA window shown; the reset it
   passes to the window's only direct child, the background, goes no further, so it does not mark the tab for
   a rebuild as the reset of item 4 does [c4 O1, O2, O5]. Closing the PDA hides only the window itself: the active tab stays shown
   while the PDA is closed [c4 O3]. So no rebuild happens on such an opening; changes of the player's tasks
   made while the PDA was closed are picked up by item 3 at the tab's first update after opening, as the
   window's update reaches the shown tab [c4 O4];
2. when the **filter** changes (section 4);
3. at the tab's next update after a **change of the player's tasks**: a task is given (by an information
   portion or by the script member `give_task`) or an objective's state changes (API P 4.1, 5.2) — the same
   three events that set the tasks tab's new-content flag (PD-1 2.4). The tab is updated only while it is
   shown (PD-2 7), so a change while it is hidden is picked up by the rebuild of item 1;
4. at the tab's next update after the in-game interface is **reset**: the interface's reset resets the PDA
   window, which marks the tab for a rebuild (c2 B6). When the interface is reset is not established here.

When the tab is **hidden**, the list is only emptied [c2 B5b]. Nothing else rebuilds the list: choosing the
active objective (section 8) or a click (section 5) does not.

### 3.2 Filling

[c2 B7, B7b, B7c]

1. The list is emptied and scrolled to its start (the scroll position set to its minimum).
2. If there is no player, the list stays empty. Otherwise, for each of the player's tasks in their order:
   a task without objectives is a fatal error (a failed check that the task has an objective, as PD-5 4
   states); a task whose state matches the filter (section 4) gets one item per objective, in objective
   order, appended to the list: objective 0 a **task item** (3.3), every later objective an **objective
   item** (3.4). Tasks of other states get none. An objective's own state does not decide whether it is
   listed: every objective of a listed task is listed.
3. The items are laid out by the scroll view one below the other in the order added (`layout` 9.1).

### 3.3 The task item

Read from `job_item.xml` element `task_root_item` and its children `image`, `caption`, `caption_time`,
`rem_time` and `switch_description_btn` (c2 B4); `location_btn` is not read (section 10). The item is a push
button over its rectangle (c2 B14b; section 5) without a picture or caption of its own (**believed**: the
element gives neither).

| Element | Rectangle (relative to the item) | Read from the file |
|---|---|---|
| the item | (0, 0) 320 wide | height recomputed below |
| `image` | (8, 16) 83 × 47 | no texture |
| `caption` | (93, 16) 180 × 18 | `complex_mode` 1; `letterica18`, left aligned, no colour |
| `caption_time` | (93, 86) 210 × 18 | `letterica16`, (150, 150, 180, 255), left aligned |
| `rem_time` | (93, 50) 210 × 18 | `letterica16`, (150, 150, 180, 255), left aligned |
| `switch_description_btn` | (272, 16) 20 × 20 | check button (`check_mode` 1), hint `pda_switch_description_btn_hint` «Переключить карта/текст» |

(c1 D1, D7.) When the item is filled for a task [c2 B8, B8b, B8c, B8e, B8f, B8g]:

1. **Picture.** `image` gets objective 0's icon (PD-5 5.1: its texture file and its rectangle in that texture)
   with the shader `hud\default`; stretching is switched on, so the rectangle is drawn into the 83 × 47
   element (`layout` 5.3), and clipping to the element is switched on (c2 B8). Every icon is thus drawn at
   83 × 47 (the 50 × 50 rectangles of `ui\ui_icons_task` included). What an objective 0 without an icon
   shows is **unestablished** (no task of this edition has none, PD-5 5.1).
2. **Title.** `caption` gets the task's title passed through the string table (`text` 1.4: a title that is
   not a string id shows itself), and its height becomes the height of its text, *H_t* of `layout` 7.4
   (c2 B8b). So a long title wraps to several lines within 180 units and the item grows.
3. **Received time.** `caption_time` gets the text `DD/MM/YYYY HH:MM` of the task's received time (section
   9.1) and is moved to *y* = `caption`'s *y* + `caption`'s height + 3, keeping its *x* (c2 B8c).
4. **Height.** The item's height becomes the greatest of the bottoms (*y* + height) of `image`,
   `caption_time` and `switch_description_btn` (c2 B8e).
5. **Switch button.** Its picture base becomes `ui_icons_newPDA_showtext` in map mode and
   `ui_icons_newPDA_showmap` in description mode (the four looks `_e`, `_d`, `_t`, `_h` of PD-2 4; c2 B8i);
   the file's `ui_icons_newPDA_showtext` is so replaced at once (c2 B8f). Both bases are 20 × 20 regions of
   `ui\ui_common` (c1 D6).
6. **Remaining time.** `rem_time` is shown when the task is in progress and has a time limit (its time limit
   differs from its received time, API P 4.1 step 2), else hidden (c2 B8g, B8h). When shown, it is moved to
   *y* = `caption_time`'s *y* + `caption_time`'s height, keeping its *x*, and the item's height becomes the
   greater of its height and `rem_time`'s bottom (c2 B8g). Its text is set each update (3.5).

Worked example (c1 D1; c2 B8c, B8e, B8g): a one-line title of height *h* = *H_t* gives `caption_time` at *y* = 19 + *h*, the
item height max(63, 37 + *h*); with a time limit `rem_time` sits at 37 + *h* and the item height becomes
max(63, 55 + *h*).

### 3.4 The objective item

Read from `job_item.xml` element `task_sub_item` and its children `state_image`, `description`,
`active_objecttive_image`, `show_descr_btn`, and the three colours `description:text_colors:active`,
`:failed`, `:accomplished` (c2 B4b); `show_pointer_btn` is not read (section 10). A colour element is read as a
colour: its attribute `color` (a named colour, `layout` 2) or else `r`, `g`, `b` (default 0) and `a`
(default 255) (c2 B4c). Like the task item, the item is a push button (c2 B14b).

| Element | Rectangle (relative to the item) | Read from the file |
|---|---|---|
| the item | (0, 0) 320 wide | height recomputed below |
| `state_image` | (8, 10) 11 × 11 | — |
| `description` | (25, 8) 220 × 16 | `complex_mode` 1; `letterica16`, white |
| `active_objecttive_image` | (249, 4) 19 × 19 | `stretch`; texture `ui_cur_task` (19 × 19 of `ui\ui_common`); colour animation `ui_too_slow_blinking`, cyclic, on the texture's alpha only (`la_texture` 1, `la_text` 0, `la_alpha` 1) |
| `show_descr_btn` | (272, 4) 21 × 19 | check button, picture base `ui_icons_newPDA_gomark`, hint `pda_show_descr_btn_hint` «Перейти» |
| colours | — | `active` (128, 128, 128, 255); `failed` and `accomplished` (150, 150, 180, 255) |

(c1 D2, D6, D7.) When the item is filled for objective *n* of a task [c2 B9]:

1. `description` gets the objective's description through the string table, and its height becomes its
   text's height *H_t* (`layout` 7.4).
2. The item's height becomes the greater of the bottoms of `active_objecttive_image` (23) and `description`
   (8 + *H_t*).
3. By the objective's state: **failed**: `state_image` gets the texture `ui_icons_PDA_subtask_failed` and the
   description's text colour becomes the `failed` colour; **in progress**: `ui_icons_PDA_subtask_active` and
   the `active` colour; **completed**: `ui_icons_PDA_subtask_accomplished` and the `accomplished` colour. The
   three textures are 11 × 11 regions of `ui\ui_common` at (515, 1011), (504, 1011), (493, 1011) (c1 D6).
   The colour replaces the `text` colour of the file (white). So objectives in progress are grey (128) and
   finished ones blue-grey (150, 150, 180).

### 3.5 Each update

While the tab is shown, every item is updated each frame (PD-2 7) [c2 B10, B10b, B11]:

- **Task item.** When the mode differs from the one the item last saw, the switch button's picture base is
  set again as in 3.3 step 5. The switch button is **checked** exactly in description mode. While `rem_time`
  is shown its text becomes `<ui_st_time_remains> <remaining>`: «Осталось», one space, and the remaining
  time of section 9.2 from the current game time to the task's time limit (c2 B10).
- **Objective item.** `active_objecttive_image` is shown exactly when this objective is the player's active
  objective (API P 5.4: the first of the player's tasks with the active task's id, and the active objective's
  index), hidden otherwise (c2 B10b). `show_descr_btn` is shown exactly when the tab is in map mode and the
  objective has a map spot: its map spot type is not empty and a map location of that type exists on its
  target (API P 9.1; `hud-scope` spec 11) that has a level-map or a mini-map mark (c2 B11, B11b). So in
  description mode no objective shows the button, and objectives without a map spot never do.

## 4. The filter

The filter tab has three buttons (PD-2 5) (c1 D4, D7):

| Button | Text | Hint | Filter | Tasks listed |
|---|---|---|---|---|
| 0 | `pda_btn_active` «Активные» | «Показать активные задания» | 0 | in progress |
| 1 | `pda_btn_accomplished` «Выполненные» | «Показать выполненные задания» | 1 | completed |
| 2 | `pda_btn_failed` «Проваленные» | «Показать проваленные задания» | 2 | failed |

(c2 B7.) The file's fourth element `notused_button` (`pda_btn_own` «Свои», hint «Показать свои отметки на
карте») is not a button of the filter (PD-2 5). When the filter reports *tab changed* (a press on another
button, PD-2 5) [c2 B13]: the filter becomes that button's index; the list is rebuilt (3.2); and if the tab is
in description mode it switches to map mode (the description view detached from `right_frame`, the map pane
attached). The filter is kept while the tab is hidden and the PDA closed (1).

## 5. Clicks

- **An item.** A click on a task item or an objective item (a push button: press and release over it,
  `saveload` 3.2; it reports *clicked*, 16) shows (task, *n*) as in section 6, *n* being the item's objective
  (0 for the task item) [c2 B14, B14b]. A press that lands on one of the item's buttons is that button's
  (**believed**: the button under the cursor takes the press first, `layout` 4).
- **`show_descr_btn`** of an objective item: every press reported by this check button (PD-2 4: a left press
  toggles it, any mouse button's press reports *clicked*) shows (task, *n*) as an item click does [c2 B14].
  Its checked state is then set by section 6, step 3.
- **The switch button** of a task item: each *clicked* it reports [c2 B15]:
  1. the button's checked state becomes the old mode's map flag (checked when the tab was in map mode);
  2. the mode is toggled: from map mode the map pane is detached from `right_frame` and the description
     view attached (description mode); from description mode the reverse (map mode);
  3. (the task, objective 0) is shown as in section 6, in the new mode.
  The switch buttons of all task items act on the one mode of the tab.
- **A double click** (a left press within 250 ms of the previous one, `saveload` 3.1) on an objective item —
  anywhere on it, its button included — chooses the active objective (section 8); on a task item it does
  nothing. In both cases the double click is taken by the item and not handled as a press, so it does not
  click the item or its button (c2 B18). The first press and release of a double click are an ordinary click.

## 6. Showing (task, *n*)

[c2 B16, B16b, B16c, B16d, B20]

1. **Map mode.** If objective *n* has a map spot (as in 3.5: a non-empty type, a map location of that type
   on its target with a level-map or mini-map mark), the map pane is moved to it: the location's position
   (the *x* and *z* of its target object) on the picture of the location's level, by PD-4 5.1's
   show-a-point **with "zoom up"** (so from minimum zoom it flies to maximum zoom), as the actor button does
   (PD-4 5.2). If that level has no level picture, the log gets `~ Level Map '<name>' not registered` and the
   map does not move (unlike the actor button, nothing is shown on the global picture). Without a map spot
   nothing moves. This settles PD-4's believed use of show-a-point by this tab.
2. **Description mode.** The description view's scroll view is emptied and scrolled to its start; then the
   task's articles are added (section 7). *n* plays no part, and the map pane is not touched.
3. Then every objective item of the list gets its `show_descr_btn` checked exactly when the item is
   objective *n* of the task — in description mode *n* counts as 0, so every one is unchecked. Task items
   are not touched.

Showing happens only on the clicks of section 5 (c2 B20): showing the tab, changing the filter or a list
rebuild does not show anything, so the description view keeps its articles and the map its position, and
after a rebuild no `show_descr_btn` is checked.

## 7. The description view: the task's articles

### 7.1 Which articles

For (task, *n*) in description mode, for each of the player's **known articles** in the order of the player's
known-article list (the records of API P 4.1 step 4 and `info-portions`; `sav` 9 part 4) whose recorded type is
**task** (an article whose `article_type` is `task`, compared ignoring case; the article files are PD-9's)
[c2 B16c, B16e, B16f]:

- if the article's `group` equals the task's id, or begins with the task's id followed by `/`, the article is
  added;
- otherwise, if it is the article of the task's objective 0 (`article` of PD-5 5), it is added.

The objective's **article key** (the attribute `key` of `objective`, PD-5 5; `set_article_key`, API P 3.3) is
not read anywhere in the tab: neither the choice of articles above nor the list, its items, the switch or the
map path reads it, so it has no effect on what the tab shows [c4 K1, K2, K3].

Known articles of other types (encyclopedia, journal, info) are never shown here. An article without `group`
has an empty group and matches no task (c2 B16f). Each article is added once, in known-article order. Nothing
here marks an article read (**believed**: the description path only reads the articles).

In this edition (c1 D8): 429 articles, 177 of type `task`; 61 have a group under a task id, covering 57
tasks; 110 task articles have no group. Of the 51 objective-0 articles, 45 are of type `task` and are all
grouped under their own task, and 6 are of type `info`, so the second rule adds nothing in this edition and
the six `info` articles never show here. Worked example: `esc_help_wounded_from_raid`'s objective 0 names
the article `esc_fox_help` (type `task`, group `esc_help_wounded_from_raid/0`); giving the task makes it
known (API P 4.1 step 4), so the task's description shows that one article.

### 7.2 An article item

Each added article is one item appended to the description view's scroll view (`layout` 9.1) [c2 B17,
B17b]. Its layout is **not** read from `pda_events.xml`: it comes from `encyclopedia_item.xml`, element
`events_wnd:objective_item` (c2 B17; c1 D5, D10):

| Element | Rectangle (relative) | Read from the file |
|---|---|---|
| the item | (0, 0) 365 × 10 | — |
| `image` | (170, 32) 5 × 5 | `stretch` 1, no texture |
| `text_cont` | (0, 90) 365 × 10 | `complex_mode` 1; `letterica18`, white |

Filling it with an article [c2 B17b]:

1. If the article has a picture (PD-9), `image` gets that picture (its texture and rectangle) and its size,
   and is moved horizontally to *x* = max(0, (365 − its width) / 2), keeping *y* = 32. Otherwise `image`
   stays 5 × 5 at (170, 32) with no texture.
2. `text_cont` gets the article's text through the string table; its height becomes its text's height *H_t*.
3. `text_cont` is moved to *y* = `image`'s *y* + `image`'s height (its *x* kept, 0), and the item's height
   becomes `text_cont`'s height + `image`'s *y* + `image`'s height.

So an article without a picture shows its text from *y* 37. The article's picture, text and type are PD-9's.

## 8. Choosing the active objective

A double click on an objective item (section 5) whose objective is **in progress** [c2 B18, B18b, B18c]:

- if it is the active objective, the player's active task and objective become **none**;
- otherwise it becomes the active objective (its task the active task, by the task's id).

A double click on an objective that is completed or failed does nothing. The change uses the same rule as
giving a task and a state change (API P 4.1 step 5, 5.2 step 4): every map location's mark as the active task's
spot is cleared and, when the new active objective has a map spot, that spot is marked (what the mark shows
is `hud-scope` spec 11's). The list is not rebuilt (3.1); the active pictures follow at the next update
(3.5). While the active objective is none, API P 5.4 chooses one again at the next change of the player's
tasks. The objective index of a task item would log `! g_active_task_objective_idx==0`, but a task item
never chooses (section 5).

## 9. Time texts

### 9.1 Received time

`DD/MM/YYYY HH:MM`: the task's received time (API P 4.1 step 2) split into a date and a time of day as
`time` 2.2 states; day, month, hour and minute as two digits with leading zeros, the year as at least four
digits; `/` between the date's parts, one space, `:` between hours and minutes (the formats of `time` 5.5's
`dateToString(0)` and `timeToString(1)`) (c2 B8c, B8d). Example: a task received at the New Game start shows
`01/05/2012 05:30` (c3 E1).

### 9.2 Remaining time

The current game time and the time limit are each split (`time` 2.2) into year, month, day, hour, minute,
second. The text is built from the **first** of month, day, hour, minute, second (in that order) in which the
two differ, and only from it: the limit's value minus the current one, as a signed decimal number, one space,
and the unit's string: `ui_st_months` «мес.» followed by one more space, `ui_st_days` «дн.», `ui_st_hours`
«час.», `ui_st_mins` «мин.», `ui_st_secs` «сек.». When all five are equal the text is empty. The year is not
compared (c2 B12, B12b; c1 D7).

Consequences: the text names a difference of calendar fields, not the time left; it can be negative
(a later month with an earlier day, or the limit passed while the task is still in progress until the
objective evaluation fails it, API P 5.1). Worked examples for a task received at the New Game start (01/05/2012
05:30) with the vendor tasks' limit of one day (91 of the 148 tasks `task_manager.script` gives pass 86 400 s,
c1 D9) (c3 E2–E7): at 06:00 «Осталось 1 дн.»; at 23:59 the same day still «Осталось 1 дн.»; at 00:10 the next
day «Осталось 5 час.»; at 05:10 «Осталось 20 мин.»; at 05:29:30 «Осталось 1 мин.»; at the limit «Осталось »
(the word and a space). With 20 minutes left from 08:50 to 09:10 the text is «Осталось 1 час.», and from 31 May
23:00 to 1 June 01:00 «Осталось 1 мес. » (c3 E8–E10).

## 10. Elements the program does not read

None of these names occurs in any shipped binary (c1 D10), and the set-ups of section 1 and 3 do not read
them (c2 B1, B4, B4b); they have no effect and are never shown:

| Element | File | Notes |
|---|---|---|
| `primary_or_all` | `pda_events.xml` | the "show only general tasks" check button: texture base `ui_PDA_checker`, text `show_only_general_tasks`, hint `pda_show_general_or_all_tasks` (neither key has a string), colours under `text_color_` (PD-2 4) |
| `notused_button` | `pda_events.xml` | the filter's fourth button «Свои» (PD-2 5) |
| `notused_highlight_spot_btn`, `notused_add_spot_btn`, `notused_remove_spot_btn` | `pda_events.xml` | the map pane's tool bar (PD-4 1.1) |
| `objective_item` under `main_frame:scroll_view` | `pda_events.xml` | the article items use `encyclopedia_item.xml` instead (7.2); the only `objective_item` paths the program names are `events_wnd:objective_item` and `encyclopedia_wnd:objective_item` (c1 D10) |
| `location_btn` | `job_item.xml` (`task_root_item`) | 20 × 20 at (272, 40), picture base `ui_icons_newPDA_showMarkonmap`, hint «Показывать отметки на карте» |
| `show_pointer_btn` | `job_item.xml` (`task_sub_item`) | 18 × 18 at (249, 4), picture base `ui_icons_newPDA_setSelect`, hint «Сделать отметку активной» |
| `notused_task_user_item`, `notused_edit_user_item` | `job_item.xml` | a player-made task item and its edit dialog (PD-5 8, `user_task`) |

Also not read: the attribute `_light_anim` of `rem_time` — statics read `light_anim` (c2 B4d) — so the remaining
time is not animated, while `la_cyclic`, `la_texture`, `la_text`, `la_alpha` are read with no animation to
apply (c1 D1). The text `"letterica16"` after the closing `</window>` of `job_item.xml` is outside the
document (`layout` 1.3) (c1 D3).

## 11. Input

- The tab has no keys of its own: the tab and the description view keep the plain window's input handling
  (c2 B19); the map pane's keys are PD-4's. No key changes the filter, the mode or the active objective.
- Mouse input reaches the tab's controls as PD-2 and section 5 state: the filter's buttons, the scroll bars of
  the two scroll views, the items and their buttons, and the map pane (PD-4).

## 12. Showing and hiding the tab

When the tab is shown (PD-1 3.3) the map pane and the description view are both shown, whichever is attached,
and the list is rebuilt (3.1); when hidden both are hidden and the list emptied [c2 B5b]. Showing the map pane
is PD-4 3's: each time, the player is given the information portion `ui_pda_map_local`, and the first time
the pane flies to the player as the actor button does (c2 B21). This happens whenever the tasks tab is shown,
in map and description mode alike (PD-1 8's "the tasks tab's map pane when it is shown").

## 13. Not covered here

How the player's tasks are given, decided and saved (PD-6, API P); the new-content mark and the HUD's flashing
icon (PD-1 2.4, 2.5); the map pane's own behaviour (PD-4); how frames, frame lines, buttons, hints, scroll
views and the filter tab look and react (PD-2); the articles' contents and pictures (PD-9); the task
definitions (PD-5); the HUD's active-task text (`hud-scope` spec 8).

## 14. Unestablished and believed

- When the in-game interface reset that marks the list for a rebuild happens (3.1 item 4).
- What the task item's picture shows for an objective 0 without an icon (3.3).
- That the item itself draws nothing and that a press on an item's button is not also a press on the item
  (believed, 3.3, 5).
- That the description view marks no article read (believed, 7.1).
- In description mode the map pane is shown while it is not attached to the tab (section 12); what PD-4 3's
  set-up on showing (the pictures' clip rectangle from the frame's screen rectangle) computes for a detached
  pane, and so how the map is clipped after switching to map mode without showing the tab again, is
  unestablished.
- The order of tasks of equal priority (API P 4.1).
- Nothing is measured; every statement is static.

## Provenance

- Date: 2026-12-02. Game: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), owned by the user;
  archives `gamedata.db0` … `gamedata.dbd`, winning copies extracted with the project's archive tool (the
  `x` tree of `checks/pda-window`); binaries `bin\xrGame.dll`, `bin\xrCore.dll`, and every shipped binary of
  `bin\` scanned for names.
- Data examined: `config\ui\pda_events.xml`, `job_item.xml`, `encyclopedia_item.xml`, `ui_common.xml`,
  `map_spots.xml`; `config\system.ltx`; the task file `config\gameplay\game_tasks.xml` with its includes and
  the eight article files of `[encyclopedia]`; `config\misc\task_manager.ltx`, `scripts\task_manager.script`;
  the string tables of `config\localization.ltx`.
- Binary analysis: static analysis with Ghidra 12.2 (headless, read-only): decompilation and instruction
  listings of the tasks tab's set-up, update, show and filter handling, the list rebuild, the task and
  objective items' set-up, filling, update and click handling, the switch between the panes, showing a task
  on the map and its articles, the article item, the date, time and remaining-time texts and the calendar
  split, the active-task setter, map locations' marks, position and level, the PDA and in-game interface
  resets, the PDA window's opening, closing and update, the task file's objective loading, the double-click
  routing, and the string container of `xrCore.dll`; constants read from the binary;
  cross-references of the routines named in the checks. Printable-string scans of the shipped binaries.
- Execution: none.
- Checks: `checks/pda-tasks/c1_data.py`, `c2_binary.py`, `c3_examples.py`, `c4_open_key.py` (run with `python3 -I`;
  `run_all.py` runs them; all pass), with `lib.py`, `slib.py`, `tree.py`, `ltx.py`, `pe.py`; `ghidra.py` and
  `gh.py` re-create the Ghidra dumps they read.
- No leaked source code, derived projects or third-party documentation of the engine were used.
