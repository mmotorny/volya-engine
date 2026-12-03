# PDA contacts tab

Functional specification of the contacts tab of the PDA window of S.T.A.L.K.E.R.: Shadow of Chernobyl
(Russian edition) in the single-player game: its layout, the list of contacts and what each row shows, the
online mark, the details pane, selecting a contact, and how the list follows the PDA's contacts as they come
and go. It is PD-13 of `docs/behavior/pda-scope.md` (cited as `scope`); the scope's "Gaps found in review"
apply, and the one naming PD-13 (the script constant `PDA_CONTACTS_WND_CONTACT_SELECTED`) is answered in 6.3.

Builds on these approved specifications without repeating them:

- `docs/behavior/pda-window.md` (cited as `window`): the window, its tabs (tab 3 is this one), switching to
  it, the portion `ui_pda_contacts` it gives, the action `contacts` and the tutorials that open it;
- `docs/behavior/pda-controls.md` (cited as `controls`): frame windows (2), frame lines (3), animated
  pictures (7), the tab's elements and the windows they are attached to (8, "Contacts"), scroll views and
  the `pda` scroll bar (11);
- `docs/behavior/character-ratings.md` (cited as `ratings`): the character panel (3), its filling (3.2), its
  update with the relation and the dead character's picture (3.3), the texts of rank, reputation, community
  and relation (2);
- `docs/behavior/sound-notifications.md` (cited as `notif`): the player's PDA, on and off (3.2), its scheduled
  update and range test (3.3), its contact list and contact test (3.4), the new-contact report (4.1), and its
  "Gaps found in review" (the second list of living contacts, here the **living-contact list**);
- `docs/formats/ui-layout.md` (cited as `layout`): rectangles relative to the parent (4.1), drawing order
  (4.3), statics and picture geometry (5.3), the `text` child (7.1), scroll-list attributes (9.1);
- `docs/formats/text-and-fonts.md` (cited as `text`): the string-table lookup (1.4);
- `docs/behavior/options-screens.md` (cited as `options`): the scroll view (4.7) and scroll bar (4.8);
- `docs/behavior/save-load-screens.md` (cited as `saveload`): mouse presses and the double click (3.1);
- `docs/behavior/character-identity.md` (cited as `identity`): the supplies step that gives every stalker and
  trader a PDA whose original owner is itself (4.1);
- `docs/behavior/player-state.md` (cited as `pstate`): the inventory slots, the PDA in slot 7 (3.3).

Conventions:

- Coordinates are units of the 1024 × 768 UI space (`layout`). "The tab" is the contacts tab's window;
  "the player's PDA" is the item in the player character's slot 7 (`pstate` 3.3). A **row** is one entry of
  the contact list shown by the tab.
- Statements are static (read from the program and the data); nothing was measured in a running game.
  **Believed** marks an inference with its reason; **unestablished** marks what could not be settled.
- Every statement carries the id of its check in brackets: `D…` = `c_data.py`, `S…` = `c_static.py`, both in
  `checks/pda-contacts/` of the dirty workspace.

## 1. Names covered

The scope's PD-13 row has 17 names, each used here [D15]:

| Names | Where |
|---|---|
| `pda_contacts_new.xml`, `file:pda_contacts_new.xml`, `<detail_list>@pda_contacts_new` | 2.1, 7 |
| `pda_character.xml`, `file:pda_character.xml`, `<name_static>`, `<icon_static>`, `<community_caption>`, `<community_static>`, `<reputation_caption>`, `<reputation_static>`, `<relation_caption>`, `<relation_static>`, `<rank_caption>`, `<rank_static>` (of `pda_character`) | 2.2, 4.4 |
| `pda_char_auto_statics`, `<pda_char_auto_statics>@pda_character` | 2.2, 8 |

## 2. Layout

### 2.1 The tab (`config\ui\pda_contacts_new.xml`)

