# Character ratings shown

How S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition) turns a character's rank, reputation, community and
relation to the player into the texts and pictures the PDA shows: the name tables `rating_names`,
`reputation_names` and `goodwill_names` of `game_relations.ltx`, the community names and positions and their
string ids, the character panel that shows them (name, picture, rank, community, reputation, relation), the
statistics tab's reputation and community-relation conversions, and the unknown cases. This is PD-14 of the
approved scoping specification `docs/behavior/pda-scope.md` (cited as `scope`); its "Gaps found in review" apply.
It does not cover how the values change (`characters-scope` CH-3, CH-4; spec Q), nor where each tab places its
panel (PD-13 contacts, PD-15 ranking, PD-17 statistics).

Builds on (not repeated here):

- `docs/formats/ltx-config.md` (the system configuration and its sections), `docs/formats/text-and-fonts.md`
  (cited as `text`; 1.4 the string-table lookup: a missing id gives the id itself), `docs/formats/ui-layout.md`
  (layout files, text elements, colours).
- `docs/behavior/script-api-relations-community-and-ranking.md` (cited as Q: 2.2 the relations registry and its
  personal and community goodwill, 2.3 the relation tables, 4.4 the attitude, 5 rank, reputation and community,
  5.4 how scripts change them on both the online object and its simulation object).
