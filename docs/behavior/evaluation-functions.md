# Evaluation functions

Format and behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the game's
**evaluation functions**: the 24 `.efd` files under `ai\alife\` and `ai\common\` (their layout and what the game does
when one is missing or has another version), the **store** that holds them with 31 built-in **primary** functions,
how a function's value is computed for the objects it is given (the eight parameters, the class index of a value,
the sum over patterns), what each primary function reads from the objects, the configuration keys `ef_creature_type`,
`ef_weapon_type`, `ef_detector_type`, `ef_equipment_type`, `ef_main_weapon_type` and `ef_anomaly_type` through which
objects answer, the values of those keys in the shipped configuration, and which parts of the game evaluate which
function. It is CH-16 of the approved scoping specification `docs/behavior/characters-scope.md` (section 5; its
section 2.3 item "Evaluation functions" and its "Gaps found in review" apply). How the users' decisions are made
from the values (enemy choice, the planner's tests, item keeping) is the specification of each user (section 8).

Builds on (cited, not repeated):

- `docs/behavior/characters-scope.md` (cited as `scope`).
- `docs/formats/db-archive.md` (winning copies of archive files); `docs/formats/gog-install-additions.md` 2 (the
  path alias `$game_ai$` is the game data folder's `ai\`).
- `docs/formats/ltx-config.md` (cited as `ltx`): sections and parents, the integer reading (`atoi`, truncated to
  32 bits, so `-1` read as unsigned is 4,294,967,295), and its 6: reading a missing key is fatal.
- `docs/behavior/script-api-inventory.md` (cited as S): 8.4 and 8.5, the best weapon and its rating with the file
  `common\WeaponEffectiveness.efd` (this specification generalises 8.5's format and evaluation to all 24 files and
  all inputs).
- `docs/behavior/script-api-movement-sight-and-memory.md` (cited as X) 12: the script class `cef_storage` and
  its `evaluate`; `docs/behavior/script-api-action-planner.md` (cited as W) 10: `ef_storage()`.
- `docs/behavior/character-items.md` (cited as `items`): 2 (the 5 equipment and 4 main-weapon preferences of a
  stalker's simulation object) and 6 (what a live stalker keeps).
- `docs/behavior/offline-simulation.md` (cited as OS): 1.6 (a game vertex's vertex types *t0 … t3*, byte 28 of the
  42-byte vertex record), 5.1 (an object's distance).
- `docs/formats/sav.md` (cited as `sav`) 7.4: the Creature block (team, squad, group, health).
- `docs/behavior/console-log.md` 3.8: the fatal-error report and what fills its rows for a failed check with and
  without a message.
- `docs/behavior/physics-library.md` 7.2: the x87 control word the engine holds on its threads.
- `docs/behavior/script-api-class-ids-and-the-object-factory.md` 1: class ids and their id texts.

Conventions:

- "The game library" is `bin\xrGame.dll` (6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`) [E-1].
- An **online** object is a game object of the running level; a **simulation** object is its server-side record
  (as in OS). A **living** object is an online object with health (stalkers, the trader, the player, monsters).
- **Inventory owner**: the stalker, the trader and the player (online); a stalker (human) simulation object.
- A **failed check** is an assertion of the program; its consequence when no debugger is attached is **believed**
  fatal, as in the other specifications (no binary was run). "Unsigned" means a 32-bit value read as an unsigned
  number and converted to a floating-point number exactly.
- **Single precision** is the 32-bit IEEE format; "truncated" means the integer part toward zero.
- Each fact is **static** (from static analysis of the game library), **measured** (from game data), **believed**
  (inferred; the reason is given) or **unestablished**.

**Checks.** Every claim carries a tag [E-*n*]. The checks are one script in the dirty workspace,
`checks/evaluation-functions/run_all.py` (`python3 -I run_all.py`), with `extract.py` (the data files, winning copies
of the 14 archives), `efd.py` (the file reader of section 2), `ltx.py` (the configuration reader), `model.py` (the
evaluation of section 4 as a program), `pe.py` (constants read from the game library's bytes) and `gh.py` (read-only
headless static analysis evidence) beside it; `run_all.py` also runs `rev2.py` (checks E-20 … E-27) and `rev3.py`
(checks E-28 … E-31, with `rev3/rtti.py` and `rev3/alive_vt.py`, which read the game library's run-time type
information from its bytes). All checks pass (132 PASS lines, 0 failures).

## 1. Names covered

| Names | Where |
|---|---|
| The 24 files `ai\alife\*.efd` (12) and `ai\common\*.efd` (12), all named in the game library [E-2, E-2b] | sections 2, 3, 6 |
| `ef_creature_type`, `ef_weapon_type`, `ef_detector_type`, `ef_equipment_type`, `ef_main_weapon_type`, `ef_anomaly_type` | sections 5.3, 7 |
| The function names `Distance`, `PersonalHealth`, …, `EnemyDistanceToGraphPoint` and the 24 file names, by which scripts look functions up | sections 3.3, 5.1, 6 |
| `cef_storage:evaluate`, `ef_storage()` (X 12, W 10) | section 8.7 |

## 2. The file format (static and measured)

An `.efd` file is little-endian, all fields 32 bits [E-3, E-4c]:

| Field | Type | Meaning |
|---|---|---|
| version | u32 | must be 1 |
| (second word) | u32 | read together with the version; not used [E-4e] |
| input count *n* | u32 | |
| value counts | *n* × u32 | *c*₀ … *c*ₙ₋₁: the number of classes of each input |
| input numbers | *n* × u32 | the store number (3.2) of the function that gives each input |
| own number | u32 | the store number this function takes |
| minimum, maximum | 2 × f32 | the range used when this function is itself an input (4.2) |
| pattern count *p* | u32 | |
| patterns | *p* × (u32 *m*, *m* × u32) | each: its input count *m* and *m* input positions (0 … *n* − 1) |
| values | f32 × Σ over patterns of Π of their inputs' value counts | the values of pattern 0, then pattern 1, … |

