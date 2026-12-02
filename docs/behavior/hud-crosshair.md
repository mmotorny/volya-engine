# HUD: the crosshair

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the in-level HUD's crosshair
(`docs/behavior/hud-scope.md`, spec 6): its two pictures, the **cross** of four lines and the **aim-point picture**,
which item in the hands shows which, the cross's geometry and its radius from the weapon's spread, `[hud_cursor]`,
`cl_dynamiccrosshair`, the textures and shaders, the colours, and when the crosshair is not drawn (zoom, scope,
screens, switches).

Builds on (not repeated):

- `docs/behavior/weapon-dispersion.md` (`WD`): the dispersion θ, the crosshair's value *x* and its **target
  radius** in pixels (3), `cl_dynamiccrosshair`'s fixed value.
- `docs/behavior/weapon-zoom.md` (`WZ`): the weapon's zoomed flag (1), the scope picture's conditions (5).
- `docs/behavior/use-action.md` (`UA`): the crosshair's **pick** (2.1): its object and distance.
- `docs/behavior/active-slot.md` (`AS`): the active slot and the item in the hands.
- `docs/behavior/view-projection.md` (`VP`): the camera, the frame's view-projection matrix **VP** (1), the
  projection (2).
- `docs/behavior/player-movement.md` (`PM`): the display frame time `dt_f` (3.2).
- `docs/behavior/script-api-in-game-interface-hud.md` (`G`): the **crosshair switch** and what changes it (5.2, 5.3,
  6); `docs/behavior/script-api-movement-sight-and-memory.md` (`M`): `set_alien_control` (11.2).
- `docs/behavior/script-api-relations-community-and-ranking.md` (`Q`): the attitude (4.4) and its thresholds (4.1).
- `docs/behavior/static-shading.md` (`SS`): how an engine shader name resolves to a scripted definition (3.4);
  `docs/formats/ui-layout.md` (`UL`): the shader `hud\cursor` (8).
- `docs/behavior/console-commands.md`: `hud_crosshair`, `hud_info`, `cl_dynamiccrosshair` (on/off settings, all on
  by default).
- `docs/behavior/hud-scope.md` spec 2 (`hud-visibility`, not yet specified): whether the HUD is drawn at all and the
  order of its parts; spec 14 (`hud-target-info`): the name and distance texts drawn with the crosshair.

Conventions:

- The **player**, **weapon** (every weapon class, the knife and the binoculars included; not grenades or the bolt)
  and **zoomed** are as in `WD` and `WZ`. *W* and *H* are the width and height in pixels of the frame being drawn.
- Colours are written as 0xAARRGGBB.
- Coordinates are screen pixels as handed to Direct3D 9 as already-transformed vertices (x right, y down, origin at
  the top-left).
- Statements are static (read from the shipped `bin\xrGame.dll` and the game data); the game was not run. Inferred
  statements are marked **believed**, with why; what could not be established is marked **unestablished**.
- Bracketed ids are checks in `checks/hud-crosshair/checks.py` of the dirty workspace (`python3 -I checks.py`;
  `extract.py` extracts the files it reads).

## 1. Data

### 1.1 `[hud_cursor]`

`config\system.ltx` [K1]:

