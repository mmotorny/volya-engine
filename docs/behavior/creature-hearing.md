# Creatures' hearing

How the stalkers, the monsters and the player of S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition) hear: which
objects the sound system's reports reach and with which loudness, how a stalker's hearing weighs a sound by its kind
and compares it with a threshold that rises with loud sounds and falls back over time, how a monster compares it with
its own threshold and hearing distance, the kind numbers a monster gives sounds, and the player's own noise level.
This is spec CH-14 (`creature-hearing`) of the approved scoping specification `docs/behavior/characters-scope.md`
(its section 5 row CH-14 and its "Gaps found in review" apply).

Builds on (not repeated here):

- `docs/behavior/sound-positional.md` (cited as **S2**): emitters, their position, volume and the **reports to the
  AI** (its 5.5: when a report is made).
- `docs/formats/sound-ogg-params.md` (cited as **S1**): the **max AI distance**, the AI sound type and its flag
  names (its 7.1, 7.2); type values below are written in hexadecimal with S1's names.
- `docs/behavior/sound-occlusion.md` (cited as **S6**): the occlusion factor applied to the loudness reaching an AI
  hearer (its 5, "Loudness heard by AI hearers").
- `docs/behavior/script-api-sound.md` (cited as **T**): `set_sound_threshold` and `restore_sound_threshold` (its
  7.1), `SoundInfo.danger` (its 7.4), which refers to the kind numbers of section 5.
- `docs/behavior/script-api-object-event-callbacks.md` (cited as **OC**): the script callback 17 `sound`.
- `docs/behavior/script-api-object-binders.md` (cited as **OB**): the order of spawning (its 5.1).
- `docs/behavior/script-api-relations-community-and-ranking.md` (cited as **Q**): the relation values `friend` 0,
  `neutral` 1, `enemy` 2, `dummy` 3.
- `docs/formats/ltx-config.md`: reading `config\system.ltx` (a missing key read without a default is fatal).

Conventions:

