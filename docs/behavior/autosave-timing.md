# Automatic-save timing and input suppression

Functional specification of when S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition) writes its
periodic automatic save, what postpones it, the clock it is timed on, how the menu and the other pauses
affect it, and the player-input switch that blocks the quick-save and quick-load keys (F6, F7). It is
proposal SL-2 of `docs/behavior/narrowed-specs-scope.md`.

It builds on:

- `docs/formats/sav.md` (cited as `sav`): the save situations, names and the periodic automatic save of
  section 1.1, the level change (1.2), loading (11.2), game time (12), the picture (13);
- `docs/behavior/save-load-screens.md` (cited as `screens`): opening the menu during a game (2), the
  quick-save and quick-load keys (9.2), the automatic saves as the player sees them (10), and its list of
  items not established (14);
- `docs/formats/ltx-config.md`: configuration files and value syntax.

It settles:

- `sav` 1.1: "that this clock is real time is believed" (corrected: real time with paused periods removed,
  section 1) and "what sets that counter is **unestablished**" (section 3);
- `screens` 9.2, "player input is not disabled by the game's scripts (believed: e.g. during scripted
  scenes)", and `screens` 14, "The input-disable condition that blocks F6/F7" (section 5);
- `screens` 10: the 3 s of the "Автосохранение..." message are counted on the world clock of section 1,
  not on game time (section 2.4).

Conventions:

- The **world clock** is the engine clock of section 1, in milliseconds. "Now" is its current value.
- A **creature** is a stalker or a monster of any kind: the online objects that choose an enemy
  (section 3). The **player character** is the player's online object (configuration class `O_ACTOR`,
  `config\creatures\actor.ltx` section `[actor]` [D3]).
- **Single-player** means the game type that the console command `save` accepts ("for single-mode only"
  otherwise, `sav` 1.1); the same test is used wherever this document says single-player [P1].
- Bracketed ids name the checks that back the statement next to them. They are in the dirty workspace's
  `checks/autosave-timing/`: `bin.py`, `budget.py` and `entry.py` (static analysis of `bin\xrGame.dll`,
  `bin\XR_3DA.exe`, `bin\xrCore.dll` and the shipped C runtime `bin\msvcr80.dll`), `data.py` (game data, after
  `extract.py`); `run.py` runs them all.
- "Static" marks behaviour read from the program without running it; **believed** marks an inference
  the program does not show directly; **unestablished** marks what this investigation could not
  establish.

## 1. The world clock

1. The world clock is an unsigned 32-bit count of milliseconds. Its value is taken once per frame, at
   the start of the frame's update, from a high-resolution timer of the engine; all reads during the
   frame see that value [K1]. The engine's scheduler of section 2.3 uses the same value [K1b].
   The same timer read in seconds (floating point) at the same moment is the clock that times the
   automatic-save message (section 2.4) [K1].
2. The timer is a pausable timer: while the engine's pause of section 4 is on, it stands still, and when
   the pause ends it continues from the value it had, so paused time is never counted [K2, K3].
3. The timer runs at real time multiplied by a factor. The factor starts at 1.0 [K2]; the engine function that
   changes it is used by no shipped module [K4, K5]. The world clock is therefore real time
   with the paused periods removed. It does not follow game time (`sav` 12): changing the speed of game
   time does not change it [K5].
4. The engine also has a fixed-step mode in which every frame advances the world clock by exactly 20 ms,
   whatever the real time and also while paused. The mode is off at start [K6]; whether anything in the
   shipped game turns it on is **unestablished**.

## 2. The periodic automatic save

### 2.1 Settings

`config\alife.ltx` section `[alife]` (included by `config\system.ltx` [D1b]) gives two values of the
form `h:m:s`, three decimal integers separated by `:`. Each is converted to
((h × 60 + m) × 60 + s) × 1000 ms [A1]:

| Key | Shipped value | Milliseconds |
|---|---|---|
| `autosave_interval` | `01:05:00` | 3 900 000 |
| `delay_autosave_interval` | `00:00:30` | 30 000 |

[D1]. Both are read once, when the schedule of section 2.2 is created, first `autosave_interval`, then
`delay_autosave_interval`, each as the key's text (`docs/formats/ltx-config.md`) [A1, M5]. Nothing checks
the values; none is rejected or replaced by a default [M1]:

