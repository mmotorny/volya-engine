# HUD: the zoom picture

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the **zoom picture**: the
full-screen picture of a scope or of the binoculars drawn while the player aims with a weapon that has one. It is
spec 15 (`hud-zoom`) of `docs/behavior/hud-scope.md` (section 3) and owns the names section 5 gives spec 15
(`scope_texture`, the action `wpn_zoom`) and the textures `textures\wpn\wpn_crosshair*`. It covers which weapons
have a picture and which texture each uses, when the picture is drawn, how it is drawn, and whether the zoom-step
actions change it.

Builds on (not repeated):

- `docs/behavior/weapon-zoom.md` (`WZ`): the zoomed flag, the zoom progress *k* and the zoom factors (1, 3.1), the
  actions `wpn_zoom`, `wpn_zoom_inc`, `wpn_zoom_dec` (2), zooming in and out (4), the first-person model not drawn
  while the picture is (5), the occasions of the factor setup (3.1).
- `docs/behavior/view-projection.md` (`VP`): the field of view while a weapon with a picture is zoomed (3.1).
- `docs/behavior/hud-first-person-model.md` (`HF`): the item's hud part (which items have one), first-person view
  (conventions, from `docs/behavior/light-shadows-projection.md` 3.2).
- `docs/formats/ui-layout.md` (`UL`): the 1024 × 768 UI space and its scale (3), picture geometry (5.3), the shader
  `hud\default` and how UI textures are drawn (8).
- `docs/behavior/weapons-scope.md`: the weapon sections and their keys (`scope_status`, `scope_name`,
  `grenade_launcher_status`).

Conventions:

- The **player**, **the weapon**, **kinds** and the **hud part** are `WZ`'s and `HF`'s. A **scope is fitted** as
  `WZ` (conventions): `scope_status` 1 (permanent), or 2 (attachable) with a scope attached.