The reader reads the fields in this order and nothing after the values [E-4c]. In the 24 shipped files (measured):
every file is consumed exactly (no byte left, none missing) [E-3]; both first words are 1 [E-3b]; each file has one
pattern holding all its inputs in order (0, 1, …, *n* − 1) [E-3c]; the own numbers are 61 … 84, each once [E-3d];
every input number is a primary number (below 61) or the own number of another file [E-3e]; 3,195 values in all
[E-3f]; the files are 104 … 2,240 bytes, 14,160 in all [E-2c]. Section 6 lists them.

## 3. Loading and the store

### 3.1 Loading a file (static)

For a file name such as `common\WeaponEffectiveness.efd` [E-4, E-4b, E-4d]:

1. The file is looked for under `$game_ai$`. When it is not found, the log line `! Evaluation function : File not
   found "%s"` is written (with the full path) and a check fails.
2. The two first words are read. When the version is not 1, the file is closed, the log line `! Evaluation function
   (%s) : Not supported version of the Evaluation Function Contructor` is written and a check fails.

   In both log lines `%s` is the **full path**: the folder of `$game_ai$` followed by the given name, the whole
   converted to lower case (for example `<game folder>\gamedata\ai\common\weaponeffectiveness.efd`); the look-up
   builds it before looking the file up, so it is the same whether or not the file exists [E-21, E-21b]. Both
   failed checks are of the kind without a message, with the checked condition `false`: in the fatal-error report
   (`console-log.md` 3.8) the expression row is `assertion failed` and the description row is `false`, with no
   argument rows [E-21c, E-21d].
3. The rest is read as section 2 says. A pattern's **start** is the total number of values of the patterns before it
   (0 for the first) [E-10d].
4. The function takes the store's slot of its own number, replacing what was there; the number is not checked
   against the store's size [E-4d]. The function is in fact written to the store's **word** 9 + *N* for own number
   *N* (32-bit address arithmetic, so *N* and *N* + 2³⁰ give the same word); words 9 … 136 are the slots 0 … 127
   (3.2) [E-22b]. For *N* of 128 or more see 3.2.
5. Its **name** is the file name without folder and extension (`WeaponEffectiveness`) [E-4d]; **believed** with the
   letter case of the name the program gives (section 6), as the name is taken from the path built from it.

### 3.2 The store (static)

The store has 128 slots, numbered 0 … 127, all empty at first [E-5]. It is made together with the game's AI services,
which are made on their first use (W 10: also by `ef_storage()`) and never on a dedicated server [E-7, E-7b]. When it
is made it puts the 31 primary functions in slots 0 … 9, 21 … 31 and 41 … 50 (section 5.1) [E-5b, E-5c], then loads the
24 files in the order of section 6, which puts them in slots 61 … 84 [E-5d, E-18d]. The other slots stay empty.

The store is 192 words [E-22]: word 0 (its own), words 1 … 8 the eight parameters (4.1; online member, enemy,
member's item, enemy's item, then the same four of the simulation set), words 9 … 136 the 128 slots, then words
137 … 167 a second reference to each of the 31 primary functions in the order of the table of 5.1 (0, 1, …, 9, 21,
…, 31, 41, …, 50) and words 168 … 191 a second reference to each file function in load order (61 … 84). The making
sets each primary function's two words together, and each file function's second reference right after its file
has loaded. The users of section 8 reach their functions through these second references (functions 61, 66, 68,
and 2, 5, 9) [E-22b]; a lookup by name (3.3) goes through the slots.

So a file whose own number *N* (taken modulo 2³⁰, 3.1) is 128 … 182 replaces the second reference in word 9 + *N* instead of taking a slot
[E-22, E-22b]: *N* = 128 … 158 replaces that of the primary function at position *N* − 128 of the table order, and
*N* = 159 … 182 that of the file function at load position *N* − 159. The making sets those references in order, so
a replaced reference whose setting comes later in the making (a primary function's before any file loads; a file
function's right after its own file) is set again over the replacement; one set earlier stays replaced, and its
users of section 8 then evaluate the replacing file's function. The replacing function itself takes no slot, so a
lookup by name does not find it (unless another of its numbers put it in a slot).

*N* of 2³⁰ − 9 … 2³⁰ − 1 (words 0 … 8) likewise takes no slot, and replaces the store's own word or a parameter
[E-22b, E-31]:

- Word 0 (*N* = 2³⁰ − 9) is the store's reference to its own table of operations, whose one entry is the store's
  destruction. Nothing else uses it: the store is destroyed with the AI services through it (a look-up of the
  object's type through that reference, then a call of the table's entry) [E-31, E-31b], which with the file
  function in its place reads the file function's data as that table (**believed**: a crash when the AI services are
  destroyed; what exactly follows is **unestablished**).