- An absent key (or section) is fatal, as every read of a missing key or section is (`ltx-config`) [M5].
- A key with no value (`ltx-config`) gives no text. The text is then handed to the C runtime's reader,
  which measures it before testing whether there is one, so the program ends with a memory access fault
  [M5, M3] (believed: nothing on this path handles the fault; how the program reports it is the engine's
  crash handling, not specified here).
- Otherwise the text is read as by C `sscanf` with the format `%d:%d:%d` [A1, M5]. By the C standard's
  rules for that format: each field is a decimal integer, optionally preceded by white space and by a
  sign `+` or `-`; each `:` must come directly after the number before it (white space before a `:` ends
  the reading); reading stops at the first field that does not match, and whatever follows the third
  field is ignored. In the shipped C runtime a decimal integer is accumulated in 32 bits without any
  overflow test (for each digit: value × 10 + digit, modulo 2^32) and then negated if a `-` preceded it
  [M4].
- A field that is not read keeps the value it had. The three fields are the same three variables for both
  keys, and the program sets them in no other way [M1]: a field missing from `delay_autosave_interval`
  takes the value of the same field (hours, minutes or seconds) as read for `autosave_interval`; a field
  missing from `autosave_interval` has an undetermined value, left over in the memory those variables
  occupy (what it is: **unestablished**).
- The milliseconds are computed in 32-bit integer arithmetic, modulo 2^32 [M2], and used as unsigned
  32-bit values by section 2.4, whose additions also wrap modulo 2^32.

Test vectors (the milliseconds as unsigned 32-bit values; "residue" marks a field missing from
`autosave_interval`) [M6]:

| `autosave_interval` | `delay_autosave_interval` | Interval (ms) | Delay (ms) |
|---|---|---|---|
| `01:05:00` | `00:00:30` | 3 900 000 | 30 000 |
| `1: 5: 0x` | `+0:0:30` | 3 900 000 | 30 000 |
| `01:05:00` | `30` | 3 900 000 | 108 300 000 (30 h, 5 min, 0 s) |
| `01:05:00` | `0:1` | 3 900 000 | 60 000 (0 h, 1 min, 0 s) |
| `01:05:00` | `abc` | 3 900 000 | 3 900 000 (all three fields of the interval) |
| `-1:00:00` | `00:00:30` | 4 291 367 296 (−3 600 000) | 30 000 |
| `2000:00:00` | `00:00:30` | 2 905 032 704 (7 200 000 000 mod 2^32) | 30 000 |
| `1 :05:00` | `00:00:30` | residue (1 h; minutes and seconds residue) | 30 000 |

### 2.2 The schedule and its lifetime

The periodic save is driven by one **schedule** per client level. It holds the interval and the delay
(section 2.1), a **last-save time** and the **suppression counter** of section 3 [A1].

- It is created when the client's level is created, except on a dedicated server, and destroyed with the
  level [A2]. At creation the last-save time is set to now and the counter to 0 [A1].
- Entering a level does, in this order: it closes the menu (with the effect on the pause given in
  section 4), creates the client level, and with it the schedule, and only then starts loading the level
  [N1, N2]. The loading then continues in steps over further passes of the engine's main loop; while any
  step remains, a pass runs the next step and draws the loading screen but makes no frame update, so the
  world clock takes no new value (section 1.1) [N3, K1]. The last-save time is therefore the world clock
  value of the frame in which the level was entered, taken before any of its loading.
- The timer behind the world clock runs on during loading (section 1.2): the first frame update after
  loading takes a clock value that includes the whole loading time, less any time the pause of section 4
  was on [N3, K1, K2]. None of the places that turn the pause on (section 4) is part of loading [P5]
  (believed for the interface video and picture items, whose rules are unestablished). So the loading
  time counts towards the first interval. The first check is due at creation (section 2.3); a check made
  before the clock has advanced past the creation value finds nothing due (section 2.4), so the first
  check that can find the save due is made at the first scheduler pass after loading that reaches it.
  **Disputed in review:** "finds nothing due" holds only when last-save time + interval does not wrap modulo
  2^32 (an interval of 2^32 − 1 ms, for instance, would be due at once); the conclusion stands regardless,
  because a scheduler pass takes a task only once the clock is past its due time (section 2.3.2), so no
  check runs before the clock has advanced past the creation value.
- A new client level is created whenever a level is entered by starting or restarting the server: New
  Game, a load from outside a game, a load that restarts the server, a level change (`sav` 1.2, 11.2)
  (believed: [A2] shows only that the schedule is created with the level). Whether a load that reloads
  the simulation in place (`sav` 11.2) keeps the schedule is **unestablished**.