The tab is built once, with the PDA window, in the single-player game (and with no game type), from
`config\ui\pda_contacts_new.xml`; a missing file fails a check (`xml file not found`) [S1, S2]. The file has
no `_16` variant, so it is read at every screen shape [D10]. Its root elements, in file order [D1]:
`main_wnd`, `left_frame_window`, `left_frame_line`, `right_frame_window`, `right_frame_line`, `list`,
`detail_list`, `a_static`, three `left_auto_static`, three `right_auto_static`.

| Element | Rectangle (relative) | Parent (`controls` 8) | Absolute top-left | Content |
|---|---|---|---|---|
| `main_wnd` | (110, 90) 761 × 475 | the PDA background (`window` 2.1) | (113, 110) | the tab's own rectangle [D2] |
| `left_frame_window` | (0, 0) 448 × 475 | the tab | (113, 110) | frame window, base `ui_pda_frame_sub` (`controls` 2) [D2] |
| `left_frame_line` | (8, 17) 434 × 27 | `left_frame_window` | (121, 127) | frame line `ui_string_02` (`controls` 3) with the title below [D2] |
| its `title` | (10, 1) 435 × 18 | `left_frame_line` | (131, 128) | the text of the id `Contacts`, «Контакты», font `letterica25`, colour (255, 255, 250) opaque [D2, D13] |
| `right_frame_window` | (463, 0) 298 × 475 | the tab | (576, 110) | frame window, base `ui_pda_frame_sub` [D2] |
| `right_frame_line` | (8, 17) 284 × 21 | `right_frame_window` | (584, 127) | frame line `ui_string_03`, no title [D2] |
| `list` | (20, 53) 422 × 416 | `left_frame_window` | (133, 163) | the contact list: a scroll view (section 5) [D3, S2] |
| `detail_list` | (20, 48) 272 × 421 | `right_frame_window` | (596, 158) | the details pane: a scroll view, always empty (section 7) [D3, S2] |
| `a_static` | (395, −3) 32 × 32 | `left_frame_line` | (516, 124) | animated picture `ui\ui_pda_anims_03` (`controls` 7) [D4] |
| `left_auto_static` × 3 | (8, 53) 4 × 400; (416, 53) 4 × 400; (14, 53) 405 × 2 | `left_frame_window` | | `ui\ui_pda_vertical_line_r_l`, `ui\ui_pda_vertical_line_r_r`, `ui\ui_pda_horizontal_line` (stretched) [D4] |
| `right_auto_static` × 3 | (8, 52) 4 × 420; (269, 52) 4 × 420; (8, 48) 262 × 2 | `right_frame_window` | | the same three pictures [D4] |

Absolute positions are the tab's (113, 110) plus the relative offsets of the chain of parents [D5]. The
lines' pictures are drawn as `controls` 1 states (the vertical ones at their pixel size).

`list` has `always_show_scroll="1"`, `can_select="1"`, `scroll_profile="pda"` and no indents, interval,
`inverse_dir` or `flip_vert`; `detail_list` has `always_show_scroll="1"`, `left_ident="5"` (no layout effect,
`layout` 9.1), `scroll_profile="pda"` and no `can_select`; neither has `text` children [D3].

### 2.2 A row (`config\ui\pda_character.xml`)