- Words 1 … 8 (*N* = 2³⁰ − 8 … 2³⁰ − 1) are the parameters of 4.1 in the order given above (online member, enemy,
  member's item, enemy's item, then the simulation four). The making sets all eight to none before it loads the
  files and does not set them again [E-31], so the parameter holds the file function instead of an object until a
  user sets it. The users set [E-31c]: the enemy choice (function 66, 8.2) and the group strength (8.3) the four
  online parameters; the enemy choice's use of function 68 (8.2) the online member and enemy; the best weapon (8.1)
  the online member, enemy and member's item, and the four simulation parameters to none; item keeping (8.4) the
  online member and member's item; the script forms (8.7) all eight. A function that reads such a parameter before a
  user has set it reads the file function as an object (**unestablished**; **believed** a crash). For example, with
  *N* = 2³⁰ − 5 (word 4, the online enemy's item), the best weapon run before any enemy choice, group strength or
  script form evaluates function 43 (5.4), which reads that parameter as the enemy's item when the enemy is an
  inventory owner (5.2, function 24).

Any other *N* from 183 to 2³⁰ − 10 writes the file function's reference 36 + 4 · *N* bytes (modulo 2³²) after the
store's start [E-22b], outside the store's 192 words; what is there depends on where the store and the game's other
data lie in memory when the game runs, which static analysis does not establish: what it overwrites is
**unestablished**.

### 3.3 Lookup by name (static)

Looking a function up by name compares the given text byte for byte (letter case matters) with the name of each
filled slot in slot order 0 … 127 and returns the first match, or none [E-5e]. The enemy functions 41, 42, 43, 47 and
48 carry the names of 21, 23, 24, 30 and 31 (5.1), so a lookup by those names finds 21, 23, 24, 30, 31 [E-5e, E-6].

## 4. Evaluation

### 4.1 The parameters (static)

The store holds eight **parameters** that every function reads [E-11]:

| | Online | Simulation |
|---|---|---|
| **member** | an online object | a simulation object |
| **enemy** | an online object | a simulation object |
| **member's item** | an online object | a simulation object |
| **enemy's item** | an online object | a simulation object |

The user sets them, then asks a function for its value; they stay set afterwards. Most primary functions take the
**online** set when the online member is set and the **simulation** set otherwise (5.2 says where a function differs)
[E-11b, E-12 … E-12s].

### 4.2 The class index of a value (static)

A function's value *v* becomes an integer **class index** in 0 … *c* − 1 when it is an input with *c* classes
[E-8, E-8b, E-8c]. With the function's minimum *lo* and maximum *hi* (5.1; for a file, its own):

- *v* ≤ *lo*: 0;
- otherwise *v* rounded to single precision ≥ *hi*: *c* − 1;
- otherwise (*c* − 1) · ((*v* − *lo*) / (*hi* − *lo*)) + 0.5 (the quotient taken first), rounded to single
  precision, truncated.

This rule serves all 24 file functions and every primary function except 0, 8, 31 and 48, which have their own
(4.3) [E-8c, E-8d].

**Intermediate precision.** The comparison with *lo* and the sum are done by the processor's x87 unit [E-20,
E-30]: *v* enters as the function returned it (not rounded to single precision). The comparison with *hi* is made by
the processor's SSE unit on single-precision values, *v* rounded to single precision and *hi*; when *v* so rounded
is *hi* or more the result is *c* − 1 as a 32-bit value (4,294,967,295 for *c* = 0) [E-30]. In the sum, *c* − 1 is
loaded as a signed 32-bit integer, exactly; when that is negative (*c* = 0, or *c* above 2³¹) 4,294,967,296 is added,
an addition rounded like the operations below [E-30b]. *v* − *lo*, *hi* − *lo*, the quotient, the product and the
addition of 0.5 are each rounded at the x87 unit's precision setting; the result is then stored as single
precision. The engine
holds that setting at 24-bit precision with rounding to nearest on its main thread (reloaded at every frame) and
on every thread it creates, and the game library changes the precision only around one timer conversion
(`physics-library.md` 7.2) [E-20b]; its other control-word changes only switch rounding toward zero around a
conversion to an integer and restore the word [E-20c]. So each of those five operations is rounded to a 24-bit
significand, which equals rounding to single precision while the values stay in the single-precision normal range
(they do for every shipped range), and the final store changes nothing. That the 24-bit setting is in effect
whenever a function is evaluated is **believed** (every user runs on the engine's threads, none inside the timer
conversion). The worked examples of section 9 give the same class indices with or without this rounding [E-20d].

So the factor is *c* − 1 exactly while *c* − 1 is below 2³¹; for *c* = 0 it is 4,294,967,296 (4,294,967,295 rounded
to a 24-bit significand), and for *c* above 2³¹ it is *c* − 1 rounded to a 24-bit significand [E-30b]. The factor is
at most 2³² and the quotient at most 1 (*v* − *lo* is below *hi* − *lo*, and each rounding keeps the order), so the
sum is at most 2³².

**The conversion to an integer** [E-30c]: the sum, stored as a single-precision value *s*, becomes the class index
by truncation: for *s* below 2³² the index is the integer part of *s* as an unsigned 32-bit number (sums of 2³¹ or
more are whole numbers in single precision and are kept exactly); *s* = 2³², which only the factor 2³² with a
quotient rounded to 1 gives, becomes **1**. Examples [E-30d, E-30e]: range 0 … 100, *c* = 0: *v* = 50 gives
2,147,483,648, *v* = 100 gives 4,294,967,295; *c* = 2³¹ + 1, *v* = 50 gives 1,073,741,824; range −100 … 100, *c* = 0,
*v* = 99.999995 (below 100 in single precision, while *v* − *lo* rounds to 200, so the quotient is 1) gives 1 (with
*c* = 21 the same *v* gives 20).

### 4.3 The special class indices (static)

- **Function 0** (distance): *v* ≤ 3: 0; *v* ≥ 20: *c* − 1; otherwise 1 [E-9].
- **Functions 31 and 48** (maximum health; range 0 … 1000): *v* ≤ 0: 0; *v* ≥ 1000: *c* − 1; otherwise by bands
  of *v*, the truncation of [E-9b]:

  | *v* | | *v* | |
  |---|---|---|---|
  | ≤ 30 | 0.1 *c* + 0.5 | ≤ 150 | (*c* + 1) · 0.5 |
  | ≤ 50 | 0.2 *c* + 0.5 | ≤ 250 | 0.6 *c* + 0.5 |
  | ≤ 80 | 0.3 *c* + 0.5 | ≤ 500 | 0.7 *c* + 0.5 |
  | ≤ 100 | 0.4 *c* + 0.5 | ≤ 750 | 0.8 *c* + 0.5 |
  | | | otherwise | 0.9 *c* + 0.5 |

  (factors as single-precision constants, each sum rounded to single precision before the truncation).
- **Function 8** (ammunition count; range 0 … 10): *v* ≤ 0: 0; otherwise, when *v* < 10 and the simulation item
  parameter is set and is a weapon with ammunition types: with *b* the `box_size` of the first of its ammunition
  types, *v* ≤ 3*b* gives the truncation of 0.1 *c* + 0.5 and larger *v* that of 0.2 *c* + 0.5; in every other case
  *c* − 1 [E-9c]. As the function's value is always 0 (5.2), its class index is always 0.

### 4.4 A file function's value (static)

