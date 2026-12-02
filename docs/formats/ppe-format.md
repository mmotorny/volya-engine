# Post-process effect files (`.ppe`)

Functional specification of the animated screen-effect files of S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian
edition): the layout of a `.ppe` file, its ten parameters and their sixteen value curves, how a curve is
evaluated at a time, an effect's length, and how the evaluated curves become the ten screen-effect values of an
animated effect. It is proposed spec 19 (`ppe-format`) of the approved scoping spec `docs/behavior/hud-scope.md`
and the part that `docs/behavior/script-api-effects-and-weather.md` (cited as **U**) leaves to it in its 4.1,
4.2, 11 and 13 and its review gap 4.

Builds on (not repeated here):

- `docs/formats/db-archive.md` (reading the files from the archives).
- U 4.1 (finding the file: the running level's folder, then `anims\`; the name test), U 4.2 (an animated
  effect over time: the local time τ = *now*ₛ − *s*, the factor *k*, the end of the effect), U 2.4 (how the
  player's camera manager combines the values of its screen effects).
- `docs/behavior/frame-presentation.md` (cited as **FP**) 2.1: the ten screen-effect values, named as the
  scripts name them (`blur`, `gray`, `dual.h`, `dual.v`, `noise.intensity`, `noise.grain`, `noise.fps`,
  `color_base`, `color_gray`, `color_add`), and the **identity** (blur 0, gray 0, dual 0 and 0, noise
  intensity 0, grain 1, fps 30, color_base 0.5, 0.5, 0.5, color_gray 0.333, 0.333, 0.333, color_add 0, 0, 0).

Conventions:

- Integers are little-endian and unsigned unless said otherwise; **real** is an IEEE-754 single-precision
  value. Byte positions are positions in the file.
- "The engine" is `bin\XR_3DA.exe` (MD5 `ba3ad0127bff6619ed991a7c82d8b946`), "the game library"
  `bin\xrGame.dll` (MD5 `19938b4b9fa11e3b4b6462ce7e7a12ac`), "the core library" `bin\xrCore.dll` (856,064
  bytes, MD5 `eab71f90f01575eca3500e623873e57c`) [B0]. The reading and evaluation of curves are the engine's;
  the parameters and the effect's values are the game library's; the quantised-real reader is the core
  library's.
- Each fact is **static** (from static analysis of the binaries), **measured** (from the shipped files),
  **believed** (inferred; the reason is given) or **unestablished**. No binary was run.

**Checks.** Every claim carries a tag. The checks are in `checks/ppe-format/` of the dirty workspace:
`run_all.py` (`python3 -I run_all.py`) runs `extract.py` (the shipped files, from the archives, with the
project's archive tool), `c1_data.py` (tags D1 … D9, measured), `c2_binary.py` (tags B0 … B8, static: it reads
the evidence of read-only headless static analysis, made by `evidence.py` with `gh.py`, and constants straight
from the binaries' bytes) and `c3_eval.py` (tags E1 … E14, the worked examples computed with the rules of
sections 4 and 5). All pass (93 checks).

## 1. The files (measured)

- 32 files, stored as `anims\<name>.ppe` in `gamedata.db0`, one copy each; no `.ppe` path is stored anywhere
  else in the archives [D1]. A level's folder could hold one (U 4.1), but none does.
- Every file has the layout of section 2 and ends exactly where it ends [D2]. Sizes 241 … 2,196 bytes [D2].

| File | Bytes | Length *L* (s) | Parameters with keys |
|---|---|---|---|
| `agr_u_fade.ppe` | 494 | 7 | color_base, noise.intensity, noise.grain |
| `alcohol.ppe` | 2196 | 37 | color_base, color_add, gray, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `blink.ppe` | 333 | 0.6 | color_add, noise.grain |
| `controller_hit.ppe` | 862 | 0.3 | color_base, gray, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `dead_zone.ppe` | 586 | 10 | color_base, color_gray, gray, blur, noise.intensity, noise.grain, noise.fps |
| `deadcity_wake.ppe` | 1529 | 26 | color_base, color_add, gray, dual.h, dual.v, noise.grain, noise.fps |
| `deadcity_wake_old.ppe` | 1276 | 24 | color_base, color_add, gray, dual.h, dual.v, noise.grain |
| `duality_circle.ppe` | 448 | 2 | dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `escape.ppe` | 287 | 2 | color_base |
| `fire_hit.ppe` | 632 | 0.3 | color_base, gray, dual.h, dual.v |
| `monolith_off.ppe` | 1161 | 14 | color_base, noise.intensity, noise.grain, noise.fps |
| `nightvision.ppe` | 1046 | 22 | color_base, color_add, gray, blur, noise.intensity, noise.grain, noise.fps |
| `nightvision2.ppe` | 2196 | 37 | color_base, color_add, gray, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `nightvision_bad.ppe` | 1414 | 8 | color_base, color_add, gray, dual.h, noise.intensity, noise.grain, noise.fps |
| `nightvision_good.ppe` | 540 | 8 | color_base, color_add, gray, noise.intensity, noise.grain, noise.fps |
| `p_proba.ppe` | 1736 | 19 | color_base, color_add, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `proba.ppe` | 2196 | 37 | color_base, color_add, gray, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `proba2.ppe` | 1000 | 20 | color_base, color_gray, blur, dual.h |
| `proba_gray.ppe` | 701 | 25 | color_base, color_gray, blur, dual.h |
| `proba_test.ppe` | 425 | 20 | color_base |
| `psy_antenna.ppe` | 540 | 10 | color_base, color_gray, gray, noise.intensity, noise.grain, noise.fps |
| `psy_antenna_indoor.ppe` | 540 | 10 | color_base, color_gray, gray, noise.intensity, noise.grain, noise.fps |
| `radar_psi.ppe` | 678 | 5 | color_base, color_gray, dual.h, noise.intensity, noise.grain, noise.fps |
| `radar_stop.ppe` | 425 | 10 | color_base, noise.grain |
| `radar_wake.ppe` | 1276 | 24 | color_base, color_add, gray, dual.h, dual.v, noise.grain |
| `radiation.ppe` | 816 | 2 | all ten |
| `snd_shock.ppe` | 1368 | 4 | color_base, color_gray, gray, blur, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `teleport.ppe` | 448 | 3 | color_add, noise.grain, noise.fps |
| `total_recall.ppe` | 241 | 3 | dual.h, noise.grain |
| `vibros.ppe` | 2196 | 37 | color_base, color_add, gray, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `vibros_p.ppe` | 1736 | 19 | color_base, color_add, dual.h, dual.v, noise.intensity, noise.grain, noise.fps |
| `yantar_underground_psi.ppe` | 540 | 5 | color_gray, dual.h, noise.intensity, noise.grain, noise.fps |

"With keys" means at least one of the parameter's curves has a key (some such keys are all 0, e.g. the green
and blue curves of `escape.ppe`); *L* is the effect's length (section 3) [D6, D9].