- Nothing else sets the last-save time: saving from the save screen and quick save do not restart the
  interval [A2, A3, A6].

### 2.3 When the schedule is checked

The schedule is a task of the engine's scheduler, in its prioritised queue. Its update interval is configured as a
minimum and a maximum of 5000 ms with a priority scale of 0.5, which the scheduler turns into a fixed period: after
each check the next check is due 3000 ms of world clock later [S1, S2]. The first check is due at creation [K1b]. A
due task runs at a pass of the scheduler (2.3.2) in a frame whose clock value is past the due time: at the first such
pass, unless that pass stops on its time budget before taking the task, and then at a later one [S3, S4, S7].

#### 2.3.1 The scheduler's update

The scheduler's update is made from one place only, the game's per-frame update, while a level is loaded, and not
while the pause of section 4 is on [S12]. That it is made once per frame is believed; the exact condition on the level
is **unestablished**. Each update does, in this order [S8]:

1. It reads the system's high-resolution performance counter (Windows `QueryPerformanceCounter`; its frequency, in
   ticks per second, is read once at program start with `QueryPerformanceFrequency`) [S10], and sets the
   **deadline** to that reading plus ⌈*B*⌉ × frequency / 1000 ticks: *B* is the budget of 2.3.3 in milliseconds,
   ⌈*B*⌉ is *B* rounded up to a whole number [S9], and the 64-bit product is divided by 1000 rounding down [S8].
   The budget is thus real time, not the world clock.
2. It applies the pending registrations and removals of tasks.
3. It runs the queue of tasks run every frame, with no budget; the time this takes counts against the deadline.
4. It makes the prioritised-queue pass (2.3.2).
5. It adapts the budget (2.3.3).
6. It applies the pending registrations and removals again.

#### 2.3.2 The prioritised-queue pass

*Now* is the world clock of the frame (section 1.1) [K1b]. The pass repeatedly takes the task with the earliest due
time out of the queue, as long as the queue is not empty and that due time is less than *now* [S3, S4]. The order
among tasks with equal due times is not specified here. For each task taken [S5, S6]:

- If the task has no object, or its object answers no to the scheduler's readiness query (which objects answer no
  is their own specifications'), the task is removed from the queue without running.
- Otherwise the task runs and gets its next due time; it is held aside and returned to the queue only when the pass
  ends, so a task runs at most once per pass.

**Budget test** [S7]: the pass counts the tasks it takes, removed ones included. Right after running a task that is
the 3rd, 6th, 9th, … task taken in this pass, it reads the performance counter, and if the reading is greater than the
deadline, the pass stops. A removed task is never followed by the test. The test does not look at whether further
tasks are due. So the pass does not always run every due task: once the deadline has passed it stops at the next
test. Tasks still due when it stops stay in the queue with their due times, and are therefore taken before later-due
tasks at the following passes.

#### 2.3.3 The budget

The budget *B* and a target *T* are two single-precision values kept by the engine for the whole run of the program;
both are 10.0 at program start, and nothing else sets them: not a level change, a load or New Game [S11]. After each
pass [S11]:

1. if the pass stopped on the budget test, *T* ← *T* + 0.3;
2. *T* ← *T* − 0.1;
3. *T* is clamped to 3.0 … 66.0;
4. *B* ← *T* × 0.1 + *B* × 0.9.

Every operation rounds to single precision, with the constants 0.3, 0.1 and 0.9 as single-precision values
(0x3E99999A, 0x3DCCCCCD, 0x3F666666). <!-- spec-lint: constant -->
A paused frame makes no pass and leaves both unchanged [S12]. Each pass that stops on the budget thus raises *T* by
0.2 and each other pass lowers it by 0.1, and *B* follows *T* slowly.

Test vectors: the whole-millisecond budget ⌈*B*⌉ of a pass, after *n* earlier passes of the program [S13]:

| *n* | 0 | 1 | 10 | 50 | 100 | 200 | 300 | 1000 |
|---|---|---|---|---|---|---|---|---|
| no pass stopped | 10 | 10 | 10 | 6 | 4 | 3 | 3 | 3 |
| every pass stopped | 10 | 11 | 11 | 19 | 29 | 49 | 66 | 66 |

### 2.4 Each check

At each check [A3, A4]:

1. If no single-player simulation is running (the simulation `sav` 1.1 requires has not been started),
   nothing happens. **Disputed in review:** the check tests only whether the simulation has been started;
   it makes no game-type test of its own.