Each row is read from `config\ui\pda_character.xml` when it is made (4.3); a missing file fails a check
(`xml file not found`) [S13]. The file has no `_16` variant [D10]. A row is a window (0, *y*) 422 × 85 in
the list (the list's width, a fixed height of 85; *y* from section 5) [S10, D3]. It holds, attached in this
order [S13]:

1. a **character panel** (`ratings` 3.1), at (0, 0) and as large as the row, read from the same file;
2. when the file has a `mask_frame_window` element, a frame window read from it (the shipped file has none)
   [D9, S13];
3. the `auto_static` children of the root element `pda_char_auto_statics`, each read as a static, named
   `auto_static_0`, `auto_static_1`, … in order and attached to the row (section 8) [S13, D8].

So the statics of 3 are drawn over the panel (`layout` 4.3). The elements of the shipped file (relative to
the row) [D6, D7, D8]:

| Element | Rectangle | Content |
|---|---|---|
| `name_static` | (0, 0) 260 × 18 | the name; text at (16, 0), `letterica18`, (225, 225, 250) |
| `icon_static` | (295, 5) 98 × 64 | the picture |
| `community_caption` | (0, 20) 240 × 15 | `ui_st_community` «группа» |
| `community_static` | (85, 20) 240 × 15 | the community |
| `reputation_caption` | (0, 34) 240 × 15 | `ui_st_reputation` «репутация» |
| `reputation_static` | (85, 34) 240 × 15 | the reputation |
| `relation_caption` | (0, 48) 240 × 15 | `ui_st_relation` «отношение» |
| `relation_static` | (85, 48) 240 × 15 | the relation |
| `rank_caption` | (0, 62) 240 × 15 | `ui_st_rank` «ранг» |
| `rank_static` | (85, 62) 240 × 16 | the rank |
| `pda_char_auto_statics`: `auto_static` | (5, 5) 10 × 10 | `ui\ui_pda_contacts_online`, the online mark (section 8) |
| `pda_char_auto_statics`: `auto_static` | (0, 85) 395 × 3, `stretch="1"` | `ui\ui_pda_horizontal_line`, the separator |

All captions and values use `letterica16`; captions (128, 128, 128), values (150, 150, 180), all opaque
[D7]. The caption texts are the string-table texts of their ids [D13]. The file has no `biography_list`
[D9]. Picture sizes (`layout` 5.3): `ui_pda_contacts_online` is 16 × 16 pixels and has no `stretch`, so the
mark is drawn 16 × 16 units at (5, 5), over the first units of the name, whose text starts at x 16 [D11];
the separator is stretched to 395 × 3 and lies just below the row's 85 units, at the top of the next row's
place [D8, D11].

## 3. Building

When the tab is built (2.1) its list and details pane are empty and its **reload mark** is clear [S1]. The
list gets rows only by a reload (4.2). Reading the layout is not repeated later [S1].

## 4. Which contacts are listed

### 4.1 The reload mark

The tab keeps one reload mark. It is **set** by [S3, S4, S5]:

1. **a new contact** reported to the player character (`notif` 4.1), in a single-player game (or with no
   game type), after the HUD's notification;
2. **a contact gone** reported to the player character (`notif` 4.2), in any game type;
3. **a reset of the in-game interface**: the single-player interface resets the PDA window, which resets each
   of its tabs; this tab's reset sets the mark. When the interface is reset is **unestablished** (outside
   this specification).

1 and 2 set it only while the in-game interface is the single-player one [S3]. Nothing else sets it [S5]:
in particular not a contact dying (which makes no report, `notif` 4.2), the PDA being switched on or off,
the tab being shown, or the window opening.

### 4.2 The reload

At each update of the tab (believed: every frame while the PDA window is open with this tab active, as a
window updates only its shown children [S22] and the tab is attached only while active, `window` 3.3), when
the reload mark is set [S6]:

1. the list and the details pane are emptied (their rows removed) and each is scrolled to its start [S6,
   S23];
2. the player's PDA is looked for: the item in the player character's slot 7 [S6, S7]. If there is none, the
   update ends here: the mark stays set, and the tab's elements are **not updated** this frame (so, for
   example, the animated picture does not advance and the rows' panels are not updated) [S6];
3. otherwise, for each entry of that PDA's **living-contact list**, in its order: the entry's own slot-7
   item is taken, when it has one [S8];
4. for each item taken, in that order, a row is added at the end of the list (4.3) [S6, S10];
5. the mark is cleared, and the tab's elements are updated as usual [S6].