## 2. Layout (static; measured on the shipped files)

### 2.1 The file

1. A 32-bit word. It is read and its value is not used [B2]; it is 1 in every shipped file [D2].
2. The ten **parameters**, one after another, in this order [B2]:

| # | Parameter | Kind | Sets the value |
|---|---|---|---|
| 1 | colour | colour (2.2) | color_base |
| 2 | colour | colour | color_add |
| 3 | colour | colour | color_gray |
| 4 | single | one curve | gray |
| 5 | single | one curve | blur |
| 6 | single | one curve | dual.h |
| 7 | single | one curve | dual.v |
| 8 | single | one curve | noise.intensity |
| 9 | single | one curve | noise.grain |
| 10 | single | one curve | noise.fps |

Nothing follows the tenth parameter in any shipped file [D2]; bytes after it would not be read (**believed**:
the file is closed after the tenth parameter) [B1]. The reads are not checked against the file's end [B3], so
what a shorter file does is **unestablished**.

The mapping of the table follows from which value each parameter writes and from the positions of the values
in the record the scripts see as `effector_params` (U 3): blur, gray, the duality's h then v, the noise's
intensity, grain then fps, and the colours color_base, color_gray, color_add, each r, g, b in that order [B2].

### 2.2 A colour parameter

1. A real. It is read and kept, and not used by the parameter's evaluation, length or key count [B3]
   (**believed** unused: no other use was found). In the shipped files it is a meaningless tiny or zero real
   (most often the word 0x7C) [D5].
