# Script API G1: script windows: base, events and keys

What the window-base names of the game scripts' interface do in S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian
edition): the window class `CUIWindow`, the dialog window class `CUIDialogWnd`, the script window class
`CUIScriptWnd` (the class the scripts derive their menus and dialogs from, with `AddCallback`, `Register` and the
`Get…` lookups), the methods of these classes that a script class overrides for the engine (`Update`,
`OnKeyboard`, `Dispatch`), the constant classes `ui_events`, `DIK_keys` and `key_bindings`, and the global function
`dik_to_bind`. This is spec G1 of the approved scoping specification `docs/behavior/script-api-scope.md` (section 6,
order 10), which assigns these names to it, together with the entry points of its section 4.5 row "window
overrides of `CUIScriptWnd`, `CUIListItemEx`, `CUIWindow`; `AddCallback`"; its scope rule applies: this spec owns
every name of these classes and functions as the binary registers them, listed or not.

Builds on (not repeated here):

- Spec A, `docs/behavior/script-api-script-classes-deriving-from-engine-classes.md` (here **A**): declaring a
  script class on an engine base and `super` (A 1.3, 3), members of script objects (A 4.1), class objects and
  `Class.name` (A 4.4: an unknown constant name reads nil), how an engine call finds a script override (A 5.2), its
  results and errors (A 5.3), base-class calls (A 6.1).
- Spec E, `docs/behavior/script-api-value-types-and-math.md` (here **E**): `Frect` (E 5.1) and its fields `x1`,
  `y1`, `x2`, `y2`; f32 (E 2.2).
- `docs/formats/ui-layout.md` (here **UL**): a window's rectangle, alignment and coordinates (UL 4.1), its
  children and drawing order (UL 4.3).
- `docs/behavior/options-screens.md` (here **OS**): the 77 actions, their order and kinds (OS 11.1), the key names
  and key codes (OS 11.2).
- `docs/behavior/console-key-bindings.md` (here **KB**): the current game kind (KB section 5, rule 1).
- Spec G3, `docs/behavior/script-api-window-description-files-fonts-and-textures.md` (here **G3**): windows built
  from description files, their "owned" mark (G3 3.1), `CGameFont` (G3 4.2).
- The controls (statics, buttons, lists, edit boxes, message boxes, …) and which messages each sends are spec G2's;
  the dialog holder (`CDialogHolder`, `start_stop_menu`) and the in-game interface are spec G4's; the main-menu object
  is spec G5's (scoping spec section 6). This spec says what a window does with what it receives.

Conventions:

