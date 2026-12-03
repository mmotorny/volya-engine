# Task definitions

Format specification PD-5 of the PDA scoping specification (`docs/behavior/pda-scope.md`, sections 1.3 and 4) for
S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the task file `config\gameplay\game_tasks.xml` with its
`#include` lines, the `game_task` and `objective` elements with their meanings and defaults, the two icon forms
(a texture id, or a texture file with a rectangle), the references a task makes to information portions,
encyclopedia articles, story ids, map spot types and script functions, the task `user_task`, and what a reference
to a missing id does. How tasks are given, evaluated and changed (PD-6), the PDA's tasks tab (PD-7) and the script
members that reach tasks (API P) are those specifications'; this one gives only what the file holds and how it is
read.

It builds on the approved specifications `ui-layout` (XML documents: 1.2 `#include` lines, 1.3 syntax, 1.4 document
model and values; 6 texture descriptions), `text-and-fonts` (the string table, 1.4) and `sav` (the task record,
9.8) in `docs/formats/`, and cites `console-log` (the fatal-error report, 3.8 and 3.10), `info-portions` (cited as
`IP`), `script-api-info-portions-tasks-news-and-map-spots` (cited as API P), `script-api-simulation-registry-and-game-graph`
(spec K, story ids, 4.1), `script-api-window-description-files-fonts-and-textures` (spec G3, the texture registry,
5.3) and `hud-scope` (spec 11, map spots) in `docs/behavior/`. None of them is repeated here.

Conventions:

- Paths are archive paths of the winning copies (`db-archive`). "The program" is the shipped `bin\xrGame.dll`,
  with the shipped XML reader `bin\xrXMLParser.dll` for the lookups of `ui-layout` 1.4.
- **Fatal error** means a failed check with a message as `console-log` 3.8 reports it, after which the program ends
  as `console-log` 3.10 describes. Where a description and an argument are given, they are the report's
  `Description` and `Arguments` rows; the `Expression` row is a fixed text of the original program and carries
  nothing needed for compatibility.
- "The player" is the character the player controls. "Giving a task" is either path that adds a task to the
  player's tasks: an information portion's `task` child (`IP` 3.4 step 2) or the script member `give_task`
  (API P 4.1); what giving does beyond what this spec names is PD-6's.
- Every fact carries its check, cited by label in brackets: `D`*n* are assertions of
  `checks/game-tasks-format/c_data.py` (the game data), `B`*n* of `checks/game-tasks-format/c_bin.py` (static
  analysis of the shipped binaries, read from the decompilation that `checks/autosave-timing/ghidra.py` and
  `checks/dialog-files/ghidra.py` re-create). `run_all.py` runs both; all pass. [T*n*] are assertions of
  `checks/spec-conflicts-1973-1978/c_tasks.py` (the same evidence; `python3 -I run_all.py` there runs it); all pass. **Believed** marks a reading not
  checked directly, with why; **unestablished** what could not be settled statically.

## 1. The file, and when it is read

- The program reads exactly one task file: `game_tasks.xml` in the directory `gameplay` under the path alias
  `$game_config$`, i.e. `config\gameplay\game_tasks.xml` [B1]. The name is fixed in the program.
- `config\system.ltx` has a section `[game_tasks]` with `files = game_tasks` [D1], but no shipped binary names
  `game_tasks` other than as part of `game_tasks.xml` [B1]: the key is **not read**, and changing it has no effect.
- The file is opened the first time any task is loaded (section 3) and its document is kept for the rest of the
  run; it is never re-read [B1b]. The wide-screen `_16` rule of `ui-layout` 1.1 does not apply (the directory is
  not `ui`).
- The result of opening is not tested [B1b]. A file that cannot be opened leaves the document without a root
  (`ui-layout` 1.1), so the first task load stops the game as section 3 describes; a file that opens but does not
  parse stops the game inside the XML reader as `ui-layout` 1.3 describes. The name the reader reports is
  `gameplay\game_tasks.xml` [B1c].