2. Three curves (2.3): red, green, blue, in that order [B3].

A single parameter is one curve (2.3) [B3].

### 2.3 A curve

| Bytes | Field |
|---|---|
| 1 | **behaviour before** the first key (0 … 5, section 4.2) |
| 1 | **behaviour after** the last key (0 … 5) |
| 2 | key count *n* |
| … | *n* keys (2.4) |

Reading a curve replaces whatever it held [B3]. A curve that is never read (a name without `.`, 4.1 of U and
section 6) has no keys and behaviours 1 and 1 [B3]. The keys are kept in file order and not sorted [B7]; the
evaluation (section 4) assumes their times increase.

### 2.4 A key

| Bytes | Field |
|---|---|
| 4 | real **value** *v* |
| 4 | real **time** *t* (seconds) |
| 1 | **shape** (0 … 5, section 4.4) |
| 14 | unless the shape is 4: seven **quantised reals**, 16-bit words each, in this order: *T*, *C*, *B*, *h1*, *h2*, *h3*, *h4* |

So a key is 23 bytes, or 9 bytes with shape 4 [B3]. A key of shape 4 has all seven reals 0 (the key is
zero-filled before reading) [B3]. *T*, *C* and *B* are named for the roles they play in section 4.5 (tension,
continuity, bias); *h1* … *h4* are the handle values sections 4.5 and 4.6 use.

A quantised real is decoded from its word *w* (0 … 65535) as *lo* + *w* · (*hi* − *lo*) · (1/65535) with *lo* =
−32 and *hi* = 32, in single precision [B3] <!-- spec-lint: constant -->. So the word 32768 is about 0.000488,
not 0; 31744 is about −0.9995 and 33791 about +0.9995 [D4].

### 2.5 What the shipped files hold (measured)

- 512 curves (16 per file), 1,274 keys [D3].
- Every curve has behaviours 1 and 1; every key has shape 0 [D3].
- In every curve the key times strictly increase, and the first key is at time 0 [D3]. Four curves have one
  key, all of value 0 (`proba_gray.ppe`: color_base red, green, blue and dual.h) [D3].
- *h1* … *h4* are the word 32768 in every key; *T*, *C*, *B* are 32768 in all but 245 keys [D4].
- noise.fps key values are 0, 0.15, 0.3, 0.5, 1, 15, 25 and 30 [D8].

## 3. Lengths (static)

- A curve's length is the time of its last key minus the time of its first; 0 without keys [B4].
- A colour parameter's length is the greatest of its three curves' lengths; a single parameter's is its curve's
  [B4].
- The effect's length *L* (U 4.1 step 3) is the greatest of the ten parameters' lengths, and at least 0 [B4].
  Since every shipped curve starts at time 0, *L* is the latest key time of the file (section 1) [D3, D6].

## 4. Evaluating a curve at time *t* (static)

All arithmetic is single precision (**believed** for the whole computation: the evaluation's own arithmetic is
single-precision, and the program keeps its other floating-point unit at single precision, as the approved
`docs/formats/colour-animations.md` states). In what follows the keys are *k*₀ … *k*ₙ₋₁ with times *t*ᵢ and
values *v*ᵢ; *t*_f, *v*_f are the first key's and *t*_l, *v*_l the last key's; **Λ** = *t*_l − *t*_f.

### 4.1 Few keys

- No keys: the result is 0 [B5].
- One key: the result is its value, at every time [B5].

### 4.2 Outside the keys