For a function loaded from a file [E-10, E-10b, E-10c]:

1. For each input *i*, the function in the slot of input number *i* is asked for the class index of its value with
   *c*ᵢ classes (4.2, 4.3; a file function as input computes its own value this way first, with the same
   parameters).
2. For each pattern with input positions *q*₀ … *q*ₘ₋₁: its index is *k* = (…((*a*₍q₀₎ · *c*₍q₁₎ + *a*₍q₁₎) ·
   *c*₍q₂₎ + *a*₍q₂₎) …), the first input most significant, plus the pattern's start.
3. The value is the sum, in single precision, starting at 0, of each pattern's value at its index, patterns in order.
   It is not limited to the minimum and maximum.

With one pattern of all inputs (every shipped file), the value is values[*k*] with *k* = *a*₀ *c*₁ *c*₂ … + … + *a*ₙ₋₁.

## 5. The primary functions

### 5.1 The table (static)

[E-5b, E-6, E-8d]

| Number | Name | Minimum … maximum | Class index |
|---|---|---|---|
| 0 | `Distance` | 3 … 20 | own (4.3) |
| 1 | `GraphPointType0` | 0 … 100 | 4.2 |
| 2 | `EquipmentType` | 1 … 5 | 4.2 |
| 3 | `ItemDeterioration` | 0 … 100 | 4.2 |
| 4 | `EquipmentPreference` | 1 … 3 | 4.2 |
| 5 | `MainWeaponType` | 1 … 4 | 4.2 |
| 6 | `MainWeaponPreference` | 1 … 3 | 4.2 |
| 7 | `ItemValue` | 100 … 2000 | 4.2 |
| 8 | `WeaponAmmoCount` | 0 … 10 | own (4.3) |
| 9 | `DetectorType` | 0 … 2 | 4.2 |
| 21 | `PersonalHealth` | 0 … 100 (the maximum is replaced, 5.2) | 4.2 |
| 22 | `PersonalMorale` | 0 … 100 | 4.2 |
| 23 | `PersonalCreatureType` | 1 … 21 | 4.2 |
| 24 | `PersonalWeaponType` | 1 … 12 | 4.2 |
| 25 | `PersonalAccuracy` | 0 … 100 | 4.2 |
| 26 | `PersonalIntelligence` | 0 … 100 | 4.2 |
| 27 | `PersonalRelation` | 0 … 100 | 4.2 |
| 28 | `PersonalGreed` | 0 … 100 | 4.2 |
| 29 | `PersonalAggressiveness` | 0 … 100 | 4.2 |
| 30 | `PersonalEyeRange` | 0 … 100 | 4.2 |
| 31 | `PersonalMaxHealth` | 0 … 1000 | own (4.3) |
| 41 | `PersonalHealth` (enemy) | as 21 | 4.2 |
| 42 | `PersonalCreatureType` (enemy) | as 23 | 4.2 |
| 43 | `PersonalWeaponType` (enemy) | as 24 | 4.2 |
| 44 | `EnemyEquipmentCost` | 0 … 12 | 4.2 |
| 45 | `EnemyRukzakWeight` | 1 … 12 | 4.2 |
| 46 | `EnemyAnomality` | 1 … 12 | 4.2 |
| 47 | `PersonalEyeRange` (enemy) | as 30 | 4.2 |
| 48 | `PersonalMaxHealth` (enemy) | as 31 | own (4.3) |
| 49 | `EnemyAnomalyType` | 0 … 7 | 4.2 |
| 50 | `EnemyDistanceToGraphPoint` | 0 … 4 | 4.2 |

### 5.2 Their values (static)

"Its *X* type" means the object's answer of 5.3. Where a value is read from a parameter that is not set, the program
reads through an empty reference (**believed**: it crashes); such cases are marked "(none: crash)".

- **0**: the distance between the member's and the enemy's positions: the online ones when the online member is set,
  else the simulation ones [E-11b, E-12u].
- **1**: the vertex type *t0* (OS 1.6) of the game vertex of the **simulation member's item** (none: crash); online
  parameters are not read [E-12].
- **2**: the online member's item's equipment type when that item is set, else the simulation member's item's
  (none: crash); unsigned [E-12b].
- **3**: when the online member's item is set: 1 minus a value of that item when it is an inventory item (**believed**
  its condition, 0 … 1), else 0. Otherwise a value of the simulation member's item (not 1 minus anything); a
  simulation item that is not an inventory item fails a check (`Non-item object specified for the ItemDeterioration
  evaluation function`) [E-12c]. That simulation value is not the item's condition: it is a value the simulation
  item sets to **0** when it is made, which is not part of its saved state or of its updates, and which nothing
  else found in the game library writes [E-23, E-23b, E-23c]; so the simulation value is 0 (**believed**: the
  search for writers covers direct stores at that place from the item and from the whole object). With the range
  0 … 100, any value up to 1 has class index 0 for up to 50 classes (with 51 classes a value of exactly 1 gives
  (51 − 1) · 0.01 + 0.5 = 1, class index 1; values below 1 have class index 0 for up to 51 classes).
- **4**: 0 when the online member is set. Otherwise the simulation member must be a human (a check fails otherwise:
  `Non-human object in EquipmentPreference evaluation function`); the value is its equipment preference (`items` 2)
  number *j*, where *j* is the class index of function 2's value with **2** classes [E-12d].
- **5**: as 2 with the main-weapon type [E-12f].
- **6**: as 4 with the main-weapon preferences and function 5, with round(maximum of function 5 + 0.5) = 4 classes;
  the failed check's text is the same as function 4's [E-12e].
- **7**: 0 when the online member is set; otherwise a whole number of the simulation member's item (**believed** its
  price, `cost`), unsigned; a non-item fails a check with function 3's text [E-12g].
- **8**: always 0; when the online member is not set the simulation member must be a human (a check fails
  otherwise: `Non-human object in WeaponAmmoCount evaluation function`) [E-12h].
