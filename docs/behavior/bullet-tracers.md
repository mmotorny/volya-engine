# Bullet tracers

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of bullet tracers: which
bullets show a tracer (the ammunition's `tracer` and `tracer_color_ID`, the weapon's `tracers` and
`tracers_color_ID`), when tracers are drawn, and each tracer's length, width, colour (`[tracers_color_table]`),
shape and drawing state. It is WP-8 of `docs/behavior/weapons-scope.md` (section 3) and owns the names section 5
gives WP-8.

Builds on (not repeated):

- `docs/behavior/bullet-flight.md` (cited as `BF`): the bullet's state (1.2), its makers (1.1), the settings'
  reading (1.3), the hand-over and its copy of the bullet list (2.1), the stepped mark (3.4).
- `docs/behavior/weapon-firing.md` (`WF`): the round's values and the shot (4.2), the bullet's parameters (6.2).
- `docs/behavior/static-shading.md` (`SS`): `shaders.xr` definitions (3.2), the `S_SET   ` pass (7.5), the fixed
  states (10.1), the frame order (10.3).
- `docs/behavior/view-projection.md` (`VPJ`): the camera pass's frustum (5.1, 5.2).
- `docs/behavior/occlusion-tests.md` (`OT`): the sphere test against a frustum (7).
- `docs/formats/ltx-config.md`: reading keys.

Conventions:

- A **bullet** is one projectile of `BF`; **P** is its position, **D** its direction (a unit vector) and *v* its
  speed, as `BF` 1.2 names them. The **camera** is the frame's camera as applied to the device: its position
  **E**, its direction **F**, its up vector **U** and its right vector **R** (the same values the frame is drawn
  with) [G2b].
- Owners of related behaviour: bullet flight WP-6 (`BF`); the shot and the round WP-2 (`WF`); stationary and
  mounted guns WP-19 (including their `tracer_width` key); the knife WP-20; explosion fragments WP-16.
- Statements are static (read from the shipped `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrRender_R1.dll` and
  the game data); the game was not run. Inferred statements are marked **believed**; what could not be
  established is marked **unestablished**. Bracketed ids are checks in `checks/bullet-tracers/checks.py` of the
  dirty workspace (`python3 -I checks.py`).

## 1. Settings

### 1.1 `[bullet_manager]`

Read with the other bullet settings at the end of each level's loading (`BF` 1.3), as floats, and nowhere else
[S1]:

| Key | Use | Value |
|---|---|---|
| `tracer_width` | the tracer's width, m | 0.08 |
| `tracer_length_max` | its greatest length, m | 10.0 |
| `tracer_length_min` | its least length, m (shorter tracers are not drawn) | 2 |

### 1.2 The colour table

The colour table is made when a level object is created (before the level loads) [S2]. For *n* = 0, 1, 2, … the
key `color_`*n* of `[tracers_color_table]` is read while it exists, at most 255 keys (*n* ≤ 254); the first
missing key ends the table. Each value is read as three numbers separated by commas (red, green, blue, in that
order); each is multiplied by 255 in single precision, rounded toward minus infinity and kept within 0 … 255
[S2, S2b]. The colour is that red, green and blue with alpha 255.

Data [S3]: five colours.

| Key | Value | Colour (red, green, blue; alpha 255) |
|---|---|---|
| `color_0` | 1.0, 0.54, 0.0 | 255, 137, 0 |
| `color_1` | 1.0, 1.0, 1.0 | 255, 255, 255 |
| `color_2` | 1.0, 0.1, 0.0 | 255, 25, 0 |
| `color_3` | 0.3, 1.0, 0.3 | 76, 255, 76 |
| `color_4` | 0.0, 0.0, 0.1 | 0, 0, 25 |

What a value that does not read as three numbers gives is **unestablished** (no value of the data is such).

## 2. Which bullets show a tracer

### 2.1 The round

A round (`WF` 4.2) carries a **tracer flag** and a **colour index** from its ammunition section [R1]:

- the flag is the section's `tracer` (a boolean the section must have);
- the colour index is the section's `tracer_color_ID` (an unsigned byte), 0 when the key is absent.

A round taken from an ammunition box has the same values: the box reads the same two keys of the same section.

### 2.2 The weapon

A weapon reads, when it is loaded [R2]:

- `tracers` (a boolean), on when the key is absent;
- `tracers_color_ID` (an unsigned byte), 255 when the key is absent; 255 means no colour of its own.

At a firearm's shot (`WF` 4.2 step 2) [R3]: the round's tracer flag stays set only when the weapon's `tracers`
is on as well; when the weapon's colour index is not 255 it replaces the round's.

### 2.3 The bullet

Every bullet of the shot carries the round's tracer flag and colour index (`WF` 6.2) [R4]. Bullets of the other
makers of `BF` 1.1 [R5, R6]:

- the knife's strike and an explosion's fragments make their bullets with the tracer flag clear: they never show
  a tracer;
- helicopters and the stationary and mounted guns read their round from their own `ammo_class` section with the
  same round reading (2.1); **believed**: its flag and colour index reach their bullets unchanged (no weapon flag
  of 2.2 is applied to them).