With two or more keys, *t* is **before** the keys when *t* < *t*_f and **after** them when *t* > *t*_l; a time
equal to *t*_f or *t*_l is inside [B5]. Before the keys the behaviour before applies, after them the behaviour
after [B5]:

| Behaviour | Before the keys | After the keys |
|---|---|---|
| 0 | result 0 | result 0 |
| 1 | result *v*_f | result *v*_l |
| 2 (repeat) | *t* is replaced by *t*′ (4.3); continue inside | same |
| 3 (oscillate) | *t*′ and the cycle index *i* (4.3); if *i* is odd, *t* is replaced by Λ − *t*′, else by *t*′; continue inside | same |
| 4 (offset repeat) | *t* is replaced by *t*′, and *i* · (*v*_l − *v*_f) is added to the result found inside (4.3) | same |
| 5 (linear) | result *v*_f + *s*_f · (*t* − *t*_f) | result *v*_l + *s*_l · (*t* − *t*_l) |

[B5]. The slopes of behaviour 5 depend on the shape of the end key, with *k*₁ the second key and *k*ₙ₋₂ the
second-last [B5]:

| Shape | *s*_f (first key, towards *k*₁), times (*t*₁ − *t*_f) | *s*_l (last key, from *k*ₙ₋₂), times (*t*_l − *t*ₙ₋₂) |
|---|---|---|
| 0 | (1 − *B*)(1 − *C*)(1 − *T*) · (*v*₁ − *v*_f) | (1 − *C*)(1 − *T*)(1 + *B*) · (*v*_l − *v*ₙ₋₂) |
| 1, 2 | *h2* | *h1* |
| 3 | *v*₁ − *v*_f | *v*_l − *v*ₙ₋₂ |
| 4 | 0 | 0 |
| 5 | (*t*₁ − *t*_f) · ρ(*h4*, *h3*) | (*t*_l − *t*ₙ₋₂) · ρ(*h2*, *h1*) |