2. If last-save time + interval is not less than now (unsigned 32-bit arithmetic, the sum wrapping
   modulo 2^32), nothing happens.
3. Otherwise the save is due. If the player character exists, its health is above 0 and the suppression
   counter is exactly 0, the last-save time is set to now and the periodic automatic save of `sav` 1.1 is
   written (`<user>_autosave`, with the picture of `sav` 13 and the message of `screens` 10).
4. Otherwise the save is postponed: the last-save time is increased by the delay, so the save is next due
   30 000 ms after the time it was due now.

Nothing else is consulted [A4]: not the player-input switch of section 5, not open in-game windows. While
the menu is open in a single-player game the world clock stands still (section 4), so no check finds the
save due.

The message "Автосохранение..." (`screens` 10) is shown until 3.0 s of the world clock (section 1.1,
seconds) after the check that requested the save; a value in the layout file does not change this, and
the shipped `autosave` element of `config\ui\ui_custom_msgs.xml` has no `ttl` attribute [A5, D2].

Example with the shipped values and no pauses: a level entered at world clock T (section 2.2) is saved at
the first check after T + 3 900 000 ms, i.e. about 65 minutes after it was entered, its loading time
included; if the counter is not 0 then,
the save is retried at the first check after each further 30 000 ms until it succeeds; the next interval
counts from the successful save.

## 3. The suppression counter

The counter of `sav` 1.1 is a 32-bit integer of the schedule, 0 at creation (section 2.2) [A1].
It is changed by nothing but the enemy choice of creatures [A2, E5]; no script function changes it
directly (scripts reach it only through creature behaviour, e.g. the `wounded` state below) [A2, E8].

Each creature has a mark, "counted against the automatic save", which is off when the creature is
created [E1].