| Key | Value | Read as | Use |
|---|---|---|---|
| `cross_length` | 0.015 | float | length of each line of the cross, as a fraction of *W* (5.1) |
| `min_radius` | 0.0 | float | smallest radius, as a fraction of *W* (5.2) |
| `max_radius` | 1.0 | float | largest radius, as a fraction of *W* (5.2) |
| `radius_lerp_speed` | 0.08 | float | speed of the radius, in fractions of *W* per second (5.3) |
| `cross_color` | 0.7,0.7,0.7,1.0 | colour r, g, b, a | loaded, never seen (1.2) |
| `disp_scale` | 0.08 | — | not read: the name occurs in no binary of `bin\` [K1b] |

The four floats and the colour are read once, when the HUD is made (believed once per level, HUD 2), without a
test for the keys' presence and with no defaults [K2, K3b]. The weapons' own `min_radius` and `max_radius`
are not these (`WD` 4).

### 1.2 `cross_color`

The colour's four components are each multiplied by 255 (single precision), rounded down to an integer and clamped
to 0 … 255, then packed as alpha, red, green, blue: the shipped value gives 0xFFB2B2B2 [K2, K2b]. This value is
never drawn: before every drawing of the cross its colour is replaced by the colour of section 4, and nothing else
draws the cross [T1].

### 1.3 Pictures, textures and shaders

| Picture | Vertices | Shader | Texture |
|---|---|---|---|
| cross | position (x, y, z, reciprocal w) and a colour | `hud\crosshair` | none |
| aim-point picture | the same and one pair of texture coordinates | `hud\cursor` | `ui\cursor` |

[K3, K3b]

- `hud\crosshair` is a scripted definition (`SS` 3.4): the module `hud_crosshair` (`shaders\r1\hud_crosshair.s`, and
  an identical `shaders\r2\hud_crosshair.s`) defines `normal` as one pass with vertex program `null` and pixel program
  `simple_color` (whose output is the vertex colour), fog off, no depth test or write, and blending with factors
  source alpha / one minus source alpha [S1]. `shaders.xr` has no entry `hud\crosshair` [S1c]. That `null` means no
  vertex program (the vertices are already transformed) is **believed**.
- `hud\cursor` has no module (no `shaders\r?\hud_cursor.s` exists), so it is the library definition of `UL` 8:
  colour = texel × vertex colour, alpha = texel alpha × vertex alpha, ordinary alpha blending, clamped bilinear
  sampling, no depth test or write [S1b, S1c]. It is the same shader as the menu cursor's (`title-menu` 7), with a
  different texture.
- `textures\ui\cursor.dds` (`gamedata.db7`): 64 × 64, DXT3, one level. A grey ring picture (two concentric rings)
  around a bright dot: the three fully opaque texels are (31, 30), (31, 31) and (32, 31) (column, row from the
  top-left); every texel more than 26.6 texels from the centre (32, 32) is fully transparent, as is the band 4 … 6
  texels from it; the alpha-weighted centre of the picture is (32.65, 32.39), so the picture is centred on the
  texture [S2]. **Disputed in review:** "two concentric rings" and "the band 4 … 6 texels" are not what the texture
  shows: every texel between about 3 and 12 texels from the centre is fully transparent, and the outer part's alpha
  has three faint ring peaks, near 14, 19 to 20 and 25 texels from the centre.

## 2. Which picture

In each client update of the player while it is the level's current entity (`WD` 3) [V1, V1b, V1c]:

| Item in the active slot | Target value handed over | Picture |
|---|---|---|
| none, or an item that is not a weapon (grenade, bolt, …) | 0 | aim-point picture |
| the binoculars | as `WD` 3 | aim-point picture |
| any other weapon (the knife included) | as `WD` 3 | cross |

The target value becomes the cross's **target radius** (`WD` 3: in pixels, through the projection). The choice is
kept until the next such update; the target radius is kept until the next update or drawing (5.2) changes it. The
target radius has no value before the first such update (unestablished what a drawing before it would show;
**believed** never happens, since the player's update runs before the HUD is first drawn) [K3b].

## 3. When the crosshair is drawn

Each frame the HUD's drawing draws the crosshair (the picture chosen by section 2) only when all of these hold
[G1, G1b, G1c, V2, T1]:

1. the HUD is loaded (believed: from the start of the level until it is left; HUD 2) and has its game interface;
2. the console setting `hud_crosshair` is on;
3. the **crosshair switch** (`G` 6.1) is on;
4. the **not-zoomed condition** holds (below);
5. the level has a current entity that is not a spectator (in single play: the player).

`hud_info` does not hide the crosshair; it only lets its colour change (section 4) [T1].

**Zoom and scope.** At the start of each client update of the player while it is the level's current entity the
not-zoomed condition is set; later in the same update it is cleared when the item in the active slot is a weapon
that is zoomed (`WZ` 1); nothing else changes it [V2, V2b]. So from the update in which a weapon (or the binoculars)
becomes zoomed until the update in which it no longer is, neither the cross nor the aim-point picture is drawn,
whether or not a scope is fitted and whatever the zoom progress. The weapon key `zoom_hide_crosshair` is read as a
boolean when the weapon is loaded, but its only use is a term of the scope picture's test (`WZ` 5, HUD 15) that
cannot change that test's outcome (both of its branches go on to require the same scope test); so it has no effect,
on the crosshair or on anything else [G2].

**Screens and switches.** The crosshair switch is on when the level interface is made; starting a menu that hides
the indicators saves and clears it, stopping that menu restores it (`G` 5.2, 5.3), and `level.hide_indicators` /
`level.show_indicators` turn it off / on (`G` 6.1) [G1c]. While a bloodsucker controls the player's view
(`set_alien_control(true)`, `M` 11.2) the switch is cleared, after remembering whether it was on; when the control
ends it is turned on again if it was on [G1d]. Which screens hide the indicators is `G`'s and HUD 2's.

**Pause.** Pausing does not hide the crosshair; with `dt_f` 0 the cross's radius does not move (5.3).

The crosshair is drawn after the HUD's game interface in the same frame (so over it, believed); the order of the
HUD's parts is HUD 2's [G1].

## 4. Colour

Each drawing first chooses one colour, used for whichever picture is drawn [T1, T1b, T1c, T1d]:

- 0xFFFFFFFF (white), unless all of the following hold;
- `hud_info` is on, the game is single play, the pick (`UA` 2.1, at any distance) has an object, the object is a
  living creature whose health is above 0 (**believed** health: the same test the player's own update uses for
  being alive), it is not a monster (stalkers and the trader pass; every monster class fails), it is an inventory
  owner, and the player is one too. Then the colour follows the attitude of the picked character towards the player
  (`Q` 4.4), with `[game_relations]` thresholds read once on first use (−400 and 500):

  | Attitude | Colour |
  |---|---|
  | exactly −2,147,483,647 | 0xFFFFFF80 (pale yellow) |
  | otherwise below `attitude_neutal_threshold` (−400) | 0xFFFF0000 (red) |
  | otherwise below `attitude_friend_threshold` (500) | 0xFFFFFF80 (pale yellow) |
  | otherwise | 0xFF00FF00 (green) |

The colour is chosen anew every frame: it changes on the frame the pick changes, with no fade (the fade of the
name text is HUD 14's). Monsters, dead characters, items and the level give white. In network games (not single
play) a living pick with health above 0 is green when on the player's team and red otherwise (only while a state value of the network game is 1, believed its playing phase) [T1e].

## 5. The cross

### 5.1 Geometry

With *W* and *H* the width and height of the render target (taken as unsigned integers, then as floats; **believed**
the screen's) [X1]:

- centre *cx* = *W* × 0.5, *cy* = *H* × 0.5 (not rounded);
- line length *L* = `cross_length` × *W*;
- drawn radius *r* = *current radius* + `min_radius` × *W* (5.3).

Ten vertices, each with z 0.0001, reciprocal w 0.9999 and the colour of section 4, drawn as a list of 5 lines
[X1b]:

| Line | From | To |
|---|---|---|
| down | (*cx* + 1, *cy* + *r*) | (*cx* + 1, *cy* + *r* + *L*) |
| up | (*cx* + 1, *cy* − *r*) | (*cx* + 1, *cy* − *r* − *L*) |
| right | (*cx* + *r* + 1, *cy*) | (*cx* + *r* + *L* + 1, *cy*) |
| left | (*cx* − *r*, *cy*) | (*cx* − *r* − *L*, *cy*) |
| centre | (*cx*, *cy*) | (*cx* + 1, *cy*) |

The vertical and right lines are offset by one pixel to the right; the left one is not. The centre line is one
pixel long. With `hud\crosshair` (1.3) the lines are the vertex colour, alpha-blended (all colours of section 4 are
opaque). Which pixels Direct3D 9 lights for these lines is its line rasterisation (not specified here).

### 5.2 The target radius's limits

At each drawing, before the vertices are made, the target radius (2) is limited to `min_radius` × *W* … `max_radius`
× *W* (below the lower limit it becomes the lower; above the upper, the upper), and the limited value is stored as
the target radius [X1]. With the shipped data the limits are 0 and *W*.

### 5.3 The current radius

The **current radius** is 0 when the HUD is made [K3]. After each drawing of the cross (so the drawing uses the
value from before this step) [X2]:

1. *d* = |target radius − current radius|. If *d* < 0.00001, nothing changes.
2. Otherwise *s* = `dt_f` × `radius_lerp_speed` × *W*, limited to 0 … 0.033 × `radius_lerp_speed` × *W*, then to 0
   … *d*.
3. If the current radius is greater than the target, it decreases by *s*; otherwise it increases by *s*.

So the radius moves toward the target at `radius_lerp_speed` × *W* pixels per second (81.92 at 1024 pixels wide),
with frames longer than 0.033 s counted as 0.033 s, and never overshoots. `dt_f` is the device's frame time, 0
while paused (`PM` 3.2; **believed** the same value). The step runs only when the cross is drawn: while the
aim-point picture is shown, while zoomed or while the crosshair is hidden, the current radius stays as it was, and
moves on from there when the cross is drawn again.

Because the drawn radius adds `min_radius` × *W* to a current radius that itself tends to the limited target, a
non-zero `min_radius` would count twice; with the shipped 0 it has no effect.

## 6. The aim-point picture

Drawn instead of the cross when section 2 chooses it [P1, P1b, P1c, P1d]:

1. The **point**: the camera position plus the camera's view direction times the pick's distance (`UA` 2.1: the
   ray's length when nothing is hit, at least 0.5 m otherwise) — the same position and direction the pick's ray
   uses. It is multiplied (as (x, y, z, 1), row vector) by **VP** (`VP` 1) giving (*X*, *Y*, *Z*, *w*); *x*ₙ = *X* /
   *w*, *y*ₙ = −*Y* / *w*.
2. The **size factor** *k* = 0.025 / *w*^0.2 (*w*^0.2 by the C runtime's power function).
3. With *W*ₛ and *H*ₛ the screen's width and height: centre *px* = (*x*ₙ + 1) × *W*ₛ × 0.5, *py* = (*y*ₙ + 1) ×
   *H*ₛ × 0.5; half size *s* = *W*ₛ × *k*.
4. Four vertices (z 0.0001, reciprocal w 0.9999, colour of section 4, texture coordinates *u*, *v*): (*px* − *s*,
   *py* + *s*; 0, 1), (*px* − *s*, *py* − *s*; 0, 0), (*px* + *s*, *py* + *s*; 1, 1), (*px* + *s*, *py* − *s*; 1,
   0), drawn as two triangles through the shared quad index buffer; so the texture `ui\cursor` covers the square
   *px* ± *s*, *py* ± *s* upright (its top row at the top). That the index buffer's two triangles cover exactly that
   square is **believed** (the buffer's contents were not read).

With **VP** built from the same camera, *w* is the point's distance in front of the camera (the projection's fourth
column, `VP` 2) and the point lies on the view axis, so the picture is centred on the screen (**believed**: the
matrix and the camera fields are from the same frame). Its side 2*s* shrinks slowly with distance: 0.05 × *W*ₛ ×
*w*^−0.2.

## 7. Worked examples

At 1024 × 768 with the projection of `VP` 2 (*a*/*T* = 1.122454) and the shipped `[hud_cursor]` [E1]:

- `wpn_ak74` standing still (`WD` 5: θ = 1.4 degrees): target radius 14.04 px; *L* = 15.36 px. Once reached, the
  cross's lines are x = 513 from y = 398.04 to 413.40 and from 369.96 to 354.60; y = 384 from x = 527.04 to 542.40
  and from 497.96 to 482.60; and the dot (512, 384)–(513, 384). From a current radius of 0 at 60 frames per second
  (each step 1.365 px, below the cap of 2.7034 px) the radius reaches it in 11 frames.
- Running (`WD` 5: θ ≈ 7.30 degrees): target radius 73.0 px.
- `cl_dynamiccrosshair` off: θ is replaced by 0.02 (`WD` 3): target radius 11.49 px whatever the weapon and
  movement.
- Bolt in the hands, the pick 10 m ahead: the aim-point picture, half size 16.15 px (side 32.3 px); at 1 m 25.60
  px; at the 0.5 m minimum 29.41 px. White unless it points at a living stalker or the trader with `hud_info` on.
- A stalker whose attitude to the player is −500 under the crosshair, `wpn_pm` in the hands: a red cross; the same
  with the binoculars (not zoomed): a red aim-point picture.

## 8. Unestablished and believed

- That the render target's size used by the cross equals the screen's size used by the picture (believed).
- That the HUD is loaded once per level, and when exactly it is loaded and unloaded (HUD 2).
- The order, within a frame, of the player's update (picture choice, target radius, not-zoomed condition) and the
  HUD's drawing (believed the update first).
- The cross's target radius before the player's first update (believed never drawn).
- The contents of the shared quad index buffer (believed two triangles covering the four vertices).
- That the `null` vertex program means no vertex program (believed).
- That the frame time of the radius step is `PM`'s `dt_f` (believed; it is the device's frame time, 0 while paused).
- What the crosshair does while the player is in a vehicle or is not the current entity: the values of section 2
  and the not-zoomed condition are then not updated (unestablished which frames this covers; HUD 2).
- The pixels lit by Direct3D 9 for the lines and the square (rasterisation rules, not specified).

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries of `bin\`.
- Data examined: `config\system.ltx` (`[hud_cursor]`, `[game_relations]`), the weapon sections' `zoom_hide_crosshair`,
  `shaders.xr`, `shaders\r1\hud_crosshair.s`, `shaders\r2\hud_crosshair.s`, `shaders\r1\simple_color.ps`, the list of
  `shaders\r?\hud*` scripts, `textures\ui\cursor.dds` (decoded with the public DXT3 scheme).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra; tables
  of virtual functions from run-time type information; constants read from the binary): the crosshair's creation and
  key loading, the player's update handing over the target value, the picture choice and the not-zoomed condition,
  the HUD's frame drawing and its conditions, the console settings' registration, the crosshair switch's writers, the
  colour choice and the relation test, the cross's vertices, limits and radius step, the picture's position, size
  and drawing, the reads of `zoom_hide_crosshair`; a string scan of every binary of `bin\`. No execution or
  debugging; the game was not run.
- The checks in `checks/hud-crosshair/` reproduce every fact (`checks.py`, reusing `checks/weapon-states/`,
  `checks/use-action/lib.py` and the view-projection, script-api-relations and script-api-engine-services checks).
- No leaked source code, derived projects or third-party documentation of the engine were used.