## 2. Document form

The XML rules are those of `ui-layout` 1.2 to 1.4: `#include` lines are expanded, the lenient syntax of 1.3 is
accepted, the root is the first element, element names are compared exactly (case-sensitive), an attribute is
found by exact name, an element's value is its text content when its first child is text and otherwise the
reader's default [B3], leading and trailing white space of a value is not part of it (`ui-layout` 1.3), and
integer and float attributes are read like C `atoi` and `atof`, an absent attribute giving the stated default
[B3b].

- `game_tasks.xml` declares `encoding="windows-1251"`; its root is `game_tasks_data` (the name is not checked by
  the program, which looks only at the root's children), and right after the root's start tag it has 12 `#include`
  lines at column 0, in this order [D2, D2b, D3]: `tasks_escape`, `tasks_garbage`, `tasks_agroprom`, `tasks_bar`,
  `tasks_military`, `tasks_darkvalley`, `tasks_deadcity`, `tasks_radar`, `tasks_aes`, `tasks_yantar`,
  `tasks_sarcofag`, `game_tasks_by_vendor`, each written `#include "gameplay\<name>.xml"`. The paths do not start
  with `ui\`, so each is opened literally relative to `config\` (`ui-layout` 1.2); all 12 exist [D2].
- The included files are fragments: no XML declaration, no root of their own, only `game_task` elements (and
  comments), and no `#include` lines [D2, D2b]. After expansion the document has one root whose 164 children are
  all `game_task`: 10, 4, 7, 14, 10, 7, 5, 2, 1, 9, 4 and 84 from the included files in the order above (157), then
  the 7 of `game_tasks.xml` itself: `user_task`, `pl_task_1`, `pl_task_2`, `pl_task_3`, `task_1`, `task_2`,
  `task_3` [D3b, D3c].

Element tree read by the program (the **read set**) [B4, B4b, B5, B5b, B5d, B5e]:

```
<game_tasks_data>                         root, name not checked
  <game_task id="…" prio="…">             one per task
    <title>…</title>                      the first is read
    <objective key="…">                   0 or more, in order
      <text>…</text>                      the first of each of these is read
      <article>…</article>
      <icon x="…" y="…" width="…" height="…">…</icon>   objective 0 only
      <map_location_type hint="…">…</map_location_type>
      <object_story_id>…</object_story_id>
      <map_location_hidden>…</map_location_hidden>
      <infoportion_complete>…</infoportion_complete>    every one of these is read, in order
      <infoportion_fail>…</infoportion_fail>
      <infoportion_set_complete>…</infoportion_set_complete>
      <infoportion_set_fail>…</infoportion_set_fail>
      <function_complete>…</function_complete>
      <function_fail>…</function_fail>
      <function_call_complete>…</function_call_complete>
      <function_call_fail>…</function_call_fail>
    </objective>
  </game_task>
</game_tasks_data>
```

Nothing else is read: any other attribute or element of a task or objective is ignored. Only direct children are
looked at (a `game_task` nested deeper, or an `objective` that is not a child of its task, is not found) [B2c].
The shipped files use exactly these element paths and attributes [D5, D6, D6b, D6d]; every element and attribute
name of the read set is named in `xrGame.dll` [B10b].

Data shapes [D4b, D7, D7b]: three `game_task` elements write white space around the `=` of `id` (`id = "…"`),
which XML allows; every value element has a text (none is empty or self-closed); 52 values, all in
`tasks_deadcity.xml`, are written on lines of their own with surrounding white space, which is not part of the
value; no value other than `user_task`'s title and text has white space inside it; `map_location_hidden` is
always written `<map_location_hidden>1</map_location_hidden>`.

## 3. Finding a task by id

A task is always loaded by its id (giving a task by either path, `CGameTask:load` of API P 3.4, and restoring a
saved task, API P 6.4) [B6, B2]:

- The root's children named `game_task` are taken in document order; the first whose attribute `id` equals the
  wanted id byte for byte (case-sensitive) is the task [B2, B2b, B2c]. A `game_task` without `id` compares as the
  empty text. Of two tasks with the same id only the first is ever found; ids in an included file therefore win
  over the same id later in the document.
- Every search starts at the document root, also when an earlier load ended early [B2].
- **An id that no `game_task` has** (and the empty id, unless a `game_task` lacks `id`): the following read of the
  title starts from no element, which is a fatal error with the description `NavigateToNode failed in XML file `
  (with the trailing space) and the argument `gameplay\game_tasks.xml` [B2d]. Nothing is logged before it [B5e].
- In this edition every `game_task` has an `id`; the 164 ids are unique and of lower-case letters, digits and
  `_` [D4].

## 4. A task

| Item | Read as | Default | Meaning |
|---|---|---|---|
| attribute `id` | text | none | the task's id (section 3) |
| attribute `prio` | integer (`atoi`) | −1 | the task's priority: what it orders (the player's task list, the active task) is API P 4.1 and PD-6 |
| element `title` | text: the first `title` child's value | none (no title) | the task's title |
| elements `objective` | section 5 | none | the task's objectives, in document order; objective 0 stands for the task as a whole (API P 3.2) |

