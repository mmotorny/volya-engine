# The console release's gamepad layout

The default gamepad layout of S.T.A.L.K.E.R.: Shadow of Chernobyl in its re-release, S.T.A.L.K.E.R.: Legends of
the Zone Trilogy (console release 2024, Enhanced Edition 2025, on Xbox, PlayStation and PC): what each button,
stick and trigger does, by its Xbox and its PlayStation name, in each context the sources show. The original PC
game has no gamepad support (`player-movement.md`, `inventory-screen.md`); this layout is the convention the
gamepad path follows. It is taken only from the published sources of section 1 (docs/clean-room.md, Sources: the
console release's published gamepad layout); nothing comes from the original's binaries, from other games or
from memory. What no source shows is marked **unestablished**.

Conventions:

- Buttons are named "Xbox / PlayStation": A / Cross, B / Circle, X / Square, Y / Triangle, LB / L1, RB / R1,
  LT / L2, RT / R2, LS / L3 (left stick; "click" is pressing it in), RS / R3, View / touch pad, Menu / OPTIONS,
  D-pad. A pairing is **confirmed** where a source names the action on that platform's button; otherwise the
  row says which side is unestablished.
- Every fact carries its source's tag, [S*n*] (section 1). A fact shown on an in-game screenshot ranks above a
  transcription or a review; where they disagree, both are given.
- "General actions" is the controls screen's own name for the page of the on-foot layout [S1].

## 1. Sources

| Tag | Source | What it is |
|---|---|---|
| S1 | <https://volx.jp/wp-content/uploads/2025/05/stalker-shadow-of-chornobyl-enhanced-edition-controller-setting.jpg>, in <https://volx.jp/stalker-shadow-of-chornobyl-enhanced-edition-keyboard-controller-setting/> | Screenshot of the Enhanced Edition's in-game controller layout screen (Options, Controls tab, Controls), Japanese interface, Xbox icons; its selectors read "Settings: Default" and "Action: General actions". Article dated 2025-05-21 (the Enhanced Edition's release). |
| S2 | The same article's table "コントローラー設定" (controller settings) | The article's transcription of the controller layout, by Xbox and DUALSHOCK 4 names; it merges several meanings per button with slashes and names no context for them. |
| S3 | <https://volx.jp/wp-content/uploads/2025/05/stalker-shadow-of-chornobyl-enhanced-edition-control-4.jpg>, <https://volx.jp/wp-content/uploads/2025/05/stalker-shadow-of-chornobyl-enhanced-edition-control-5-1.jpg> | Screenshots of the Options screen's Controls tab, with its button prompts. |
| S4 | <https://www.ps4blog.net/2025/06/ps5-s-t-a-l-k-e-r-legends-of-the-zone-trilogy-review/> | PS5 review of the trilogy (June 2025) listing the controls by DualSense name, for all three games unless it says otherwise. |
| S5 | <https://www.trueachievements.com/game/STALKER-Shadow-of-Chornobyl/walkthrough/5> | Xbox walkthrough of the Enhanced Edition (Cordon), naming D-pad and LB actions. |
| S6 | <https://support.stalker-game.com/hc/en-us/articles/38996778744849-S-T-A-L-K-E-R-Legends-of-the-Zone-Trilogy-Enhanced-Edition-Patch-1-3>, as reproduced in <https://www.gamingonlinux.com/2025/09/s-t-a-l-k-e-r-legends-of-the-zone-trilogy-gets-a-big-upgrade-and-steam-deck-improvements/page=1/> and <https://vgtimes.com/news/133313-s.t.a.l.k.e.r.-legends-of-the-zone-trilogy-enhanced-edition-gets-patch-1.3.html> | GSC's patch 1.3 notes (September 2025). |
| S7 | <https://www.playstation.com/en-us/games/stalker-shadow-of-chornobyl/> | PlayStation Store page of the game's Enhanced Edition, accessibility list. |
| S8 | <https://news.xbox.com/en-us/2024/03/06/xbox-partner-preview-stalker-trilogy/> | Xbox Wire (2024-03-06) on the console release, quoting GSC. |
| S9 | <https://www.xtgamer.net/2025/05/21/tech-check-stalker-legends-of-the-zone-trilogy-enhanced/> | Review of the Enhanced Edition on PS5 Pro, Xbox Series X and PC. |
| S10 | <https://steamcommunity.com/app/4500/discussions/0/600778473160598880/> | GSC's FAQ for the Enhanced Edition (posted by a GSC account, 2025-05-14). |

S1 and S3 show the PC build of the Enhanced Edition with an Xbox controller; the console builds' layout is the
same as far as S4 (PS5) and S5 (Xbox) show, and **unestablished** beyond that. Every source describes the
Enhanced Edition (patch 1.0 or later); the 2024 console release before it is only known to have had a weapon
selection wheel and controller-adapted aiming and menu navigation [S8]; its layout is **unestablished**.

## 2. On foot (General actions)

The controls screen's default layout for General actions [S1], with the PlayStation names where S4 confirms
them:

| Xbox | PlayStation | Action | Sources |
|---|---|---|---|
| Left stick, horizontal | Left stick | Strafe | S1; S4 ("left analog stick to control your character") |
| Left stick, vertical | Left stick | Move | S1; S4 |
| LS click | L3 | Sprint | S1 (label "dash"); S4 ("spring [sprint] by pressing in on the left analog stick") |
| Right stick, horizontal | Right stick | Look (X) | S1; S4 |
| Right stick, vertical | Right stick | Look (Y) | S1; S4 |
| RS click | R3 | Flashlight | S1; S4 |
| LT | L2 | Aim | S1; S4 |
| RT | R2 | Fire | S1; S4 |
| LB | L1 | Weapon wheel | S1; S4; S5 (the wheel shows the equipped weapons and the grenades) |
| RB | R1 | Reload | S1; S4 |
| A | Cross | Jump | S1; S4 |
| B | Circle | Crouch; held: crouch low | S1; S4 |
| X | Square | Reload / Action (use, interact) | S1; S4 ("interact", "reload by pressing the Square or R1 buttons") |
| Y | Triangle | Inventory | S1; S4 |
| View | Touch pad | Open the PDA | S1; S4 |
| Menu | OPTIONS | Menu | S1; S2 (OPTIONS) |
| D-pad left | D-pad left | Use a bandage | S1; S5 |
| D-pad right | D-pad right | Use a medkit | S1; S5 |
| D-pad up | D-pad up | Nothing ("-") | S1 |
| D-pad down | D-pad down | Nothing ("-") | S1 |

- **Disagreements on the D-pad.** S4 (PS5, June 2025) gives D-pad up for a bandage and D-pad down for a medkit;
  S2 gives D-pad down for a medkit. S1 and S5 agree on left and right. Whether S4 describes another version,
  the PlayStation build or the alternate preset is **unestablished**; S1 (the screen itself) is the default.
- **Two reload buttons.** S1 labels both RB and X with Reload; which of the two acts in which case (X's Action
  taking precedence when something can be used, or both always reloading) is **unestablished**.
- **Unestablished** on foot: which weapon wheel sector holds what (S5 saw bolts and binoculars in it early in the
  game), how a sector is picked (S2 lists "select sector" on the right stick, context not named), and whether the
  wheel acts while LB is held or toggles; whether sprint and crouch are holds or toggles; how grenades are
  thrown and switched; how binoculars, the bolt and the knife are reached other than by the wheel; night vision
  (S2 lists it after Flashlight on RS click; whether it is a hold, a double press or another context's meaning
  is **unestablished**); fire mode and ammunition type (S2: Y "fire rate", A "ammo type", context not named);
  quick save and quick load (none found on the gamepad).

## 3. Meanings without a named context

S2 gives more meanings per button than S1's General actions page; they belong to other pages of the same
screen, which no source shows. Each is listed with what is **unestablished** about it:

| Xbox | PlayStation | Further meaning [S2] | Unestablished |
|---|---|---|---|
| LB | L1 | Lean left | its context. S2 joins it to the weapon wheel's button; when lean replaces the wheel (for example while aiming) and whether it is held or toggled |
| RB | R1 | Lean right | as lean left |
| LT, RT | L2, R2 | Scroll information | which window (PDA, item description) |
| Left stick, vertical | Left stick | Select | which menus |
| D-pad up / right | D-pad up / right | Zoom in, select / Zoom out, select | which zoom (scope, binoculars or PDA map) |
| LS click | L3 | Trade | which screen |
| Y | Triangle | Fire rate; Trade | which contexts |
| B | Circle | Drop weapon; Back | which contexts |
| X | Square | Secondary weapon; Talk | which contexts |
| A | Cross | Ammo type; Talk | which contexts |
| Right stick | Right stick | Select sector; scroll information | which wheel or window |
| RS click | R3 | Night vision | whether a hold, a double press or a context |

## 4. Menus, PDA, inventory, dialog and trade

- **Options screen** [S3]: LB / RB switch tabs, A toggles the selected setting, the left stick or the D-pad
  adjusts a slider, B goes back. PlayStation names: **unestablished** (L1 / R1, Cross, Circle by the button
  pairing of the conventions).
- **Controls screen** [S1]: B goes back; its selectors choose the preset ("Settings") and the page ("Action").
- **Menu** opens with Menu / OPTIONS [S1].
- **PDA**: opens with View / touch pad [S1, S4]. How it is closed, how its tabs are switched and how its map is
  panned and zoomed are **unestablished** (S2's zoom and scroll meanings may belong here).
- **Inventory**: opens with Y / Triangle [S1, S4]. Its navigation, how an item is used, dropped, moved to a slot
  or examined, and how its context menu is opened and closed are **unestablished**; patch 1.3 made the Escape key
  close its context menu [S6], which is a keyboard fact.
- **Dialog**: S2's "Talk" on X and A; how a dialog is started, how answers are chosen and how the dialog is
  left are **unestablished**. Patch 1.3 fixed Start closing dialogs in
  Clear Sky only [S6]; nothing is said about Shadow of Chernobyl.
- **Trade**: S2's "Trade" on LS click and Y; the trade screen's navigation and confirmation are
  **unestablished**.

## 5. Presets and remapping

- The controls screen has a preset selector whose default is "Default" [S1]. The PlayStation Store lists an
  "alternate pre-set layout" and "some remapping support", and that the controls can be reviewed at any time
  [S7]. S9 describes the alternate scheme as "basically swapping X with R1 to jump" (PlayStation) and says
  buttons cannot be mapped at will on a controller, while keyboard keys can. The alternate preset's full
  layout and which gamepad remapping is allowed are **unestablished**.
- GSC states the Enhanced Edition has full controller support on PC, keyboard and mouse support on consoles,
  and DualSense adaptive triggers, light bar and speaker on PS5, and that "various controls were changed and
  adjusted to be more in line with current game practices" [S10]; it names no binding.

## 6. Patch differences

- **Patch 1.3** (September 2025) [S6]: quick slots added to Shadow of Chernobyl, "functioning the same as in
  Call of Prypiat", off unless "Enable quick slots" is checked in the Game tab of the settings; their gamepad
  buttons are **unestablished** (S4 says Call of Pripyat uses the D-pad for quick slots, which is that game's
  layout, not this one's). Input works again after using a quick slot attachment while quick slots are off
  [SoC]. Consoles switch automatically between gamepad and keyboard input. PDA key bindings were corrected
  [SoC] (whether keyboard or gamepad: **unestablished**). Mouse side buttons can be bound.
- Patches 1.0.1 to 1.2: no change to the gamepad layout was found; **unestablished**.
- Whether any patch changed the default layout of section 2 is **unestablished**: S1 is at release
  (2025-05-21), S4 and S5 later, and they differ only on the D-pad (section 2).

## Provenance

- Date: 2026-12-02. Sources: section 1 only, read with web search and web pages; S1 and S3 viewed as images;
  the Japanese labels of S1 to S3 translated (S1's "機銃掃射" read as strafe, "ダッシュ" as sprint). S5 was read
  through a search engine's excerpt (the page refuses automated fetches).
- Not used: forum posts, mod and community controller profiles, layouts of other S.T.A.L.K.E.R. games, the
  original's binaries or data, and model memory.
