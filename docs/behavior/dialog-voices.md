# Phrase voices

Behaviour specification DG-8 of the dialogue scoping specification (`docs/behavior/dialogue-scope.md`, sections
1.4, 2.9 and 4) for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition): the voice files of dialog phrases.
It covers which phrase has a voice and which file it is, when a voice starts, how and from where it is played,
what stops it (a new phrase, the end of the talk, the switch to trade, the end of the file), and whether it
delays the next phrase.

It builds on, without repeating:

- `docs/behavior/dialog-flow.md` (DG-4, cited as `flow`): who says each phrase and when, the **line** of a phrase
  and when it is added (its 2.1, 3, 4, 5.3), the talk screen's closing (7);
- `docs/behavior/talk-window.md` (cited as `window`): the answer log and a phrase's entry (6.1, the
  string-table translation of the phrase's text);
- `docs/behavior/talk-window-input.md` (cited as `input`): the talk screen's closing and its routes (5), the
  trade button's message 45 (3.4);
- `docs/behavior/script-api-dialogs-and-trade.md` (cited as `R`): `switch_to_trade` (5.1), `set_trader_sound`
  and the trader members (6);
- `docs/behavior/sound-positional.md` (cited as `S2`): creating, playing, stopping and discarding a sound (3,
  4.4), the effects category (3.1, 5.4), 2D emitters (5.3, 7.3), voices and their priority (6), the
  duration of a file (2);
- `docs/formats/sound-ogg-params.md` (cited as `S1`): how a sound name finds its file, the required format, a
  file's parameters, the AI sound type and the value "unspecified" (7.2), reports to the AI (7.1);
- `docs/formats/dialog-files.md` (cited as `files`): phrases, their `text`, links;
- `docs/formats/ltx-config.md` section 10 (path aliases);
- `docs/behavior/dialogue-scope.md` (cited as `DG`; *player character*, *partner*, the trader's logic
  `B-trader`).

Conventions:

- "The program" is the shipped `bin\xrGame.dll` (6,246,400 bytes) together with the sound library
  `bin\xrSound.dll` (229,376 bytes) [B0].
- A phrase's **text** is the value of its `text` element as written in the dialog file (`files`), before any
  string-table translation; the line shows its translation (`window` 6.1).
- Every fact carries its check, cited by label in brackets: `D`*n* are assertions of
  `checks/dialog-voices/c_data.py` (the game data), `B`*n* of `checks/dialog-voices/c_bin.py` (static analysis of
  the two program files, read from the decompilation and disassembly that `checks/dialog-voices/ghidra.py`
  re-creates and from the full decompilation of the game library). `run_all.py` runs both; all pass.
  **Static** marks a fact read from the program and not observed at run time; **believed** a reading with its
  reason; **unestablished** what could not be settled statically.

## 1. Which phrase has a voice