Sources: [B4, B4b]. Loading first empties the task's objective list, then appends one objective per `objective`
child [B4, B4b]; nothing else of the task (its times) is set by the file (API P 3.4).

In this edition [D5, D5b, D5c]: every task has exactly one `title` and at least one `objective`; 61 tasks have
`prio`, all decimal digits: 0 (6 tasks), 1, 2, 3 (2 each) and 49 values from 235 to 495; objectives per task:
1 (85 tasks), 2 (22), 3 (37), 4 (12), 5 (4), 6 (3), 14 (1).

**A task without `objective` children** loads with an empty list [B4b], but other parts of the program assume
objective 0 exists: giving the task raises its callback with objective 0 read from the start of the empty list
[B9b] (believed: undefined data or a crash), and rebuilding the PDA's task list is a fatal error (a failed check
that the task has an objective) [B9]. No task of this edition is such [D5c].

## 5. An objective

Each `objective` child *i* (from 0, document order) becomes objective *i* of the task, made with the defaults of a
new objective (API P 3.3: in progress, no target, shown by default, every text and list empty) and then filled
[B4b, B5, B5g]:

| Item | Read as | Default | Meaning |
|---|---|---|---|
| element `text` | the first `text` child's value | none | the objective's description |
| element `article` | the first `article` child's value; set only when it has one | none | an encyclopedia article id, added to the player's known articles when the task is given (section 6) |
| attribute `key` (of `objective`) | text; set only when present | none | the objective's article key (API P 3.3); what it selects is PD-7's |
| element `icon` | objective 0 only: section 5.1 | none | the task's picture |
| element `map_location_type` | the first one's value | none | a map spot type (section 6) |
| attribute `hint` of the first `map_location_type` | text | none | the map spot's hint |
| element `object_story_id` | the first one's value, when it has one | target none | the target object, by story id (section 6) |
| element `map_location_hidden` | presence of a value in the first one | shown by default | when the first `map_location_hidden` child has any value (also `0`), the objective is **not** shown by default: its map spot is not made when the task is given, only once the objective before it is completed (API P 4.1, 5.3). An empty `<map_location_hidden/>` has no value and changes nothing |
| elements `infoportion_complete`, `infoportion_fail`, `infoportion_set_complete`, `infoportion_set_fail` | every child of that name, in order; each entry the element's value (an element without one gives an entry with no text) | empty | the four portion lists of API P 3.3 |
| elements `function_complete`, `function_fail`, `function_call_complete`, `function_call_fail` | every child of that name, in order; each name resolved at once | empty | the four function lists of API P 3.3 (section 6) |