- **9**: online when the online member is set: 0 when the online member's item is not set; for a member that is not
  an inventory owner, the member's own detector type; for an inventory owner, the item's. Otherwise likewise with
  the simulation parameters (a simulation monster answers for itself, a simulation human through the item); unsigned
  [E-12i, E-14h, E-14i].
- **21**: online: the member's health (**believed**: the value scripts read as `health`), and the function's maximum
  becomes the member's maximum health (**believed**: `max_health()`); simulation: the member's health (**believed**:
  the Creature block's health, `sav` 7.4, as it follows the team, squad and group bytes) and the maximum becomes the
  member section's `MaxHealthValue`, read when the simulation monster is made (**believed** the same for a human,
  which answers the same way) (none: crash). The new maximum stays with the function and is the one its class index
  uses [E-12j, E-12o].
- **22, 25, 26**: online: three values of the living member [E-12k]. Function 22's is set to **66** when the
  living object loads its section (for every section; no configuration key is read for it), and nothing else
  found writes it [E-24, E-24b]: its online value is 66. It is not the morale that scripts change through the
  `morale` property, which is a value of the object's condition. **Disputed in review:** unbacked, no check
  covers the `morale` property; the reviewer found that it reads and changes a value of another object the living
  object refers to, not function 22's value, but that this object is the condition is not checked. Functions 25's and
  26's are not set when the living object is made or loads its section [E-24c, E-24d]; both are set to **25** when
  it is re-initialised, which its spawn does right after loading its section, for every kind of living object
  (stalkers, the trader, the player and every monster kind: 24 kinds in the game library, counting the kinds they
  share and the player's multiplayer kind); no configuration key is read for them, and
  nothing else found writes them [E-28, E-28b, E-28c]: their online values are 25 (the search for writers covers
  direct stores at those places in the whole game library, and stores through each of the living object's parts in
  the living kinds' own operations). Simulation: three values of the creature, set to 100, 25 and 25 when the
  simulation object is made (whether anything changes them is **unestablished**) (none: crash) [E-12k, E-12t].
- **23**: the member's creature type (online or simulation) [E-12l].
- **24**: online: a member that is not an inventory owner gives its own weapon type. For an inventory owner: when
  the online member's item is set, that item's weapon type; otherwise the greatest (unsigned) weapon type of the
  weapons in its slots that have enough rounds (S 8.5's rule: rounds above a tenth of the magazine), 0 when none.
  Simulation: a monster gives its own weapon type; a human gives 0 when it holds no reference to an item, else the
  weapon type of the item it refers to (**believed**: its chosen weapon), which also becomes the simulation member's
  item parameter and stays so [E-12m]. Unsigned.
- **27, 28, 29, 44, 46**: always 0 [E-12n].
- **30**: the simulation member's `eye_range` (read with its section); online parameters are not read (none:
  crash) [E-12o].
- **31**: the simulation member's `MaxHealthValue`, multiplied by the group's member count (**believed**) when the
  member is a group of monsters; online parameters are not read (none: crash) [E-12p].
- **45**: when the online member is set and is an inventory owner: a value of its inventory (**believed** the carried
  weight); otherwise 0. Despite the name it reads the member, not the enemy [E-12q].
- **49**: the online enemy's anomaly type when the online enemy is set, else the simulation enemy's [E-12r].
- **50**: the simulation enemy must be a dynamic simulation object (a check fails otherwise: `Invalid object passed to
  the evaluation function`); with its distance *d* (OS 5.1): *d* < 5: 0; < 10: 1; < 15: 2; < 20: 3; otherwise 4
  [E-12s].

### 5.3 The objects' answers: the `ef_*` keys (static)

Objects answer six kinds of type, each from a key of their configuration section [E-14 … E-14l]:

| Objects | Online | Simulation |
|---|---|---|
| Living objects (online), creatures (simulation) | creature type `ef_creature_type` (required); weapon type `ef_weapon_type` and detector type `ef_detector_type` (optional) | the same three, the same way |
| Weapons | main-weapon type `ef_main_weapon_type` and weapon type `ef_weapon_type`, both optional | the same |
| Thrown items (grenades, the bolt) | weapon type `ef_weapon_type`, optional | the same |
| Anomalous zones | anomaly type `ef_anomaly_type` and weapon type `ef_weapon_type`, both required | weapon type: `ef_weapon_type` read from the section at each request; a routine reading `ef_anomaly_type` from the section at each request also exists (**believed**: the zone's anomaly-type answer) |
| Detectors | detector type `ef_detector_type`, required | the same |
| Outfits | equipment type `ef_equipment_type`, required | the same |
| Other inventory items (online) | weapon type 0 | — |

The keys are read when the object is made (except where stated) as unsigned 32-bit integers (`ltx`); an absent
optional key gives 4,294,967,295; an absent required key is fatal (`ltx` 6) [E-14 … E-14e]. An object asked a kind it
has no answer for fails a check with a log text naming the kind and answers 4,294,967,295 [E-14f]. No simulation
creature has an anomaly-type answer of its own [E-14j], so function 49's simulation form on a creature enemy fails a
check.

Which simulation objects are asked which kind [E-29, E-29b, E-29c]. The simulation member and enemy are always
objects the simulation schedules (`script-api-simulation-objects.md`: creatures, groups of monsters, smart zones
`cse_alife_smart_zone` and online–offline groups `cse_alife_online_offline_group`; 8.7: the script forms take only
these). They are asked the creature and anomaly types, and, when they answer for themselves rather than through an
item (functions 9 and 24: monsters do, humans do not), the weapon and detector types, all through their scheduled
answers. Smart zones and online–offline groups have no answer of their own for any of these four kinds and answer
for themselves, so each such request fails a check with the simulation text below. The simulation items (member's
item, enemy's item) may be any simulation objects; they are asked the equipment, main-weapon, weapon and detector
types, never the creature or anomaly type. An item without its own
weapon-type answer (for example a simulation outfit) answers **0** with no failed check; one without its own
equipment, main-weapon or detector answer fails the check with the text below.

The texts [E-25] (online: any online object without its own answer; simulation, for the creature, anomaly and
weapon types: the scheduled objects without their own answer (smart zones, online–offline groups); for the equipment
and main-weapon types: any simulation object; the detector type has the same text in both simulation cases). **Disputed in review:** for the anomaly type the
simulation text applies to every scheduled object, not only smart zones and online–offline groups: no scheduled
object (creatures and groups of monsters included) has an anomaly-type answer of its own (above and [E-14j]):

| Kind | Online | Simulation |
|---|---|---|
| creature type | `Invalid creature type request, virtual function is not properly overridden!` | `Invalid alife creature type request, virtual function is not properly overloaded!` |
| weapon type | `Invalid weapon type request, virtual function is not properly overridden!` | `Invalid alife weapon type request, virtual function is not properly overloaded!` |
| detector type | `Invalid detector type request, virtual function is not properly overridden!` | `Invalid alife detector type request, virtual function is not properly overloaded!` |
| equipment type | `Invalid equipment type request, virtual function is not properly overridden!` | `Invalid alife equipment type request, virtual function is not properly overloaded!` |
| main-weapon type | `Invalid main weapon type request, virtual function is not properly overridden!` | `Invalid alife main weapon type request, virtual function is not properly overloaded!` |
| anomaly type | `Invalid anomaly type request, virtual function is not properly overridden!` | `Invalid alife anomaly type request, virtual function is not properly overloaded!` |

Each is a failed check with a message: in the fatal-error report (`console-log.md` 3.8) the expression row is
`false`, the description row is the text, and the one argument row is the object's class id as its 8-character id
text (`script-api-class-ids-and-the-object-factory.md` 1: the reverse conversion, trailing spaces kept) [E-25].

### 5.4 The enemy functions (static)

Functions 41, 42, 43, 47 and 48 compute 21, 23, 24, 30 and 31 with the enemy in the member's place and the enemy's item
in the member's item's place, in the online set when the online member is set and in the simulation set otherwise;
then the parameters are put back [E-13, E-13b, E-5c]. Their class index is that of the base function (4.2; 48:
4.3). **Disputed in review:** for 47 and 48 with the online member set, the swap is made in the online set but their
bases (30, 31) read only the simulation member, which is not swapped: they give the simulation member's eye range
and maximum health (none: crash), not the enemy's. Only in the simulation set do 47 and 48 read the enemy.

## 6. The 24 files (measured)

In load order (the order the store loads them; own numbers 61 … 84) [E-5d, E-18, E-18b, E-18c, E-18d]. Inputs are
given as number (value count); every file has one pattern of all its inputs in order.

| Own | File (`$game_ai$\…`) | Inputs | Min … max | Values | Range of values (distinct) |
|---|---|---|---|---|---|
| 61 | `common\WeaponEffectiveness.efd` | 24 (12), 43 (12), 0 (3) | 1 … 100 | 432 | 0.9996 … 99.9606 (13) |
| 62 | `common\CreatureEffectiveness.efd` | 23 (21), 42 (21) | 1 … 100 | 441 | |
| 63 | `common\IntCreatureEffectiveness.efd` | 62 (20), 26 (5) | 10 … 100 | 100 | |
| 64 | `common\AccWeaponEffectiveness.efd` | 61 (20), 25 (5) | 10 … 100 | 100 | |
| 65 | `common\FinCreatureEffectiveness.efd` | 63 (20), 22 (3), 21 (3), 41 (3) | 5 … 100 | 540 | |
| 66 | `common\VictoryProbability.efd` | 65 (20), 64 (20) | 5 … 100 | 400 | 4.9982 … 99.9633 (20) |
| 67 | `common\EntityCost.efd` | 44 (5), 45 (3), 46 (3) | 5 … 100 | 45 | |
| 68 | `common\Expediency.efd` | 27 (2), 67 (5), 28 (5), 29 (5) | 5 … 60 | 250 | 4.9964 … 64.9529 (13) |
| 69 | `common\SurgeDeathProbability.efd` | 1 (15) | 1 … 85 | 15 | |
| 70 | `common\EquipmentValue.efd` | 2 (5), 3 (3), 4 (3) | 10 … 80 | 45 | |
| 71 | `common\MainWeaponValue.efd` | 5 (4), 6 (3), 7 (10), 8 (3) | 5 … 90 | 360 | |
| 72 | `common\SmallWeaponValue.efd` | 7 (10), 8 (3) | 5 … 55 | 30 | up to 59.9493 |
| 73 | `alife\TerrainType.efd` | 1 (15) | 1 … 4 | 15 | |
| 74 | `alife\WeaponAttackTimes.efd` | 24 (20) | 1 … 7 | 20 | |
| 75 | `alife\WeaponSuccessProbability.efd` | 24 (20) | 20 … 70 | 20 | |
| 76 | `alife\EnemyDetectability.efd` | 48 (10), 73 (5) | 1 … 100 | 50 | |
| 77 | `alife\EnemyDetectProbability.efd` | 76 (10), 30 (5) | 1 … 80 | 50 | up to 89.9504 |
| 78 | `alife\EnemyRetreatProbability.efd` | 76 (5), 26 (5) | 20 … 65 | 25 | |
| 79 | `alife\AnomalyDetectProbability.efd` | 49 (8), 9 (3) | 20 … 100 | 24 | |
| 80 | `alife\AnomalyInteractProbability.efd` | 49 (9), 50 (5) | 10 … 70 | 45 | |
| 81 | `alife\AnomalyRetreatProbability.efd` | 79 (5), 80 (5), 26 (5) | 80 … 88 | 125 | |
| 82 | `alife\BirthPercentage.efd` | 23 (21) | 0 … 20 | 21 | from 0 |
| 83 | `alife\BirthProbability.efd` | 23 (21) | 0 … 70 | 21 | |
| 84 | `alife\BirthSpeed.efd` | 23 (21) | 0 … 10 | 21 | |

The archives hold exactly these 24 files, each once, all in `gamedata.db0` [E-2b]. Three files have values above
their own maximum: `Expediency` (64.9529 > 60),
`SmallWeaponValue` (59.9493 > 55) and `EnemyDetectProbability` (89.9504 > 80) [E-18c]; as inputs such values take
the last class (4.2).

## 7. The keys in the shipped configuration (measured)

Over the 1,242 sections of the configuration read from `config\system.ltx` (140 files), counting keys a section has
of its own or from its parents [E-15, E-15f]:

| Key | Sections | Values (sections) |
|---|---|---|
| `ef_creature_type` | 168 | 17 (96), 11 (13), 21 (9), 5, 12, 13, 18 (6 each), 3 (5), 2, 6, 7, 19 (4 each), 1 (2), −1 (2), 20 (1) |
| `ef_weapon_type` | 239 | 6 (42), 13 (35), 2 (25), 5 (25), 3 (19), 7 (14), 12 (12), 1 (10), 8 (9), 18 (7), 10, 11, 15, 17 (6 each), 9, 14 (5 each), 0 (4), 19 (2), 4 (1) |
| `ef_detector_type` | 74 | 1 (74) |
| `ef_equipment_type` | 30 | 3 (16), 4 (7), 2 (4), 5 (3) |
| `ef_main_weapon_type` | 72 | 2 (42), 1 (14), 3 (9), 4 (5), 5 (2) |
| `ef_anomaly_type` | 61 | 1 (35), 6 (7), 3 (6), 5 (6), 2 (5), 7 (2) |

[E-15b … E-15d] Examples [E-15e]: `stalker` and `actor` have only `ef_creature_type = 17`; `dog_weak` has creature
type 6, weapon type 2, detector type 1; `m_trader` creature type 1, weapon type 1; `m_crow` creature type −1 (read
as 4,294,967,295); `wpn_pm` only weapon type 5 (so its main-weapon type is 4,294,967,295); `wpn_ak74` main-weapon
type 2, weapon type 6; `wpn_binoc` main-weapon type 5, weapon type 0.

Values outside the primary ranges of 5.1: 61 sections have a weapon type above 12 and 2 a main-weapon type of 5
[E-15g]; as inputs they take the last class (4.2).

## 8. Users (static)

A search of the game library for every reference to the store's functions found these users and no others [E-16i];
in particular the game library evaluates no `alife\` file itself (only scripts could, 8.7).

### 8.1 The best weapon

S 8.4, 8.5: function 61 with the stalker as online member, the enemy as online enemy and the weapon as online
member's item, the simulation set cleared [E-16f].

### 8.2 The enemy choice (CH-15)

For each candidate enemy, function 66 with the stalker as online member and the candidate as online enemy, both item
parameters cleared; its value, times 0.01, enters the candidate's score (the player as candidate and other details
are CH-15's) [E-16, E-16b]. The same choice also takes the class index of function 68 with 2 classes for the stalker
and the candidate (how the index is used is CH-15's) [E-16c].

### 8.3 Group strength

A routine over a group of members and a group of enemies gives each member the greatest value of function 66 over
the enemies (member as online member, enemy as online enemy, items cleared), times 0.01, then sorts the members
(**believed**: by it, for the distribution of enemies within a squad, CH-15 or CH-18) [E-16d]. A comparison of the strength of
a stalker's side and the enemy's built on function 66, kept for 2,000 ms, answers three of the stalker planner's
property tests (CH-17, CH-18) [E-16e]; its rule is **unestablished** here.

### 8.4 What a live stalker keeps (`items` 6)

The four weapon groups of `items` 6 step 2 read each candidate weapon's weapon type as function 24 does (stalker as
online member, weapon as online member's item); the detector kept is the one with the greatest value of function 9
(stalker as online member, detector as online member's item), starting from −1 [E-16g]. These settle the "which
functions" that `items` 6 leaves **unestablished** for the detector (function 9) and the type test of the weapons.

### 8.5 A simulation human's preferences (`items` 2)

When a human's simulation behaviour is made, its counts of equipment and main-weapon preferences are the maxima of
functions 2 and 5 plus 0.5, truncated: 5 and 4; the program checks that they are 5 and 4 [E-16h].

### 8.6 Logs

The routine that a failed lookup and a parameter of the wrong kind would log through does nothing in this build
[E-16j]: such cases write no log line.

### 8.7 Scripts (X 12)

`evaluate(name, o1[, o2[, o3[, o4]]])` [E-17, E-17b, E-11]: the online forms clear the simulation set, take *o1*'s and
*o2*'s living-object parts as member and enemy and *o3*, *o4* as the items; the simulation forms clear the online set
and take *o1*, *o2* as member and enemy (they must be objects the simulation schedules: creatures, groups of
monsters, smart zones and online–offline groups, 5.3 [E-29, E-29c]) and *o3*, *o4* as the items. The function is looked up by name (3.3): an unknown name, or a given member or enemy of
the wrong kind, returns 0. Otherwise the result is the function's value (not its class index).

Eight forms are registered, online and simulation with one to four objects; a form with fewer objects passes
**none** for each missing one [E-26]. The simulation forms then hold none in those parameters. The online forms
read the item objects *o3* and *o4* without testing that they were given, so an online call with fewer than four
objects reads through an empty reference after the lookup by name (**believed**: it crashes); with an unknown name,
or a given member or enemy of the wrong kind, it returns 0 first [E-26, E-26b].

### 8.8 The shipped scripts

No shipped script evaluates a function: of the 439 scripts only the API listing `scripts\lua_help.script` names
`ef_storage` or `cef_storage`, and no script names a function of the store [E-27]. Scripts reach the functions
only through the game library's own users above (for example the best weapon, 8.1). So the shipped game evaluates
only the users' functions of 8.1 … 8.4: files 61, 66 and 68 with their inputs (62 … 65, 67 and the primary
functions they take), and function 9 (8.4); files 69 … 84 (every `alife\` file and `SurgeDeathProbability`,
`EquipmentValue`, `MainWeaponValue`, `SmallWeaponValue`) are loaded but never evaluated [E-16i, E-27].

## 9. Worked example: function 66 for a stalker and a dog

A stalker (`ef_creature_type` 17) with a loaded `wpn_ak74` in a slot as online member and `dog_weak` as online enemy,
both item parameters cleared as in 8.2, 10 m apart. Function 24 then gives the stalker the rifle's weapon type 6 and
function 43 the dog's own 2 (5.2). The stalker's accuracy and intelligence are 25, their online values (5.2).
Suppose further: both healths 1 of maximum 1 and the stalker's morale 100 (supposed for the example; 5.2: the online
morale is 66) [E-19b, E-19c]:

1. Function 62 (inputs 23, 42 with 21 classes each): 17 → (20 · 16/20 + 0.5) = 16.5 → 16; 6 → 5.5 → 5; *k* = 16 ·
   21 + 5 = 341; value 69.9715.
2. Function 63 (62 with 20 classes, 26 with 5): 62 → 19 · 68.9715/99 + 0.5 → 13; 26 → 4 · 0.25 + 0.5 → 1; value
   69.9753.
3. Function 65 (63 with 20, 22, 21, 41 with 3 each): 63 → 13; morale 100 ≥ 100 → 2; both healths ≥ their maximum
   → 2, 2; value 84.9712.
4. Function 61 (24, 43 with 12 classes, 0 with 3): 6 → 5, 2 → 1, 10 m → 1; value 89.9645.
5. Function 64 (61 with 20, 25 with 5): 61 → 17; 25 → 1; value 89.9683.
6. Function 66 (65 with 20, 64 with 20): 65 → 16, 64 → 17; *k* = 16 · 20 + 17 = 337; value 84.9688.

The enemy choice of 8.2 would use 0.849688. For comparison, S 8.6's pistol against the same dog gives function 61
the values 69.9724 at 10 m and 39.9842 at 2 m [E-19].

## 10. Unknown cases

| Case | Outcome |
|---|---|
| A missing `.efd` file | log line, failed check (3.1) |
| A file with version other than 1 | log line, failed check (3.1) |
| A file whose own number is 128 or more | not checked (3.1); replaces a second reference, the store's word 0 or a parameter, or (183 … 2³⁰ − 10, modulo 2³⁰) memory outside the store (3.2) |
| A value count of 0 or above 2³¹ | factor rounded, class index up to 4,294,967,295 (4.2) |
| A simulation smart zone or online–offline group asked a type | failed check (5.3) |
| A simulation item without its own weapon-type answer | weapon type 0, no failed check (5.3) |
| An input number of an empty slot | the input's class index is asked of no function (**believed**: crash) |
| A name not in the store (scripts) | 0, no log line (8.6, 8.7) |
| A parameter read but not set | (none: crash), 5.2 |
| A simulation item that is not an inventory item for 3, 7 | failed check (5.2) |
| A simulation member that is not a human for 4, 6, 8 | failed check (5.2) |
| An object asked a type it has no answer for | failed check, 4,294,967,295 (5.3) |
| An absent required `ef_*` key | fatal (5.3) |

## 11. Unestablished

- Whether the simulation creature's values (100, 25, 25) change (5.2).
- What function 3's online item value and function 7's whole number are (believed condition and price), and
  function 45's inventory value (believed weight) (5.2).
- The rule of the 2,000 ms strength comparison (8.3) and the rest of the enemy-choice score (8.2): CH-15, CH-17,
  CH-18.
- What a file whose own number, modulo 2³⁰, is 183 … 2³⁰ − 10 overwrites (3.2); what exactly follows from one that
  replaces the store's word 0, or a parameter that is read before a user sets it (3.2, believed a crash).

## 12. Verification facts

All reproduced by `run_all.py` (132 PASS lines, no failure):

- The binary [E-1]; the files, their names and sizes [E-2 – E-2c]; the format [E-3 – E-3f].
- Loading [E-4 – E-4e]; the store, its slots, load order and lookup [E-5 – E-5e]; the primary functions' names and
  ranges [E-6]; when the store is made [E-7, E-7b].
- The class indices [E-8 – E-9c]; the file function's value [E-10 – E-10d]; the parameters [E-11, E-11b]; the
  primary values [E-12 – E-12u]; the enemy functions [E-13, E-13b].
- The objects' answers and the `ef_*` keys [E-14 – E-14l]; the keys in the data [E-15 – E-15g].
- The users [E-16 – E-16j]; scripts [E-17, E-17b]; the 24 files [E-18 – E-18d]; the worked examples, computed by a
  program implementing sections 4.2 – 4.4 [E-19 – E-19c].
- The x87 precision [E-20 – E-20d]; the loader's log lines and failed checks [E-21 – E-21d]; the store's words and
  large own numbers [E-22, E-22b]; function 3's simulation value [E-23 – E-23c]; the online values of 22, 25, 26
  [E-24 – E-24d]; the type answers' failed checks [E-25]; the script forms' missing objects [E-26, E-26b]; the
  shipped scripts [E-27].
- The online values of 25 and 26 [E-28 – E-28c]; which simulation objects are asked which type [E-29 – E-29c]; the
  class index for large value counts and the conversion to an integer [E-30 – E-30e]; own numbers in the store's
  words 0 … 8 and the parameters the users set [E-31 – E-31c].

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); `bin\xrGame.dll` as identified above;
  the 24 `.efd` files and the configuration of the 14 archives (winning copies).
- Analysis: static analysis of `xrGame.dll` with Ghidra in headless read-only mode (decompilation and disassembly of
  the file loader, the store's construction and lookup, the class-index and pattern routines, each primary
  function, the configuration readers and answers of the `ef_*` kinds, the users of the store and the script
  entry points); constants read from the file's bytes; a reader of the `.efd` layout run over all 24 files; a reader
  of the configuration as `ltx` describes; a program implementing the evaluation for the worked examples; searches
  of the game library's disassembly for stores at given places, control-word loads and imports; reading of the core
  library's file look-up and failure routines; a text search of the shipped scripts; a reader of the game library's
  run-time type information (classes, their parts and tables of operations) run over its bytes; the class index's
  integer conversion interpreted instruction by instruction, and its arithmetic at 24-bit precision, as a program.
  No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.