A phrase's **voice** is the file `sounds\characters_voice\dialogs\`*text*`.ogg` of the game's sound files
(`$game_sounds$`, which `fsgame.ltx` defines as `gamedata\sounds\`, `ltx-config` 10), *text* being the phrase's
text (static) [B1, B2, D8]. So:

- the file is chosen by the text alone: the dialog, the phrase id and the speaker play no part; any phrase whose
  text equals a file's name has that voice, also a phrase added by a script (DG-9) [B1, B1b, B2];
- a phrase without text has no voice (it adds no line either, `flow` 3) [B1];
- a phrase whose text has no such file has no voice [B2].

The text is used as written: the program builds the path from it in a buffer of 520 bytes [B2]. The longest
phrase text of the listed dialog files has 45 characters [D4], so the path never comes near that size; what a
longer text would do is **unestablished**.

### 1.1 The files of this edition

The folder holds 62 files, all Ogg Vorbis, mono, 44,100 Hz as `S1` requires [D1]. 60 of them are named after
the text of exactly one phrase of the listed dialog files, phrase *id* of dialog *d* for the file
*d*`_`*id*`.ogg`; the other two, `yantar_general_ucheniy_talk_start_1111.ogg` and
`yantar_general_ucheniy_talk_start_51111111.ogg`, are no phrase's text, and no shipped script names any of the
60 texts [D3, D9]. So in this edition exactly these 60 phrases have a voice. They belong to 16 dialogs [D3b]:

| Dialog | Kind (character files) | Voiced phrases |
|---|---|---|
| `bar_bar_barmen_start` | start dialog | 121, 13121, 1314, 151, 15111, 171, 1721, 17212, 2, 221 |
| `cit_doctor_hello_dialog` | start dialog | 11 |
| `cit_doctor_main_dialog` | actor dialog | 1, 2, 3, 4, 5, 6 |
| `escape_trader_jobs` | actor dialog | 6, 611, 61111, 6111111, 611111111 |
| `escape_trader_start_dialog` | start dialog | 111, 3, 321 |
| `oso_chernobyl_crush`, `oso_death_truck`, `oso_stalker`, `oso_what_about_me`, `oso_what_is_the_zone`, `oso_what_next`, `oso_who_are_you`, `oso_why_chernobyl` | actor dialogs | 1 of each |
| `oso_osoznanie_start` | start dialog | 11, 21 |
| `yantar_general_ucheniy_talk_start` | start dialog | 11, 12, 1211, 211, 21111, 211143, 31, 3111, 311111, 41, 4111, 411111, 41111111, 51, 5111, 511111, 511111111, 61, 71, 8111, 91, 9111, 9113 |
| `yantar_help_scientist` | start dialog | 111111, 21 |

"Start dialog" means the dialog is named only in `start_dialog` elements of the character files, "actor
dialog" only in `actor_dialog` elements [D5]. Five voiced phrases cannot be reached from their dialog's phrase
`0` through links: `cit_doctor_main_dialog` 6, `escape_trader_start_dialog` 111,
`yantar_general_ucheniy_talk_start` 12, 1211 and 211143 [D5]. Each of the other 55 is reached only at an even
number of links from phrase `0` in a start dialog or only at an odd number in an actor dialog [D5]. Since the
speakers alternate from the starter (`flow` 3 step 1), the partner starts start dialogs (`flow` 2.1) and the
player character its own dialogs (`flow` 2.2), **every reachable voiced phrase is said by the partner**
(believed: it rests on each dialog being started only in the way its kind suggests, which is DG-3's).

Their parameters (`S1`) [D2]:

| Files | Min distance | Max distance | Base volume | AI sound type | Max AI distance |
|---|---|---|---|---|---|
| the 10 of `bar_bar_barmen_start` | 2 | 75 | 1 | 0x20004000 (`monster_talk`) | 30 |
| 41 others | 2 | 75 | 1 | 0x20004000 (`monster_talk`) | 25 |
| `escape_trader_jobs_611111111` and the 10 of the `oso_` dialogs | 1 | 300 | 1 | 0 | 300 |

The archive also stores a file `sounds\characters_voice\dialogs.rar` [D8]; it is never looked up, since the
program asks only for names ending in `.ogg` (believed unused, as `DG` 1.4 says) [B2].

## 2. When a voice starts

A voice starts when its phrase's line is added: right before the phrase is said (`flow` 3), by whoever makes it
say the phrase, that is in the three places where a line is added (static) [B1, B1b, B1c]:

- the partner's opening at talk start (`flow` 2.1 step 2, phrase `0`);
- the partner's answer (`flow` 4);
- the player character's question click (`flow` 5.3), also when it starts a dialog (`flow` 2.2).

A phrase the program says for the player character without a click (`flow` 5.1 step 3) has no text and so no
line and no voice. Nothing else starts a phrase's voice [B1c].

When a line is added for a phrase with a text, in this order [B1, B2]:

1. The voice playing (section 4) is stopped, as section 5 describes for the stop. This happens for every phrase
   with a text, also when it has no voice file.
2. The program looks for the phrase's voice file (section 1). If there is none, nothing more happens for the
   voice.
3. Otherwise the voice is played (section 3).
4. Then the line is added (`window` 6.1).

## 3. How a voice is played

The voice is played as a new sound created from its file, in one of two ways depending on the talk's partner
(static) [B2b, B2c, B4]:

- **The partner is not a trader:** the talk window's own **voice sound** is created from the file (replacing the
  previous one, which section 2 step 1 has already stopped) and played [B3b].
- **The partner is a trader** (whether a character is a trader is `DG` section 2.11, B-chars 1): the trader's own
  **speech sound** plays it, the same sound `set_trader_sound` uses (`R` 6). Its current speech sound, if it has
  one, is stopped at once and discarded; a new one is created from the file and played (section 6).

The choice depends on the partner only: when the partner is a trader, the player character's phrases too play
through the trader's speech sound [B2b].

In both ways the sound is created and played with these settings (static) [B2c, B3, B3b, B3c, B4]:

| Setting | Value |
|---|---|
| volume category | effects (`S2` 3.1, 5.4) |
| AI sound type | non-trader: unspecified, so the file's (`S1` 7.2); trader: 0x08000000 (`world`), replacing the file's |
| play request | play (`S2` 3.2), not looped, **2D**, delay 0, associated with no object |
| position | never set: it stays at the new emitter's (0, 0, 0) [B6, B6b] |

So the voice is **not** heard from the speaker's position. It is a 2D sound at the listener itself (`S2` 7.3:
a 2D position is relative to the listener; at distance 0 the device applies no distance attenuation, `S2` 7.4),
equally loud wherever the speakers stand and whichever way the camera turns, at the volume
*b* · *v* · *c* · *φ* of `S2` 5.3 (*b* the file's base volume, 1 for every voice file of this edition [D2];
*v* = 1; *c* the effects category volume) [B6, B6b]. Nothing changes its position, frequency, range or
volume while it plays [B6, B6b]. Its priority for a device voice is that of `S2` 6 for a 2D emitter (*k* = 100,
*δ* the distance from the listener's world position to the world origin).

Because it is associated with no object, the voice makes no reports to the AI (`S1` 7.1: reports need a sound
associated with an object; believed, as that condition is there) [B2c, B3c].

## 4. While it plays

The voice runs to the end of its file (its duration, `S2` 2) unless it is stopped earlier (section 5); it then
ends by itself (`S2` 4.2) [B2c, B4]. Starting a voice does not wait for anything, and neither the dialog flow
nor the window waits for a voice: the routines that say phrases and add lines read no sound (static) [B7]. So
**a voice delays nothing**:

- the phrase is said at once after its line is added, with all of `flow` 3, including the partner's answer in
  the same step (`flow` 4);
- the player character may click the next question at once, while the voice still plays.

There is at most one phrase voice at a time in a talk: each new line with a text stops the one before
(section 2 step 1); within a talk the partner, and so the way of section 3, does not change. In particular:

- When the partner answers a player character's phrase that has a voice, the voice of that phrase is stopped in
  the same step by the partner's line if that line has a text, so it is never heard. No reachable player
  character's phrase of this edition has a voice (section 1.1).
- A partner's voice runs on while the player character reads the questions, until the player character's next
  line with a text, the end of the file, or the end of the talk (section 5). Every voiced phrase of this
  edition that has links has at least one continuation with a text [D6], so after a voiced phrase the program
  never says a phrase for the player character on its own without first showing questions (`flow` 5.1 step 3).
- The end of a dialog does not stop a voice: a voiced last phrase plays on while the questions show the player
  character's dialog list (`flow` 7).

## 5. What stops a voice

A voice is stopped at once (`S2` 4.4, no fade) by (static) [B5, B5b, B5c, B5d, B4b, B3d]:

| Event | What is stopped |
|---|---|
| a line with a text is added (section 2 step 1) | the voice |
| the talk screen closes, by any route (`input` 5; first of its steps, before the dialog is dropped) | the voice |
| the talk switches to trade, by the trade button (message 45, `input` 3.4) or by `switch_to_trade` (`R` 5.1), when both speakers have trade enabled; last of the switch's steps | the voice |
| for a trader: `set_trader_sound` (`R` 6), which first stops and discards its current speech sound | the trader's speech sound, voice or not |
| for a trader: the script member that stops the trader's speech sound (section 6) | the trader's speech sound |
| the talk window is destroyed | its voice sound (discarding it stops it, `S2` 3.1) |

A stop **without a trader partner** stops the talk window's voice sound (its emitter, if any) and keeps the
sound; **with a trader partner** it stops and discards the trader's speech sound, if it has one, and leaves the
window's own voice sound alone [B5]. The test is made with the talk window's partner at the time of the stop
[B5].

Not stopped by: a phrase without text; the end of a dialog (section 4); a click on the trade button when the
switch does not take place (one side without trade) [B5d]; the end of a side (`stop_talk`, `R` 4.1) while the
talk screen stays open: the voice stops only when the screen then closes (`flow` 7, `input` 5) [B5b]. Returning
from trade to the talk (message 52, `input` 5) starts no voice.

This settles `input` 5 step 1, which believes the screen's own sound never plays: that sound is the voice of
section 3 for a partner that is not a trader [B2c, B6].

## 6. The trader's speech sound

When a voice plays through a trader's speech sound (section 3), besides what section 3 says, the trader's
**head-motion mark** is cleared to "none" (unlike `set_trader_sound`, which plays a head motion with its sound,
`R` 6) [B4, B4e]. At each of the trader's frame updates (under conditions that are the trader's logic's, `B-trader`)
[B4c]:

- while a speech sound plays and no head motion is marked, the trader's logic is called back with
  `trader_head_anim_request` (31);
- once the speech sound has ended (its emitter gone), the logic is called back with `trader_sound_end` (32) and
  the sound is discarded.

A speech sound stopped by section 5 is discarded at once, so no `trader_sound_end` follows it [B4b, B4c]. What
the trader's logic does on these callbacks (head motions, its sections) is the trader's logic's (`DG` 2.11,
`B-trader`; `trader-and-crows-scope` TC4).

The speech sound is shared with the script members `set_trader_sound` (`R` 6) and two members registered
beside it, `external_sound_start` and `external_sound_stop`: one plays a file through the speech sound exactly
as a voice does (section 3, with the same mark), the other stops it as section 5 does (static) [B4d]; which name
is which is **believed** from their order of registration. Their script use (`mob_trader`) is the trader's
logic's. Any of them, called while a voice plays, replaces or stops the voice.

## 7. Errors

A missing voice file is no error (section 2 step 2) [B2]. A file that `S1` would reject (format, parameters)
would be fatal as `S1` says; none of the 62 files is (mono, 44,100 Hz, and no parameter that `S1` rejects)
[D1, D2]. With sound disabled (`S2` 2, `-nosound`), creating and playing do nothing, so no voice plays (`S2` 2) [B3b].

## 8. Worked example: the trader's first talk

The talk of `flow` 9.2 with the trader (`escape_trader_start_dialog`): phrase `0` and 12 have no text, so no
line and no voice; 3 has a text and a voice file (13,889 ms), 31 and 32 have texts and no voice file, 311 has no
text, 321 has a text and a voice file (22,429 ms) [D7, D7b].

1. Talk start: the trader says `0` (no voice); the program says 12 for the player character (no voice); the
   trader answers 3: its line with the text is added, the trader's speech sound (if playing) is stopped and
   discarded, and `escape_trader_start_dialog_3` plays through a new speech sound, 2D at the listener, effects
   category, AI type `world`; the trader's logic is asked for a head motion while it plays (section 6).
2. The questions 31 and 32 show at once (section 4). The voice of 3 runs for 13.889 s unless the player clicks
   earlier.
3. **32:** the player character's line (32 has a text) stops the voice of 3 at once, wherever it is, and
   starts none (no file); the trader answers 321 in the same step: its line stops nothing more (no voice plays)
   and `escape_trader_start_dialog_321` plays (22.429 s). The next click (3211, a text without a file) stops
   it, and so on.
   **31:** the player character's line stops the voice of 3; the trader then says 311, which has no text: no
   line, no voice. 31's actions end the talk (`flow` 9.2); when the talk screen then closes (DG-6), its stop
   finds no speech sound, which was discarded at the click.
4. Had the player character closed the talk screen while 3 played, the voice would have stopped at once.

## 9. Unestablished

- What a phrase text so long that the voice path exceeds 520 bytes would do (section 1); none exists in this
  edition [D4].
- That every reachable voiced phrase is said by the partner rests on how dialogs are started (DG-3); believed
  (section 1.1).
- Which of `external_sound_start` and `external_sound_stop` plays and which stops (section 6; believed from
  their order of registration).
- That a voice makes no reports to the AI (section 3; believed from `S1` 7.1's condition).
- Which characters are traders, and so which way a talk's voices take (section 3): `DG` 2.11, B-chars 1.

## 10. Coverage

`dialogue-scope` section 7 gives this specification `snd:sounds\characters_voice\dialogs\`: section 1 states
how the folder's files are chosen, 1.1 its contents. The scope's 1.4 and 6 ("what the 62 voice files are
played with and when") are answered by sections 1 to 5. The other names reached are owned elsewhere: phrases
and their texts (DG-1, `files`), lines and the flow (DG-4, DG-5), the talk screen's closing and message 45
(DG-6), `switch_to_trade` and the trade switch (DG-10, `R`), `set_trader_sound`, the trader's callbacks and the
two trader script members (`B-trader`). Of the scope's review gaps, none concerns the voices.

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives
  `gamedata.db0` … `gamedata.dbd`; binaries `bin\xrGame.dll` (6,246,400 bytes) and `bin\xrSound.dll` (229,376
  bytes).
- Data examined: the voice files of `sounds\characters_voice\dialogs\` (their Ogg headers, parameters and
  lengths), the listed dialog files, the character files' `start_dialog` and `actor_dialog` elements, the
  shipped scripts, the archive listing, the installer's `fsgame.ltx`.
- Analysis: static analysis (decompilation and instruction listings with Ghidra, headless and read-only) of the
  game library's routines that add a phrase's line, build and look up the voice path, play and stop the voice in
  the talk window and through a trader's speech sound, close the talk screen, switch to trade, update a trader,
  and register the trader script members; of the sound library's create, play, discard and destroy
  operations; strings and constants read from the binaries. No program was executed; the game was not run.
- Checks: `checks/dialog-voices/c_data.py` and `c_bin.py`, run with `python3 -I` (`run_all.py` runs both), with
  the `dialogue-scope`, `pda-scope`, `dialog-files` and `sound-ogg-params` helpers and the full headless
  decompilation of the game library; all pass.
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- Whether the voice file lookup (section 1) ignores letter case is not stated; every phrase text and voice file
  name of this edition is lower case, so it matters only for a phrase text a script adds (DG-9).