Sources: [B5, B5b, B5d, B5e, B5f]. The lists are read in the order of the table; elements of different names may be
interleaved, as only each name's own order is kept [B5e].

In this edition [D6, D6b, D6c, D6d, D6e, D10b, D10d]: 340 objectives; their children are `text` 313,
`icon` 268, `infoportion_complete` 214, `map_location_type` 162, `object_story_id` 162, `function_fail` 113,
`function_complete` 103, `article` 51, `infoportion_fail` 50, `map_location_hidden` 26, `infoportion_set_complete`
19, `infoportion_set_fail` 12, `function_call_complete` 4, `function_call_fail` 1; 27 objectives have no `text`.
36 objectives have `key` (values 0 to 4); the only other attributes are `icon`'s `x`, `y`, `width`, `height` (126
icons) and `map_location_type`'s `hint` (141). `map_location_type` and `object_story_id` occur together (162) or
not at all. `map_location_hidden` is on 25 objectives, all from objective 1 on; objective 5 of `mil_kill_lukash`
has it twice (only the first is read), and objective 1 of `sar_secret_lab` has it without a map spot type (so it
has no effect). Repeated list children occur on 4 objectives (`infoportion_complete`) and 3
(`infoportion_set_complete`); no objective repeats a single-valued child other than that `map_location_hidden`.

### 5.1 The icon

Only objective 0's `icon` is read; the icons of later objectives are never read (104 in this edition) [B5b, D9].
For objective 0 the first `icon` child's value is taken, and [B5b]:

1. **A texture id**: when the value is not empty and is not `ui\ui_icons_task` (compared ignoring case), it is an
   id of the texture registry (`ui-layout` 6, G3 5.3). The icon becomes that entry's texture file, and its
   rectangle the entry's x, y, width and height (from the registry's corners: x1, y1, x2 − x1, y2 − y1). The
   `icon` element's own `x`, `y`, `width`, `height` are ignored. An id the registry does not have is a fatal error
   when the task is loaded; its description ends `Can't find texture`, with the id as argument [B5c].
2. **A texture file with a rectangle**: when the value is `ui\ui_icons_task` (any case), the icon is the text as
   written and the rectangle is the `icon` element's attributes `x`, `y`, `width`, `height` (floats, 0 when
   absent).
3. **No icon**: when the value is empty or there is no `icon`, the icon stays empty and its rectangle is not set.

Every other file name is read as a texture id by rule 1 (and stops the game unless the registry has such an id).
A later objective's icon is empty and its rectangle is likewise not set: the objective's construction does not
initialise the rectangle [B5g], so its four values are **unestablished** (believed: whatever memory held; they are
saved in the record of `sav` 9.8).

In this edition [D9, D9b, D9c, D9d, D9e]: every objective 0 has an icon (164): 133 texture ids (47 distinct, all in
the registry, all from `ui_iconstotal.xml`, whose file is `ui\ui_iconsTotal`), 30 `ui\ui_icons_task` with a
rectangle (all 50 × 50, at (0, 0), (50, 50), (100, 0), (100, 50), (150, 0), (150, 50), (350, 50), (400, 50),
(450, 150) or (50, 150)), and one texture id that also has a rectangle (`bar_x16_documents`, (400, 50, 50 × 50),
ignored). `ui\ui_icons_task` is the texture `textures\ui\ui_icons_task.dds`. The later objectives' 104 icons are 95
`ui\ui_icons_task` with a rectangle and 9 texture ids (6 distinct, all registered).

## 6. References