- **Grenade mode** of a launcher-capable rifle (`WP_AK74` and `WP_GROZA` class ids) and **a launcher is fitted**
  (`grenade_launcher_status` 1, or 2 with the launcher attached) are the weapon modes and addons of
  `docs/behavior/weapon-modes.md` and `docs/behavior/weapon-addons.md`, not yet specified (issues #252, #253); this
  spec uses them only as the tests `WZ` 3.1 already names.
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**; what could not be established is marked **unestablished**. Bracketed ids are
  checks in `checks/hud-zoom/checks.py` of the dirty workspace (`python3 -I checks.py`; `extract.py` first
  extracts the textures it reads).

## 1. The weapon's picture

A weapon has at most one zoom picture. It is (re)made at every **factor setup** of `WZ` 3.1 (when the weapon's
section is read, when it comes online, when its addon state changes) [P1, P1b, P1d]:

| Scope | Picture |
|---|---|
| `scope_status` 2 with a scope attached | a new picture with the texture named by `scope_texture` of the section named by the weapon's `scope_name` |
| `scope_status` 1 | a new picture with the texture named by the weapon's own `scope_texture` |
| otherwise (`scope_status` 0, or 2 without a scope) | no picture (any previous one is deleted) |

Both `scope_texture` reads are required (a missing key is a reading error); the value is a texture path relative to
`textures\` (`UL` 6.3). A new picture uses the shader `hud\default` (`UL` 8), the colour white (0xFFFFFFFF, opaque),
position (0, 0), and has no rectangle set [P1, P1c].

**In use in the current mode.** The picture is in use in every mode of every kind, except for a launcher-capable
rifle in grenade mode with a launcher fitted: then it is not in use (the same test that gives such a rifle its
sight factor, `WZ` 3.1) [U1].

## 2. When it is drawn

The picture is drawn when **all** of these hold [D1, D3, H1]:

1. the HUD draws the interface of the item in the player's active slot: the level's current entity is the player,
   an item is in its active slot, the player is in first-person view and the item has a hud part (`HF`) [H1, H1b,
   H1c];
2. the item is a weapon that is **zoomed** (`WZ` 1);
3. its picture exists and is in use in the current mode (section 1);
4. its zoom progress *k* is at least 1 (`WZ` 5).

So it appears only once the first-person model has finished moving into its aim position (0.25 s after zooming in,
`WZ` 5), and disappears at once on zooming out. While it is drawn the first-person model is not (`WZ` 5) and the
field of view is the zoom factor's (`VP` 3.1).

**Order.** In the HUD's frame drawing, the item's interface (and so this picture) comes first in the interface
drawing, before the in-game window's indicators and the messages, and before the crosshair; so those are drawn over
it [H1]. **Disputed in review:** the item's interface is not first in the interface drawing: when the level
interface's indicators switch is on, the level's game interface is drawn before it in the same interface drawing, so
the zoom picture is drawn over the game interface; what else the HUD's frame drawing draws before the interface
drawing is spec 2's. No HUD flag is tested on the way to it [H1]; whether the HUD switches (`hud_draw`, `hud_weapon`,
`zoom_hide_crosshair`) or open screens hide it, and the full order of the HUD parts, are spec 2's (`hud-visibility`,
issue #169, **unestablished** here). The binoculars draw their target frames (spec 16,
`hud-binocular-frames`) just before the picture, so the picture is drawn over them [D3].

**The zoom-step actions.** The drawing reads neither the current zoom factor nor the zoom factor [D1c]: `wpn_zoom_inc`
and `wpn_zoom_dec` (`WZ` 2, 3.2; with the binoculars they change the current factor and so the field of view) do not
change the zoom picture.

## 3. How it is drawn

Each time it is drawn the picture is given position (0, 0) and a screen rectangle (0, 0)–(1024, 768) in UI units;
its texture rectangle stays unset, so the **whole texture** is used [D1b, D2]. It is drawn as a `UL` 5.3 picture
with `stretch` on at the element's size 1024 × 768 [D2]:

- screen quad from (floor(0 · *sx*) − 0.5, floor(0 · *sy*) − 0.5) to (1024 · *sx* − 0.5, 768 · *sy* − 0.5), *sx* =
  *W* / 1024, *sy* = *H* / 768 (`UL` 3): the whole screen at any resolution and aspect ratio;
- texture coordinates (0, 0)–(1, 1);
- vertex colour white, opaque; shader `hud\default` (`UL` 8: texel × vertex colour, ordinary alpha blending, no
  depth test).

All the scope textures are square (section 4), so at 4:3 the picture is drawn 4/3 as wide as tall relative to the
texture's own proportions; no letterboxing or aspect correction is applied.

## 4. Data

Of the 65 zoom-enabled single-player weapon sections (`WZ` 1) [A1, A1b]:

| Sections | Picture |
|---|---|
| `wpn_svd`, `wpn_svd_m1`, `wpn_svu`, `wpn_vintorez`, `wpn_abakan_m1` (`scope_status` 1) | `wpn\wpn_crosshair` |
| `wpn_gauss`, `wpn_l85`, `wpn_l85_m1`, `wpn_l85_m2`, `wpn_lr300_m1`, `wpn_sig_m2` (1) | `wpn\wpn_crosshair_l85` |
| `wpn_g36`, `wpn_g36_arena`, `wpn_fn2000`, `wpn_fn2000_arena` (1) | `wpn\wpn_crosshair_g36` |
| `wpn_rpg7` (1) | `wpn\wpn_crosshair_rpg` |
| `wpn_binoc` (1) | `wpn\wpn_crosshair_bino` |
| `wpn_ak74`, `wpn_ak74_arena`, `wpn_ak74_m1`, `wpn_abakan`, `wpn_abakan_m2`, `wpn_val_m1` (2, `scope_name` `wpn_addon_scope`), with the scope attached | `wpn\wpn_crosshair` (`wpn_addon_scope`) |
| `wpn_lr300` (2, `scope_name` `wpn_addon_scope_susat`), with the scope attached | `wpn\wpn_crosshair_l85` (`wpn_addon_scope_susat`) |
| the other 41 (`scope_status` 0) and the 7 above without their scope | none |

`wpn_val` and `wpn_val_arena` have `scope_texture` but `scope_status` 0, so it is never read [A1c].

Textures [A2, A2b]: `textures\wpn\wpn_crosshair.dds`, `_bino`, `_g36`, `_l85` and `_rpg` are each 1024 × 1024 DXT5
with one level (`gamedata.db8`). `textures\wpn\wpn_crosshair_g36_lens.dds` (512 × 512) is named only by the key
`lens_texture` of `wpn_fn2000`, `wpn_fn2000_arena` and `mp_wpn_fn2000`; no shipped binary and no script names
`lens_texture`, so it is never drawn.

Launcher-capable rifles that have both a scope and a launcher, and so lose the picture in grenade mode with the
launcher fitted (section 1) [A3]: `wpn_lr300_m1`, `wpn_sig_m2` (permanent scope, attachable launcher),
`wpn_fn2000`, `wpn_fn2000_arena` (both permanent), and with the attachable scope `wpn_ak74`, `wpn_ak74_arena`,
`wpn_ak74_m1`, `wpn_lr300` (attachable launcher) and `wpn_abakan_m2` (permanent launcher).

## 5. Worked example

An SVD (`wpn_svd`, `scope_status` 1) in the player's hands, right mouse button pressed: the weapon zooms in (`WZ` 4);
for 0.25 s the field of view stays 67.5 and the model moves to its aim position; when *k* reaches 1 the field of
view becomes 15 × 0.75 = 11.25 (`VP` 3.1), the model is no longer drawn and `textures\wpn\wpn_crosshair.dds` is
drawn over the whole screen, under the indicators and the crosshair (if those are shown, spec 2). At 1920 × 1080 its
quad is (−0.5, −0.5)–(1919.5, 1079.5) with texture coordinates (0, 0)–(1, 1); at 1024 × 768 (−0.5, −0.5)–(1023.5,
767.5); at 1280 × 1024 (−0.5, −0.5)–(1279.5, 1023.5) [X1]. Button released: zoomed out, the picture is gone in the
same frame.

## 6. Unestablished and believed

- Whether the HUD switches and open screens hide the picture, and the full order of the HUD parts (spec 2,
  `hud-visibility`, issue #169).
- Grenade mode and whether a launcher or scope is attached, as the weapon's state changes (issues #252, #253).
- Whether the frame's picture is drawn with the zoom progress of that frame or the previous one (the order of the
  weapon's update and the HUD's drawing within a frame).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe` (strings only).
- Data examined: the `system.ltx` tree (the single-player weapon sections and the scope addon sections:
  `scope_status`, `scope_name`, `scope_texture`, `grenade_launcher_status`, `lens_texture`), the textures
  `textures\wpn\wpn_crosshair*.dds` (headers), the shipped scripts (for `lens_texture`).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the weapon's factor and picture setup, the test of
  the picture's use per kind, the hud part's interface drawing per kind, the HUD's frame and interface drawing, the
  UI picture's drawing (rectangles, texture coordinates, colour). No execution or debugging; the game was not run.
- The checks in `checks/hud-zoom/` reproduce every fact (`checks.py`; `extract.py` extracts the textures).
- No leaked source code, derived projects or third-party documentation of the engine were used.