(each entry is the slope multiplied by the time span named in its column; *T*, *C*, *B*, *h1* … *h4* are the end
key's own). **ρ(*a*, *b*)** is *a* / *b* when |*b*| > 0.00001, and *a* · 100000 otherwise [B5].

Behaviour 5 thus continues the curve's end tangent (4.5) as a straight line, except that shapes 1 and 2 use the
raw handle value instead of a tangent.

### 4.3 Wrapping (behaviours 2, 3, 4)

- *t*′ = *t*_f + *t* − Λ · ⌊*t* / Λ⌋ [B5]. (Note that the floor is taken of *t* / Λ, not of (*t* − *t*_f) / Λ;
  the two agree when *t*_f is 0, as in every shipped curve [D3].)
  **Disputed in review:** the quotient is a single-precision division *t* / Λ only for behaviour 2; for
  behaviours 3 and 4 it is *t* · *r*, with *r* = 1 / Λ rounded to single precision first, and the cycle index
  below likewise uses (*t*′ − *t*) · *r*, not (*t*′ − *t*) / Λ. The two can differ by one in the floor at exact
  multiples of Λ (for Λ = 0.3, at *t* = 15 · 0.3 the product gives 15 where the division gives 14).
- When Λ is 0, *t*′ is *t*_f and *i* is 0 [B5].
- The cycle index *i* (behaviours 3 and 4) is −trunc((*t*′ − *t*) / Λ + δ), with δ = +0.5 when *t*′ > *t* and
  −0.5 otherwise, and trunc rounding towards zero [B5]. For *t*_f = 0 this is ⌊*t* / Λ⌋: 1 for the first
  repetition after the keys, −1 for the first one before them.
- Oscillation mirrors with Λ − *t*′ (not *t*_f + *t*_l − *t*′) [B5]; with *t*_f = 0 the two agree. With *t*_f ≠ 0
  the mirrored time can fall outside the keys; what the evaluation then does is **unestablished** (section 7).

### 4.4 Inside the keys

For *t*_f ≤ *t* ≤ *t*_l the **segment** is the pair *k*ⱼ, *k*ⱼ₊₁ with the smallest *j* such that *t* ≤ *t*ⱼ₊₁
[B5]. Call them *k*_a (time *t*_a, value *v*_a) and *k*_b; *k*_p is the key before *k*_a (if any) and *k*_q the key
after *k*_b (if any).

- If *t* = *t*_a the result is *v*_a; else if *t* = *t*_b it is *v*_b [B5].
- Otherwise, with *u* = (*t* − *t*_a) / (*t*_b − *t*_a), the shape **of the later key *k*_b** decides [B5]:

| Shape of *k*_b | Result |
|---|---|
| 0, 1, 2 | Hermite: (1 − *H*₂) *v*_a + *H*₂ *v*_b + *H*₃ · out(*k*_a) + *H*₄ · in(*k*_b), with *H*₂ = 3*u*² − 2*u*³, *H*₃ = *u*³ − 2*u*² + *u*, *H*₄ = *u*³ − *u*² (4.5) |
| 3 | linear: *v*_a + (*v*_b − *v*_a) · *u* |
| 4 | hold: *v*_a |
| 5 | Bézier: section 4.6 |

Behaviour 4's offset (4.3) is then added to the result, including the results at *t* = *t*_a or *t*_b [B5].

### 4.5 Tangents

The **outgoing tangent** out(*k*_a) depends on *k*_a's own shape and on whether *k*_p exists; the **incoming
tangent** in(*k*_b) on *k*_b's own shape and on whether *k*_q exists [B6]. *T*, *C*, *B*, *h1* … *h4* are the
named key's own.

out(*k*_a):

| Shape of *k*_a | No *k*_p | With *k*_p |
|---|---|---|
| 0 | β (*v*_b − *v*_a) | (α (*v*_a − *v*_p) + β (*v*_b − *v*_a)) · (*t*_b − *t*_a) / (*t*_b − *t*_p) |
| 1, 2 | *h2* | *h2* · (*t*_b − *t*_a) / (*t*_b − *t*_p) |
| 3 | *v*_b − *v*_a | ((*v*_a − *v*_p) + (*v*_b − *v*_a)) · (*t*_b − *t*_a) / (*t*_b − *t*_p) |
| 4 | 0 | 0 |
| 5 | (*t*_b − *t*_a) · ρ(*h4*, *h3*) | the same |

with α = (1 − *T*)(1 + *C*)(1 + *B*) and β = (1 − *T*)(1 − *C*)(1 − *B*) [B6].

in(*k*_b):

| Shape of *k*_b | No *k*_q | With *k*_q |
|---|---|---|
| 0 | α′ (*v*_b − *v*_a) | (α′ (*v*_b − *v*_a) + β′ (*v*_q − *v*_b)) · (*t*_b − *t*_a) / (*t*_q − *t*_a) |
| 1, 2 | *h1* | *h1* · (*t*_b − *t*_a) / (*t*_q − *t*_a) |
| 3 | *v*_b − *v*_a | ((*v*_b − *v*_a) + (*v*_q − *v*_b)) · (*t*_b − *t*_a) / (*t*_q − *t*_a) |
| 4 | 0 | 0 |
| 5 | (*t*_b − *t*_a) · ρ(*h2*, *h1*) | the same |

with α′ = (1 − *T*)(1 − *C*)(1 + *B*) and β′ = (1 − *T*)(1 + *C*)(1 − *B*) [B6].

The tangent tables apply only inside a Hermite segment (shape of *k*_b 0, 1 or 2); *k*_a's shape may be any.
Since the word 32768 decodes to about 0.000488 (2.4), a shipped key whose *T*, *C*, *B* words are all 32768 has
*T* = *C* = *B* ≈ 0.000488, not 0 [D4].

### 4.6 The Bézier segment (shape 5 of *k*_b)

The segment is a cubic Bézier curve in the (time, value) plane with control points [B7]:

- *P*₀ = (*t*_a, *v*_a), *P*₃ = (*t*_b, *v*_b);
- *P*₁ = (*t*_a + *h3*, *v*_a + *h4*) of *k*_a when *k*_a's shape is 5, else (*t*_a + (*t*_b − *t*_a)/3,
  *v*_a + *h2*/3) of *k*_a;