| Reference | Element | Resolved | Owner of what it does |
|---|---|---|---|
| information portion ids | the four `infoportion_*` lists | not at load; compared or given later | `IP` 2 (holding), 3.1 (giving); API P 5.1, 5.2 |
| an encyclopedia article id | `article` | when the task is given: each objective's non-empty article that the player does not know yet is looked up among the declared articles (`[encyclopedia] files`) and added [B6b, B6c, B7] | PD-9; API P 4.1 step 4 |
| a story id | `object_story_id` | at load: the text is looked up as a name of the script class `story_ids` (spec K 4.1) and converted to an object (API P 3.4) [B5d] | API P 3.4 |
| a map spot type | `map_location_type` | when a map spot is made for the objective (on giving, when it has a target, a non-empty type and is shown by default [B6b, B6c]; or later, API P 5.3): the type is an element path from the root of `config\ui\map_spots.xml` [B8, B8b] | `hud-scope` spec 11 |
| a texture id | objective 0's `icon` | at load (section 5.1) [B5b, B5c] | PD-7 (how it is shown) |
| script functions | the four `function_*` lists | at load: each name resolved as API P 6.1 describes; written *script*`.`*function* | API P 6 |
| string ids | `title`, `text`, `hint` | not at load (section 7) | PD-7, `hud-scope` spec 11 |

In this edition [D10, D10c, D10e, D10f, D11, D12, D12b, D13]:

- Map spot types: `green_location` (128), `blue_location` (33), `crlc_mdl` (1); each is a child of
  `map_spots.xml`'s root.
- Story ids: 162 `object_story_id` elements with 102 distinct texts, all names of the `[story_ids]` section of
  `config\game_story_ids.ltx` (638 lines), so all are `story_ids` constants by spec K 4.1. The listing
  `scripts\lua_help.script` lacks two of them, `agr_doctor_spot` (350) and `escape_provodnik` (92), used by
  objective 1 of `doctor_meet` and of `yan_provodnik_task` [T3c, T3d]. The lookup is made in the class `story_ids`
  at run time, not in the listing, which no shipped binary reads [T3, T3b]; by spec K 4.1 they are constants (350
  and 92), so they find their objects like the others (API P 3.4).
- Articles: 51 `article` elements, all on objective 0, all naming declared articles.
- Information portions: one id no `[info_portions]` file declares, `sar_monolith_destory` (`infoportion_complete`
  of objective 1 of `sar_monolith_destroy`); all others are declared.
- Functions: 221 elements, each *script*`.`*function* with one dot; every one is defined in its script (API P 6.3).

## 7. Texts

- The title, an objective's description and a map spot's hint are kept as written (after the white-space rule of
  section 2) [B4, B5, B5d]. **Believed**: where they are shown, they pass through the string table's lookup
  (`text-and-fonts` 1.4), so a string id shows its string and any other text shows itself; this is PD-7's
  (tasks tab) and `hud-scope` spec 11's (map spot hints) to establish.
- In this edition [D8, D8b, D10c]: 97 titles are not string ids: the 84 vendor tasks' `title` and 13 others
  (`My map task`, `bar_dolg_svoboda_leader_kill_quest`, `bar_dolg_test_quest`, `cit_doctor_escape_task`,
  `cit_doctor_weapon_task`, `cit_killers_base_location`, `cit_killers_documents`, `task_1`, `task_1_title`,
  `task_2`, `task_2_title`, `task_3`, `task_3_title`); 118 objective texts are not: 84 `objective` and 34 others;
  15 hints (13 distinct) are not.
- **The vendor tasks**: every task of `game_tasks_by_vendor.xml` (84) has the title `title` and one objective with
  the text `objective`. `task_manager.script` loads them by id and then replaces the title and adds an objective of
  its own with a description [D8b, D15].

## 8. Who names task ids; `user_task`

- **Information portions**: 79 `task` children of `info_portion`s name 73 distinct ids, of which 68 are tasks
  [D14, D14b]; the other 6 references (5 ids) are in `IP` 8 and section 9 here.