- "The game library" is `bin\xrGame.dll` (6,246,400 bytes, MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`); also examined:
  `bin\xrLUA.dll` (290,816 bytes, MD5 `a65ba53867962afc92e0f17409e9cd1f`), the **binding library** [GW-1];
  `bin\xrCore.dll` (856,064 bytes, MD5 `eab71f90f01575eca3500e623873e57c`), the **core library** [GW-24]; and the
  header of `bin\XR_3DA.exe` (1,636,424 bytes, MD5 `ba3ad0127bff6619ed991a7c82d8b946`) [GW-27].
- **The listing** is `scripts\lua_help.script` (scoping spec 2.1), a guide only; every member and value below is
  established from the game library's registration code.
- A **window** is an object of `CUIWindow` or of a class derived from it (all controls are). A window has a
  **rectangle** (x, y, width, height; UL 4.1), a **name** (a text or none), a **font** (or none), a **parent** (or
  none), an ordered list of **children** (in the order they were attached), a **shown** flag, an **enabled** flag, an
  **owned** mark (G3 3.1: its parent destroys it), and a **message target** (a window or none).
- A **message** is what a window sends to another: the sending window, an **event** number (the values of
  `ui_events`, section 2.1) and an extra value. Which window sends which event belongs to G2.
- A **script window** is an object of a script class whose base chain ends at `CUIScriptWnd` (A 1.3).
- A **truth value** read from a script result is true for any value other than nil and false.
- An **assertion failure** ends the game with the error report of `console-log.md` (believed, as in the other
  specifications: the game was not run).
- Each fact is **static** (from static analysis of the binaries, not observed at run time), **measured** (read from
  game data or file bytes), **believed** (inferred; the reason is given) or **unestablished**. No binary was run.

**Checks.** Every claim carries a tag [GW-*n*]. The checks are one script in the dirty workspace,
`checks/script-api-windows/run_all.py` (`python3 -I run_all.py`): it reads the binaries' bytes, the evidence of
read-only headless static analysis of them (produced by `gh.py` beside it into `bin/`, items in `manifest.json`), the
listing, the shipped scripts, the options-screens specification's key list and the scoping spec's own check modules
for the item counts. All checks pass (`ALL PASS 28`, output in `run_all.out`).

## 1. What is registered

The scoping spec gives this spec 270 listed items: the classes `CUIWindow` (22 declared methods), `CUIDialogWnd` (2),
`CUIScriptWnd` (20), `ui_events` (51 constants as the scoping scan counts them), `DIK_keys` (124 constants),
`key_bindings` (44 constants), and the global function `dik_to_bind`; the loadable scripts use 72 of these names, in
22 loadable scripts [GW-2]. The binary registers [GW-3, GW-4]:

| Name | Kind | Arguments → result | Section |
|---|---|---|---|
| `CUIWindow` | global class | constructor `CUIWindow()` | 3.1 |
| | methods | `Init(x, y, width, height)`, `Init(rect)`, `SetWndRect(x, y, width, height)`, `SetWndRect(rect)`, `SetWndPos(x, y)`, `SetWndSize(width, height)`, `SetWidth(n)`, `SetHeight(n)` → nothing; `GetWidth()`, `GetHeight()` → number | 3.2 |
| | | `Show(b)`, `Enable(b)` → nothing; `IsShown()`, `IsEnabled()` → boolean | 3.3 |
| | | `AttachChild(window)`, `DetachChild(window)`, `SetAutoDelete(b)` → nothing; `IsAutoDelete()` → boolean | 3.4 |
| | | `SetWindowName(text)`, `SetFont(font)` → nothing; `WindowName()` → text; `GetFont()` → a `CGameFont` | 3.5 |
| | | `SetPPMode()`, `ResetPPMode()` → nothing | 3.6 |
| `CUIDialogWnd` | global class, base `CUIWindow` | no constructor; methods `GetHolder()` → a `CDialogHolder`, `SetHolder(holder)` → nothing | 4 |
| `CUIScriptWnd` | global class, bases `CUIDialogWnd` and `DLL_Pure` | constructor (through a script class, 5.1) | 5.1 |
| | methods | `Register(window)`, `Register(window, name)` → nothing | 5.2 |
| | | `AddCallback(name, event, function)`, `AddCallback(name, event, function, object)` → nothing | 5.3 |
| | | `GetButton`, `GetCheckButton`, `GetRadioButton`, `GetStatic`, `GetEditBox`, `GetDialogWnd`, `GetMessageBox`, `GetPropertiesBox`, `GetFrameWindow`, `GetFrameLineWnd`, `GetProgressBar`, `GetTabControl`, `GetListWnd`, each `(name)` → a window or nil | 5.4 |
| | | `Load(name)` → boolean | 5.5 |
| | | `Update()` → nothing; `OnKeyboard(key, event)`, `Dispatch(command, value)` → boolean | 5.6 |
| `ui_events` | global class | no constructor; 54 constants | 2.1 |
| `DIK_keys` | global class | no constructor; 124 constants | 2.2 |
| `key_bindings` | global class | no constructor; 44 constants | 2.3 |
| `dik_to_bind(key)` | global | → number | 2.4 |

Argument kinds [GW-4]: *x*, *y*, *width*, *height*, *n* are numbers converted to f32 (E 2.2); *key*, *event*,
*command*, *value* numbers converted to integers (below); *b* a boolean; *rect* an `Frect` (E 5.1); *window* an object
of `CUIWindow` or a class derived from it (for `AttachChild`, only one the scripts hold, 3.1); *font* a `CGameFont` (G3
4.2); *holder* a `CDialogHolder` (G4); *name* and *text* Lua strings. `AddCallback` takes 3 or 4 arguments: a name, an
event number, a function and, in the second form, any value (the **object**). Its name must be a Lua string (a number
or nil does not match), its event a number, its function a function or nil; the object may be any value [GW-28].
Which overload a call selects and what a mismatched call does **depend on A**.

Integers from numbers [GW-25]: *key* (`dik_to_bind`, `OnKeyboard`), *event* (`OnKeyboard`, `AddCallback`), *command*
and *value* (`Dispatch`) are read as Lua numbers and converted by truncation toward zero (2.9 gives 2, −2.9 gives −2,
0.5 gives 0). The conversion is the C library's: it has two paths, chosen by the processor's capabilities, and both
truncate for every number in the 32-bit signed range; what a number outside that range gives is **unestablished**.
`AddCallback` then keeps the low 16 bits of the event (5.3). These arguments must be numbers, except the *event* of
`OnKeyboard`, which also accepts a text that Lua reads as a number. This applies when a call reaches the engine's
method (a script's own override of `OnKeyboard` or `Dispatch` receives its arguments unconverted, A 5.2).

Differences from the listing [GW-3, GW-5, GW-8]:

- The listing gives `CUIScriptWnd` a method `GetListWndEx`; the game library does not register it (the name occurs
  nowhere in it), so `wnd:GetListWndEx(…)` is a call of a missing member (A 4.1).
- The listing gives `key_bindings` no `kEXT_1`, `kEXT_2`, and the game library has neither name: they read nil (A
  4.4). `game_last_cl.script` (loadable) compares keys with them, so those comparisons with a number are always false
  [GW-22].
- The values of `DIK_keys.MOUSE_1`, `MOUSE_2`, `MOUSE_3` and of five `ui_events` constants differ from the listing,
  and the listing's `ui_events.SCROLLBOX_STOP` is not registered (2.1, 2.2).
- `CUIDialogWnd` has no constructor: scripts cannot make one; they get dialog windows from the engine or as script
  windows.

## 2. Constants and keys

### 2.1 `ui_events`

The event numbers of messages (and the `event` argument of `OnKeyboard`). The game library registers 55 entries,
`EDIT_TEXT_COMMIT` twice with the same value, so 54 names [GW-8]:

| Name | Value | Name | Value | Name | Value |
|---|---|---|---|---|---|
| `WINDOW_LBUTTON_DOWN` | 0 | `CHECK_BUTTON_RESET` | 20 | `MESSAGE_BOX_NO_CLICKED` | 43 |
| `WINDOW_RBUTTON_DOWN` | 1 | `RADIOBUTTON_SET` | 21 | `MESSAGE_BOX_CANCEL_CLICKED` | 44 |
| `WINDOW_LBUTTON_UP` | 3 | `DRAG_DROP_ITEM_DRAG` | 22 | `TALK_DIALOG_TRADE_BUTTON_CLICKED` | 45 |
| `WINDOW_RBUTTON_UP` | 4 | `DRAG_DROP_ITEM_DROP ` † | 23 | `TALK_DIALOG_QUESTION_CLICKED` | 46 |
| `WINDOW_MOUSE_MOVE` | 6 | `DRAG_DROP_ITEM_DB_CLICK` | 24 | `PDA_DIALOG_WND_BACK_BUTTON_CLICKED` | 49 |
| `WINDOW_LBUTTON_DB_CLICK` | 9 | `DRAG_DROP_ITEM_RBUTTON_CLICK` | 25 | `PDA_DIALOG_WND_MESSAGE_BUTTON_CLICKED` | 50 |
| `WINDOW_KEY_PRESSED` | 10 | `SCROLLBOX_MOVE` | 27 | `PDA_CONTACTS_WND_CONTACT_SELECTED` | 51 |
| `WINDOW_KEY_RELEASED` | 11 | `SCROLLBAR_VSCROLL` | 28 | `TRADE_WND_CLOSED` | 52 |
| `WINDOW_MOUSE_CAPTURE_LOST ` † | 12 | `SCROLLBAR_HSCROLL` | 29 | `UNDRESS_OUTFIT` | 53 |
| `WINDOW_KEYBOARD_CAPTURE_LOST` | 13 | `LIST_ITEM_CLICKED` | 32 | `OUTFIT_RETURNED_BACK` | 54 |
| `STATIC_FOCUS_RECEIVED` | 14 | `LIST_ITEM_SELECT` | 34 | `INVENTORY_DROP_ACTION` | 55 |
| `STATIC_FOCUS_LOST` | 15 | `INTERACTIVE_ITEM_CLICK` | 37 | `INVENTORY_EAT_ACTION` | 56 |
| `BUTTON_CLICKED` | 16 | `PROPERTY_CLICKED` | 38 | `INVENTORY_TO_BELT_ACTION ` † | 57 |
| `BUTTON_DOWN` | 17 | `MESSAGE_BOX_OK_CLICKED` | 39 | `INVENTORY_TO_SLOT_ACTION` | 58 |
| `TAB_CHANGED` | 18 | `MESSAGE_BOX_YES_CLICKED` | 40 | `INVENTORY_TO_BAG_ACTION` | 59 |
| `CHECK_BUTTON_SET` | 19 | `MESSAGE_BOX_QUIT_WIN_CLICKED` | 41 | `INVENTORY_ATTACH_ADDON ` † | 60 |
| | | `MESSAGE_BOX_QUIT_GAME_CLICKED` | 42 | `INVENTORY_DETACH_SCOPE_ADDON` | 62 |
| | | | | `INVENTORY_DETACH_SILENCER_ADDON` | 64 |
| | | | | `INVENTORY_DETACH_GRENADE_LAUNCHER_ADDON` | 66 |
| | | | | `EDIT_TEXT_CHANGED` | 73 |
| | | | | `EDIT_TEXT_COMMIT` | 74 |

† The four names marked † are registered with a trailing space (`"DRAG_DROP_ITEM_DROP "` and so on), so
`ui_events.DRAG_DROP_ITEM_DROP` reads nil (A 4.4); only `ui_events["DRAG_DROP_ITEM_DROP "]` names the constant
(**believed**: the same class lookup as A 4.4 with that key) [GW-8].

The listing differs for `LIST_ITEM_CLICKED` (listing 33), `SCROLLBAR_VSCROLL` (29), `SCROLLBAR_HSCROLL` (30),
`EDIT_TEXT_CHANGED` (74), `EDIT_TEXT_COMMIT` (75), and lists `SCROLLBOX_STOP` = 28, which the game library does not
have (it reads nil) [GW-8]. The mouse actions of 3.7 use the event numbers 0 to 9; 2 (middle button pressed), 5
(middle button released), 7 and 8 (wheel) have no name [GW-20].

### 2.2 `DIK_keys`

Key codes: 124 names, each `DIK_<X>` with the key code of the key `k<X>` of OS 11.2 (for example `DIK_ESCAPE` = 1,
`DIK_RETURN` = 28, `DIK_NUMPADENTER` = 156, `DIK_Q` = 16, `DIK_0` = 11), and `MOUSE_1` = 337, `MOUSE_2` = 338,
`MOUSE_3` = 339, the codes of `mouse1`, `mouse2`, `mouse3` (the left, right and middle buttons) [GW-5]. `DIK_RETURN` and `DIK_NUMPADENTER` are registered twice each, with the same value [GW-5]. The listing
gives the mouse names 256, 512 and 1024; the game library registers 337, 338, 339 [GW-5]. These are the codes that
`dik_to_bind` takes (2.4) and that dialog windows receive with key presses (4.2 compares the mouse codes 337 to 339)
[GW-7, GW-20].

### 2.3 `key_bindings`

Action numbers: each constant is the number of an action of OS 11.1, the actions being numbered from 0 in OS 11.1's
order (so `kLEFT` is `left` = 0, `kFWD` is `forward` = 9, `kQUIT` is `quit` = 47) [GW-5, GW-6]:

| Constant | Action | Constant | Action | Constant | Action |
|---|---|---|---|---|---|
| `kLEFT` | `left` 0 | `kCAM_2` | `cam_2` 17 | `kWPN_FIRE` | `wpn_fire` 32 |
| `kRIGHT` | `right` 1 | `kCAM_3` | `cam_3` 18 | `kWPN_ZOOM` | `wpn_zoom` 33 |
| `kUP` | `up` 2 | `kCAM_4` | `cam_4` 19 | `kWPN_RELOAD` | `wpn_reload` 36 |
| `kDOWN` | `down` 3 | `kCAM_ZOOM_IN` | `cam_zoom_in` 20 | `kWPN_FUNC` | `wpn_func` 37 |
| `kJUMP` | `jump` 4 | `kCAM_ZOOM_OUT` | `cam_zoom_out` 21 | `kDROP` | `drop` 41 |
| `kCROUCH` | `crouch` 5 | `kTORCH` | `torch` 22 | `kUSE` | `use` 42 |
| `kCROUCH_TOGGLE` | `crouch_toggle` 6 | `kNIGHT_VISION` | `night_vision` 23 | `kSCORES` | `scores` 43 |
| `kACCEL` | `accel` 7 | `kWPN_1` | `wpn_1` 24 | `kCHAT` | `chat` 44 |
| `kFWD` | `forward` 9 | `kWPN_2` | `wpn_2` 25 | `kSCREENSHOT` | `screenshot` 46 |
| `kBACK` | `back` 10 | `kWPN_3` | `wpn_3` 26 | `kQUIT` | `quit` 47 |
| `kL_STRAFE` | `lstrafe` 11 | `kWPN_4` | `wpn_4` 27 | `kCONSOLE` | `console` 48 |
| `kR_STRAFE` | `rstrafe` 12 | `kWPN_5` | `wpn_5` 28 | `kINVENTORY` | `inventory` 49 |
| `kL_LOOKOUT` | `llookout` 13 | `kWPN_6` | `wpn_6` 29 | `kBUY` | `buy_menu` 50 |
| `kR_LOOKOUT` | `rlookout` 14 | `kWPN_NEXT` | `wpn_next` 31 | `kSKIN` | `skin_menu` 51 |
| `kCAM_1` | `cam_1` 16 | | | `kTEAM` | `team_menu` 52 |

The other 33 actions have no constant (among them `ext_1`, number 56) [GW-6].

### 2.4 `dik_to_bind(key)`

Returns the number (2.3) of the action bound to the key code *key*: the first action in OS 11.1's order whose primary
or secondary key slot holds the key with that code, counting only the actions of kind 1 and those of the current game
kind (KB 5, rule 1); if none, 78 [GW-7]. 78 is not an action number (the actions are 0 to 76), so a key without
an action compares unequal to every `key_bindings` constant. The function reads the current bindings each call
[GW-7]. Example: `ui_main_menu.script` (loadable) computes `local bind = dik_to_bind(dik)` in its `OnKeyboard`
[GW-22].

## 3. Windows: `CUIWindow`

### 3.1 `CUIWindow()` and the initial state

Makes a new window: rectangle (0, 0, 0, 0), alignment none (UL 4.1), no name, no font, no parent, no children, no
message target, shown, enabled, not owned, not in post-process mode (3.6) [GW-13].

**Who destroys it** [GW-26]. A window made by a constructor called from a script (`CUIWindow()`, or a script class on
`CUIWindow` or `CUIScriptWnd`, 5.1) is **held by the scripts**: when the scripts' garbage collector collects its script object while
the scripts still hold it, the window is destroyed (3.4, "when a window is destroyed"). `AttachChild(window)` called
from a script takes the window away from the scripts before attaching it: collecting its script object then no longer
destroys it, and a script window (5.1) also keeps a reference to its own script object from then on, so that object
is not collected (a script class on `CUIWindow` gets no such reference). A window taken away is destroyed only through its owned mark (3.4): by `DetachChild` or by its parent's
destruction when the mark is set (`SetAutoDelete(true)`, before or after attaching); with the mark clear, nothing in
this spec destroys it. The loadable scripts set the mark (17 of them call `SetAutoDelete`) [GW-2]. When the collector
collects an object (and so when a window still held by the scripts is destroyed) is **unestablished**, and so is what
a script's use of a window object does after its window was destroyed.

Only a window held by the scripts matches `AttachChild` from a script [GW-26]: nil does not, a window already taken
away by an earlier `AttachChild` does not, and nor does a window object for an engine window the scripts did not make
(for example the result of `GetButton` for a button made by the engine; **believed** the same for the other `Get…`
lookups, 5.4, which return windows the same way). What a call that matches no overload does **depends on A**.

### 3.2 Rectangle

- `SetWndRect(x, y, width, height)` sets the rectangle to (x, y, width, height) [GW-11].
- `Init(x, y, width, height)` does the window's own initialization from those four numbers; `SetWndRect(rect)` and
  `Init(rect)` do the window's own rectangle setting with (`x1`, `y1`, `x2` − `x1`, `y2` − `y1`) of the `Frect`, the
  differences computed in f32 [GW-11]. Controls may replace these two behaviours (G2); on `CUIWindow`, `CUIDialogWnd`
  and script windows both just set the rectangle, so all four calls do the same there [GW-11, GW-9].
- `SetWndPos(x, y)` sets x and y; `SetWidth(n)` and `SetHeight(n)` set the width or the height; `GetWidth()` and
  `GetHeight()` return them [GW-11].
- `SetWndSize(width, height)` does not set the size. The two numbers are passed to the window's size setting, which
  takes the location of a pair of numbers instead: it reads the new width and height from memory at the address that
  the f32 bit pattern of *width* forms and ignores *height* (static) [GW-12]. The call's arguments are left
  unbalanced: the routine that made the call returns normally, but two registers that its callers expect it to
  preserve come back holding other values (one of them the bit pattern of *height*) (static)
  [GW-27]. For *width* 0 the address is 0: **believed** a crash, as the lowest page of a Windows process is never
  mapped. For other widths the outcome depends on the process's memory and on what its callers do with the
  two registers: **unestablished** (a negative width does not settle it either: the game program is marked to use
  addresses above 2 GB) [GW-27]. No loadable script calls `SetWndSize` [GW-2].

What a position and size mean on screen (coordinates relative to the parent, alignment) is UL 4.1.

### 3.3 Shown and enabled

- `Show(b)` sets the shown flag to *b* and also sets the enabled flag to *b* [GW-14]. `IsShown()` returns the shown
  flag.
- `Enable(b)` sets only the enabled flag; `IsEnabled()` returns it [GW-14].
- Shown decides drawing and updating (a hidden window's children are neither drawn nor updated, 3.7); enabled decides
  keyboard, mouse and message delivery (3.7).

### 3.4 Children

- `AttachChild(window)` [GW-15]: which windows a script may pass is in 3.1 (nil never reaches the engine from a
  script); for nil the engine does nothing. Attaching a window that is already a child of this window is an
  assertion failure. The window's parent becomes this window; if the window is still a child of another window, that
  is an assertion failure too. It is added as the last child (drawn after the earlier ones, UL 4.3).
- `DetachChild(window)` [GW-15]: nil does nothing. If the window holds this window's mouse capture, the capture is
  released. The window is removed from this window's children if it is one of them (nothing is reported if it is
  not); its parent becomes none (an assertion failure if it is still a child of another window); then, if it is
  owned, it is destroyed. So detaching an owned window destroys it, also when it was not a child of this window.
- `SetAutoDelete(b)` sets the owned mark; `IsAutoDelete()` returns it [GW-14].
- When a window is destroyed [GW-15]: if it has a parent and is not owned, it detaches itself from the parent; then
  all its children are detached, last first, so the owned ones are destroyed with it; then it leaves post-process
  mode (3.6).

### 3.5 Name and font

- `SetWindowName(text)` sets the name; `WindowName()` returns it, or nil when the window has none (**believed**: the
  binding library pushes nil for an absent text) [GW-14]. The lookups of 5.3 and 5.4 compare names as exact,
  case-sensitive texts (**believed**: names are kept in the engine's shared store of texts, one entry per distinct
  text, and compared by entry) [GW-14, GW-18].
- `SetFont(font)` sets the window's font. `GetFont()` returns the window's font, or, if it has none, its parent's,
  and so on up the parents; nil if none of them has one [GW-14].

### 3.6 Post-process mode: `SetPPMode()`, `ResetPPMode()`

`SetPPMode()` marks the window, puts it at the end of a list of windows kept by the main-menu object (removing an
earlier entry of the same window first) and hides it (`Show(false)`, 3.3). `ResetPPMode()`, if the window is marked,
removes it from that list and unmarks it; it does not show it [GW-16]. A marked window leaves the list when destroyed
(3.4). What the main-menu object does with the list belongs to G5 and is **unestablished** here. No loadable script
calls either method [GW-2].

### 3.7 What a window does with updates, keys, mouse actions and messages

These are the engine's behaviours of every window, which `CUIDialogWnd` and script windows keep unless stated in
sections 4 and 5 [GW-20, GW-19]:

- **Update** (each time the engine updates the window): if the mouse cursor is shown, the window notes whether the
  cursor is inside its rectangle on screen ("cursor over", with the time it began); then each shown child is updated,
  in attach order. Drawing goes the same way over the shown children (UL 4.3).
- **Inside a rectangle** (here and in the mouse tests below) [GW-23]: a point (px, py) is inside the rectangle
  (x, y, width, height) when x ≤ px ≤ x + width and y ≤ py ≤ y + height, compared in f32: all four edges, the right
  and bottom ones included, are inside.
- **Keyboard** (a key code and an event, 10 pressed or 11 released): the child that holds the window's keyboard
  capture (set by controls such as edit boxes, G2), if any, is offered the key first; if it takes it, the window takes
  it. Otherwise each enabled child is offered it, the last attached first; the first that takes it ends the offer.
  The window itself takes nothing.
- **Mouse** (a cursor position and an action, numbered as in 2.1: 0, 1, 2 left, right, middle pressed; 3, 4, 5
  released; 6 move; 7, 8 wheel; 9 double click):
  - a left press (0) becomes a double click (9) when the window's previous left press was less than 250 ms earlier
    (the engine's millisecond time, **believed**) and no press has been turned into a double click yet in the current
    frame; the time of the press is noted;
  - a window without a parent ignores (does not take) a position outside its rectangle; a window with a parent gets
    positions relative to its own rectangle from its parent;
  - if a child holds the window's mouse capture, the action goes only to it and is taken;
  - the window's own handling: a double click sends the message (itself, `WINDOW_LBUTTON_DB_CLICK`, none) to its
    message target and is not taken; the base window takes no other action;
  - then the children, the last attached first: an enabled child under the cursor is offered the action; so is an
    enabled child not under the cursor that still has "cursor over" (so it sees the cursor leave); the first that
    takes it ends the offer.
- **Message target**: the window given by `Register` (5.2), or else the parent [GW-19]. A window sends its messages
  there.
- **Receiving a message**: the base window passes it on, unchanged, to each enabled child in attach order [GW-19].
  Script windows handle messages first (5.3).

## 4. Dialog windows: `CUIDialogWnd`

### 4.1 State and holder

A dialog window is a window that the dialog holder (G4) shows and gives keys to. It starts hidden and disabled, with
no holder [GW-13]. `GetHolder()` returns its holder (nil if none); `SetHolder(holder)` sets it [GW-17]. When the
holder sets it is G4's. Example: `ui_main_menu.script` opens its message box with
`self:GetHolder():start_stop_menu(self.message_box, true)` [GW-22].

### 4.2 Keys and mouse given by the holder

When the holder gives a dialog window a key press with key code *k* [GW-20]:

1. If the dialog is not enabled, it does not take the key.
2. If the game is paused and the dialog is not marked to work during a pause, it does not take the key. Nothing in
   this spec sets that mark; script windows start without it [GW-13, GW-20].
3. If *k* is 337, 338 or 339 (`MOUSE_1` … `MOUSE_3`), the press is first offered as mouse action 0, 1 or 2 at the
   cursor position (3.7); if taken, the dialog takes the key.
4. `OnKeyboard(k, 10)` (`WINDOW_KEY_PRESSED`) is called on the dialog (for a script window, 5.6); if it gives true,
   the dialog takes the key.
5. Otherwise the dialog does not take the key. The dialog never passes the key on to the player's actions in the
   level: for `CUIDialogWnd` and script windows that path is always off [GW-20].

A key release goes the same way with mouse actions 3, 4, 5 and event 11 (`WINDOW_KEY_RELEASED`). Holding a key goes,
after tests 1 and 2, to the window keyboard-hold handling (the capturing child, then the enabled children), which
script windows cannot override. After tests 1 and 2, a mouse movement, if the cursor is shown, moves it and is
offered as action 6; a wheel turn is offered as action 8 when its value is below 1, otherwise 7; both are taken
[GW-20].

`OnKeyboard(k, event)` of a dialog window, unless a script window overrides it: tests 1 and 2 again, then the window
keyboard routing of 3.7; it gives true when a child takes the key [GW-10, GW-20].

## 5. Script windows: `CUIScriptWnd`

### 5.1 Making one

Scripts make script windows only by declaring a script class on `CUIScriptWnd` and calling its constructor (A 1.3,
3): `super()` makes the engine part, a dialog window (section 4) that keeps the reference of A 3.1 [GW-13]. It starts
hidden and disabled, with rectangle (0, 0, 0, 0), no name, no holder and no callbacks [GW-13]. 11 loadable scripts
name `CUIScriptWnd` [GW-2].

### 5.2 `Register(window)`, `Register(window, name)`

`Register(window)` makes this script window the window's message target (3.7), so the window's messages reach this
script window's callbacks wherever the window is in the tree. `Register(window, name)` also sets the window's name
first [GW-18]. The window is not attached and not shown by this. Example: `ui_main_menu.script` registers its message
box (a window it does not attach) as `msg_box`, then adds callbacks for `msg_box` (5.3) [GW-22].

A control attached directly to the script window reaches it without `Register` (the parent is the default message
target); a control attached to another window (a frame, a tab) reaches that window instead, which passes messages only
downwards (3.7), so it needs `Register` [GW-19].

### 5.3 `AddCallback` and messages

`AddCallback(name, event, function)` and `AddCallback(name, event, function, object)` add one entry at the end of the
script window's callback list: the name, the event number (kept as its low 16 bits), the function and, in the second
form, the object [GW-18]. Entries are never replaced or removed.

When a script window receives a message (sender, event, value) [GW-19]:

1. It looks for the first entry, in the order added, whose name is the sender's name and whose event is the message's
   event.
2. If one is found, its function is called: `function(object)` for an entry made with an object (4 arguments),
   `function()` with no argument otherwise; the result is not used; the message goes no further (not to the
   children). An
   error in the call ends the game (**believed**: the binding library's error handler that A 5.3 describes, then the
   program terminates).
3. Otherwise the message is passed on to the enabled children as in 3.7.

So a second entry for the same name and event is never called. Names are compared as kept by the core library's
shared store of texts, which keeps no text as "none" and every text, the empty text included, as an entry of its own
[GW-24]. An entry's name is always a text (section 1), so a sender without a name matches no entry, and
`AddCallback("", …)` matches only a sender whose name is the empty text (set by `SetWindowName("")`) [GW-24].
A function argument of nil makes an entry that holds no function: when it matches, nothing is called and the message
goes no further (static) [GW-28].

Example: `ui_main_menu.script` calls `self:AddCallback("btn_novice", ui_events.BUTTON_CLICKED,
self.OnButton_new_novice_game, self)`; when the button named `btn_novice` sends `BUTTON_CLICKED` (16), the engine calls
`main_menu.OnButton_new_novice_game(self)` [GW-22].

### 5.4 `Get…(name)`

Each of the 13 lookups searches for a window with that name: first the script window itself, then each child in
attach order, each searched the same way before the next child (depth first) [GW-18]. The first window found is the
result if it is of the method's class (or a class derived from it); otherwise, or if none is found, the result is nil
(the search does not go on past a window of the wrong class) [GW-18]:

| Method | Class | Method | Class |
|---|---|---|---|
| `GetButton` | `CUIButton` | `GetFrameWindow` | `CUIFrameWindow` |
| `GetCheckButton` | `CUICheckButton` | `GetFrameLineWnd` | `CUIFrameLineWnd` |
| `GetRadioButton` | a radio button (no registered class) | `GetProgressBar` | `CUIProgressBar` |
| `GetStatic` | `CUIStatic` | `GetTabControl` | `CUITabControl` |
| `GetEditBox` | `CUIEditBox` | `GetListWnd` | `CUIListWnd` |
| `GetDialogWnd` | `CUIDialogWnd` | `GetMessageBox` | `CUIMessageBox` |
| `GetPropertiesBox` | `CUIPropertiesBox` | | |

The radio-button class is not registered with the scripts [GW-18]; what `GetRadioButton` gives for a radio button it
finds is **unestablished** (**believed** an error of the binding library for an unregistered class). No loadable
script calls it [GW-2].

### 5.5 `Load(name)`

Does nothing and returns true [GW-18].

### 5.6 `Update`, `OnKeyboard`, `Dispatch`: the overridable methods

These three are the only methods of `CUIScriptWnd` that the engine calls on a script class (A 5.1, 5.2): the engine
part of a script window replaces exactly these three behaviours, and each looks the method up on the script object
as A 5.2 describes [GW-9]:

| Method | The engine calls | Arguments | Result | Without an override (and `CUIScriptWnd.m(self, …)`, A 6.1) |
|---|---|---|---|---|
| `Update` | each time it updates the window (3.7) | `(self)` | none | the window update of 3.7 |
| `OnKeyboard` | when the holder gives the dialog a key (4.2), or a parent window offers it one (3.7) | `(self, key, event)` | truth value | the dialog keyboard handling of 4.2 |
| `Dispatch` | see below | `(self, command, value)` | truth value | gives true, does nothing |

[GW-9, GW-10]. Calling `self:Update()`, `self:OnKeyboard(k, e)` or `self:Dispatch(c, v)` from a script reaches the
same: the override if the class has one, otherwise the default [GW-10]. An error in an override ends the game (A 5.3).
When the engine updates a dialog (the holder, G4) or a window (its parent) is outside this spec.

`Dispatch`: one engine call was found: when the game fails to start a client (it logs
`! Failed to start client. Check the connection or level existance.`), in one of that failure's cases it executes the
console command `main_menu on` and then calls `Dispatch(2, 1)` on the main menu's window [GW-21]. Which of the failure's
cases that is (it depends on how the client was started) is **unestablished**, and so is whether other calls exist
(calls of the same kind on other window types could not all be told apart statically). `ui_main_menu.script`
answers `Dispatch(2, …)` by opening its multiplayer window [GW-22].

### 5.7 Methods the engine never calls on scripts

- The engine part of a script window replaces nothing else, so a script class's `Show`, `Init` or other methods named
  like engine methods are called only by scripts: when the engine shows or hides the dialog (G4), it uses the engine's
  `Show` (3.3), never the script's [GW-9]. Example: `ui_main_menu.script` defines `main_menu:Show(f)` that only sets the
  title menu's magnifier; its own `self:Show(false)` calls that, not the engine's `Show` [GW-22].
- Script classes derived from `CUIWindow` have no engine part that looks up script methods; those derived from
  `CUIListItemEx` have one that replaces only destruction. So the engine calls no method of such script classes
  (static; A 5.1 had this as believed) [GW-9].

## 6. Use by the loadable scripts (measured, [GW-2])

The 22 loadable scripts using these names are `game_last_charselect_dlg`, `game_last_cl`, `game_last_dialog`,
`game_last_header_wnd`, `game_last_tmp`, `game_last_ui`, `ui_base_dialog`, `ui_load_dialog`, `ui_main_menu`,
`ui_mm_mp_join`, `ui_mm_mp_options`, `ui_mm_mp_server`, `ui_mm_opt_controls`, `ui_mm_opt_gameplay`, `ui_mm_opt_main`,
`ui_mm_opt_sound`, `ui_mm_opt_video`, `ui_mm_opt_video_adv`, `ui_mp_main`, `ui_numpad`, `ui_save_dialog`,
`ui_spawn_dialog` (`.script`). Scripts per name (a method name counts every receiver): `Init` 21, `SetAutoDelete` 17,
`Register` 16, `CUIScriptWnd`, `AttachChild`, `SetFont` 11 each, `ui_events`, `ui_events.BUTTON_CLICKED`,
`AddCallback` 10 each, `CUIWindow` 9, `GetHolder`, `SetWindowName` 8 each, `Show` 7, `dik_to_bind` 6,
`ui_events.WINDOW_KEY_PRESSED`, `Enable` 5 each, `DIK_keys`, `key_bindings`, `DIK_keys.DIK_ESCAPE`,
`key_bindings.kQUIT`, `ui_events.MESSAGE_BOX_YES_CLICKED`, `GetListWnd`, `GetStatic`, `SetWndRect` 4 each,
`ui_events.LIST_ITEM_CLICKED`, `ui_events.MESSAGE_BOX_OK_CLICKED`, `ui_events.TAB_CHANGED`, `GetEditBox` 2 each, and
once each `GetFrameWindow`, `IsShown`, `key_bindings.kCONSOLE`, `kINVENTORY`, `kSCORES`, `kWPN_FIRE`, the absent
`kEXT_1`, `kEXT_2`, `ui_events.CHECK_BUTTON_RESET`, `EDIT_TEXT_COMMIT`, `LIST_ITEM_SELECT`,
`MESSAGE_BOX_CANCEL_CLICKED`, `MESSAGE_BOX_NO_CLICKED`, `MESSAGE_BOX_QUIT_GAME_CLICKED`, `MESSAGE_BOX_QUIT_WIN_CLICKED`,
`STATIC_FOCUS_RECEIVED`, `WINDOW_KEY_RELEASED`, `WINDOW_LBUTTON_DB_CLICK`, and the `DIK_keys` names `DIK_0` …
`DIK_9`, `DIK_BACK`, `DIK_DELETE`, `DIK_NUMPAD0` … `DIK_NUMPAD9`, `DIK_NUMPADCOMMA`, `DIK_NUMPADENTER`, `DIK_Q`,
`DIK_RETURN`. Overrides in loadable scripts (scoping spec 4.3): `OnKeyboard` in 8 scripts, `Update` in
`ui_mp_main`, `Dispatch` and `Show` in `ui_main_menu`.

## 7. Verification facts

- Items: 270 listed, 72 used names, 22 loadable scripts [GW-2]. Registered: `CUIWindow` constructor and 22 method
  names, `CUIDialogWnd` 2, `CUIScriptWnd` constructor and 19 names; `GetListWndEx`, `kEXT_1`, `kEXT_2`,
  `SCROLLBOX_STOP` absent [GW-3, GW-5, GW-8].
- Constants: `ui_events` table of 2.1 (54 names, 4 with a trailing space) [GW-8]; `DIK_keys.MOUSE_1` … `MOUSE_3` =
  337 … 339, every other `DIK_X` = the OS 11.2 code of `kX` [GW-5]; `key_bindings` = action numbers (2.3) [GW-6];
  `dik_to_bind` of an unbound key = 78 [GW-7].
- Overridable: exactly `Update` (1 argument, no result), `OnKeyboard` and `Dispatch` (3 arguments, a truth value)
  [GW-9]; default `Dispatch` true [GW-10]; one engine `Dispatch(2, 1)` [GW-21].
- Message handling: first matching callback, called with its object or none [GW-19]; an unnamed sender matches no
  entry, `""` only the empty name [GW-24]; a nil function calls nothing [GW-28].
- Rectangle tests include all four edges [GW-23]; integer arguments truncate toward zero [GW-25].
- `AttachChild` from a script: only a window the scripts hold; the scripts then let it go [GW-26].

## 8. Unestablished

- When the scripts' garbage collector collects a window's script object; what using a window object does after its
  window was destroyed (3.1).
- Integer arguments outside the 32-bit signed range (section 1).
- The effect of `SetWndSize` for a width other than 0 (believed crash for 0, 3.2).
- What the main-menu object does with the post-process list (3.6).
- When the holder sets a dialog's holder, updates it and gives it keys; when a parent updates a child script window
  (G4; 4.1, 5.6).
- What sets a dialog's "works during a pause" mark (4.2).
- What `GetRadioButton` gives for a radio button (5.4).
- Which failure case calls `Dispatch(2, 1)`, and whether other engine calls of `Dispatch` exist (5.6).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG build); binaries as identified above; scripts as
  the winning copies of the root archives `gamedata.db0` … `gamedata.dbd`, extracted with the project's archive tool.
- Analysis: static analysis of `xrGame.dll` with Ghidra in headless read-only mode (the registration code of the
  classes, constants and function of section 1, the routines they register and the routines those call, the game
  library's run-time type information and virtual tables, the constant tables built by the registration code, the
  action and key tables); of `xrLUA.dll` (object construction, ownership and collection of the binding library) and
  of `xrCore.dll` (the shared store of texts), the same way; reading of file bytes and of `XR_3DA.exe`'s header; reading of the shipped scripts, of the scoping spec's scan and of the
  approved options-screens specification's key list. No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.