The **living-contact list** is the PDA's contact list (`notif` 3.4) filtered to the contacts whose health is
> 0, in the contact list's order; it is rebuilt right after each range test of the PDA's scheduled update
(`notif` 3.3) [S9]. The order of the contact list itself is **unestablished** (believed: the range test
appends new contacts and keeps the others' order).

### 4.3 A row's character

A row is made for a slot-7 item *P* (a PDA, believed: only PDAs go to slot 7, `device_pda` has `slot` 7 [D14])
[S10]:

1. the row is set up as in 2.2, at (0, 0) with the list's width and height 85, and added to the list's
   items [S10, S13];
2. the **owner** is the level object whose id is *P*'s original owner (`notif` 3.2), taken as an object
   with an inventory [S11];
3. the row's character panel is filled (`ratings` 3.2) with the owner's object id [S12].

When no level object has that id, or the object has no inventory, the program reads through no object:
**believed** an access fault (static only) [S11, S12]. Since every stalker and trader gets a PDA whose
original owner is itself (`identity` 4.1), a row normally shows the contact carrying the PDA; a contact
carrying another character's PDA in slot 7 is shown as that PDA's original owner [S8, S11].

### 4.4 What a row shows

The panel of `ratings` 3 with the layout of 2.2 [S13]: the name, the picture, the community, the
reputation and the rank set when the row is filled (`ratings` 3.2), and the relation to the player and the
dead character's picture colour set by the panel's updates (`ratings` 3.3; the first one in the same frame
as the reload, as the panel requests a refresh when filled and the tab's elements are updated after the
rows are added [S6]). The online mark and the separator are section 8's.

### 4.5 Consequences

- Listed: the contacts that were alive at the PDA's last range test and carry an item in slot 7, as of the
  last reload [S6, S8, S9]. A contact without a slot-7 item is not listed, though it is a contact
  (`notif` 3.4) [S8].
- The list is rebuilt only when the mark is set: a contact that dies stays listed until the next reload
  (its picture colour changes by `ratings` 3.3 while it is shown); it is gone from the next reload [S5, S9].
- The list changes only while the tab is shown: a new or gone contact while the PDA is closed or another tab
  is active is shown at the tab's next update while shown [S6, S22].
- Without an item in the player's slot 7, a set mark empties the list at every update and keeps it empty
  [S6]; with the mark clear the list keeps its rows.
- The player character is never listed: it fails the contact test of its own PDA (`notif` 3.4).
- After a reload no row is selected (rows are made unselected) and the list is at its start [S6, S23].

## 5. The list

The list is a scroll view (`controls` 11, `options` 4.7, 4.8) with the `pda` scroll bar, always shown [D3].
Rows are placed top to bottom in the order added (4.2): row *j* (0-based) at y = 85 *j* (`layout` 9.1 with
no indents and no interval) [D3, S10]. The view is 416 high, so four rows and 76 units of a fifth are seen
at once [D16]; the rest is reached by the wheel, the scroll bar or dragging (`options` 4.7).

## 6. Selecting a contact

### 6.1 Input

A **left-button press** (code 337) over a row selects it; the press is taken [S14]. A press delivered as a
double click (`saveload` 3.1: a left press less than 250 ms after the previous one) does not select [S15].
Right and middle presses do nothing [S14, S15]. No key does anything in the tab: its keyboard handling is
that of a plain window [S21].

### 6.2 Effect

Selecting a row makes it the list's selected row and every other row unselected (the list has
`can_select="1"`) [S14, D3]. Then, for the selected row [S16]:

1. the details pane is emptied and scrolled to its start (it is always empty already, section 7);
2. the record of the panel's character (`ratings` 3.2) is looked up and read into a character description,
   which is then discarded.

Nothing visible changes: the selected state is not drawn (believed: the row draws and updates as a plain
window, which reads no selection [S19]), and nothing else in the program uses the selected contact (the
program's look-ups of a list's selected item are all outside this tab [S18]). Selecting the already
selected row repeats 1 and 2.

When the panel's character has no record (its id was cleared by the panel's update, `ratings` 3.3, or the
record is gone), step 2 reads through no record: **believed** an access fault (static only) [S16]. Whether
this can happen in play (a row whose character left the level being pressed before the next reload) is
**unestablished**.

### 6.3 No message