- **Scripts**: `task_manager.script` loads, for each of the 148 sections listed in `[list]` of
  `config\misc\task_manager.ltx`, the id *type*`_`*parent* (or *type* when the section has no `parent`): 32
  distinct ids [D15]. All but one are tasks of `game_tasks_by_vendor.xml`; the exception is `storyline`, the id of
  the 57 sections of type `storyline`, which no `game_task` has. Whether the script ever loads a `storyline`
  section's id is **unestablished** here (believed not: the script handles that type in its reward path); if it
  did, section 3's fatal error would follow. The only literal task ids in scripts are `_test.script`'s `task_3` and
  `artefact`, both tasks; `_test.script` is not loadable [D16c].
- **The test tasks**: of `pl_task_1` … `pl_task_3` and `task_1` … `task_3` (the tasks of `game_tasks.xml` itself),
  only `pl_task_1` is named, by the information portion `test_1` [D16d].
- **`user_task`**: a task with no `prio`, the literal title `My map task` and one objective with the literal text
  `user defined map location` and the icon `ui\ui_icons_task` at (350, 50, 50 × 50) [D16]. No shipped binary,
  script, information portion or task-manager section names it; the only related name in the data is the hint id
  `pda_edit_user_task_btn_hint` of `config\ui\job_item.xml` [B10, D16b]. It is therefore never given in the
  shipped game; it loads like any other task if an id reference names it. **Believed** (from its texts and the
  `notused_task_user_item` layout element, `pda-scope` 1.1): a leftover of a player-made map task the shipped PDA
  does not offer.

## 9. Missing and broken references