### 2.4 Data

In single play [D1]:

- `tracer` is on in 17 of the 28 ammunition sections and off in 11: `ammo_11.43x23_fmj`, `ammo_11.43x23_hydro`,
  `ammo_12x70_buck`, `ammo_9x18_fmj`, `ammo_9x18_pbp`, `ammo_9x18_pmm`, `ammo_gauss` and the four launcher
  rounds `ammo_m209`, `ammo_og-7b`, `ammo_vog-25`, `ammo_vog-25p`;
- no ammunition section has `tracer_color_ID` and none of the 66 weapon sections has `tracers` or
  `tracers_color_ID`.

So in single play a firearm's bullet shows a tracer exactly when its round's `tracer` is on, and every tracer has
colour index 0 (`color_0`, the colour 255, 137, 0).

## 3. When tracers are drawn

Once in every drawn frame, as part of the level's drawing, after the engine has had the renderer compute and draw
the frame's scene [W1] (so after every step of `SS` 10.3; **believed**: those two renderer calls are the
frame's scene computation and drawing).

**Disputed in review:** not believed but established, and incomplete: the two calls are the view computation and
the frame of `docs/behavior/frame-presentation.md` 3.6, and that frame ends with the presentation (its 3.1). So
the tracers are drawn after the presentation, straight onto the screen with the screen's own depth buffer
current, not into the off-screen target: they are not supersampled and not changed by the screen effects (its
3.1, last paragraph). When the frame went through a target with its own depth buffer (target size other than the
screen's, as at the shipped `r__supersample` 2, its 1.1 and 1.2), the depth test of 4.7 is not made against the
depths the world was drawn with.

The tracers are drawn from the copy of the bullet list taken at the hand-over (`BF` 2.1), bullets in the order of
that list, not from the live list [W2]. So each frame shows the bullets as the previous frame's bullet update left
them: a bullet removed at the hand-over is not drawn, and a bullet fired in frame *F* is drawn from frame *F* + 1
on, after its first step.

A bullet of the copy gets a tracer when both hold [R4]:

- its tracer flag is set (section 2);
- it has stepped (`BF` 3.4).

Then sections 4.1 – 4.6 apply to it.

## 4. One tracer

### 4.1 Length

*L* = `time_step` × *v* × 0.001 (with `time_step` in milliseconds, `BF` 1.3): the distance the bullet's current
speed covers in one step [G1]. If `tracer_length_min` > *L* the bullet has no tracer in this frame (the
comparison uses the product before it is rounded to single precision); otherwise *L* = min(*L*,
`tracer_length_max`).

So with the data a tracer is drawn while *v* ≥ 60.61 m/s and has its full 10 m while *v* > 303.03 m/s.

### 4.2 Width

*w* = `tracer_width`. Let *d*² be the squared distance from **E** to the segment from **P** to **P** + **D** · *L*
(the nearest point of the segment: **P** when (**E** − **P**) · **D** · *L* ≤ 0, **P** + **D** · *L* when that
product is at least *L*², else the foot of the perpendicular) [G2]. When *d*² < 1:

    w = w × √(max(d², 0.09))

So a tracer passing within 1 m of the camera narrows, to at least 0.3 of its width.

### 4.3 Length near the camera

When |**E** − **P**|² < *L*², *L* = |**E** − **P**| − 0.3 [G3]. (This *L* is negative when the camera is within
0.3 m of the bullet; 4.4 and 4.6 then use it as it is.)

### 4.4 Visibility

The **centre** **C** = **P** + **D** × (−0.5 × *L*). The tracer is not drawn when the sphere about **C** with
radius 0.5 × *L* is outside the camera pass's frustum (`VPJ` 5.2: built from **VP**, planes 0x2f, for this frame)
by the sphere test of `OT` 7 [G4].

### 4.5 Colour

The colour is the table's entry of the bullet's colour index; an index not below the number of colours (five with
the data) uses entry 0 [G5]. Both quads of 4.6 take it, as every vertex's colour.

### 4.6 The two quads

A tracer is two quads of four vertices each; a vertex is a position, the colour (4.5) and one texture coordinate
(*u*, *v*) [G6, G7]. With *h* = *w* / 2:

**The head**, at the bullet [G6]:

| Vertex | Position | (*u*, *v*) |
|---|---|---|
| 0 | **P** − *h* **U** − *h* **R** | (0, 1) |
| 1 | **P** + *h* **U** − *h* **R** | (0, 0) |
| 2 | **P** − *h* **U** + *h* **R** | (1, 1) |
| 3 | **P** + *h* **U** + *h* **R** | (1, 0) |

**The trail**, along the flight [G7]: **S** = **D** × **F** (cross product), divided by its length when its
squared length is above 2⁻¹²⁶ (else used as it is); **a** = **S** × *h*, **b** = **D** × (*L* / 2):

| Vertex | Position | (*u*, *v*) |
|---|---|---|
| 0 | **C** − **b** − **a** | (0, 1) |
| 1 | **C** + **b** − **a** | (0, 0.5) |
| 2 | **C** − **b** + **a** | (1, 1) |
| 3 | **C** + **b** + **a** | (1, 0.5) |

So the trail runs from **P** − **D** · *L* (texture *v* 1) to the bullet (*v* 0.5) [G7b], *w* wide and turned
about its axis to face the camera; the head is a *w* × *w* square facing the camera, with the whole texture.

### 4.7 Drawing

All tracers of a frame are drawn in one batch, the head and then the trail of each tracer in the order of 3 [G8]:

- each quad as two triangles of its vertices (0, 1, 2) and (3, 2, 1); positions are in world space (identity world
  transform); nothing is drawn when no tracer was made;
- with culling off during the batch, then back to counter-clockwise culling (`SS` 10.1);
- with the shader `effects\bullet_tracer` and the texture `fx\fx_tracer`. Its `shaders.xr` definition is of the
  class `S_SET   ` with `Blending` 5, `Texture clamp` on, `Alpha ref` 32, `Z-test` on, `Z-write` off, `Fog` off
  [G9], so by `SS` 7.5: colour = texel × vertex colour, alpha = texel alpha × vertex alpha; blending source alpha
  / one (added to the frame) with the alpha test of `SS` 10.1 against 32; texture clamped; depth test on, depth
  write off; no fog;
- the texture `fx\fx_tracer` (`textures\fx\fx_tracer.dds`) is 32 × 32, DXT5, with 6 mip levels; `textures.ltx`
  lists it with `bump_mode[none], material[1.00]` [G9].

The quads use the renderer's shared list of quad indices, which covers 4,096 quads (2,048 tracers); what a frame
with more tracers draws is **unestablished** [G8].

## 5. Examples

- `wpn_ak74` firing `ammo_5.45x39_fmj` (`tracer` on, 900 m/s): when first drawn (after one step at 888.12 m/s)
  *L* = 29.31, so 10 m; it keeps 10 m until the bullet ends (its speed stays above 501 m/s, `BF` 8) [E1].
- A tracer bullet at 200 m/s: *L* = 6.6 m [E1].
- `wpn_bm16`: `ammo_12x76_dart` shows a tracer (10 m at first); `ammo_12x70_buck` none. `wpn_pm`'s rounds
  (`ammo_9x18_fmj`, `ammo_9x18_pmm`) none [E1].
- The camera 0.5 m from a tracer's segment: width 0.04; 0.3 m or nearer: 0.024 [E2].
- A 10 m tracer at **P** = (10, 2, 5) flying along +*x*: **C** = (5, 2, 5); the trail spans *x* 0 … 10 [G7b].

## 6. Unestablished and believed

- That the bullets of helicopters and stationary and mounted guns keep their round's tracer flag and colour
  index unchanged (2.3).
- That the two renderer calls before the tracers are the frame's scene computation and drawing (3).
  **Disputed in review:** established (see 3): the view computation and the frame, presentation included.
- What a colour value that does not read as three numbers gives (1.2).
- What a frame with more than 2,048 tracers draws (4.7).
- The renderers other than the static one of `SS` (`bin\xrRender_R2.dll`) were not examined.

## Provenance

- Date: 2026-12-02.
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` … `gamedata.dbd`
  (merged view, winning copies); binaries `bin\xrGame.dll`, `bin\XR_3DA.exe`, `bin\xrRender_R1.dll`.
- Data examined: the `system.ltx` tree (`[bullet_manager]`, `[tracers_color_table]`, the 28 ammunition sections'
  `tracer` and `tracer_color_ID`, the 66 single-player weapon sections' `tracers`, `tracers_color_ID`,
  `ammo_class`, `bullet_speed`), `shaders.xr` (`effects\bullet_tracer`), `textures\textures.ltx`,
  `textures\fx\fx_tracer.dds` (header).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra;
  tables of virtual functions from run-time type information): the bullet settings' and the colour table's
  reading, the round's, the ammunition box's and the weapon's reading of the tracer keys, the shot's flag and
  colour, the bullet's making, the knife's and the fragments' bullets, the level's drawing, the tracers' drawing
  and its two quads; of `bin\XR_3DA.exe`: the camera's values applied to the device, the level's drawing, the
  frustum's sphere test, the shared quad index list; of `bin\xrRender_R1.dll`: the renderer's frame computation
  (the camera pass's frustum). Constants read from the binaries. No execution or debugging; the game was not run.
- The checks in `checks/bullet-tracers/` reproduce every fact (`checks.py`).
- No leaked source code, derived projects or third-party documentation of the engine were used.

## Gaps found in review

- What the screen's depth buffer holds when the tracers are tested against it after a frame drawn through a target with its own depth buffer (section 3), which decides whether the world hides tracers at the shipped settings.
- The view and projection in force while the tracers are drawn (believed the frame's camera **V** and **P**, as restored after the first-person models, `VPJ` 4) are not stated.
- Car weapons, which `BF` 1.1 counts among the users of the shot routine, are not covered by 2.3.