- `docs/behavior/character-identity.md` (cited as `identity`: 1.1 the values of a character's simulation object and
  the **unset** values, 1.3 the community list and a community's **position**, 5 what fills them),
  `docs/formats/character-descriptions.md` (CH-1: a specific character's `icon`), `docs/formats/sav.md` (7.4 the
  Trader-like and Creature blocks).

Conventions:

- "The game library" is `bin\xrGame.dll` (6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`) [R-1].
- `game_relations.ltx` is `config\creatures\game_relations.ltx`, read as part of the system configuration
  (`ltx-config`); its values below are measured. Layout files are in `config\ui\`, string tables in
  `config\text\rus\` (`text` 1).
- The **text of** an id is its string-table lookup (`text` 1.4).
- A character's **record** is its simulation object's Trader-like block (`sav` 7.4; `identity` 1.1): character name,
  specific character, community position, rank, reputation. **Unset** values are `identity`'s: community −1, rank
  and reputation −2,147,483,647.
- Colours are given as (alpha, red, green, blue), each 0 … 255.
- **Fatal** means a failed check after which the program ends; a **failed check** whose consequence is not stated is
  believed fatal, as in Q (no binary was run).
- Each fact is **static** (from static analysis of the game library), **measured** (from game data), **believed**
  (inferred; the reason is given) or **unestablished**.

**Checks.** Every claim carries a tag [R-*n*]. The checks are one script in the dirty workspace,
`checks/character-ratings/run_all.py` (`python3 -I run_all.py`), with `extract.py` (the data files, winning copies of
the 14 archives) and `gh.py` (read-only headless static analysis evidence) beside it; the name facts [N1 – N5] are
`checks/name-shown/run_all.py` (`python3 -I run_all.py`). All checks pass (52 and 5 PASS lines, 0 failures).

## 1. Names covered

The scope's PD-14 row has 24 names, all named in the game library [R-2]:

| Names | Where specified |
|---|---|
| `rating_names`, `reputation_names`, `goodwill_names` | section 2 |
| `rank_static`, `rank_caption`, `community_static`, `community_caption`, `reputation_static`, `reputation_caption`, `relation_static`, `relation_caption` | the character panel, section 3 |
| `game_relations`, `communities_relations`, `rank_relations`, `reputation_relations`, `monster_relations`, `goodwill`, `relation` | Q 2.3, 4 (`relation` and `goodwill` are also script members there); the attitude terms used in 4 |
| `character_community`, `character_rank`, `character_reputation` | Q 5 (the script members reading the values shown here) |
| `community`, `rank`, `reputation` | the specific character's elements (CH-1; `identity` 1.2), which give the values shown |
| `rank_name` | not shown in this game mode: the game library reads it only in the multiplayer ranks, with `rank_%d` sections, `rank_aquire_money` and `mp_your_rank` [R-2b] |

`goodwill` is also an integer element of dialogue phrases (default −10,000), which is the dialogue specs' [R-2d].

## 2. The name tables

### 2.1 Loading (static)

The program keeps three **name tables**, built together, once, the first time any of them is looked up: from
`[game_relations] reputation_names`, `rating_names` and `goodwill_names` of the system configuration [R-3, R-4b].
Each value is split at commas into items, blanks around an item removed (believed: the item reader is called with
its trimming option) [R-3b, R-3e]:

1. The number of items must be odd; an even number fails a check (`there're must be an odd number of elements`)
   [R-3b].
2. The items are taken as pairs (name, number) from the first. A running **number** starts at 0. For each pair the
   item after the name is read as an integer in the C `%i` form (decimal; `0x` hexadecimal; a leading `0` octal) into
   the running number; when it does not start with a number the running number is kept. The last name, which has
   no item after it, takes the running number plus 1 [R-3c].
3. Each (number, name) is put into a table ordered by number; when the number is already there, nothing is put in,
   so the first name with a number wins (believed: an ordered map with unique keys) [R-3d].

This differs from Q 2.3's reading of the lists `rating` and `reputation`, where a name without a number gets 0.

### 2.2 Lookup (static)

The **category** of a value *v* in a name table is the name of the first entry (in number order) whose number is
greater than *v*; when no entry's number is greater, the last entry's name [R-4]. The shown text is the text of the
category's name.

### 2.3 In this edition (measured)

| Table | As loaded (number: name) [R-5] | Categories [R-5b] |
|---|---|---|
| `rating_names` | 300 `novice`, 600 `experienced`, 900 `veteran`, 901 `master` | below 300 `novice`; 300 … 599 `experienced`; 600 … 899 `veteran`; 900 and above `master` |
| `reputation_names` | −1000 `terrible`, −150 `very_bad`, −50 `bad`, 50 `neutral`, 150 `good`, 1000 `very_good`, 1001 `excellent` | below −1000 `terrible`; −1000 … −151 `very_bad`; −150 … −51 `bad`; −50 … 49 `neutral`; 50 … 149 `good`; 150 … 999 `very_good`; 1000 and above `excellent` |
| `goodwill_names` | −400 `enemy`, 500 `indifferent`, 501 `friendly` | below −400 `enemy`; −400 … 499 `indifferent`; 500 and above `friendly` |

`rating_names` and `reputation_names` have the same items as `rating` and `reputation` (Q 2.3), and the numbers of
`goodwill_names` equal the attitude thresholds `attitude_neutal_threshold` −400 and `attitude_friend_threshold` 500
[R-5d]. The unset value −2,147,483,647 gives `novice`, `terrible` and `enemy` [R-5c].

The texts [R-6]:

| Id | Text | Id | Text | Id | Text |
|---|---|---|---|---|---|
| `novice` | «новичок» | `terrible` | «ужасно» | `enemy` | «враг» |
| `experienced` | «опытный» | `very_bad` | «оч. плохо» | `indifferent` | «нейтрал» |
| `veteran` | «ветеран» | `bad` | «плохо» | `friendly` | «друг» |
| `master` | «мастер» | `neutral` | «нейтрал» | | |
| | | `good` | «хорошо» | | |
| | | `very_good` | «оч. хорошо» | | |
| | | `excellent` | «отлично» | | |

### 2.4 Community names (measured)

A community is shown as the text of its name in the community list (`identity` 1.3). The 15 names in position
order and their texts [R-6b]:

| Position | Name | Text | Position | Name | Text |
|---|---|---|---|---|---|
| 0 | `actor` | «Одиночка» | 8 | `dolg` | «Долг» |
| 1 | `actor_dolg` | «Долг» | 9 | `freedom` | «Свобода» |
| 2 | `actor_freedom` | «Свобода» | 10 | `bandit` | «Бандит» |
| 3 | `stalker` | «Одиночка» | 11 | `zombied` | «зомби» |
| 4 | `monolith` | «Монолит» | 12 | `stranger` | no entry: shown as `stranger` |
| 5 | `military` | «Военный» | 13 | `trader` | «Торговец» |
| 6 | `killer` | «Наемник» | 14 | `arena_enemy` | «Наемник» |
| 7 | `ecolog` | «Эколог» | | | |

A position outside the list (−1, unset, or any other) is fatal: `item by index not found in section %s, line %s`
[R-8g].

## 3. The character panel

### 3.1 Elements (static)

A **character panel** is built from a layout file whose root has these elements, each optional and read only when
present, in this order: `icon_static`, `name_static`, `rank_static`, `rank_caption`, `community_static`,
`community_caption`, `reputation_static`, `reputation_caption`, `relation_static`, `relation_caption`,
`biography_list` [R-7]. The layout file is read from the game configuration's `ui` folder; a missing file fails a
check (`xml file not found`) [R-7b]. The **captions** are ordinary layout texts; the shipped ones are
`ui_st_rank` «ранг», `ui_st_community` «группа», `ui_st_reputation` «репутация», `ui_st_relation` «отношение» [R-6c,
R-12d]. The name field and the four value fields are given two further display settings by the program (the same
for the four values, another pair for the name), whose effect is **unestablished** [R-7c].

The panels with these layouts (measured; static: which window reads which file) [R-12, R-12c]:

| Layout (and its `_16` variant, same elements) | Used by | Elements |
|---|---|---|
| `pda_character.xml` | each item of the PDA's contacts list (PD-13) | name, icon, community, reputation, relation, rank, with captions |
| `stalkers_ranking_character.xml` | the ranking tab's selected character (PD-15) | icon, rank, community, relation, with captions; `_biography_list` (not read: the program reads `biography_list`) |
| `pda_dialog_character.xml` | the statistics tab, filled with the player (PD-17) [R-12b] | icon, rank, reputation, community, with captions |
| `trade_character.xml` | outside the PDA: the windows of `trade.xml`, `talk.xml` and `carbody_new.xml` | icon, name, rank, community, relation, with captions |

**Disputed in review:** not every layout has a `_16` variant: `pda_character.xml` has none in this edition's data, so it is read at every resolution (`ui-layout` wide-screen rule); `stalkers_ranking_character.xml`, `pda_dialog_character.xml` and `trade_character.xml` have one with the same elements.

`map_character.xml` and `contracts_character.xml` exist in the data but are not named in the game library [R-12].

### 3.2 Filling (static)

A panel is filled with an object id; the panel keeps the id [R-8]. The record used is the Trader-like block of the
simulation object with that id (`identity` 1.1); when the simulation does not exist, an object of that id is taken
from another registry (believed: the objects of the game's server side; not reached in a single-player game, whose
simulation always exists) [R-8b]. Filling does not test that such an object exists (believed: an id with no object
reaches through no object, an access fault) [R-8k]. Then, for each field the layout has:

| Field | Shows |
|---|---|
| name | the record's character name as it is, not looked up in the string table again [R-8h, N3] |
| rank | the text of the `rating_names` category of the record's rank [R-8e] |
| community | the text of the name at the record's community position (2.4); a position outside the list is fatal [R-8g] |
| reputation | the text of the `reputation_names` category of the record's reputation [R-8f] |
| icon | the picture named by the specific character's `icon` (CH-1); a record with an empty specific character fails a check [R-8i] |

The record's character name is already a string-table text: setting a specific character makes it the text of the
specific character's `name` (`identity` 3 step 6) [N1, N2]. So the name is looked up once, when it is set, and
shown as stored; the online character's name and the talk window's frame titles are the same stored text (`identity` 5)
[N4, N5].

The three values come from the same record fields the attitude (4) reads as community, reputation and rank [R-8c].
An unset rank shows `novice`, an unset reputation `terrible` (2.3); an unset community is fatal. After filling, the
nine text fields (name, the four values and the four captions) are shown, and a refresh is requested (3.3) [R-8j].
The relation field is not set by filling but by the next update (3.3). With a `biography_list` the panel also adds
the specific character's biography; no shipped panel has one, and what it shows is **unestablished**.

What scripts change (Q 5.4) reaches both the online object and the simulation object, so the panel shows values
the scripts set (believed).

### 3.3 Update: the relation and the dead character's picture (static)

Whenever the panel is updated (believed: every frame while it is shown), the following runs. When it has no id (none) nothing happens. Otherwise, when a refresh was requested
or the frame counter is a multiple of 100 (believed: the device's frame number), the refresh request is cleared and
the record of the id is looked up again; when there is none, the panel's id becomes none (its texts stay as they
were); otherwise [R-9]:

1. **Relation** (only when the layout has both `relation_static` and `relation_caption`): when the id is the
   player's, the relation value and its caption are hidden. Otherwise both are shown, and with A the character's
   record and B the player's record [R-9b, R-9c]:
   - the **attitude** of A towards B is the sum of the five terms of Q 4.4 taken from these records: the personal
     goodwill of A towards B, `[reputation_relations]`[reputation category of A][of B], `[rank_relations]`[rank
     category of A][of B], the community goodwill of A's community towards B, `[communities_relations]`[A's
     community][B's community] (Q 2.2, 2.3) [R-10b];
   - the **relation** is `neutral` when the attitude is exactly −2,147,483,647; otherwise `enemy` below
     `attitude_neutal_threshold` (−400), `neutral` below `attitude_friend_threshold` (500), else `friend`; the two
     thresholds are read once, on first use [R-10];
   - the relation field's text is the text of the `goodwill_names` category of the attitude, and its text colour
     (replacing the layout's) is (255, 0, 255, 0) for `friend`, (255, 192, 192, 192) for `neutral`, (255, 255, 0, 0)
     for `enemy` [R-9d].

   With the shipped thresholds the text and the colour agree («враг» red, «нейтрал» grey, «друг» green), except at
   the attitude −2,147,483,647, which shows «враг» in grey [R-5b, R-5d].
2. **Picture** (only when the layout has `icon_static`): when the object is a creature whose health is 0 or less,
   the picture's colour becomes (255, 255, 160, 160) [R-11] (the health is believed to be the Creature block's: it
   is the field the program's own alive test reads). Whether anything sets the colour back is **unestablished**.

So the relation is computed one update after filling, then every 100th frame.

### 3.4 Worked example: the trader

`identity` 5 gives the trader (`escape_trader`) rank 330, reputation 23, community position 13 (`trader`) [R-5e, R-5f]. A panel with
`pda_character.xml` filled with his id shows the name, «Торговец» as community, «опытный» as rank (330 is in
300 … 599) and «нейтрал» as reputation (23 is in −50 … 49). His relation to the player is from his attitude: with no
personal or community goodwill stored and all-zero rank and reputation tables (Q 2.3), the attitude is
`[communities_relations]`[`trader`][player's community] = 0 (the row `trader` is all 0 [R-5f]), so the relation text is «нейтрал» (−400 … 499) in grey.

## 4. The statistics tab's conversions (static)

The statistics tab (PD-17) has two conversions of its own, which use the player's online values rather than a
record (believed: the player's online character values):

- **Reputation part.** A `master_part` of `actor_stats_wnd` whose `id` attribute is `reputation` shows in its value
  text the text of the `reputation_names` category of the player's reputation, coloured (255, 192, 192, 192) when
  the reputation is 0, (255, 0, 255, 0) above 50, (255, 255, 0, 0) below −50, and (255, 192, 192, 192) otherwise
  [R-13].
- **Community relations.** When the reputation part's detail list is built (believed: on selecting the part), it is filled under the caption
  `st_detail_list_for_community_relations` «Отношения с группировками» from the `r` children of
  `relation_communities_list` [R-13c]. For each `r` (its text; `unknown_community` when the read fails) [R-13b]:
  1. the name is looked up in the community list; a name not in it fails a check (`item not found, id`) and, if
     the program goes on, its position −1 is then fatal as in 2.4;
  2. the row shows the community's text (2.4);
  3. the **value** is the community goodwill of that community towards the player (Q 2.2; 0 when none is stored)
     plus `[communities_relations]`[the player's community][that community] plus `[reputation_relations]`[the
     player's reputation category][the category of 0];
  4. the row shows the text of the `goodwill_names` category of the value, coloured (255, 192, 192, 192) when the
     value is 0, (255, 0, 255, 0) above 1000, (255, 255, 0, 0) below −1000, and (255, 192, 192, 192) otherwise, and
     the value as a decimal number.

  Note the table order: the player's community is the row here, while the attitude (3.3) uses the character's.

In the shipped `actor_statistic.xml` the `reputation` part is inside a comment and the list is named
`_relation_communities_list`, which the program does not read, so neither conversion is seen in this edition
[R-13d].

The ranking tab's rows (PD-15) show the rank as a decimal number, not a category name [R-14].

## 5. Unknown cases

| Case | Result |
|---|---|
| Rank or reputation unset | `novice`, `terrible` (2.3) |
| Community unset or outside the list | fatal (2.4) |
| A name without a string-table entry (`stranger` in this edition) | the name itself (`text` 1.4) |
| `unknown_community` (an `r` without text in the statistics list) | the community lookup fails a check (4) |
| An id with no object when the panel is filled | believed access fault (3.2) |
| An id whose object disappears later | the id becomes none at the next refresh; the texts stay (3.3) |
| Empty specific character | failed check when the picture is set (3.2) |
| A name table with an even number of items | failed check (2.1) |
| Attitude exactly −2,147,483,647 | relation `neutral` (grey) with the text of `enemy` (3.3) |

## 6. Unestablished

- The effect of the two display settings the program gives the name and value fields (3.1).
- What a `biography_list` shows (3.2); no shipped panel has one.
- Whether the dead character's picture colour is ever set back (3.3).
- What the panel shows for an object whose record comes from outside the simulation (3.2).

## 7. Verification facts

All reproduced by `run_all.py` (52 PASS lines, no failure) and, for [N1 – N5], `checks/name-shown/run_all.py`:

- The binary [R-1]; the 24 names and their owners [R-2 – R-2d].
- The name tables: lazy loading, the odd-count check, `%i`, the last name's number plus 1, unique numbers [R-3 –
  R-3e]; the lookup [R-4, R-4b]; this edition's tables, categories, unset values and their agreement with the
  thresholds [R-5 – R-5f]; the texts and communities [R-6 – R-6d].
- The panel: elements, layout file, display settings [R-7 – R-7c]; filling [R-8 – R-8k]; the update, relation and
  colours [R-9 – R-9d]; the relation and attitude of records [R-10, R-10b]; the dead character's picture [R-11];
  the panels' users and shipped layouts [R-12 – R-12d].
- The statistics conversions [R-13 – R-13d]; the ranking rows [R-14].
- The name: the string-table lookup [N1]; the set stores the looked-up text [N2]; the panel, the online character and
  the talk window's titles show it as stored [N3 – N5] (`checks/name-shown/run_all.py`, 5 PASS lines).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); `bin\xrGame.dll` as identified above;
  the configuration, layout files and string tables of the 14 archives (winning copies).
- Analysis: static analysis of `xrGame.dll` with Ghidra in headless read-only mode (decompilation and disassembly of
  the readers of the three name tables and their lookups, the character panel's construction, filling and update,
  the relation and attitude of simulation records, the statistics tab's reputation and community-relation rows and
  the ranking rows, and the users of the panel layouts); string constants read from the file bytes; a reader of
  `game_relations.ltx` emulating the program's table loading; the string tables read as `text` 1 describes. No
  binary was executed.
- The name's single lookup (3.2) revised 2026-12-02: static analysis (headless Ghidra, read-only) of the set, the
  panel's filling, the online character's name accessor and the talk window's start [N1 – N5].
- No leaked source code, derived engines, third-party engine documentation or recollection was used.

## Gaps found in review

- `pda_character.xml` also has the element `pda_char_auto_statics` (named in the game library), which the character panel does not read; no spec says what reads it or what it shows (believed the contacts list item, PD-13).