- *P*₂ = (*t*_b + *h1*, *v*_b + *h2*) of *k*_b.

Each coordinate is the cubic *x*(*u*) = *a u*³ + *b u*² + *c u* + *x*₀ with *c* = 3(*x*₁ − *x*₀), *b* = 3(*x*₂ − *x*₁) −
*c*, *a* = (*x*₃ − *x*₀) − *c* − *b* [B7]. The parameter *u* is found by halving: start with the interval 0 … 1 and
*u* = 0.5; while |*t* − time(*u*)| > 0.0001, replace the interval's upper end by *u* if time(*u*) > *t*, else its
lower end, and take *u* as the new interval's middle [B7]. There is no limit on the number of halvings
(**believed**: a time the curve's time never comes within 0.0001 of, e.g. one outside *t*_a … *t*_b when the
handles bend the time curve back, never ends the search). The result is value(*u*).

## 5. From the curves to the effect's ten values (static)

This is what U 4.2 steps 2 – 4 do with the curves (U's review gap 4). Each processing of an animated effect
(U 4.2):

1. Every parameter is evaluated at the local time τ (U 4.2 step 2): a colour parameter's three curves give its
   value's red, green and blue; a single parameter's curve gives its value [B8].
2. The three colours are **offsets from the identity**: each component gets the identity's component added
   (color_base + 0.5, color_gray + 0.333, color_add + 0) [B8]. So a colour curve of value 0, or with no keys,
   leaves that component at the identity's.
3. The three noise values: one whose curve has no keys takes the identity's value (intensity 0, grain 1, fps 30);
   otherwise it is the curve's value, and noise.fps is the curve's value **times 100** [B8]. (So the shipped
   fps keys 0.15 … 30 mean 15 … 3,000 [D8].) The test is on the key count, not the value. blur, gray and dual
   with no keys are 0 (4.1), the identity's values.
4. The effect's values are formed with the factor *k* of U 4.2 step 3, taken as 0 below 0 and 1 above 1 [B8]:
   - blur, gray, dual.h, dual.v and the nine colour components: identity + (value − identity) · *k*;
   - noise.intensity, noise.grain and noise.fps: the values of step 3 **unweighted**: *k* does not change them.
5. U 4.2 step 5 (the noise.grain test) applies to these values [B8].

U 4.2 step 4 is therefore exact for blur, gray, dual and the colours (with the colour offsets of step 2), and
not for noise. The effect then contributes its values minus the identity (U 2.4): an effect whose noise curves
have keys contributes their difference from the identity's noise at full strength whatever its factor.

The start time *s* of U 4.2 step 2 starts at −1 and is set at the first processing while it is negative [B8].
Effect kinds that set the factor *k* in some other way before each processing (they belong to the screen-effect
specification) evaluate the curves the same way: they run this processing after setting *k* [B8].

A name without `.` (U 4.1 step 2) reads nothing: all ten parameters have no keys, *L* is 0, and the values are
the identity's at every time [B1, B4].

## 6. Worked examples

1. `escape.ppe` [D9]: color_base red has keys (0, 0), (1, 0.5), (2, 0), all of shape 0 with *T* = *C* = *B* ≈
   0.000488; every other curve is empty or 0. The red curve gives 0, 0.14833, 0.31241, 0.5, 0.31253, 0 and 0
   at 0, 0.25, 0.5, 1, 1.5, 2 and 3 s [E1] (the slight asymmetry at 0.5 and 1.5 s comes from the tangents
   with and without a neighbouring key, 4.5). At τ = 0.5 s with *k* = 1 the effect's color_base is 0.81241, 0.5,
   0.5, its noise the identity's 0, 1, 30 [E2]; with *k* = 0.5 its color_base red is 0.65620 [E2].
2. `dead_zone.ppe` at τ = 5 s: noise intensity 1, grain 1, fps 15 (key value 0.15 × 100), at any *k* [E3].
3. `proba.ppe`: its noise.grain curve's last key is (36, 0) and the file's length is 37 s [D7]; from 36 s to the
   end the grain is 0 (behaviour 1 after the keys) [E4], so U 4.2 step 5 applies there. `p_proba.ppe`'s grain
   curve ends with (19, 0) and its length is 19 s [D7]. No other shipped grain key is at or below 0 [D7].
4. Made-up curves (rules of section 4) [E5 – E14]:
   - keys (0, 0), (2, 1), (4, 0), shape 3, behaviours 2 and 2: 0.5 at 5, −1 and 9 s [E5];
   - keys (0, 0), (4, 2), shape 3, behaviour after 3: 1.5 at 5 s (*i* = 1, mirrored), 0.5 at 9 s (*i* = 2) [E6];
   - the same keys with behaviours 4 and 4: 2.5 at 5 s (*i* = 1), −0.5 at −1 s (*i* = −1) [E7];
   - the same keys with behaviours 5 and 5: −1 at −2 s, 3 at 6 s [E8];
   - keys (1, 3), (2, 5), shape 3, behaviours 0 and 1: 0 at 0.5 s, 5 at 2.5 s [E9];
   - keys (0, 1), (1, 7), (2, 3), shape 4: 1 at 0.5 s, 7 at 1 s and at 1.99 s [E10];
   - keys (0, 0), (1, 1), (2, 0), shape 0, *T* = *C* = *B* = 0: 0.625 at 0.5 and at 1.5 s [E11]; with *T* = 1 on
     every key: 0.5 at 0.5 s [E12];
   - keys (0, 0) of shape 1 with *h2* = 2 and (1, 1) of shape 1 with *h1* = 0: 0.75 at 0.5 s [E13];
   - keys (0, 0) and (1, 1), both shape 5, *h3* = 0.5 and *h4* = 0 on the first, *h1* = −0.5 and *h2* = 0 on
     the second: 0.5 at 0.5 s, about 0.1058 at 0.25 s [E14].

## 7. Unestablished

- What a file shorter than its layout does (the reads are not checked, 2.1).
- What the evaluation does with key times that do not increase, and with an oscillation whose mirrored time
  falls outside the keys when the first key is not at time 0 (4.3); no shipped curve has either [D3].
- Whether the colour parameter's leading real (2.2) has any use outside the functions examined.
- What the program does when the Bézier search (4.6) never comes within 0.0001 (believed: it does not end).

## Provenance

- Date: 2026-12-02. Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG); archives
  `gamedata.db0` … `gamedata.dbd`; binaries `bin\XR_3DA.exe`, `bin\xrGame.dll`, `bin\xrCore.dll` as identified
  above.
- Data examined: every stored path of the archives, and the 32 `anims\*.ppe` files, extracted with the
  project's archive tool.
- Analysis: static analysis of the three binaries with Ghidra (headless, read-only: decompilation and
  disassembly of the file's loading and the parameters' reading, the curve and key readers, the quantised-real
  reader, the curve evaluation with its wrapping, tangents and Bézier search, the lengths, the effect's
  processing and the weighting of its values; constants read from the files); the record positions of the
  scripts' `effector_params`, `duality`, `noise` and `color` from the evidence of the value-types investigation.
  No binary was executed.
- No leaked source code, derived engines, third-party engine documentation or recollection was used.

## Gaps found in review

1. Behaviour and shape values above 5 are not covered: a behaviour above 5 before or after the keys applies no
   rule and the unchanged time goes on to the segment search (which then looks past the last key); a later key of
   shape above 5 gives the segment the result 0 (plus behaviour 4's offset), and a key of shape above 5 gives
   tangent 0.
2. Section 5 does not say that blur, gray, dual.h and dual.v are added to the values the effect's record already
   holds, while the colours and the noise values replace them; with the record starting at all ten 0 (U 2.4 step
   1) the two agree.