- **Now** is the device's game time in milliseconds (T's "now").
- A **creature** is a stalker or a monster (the scoping spec's sense); its **section** is its `config\system.ltx`
  section. A creature's **team**, **squad** and **group** are its section's `team`, `squad` and `group` keys (−1
  when absent) [H-8].
- The **source** of a sound is the object the sound was played for (S2's owner; T's sound's object).
- What a hearer **records** (remembers) of a sound, for how long, and the hit memory are CH-15's
  (`creature-memory`); this spec ends where a sound is handed to them.
- "The game library" is `bin\xrGame.dll`, "the sound library" `bin\xrSound.dll`, "the executable" `bin\XR_3DA.exe`
  (1,636,424 bytes, MD5 `ba3ad0127bff6619ed991a7c82d8b946`) [H-1].
- Each fact is **static** (from static analysis of the binaries), **measured** (from the game data), **believed**
  (inferred; the reason is given) or **unestablished**. No binary was run.

**Checks.** Every claim carries a tag [H-*n*]. The checks are one script in the dirty workspace,
`checks/creature-hearing/run_all.py` (`python3 -I run_all.py`), reading the binaries' bytes and run-time type
information, the evidence of read-only headless static analysis it produces (helpers beside it), the extracted
configuration and scripts and the records of `spawns\all.spawn`; `model.py` beside it implements sections 2 – 4 from
this text and reproduces section 7. All checks pass (`ALL PASS 26`).

## 1. Who hears (static)

Three kinds of object hear [H-2]:

- **stalkers** (the classes `AI_STL_S` and `AI_STL` of the sections): section 3;
- **monsters** (every `SM_*` class: the 17 monster kinds): section 4;
- **the player**: section 6.

The trader (`AI_TRD_S`) and the crows hear nothing [H-2].

An object is reached by reports only while it carries a **hearing flag** [H-3, H-8]:

- loading a creature's section clears it [H-8];
- a creature's spawning sets it when the creature's health is above 0 at that moment; a creature spawned dead never
  gets it [H-8];
- the player sets it at spawning and again at each of its updates [H-8].

Whether a creature's death clears the flag is **unestablished**; the hearing of sections 3 and 4 ignores sounds
while the hearer's health is not above 0 anyway (3.2, 4.1).

## 2. From the report to the hearer (static)

### 2.1 Taking a report

When S2 makes a report for an emitter (its 5.5), it gives the **range** *r* = min(*v* · *M*, *M*), where *v* is the
emitter's **volume factor** (the volume set on the emitter, 1 when it starts; S1 7.1) and *M* its max AI distance;
reports are made only for a sound with an AI sound type other than 0 and with a source [H-6]. The report is then
handled as follows [H-3]:

1. Nothing happens before the device has moved its first frame since its run started [H-4].
2. If the sound's source is **marked for destruction** (the object is being removed) [H-7], the sound loses its
   source and the report is dropped [H-3]. A report for a sound without an emitter is dropped too [H-3].
3. *r* is limited to 0.1 … 500 [H-3].
4. The **sound position** *P* is the emitter's position; for a 2D emitter (S2) the listener position is added to it
   [H-3].
5. The candidates are the objects with the hearing flag whose space-partition bounds overlap the axis-aligned box
   of centre *P* and half-size min(*r*, *M*) on each axis [H-3]; **believed**: overlap of the object's bounding
   sphere with the box, as for the engine's other box queries. Objects marked for destruction and objects that
   cannot hear (section 1) are skipped [H-3, H-2].
6. For each candidate, with *d* the distance from *P* to the centre of the candidate's bounding sphere [H-3]:
   - if *d* > *M*: skipped (the limit is *M*, not *r*);
   - the **loudness** is *p* = (1 − *d* / *M*) · *v*; if *p* ≤ 10⁻⁷: skipped;
   - *p* is multiplied by S6's factor along the segment from the candidate's centre to *P* (jitter radius 0.2);
     if the product is ≤ 10⁻⁷: skipped;
   - otherwise an **event** (hearer, sound, *p*) is queued [H-3].

So a hearer within the box but farther than *M* hears nothing, and the volume factor scales both the range and the
loudness. Worked values: section 7.

### 2.2 Delivering the events

Once per application frame the queued events are delivered, **the last queued first**, and removed [H-5]. For each
event whose sound still has an emitter, the hearer is told: the sound's source, its AI sound type, the sound's user
data, the emitter's position **at delivery** (not *P*; for a 2D emitter without the listener position added), and
*p* [H-5]. An event whose sound has lost its emitter by then is removed without effect [H-5]. Where the delivery
lies relative to the sound system's update and the objects' updates in a frame is **unestablished**; **believed**:
a report made in one frame is delivered at the next delivery, within a frame.

## 3. Stalkers (static)

### 3.1 Parameters

Read from the stalker's section when the section is reloaded (OB 5.1 step 2) [H-12, H-13]; **believed** that the section
given is the creature's own (the reload is handed the section the object was loaded from):

| Key | Meaning | Default when absent |
|---|---|---|
| `sound_threshold` | **base threshold** *T*₀ | 0.05 |
| `self_sound_factor` | **drop factor** *s* | 0 |
| `self_decrease_quant` | **decay period** *q* in ms (unsigned integer) | 250 |
| `self_decrease_factor` | **decay base** *f* | 0.95 |
| `sound_perceive_section` | the section the kind factors are read from | the stalker's own section |

The **kind factors**, read from that section [H-12]:

| Key | Applies to types with | Default |
|---|---|---|
| `weapon` | all bits of `weapon` (0x80000000) | 10 |
| `item` | the bit `item` (0x40000000) | 1 |
| `npc` | the bit `monster` (0x20000000) | 1 |
| `anomaly` | the bit `anomaly` (0x10000000) | 1 |
| `world` | the bit `world` (0x08000000) | 1 |

At reinitialisation (OB 5.1 step 4) the **current threshold** *T* becomes *T*₀, the **last time** becomes 0 and the
hearing's link to its storage is cleared [H-13]. So *T* starts equal to *T*₀ (T 7.1 left this believed). The link is
set again when the stalker, spawning with health above 0, registers in its team, squad and group: stalkers of one
group share it (the storage is CH-15's) [H-14]. While the link is not set, every sound is ignored (3.2 step 1) [H-10].

### 3.2 Hearing a sound

Given (source, type, position, *p*) by 2.2, a stalker that is not marked for destruction does, in order
[H-9, H-10, H-11]:

1. If its storage link is not set: nothing more.
2. **Script hook:** if the source is not nil, the sound (source, type, position, *p*) is queued for OC's callback
   17 `sound` [H-16]. The loudness given is *p*, unweighted (before step 5). (Delivery of the callback is OC's.)
3. **Decay:** with *e* = now − last time (as an unsigned 32-bit number), *T* ← max(*T*₀, *f*^(*e*/*q*) · *s* · *T*)
   [H-11].
4. If the stalker's health is not above 0: nothing more (the last time and *T* are not changed further) [H-10].
5. **Weighting:** the **perceived loudness** *p*′ is *p* multiplied by each kind factor whose bits the type has (several
   may apply: 0x28000000 is multiplied by `npc` and `world`) [H-10].
6. If *p*′ ≥ *T* [H-10]:
   - if the type has all bits of `weapon_shoot` (0x80200000), the source is a living creature, its identity differs
     from the stalker's and its team differs from the stalker's: the source is entered in the stalker's hit memory
     as if it had hit it (CH-15's) [H-10]; **Disputed in review:** "a living creature" is wrong in both words: the
     test is on the source's class, not its health, and it passes for every object with health, which includes the
     player and the trader as well as stalkers and monsters (crows and items do not pass); a dead source passes too;
   - the sound is handed to the stalker's sound memory with (source, type, position, *p*′) (CH-15's), except when
     the stalker currently has an enemy and the sound has no source [H-10]. The memory does not record a sound whose
     source is the stalker itself or an object the stalker holds [H-15].
7. The last time ← now; *T* ← max(*T*, *p*′) [H-10]. This happens whether or not step 6 applied.

Consequences:

- A loud sound raises *T* to its perceived loudness, so quieter sounds that follow are not heard. *T* falls back
  only when the next sound arrives (step 3), by the factor *s* · *f*^(*e*/*q*), never below *T*₀; with *s* = 0 (the
  default) *T* is back to *T*₀ at every sound.
- The stalker's own sounds reach it like any other (2.1) and so raise *T* (the purpose of the drop factor's name),
  though they are not recorded (step 6).
- `set_sound_threshold(v)` (T 7.1) sets *T*; the next sound's step 3 brings it to at least *T*₀.
  `restore_sound_threshold()` sets *T* to *T*₀.

### 3.3 Values in this edition (measured)

| Sections | `sound_threshold` | `self_sound_factor` | `self_decrease_quant` | `self_decrease_factor` | `sound_perceive_section` |
|---|---|---|---|---|---|
| 86 of class `AI_STL_S` (`stalker` and its descendants) | 0.08 | 0.1 | 250 | 0.95 | `stalker_sound_perceive` |
| 8 of class `AI_STL_S` (`stalker_zombied`, `stalker_fresh_zombied`, …) | 0.5 | 0.1 | 250 | 0.95 | `stalker_sound_perceive` |
| `m_izgoy` (class `AI_STL`) | 0.05 | 1.0 | absent (250) | absent (0.95) | absent |

`[stalker_sound_perceive]` (`config\creatures\m_stalker.ltx`): `weapon` 2, `item` 0.5, `npc` 1, `anomaly` 0,
`world` 0.2 [H-22]. `m_izgoy`'s own section has none of the five keys, so it uses the defaults (`weapon` 10, the
others 1) [H-22]. With `anomaly` 0 a stalker never hears anomaly sounds [H-22, H-10].

## 4. Monsters (static)

### 4.1 Hearing a sound

Given (source, type, position, *p*) by 2.2, a monster does, in order [H-17]:

1. If its health is not above 0, or the source is the monster itself: nothing.
2. If the type is 0xFFFFFFFF: nothing.
3. With *d* the distance from the monster's position to the sound's position: if *d* > its `max_hear_dist`:
   nothing.
4. **The source:**
   - if the source is a living creature: it counts only when its team differs from the monster's, the monster's
     relation to it (Q) is `enemy` (2) or 3 (`dummy`), and its health is above 0 [H-18]; otherwise nothing more
     happens (but see the note below);
   - otherwise (no source, or not a creature): a type with all bits of `item_hide` (0x41000000) is ignored.
   **Disputed in review:** "a living creature" and "not a creature" are wrong as defined in this spec: the first
   branch is taken for every source object with health whatever its health (the player and the trader as well as
   stalkers and monsters; not crows or items); the health above 0 is the separate condition stated. So a sound of
   the player is judged by its team, the relation and its health, not by the `item_hide` rule.
5. A type with all bits of `weapon_shoot` (0x80200000) has its loudness set to *p* = 1 [H-17].
6. A type with all bits of `weapon_bullet_hit` (0x80080000) heard at *d* < 2 is noted by the monster, with its
   source, as a near bullet hit (its use is CH-22's) [H-17].
7. **Script hook:** as 3.2 step 2, with the *p* of step 5 [H-16, H-17].
8. If *p* ≥ the monster's `SoundThreshold`: the sound is handed to the monster's sound memory with (kind of section
   5, source, position, *p*, now) (CH-15's) [H-17].

Note to step 4: when a living source does not count, the monster notes its time and source only for a type having
all of the bits 0x20002000, 0x20010000 and 0x20020000 at once [H-18]; no AI sound type of this edition's files has
them (S1 7.2), so this has no effect on its data.

A monster has no current threshold of its own beyond `SoundThreshold`: nothing raises it, and T's
`set_sound_threshold` and `restore_sound_threshold` act on the hearing of section 3, which a monster's hearing does
not use [H-17, H-10]. Monsters apply no kind factors.

### 4.2 Parameters

`SoundThreshold` and `max_hear_dist` are read from the monster's section when it is loaded; both are required (a
missing key is fatal) [H-20]. At spawning, when the record's custom data has a section `[settings_overrides]`, each of
the two keys present there replaces the section's value for this monster [H-20]. No record of `spawns\all.spawn` has
such a section [H-24].

Values in this edition (measured; 68 sections, all of one class alike) [H-23]:

| Class | `SoundThreshold` | `max_hear_dist` | Class | `SoundThreshold` | `max_hear_dist` |
|---|---|---|---|---|---|
| `SM_BLOOD` | 0.05 | 80 | `SM_FLESH` | 0.07 | 40 |
| `SM_BOARW` | 0.06 | 60 | `SM_GIANT` | 0.1 | 50 |
| `SM_BURER` | 0.06 | 60 | `SM_IZLOM` | 0.06 | 80 |
| `SM_CAT_S` | 0.06 | 95 | `SM_POLTR` | 0.06 | 60 |
| `SM_CHIMS` | 0.06 | 90 | `SM_P_DOG` | 0.05 | 60 |
| `SM_CONTR` | 0.06 | 60 | `SM_SNORK` | 0.02 | 60 |
| `SM_DOG_F` | 0.05 | 60 | `SM_TUSHK` | 0.06 | 50 |
| `SM_DOG_P` | 0.05 | 60 | `SM_ZOMBI` | 0.06 | 30 |
| `SM_DOG_S` | 0.04 | 60 | | | |

No monster section has `sound_threshold` [H-23].

## 5. The monsters' kind numbers (static)

A monster's sound memory receives a **kind number** for the type, decided by the first matching row [H-19]:

| Order | Condition on the type | Kind |
|---|---|---|
| 1 | neither all bits of `weapon` (0x80000000) nor any bit of `world` or `monster` (0x28000000) | 18 |
| 2 | all bits of `weapon_reload` (0x80040000) | 3 |
| 3 | `weapon_shoot` (0x80200000) | 0 |
| 4 | `item_take` (0x40800000) | 4 |
| 5 | `item_hide` (0x41000000) | 5 |
| 6 | `weapon_empty` (0x80100000) | 7 |
| 7 | `weapon_bullet_hit` (0x80080000) | 2 |
| 8 | `monster_die` (0x20020000) | 8 |
| 9 | `monster_injure` (0x20010000) | 9 |
| 10 | `monster_step` (0x20008000) | 10 |
| 11 | `monster_talk` (0x20004000) | 13 |
| 12 | `monster_attack` (0x20002000) | 1 |
| 13 | `world_object_break` (0x08000400) | 16 |
| 14 | `world_object_collide` (0x08000200) | 17 |
| 15 | otherwise | 18 |

"All bits" means the type has every bit of the value. Rows 4 and 5 are never reached, as row 1 catches those types;
`world_ambient`, `world_object_explode` and 0x28000000 give 18. These are the numbers T 7.4's `danger` compares with 8.
What the memory keeps of each kind is CH-15's.

## 6. The player (static)

The player's hearing keeps a **noise level**, 0 at spawning [H-21]. A sound reaching the player (2.2) whose source is
the player raises it to *p* when *p* is greater; other sounds have no effect [H-21]. At each of the player's updates it
falls by 0.3 per second (0.3 times the frame's time step in seconds); no lower limit is applied at that point
[H-21]. Which code reads the noise level is **unestablished** (no reader was found in the game library).

## 7. Verification facts

Worked examples, computed by `model.py` from sections 2 and 3 [H-26]:

| Case | Result |
|---|---|
| *M* = 50, *v* = 1, hearer 20 m from the sound, no occlusion | *p* = 0.6 |
| same, hearer 60 m away | not heard (*d* > *M*) |
| a stalker of `[stalker]` (*T* = *T*₀ = 0.08, last time 0) hears at now = 10,000 a `weapon_shoot` (0x80200000) with *p* = 0.6 | *T* stays 0.08 at step 3; *p*′ = 1.2 ≥ 0.08: handed on; *T* = 1.2 |
| 100 ms later, a `monster_step` (0x20008000) with *p* = 0.3 | step 3: *T* = max(0.08, 0.95^0.4 · 0.1 · 1.2) ≈ 0.1176; *p*′ = 0.3: handed on; *T* = 0.3 |
| 100 ms later, a `world_ambient` (0x08000080) with *p* = 0.3 | *T* = 0.08; *p*′ = 0.06 < 0.08: not handed on; *T* stays 0.08 |
| at now = 20,000, an `anomaly_idle` (0x10000800) with *p* = 0.9 | *p*′ = 0: not handed on |
| kind numbers of 0x80200000, 0x20002000, 0x20004000, 0x08000080, 0x28000000, 0x40800000, 0x80080000 | 0, 1, 13, 18, 18, 18, 2 |

Scripts: no shipped script sets the callback `sound` (one line of `xr_motivator.script` that would is commented out),
and none calls `set_sound_threshold` or `restore_sound_threshold` [H-25].

## 8. Unestablished

- Whether a creature's death clears its hearing flag (section 1).
- The exact overlap test of the candidates' box query (2.1 step 5; believed bounding sphere against box).
- Where the delivery of events lies in a frame relative to the sound system's and the objects' updates (2.2).
- That the section given to the stalker's hearing at reload is the creature's own (3.1; believed).
- Which code reads the player's noise level (section 6).

## Provenance

- Date: 2026-12-02. Game: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build): `bin\XR_3DA.exe`,
  `bin\xrGame.dll`, `bin\xrSound.dll`; the archives `gamedata.db0` … `gamedata.dbd`.
- Data examined: `config\system.ltx` and the files it includes (every character and monster section), the 439 shipped
  scripts, the records of `spawns\all.spawn`.
- Analysis: static analysis (decompilation and disassembly with Ghidra, headless and read-only) of the executable,
  the game library and the sound library; run-time type information and constants read from their bytes. No program
  was executed. No leaked source code, derived engines, third-party engine documentation or recollection was used.

## Gaps found in review

- The sound library makes a report only while one further global condition of the sound system holds, besides the
  AI sound type, the source and the range of S1 7.1; what that condition is and when it holds is not described.
