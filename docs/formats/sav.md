# Saved games (`.sav`)

Functional specification of the saved-game files of S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian
edition): when the game writes them and how they are named, the container (header and compression),
every chunk of the decompressed body and the records inside it, which game system each part belongs
to, how object records relate to the records of `spawns\all.spawn`, what loading a save does and
needs, and the picture file written next to some saves. It is written so that a reader and a writer
of saves the original game loads can be built from it; what could not be established is marked
**unestablished**, and what is inferred rather than read from the program or the data is marked
**believed**.

No saved game was available and the original game was not run: everything here was established by
static analysis of the shipped binaries and scripts, and checked, where the data allows, against
`spawns\all.spawn`, whose object records use the same encoding as the object records of a save
(section 7). Statements about what the game does at run time are therefore **static** (read from
the program, not observed); none is measured.

Conventions:

- Integers are little-endian; `u8`/`u16`/`u32`/`u64` unsigned, `s32` signed. `float` is an IEEE 754
  single. `float3` is three floats (x, y, z). `stringZ` is a zero-terminated byte string
  (Windows-1251); an empty string is the single byte 0. `bool8` is a `u8` that is 0 or 1.
- Sizes are in bytes. Paths are stored paths of the combined game-data tree, `\` separating
  directories; path aliases (`$game_saves$`, `$game_spawn$`, `$app_data_root$`, …) are those of
  `fsgame.ltx` (LTX specification, section 10).
- "Chunk", "chunk sequence", "sub-chunk" and "lookup by id" are those of the chunk-container
  specification (`docs/formats/chunks.md`). No chunk of a save is stored with the compressed flag;
  the whole body is compressed instead (section 2).
- Game time values are `u64` counts of game milliseconds (section 12).
- A "packet" is a byte string produced and consumed field by field with no padding or alignment.
  `q8(v, lo, hi)` denotes a `u8` holding `v` quantised to the range `lo … hi` (section 7.4.1).
- Object kinds are named by the `class` value of the object's configuration section (an LTX
  section of the `system.ltx` tree, e.g. `class = AI_STL_S`), here called the **class id**.
- `<user>` is the engine's user name (the program imports `GetUserNameA`; that this is the Windows
  logon name is believed, not established).

## 1. Files

### 1.1 Location and names

A saved game named `N` is the file `$game_saves$` + `N` + `.sav`. Next to it the game may write the
picture `$game_saves$` + `N` + `.dds` (section 13). `$game_saves$` is the saved-games directory of
`fsgame.ltx` (`$app_data_root$` + `savedgames\`; LTX specification, section 10).

The game writes a save in these situations; all use the same writer (sections 2–9):

| Situation | Name `N` | Picture |
|---|---|---|
| Console command `save <name>` (the save menu uses it) | `<name>` as given | yes |
| Console command `save` with an empty argument (quick save) | `<user>_quicksave` | yes |
| Periodic automatic save (below) | `<user>_autosave` | yes |
| The player uses a level changer (section 1.2) | `<user>_autosave` | no |
| Start of a New Game | the game name, i.e. the first server parameter `all` (level-loading specification section 2.1): the new simulation is saved as `all.sav` immediately after it is created, before the level is shown | no |

A name given to `save` is rejected ("invalid file name") if it contains any of `/ \ : * ? " < > |`.
The `save` command does nothing outside single-player games ("for single-mode only") and refuses
to save when the player character's health is not above 0 ("cannot make saved game because actor
is dead :("). An existing file of the same name is replaced: the file is opened for writing with
truncation (section 1.4). What happens when a save cannot be made or written is in section 1.4.

**Periodic automatic save.** `config\alife.ltx` section `[alife]` gives `autosave_interval =
01:05:00` and `delay_autosave_interval = 00:00:30` (hours:minutes:seconds, converted to
milliseconds of the engine's frame clock; that this clock is real time is believed). While a
single-player simulation runs, once `autosave_interval` has passed since the last automatic save
the game saves if the player character exists, its health is above 0 and a further suppression
counter of the program is 0 (what sets that counter is **unestablished**); otherwise it tries again
after `delay_autosave_interval`.

The same directory also receives camera demo recordings (`.xrdemo`, console `demo_record`); they are
not part of saved games.

### 1.2 Level-change save

When the player uses a level changer, the single-player server handles the change once per session
(later requests are ignored) and writes a save before the new level is entered (static):

1. As before every save, the current state of the online objects is collected (section 8).
2. The player's object is moved to the destination received from the client: game-graph vertex,
   level-graph node, position and direction (believed: the level changer's destination fields,
   section 7.4.2, which the client copies). The position is the spawn packet's position (section
   7.2), the direction its angles; the update data's yaw becomes the direction's y, its pitch the
   direction's x and its roll 0 (section 7.4.1, creature update); model yaw and the offline path
   distance are not changed. If the player is in a vehicle or mounted weapon (holder id of the
   player state, section 7.4.2, not 0xFFFF), that object receives the same game vertex, level node,
   position and angles.
3. The game name in the server options is replaced by `<user>_autosave`, keeping the rest from the
   first `/` (the running simulation keeps only the first three server parameters, so
   `all/single/alife` becomes `<user>_autosave/single/alife`), and the save
   `<user>_autosave` is written. No picture is taken.
4. The moved objects get their previous location back in the running simulation.
5. The client then restarts the server with the rewritten options; the simulation loads
   `<user>_autosave.sav` (section 11.2), so the new level is entered from that save, with the
   player at the destination, which lies on the new level.

A writer that wants to reproduce this save applies step 2 to the player's records before writing.

### 1.3 Last save

The name of the most recent save written (every situation of section 1.1, including the New Game
and level-change saves) or started from is remembered, and the console command `load_last_save`
without an argument loads it. It is persisted in the user configuration file (`$app_data_root$` +
`user.ltx`) as the console line `load_last_save <name>`, written when the console configuration is
stored (at exit and by `cfg_save`) and only if a name is remembered; `load_last_save <name>` with an
argument (as executed when that file is loaded) only sets the remembered name. The title-menu
specification (section 4.1) describes how the menu uses it.

### 1.4 When a save cannot be made or written

All statements here are static (read from the program, not observed) and reproduced by the assertions of
`checks/sav-save-failures/checks.py` of the dirty workspace (run as `python3 -I checks.py`). "Fatal
error" is the fatal-error report and the end of the program of the console-log specification (`docs/behavior/console-log.md`, sections 3.8 and 3.10); the game shows no message box of its
own on any of these paths, and what the console shows is the log (console-log specification). `L` is the
length of the name in bytes, `P` the length of the saved-games folder's path (the resolved `$game_saves$`,
counted with its final `\`).

**The `save` command** (section 1.1; the save screen and quick save use it) works in two steps: the
command checks its conditions and sends a save request to the game's own server, then, without
learning whether the save was written, shows the HUD message with the name (save-and-load-screens
specification, section 8.3) and requests the picture (section 13). The save itself is written while the server handles the request (believed: during
the command, the client and server of a single-player game being directly connected; the order matters
only for the order of log lines).

1. Refusals of the command (section 1.1: not single-player, no player character (believed) or its
   health not above 0, a forbidden character in the name): only the log line; nothing is written, the
   HUD shows nothing, no picture is taken and the remembered last save (section 1.3) is unchanged. No length limit is
   checked here. **Disputed in review:** the command copies the name into a 520-byte buffer with a
   size-checked C runtime copy before the quick-save test and the forbidden-character check, so a name of
   520 bytes or more (possible from the console) ends in the fatal error of step 4 in the command itself:
   before any refusal for a forbidden character, before the save request, and with the remembered last
   save unchanged.
2. No simulation running: the server ignores the request; nothing is written, yet the HUD message and
   the picture request follow (believed never reached in a single-player game).

**The writer** (used by every situation of section 1.1):

3. The remembered last save (section 1.3) is set to the name first, before anything else is checked or
   written, so every later path leaves it naming this save, whether or not the file was written.
4. **Name too long.** The name is copied into fixed 520-byte buffers, and `.sav` is appended and the
   folder path prefixed by size-checked C runtime string functions that are given sizes shrunk by the
   lengths already in the buffer. The C runtime then reports an invalid parameter when `L` ≥ 258 (appending
   `.sav`) or when `L` + 4 > 519 − 2·`P` (prefixing the folder). The engine turns an invalid parameter
   into a fatal error: a failed check with the message (console-log 3.8) whose checked condition is `error handler is invoked!` and whose message is empty
   (the release C runtime passes no texts to the handler, per its public documentation). The file is not
   opened, so nothing is written and an existing save of that name is untouched. The save screen's name
   field (save-and-load-screens specification, section 4.4) is believed unable to hold such a name (it
   accepts text only up to 256 units wide); the console can (lines of up to 1015 characters,
   console-input specification, section 4).
5. **The body cannot be built.** The whole body is built and compressed in memory before the file is
   opened, so a failure here leaves the folder untouched. The checks found that stop the game:
   - an object record whose object state is empty: fatal error, a failed check with the message
     `object isn't successfully saved, get your backup :(` and the object's name as its argument
     (believed never reached: every kind of section 7.4 writes a state);
   - an error in a scripted state writer (section 7.5) or in a script binder's save (section 8): the
     fatal `LUA error` of the scripting specifications (script classes deriving from engine classes;
     object binders);
   - memory exhaustion: the engine's general handling, two log lines
     (`* [x-ray]: crt heap[<n> K], process heap[<n> K]`, `* [x-ray]: economy: strings[<n> K], smem[<n> K]`)
     and the fatal error `Out of memory. Memory request: <n> K`.
   The state and update writers of the other kinds hold no check that can fail. Nothing compares an
   object record's length with the 8,192 bytes the writer holds a record in; what a longer record does
   is **unestablished** (believed never reached).
6. **The file cannot be created** (the folders of its path are created first, any failure ignored; then
   the file is opened for writing with truncation): the log gets
   `!Can't write file: '<path>'. Error: '<text>'.` (`<path>` the full lower-case path, `<text>` the C
   runtime's message for the error, console-log 3.9). Not fatal: nothing is written, every following
   write is skipped silently, and the writer still logs the success line
   `* Game <name>.sav is successfully saved to file '<path>'`. The file index is not updated, so lists
   created afterwards do not gain the name. An existing file that could not be opened is left as it was
   (believed, e.g. a read-only file: the C runtime refuses the open). For the `save` command the HUD
   message and the picture request still follow (the picture is written through the same file service,
   so a folder that refuses the save also refuses the picture, believed).
7. **A write fails once the file is open** (e.g. the disk is full): fatal error, a failed check with the
   message `Can't write mem block to file. Disk maybe full.` and the C runtime's message for the error as
   its argument (console-log 3.9). The 12-byte header is written as three 4-byte writes, then the
   compressed body as one block (bodies over 16 MB in 16 MB parts). The file was truncated when it was
   opened, so an earlier save of that name is lost; the file keeps whatever reached the disk before the
   failure (**believed**: from nothing up to all but the end; which bytes is **unestablished**). A file
   cut short after its first 8 bytes still passes the validity test of section 2; what loading it does is **unestablished**.
8. **Closing the file** is not checked: bytes the C runtime still buffers are written when the file is
   closed, and a failure then goes unnoticed (no log line; the success line follows). Whether part of a
   save is still buffered at that point depends on the C runtime's buffering (**believed**: the end of the
   body, fewer bytes than the runtime's buffer, can be), so a disk that fills at that moment would leave a
   save cut short with no error.

No path deletes a partial file or retries. Whether the remembered last save set in step 3 reaches the
user configuration file after a fatal error is **unestablished** (believed not: it is stored at exit and by
`cfg_save`, section 1.3, and console-log 3.10 lists no such step).

## 2. Container

A `.sav` file is:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `u32` marker `0xFFFFFFFF` |
| 4 | 4 | `u32` container version; the game writes **3** |
| 8 | 4 | `u32` `n`: length of the decompressed body |
| 12 | rest | the body compressed with LZO1X (section 2.1); its length is the file size − 12 |

A file is accepted as a saved game ("valid") only if it is at least 8 bytes long, starts with
`0xFFFFFFFF` and its container version is greater than 1. Otherwise loading stops with "Saved game
version mismatch or saved game is corrupted", and the load menu treats the file as invalid
(section 11.4). No other check is made: there is no checksum, and the decompressor does not check
its input or report errors.

The decompressed body is exactly `n` bytes and is a chunk sequence (section 3). The reader treats
the body as `n` bytes long whatever the decompressor produced, so a writer must give the exact
length.

### 2.1 Compression: LZO1X

The body is compressed with the public LZO1X method (the format of LZO1X-1 compressors; the game's
own compressor is the 1x-1 variant with a 2^14-entry dictionary). Any stream in the format below
decodes correctly; a writer need not reproduce the game's choice of matches.

The stream is a sequence of instructions that either copy **literals** (bytes taken from the
stream) or copy a **match** (bytes repeated from earlier output, `length` bytes starting `distance`
bytes back from the current end of output; a match may overlap its own output, i.e. copy byte by
byte from the start, so `distance` < `length` repeats). The decoder keeps a state `S`, the number of
literals copied by the previous instruction, which decides how a following instruction byte below
16 is read (`S` = 0, 1–3, or "4" meaning a literal run of 4 or more).

An **extended length** with base `B` is read as: if the instruction's length field is non-zero it
is the length; otherwise count the following zero bytes `z` (each adds 255), then take the next
(non-zero) byte `b`; the length is `B + 255·z + b`.

Decoding:

1. **First byte.** If the first byte `t` is greater than 17, copy `t − 17` literals; then `S` = that
   count if it is below 4, otherwise `S` = 4. Otherwise (first byte ≤ 17) start with `S` = 0 and
   decode the first byte as an ordinary instruction.
2. **Instruction byte `t`**, by range:
   - `t` ≥ 64: match, `length = (t >> 5) + 1` (3 … 8), `distance = ((t >> 2) & 7) + 8·b + 1`, where
     `b` is the next byte. Trailing literal count `L = t & 3`.
   - 32 ≤ `t` < 64: match, `length = (t & 31)` extended with base 31, plus 2; then a `u16` `D`;
     `distance = (D >> 2) + 1`; `L = D & 3`.
   - 16 ≤ `t` < 32: match or end: `length = (t & 7)` extended with base 7, plus 2; then a `u16` `D`;
     `h = ((t & 8) << 11) + (D >> 2)`. If `h` = 0 the stream **ends** here (nothing is copied). Otherwise
     it is a match with `distance = 16384 + h` and `L = D & 3`.
   - `t` < 16 and `S` = 0: literal run of `(t` extended with base 15`) + 3` bytes; then `S` = 4 and
     the next instruction is read (no trailing literals).
   - `t` < 16 and `S` = 1 … 3: match, `length = 2`, `distance = (t >> 2) + 4·b + 1` (`b` = next byte);
     `L = t & 3`.
   - `t` < 16 and `S` = 4: match, `length = 3`, `distance = (t >> 2) + 4·b + 2049`; `L = t & 3`.
3. After a match, copy `L` literals (0 … 3) and set `S = L`. Continue with step 2.

The end marker the game writes is the three bytes `11 00 00`. The game's compressor stores inputs
shorter than 14 bytes as one literal run followed by the end marker (e.g. the single byte `61` is
stored as `12 61 11 00 00`).

Test vector (an LZO1X-1 stream of 110 bytes that decodes to 244 bytes): the hex string

    0c532e542e412e4c2e4b2e452e522e20204838000031000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f202122232425262728292a2b2c2d2e2f303132333435363738393a3b3c3d3e3f616c6c200b08000a6c616c6c616c6c616c6c616c6c110000

decodes to the 15-byte ASCII string `S.T.A.L.K.E.R. ` (ending in a space) repeated 8 times, then the 64 bytes
`00 01 02 … 3F`, then `all` repeated 20 times.

## 3. The decompressed body

The body is a top-level chunk sequence. The game writes exactly these five chunks, in this order:

| Order | Chunk id | Content | System |
|---|---|---|---|
| 1 | 0 | simulation header (section 4) | offline simulation |
| 2 | 5 | game time (section 5) | game time |
| 3 | 1 | spawn binding (section 6) | object spawning |
| 4 | 2 | objects (sections 7–8) | all game objects |
| 5 | 9 | registries (section 9) | quests, relations, map, news, statistics |

Every chunk is found by lookup by id; order does not matter to the loader (section 11.2 gives the
order in which they are read). A chunk that is missing, or empty (an empty chunk cannot be told from
a missing one, chunk-container specification section 3), stops loading with an assertion whose text
names it: "Can't find chunk ALIFE_CHUNK_DATA" (chunk 0), "Cannot find chunk SPAWN_CHUNK_DATA!"
(chunk 1), "Can't find chunk OBJECT_CHUNK_DATA!" (chunk 2), "Can't find chunk GAME_TIME_CHUNK_DATA!"
(chunk 5), "Can't find chunk REGISTRY_CHUNK_DATA!" (chunk 9). No chunk is padded; the body ends
after chunk 9.

## 4. Chunk 0: simulation header

| Field | Type | Value |
|---|---|---|
| version | `u32` | the game writes 3; loading stops ("ALife version mismatch! (Delete saved game and try again)") if it is below 2 |

The value is consulted again when reading statistics records (section 9.10).

## 5. Chunk 5: game time

| Field | Type | Meaning |
|---|---|---|
| game time | `u64` | current game time in game milliseconds (section 12) |
| time factor | `float` | game-time speed: game milliseconds per real millisecond |
| normal time factor | `float` | the speed to return to after a temporary change |

16 bytes. At a New Game both factors come from `config\alife.ltx` section `[alife]` (`time_factor =
10`, `normal_time_factor = 10`) and the time from `start_date = 01.05.2012` (day.month.year) and
`start_time = 05:30:00`. Game time advances from the saved value at the saved factor after loading.

The load menu reads this chunk (with chunk 2 and the game graph, section 11.4) to show a save's
date.

## 6. Chunk 1: spawn binding

Chunk 1 is itself a chunk sequence of two sub-chunks:

| Sub-chunk | Content |
|---|---|
| 0 | `stringZ` spawn-file name (`all`), then the 16-byte identifier of that spawn file |
| 1 | one empty chunk (size 0) per spawn point of the spawn file, whose chunk **id** is the spawn point's object index, in increasing order (believed: one per object record of the spawn file's object list, as all.spawn's 8,641 records are its spawn points; ids 0 … 8,640, 8,641 chunks, 69,128 bytes) |

The 16-byte identifier is the first identifier of the spawn file's header (level-loading
specification section 5.10: header bytes 4 … 19 of
`spawns\all.spawn` chunk 0, i.e. `9a 80 c8 32 91 73 8f 42 b3 3b 35 90 3c ea d5 44`).

On load, `$game_spawn$` + name + `.spawn` is opened (missing: "Can't find spawn file:") and read as
for a New Game; its identifier must equal the saved one, otherwise loading stops with "Saved game
doesn't correspond to the spawn : DELETE SAVED GAME!". The spawn file's own checks apply as at a New
Game (its chunk 3 must exist: "Spawn version mismatch - REBUILD SPAWN!"; its second identifier must
equal `game.graph`'s: "Spawn doesn't correspond to the graph : REBUILD SPAWN!"). Sub-chunk 1 is
**not read** on load; a writer should reproduce it as described.

## 7. Chunk 2: objects

### 7.1 Layout

| Field | Type |
|---|---|
| object count `c` | `u32` |
| `c` object records | below |

Each object record:

| Field | Type |
|---|---|
| spawn-packet length `a` | `u16` |
| spawn packet | `a` bytes (section 7.2) |
| update-packet length `u` | `u16` |
| update packet | `u` bytes (section 7.3) |

These are the same two packets that `spawns\all.spawn` stores per object (section 10.1), without
the chunk wrapping.

**Which objects are saved.** An object "can be saved" according to its kind:

- the player character (`O_ACTOR`): always, whatever its state flags;
- bolts (`II_BOLT`): never;
- physics objects, skeleton objects, vehicles and helicopters (`O_PHYSIC`, `P_DSTRBL`, `O_PHYS_S`,
  `P_SKELET`, `C_NIVA`, `SCRPTCAR`, `C_HLCPTR`, `C_HLCP_S`): if bit 0x08 of their skeleton flags
  (section 7.4.1, Skeleton) is clear, whatever their state flags;
- every other object: if bit `0x200` of its state flags (section 7.4.1, Object) is set.

**Which objects, in which order.** Every object of the world (online or offline, on any level) that
has no parent and can be saved is written, in increasing order of object id; each such object is
immediately followed by its children (objects whose parent id is its id, e.g. the items in an
inventory), recursively, in the order of the parent's **child list** (below), each child only if it too
can be saved and is an object of the simulation [XC1]. `c` counts all records written.

**The child list** (static). Bracketed labels X… in this revision are the assertions of
`checks/sav-gaps-1416/checks.py` in the dirty workspace (`python3 -I checks.py`). Each object keeps the ids
of its children in a list, which records do not store:

- A child is appended at the end of its parent's list whenever it gets that parent: when an inventory
  item that has a parent is registered with the simulation (on creation, e.g. an owner's starting
  items), when the server receives an object spawned with a parent, when an object takes ownership of
  it, and when it is transferred from another parent (it is first removed from the old parent's list)
  [XC2, XC4].
- A child that leaves its parent (rejected, detached) is removed from the list; the other children keep
  their order [XC4, XC5].
- On load the lists are rebuilt: the first pass over all objects (section 11.2, step 5) registers them
  in increasing id order and appends each inventory item that has a parent to its parent's list [XC3].
  Right after a load every list is therefore in increasing id order and holds only inventory items
  (believed: only inventory items have a parent).
- At a New Game no record of `spawns\all.spawn` has a parent [XC7]; the children are items created for
  their owners, appended in creation order. A fresh id pool hands out ids in increasing order until an id
  is first released [XC6], so in the New Game save each list is in increasing id order (believed: no
  object is destroyed before that save).

A writer that does not track attachment order writes children in increasing id order, the order the
game itself has after a load and at a New Game.

The **player's object must be the first record**: the load menu reads only the first record and
treats it as the player character (its health and level, section 11.4); a writer must therefore
give the player the smallest id among parentless saved objects. The player's record must also have
spawn flags bit 0x08 (section 7.2) and direct control 1 (section 7.4.1): on load that is what marks
it as the simulation's player (a record of any other kind with both stops loading with an
assertion), and the player's game-graph vertex decides the
current level (section 11.2).

**Reading a record** (on load, section 11.2): the spawn packet's message type must be 1 and the
update packet's 0 (otherwise loading stops with an assertion); the object
kind named by the section's `class` is created (section 7.4.2; a kind that is not a simulation
object stops loading: "Non-ALife object in the saved game!"), the spawn packet is read into it
(section 7.2) and then the update packet, and the object is registered under the id stored in its
spawn packet.

### 7.2 Spawn packet

Read and written in this order:

| Field | Type | Notes |
|---|---|---|
| message type | `u16` | 1 |
| section | `stringZ` | the object's configuration section |
| name | `stringZ` | unique object name (all.spawn: e.g. `level_prefix_actor_0001`) |
| game type | `u8` | 0 in all.spawn; meaning **unestablished** (believed: the game mode the record belongs to) |
| `u8` | `u8` | 254 in all.spawn; meaning **unestablished** |
| position | `float3` | world position (world-coordinates specification, section 1) |
| angles | `float3` | orientation angles `a0, a1, a2` (the player's become its camera's yaw and pitch: world-coordinates specification, section 2) |
| respawn time | `u16` | 0 in all.spawn; meaning beyond the name **unestablished** |
| id | `u16` | the object's id (0 … 0xFFFE); 0xFFFF in all.spawn (assigned when the object is created) |
| parent id | `u16` | id of the containing object (inventory owner, box, …) or 0xFFFF for none |
| phantom id | `u16` | 0xFFFF in all.spawn; meaning **unestablished** |
| flags | `u16` | bit 0x20: a version follows; bit 0x01: "local"; bits 0x01 and 0x08 together on the player's record: the player-controlled entity (section 7.1); bit 0x02: meaning **unestablished**. all.spawn: 0x0021 in 8,629 records, 0x0023 in 11, 0x0029 for the player |
| version | `u16` | 118 when written by this game (all records of all.spawn) |
| script version | `u16` | written as the value of `current_server_entity_version` in section `[script]` of `config\system.ltx`: **7** in this edition (the winning copy, dbc; db0 has 5, dbb 6), so every record this game writes carries 7 (static); all.spawn records carry 6. Scripted object kinds use the record's value to decide which of their fields to read (section 7.5) |
| client-data length `k` | `u16` | (a `u8` for versions below 94) |
| client data | `k` bytes | state of the object's interactive (online) counterpart, section 8; empty in all.spawn |
| spawn id | `u16` | object index of the all.spawn record the object was created from (section 10); for objects created otherwise, section 10.3 |
| data size `s` | `u16` | `s` counts itself, i.e. `s` = 2 + length of the object state |
| object state | `s − 2` bytes | layout by object kind, section 7.4 |

Writing: the game sets flags bit 0x20 (also in the object itself) and, in saves, bit 0x01; every
other bit is written as the object has it (so the player keeps 0x08). It requires `s` > 2 (object
state not empty) for every kind except the spectator, otherwise it stops ("object isn't successfully
saved, get your backup :("). The reader applies the same rule ("cannot read object, which is not
successfully saved :(").

Reading: if flags bit 0x20 is clear (no version is read), or the version is 0, the reader does not
read the rest of the record (it treats it as invalid). Versions below 118 have legacy fields not described here; every
record this game writes has 118, and readers of version 118 records see exactly the fields above.
(For versions below 70 the script version is absent, below 71 the client-data block, below 80 the
spawn id; versions 83 … 111 carry further fields before the data size; none occurs.) A reader of
`spawns\all.spawn` and of this game's saves may therefore reject versions below 112.

### 7.3 Update packet

| Field | Type |
|---|---|
| message type | `u16` = 0 |
| object update data | rest of the packet; layout by object kind (section 7.4) |

The update data holds frequently changing state (health, position as last simulated, ammunition, …);
for many kinds it is empty (the packet is then 2 bytes).

### 7.4 Object state and update layouts

Layouts are built from the blocks below. All fields listed are present; there are no optional
fields except where a condition is stated. Types and order are established; field names are
believed from how the values are used (configuration keys, script interfaces, values in
all.spawn). The kinds that occur in all.spawn are verified on its records (section 15); the others
(phantom, PDA, document, torch, knife, zone, team base, stationary gun, online/offline group,
monster group) are established statically only. "State" goes into the spawn packet's object-state
area, "update" into the update packet after its message type.

#### 7.4.1 Blocks

**Object** (every simulation object):

| Field | Type | Meaning |
|---|---|---|
| game-graph vertex | `u16` | offline location (vertex of `game.graph`) |
| distance | `float` | distance along the current offline path edge (all.spawn: 0.7 for the actor) |
| direct control | `u32` | 0 or 1 (all.spawn actor: 1); an object with 0 is not entered into the simulation's location registry on load (static; meaning beyond that **unestablished**) |
| level-graph node | `u32` | node of the level's AI navigation graph |
| state flags | `u32` | bit 0x200: can be saved (section 7.1); other bits: believed to control online/offline switching (0x02 may switch online, 0x04 may switch offline) and AI visibility/use (0x08, 0x10, 0x20, 0x80); **unestablished** in detail |
| custom data | `stringZ` | per-object LTX text (e.g. `[logic]` sections for scripts) |
| story id | `s32` | −1 if none |
| spawn story id | `s32` | −1 if none |

**Visual**: `stringZ` model (e.g. `actors\hero\stalker_novice`), `u8` visual flags.

**Shape** (restrictors, zones): `u8` count, then per shape `u8` type: type 0 = sphere: `float3`
centre, `float` radius; type 1 = box: four `float3` rows (the box's 4×3 transform: three axes, then
the centre). Other types do not occur.

**Skeleton** (physically simulated skeletons): `stringZ` startup animation, `u8` skeleton flags,
`u16` source id; if skeleton flags bit 0x04 is set, saved **bone state** follows [M1]. Bracketed
labels M… in this block, in the Item update below and in section 8 are the assertions of
`checks/sav-movable-bodies/checks.py` in the dirty workspace (`python3 -I checks.py`); all are static.

| Field | Type |
|---|---|
| bones mask | `u64` (visible bones of the model; all ones if the object has no skeleton model) |
| root bone | `u16` (0 if the object has no skeleton model) |
| bounding box min | `float3` |
| bounding box max | `float3` |
| bone count `n` | `u16` (the number of physics elements of the object's physics shell; 0 without a shell) |
| per element: position | 3 × `q8`, axis by axis in the box min … max |
| per element: rotation | 4 × `q8(…, −1, 1)`: the element's orientation quaternion, below |
| per element: enabled | `u8`: 1 if the element's body was enabled (simulated, not at rest) in the physics world, else 0 |

The writer takes the box as the per-axis minimum and maximum of the element positions, widened by
0.002 on every side (with `n` = 0 the box min is `float` maximum − 0.002 and the box max `float`
minimum + 0.002 on every axis) [M9]. The four rotation bytes encode, in this order, `x`, `y`, `z`
and `−w` of the element body's orientation quaternion `(w, x, y, z)` as the physics library (ODE)
reports it (ODE's documented order: scalar first): the vector part first, then the negated scalar
part [M10, M11, M12]. (Read as a quaternion with the scalar last, the four values describe the
inverse rotation; both are the same stored values.)

For vehicles (`C_NIVA`, `SCRPTCAR`) the bone state continues with vehicle fields [M4, M5, M5c]:

| Field | Type |
|---|---|
| position | `float3` (believed: the vehicle's position) |
| angles | `float3` (angles derived from the vehicle's transform; believed: its orientation) |
| door count `d` | `u16` |
| per door: state | `u8` (3: the door is torn off; other values **unestablished**) |
| per door: health | `float` (the door's health) |
| wheel count `e` | `u16` |
| per wheel: health | `float` (the wheel's health) |
| health | `float` (the same value as the vehicle state's `float` health, section 7.4.2) |

All other kinds with a Skeleton block (physics object, hanging lamp, helicopter, skeleton object,
player, stalker, monster) have the bone state above alone [M4]. The vehicle's state ends with its
health after the Skeleton block whether or not bit 0x04 is set [M5b].

Skeleton flags (static):

- **0x04, bone state present.** Set on the simulation's object whenever the game collects the state
  of the online objects (section 8: before a save made by the save command or an automatic save, at
  the level-change save, and on a request message of the simulation whose senders were not traced):
  the online object writes its skeleton flags and its bone state after its client data, and the
  simulation's object reads them, sets bit 0x04 and sets the source id to 0xFFFF [M3, M3b, M6, M7,
  M8]. Every kind with a Skeleton block takes part; physics objects, skeleton objects and vehicles
  are always collected, a hanging lamp only when it has a script binder object or a physics shell
  [M8b]. When the object next comes online it applies the stored element states (the bone count
  must not exceed the number of physics elements of its shell; otherwise an assertion stops the
  game) and clears bit 0x04 again [M13]. So a record has bit 0x04 set if its object was online at a
  collection and has not come online since; an object that was offline at every collection keeps
  bit 0x04 as read from all.spawn (clear).
- **0x08, removal pending.** Set by the online object when it has scheduled its own removal, and
  carried into the record by the next collection [M9, M14]: after the object breaks apart (a part
  breaks off), if the configuration of its model has a section `[autoremove]` (the object itself)
  or `[autoremove_parts]` (the part broken off), with removal after `time` seconds of that section;
  or, after a part has broken off, when no visible bone is left under the object's root bone (removal
  after `remove_time` seconds, the key of the object kinds' configuration section; the value of the
  last such section loaded applies) [M14, M15b]. When the time has elapsed the object is destroyed
  (static; the further condition on that path was not traced). A record with bit 0x08 is not saved
  for the kinds of section 7.1.
- **0x02, broken-off part.** Set on the record of a part created when an object breaks apart: a new
  skeleton object (section `ph_skeleton_object`) whose source id is the id of the object it broke
  off from [M15]. When the part comes online it is attached to that object's physics and bit 0x02
  is cleared (and its source id set to 0xFFFF) [M13].
- **0x01, physics enabled.** At each collection, if the object's physics shell is active in the
  physics world, set if the shell's physics object was being simulated (not at rest) and cleared
  otherwise; without an active shell it is left as it was [M9, M16, M17]. Its use when the object
  comes online is **unestablished**.

Bits 0x04 and 0x08 are clear in all.spawn.

**Creature** = Object, Visual, then:

| Field | Type |
|---|---|
| team, squad, group | 3 × `u8` |
| health | `float` (0 = dead) |
| dynamic out-restrictions | `u32` count + count × `u16` object ids |
| dynamic in-restrictions | `u32` count + count × `u16` object ids |
| killer id | `u16` (0xFFFF none) |
| death time | `u64` game time |

**Monster-like** = Creature, then `stringZ` out-restrictions, `stringZ` in-restrictions (comma
separated restrictor names), `u16` smart-terrain id (0xFFFF none), `u8` smart-terrain task reached.

**Trader-like** (characters that own money and a profile):

| Field | Type |
|---|---|
| money | `u32` |
| specific character | `stringZ` |
| trader flags | `u32` |
| character profile | `stringZ` |
| community | `s32` (index; −1 none) |
| rank | `s32` |
| reputation | `s32` |
| character name | `stringZ` |

**Item** = Object, Visual, `float` condition (0 … 1).

**Item update** (physics state of an item):

| Field | Type | Condition |
|---|---|---|
| `f` | `u8` | bits 0–4: number of physics elements; 0x20: the first element's body was enabled (simulated, not at rest) in the physics world; 0x40: the first velocity is zero and omitted; 0x80: the second velocity is zero and omitted |
| position | `float3` | if `f` ≠ 0 |
| rotation | 4 × `q8(…, 0, 1)`: `x`, `y`, `z`, `−w` of the first element's orientation quaternion as in the bone state (Skeleton above), normalised, each value then clamped to 0 … 1 (`(0, 0, 1, 0)` if its length is below a small threshold) | if `f` ≠ 0 |
| first velocity (believed: angular) | 3 × `q8(…, 0, 20π)` | if `f` ≠ 0 and bit 0x40 clear |
| second velocity (believed: linear) | 3 × `q8(…, −32, 32)` | if `f` ≠ 0 and bit 0x80 clear |

(`20π` = 62.831856.) If `f` = 0 the block is the single byte 0. The velocities are clamped to
their ranges before quantising [M22].

Where `f` comes from (static): the simulation's object keeps what it last read from the online item
and writes it back (with `f` = 0 as the single byte 0, and bit 0x20 unchanged) [M23]. The online item
writes the full block only when it has no parent and the game is not a single-player game (the game
types other than single-player and the unset type); in a single-player game, and for an item with a
parent, it writes the single byte 0 [M22]. So in a save of this game an item record keeps the block
as read from all.spawn (e.g. 44 records there have `f` ≠ 0, section 15) until the simulation reads an
update of the online item, after which it holds the single byte 0 (that the online items' updates
reach the simulation in a single-player game is **believed**, not traced).

**Creature update**:

| Field | Type |
|---|---|
| health | `float` |
| timestamp | `u32` |
| flags | `u8` |
| position | `float3` (the same value as the spawn packet's position) |
| model yaw, yaw, pitch, roll | 4 × `float` |
| team, squad, group | 3 × `u8` |

**The player's angles at an ordinary save** (static) [XA1–XA3]:

- The player record's update holds what the online player last sent: its model yaw, then its yaw, pitch
  and roll, each wrapped into 0 … 2π (2π = 6.2831855) [XA2]. When the player comes online it takes its
  model yaw and its yaw from the update's yaw and its pitch from the update's pitch, with roll 0; while
  it is online its yaw and pitch follow the active camera [XA3] (believed: the fields the online player
  takes are the update's yaw and pitch, from their positions in the simulation's object).
- The spawn packet's angles `a0, a1, a2` are not changed by the player's updates: the simulation's
  reading of an update stores none of them [XA1]. Apart from the level-change save (section 1.2, which
  changes them only in the save it writes) no writer of the player's spawn angles was found (believed),
  so an ordinary save keeps them as they were last read: from `spawns\all.spawn` after a New Game,
  otherwise from the save last loaded.

**Monster-like update** = Creature update, `u16` next game vertex, `u16` previous game vertex, `float`
distance from the previous vertex, `float` distance to the next vertex (offline movement).

**Weapon state** = Item, `u16` ammo in reserve, `u16` ammo in magazine, `u8` weapon state, `u8`
installed addons, `u8` ammo type.

**Weapon update** = Item update, `q8(condition, 0, 1)`, `u8` weapon flags, `u16` ammo in magazine,
`u8` addons, `u8` ammo type, `u8` weapon state, `u8` zoom.

**Zone** = Object, Shape, `u8` restrictor type, `float` maximum power, `u32` owner id, `u32` enabled
time, `u32` disabled time, `u32` start-time shift.

**Anomaly** = Zone, `float` offline interactive radius, `u16` artefact spawn count, `u32` artefact
position offset.

`q8(v, lo, hi)` is written as `floor((v − lo) / (hi − lo) · 255 + 0.5)` (as a byte; `v` within the
range); a reader recovers `byte / 255 · (hi − lo) + lo` (believed; the read side's rounding was not
examined and does not affect the format).

#### 7.4.2 Layout per class id

State and update per class id of the simulation object kinds (scripted ones from
`scripts\class_registrator.script` marked †). "—" means empty. Every class id used by a section of
the `system.ltx` tree is either listed here or in section 7.4.3 with the reason it cannot occur in
a save.

| Kind | Class ids | State | Update |
|---|---|---|---|
| player | `O_ACTOR` | Creature, Trader-like, Skeleton, `u16` holder id (vehicle or mounted weapon in use, 0xFFFF none) | Creature update, then the player block below |
| stalker | `AI_STL`, `AI_STL_S`† | Trader-like, Monster-like, `u32` count + count × `u8` equipment preferences (count 5 in all.spawn, values 0–2), `u32` count + count × `u8` main-weapon preferences (count 4, values 0–2), Skeleton | Monster-like update, `stringZ` start dialog |
| trader | `AI_TRADE`, `AI_TRD_S`† | Object, Visual, Trader-like | — |
| monster | `AI_FLESH`, `AI_HIMER`, `AI_DOG_R`, `AI_BLOOD`, `AI_BOAR`, `AI_DOG_B`, `AI_DOG_P`, `AI_DOG_F`, `AI_BURER`, `AI_GIANT`, `AI_CONTR`, `AI_POLTR`, `AI_ZOM`, `AI_FRACT`, `AI_SNORK`, `AI_CAT`, `AI_TUSH`, `SM_*`† (every `SM_` id, including `SM_ZOMBI`) | Monster-like, Skeleton, `u16` special object id | Monster-like update |
| crow, phantom | `AI_CROW`, `AI_PHANT` | Creature | Creature update |
| vehicle | `C_NIVA`, `SCRPTCAR`† | Object, Visual, Skeleton, `float` health | — |
| helicopter | `C_HLCPTR`, `C_HLCP_S`† | Object, Visual, `stringZ` motion, Skeleton, `stringZ` startup animation, `stringZ` engine sound | — |
| item | `W_SCOPE`, `W_SILENC`, `W_GLAUNC`, `WP_SCOPE`†, `II_MEDKI`, `II_BANDG`, `II_ANTIR`, `II_FOOD`, `II_BOTTL`, `II_ATTCH`, `II_BOLT` (never saved, section 7.1), `II_EXPLO`, `G_F1`, `G_RGD5`, `D_SIMDET`, `MP_PLBAG`, artefacts `AF_*`, `ARTEFACT`, `SCRPTART`† | Item | Item update |
| torch | `D_TORCH`, `TORCH_S`† | Item | Item update, `u8` (bit 0: on, bit 1: night vision on, bit 2: **unestablished**) |
| PDA | `D_PDA` | Item, `u16` original owner id, `stringZ` specific character, `stringZ` info portion | Item update |
| document | `II_DOC` | Item, `stringZ` info portion | Item update |
| outfit | `EQU_SCIE`, `EQU_STLK`, `EQU_MLTR`, `EQU_EXO`, `E_STLK`† | Item | Item update, `q8(condition, 0, 1)` |
| ammunition | `AMMO`, `A_VOG25`, `A_OG7B`, `A_M209` | Item, `u16` rounds left | Item update, `u16` rounds left |
| knife | `W_KNIFE`, `WP_KNIFE`† | Weapon state | Weapon update |
| magazine weapon | `W_WMAGAZ`, `W_LR300`, `W_HPSA`, `W_PM`, `W_FORT`, `W_BINOC`, `W_SVD`, `W_SVU`, `W_RPG7`, `W_VAL`, `W_VINT`, `W_WALTHR`, `W_USP45`, `WP_LR300`†, `WP_BINOC`†, `WP_SVD`†, `WP_HPSA`†, `WP_PM`†, `WP_RPG7`†, `WP_SVU`†, `WP_USP45`†, `WP_VAL`†, `WP_VINT`†, `WP_WALTH`† | Weapon state | Weapon update, `u8` fire mode |
| weapon with grenade launcher | `W_WMAGGL`, `W_FN2000`, `W_AK74`, `W_GROZA`, `WP_AK74`†, `WP_GROZA`† | Weapon state | `bool8` grenade mode, Weapon update, `u8` fire mode |
| shotgun | `W_SHOTGN`, `W_BM16`, `W_RG6`, `WP_BM16`†, `WP_RG6`†, `WP_SHOTG`† | Weapon state | Weapon update, `u8` fire mode, `u8` count + count × `u8` ammo types of the loaded rounds |
| zone | `Z_ZONE` | Zone | — |
| anomaly | `Z_MBALD`, `Z_MINCER`, `Z_ACIDF`, `Z_GALANT`, `Z_RADIO`, `Z_DEAD`, `Z_NOGRAV`, `ZS_MBALD`†, `ZS_GALAN`†, `ZS_MINCE`† | Anomaly | — |
| visual anomaly | `Z_BFUZZ`, `Z_RUSTYH`, `Z_AMEBA`, `ZS_BFUZZ`† | Anomaly, Visual, `stringZ` idle animation, `stringZ` attack animation | — |
| torrid zone | `Z_TORRID` | Zone, `stringZ` motion | — |
| level changer | `LVL_CHNG` | Object, Shape, `u8` restrictor type, `u16` destination game vertex, `u32` destination level node, `float3` destination position, `float3` destination direction, `stringZ` destination level, `stringZ` destination graph point, `bool8` silent | — |
| restrictor | `SCRIPTZN`, `SPACE_RS`, `SPC_RS_S`† | Object, Shape, `u8` restrictor type | — |
| smart zone | `SMRTZONE`, `SMRTTRRN`†, `RE_SPAWN`† | Object, Shape, `u8` restrictor type | — |
| team base | `Z_TEAMBS` | Object, Shape, `u8` restrictor type, `u8` team | — |
| plain visual object | `O_SEARCH`, `W_MOUNTD`, `SCRPTOBJ`, `O_INVBOX` | Object, Visual | — |
| stationary gun | `W_STMGUN` | Object, Visual | `bool8` working, `float3` aim direction |
| hanging lamp | `O_HLAMP` | Object, Visual, Skeleton, then the lamp block below | — |
| physics object | `O_PHYSIC`, `P_DSTRBL`, `O_PHYS_S`† | Object, Visual, Skeleton, `u32` physics type, `float` mass, `stringZ` fixed bones | — |
| breakable | `O_BRKBL` | Object, Visual, `float` health | — |
| climbable | `O_CLMBL` | Object, Shape | — |
| skeleton object | `P_SKELET` | Object, Visual, Skeleton | — |
| online/offline group | `ON_OFF_G` | Object, `u32` count + count × `u16` member ids | — |
| monster group | `AI_FLE_G` (`flesh_group`) | the monster state (Monster-like, Skeleton, `u16` special object id), then `u32` flag (0/1), `u16` (meaning **unestablished**), `u32` count + count × `u16` member ids | Monster-like update, `u32` flag (the same flag) |

Hanging lamp block: `u32` colour, `float` brightness, `stringZ` colour animator, `float` range, `u16`
light flags, `stringZ` startup animation, `stringZ` fixed bones, `float` health, `float` virtual
size, `float` ambient radius, `float` ambient power, `stringZ` ambient texture, `stringZ` light
texture, `stringZ` light bone, `float` spot cone angle, `stringZ` glow texture, `float` glow radius,
`stringZ` ambient light bone.

Player update block, after the Creature update. All statements about it are static. Bracketed labels are
the assertions of the checks in `pupd/checks/` of the dirty workspace: [E] `c1_direction_encoding.py`,
[S] `c3_allspawn_values.py`, every other label `c2_player_block.py` (each run as `python3 -I <check>`).

| Field | Type | Condition |
|---|---|---|
| movement state | `u16` | |
| acceleration | `u16` compressed direction + `float` length | |
| velocity | `u16` compressed direction + `float` length | |
| radiation | `float` | |
| active weapon | `u8` | |
| physics element count `m` | `u16` | |
| physics state | `u8` enabled, then 5 × `float3`, 4 × `float` | if `m` = 1 |
| interpolation data | `u8` `e`, then `m · e + 24` bytes | if `m` > 1 |

The record carries the values the player's online object last handed to the simulation in its update
(the object's network export); when that happens relative to the save was not examined. The fields are:

- **Movement state:** the player's movement *state* flags of `docs/behavior/player-movement.md` section 3
  (what the character actually does, not the request) [export movement state]:

  | Bit | Flag |
  |---|---|
  | 0x0001 | forward |
  | 0x0002 | back |
  | 0x0004 | left (strafe) |
  | 0x0008 | right (strafe) |
  | 0x0010 | crouch (either height) |
  | 0x0020 | accel (the walk/run toggle of `player-movement` 4.1) |
  | 0x0040 | turning: set while no direction flag is set and the view's yaw differs from the body's yaw by more than π/4; cleared when the body's yaw is within 0.001 of the yaw it turns to, or when a direction flag is set |
  | 0x0080 | jump |
  | 0x0100 | falling |
  | 0x0200 | landing |
  | 0x0400 | hard landing |
  | 0x0800 | climbing |
  | 0x1000 | sprint |
  | 0x2000 | lean left |
  | 0x4000 | lean right |

  Bits 0x0001–0x0020, 0x0080, 0x1000, 0x2000 and 0x4000 are the request flags the actions `forward`,
  `back`, `lstrafe`, `rstrafe`, `crouch`, `accel`, `jump`, `sprint_toggle`, `llookout`, `rlookout` set
  [hold …, press …], carried into the state as `player-movement` 3–4
  describe [crouch 0x10 in state, jump 0x80 in state]. Falling replaces jump when the falling countdown ends
  [falling 0x100 replaces jump]; landing and hard landing are the two landing flags of `player-movement`
  6.7 (landing 0.1 s, hard landing 0.3 s), and falling and jump are cleared at that contact [landing 0x200 /
  hard landing 0x400, fall and jump cleared; landing speed > 4, countdowns 0.3/0.1]; climbing is the
  climbing flag of `player-movement` section 3, taken from the character's movement mode [climbing 0x800
  from controller mode 1];
  turning as in the table [turning 0x40 rules]. The game keeps the flags in 32 bits and writes the low 16;
  no flag above 0x4000 was found (**believed**: none exists).
- **Acceleration:** the desired acceleration `a` of `docs/behavior/player-movement.md` section 5, as left by
  the last movement update (world axes) [export acceleration field; movement update output].
- **Velocity:** the player's velocity in m/s (world axes) as taken from the character's physics body after
  the last physics step; its length is the character's speed [export velocity from
  controller; controller velocity = character velocity after the step].
- **Radiation:** the player's radiation level (the condition value) × 100 [radiation x100].
- **Active weapon:** the index of the player's active inventory slot as a byte; 0xFF when no slot is
  active [export active slot].
- **`m`:** the number of physics elements of the player (1 while its character body exists), except that it
  is written as **0 in a single-player game** (game type 1, "single") and
  whenever the player's health is ≤ 0 [count zero in game type 1; game type single = 1; persistent single
  = 1; count zero when dead]. Saves are written in a single-player game (**believed**: the offline
  simulation that writes them runs only there), so a save written by this game has `m` = 0 and neither the
  physics state nor the interpolation data; a new player record (not yet exported) has `m` = 0, both vectors
  zero and radiation 0 [new record: m = 0, vectors and radiation 0]. A reader must still accept the two
  conditional forms; a writer writes `m` = 0.
- **Physics state** (`m` = 1), in this order: `u8` enabled (0/1), angular velocity, linear velocity, force,
  torque, position (`float3` each), rotation quaternion (4 `float`) [m==1 field order; m==1 state struct
  order]. For the player's character body the angular velocity and torque are 0 and the rotation is written
  (0, 0, 0, 1); the linear velocity, force and position are the body's [state: …; character velocity / force
  / position]. That the quaternion's scalar part is the last component is **believed** (from that identity
  value).
- **Interpolation data** (`m` > 1): `e` = 10 (bytes per element), then a box `float3` min, `float3` max (the
  24 bytes), then per element 10 bytes: its position as 3 × `q8` axis by axis in the box min … max, its
  rotation as 4 × `q8(…, −1, 1)` quaternion components, and its position 0.1 s ahead (position + 0.1 ×
  linear velocity) as 3 × `q8` in the box; the box is the smallest one holding both positions of every
  element [m>1 data; m>1 raw copy e*m+24]. The simulation keeps these bytes as they are.

**Compressed direction.** A vector `v` is written as a `u16` direction and a `float` length, computed in
single precision: `L = √(x² + y² + z²)` (the squares summed in the order x, y, z); if `L` ≤ 1e−7 the
direction written is (0, 0, 1) and the length 0, otherwise the direction is `v` with each component
multiplied by `1 / L`, and the length is `L` [vector writer]. A reader multiplies the decoded direction by the
length. The direction `d` = (dx, dy, dz) is encoded as [E]:

1. Bits 15, 14, 13 are the sign bits of dx, dy, dz (set for a negative component, including −0).
2. With `a = |dx|`, `b = |dy|`, `c = |dz|`: `k = 126 / ((c + b) + a)`, `X = ⌊a · k⌋`, `Y = ⌊b · k⌋`
   (single precision throughout, products rounded to single before the floor).
3. If `X` ≥ 64: `X ← 127 − X`, `Y ← 127 − Y`.
4. The value is the sign bits + `X · 128 + Y` (`X` in bits 7–12, `Y` in bits 0–6).

Decoding: `X` = bits 7–12, `Y` = bits 0–6; if `X + Y` > 126 then `X ← 127 − X`, `Y ← 127 − Y`; `Z = 126 − X −
Y`; the direction is (X, Y, Z) · `1/√(X² + Y² + Z²)` (single precision), each component made negative when
its sign bit is set [E]. Decoded directions have length 1 and lie within 0.034 rad of the encoded one (over
300,000 random unit vectors) [E]. The value 0x0000 is the direction (0, 0, 1) [E].

**On load** the player's online object does not take any field of this block from its record: when it is
created it sets its movement state, its movement request and its acceleration to 0 [spawn zeroes
state/request/accel; spawn reads no player-block field of the record]. A writer that does not have the
player's movement state may therefore write 0 with no effect on loading (static).

all.spawn's player record holds movement state 0x0D20, both directions 0x0000 with length 0, radiation 0,
active-weapon byte 110 and `m` = 0 [S]; 0x0D20 combines accel, falling, hard landing and climbing, which the rules above do not produce together on
a standing player; the values are believed to be left by the level-making tools.

#### 7.4.3 Class ids that cannot occur in a save

A save holds only objects of the offline simulation: the game saves the simulation's object
registry, and on load every record must create a simulation object ("Non-ALife object in the saved
game!", section 7.1). The remaining class ids of the configuration therefore never appear:

| Class id (example section) | Reason |
|---|---|
| `SPECT` (`spectator`) | a registered kind, but not a simulation object (multiplayer spectator); it is also the one kind exempt from the non-empty-state rule of section 7.2 (its state is empty) |
| `AI_GRAPH` (`graph_point`) | a registered kind, but not a simulation object; none occurs in all.spawn |
| `G_RPG7`, `G_FAKE` (rockets) | registered with a temporary server object that is not a simulation object |
| `O_SWITCH` (`trigger`) | registered by `scripts\class_registrator.script` to `se_switcher.cse_switcher`, whose base class (named in `scripts\se_switcher.script`) is a plain visual server object, not a simulation object |
| `AI_RAT` (`m_rat_e`), `AI_RAT_G` (`rat_group`), `AI_SPGRP` (`spawn_group`, `spawn_group_zone`), `EVENT` (`??tg_event`), `II_BTTCH` (`new_attachable_item`), `NW_ATTCH` (`custom_script_object`) | no object kind is registered for the id, neither by the program nor by `scripts\class_registrator.script`. The object factory does not detect this: creating an object of such a section (at a New Game, by scripts or on load) creates an object of the kind of the next larger registered id (script-api-class-ids-and-the-object-factory.md 2.4): `AI_SNORK` for `AI_RAT` and `AI_RAT_G`, `AI_STL` for `AI_SPGRP`, `E_STLK` for `EVENT`, `II_DOC` for `II_BTTCH`, `ON_OFF_G` for `NW_ATTCH`, with the section's own name; only a missing creation stops the game. So no object of a kind of its own exists for these ids; none occurs in all.spawn and no shipped script creates one, so none occurs in a save of the shipped game [UC1] |

(`MAIN_MNU` in `class_registrator.script` is the main menu, a client-only kind; the `WP_MAGAZ`
registration there is commented out.)

### 7.5 Scripted state additions

Class ids marked † are given by `scripts\class_registrator.script` a scripted server class
(`scripts\se_*.script`, `scripts\smart_terrain.script`). Those listed below append fields after the
engine's state in their state writer and reader; the appended fields are part of the object state
(inside `s`). The other † kinds append nothing.

| Class ids | Appended after the engine state |
|---|---|
| `AI_STL_S` | `u8` job-online mode `j` (0, 1, 2; 3 = condition list); if `j` = 3: `stringZ` condition list; `bool8` was in a smart terrain; `bool8` death items dropped |
| `SM_*` (including `SM_ZOMBI`) | as `AI_STL_S` without the last `bool8` |
| `ZS_MBALD`, `ZS_GALAN`, `ZS_MINCE`, `ZS_BFUZZ` | in single-player games only (both writer and reader): `u8` `t`; if `t` = 1: a script time (below) of the last artefact spawn |
| `RE_SPAWN` | `u8` `n`, then `n` × `u16` ids of objects it spawned |
| `SMRTTRRN` | the fields of the smart-terrain table below |

Smart-terrain (`SMRTTRRN`) appended fields, in order (as written by the state writer of
`scripts\smart_terrain.script`):

| Field | Type | Present |
|---|---|---|
| duration end | script time | always |
| idle end | script time | always |
| working `w` | `bool8` | always |
| gulag common state | written by `save_common` of `scripts\xr_gulag.script` | only if `w` = 1 |
| member count `m` | `u8` | only if `w` = 1 |
| per member: id | `u16` | only if `w` = 1 |
| per member: group, squad | `u8`, `u8` | only if `w` = 1 |
| per member: exclusive | `bool8` | only if `w` = 1 |
| per member: stay end | script time | only if `w` = 1 |
| per member: gulag member state | written by `save_obj` of `scripts\xr_gulag.script` | only if `w` = 1 |
| population locked | `bool8` | only if `w` = 1 |

When not working the appended fields are just two script times and the byte 0 (all 282 `SMRTTRRN`
records of all.spawn: `00 00 00`). Members are written in the scripts' table order, which is not
defined.

A **script time** is `u8` year − 2000; if that byte is 0 the time is "unset" and nothing else
follows; otherwise `u8` month, `u8` day, `u8` hour, `u8` minute, `u8` second, `u16` millisecond
(as written by `w_CTime` of `scripts\utils.script`).

The scripted readers read the job-online byte only if the record's script version ≥ 3 (stalkers) or
≥ 4 (monsters), "was in a smart terrain" if ≥ 5, "death items dropped" if ≥ 6; both 6 (all.spawn)
and 7 (saves) therefore read every field. The writers always write all fields. The scripts of the
shipped data are authoritative for these fields; the table restates them.

## 8. Client data

The client-data block of a spawn packet (section 7.2) holds the state of the object's online
counterpart (physics, inventory slots, conditions, AI memory, script variables) as of the last time
the object was online. It is empty in all.spawn and for objects that were never online.

**An empty block is always acceptable**: when an object comes online the stored block is applied
only if it is non-empty; with an empty block the object starts as at a New Game. A writer that does
not model online state should write length 0.

**On load** an object's stored block is discarded, after the registries are read (section 11.2),
unless its top-level container (the object itself, or the outermost object reached through parent
ids) is registered on the current level (the level of the player's game-graph vertex), or the
object's kind keeps it. Every kind runs this rule: the engine's own kinds directly, and every
scripted class of the shipped scripts that defines `on_register` first calls its base class's
`on_register`. To decide "keeps it" the engine asks the object's `keep_saved_data_anyway`: for every
engine kind the answer is false; for a scripted kind (†, section 7.4.2) the question is passed to
the script method of that name. The shipped scripts answer true in four classes:

| Class id | Scripted class (file) |
|---|---|
| `SPC_RS_S` | `se_restrictor` (`scripts\se_zones.script`) |
| `O_PHYS_S` | `se_physic` (`scripts\se_item.script`) |
| `AI_TRD_S` | `se_trader` (`scripts\se_stalker.script`) |
| `C_HLCP_S` | `se_heli` (`scripts\se_car.script`) |

So after a load, client data survives only for objects on the player's level and for objects of
these four class ids on any level (static). That a scripted class without its own
`keep_saved_data_anyway` gets the engine's false answer is believed.

Before each save, the game collects a fresh block from every online object; offline objects keep
the block they have. The `k` bytes of the block (section 7.2) are, with no further length prefix:

| Part | Content |
|---|---|
| engine part | by kind, below |
| script part | written by the object's script binder (`save(packet)` of the binder class in `scripts\bind_*.script`), if the object has one; read back by its `load` |

Engine parts. The **physics flag** is a `u8`: 2 if the object has no physics shell or its shell is
not active in the physics world; otherwise 0 if the shell's physics object is being simulated (it is
in the physics world's list of active objects) and 1 if it is not (at rest, or frozen) [M16, M17].
When the object comes online with a non-empty block, 0 enables the shell (wakes every element's body)
and 1 disables it (puts it to rest); 2 changes nothing [M18].
Rows marked (believed) were read statically in an earlier pass and not re-checked in this revision.

| Kind | Engine part |
|---|---|
| player | physics flag, player condition block, inventory-owner block, `u8` level-border flag (below) [XP1] |
| trader | physics flag, condition block, inventory-owner block |
| monster | physics flag, condition block; if its health is above 0: AI memory (**unestablished**) |
| stalker | monster part, inventory-owner block, further AI state (**unestablished**) |
| phantom | `u32` |
| plain objects, restrictors, zones, level changers, inventory boxes, projectors, script objects | — (empty) (believed) |
| physics object, skeleton object, stationary and mounted guns, hanging lamp; also vehicle, breakable, climbable, crow | physics flag (believed) |
| item, artefact, outfit, explosive, grenade, scope, silencer, launcher, detector, food, medkit | physics flag, item block (believed) |
| torch, ammunition | physics flag, item block [XI1] |
| knife | physics flag, item block, `u32` rounds in the magazine, `u8` installed addons, `u32` ammunition type, `u8` zoomed in (weapon parts, below) [XI2] |
| magazine weapon, shotgun (also the shotgun with rocket launcher) | knife part, then `u32` shots per burst, `u32` shots fired in the current burst, `u32` fire-mode index [XI3] |
| weapon with grenade launcher | magazine-weapon part, `u8` launcher mode, `u32` grenades loaded in the launcher [XI4] |
| binoculars | magazine-weapon part, then 4 bytes: the remembered zoom factor, a `float` [XI5] |
| PDA | physics flag, item block, `stringZ` display name (below) [XI6] |
| helicopter | **unestablished** |

Item block: `u8` item place, `float` condition (believed), then [M19, M20, M21]:

- if the item has a parent (it is in an inventory or a box): the byte 0;
- otherwise: `u8` element count (the number of physics elements of its physics shell; 0 without a
  shell), then the item's **physics state**, which has exactly the layout of the bone state of the
  Skeleton block (section 7.4.1: bones mask, root bone, box, `u16` element count, per element
  position, rotation, enabled), the writer always writing the mask and root bone (all ones and 0
  without a skeleton model).

The reader reads the physics state only if the count byte is non-zero, and the mask and root bone
only if the item has a skeleton model; it then puts the shell to rest, creating it first if needed
[M21]. A writer must therefore write the count byte 0 with no physics state, or a non-zero count
followed by the physics state (with mask and root bone only for an item with a skeleton model). The
game itself writes the physics state also after a count byte of 0 (an item without a parent and
without a shell), which its reader does not read; the bytes then misalign the rest of the block on
load (static).

Condition block: `bool8` alive; if alive: 4 × `float` (believed: power, health-related values,
radiation), `u8` wound count `w`, then `w` wound records (**unestablished**). Player condition
block: the condition block, then `float`, `u16` flags, `float` [XP7] (player-state specification,
section 6: alcohol, flags, satiety). The flags (static) [XP8, XP8b, XP9]:

| Bit | Set when | Cleared |
|---|---|---|
| 0x01 | power below the `power` threshold; the script function `on_actor_critical_power` is called | never |
| 0x02 | maximum power below `max_power`; `on_actor_critical_max_power` | never |
| 0x04 | bleeding above `bleeding`; `on_actor_bleeding` | never |
| 0x08 | satiety below `satiety`; `on_actor_satiety` | never |
| 0x10 | radiation above `radiation`; `on_actor_radiation` | never |
| 0x20 | bit 0x80 set, and the condition of the item in the active slot (a weapon) below `weapon_jammed`; `on_actor_weapon_jammed` | never |
| 0x40 | never (tested only: while clear, the condition block's fourth value, psy health, above `psy_health` calls `on_actor_psy` each time) | — |
| 0x80 | at each weight check, in a single-player game: while the inventory's total weight exceeds `max_walk_weight` of the player's condition configuration plus `additional_inventory_weight` of the worn outfit (a further condition of the program was not traced) | at each weight check, otherwise |

The thresholds are the keys of section `[tutorial_conditions_thresholds]` of the configuration. The
tutorial check runs with the condition update in a single-player game, tests in the order 0x01, 0x02,
0x04, 0x08, 0x10, 0x40, 0x80, 0x20 and acts on the first condition met: it sets that bit (0x01 … 0x20)
and calls the named function of the scripts' global table; when it reaches bit 0x80 clear it calls
`on_actor_cant_walk_weight` without setting a bit. Bits 0x0100 … 0x8000 are never set (believed: no
other writer of the flags was found). On load the flags are taken as stored. A writer gives
0 at a New Game (player-state specification, section 6) and otherwise the bits the player's history set.

Inventory-owner block (static) [XP3–XP5]:

| Field | Type | Meaning |
|---|---|---|
| active slot | `u8` | the inventory slot whose item is in hand, numbered as the `slot` key of item sections (player-state specification, section 3.3); 0xFF none. On load the slot is requested to become active, not made active at once. **Disputed in review:** this holds for a slot number only; 0xFF sets the active slot to none at once |
| start dialog | `stringZ` | the character information's start dialog (character-talk-state specification, section 6.2) |
| name | `stringZ` | the owner's name text: set only in multiplayer games; in this game it is empty (the single byte 0) |
| money | `u32` | the owner's money: the same value as the Trader-like block's money, which the online owner reports to the simulation's object |

**The player's `u8`** is the level-border flag: 1 while the player is in the level-border state, else
0; entering the state calls the player's script callback `level_border_exit`, leaving it
`level_border_enter` (names of the scripts' `callback` table). It is read back as 0 or 1 (any non-zero
value is 1) [XP2].

**The player's physics flag** is 2: the flag is 2 without a physics shell, the player's shell is
removed when the player comes online, and a shell is activated for the player only on the paths taken at
death (health at or below 0) [XP6] (believed: no other path gives the living player a shell). The save
command and the automatic save require the player's health above 0 (section 1.1).

**Weapon parts** (static) [XI2–XI5]. The knife part's four values are the ones the weapon's update
carries as `u16` ammo in magazine, `u8` addons, `u8` ammo type and `u8` zoom (section 7.4.1, Weapon
update), widened to `u32` for the rounds and the ammunition type; on load they replace the online
weapon's (the addon state is updated; zoom 0 zooms out, any other value zooms in). The magazine part
holds the current fire mode: shots per burst (−1 automatic, 1 single shot), shots already fired in the
current burst, and the index of the fire mode among the weapon's fire modes; on load the burst length is
applied and the other two values restored. The launcher mode is 1 while the grenade launcher is the
active mode (the flag the weapon's update switches); on load the mode is switched if it differs, and
grenades are loaded until the launcher holds the stored count. The binoculars' zoom factor is set,
when the binoculars come online, to the weapon's scope zoom factor (`scope_zoom_factor`); it is used as
the zoom when zooming in and remembered when zooming out (how the zoom controls change it is not part of
this specification).

**The PDA's display name** (static) [XI6]: when the PDA's state names a specific character (section
7.4.2), its name is composed the first time it is needed and kept in this text (how it is composed is not
part of this specification); otherwise the item's own name is used and the text stays empty. On load a
non-empty text is used as the name. A writer may write the empty text: the name is then composed again.

Client data written by a writer for torches, ammunition, weapons and the PDA must follow these layouts;
an empty block (above) remains acceptable.

Because the block is length-prefixed in the spawn packet, a reader can always skip it.

## 9. Chunk 9: registries

Chunk 9 is a flat byte stream (not a chunk sequence) of these parts, in this order. "Per object"
registries are maps keyed by object id: `u32` entry count, then per entry `u16` object id and the
value; entries are in increasing id order.

| # | Part | Value per entry |
|---|---|---|
| 1 | known info portions, per object | `u32` count, then per info portion: `stringZ` id, `u64` game time received |
| 2 | relations, per object | personal: `u32` count, per entry `u16` object id + `s32` goodwill; community: `u32` count, per entry `s32` community index + `s32` goodwill |
| 3 | talk contacts, per object | `u32` count, then per contact 16 raw bytes: `u64` game time, `u16` object id (0xFFFF none), 6 padding bytes (content arbitrary; write 0) |
| 4 | encyclopedia articles, per object | `u32` count, then per article: `u64` game time received, `stringZ` article id, `u8` read flag, `u32` article type |
| 5 | news, per object | `u32` count, then per item: `u32` news type, `stringZ` text, `u64` game time, `stringZ` texture, 4 × `float` texture rectangle |
| 6 | named counters | `u32` count, then per entry `stringZ` name and `s32` value (keyed by name, not object id; order below; meaning **unestablished**) |
| 7 | map locations, per object | `u32` count `n`, then `n` × (`u16` object id, `stringZ` location type, `u8` 0, location state: `u16` object id, `stringZ` hint, `u32` flags) |
| 8 | game tasks, per object | `u32` count, then per task the task record (9.8) |
| — | active task | `stringZ` id of the active task (empty if none), `u16` active objective index (0xFFFF none) |
| 9 | statistics, per object | `u32` count, then per section the statistics record (9.10) |

Map locations: only the locations whose flags have bit 0x01 set are written (and counted in `n`);
bit 0x01 is therefore set in every written location's `u32` flags. An object whose locations are all
unflagged still has its entry, with `n` = 0.

**Order of part 6** (static) [XR3]: the game keeps the entries keyed by its own shared copy of each
name, compared by the copy's address in memory, and writes them in that order. The order therefore depends
on memory placement, which a save does not determine. A reader must accept any order; a writer may use
any (e.g. increasing byte order of the names).

**On load** (static) [XR1–XR4]:

- Parts 1 … 5, 7 and 8 are each cleared, then every entry is read and inserted into a map ordered by
  object id; part 6 likewise into its map ordered as above. Entries therefore need not be in increasing
  order. When an id (part 6: a name) occurs twice, the first entry is kept and the later one is read and
  dropped. The game's next save writes each part in its map's order. Part 9 was not examined.
- Map locations: the `u8` after the location type is read and its value ignored; the game writes 0.

The types and order of all fields of this section are established; the field names are believed
from how the values are used (e.g. the XML element a task field is filled from). Which objects own
entries (believed: mostly the player; characters own their known info portions and relations) is
not fixed by the format.

### 9.8 Task record

| Field | Type |
|---|---|
| task id | `stringZ` (id in `config\gameplay\game_tasks.xml`) |
| received | `u64` game time |
| finished | `u64` game time |
| third time | `u64` game time (believed: time limit; **unestablished**) |
| title | `stringZ` |
| objective count | `u32` |
| objectives | objective records |

Objective record:

| Field | Type | Meaning |
|---|---|---|
| `u32` | | **unestablished** |
| state | `u32` | objective state (**unestablished** values) |
| text | `stringZ` | from `<text>` |
| map location type | `stringZ` | from `<map_location_type>` |
| object id | `u16` | target of the map location (from `<object_story_id>`), 0xFFFF none |
| state | `u32` | the same value as the second field |
| map location hidden | `u8` | |
| map location hint | `stringZ` | |
| icon texture | `stringZ` | |
| icon rectangle | 4 × `float` | x, y, width, height |
| article | `stringZ` | from `<article>` |
| info portions to complete | `u32` count + `stringZ` each | `<infoportion_complete>` |
| info portions to fail | `u32` count + `stringZ` each | `<infoportion_fail>` |
| info portions set on complete | `u32` count + `stringZ` each | `<infoportion_set_complete>` |
| info portions set on fail | `u32` count + `stringZ` each | `<infoportion_set_fail>` |
| has functions | `u8` | 1 if any of the four function lists is non-empty |
| function lists | 4 × (`u32` count + `stringZ` each) | only if "has functions": `<function_complete>`, `<function_fail>`, `<function_call_complete>`, `<function_call_fail>` |

On load (static) [XR5, XR6]: both state fields are read into the same place, so the second one's value
is kept. "Has functions" is tested for non-zero: any non-zero value means the four lists follow; 1 with
all four lists empty reads four empty lists. The writer computes the byte from the lists (1 if any is
non-empty, else 0) and writes the lists only then, so the game's next save of such a record writes 0 and
no lists. Each function name read is looked up among the scripts' functions; a name not found is only
logged ("Cannot find script function described in task objective").

### 9.10 Statistics record

| Field | Type |
|---|---|
| detail count | `u32` |
| details | per detail: `stringZ` key, `u32`, `u32`, then a `stringZ` (meanings of the `u32`s and the last string **unestablished**) |
| section key | `stringZ` |

The writer always writes every field. The reader reads each detail's last `stringZ` only if the
simulation header version (section 4) is greater than 2, and the section key only if that version
is not 2 (for version 2 it reads a `u32` legacy code instead). Saves of this game have version 3, so
both are present.

## 10. Relation to the spawn file

- `spawns\all.spawn` is the template of the world: at a New Game objects are created from its
  records (object state, update packet), receive ids, and from then on live in the saves. A save
  contains **all** saved objects; nothing is re-read from all.spawn's object records on load except
  to rebuild the spawn bookkeeping.
- An object created from an all.spawn record keeps that record's object index in its spawn
  packet's **spawn id** field (all.spawn: spawn id = object index in all 8,641 records). Its state
  layout is the all.spawn record's layout, with the id, parent id and flags changed as above.
- Objects created at run time (inventory items handed out from character supplies, scripted spawns)
  appear only in saves; their spawn id, script version and state at creation are in section 10.3.
- The save does not repeat all.spawn's other parts (header, chunks 2 and 3: artefact spawn data and
  patrol paths), which are re-read from the spawn file on load.

Checks of sections 10.1 and 10.2: `checks/start-view/data.py` [S…] in the dirty workspace (run by
its `run.py`), a throwaway parser of `spawns\all.spawn` written from these sections; all pass.

### 10.1 The spawn file's object list

`spawns\all.spawn` (dbb, 4,474,073 bytes; level-loading specification section 2.2) is a chunk sequence of
top-level chunks 0, 1, 2, 3 [S1]. Only chunk 1 holds the object records; chunks 0 (header), 2 and 3 can be
skipped. (Chunk 0 is 44 bytes and begins with `u32 8` [S1]; the level-loading specification, section 5.10,
describes it.)

Chunk 1 is itself a chunk sequence [S1]:

| Sub-chunk id | Size | Content |
|---|---|---|
| 0 | 4 | `u32` object count (8,641) |
| 1 | 2,552,742 | the objects: one sub-chunk per object, ids 0, 1, 2, … in order (object index) |
| 2 | 0 | empty |

Each object's sub-chunk (id = object index `i`) is a chunk sequence of exactly two chunks [S2]:

| Chunk id | Size | Content |
|---|---|---|
| 0 | 2 | `u16`, equal to `i` in every object |
| 1 | varies | a chunk sequence of exactly two chunks: id 0 = **spawn packet** (section 7.2), id 1 = update packet (section 7.3) |

Both packets are stored the same way: `u16 n`, then `n` bytes of packet data (`n + 2` equals the chunk size
in all 17,282 packets) [S2].

In every one of the 8,641 spawn packets the fields of section 7.2 read: message type 1; game type 0 and the
following byte 254 (bytes `00 FE`); respawn time 0, id, parent id and phantom id 0xFFFF; flags with bit 0x20
(values `0x0021` × 8,629, `0x0023` × 11, `0x0029` × 1, the player); version 118; script version 6;
client-data length 0 (a `u16`, as version ≥ 94); spawn id equal to the object index; and the object state
(`s − 2` bytes) ends exactly at the end of the packet [S3]. So, to skip an object, skip its whole chunk
(chunk sizes); to skip the object state within a packet, skip `s − 2` bytes.

**The player's record** is the one object whose spawn packet's section is `actor`. Exactly one such object
exists; it is object index 63 (object name `level_prefix_actor_0001`) [S4].

### 10.2 Worked example: the player's record

The player's spawn packet is 298 bytes (its chunk 300) [S4]. Its fields of section 7.2: message type 1,
section `actor`, name `level_prefix_actor_0001`, bytes `00 FE`, position and angles below, respawn time 0,
id, parent id and phantom id 0xFFFF, flags `0x0029`, version 118, script version 6, client-data length 0,
spawn id 63, data size 222 [S3, S4].

| Field | Value | Bytes |
|---|---|---|
| position x | −246.72630 | `EF B9 76 C3` |
| position y | −24.793261 | `99 58 C6 C1` |
| position z | −134.43387 | `12 6F 06 C3` |
| angle a0 | 0.0043165367 | `BC 71 8D 3B` |
| angle a1 | −1.3962544 | `77 B8 B2 BF` |
| angle a2 | −0.00068671 | `5D 04 34 BA` |

[S4] The position is that of the player's feet and the angles become its camera's yaw and pitch
(world-coordinates specification, sections 2 and 4; the eye above it: player-movement specification,
section 7.1).

Its object state begins with the Object block of section 7.4.1 [S6]:

| Field | Type | Player's value |
|---|---|---|
| game-graph vertex | `u16` | 4 |
| distance | `float` | 0.7 (`33 33 33 3F`) |
| direct control | `u32` | 1 |
| level-graph node | `u32` | 11,713 |
| state flags | `u32` | `0xFFFFFFBF` |
| custom data | `stringZ` | text beginning `[dont_spawn_character_supplies]` |
| story id, spawn story id | 2 × `s32` | −1, −1 (`0xFFFFFFFF`, `0xFFFFFFFF`) |
| visual (Visual block) | `stringZ` | `actors\hero\stalker_novice` |

Vertex 4 is resolved against `game.graph` as in the level-loading specification, sections 2.2 and 5.11 (the
level to load, `levels\l01_escape\`).

### 10.3 Objects created at run time

Objects that are not made from a record of the spawn file: the supplies of a New Game
(`docs/behavior/player-state.md` 3.1, `docs/behavior/new-game-supplies.md`), the objects scripts create
(`docs/behavior/script-api-simulation-registry-and-game-graph.md` 7.1, 7.2), the artefacts anomalies create
(`docs/behavior/script-api-simulation-objects.md` 3.9, 5.4) and the objects the online game creates (an addon taken
off a weapon, rounds unloaded from a weapon, …). All statements here are static. Bracketed labels are the
assertions of `checks/sav-runtime-objects/checks.py` in the dirty workspace (`python3 -I checks.py`).

**Spawn id.** Every simulation object starts with spawn id 0xFFFF when it is constructed [R4]. Only these
creations set another value, and nothing else writes the field (the record reader of section 7.2 aside,
which reads it from a record) [R5]:

| Created | Spawn id in its record |
|---|---|
| from a record of the spawn file (New Game; a script's `create(spawn_id)`) | the record's object index (section 10) [R8] |
| as a member of a group, by the group's object when the group is created | the group's spawn id [R9]; this edition's all.spawn has no record of a group kind [R9b] |
| as an artefact, by an anomaly's artefact spawning (the anomaly's creation step and `spawn_artefacts`, `docs/behavior/script-api-simulation-objects.md` 3.9, 5.4) | the anomaly's spawn id, set right after the artefact is created [R10, R10b, R10c]; for an anomaly made from all.spawn its record's object index |
| any other way: by section (supplies, a script's `create(section, …)` and `create_ammo`, a monster's item, `docs/behavior/script-api-simulation-objects.md` 5.4) | 0xFFFF [R7] |
| by the online game and handed to the simulation (a spawn message) | 0xFFFF: the object is newly constructed, the field is not set, and the server reads the message's value back [R3b, R4, R11] |

The record writer writes the field as it is (section 7.2) [R1]. Apart from the writer, the field is read only by
the two creations that copy it (group members, artefacts) [R6]; that nothing else in the game depends on its value
is **believed** (no other read of it was found).

**Script version.** Every record the game writes carries script version 7, whatever the object: the writer writes
the value of `current_server_entity_version` (section 7.2), not a value kept by the object [R1, R2]. (An object
holds a script version of its own, the one read from its record, 6 for objects made from all.spawn, and 0 for an
object created at run time until it is read from a record [R3, R3b]; it is not written.) The scripted readers of
section 7.5 therefore read every field of a run-time object on load.

**State at creation.** The record of an item created by section, its Item block and the Weapon state and Weapon
update of every weapon at creation are those of `docs/behavior/player-state.md` 3.1 (Weapon state: ammo in reserve
90, ammo in magazine the section's `ammo_mag_size` or 0 when absent, weapon state 0, installed addons from the
creating line, ammo type 0 [R7, R7b, R13]; Weapon update: the same ammo in magazine, a single field written in both
packets [R13b, R13c]). The kinds below add:

| Kind (section 7.4.2) | State at creation | Update at creation |
|---|---|---|
| document | Item, info portion empty (the single byte 0) [R12] | Item update |
| weapon with grenade launcher (scripted kinds included [R16]) | Weapon state as above | grenade mode 0 (`bool8`), the Weapon update, fire mode 0 [R14] |
| shotgun (scripted kinds included [R16]) | Weapon state as above | the Weapon update, fire mode 0, count 0 and no ammo types of loaded rounds [R15] |

(A magazine weapon's fire mode at creation is 0 as well [R15b].) The shotgun's list of loaded rounds is empty at
creation although its ammo in magazine is `ammo_mag_size`. The Item update's first byte and the Weapon update's
zoom at creation are **unestablished** (`docs/behavior/player-state.md` 3.1). These are the values a record carries
while the object has not been online; once it has, the record carries the state the online object gave it
(**believed**, not examined here).

## 11. Loading

### 11.1 What loading needs

1. The `.sav` (section 2), with all five chunks.
2. The spawn file named in chunk 1 with the same identifier, and `game.graph` matching it.
3. The configuration sections of every object (`class` values must name simulation object kinds),
   the scripts of the scripted classes (they read their appended fields, section 7.5), and the
   level data of the level the player is on.

### 11.2 Sequence (static)

**Starting a load.** From outside a game (title menu, load menu without a running simulation,
`load_last_save`) the game starts the server with the options `<name>/single/alife/load` (load
screen: `scripts\ui_load_dialog.script`). The simulation copies `<name>` as the last save (section
1.3) and loads `<name>.sav`; if that fails with the fourth option `load`, it stops ("Cannot find the
specified saved game"); without a fourth option (the level-change restart of section 1.2) a missing
file starts a New Game under that name instead. In a running single-player game the console
command `load <name>` (used by the load screen then) first checks that the file exists and is valid
(section 2), then rewrites the game name in the server options to `<name>` (keeping the rest from
the first `/`) and has the client either reload the simulation in place, when the save's level
(section 11.4) is the current level, or restart the server with the rewritten options (static on
the server and on the client; that the request passes between them as for the level change of
section 1.2 is believed).

**The in-place reload** (static) [XQ1–XQ4]: the client compares the save's level (read from the file
as for the load menu, section 11.4) with the current level; when they are equal and the name is not
empty it reloads in place, otherwise it disconnects and starts the server with the rewritten options
(a full level load). The in-place reload, in this order: unpauses the game if paused; removes every
object of the level (processing the network messages of 6 frames while doing so); destroys the
simulation; resets the server's id pool to a fresh one (section 7.1); shows the loading screen; creates a
new simulation from the server options, which loads `<name>.sav` (reading the save, below) (believed:
the new simulation loads the save as a load started from outside a game does); shows the loading stage
text `st_client_synchronising`; pre-caches 30 frames; ends the loading screen. It does not disconnect,
load the level's data again or recreate the client level, so the client level's automatic-save schedule
(automatic-save timing specification, section 2.2), with its last-save time and suppression counter, is
kept.

**Reading the save**, in this order:

1. Chunk 0 (version check, section 4).
2. Chunk 5: the game time and both factors are set.
3. Chunk 1 and the spawn file (section 6).
4. Chunk 2: every record is read (section 7.1) and the object is entered into the object registry
   under its id.
5. First pass over all objects, in increasing id order: the object's id is reserved in the
   server's id pool, and the object is registered with the simulation's bookkeeping (offline
   location by game-graph vertex for objects with direct control and no parent, story ids,
   scheduling, containment by parent id). Registering the player (spawn flags bit 0x08 with direct
   control) sets up the current level: the level of the player's game-graph vertex, whose objects
   are then tracked as on that level.
6. Chunk 9 (section 9).
7. Second pass over all objects, in increasing id order: each object's post-registration step runs:
   the client-data rule of section 8, and for scripted kinds their scripts' `on_register`.

The client then connects and the level containing the player's object is loaded: the level of the
player's game-graph vertex (believed, as for New Game in the level-loading specification section
2.2; the load menu derives a save's level the same way). Objects on that level near the player are
brought online, applying their client data (section 8).

### 11.3 Writing a save

A save the loader accepts needs, besides the container (section 2): chunk 0 with 3; chunk 5; chunk 1
naming the spawn file with its identifier; chunk 2 with one record per object, each with a unique
id (0 … 0xFFFE), version 118, script version 7 (the value the game itself writes; records copied
from all.spawn keep their 6 unless re-encoded, which the scripted readers also accept, section 7.5),
flags bits 0x20 and 0x01 (plus 0x08, with direct control 1, for the player, section 7.1), a
non-empty object state laid out for its class id (sections 7.4, 7.5), a parent id that is 0xFFFF
or the id of a record written before it (children follow their parent), the player's record first,
and only objects that can be saved (section 7.1; e.g. no bolts); chunk 9 (every count may be 0, the
active task empty with index 0xFFFF). Client data may be empty for every object (section 8). The
picture is optional. Records copied from all.spawn need only their id and flags set. That the game
accepts such a save is unverified (section 16).

### 11.4 Load menu data

For listing, the game opens each save, decompresses it, reads chunk 5 (game time) and the first
object record of chunk 2 (with the record checks of section 7.1); the first record must be the
player's: its Creature health is shown, and the level of its game-graph vertex (`game.graph`). For a
file that is not valid (section 2) the menu shows the configured New Game start time
(`config\alife.ltx`), health 1.0 and the level of the first entry of the game graph's level table
(believed: the level with the smallest level id).

## 12. Game time

Game time is a `u64` count of milliseconds. A calendar date converts as

    days = (Y − 1)·365 + ⌊Y/4⌋ − ⌊Y/100⌋ + ⌊Y/400⌋ + (days of the months before M, with February
           counted as 29 if Y is a leap year) + (D − 1)
    time = ((days·24 + hour)·60 + minute)·60·1000 + second·1000 + millisecond

where Y is a leap year if divisible by 4 and not by 100, or by 400. (Note that the leap day of
year Y is counted by both the ⌊Y/4⌋ terms and the month sum; the formula is the game's.) The New
Game start 01.05.2012 05:30:00 is **63,471,533,400,000** (`u64` bytes `c0 9f 33 1e ba 39 00 00`).
The inverse conversion used for display is **unestablished**.

## 13. Picture file (`.dds`)

With each console `save` (manual or quick) and each periodic automatic save (section 1.1) the game
writes `$game_saves$` + name + `.dds`: a DirectDraw Surface (public format) of **128 × 128 pixels,
DXT1, one mip level**, the frame on screen (with the display gamma ramp applied) scaled down to that
size. It is taken on the next rendered frame after the save is requested, and only in full-screen
mode: in a windowed mode no picture is written (the renderer logs "~ Can't capture screen while in
windowed mode..."). The level-change save and the New Game save have no picture (believed: an
existing `<user>_autosave.dds` from an earlier periodic automatic save is left as it is). A missing
picture does not make a save invalid.

## 14. Game systems a save depends on

For planning, the systems whose state a save carries or whose behavior produces saves, with the
sections that describe them:

1. **Container and compression**: header, LZO1X (2).
2. **Offline simulation** ("A-life"): simulation header (4), game time and its speed (5), every
   object's offline location (game-graph vertex, level node, path progress), online/offline
   switching flags (7.4.1), the spawn binding (6), registration order and the current level on load
   (11.2).
3. **Object model**: object ids and parent/child containment, which objects are saved (7.1, 7.2),
   the per-kind state and update layouts (7.4), configuration sections and class ids.
4. **Spawn file and game graph**: reading `spawns\all.spawn` and `game.graph` (6, 10, 11).
5. **Player character**: health and conditions, money, profile and community, inventory, active
   weapon, movement and physics state (7.4.2 player, 8).
6. **Characters (stalkers, traders)**: profiles, ranks, reputation, communities, restrictions,
   smart-terrain membership, AI memory (7.4, 8).
7. **Monsters**: as characters without trading (7.4, 8).
8. **Items and weapons**: condition, ammunition, addons, inventory placement (7.4, 8).
9. **Anomalies, restrictors, level changers, smart terrains**: shapes, timings, destinations,
   artefact spawning (7.4, 7.5); level changes, which write a save (1.2).
10. **Physics**: item and skeleton physics states, bone states (7.4.1, 8).
11. **Info portions** (story flags), **relations**, **talk contacts**, **encyclopedia**, **news**,
    **map locations**, **tasks and the active task**, **statistics** (9).
12. **Scripting**: scripted server classes (7.5), script binders' saved data (8), scripted
    environment state kept there (e.g. weather, timers: they are saved by the scripts through the
    player's binder, not by a dedicated chunk).
13. **Console and user configuration**: the `save`, `load` and `load_last_save` commands, the
    automatic-save schedule and the persisted last save (1.1, 1.3, 11.2).
14. **Save picture** (13) and the **load menu** (11.4).

There is no separate chunk for weather, the level's static world or the camera: the weather state
is script data (`scripts\level_weathers.script` saves through the player's binder), the camera is
derived from the player.

## 15. Verification facts

From the game data (`spawns\all.spawn`, dbb, 4,474,073 bytes; `config\`; `scripts\`):

- Every one of the 8,641 all.spawn object records parses with the layouts of section 7.4–7.5 so
  that the object state ends exactly at the end of the spawn packet and the update data ends exactly
  at the end of the update packet. Counts per kind: physics object 1,905, anomaly 1,350, stalker
  1,073, restrictor 1,027, hanging lamp 745, item 459, breakable 406, smart zone 376, monster 276,
  plain visual object 256, climbable 232, crow 197, ammunition 96, visual anomaly 92, outfit 44,
  level changer 37, helicopter 27, magazine weapon 17, weapon with grenade launcher 13, vehicle 6,
  shotgun 4, player 1, trader 1, torrid zone 1.
- Update-packet lengths (including the 2-byte message type): player 63, stalker 55, monster 54,
  crow 42, items 3 (415 records: element byte 0) or 22 (44 records: element byte non-zero,
  position and rotation present), outfits 4 (42) or 23 (2), ammunition 5, magazine weapons 12,
  grenade-launcher weapons and shotguns 13, all other kinds 2.
- In all 8,641 records: game type 0, the following byte 254, respawn time 0, id 0xFFFF, parent id
  0xFFFF, phantom id 0xFFFF, version 118, script version 6, client-data length 0, spawn id = object
  index; flags 0x0021 (8,629 records), 0x0023 (11) or 0x0029 (the player, object index 63); every
  record's state flags have bit 0x200 set, and every record with a Skeleton block (physics object,
  stalker, hanging lamp, monster, helicopter, vehicle, player) has skeleton flags bits 0x04 and 0x08
  clear, so all would be saved. No record is a bolt, and no smart terrain is "working". Stalker
  preference counts are 5 and 4 in all 1,073 stalkers, values 0–2.
- The player's record: spawn packet 298 bytes, data size 222, game-graph vertex 4, distance 0.7,
  direct control 1, health 1.0, update `m` = 0.
- The player's update block after the Creature update: movement state 0x0D20, acceleration and velocity
  0x0000 with length 0, radiation 0, active-weapon byte 110 (section 7.4.2) [S].
- The compressed-direction encoding of section 7.4.2, run over 300,009 unit vectors (axes, ±0 and
  random), gives the same `u16` as the original encoder, emulated instruction by instruction [E].
- `spawns\all.spawn` layout (section 10.1): top-level chunks ids 0, 1, 2, 3 of sizes 44, 2,552,770,
  850,944, 1,070,283; chunk 1's sub-chunks ids 0, 1, 2 of sizes 4, 2,552,742, 0, sub-chunk 0 holding
  8,641; 8,641 object sub-chunks, ids 0 … 8,640 in order, each with chunk 0 (2 bytes, value = id) and
  chunk 1 with exactly two chunks (ids 0, 1); in all 17,282 packets the `u16` length + 2 = chunk size
  [S1, S2].
- Sums over all 8,641 records (in file order, double precision): positions (592,183.146, −29,943.946,
  71,704.991); angles (537.2033, 259.2581, −902.9700) [S5].
- The configuration's sections use 127 class ids; each is in section 7.4.2 or 7.4.3.
- `config\system.ltx` (winning copy in dbc) `[script]` `current_server_entity_version = 7`
  (db0: 5, dbb: 6); all.spawn records carry 6, saves written by the game carry 7.
- `config\alife.ltx`: `time_factor = 10`, `normal_time_factor = 10`, `start_date = 01.05.2012`,
  `start_time = 05:30:00`, `autosave_interval = 01:05:00`, `delay_autosave_interval = 00:00:30`;
  game time 63,471,533,400,000.
- Spawn binding of a save of this edition: sub-chunk 0 is the 20 bytes `61 6c 6c 00` + `9a 80 c8 32
  91 73 8f 42 b3 3b 35 90 3c ea d5 44` (chunk payload 20 bytes); sub-chunk 1 is 8,641 empty chunks
  (69,128 bytes); chunk 1's payload is 8 + 20 + 8 + 69,128 = 69,164 bytes.
- The LZO1X test vector of section 2.1.

Invariants of any save written by this game: bytes 0–7 are `ff ff ff ff 03 00 00 00`; the body is
`n` bytes; chunk 0's payload is `03 00 00 00`; chunk 5 is 16 bytes; the first object record is the
player's (section `actor`, flags with bits 0x01 and 0x08); every spawn packet has version 118,
script version 7 and flags bits 0x20 and 0x01; every child record follows its parent; no record is
a bolt.

## 16. Unestablished

- Everything here is static; no save was produced or loaded. Whether the game accepts a save made
  from this text is unverified.
- The meaning of the game-type byte, the byte after it, the respawn time and phantom id, flags
  bit 0x02, and most state-flag bits.
- The meaning of several fields (monster-group `u16`, team-base team values, equipment preference
  contents, torch bit 2, task objective first field and state values, the third task time,
  statistics detail fields, named counters).
- The order of the player update's quaternion components (believed: scalar last, section 7.4.2).
- Skeleton flags bit 0x01's use when an object comes online; the meanings of a vehicle door's state
  values other than 3; the senders of the simulation's request for a state collection (section 7.4.1).
- Most of the client data (section 8): wound records, AI memory, helicopter state; the rows marked
  believed; the script binders' data is defined by the shipped scripts. How the PDA's display name is
  composed and how the zoom controls change the binoculars' zoom factor.
- Whether anything depends on an object's spawn id (section 10.3; believed: nothing beyond the two
  creations that copy it); the exact level-selection rule on load (believed:
  the player's game vertex).
- What loading does with a repeated or out-of-order entry of chunk 9's part 9 (statistics).
- The inverse of the game-time conversion.
- When a save fails (section 1.4): what a record longer than 8,192 bytes does; which bytes a file whose write
  failed keeps and what loading such a file does; whether the last save set before a fatal error reaches the
  user configuration file.

## 17. Provenance

- Date: 2026-11-24 (second revision the same day: the level-change save, the persisted last save,
  the can-save rules per kind, exact chunk assertion texts, the load order, legacy version ranges,
  the statistics conditions, the client-data discard rule on load, and corrections of the zombie,
  projectile, graph-point and team-base entries; third revision: the four scripted kinds that keep
  client data on load).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG): archives `gamedata.db0` …
  `gamedata.dbd`; binaries `bin\xrGame.dll`, `bin\xrCore.dll`, `bin\XR_3DA.exe`,
  `bin\xrRender_R1.dll`.
- No saved game existed, and the original game was not run (no Windows environment was available).
- Binaries: static analysis (Ghidra 12.2, headless: disassembly and decompilation) of saving and
  loading of the simulation, the container and its compressor and decompressor, the object
  serialisation of every object kind and the object factory, the client-state collection and its
  use on load, the registries, the save, load and last-save console commands and the console
  configuration file, automatic saving, the level-change handling, the load-menu reader and the
  renderer's save picture.
- Data: `spawns\all.spawn` (all records parsed with the layouts above by a throwaway parser written
  from this text), `config\system.ltx` tree (class ids of every record and every section),
  `config\alife.ltx`, `scripts\class_registrator.script`, `scripts\se_*.script` (among them
  `scripts\se_stalker.script`, `scripts\se_car.script`, `scripts\se_zones.script` and
  `scripts\se_item.script` for `keep_saved_data_anyway`), `scripts\lua_help.script`,
  `scripts\smart_terrain.script`, `scripts\utils.script`, `scripts\ui_load_dialog.script`,
  `scripts\ui_main_menu.script`, `config\gameplay\game_tasks.xml`.
- The spawn file's object list and the player's record (sections 10.1 and 10.2) were established on
  2026-11-23 in the investigation of the start view (static analysis of the reading of spawn records,
  checked over all 8,641 records by an independent throwaway parser) and moved here on 2026-11-27 without
  new investigation.
- The LZO1X description was checked by a decoder written from section 2.1 against the test vector
  and against 306 streams produced by an independent LZO1X-1 compressor (the publicly available LZO
  library) from varied inputs, including all.spawn and inputs of 0–13 bytes; the library reproduces
  the test vector byte for byte.
- Section 10.3 (objects created at run time) was added on 2026-12-01: static analysis of `bin\xrGame.dll`
  (the existing headless Ghidra decompilation and instruction listing of the whole library, its run-time type
  information for the object kinds' tables) of the construction of simulation objects, of documents and of every
  weapon kind, the record writer and reader, the creation by section, from a record, of group members, of an
  anomaly's artefacts and on the online game's paths, and every write and read of the spawn id; data: the winning
  `config\system.ltx` tree, `spawns\all.spawn` (record kinds), `scripts\se_item.script`,
  `scripts\class_registrator.script`. Checks: `checks/sav-runtime-objects/checks.py` (25 assertions). No
  debugging or execution.
- The player update block (section 7.4.2: movement state flags, acceleration, velocity, radiation, active
  weapon, the physics element count and its single-player rule, physics state, interpolation data, the
  compressed-direction encoding, what loading does with the block) was established on 2026-12-01: static
  analysis (headless Ghidra decompilation and instruction listings) of `bin\xrGame.dll` (the player's network
  export and creation, its movement update, input handling and turning, the character physics state, the
  simulation's player record reader and writer, the game-type table and the action table) and of
  `bin\xrCore.dll` (the direction encoder and decoder, emulated in the check); data: `spawns\all.spawn`.
  Checks: `pupd/checks/c1_direction_encoding.py`, `c2_player_block.py` (44 assertions),
  `c3_allspawn_values.py`. No debugging or execution.
- The saved state of movable bodies and loose items (section 7.4.1: skeleton flags 0x01, 0x02, 0x04 and
  0x08, the bone state's quaternion components and box, the vehicle's bone-state fields, the Item update's
  flag 0x20 and rotation, where the Item update comes from; section 8: the physics flag and the item block's
  physics state) was established on 2026-12-01: static analysis (the existing headless Ghidra decompilation and
  instruction listing of the whole of `bin\xrGame.dll`, its run-time type information for the kinds' tables) of
  the Skeleton block's reader and writer and every kind's bone-state reader and writer, the collection of the
  online objects' state and its reading by the simulation, the online skeleton's state writer and restore,
  its breaking apart and scheduled removal, the physics element's state and orientation getter, the physics
  shell's activation and enabling, the online item's update writer, client-data writer and reader. The
  quaternion order of the physics library is from ODE's public documentation. Checks:
  `checks/sav-movable-bodies/checks.py` (30 assertions). No debugging or execution.
- What happens when a save cannot be made or written (section 1.4) was established on 2026-12-02: static
  analysis (the existing headless Ghidra decompilations of the whole of `bin\xrGame.dll` and `bin\xrCore.dll`,
  instruction listings of both, their import tables and run-time type information) of the `save` console
  command, the server's handling of the save request, the save writer and the record writer, the state and
  update writers of every server object kind with the functions they call directly, the chunk writers, the
  engine's file writer (open, block write, close, file index), the resolution of path aliases, the engine's
  invalid-parameter and out-of-memory handlers, and the renderer's imports. The C runtime's behaviour (`wb`
  truncation, size-checked string functions invoking the invalid-parameter handler, the release runtime
  passing no texts to it) is from its public documentation. Checks: `checks/sav-save-failures/checks.py`
  (36 assertions). No debugging or execution.
- The parent's child list (section 7.1), the player's angles at an ordinary save (section 7.4.1), the client
  data of torches, ammunition, weapons and the PDA and the player's client data (section 8), chunk 9 on load
  and the order of its part 6 (sections 9, 9.8) and the in-place reload (section 11.2) were established on
  2026-12-02: static analysis (the existing headless Ghidra decompilation and instruction listing of the whole
  of `bin\xrGame.dll`, its run-time type information for the kinds' tables, its strings) of the object record
  writer and the simulation's registration of objects, the server's spawn, ownership, transfer and reject
  handling, the detaching of items, the id pool, the chunk 9 writer and reader with their map insertions,
  the map location and task objective readers and writers, the `load` command, the server's and the client's
  handling of the load request, the in-place reload, the client data writers and readers of every item kind
  and of the player (inventory owner, player condition with its tutorial and weight checks, physics shell
  handling), the online player's update writer and coming online, and the simulation's reading of the
  player's update; data: `spawns\all.spawn` (parent ids). Checks: `checks/sav-gaps-1416/checks.py`
  (36 assertions). No debugging or execution.
- No leaked source code, derived projects or third-party documentation of the engine were used.
  LZO1X and DDS are public formats.
- Section 7.4.3's row of unregistered ids was revised on 2026-12-02: static analysis (the existing headless Ghidra
  decompilation of the whole of `bin\xrGame.dll`) of the creation by section, the factory lookup and their callers;
  data: the `class` keys of `config\` and the shipped scripts. Check: `checks/conflicts-1979/run_all.py` [UC1].

## Gaps found in review

- The Item update's rotation (section 7.4.1): the length below which the quaternion is written as
  `(0, 0, 1, 0)` is not given.
- The player update's interpolation data (section 7.4.2, `m` > 1): the order of the four rotation
  components and which orientation they encode are not given.
- When a save fails (section 1.4): what a failure to create or to write the picture file (section 13)
  does is not given (only that a folder refusing the save is believed to refuse the picture too).
- When the tutorial check of the player condition flags (section 8) runs: besides a single-player game it
  runs only while the player's health is above 0, with a further condition of the program not given.