Selecting sends no message to the tab's owner or to scripts: the message number 51 that the script API
lists as `PDA_CONTACTS_WND_CONTACT_SELECTED` is used by no code of the tab or its rows; only the script
enumeration names it [S17] (agreeing with `window` 9).

## 7. The details pane

`detail_list` is a scroll view with the `pda` scroll bar, always shown [D3]. It is **always empty**: nothing
adds to it; it is emptied (and scrolled to its start) when the tab is shown, at each reload and at each
selection [S6, S16, S20]. So the right half of the tab shows its frame, its untitled frame line, its three
lines and the empty pane with its scroll bar.

## 8. The online mark

Every row has the online mark `ui\ui_pda_contacts_online` (16 × 16, 2.2) at the same place; it is an
ordinary static, shown on every row whatever the character's state [S13, D8]. The data also has
`textures\ui\ui_pda_contacts_offline.dds` (16 × 16), which no layout file, script or the game library names:
it is never shown [D11, D12].

## 9. Opening, tabs and portions

Opening the PDA on this tab (the action `contacts`, default key `kH`), switching to it, the information
portion `ui_pda_contacts` and the tutorials' `pda_contacts` are `window`'s (3.3, 4, 7, 8). When the tab is
shown, the details pane is emptied (7) [S20]; the list is not changed by showing.

## 10. Worked example

A New Game on the first level: the player's PDA is on from the start and finds the trader and stalkers near
the player at its first range test (`notif` 5.2, believed). Each new contact sets the reload mark (4.1). When
the player then opens the PDA with `kH`, the tab's first update rebuilds the list: one row for each of those
contacts still alive and carrying a PDA in slot 7. The trader's row (`ratings` 3.4) shows his name,
«Торговец», «нейтрал» (reputation) and «опытный» (rank), and after the panel's first update «нейтрал» in grey
as the relation; the online mark at its top left and a separator below. Pressing his row changes nothing on
screen.

## 11. Unestablished and believed

- When the in-game interface is reset (4.1).
- The order of the PDA's contact list (4.2; believed: new contacts appended, the others' order kept).
- That the tab is updated every frame while shown (4.2, believed).
- That only PDAs go to slot 7 (4.3, believed).
- The access faults of 4.3 and 6.2 (believed from the static reading); whether 6.2's can happen in play.
- That the selected state is not drawn (6.2, believed).
- Not measured: everything; in particular the rows' order and look, the reload timing, the empty details
  pane.

## Provenance

- Date: 2026-12-02. Game: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), owned by the user;
  data from `gamedata.db0`–`gamedata.dbd` resolved by archive precedence with the project's archive tool
  (`checks/pda-contacts/extract.py`).
- Data examined: `config\ui\pda_contacts_new.xml`, `config\ui\pda_character.xml`, the string tables of
  `config\localization.ltx`, `config\system.ltx` (`device_pda`), the shipped scripts and configuration files
  (searched), the DDS headers of `textures\ui\ui_pda_contacts_online.dds`, `ui_pda_contacts_offline.dds`,
  `ui_pda_horizontal_line.dds`, the archive listing.
- Binary analysis: static analysis with Ghidra (headless; disassembly and decompilation) of the shipped
  `bin\xrGame.dll`: the tab's construction, update, showing and reset; the rows' set-up, filling and mouse
  handling; the scroll view's selection, emptying and attribute reading; the window mouse dispatch; the
  player character's new-contact and contact-gone handlers; the PDA's scheduled update, living-contact list
  and original owner; the in-game interface's and the PDA window's reset; printable-string searches of
  `bin\xrGame.dll`. Constants read from the file bytes.
- Execution: none.
- Checks: `checks/pda-contacts/c_data.py`, `c_static.py` (run with `python3 -I`; `run_all.py` runs them),
  with `extract.py` and `ghidra.py` (with `gh.py`) re-creating the data and the Ghidra dumps they read.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- The living-contact list is also rebuilt when the PDA leaves the level (after its contact list is emptied, so it becomes empty), not only after each range test as 4.2 states; what this does to the tab when the player's PDA leaves the level is not stated.