**Enemy-choice update.** As part of updating its memory, a creature performs an enemy-choice update (how
often is the creature AI's rule, not specified here). In it [E2, E4, E5]:

1. If the mark is on, the counter is decreased by 1 and the mark is turned off.
2. The creature re-chooses its enemy if one of the conditions below holds. Re-choosing scores every object
   on its current list of candidate enemies, in list order; if the player character is one of them, the
   mark is turned on.
3. If the mark is on, the counter is increased by 1.

**Teardown.** When the creature's online object is torn down with the mark on, the counter is decreased
by 1 and the mark is turned off [E3, E9]. That this teardown happens whenever the creature leaves the
client world, including when it is switched offline, is believed.

Between updates the counter is therefore the number of creatures whose latest enemy-choice update
re-chose and scored the player character.

**Re-choice conditions.** A creature re-chooses when any of these holds [E6]:

- it has no current enemy;
- its current enemy's health is 0 or less;
- it does not currently see its current enemy (seeing is the creature AI's rule). This condition applies
  only while the creature's "see check" is on: it is on when the creature is created [E1], and one stalker
  behaviour turns it off while it runs and restores it after; nothing else changes it [E10, E11];
- its current enemy is in the `wounded` state while at least one candidate is not. The `wounded` state of
  a stalker is set and cleared by the script method `wounded` of its game object [E8].

When not every candidate is `wounded`, some candidates are removed from the list before the conditions
are tested; which ones is **unestablished**. **Disputed in review:** established: every candidate in the
`wounded` state is removed; the other candidates stay, in their list order.

**Scoring outside a re-choice.** The rule that decides whether an object becomes a candidate also scores
objects, but only when the creature is a stalker and the object is not human; the player character
counts as human (as stalkers do, unlike monsters), so this scoring never turns the mark on [E7]. That
candidates are scored nowhere else is believed (no other place was found).

Not specified here: which objects a creature holds as candidate enemies, how it sees and remembers them
and how often it updates (creature AI). **Unestablished**: whether a dead creature still performs
enemy-choice updates; if it does not, a creature that dies with the mark on keeps counting until its
teardown, by the rules above.

## 4. Pauses and the menu

The engine's pause has a clock part and a sound part, which each event below switches separately; this
section concerns the clock part, called "the pause" here. While it is on, the world clock stands still
(section 1.2) and F6 and F7 do nothing (`screens` 9.2). Turning it on takes effect only while the game
type (`docs/behavior/sound-weather-ambient.md` 3.1) is none, as on the title screen, or single-player, not
in a multiplayer game; turning it off always takes effect [P1, PZ-1, PZ-2].

The pause is turned on and off by [P2, P3, P4, I4, P5]:

| Event | Effect |
|---|---|
| The menu opens on the title screen or over a single-player game (`screens` 2) | on, unless it is already on [PZ-3] |
| The menu closes | off, if it was off when the menu opened |
| Action `pause` pressed (key press of section 5) in a single-player game, while the level-change window is not shown | toggles |
| The level-change window is shown / hidden | on / off |
| The application loses focus in a single-player game | on (remembering whether it already was) **Disputed in review:** also when no level is loaded, as on the title screen, where turning it on takes effect (game type none); only in a multiplayer game does losing focus leave the clock part alone |
| The application regains focus | off, unless it was on before the focus was lost |
| Console command `load` in a running game | off, before loading |
| One further loading event of the game (when it occurs: **unestablished**) | off |
| Interface video and picture items start or stop | change it as well (their rules: **unestablished**) |

These are all the places that change it [P5].

Effect on the periodic save: no check finds it due while paused, and paused time counts neither towards
the interval nor towards the delay. When the pause ends the last-save time is unchanged, so the save
comes due after the remainder of the interval of unpaused time (section 2.4).

## 5. The player-input switch

### 5.1 The switch

A single on/off switch, off when the program starts [I2]. It is turned on only by the script function
`level.disable_input()` and off only by `level.enable_input()` [I1, I2]; the engine never resets it, so it
keeps its state across loads, level changes and New Game [I2] (the player character's script binder
turns it off when the player character is spawned, section 5.3).

While it is on, the level ignores [I2, I3, I3b, I4]:

- every key press, except the keys bound to the actions `pause`, `screenshot`, `quit` (which opens the
  menu, `screens` 2) and `console`, which are handled before the switch is tested;
- every key release and key hold;
- the mouse buttons, which the level handles as key presses, releases and holds;
- mouse movement and the mouse's other event (believed: the wheel).

The switch does not affect the periodic automatic save (section 2.4) [A4].

### 5.2 F6 and F7

With the menu closed (`screens` 9.2), the actions `quick_save` (F6) and `quick_load` (F7) act only if
all of these hold [I4, I5, I6]:

1. the player-input switch is off;
2. the in-game interface (HUD) exists;
3. no in-game window is open: an open window is offered the key first and keeps it, whether or not it
   acts on it; two further parts of the in-game interface may also take the key (which: **unestablished**);
4. the pause is off;
5. the game is single-player.

Then F6 executes the console command `save` (no name) and F7 executes `load <user>_quicksave` if that save
is valid, as in `screens` 9.2. The single-player game itself takes no key before them [I4].

### 5.3 What the shipped scripts do with it

`level.disable_input()` and `level.enable_input()` are called (outside comments) by these scripts [D4]:

| Script | `disable_input` | `enable_input` |
|---|---|---|
| `scripts\xr_effects.script` | 3 | 3 |
| `scripts\_g.script` | 1 | 0 |
| `scripts\avi_start.script` | 1 | 1 |
| `scripts\bind_stalker.script` | 0 | 2 |
| `scripts\sr_cutscene.script` | 0 | 1 |

`scripts\lua_help.script` lists both functions [D4b]. What they do:

- `xr_effects.script`: the effects `disable_ui` (which also hides the weapon and the HUD indicators) and
  `enable_ui`; `disable_ui_elements` and `enable_ui_elements` turn the switch on or off when given `all`
  or `input` [D5c].
- `_g.script`, `set_inactivate_input_time(delta)`: records the current game time and `delta` (game
  seconds) in the player character's script storage and turns the switch on [D5]. Its only caller is the
  effect `actor_punch` of `xr_effects.script`, with 30 [D5b].
- `bind_stalker.script` (the player character's script binder): in its update, once at least `delta` game
  seconds have passed since the recorded time, it turns the switch off and clears the record; when the
  player character is spawned, it turns the switch off unless a record is present [D6].
- Saving and loading that record (`bind_stalker.script`): with no record the save writes a boolean false;
  with a record the save code calls a method on a variable that no shipped script defines (`packer`), a
  script runtime error (its consequence is the script environment's, SE-4 of the scoping
  specification). On load the code reads a byte and compares it with the boolean `true`; values of
  different types are never equal in the script language, so the record is never restored from a save
  [D7].
- `avi_start.script`: turns the switch on, shows a dialog, waits 16 000 ms, removes the dialog and turns
  the switch off [D8].
- `sr_cutscene.script`: when a scripted scene ends while the player character is talking, it only turns
  the switch off; otherwise it applies `enable_ui` [D9].

## 6. Verification facts

- `[alife]`: `autosave_interval = 01:05:00` → 3 900 000 ms, `delay_autosave_interval = 00:00:30` →
  30 000 ms [D1].
- Check period of the schedule: 3000 ms (configured minimum and maximum 5000 ms, priority scale 0.5) [S2].
- The scheduler's budget: 10.0 ms at program start, adapted after each pass as in 2.3.3 within a target of 3.0 …
  66.0 ms; tested after every third task taken by a pass, against the performance counter [S7, S8, S11]; test vectors
  in 2.3.3 [S13].
- The automatic-save message lasts 3.0 s of the world clock [A5].
- Action identifiers of the key-action table: `pause` 0x28, `screenshot` 0x2E, `quit` 0x2F, `console`
  0x30, `quick_save` 0x4B, `quick_load` 0x4C [I5].
- Script call sites of `level.disable_input` / `level.enable_input`: 5 / 7 in 5 files (table of 5.3)
  [D4].
- The player character's configuration class: `O_ACTOR` [D3].

## 7. Unestablished

- Whether anything in the shipped game turns on the fixed-step mode of the world clock (1.4).
- The value of a field missing from `autosave_interval` (2.1; left over in memory).
- That nothing handles the memory access fault of a key with no value in `[alife]` (2.1; believed).
- That none of the interface video and picture items turns the pause on during loading (2.2; believed).
- Whether a load that reloads the simulation in place keeps the schedule and its last-save time (2.2).
- The exact condition on the level under which the scheduler's update is made, and that it is made once per frame
  (2.3.1; believed).
- Which candidates are removed when not every candidate is `wounded` (3). **Disputed in review:** established
  in section 3 (the `wounded` ones).
- Whether a dead creature still performs enemy-choice updates (3).
- How interface video and picture items change the pause, and when the further loading event of 4
  occurs (4).
- Which further parts of the in-game interface can take F6 and F7 (5.2).
- That candidates are scored only in the two places of section 3 (believed).
- That the mouse's remaining event is the wheel (5.1; believed).
- That a creature's teardown happens when it is switched offline (3; believed), and that every way of
  entering a level creates a new client level (2.2; believed).

## Provenance

- Date: 2026-11-24; section 2.3 revised 2026-12-01 (the scheduler's pass and its budget); sections 2.1 and
  2.2 revised 2026-12-02 (reading the `[alife]` values; the schedule's creation relative to loading).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); archives `gamedata.db0` …
  `gamedata.dbd`; binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrCore.dll`, `bin\msvcr80.dll`; all modules of `bin\`
  scanned for imports.
- Data examined: `config\alife.ltx`, `config\system.ltx`, `config\creatures\actor.ltx`,
  `config\ui\ui_custom_msgs.xml`, every `scripts\*.script` (winning copies).
- Analysis: static analysis (disassembly and decompilation with Ghidra, headless) of the periodic-save
  schedule, the engine clock, pause and scheduler (including its prioritised-queue pass, its time budget and the
  performance counter of the core library), the creatures' enemy choice as far as it changes the
  suppression counter, the level's input handling, the script functions `level.disable_input`,
  `level.enable_input` and `wounded`, and every place the pause is changed; the entry into a level and its
  loading steps in the engine's main loop; the reading of the `[alife]` values, the configuration reader and
  the shipped C runtime's `sscanf` and decimal-integer conversion; reading of the scripts. The
  original was not run. Every bracketed claim is reproduced by the checks named in the conventions.
- Revised 2026-12-02 (section 4: the game types in which the pause takes effect; the menu's opening on the title
  screen): static analysis with Ghidra (headless) of `xrGame.dll` (the game type and its test, the main menu's
  opening) and `XR_3DA.exe` (the device pause). Checks PZ-1 to PZ-3 of the dirty workspace's
  `checks/conflicts-1950-1980/checks.py`.

## Gaps found in review

- The player character's script binder replaces its script storage with an empty one when the player
  character is reinitialised, which discards any record of section 5.3; whether that happens before the
  spawn check of section 5.3 (and so whether "unless a record is present" can ever apply) is not stated.
- Section 2.3.2 does not say how the periodic-save schedule answers the scheduler's readiness query: it always
  answers yes, so the schedule is never removed from the queue.
- Section 2.3.1, step 3 does not say that a task of the every-frame queue runs only when its object answers yes to
  the readiness query; one that answers no is skipped for that frame and stays in the queue.