| Reference | What the program does | In this edition |
|---|---|---|
| a task id no `game_task` has (portion `task` child, `CGameTask:load`, a saved task, a script's computed id) | when the task is loaded: fatal error `NavigateToNode failed in XML file ` with `gameplay\game_tasks.xml` (section 3). A portion's `task` child naming a task the player already has is skipped before loading (`IP` 3.4 step 2) [B6] | 6 portion references, 5 ids: `gar_help_tunnel_newbie`, `bar_kill_professor`, `mil_test_task`, `rad_find_stalkers` (2), `rad_find_treasurer` [D14]; the computed id `storyline` (section 8) [D15] |
| a texture id not in the registry (objective 0's icon) | when the task is loaded: fatal error ending `Can't find texture`, the id as argument (5.1) | none [D9c] |
| an article id not declared | when the task is given and the player does not know the article: one log line `[`*n*`]=[`*id*`]` per declared article, then fatal error `item not found, id` with the id [B6b, B6c, B7] | none [D12] |
| a map spot type `map_spots.xml` does not have | when a map spot of it is made (section 6): fatal error `XML node not found in file map_spots.xml` with the type as argument [B8, B8b] | none [D10] |
| a story id `story_ids` lacks | at load the target is the object with story id 0 (API P 3.4, **believed**); a known story id that no object has gives no target (API P 3.4), so no map spot is made | none in `[story_ids]` [D10e] |
| an information portion not declared, in `infoportion_complete` or `infoportion_fail` | never held (`IP` 2), so the list's "all held" never holds and the list never applies | `sar_monolith_destory` [D11] |
| the same, in `infoportion_set_complete` or `infoportion_set_fail` | when the objective's state changes and the portion is given: fatal error (`IP` 3.1, 8) | none [D11] |
| a script function that does not resolve | kept as an entry that is never called; nothing is written (API P 6.1, 6.2) | none [D13] |
| a title, text or hint that is not a string id | believed shown verbatim (section 7) | 97 titles, 118 texts, 15 hints [D8, D10c] |
| an element of a list without a value | an entry with no text [B5f]; what it does when used is **unestablished** (believed: a portion entry is never held; an empty function name never resolves) | none [D7] |
| a task without objectives | section 4 | none [D5c] |

## 10. The saved fields

A given task is saved as the task record of `sav` 9.8, and on loading a save it is made again from this file by its
id and then overwritten from the record (API P 6.4); so every saved task id must still be a `game_task` id (section
3). The record's fields come from the file as follows (the record's order and types are `sav` 9.8's): task id ←
`id`; title ← `title`; per objective: text ← `text`, map location type ← `map_location_type`, object id ← the
target found from `object_story_id`, map location hidden ← `map_location_hidden` (**Disputed in review:** the
record's byte is the objective's flag shown by default, not a "hidden" flag: 1 when the objective is shown by
default, 0 when its first `map_location_hidden` child has a value), map location hint ← `hint`,
icon texture and icon rectangle ← objective 0's `icon` (5.1; later objectives' values are those of 5.1's last
paragraph), article ← `article`, the four portion lists ← the four `infoportion_*` lists. The record's function
lists carry only script-added names, not the file's functions (API P 6.4). The priority (`prio`) and the article
key (`key`) are not fields of the record as `sav` 9.8 states it; how they come back on loading is through the
re-made task (API P 6.4) [B4, B5].

## 11. Worked example: `esc_help_wounded_from_raid`

In `tasks_escape.xml` [D18]:

- `game_task id="esc_help_wounded_from_raid" prio="485"`, title `esc_help_wounded_from_raid`, three objectives.
- Objective 0: text `esc_help_wounded_from_raid_0`; icon `ui_iconsTotal_esc_help_wounded_from_raid`, a texture id
  (5.1 rule 1), registered in `ui_iconstotal.xml` at x 83, y 188, width 83, height 47, so the icon is
  `ui\ui_iconsTotal` with that rectangle; `function_complete` `escape_tasks.task_fox_complete`;
  `infoportion_set_complete` `garbage_meetstalker_start`; article `esc_fox_help`.
- Objective 1: text `esc_help_wounded_from_raid_1`; map spot type `green_location` with hint `esc_fox`, target the
  object with story id `Escape_stalker_from_raid`; `infoportion_complete` `escape_fox_heal`; `infoportion_fail`
  `esc_dogs_return`; no icon read.
- Objective 2: text `esc_help_wounded_from_raid_2`; the same map spot type, hint and target;
  `infoportion_complete` `escape_stalker_done`.

Giving it adds the article `esc_fox_help` (if not known) and, objectives 1 and 2 being shown by default with a
target and a type, a `green_location` spot for that target (API P 4.1). Every element and attribute it uses is
covered by sections 4 and 5.

## 12. Unestablished

- The four values of an icon rectangle the file does not set (objective 0 without icon, every later objective;
  section 5.1).
- What follows giving a task without objectives other than the PDA's failed check (section 4).
- Whether `task_manager.script` ever loads the id `storyline` (section 8).
- What a list entry without text does when the list is used (section 9).
- That titles, texts and hints are shown through the string table (section 7; believed).
- The meaning of the article key (`key`), PD-7's.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd`; binaries `bin\xrGame.dll` and `bin\xrXMLParser.dll` (and the other shipped binaries' strings).
- Data examined: the winning copies of `config\` and `scripts\` as extracted for the approved `pda-scope`: the task
  file and its includes, the information-portion, encyclopedia, texture-description, map-spot, story-id and
  string-table files, `config\misc\task_manager.ltx` and the scripts.
- Analysis: static analysis (decompilation with Ghidra, headless and read-only) of the game library's task loader,
  the two task-giving paths, the article and map-spot lookups, the texture registry lookup and the PDA's task list,
  and of the XML reader's lookups; printable-string scans and constants read from the binaries; parsing and counting
  of the data. No program was executed; the game was not run.
- Checks: `checks/game-tasks-format/c_data.py` and `c_bin.py`, run with `python3 -I` (`run_all.py` runs both), with
  the `dialogue-scope`, `dialog-files` and `pda-scope` helpers; all pass. Section 6's story-id lookup:
  `checks/spec-conflicts-1973-1978/c_tasks.py` (revised 2026-12-02); all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- A wanted task id that is no text at all (as opposed to the empty text), e.g. an information portion's `task` child without a value: section 3 does not say what the search does; the comparison is made against no text, so a memory fault rather than the `NavigateToNode` fatal error is possible, and neither is established.
