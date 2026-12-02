# Joints

Behaviour specification, for S.T.A.L.K.E.R.: Shadow of Chernobyl (Russian edition), of the joints of shells:
which library joints each joint kind is made of and when, which bodies, anchor and axes the library is given,
the stops, motors and stiffness parameters each kind hands over (which joints set their own error reduction and
constraint-force mixing, and what the bone data's spring and damping therefore act on), what a motor setting does
on a made joint (joint friction), the vehicles' checks of their door and wheel joints, and a hinge whose first
element is fixed (its angle, stops, motor and the scripts' reading of them). It is PH-7 of
`docs/behavior/physics-scope.md` (section 3).

Builds on (not repeated): `docs/behavior/physics-scope.md` (cited as `scope`; terms *body*, *shell*, *joint*,
*step*, *scripts*), `docs/formats/bone-physics.md` (cited as `bone`; joint types, which bones get a body and which
body a joint joins, 3.1; axes and limits, the joint type 2 table and the keeping of limits within −π … π, 3.2;
the softness formula with *Ks*, *Kd*, 3.3; breaking, 3.4 – 3.5; the friction field, 4),
`docs/behavior/physics-world.md` (cited as `world`; the step length *h*, the world spring *S* and damping *D*, the
world's error reduction *E* and constraint-force mixing *C*, 1.2 – 1.3), `docs/behavior/physics-library.md` (cited
as `library`; *public 0.5.0* and the library's joints, 5), `docs/behavior/physics-shells.md` (cited as `shells`;
elements, frames, activating, fixing, the anchor at the second element's frame origin, 2.1, 3.3, 3.5, 5.1),
PH-5, resting and waking (`physics-resting.md`, cited as `resting`),
`docs/behavior/script-api-physics-vehicles-helicopter-and-lamps.md` (cited as `Y`; the scripts' joint members, 5,
and the door scheme's calls, 11), `docs/behavior/console-log.md` 3.8 (a failed check with a message is fatal).

Conventions:

- An **element** is `shells`'s; its **frame** is a transform (in world space once activated). The **first
  element** of a joint is the element above, the **second** the bone's own (`shells` 3.3).
- A joint's **kind** is one of: **ball**, **hinge**, **two-axis hinge**, **three-axis joint** (a ball with an
  angular motor), **slider** (`Y` 5.1 names the same kinds). An **axis record** is one of the joint's stored axes,
  each with a low and a high limit, a stop softness, a maximum force, a velocity and a direction with the frame it
  is given in (`Y` 5.1 – 5.5).
- Library terms are public 0.5.0's (`library` 5.1): **body 1** and **body 2**; the joints ball, hinge, hinge-2,
  slider and angular motor; the angular motor's **Euler mode**; parameter numbers 0 low stop, 1 high stop, 2
  velocity, 3 maximum force, 6 CFM, 7 stop ERP, 8 stop CFM, 9 suspension ERP, 10 suspension CFM, plus 0x100 for an
  axis's second group and 0x200 for its third; a **motor row** (present while the axis's maximum force is above 0)
  and a **stop row** (present while the axis is at a stop). ERP is error reduction, CFM constraint-force mixing.
- Points and directions are rows and transforms compose as in `shells` (conventions): a point is carried by a
  frame as point · matrix (rotation and translation), a direction by the rotation only.
- Statements are static (read from the shipped binaries and data; the game was not run). Inferred statements
  are marked **believed**; what could not be established is marked **unestablished**.
- Bracketed ids are the checks reproducing a statement, in the dirty workspace's `checks/physics-joints/`:
  `J7-…` run by `ph7.py`, `SR-…` by `shapeless_root.py`, `TD-…` by `checks/trader-door-retire/run_all.py`;
  `python3 run_all.py` in `checks/physics-joints/` runs all three. Ids of `bone`'s checks are rerun by [J7-R1]
  where cited.

## 1. Kinds, and when a joint is made

| Joint type (`bone` 3.1) | Kind | Library joints |
|---|---|---|
| 0 (rigid), 4 (none) | no joint | — |
| 1 | ball | a ball |
| 2 | hinge, or three-axis joint, by which axes have equal limits (`bone` 3.2) | a hinge; or a ball and an angular motor |
| 3 | two-axis hinge | a hinge-2 |
| 5 | slider | a slider and an angular motor |

[J7-R1 (`bone` B5, B6), J7-K1b]. A joint's library joints are made when its shell is **activated**, after every
element's body (`shells` 2.1), and only once [J7-K1]. Each kind makes, in this order [J7-K1b]:

- **ball**: the ball; it is attached to the bodies (2.1) and given its anchor (2.2), and nothing else;
- **hinge**: the hinge; attached; anchor; axis; then its parameters (section 3);
- **two-axis hinge**: the hinge-2; attached; anchor; its first axis and that axis's parameters; its second axis and
  that axis's parameters; then the joint's own parameters;
- **three-axis joint**: a ball (attached, anchor), then an angular motor in Euler mode with 3 axes (attached); its
  axis 0 and parameters, the parameters of axis 1, its axis 2 and parameters, then the stop and CFM parameters of
  all three [J7-A4b];
- **slider**: the slider (attached), then an angular motor in Euler mode (asked for 1 axis), attached; the slider's
  axis and parameters; the motor's axis 0 and parameters; then the CFM of both [J7-A4].

A **ball has no parameters** in the library (public 0.5.0 has none and the shipped library exports none): nothing
of a ball joint but its bodies and anchor is handed over [J7-K1c].

## 2. Bodies, anchor and axes

### 2.1 Bodies

Every kind gives the library, for each of its two elements, the element's body, or **no body when the element is
fixed** (`shells` 5.1) [J7-K2] (for a hinge also [SR-B7]). With no first body the library makes the second body
body 1 and marks the joint reversed (public 0.5.0, `library` 5.1) [SR-P1]. As the joints are made after every
element's body, an element fixed at activation (a shapeless root, `shells` 3.5) is already fixed then [SR-B7b]:
a joint whose first element is fixed joins its second element's body to the **static environment**, and the
fixed body is joined by nothing.

### 2.2 Anchor

A joint stores its anchor point with the frame it is given in: the first element's frame, the second element's
frame, or the **shell's transform** (the transform the shell hands its elements when it is activated, `shells`
2.1, of the shell the joint was added to) [J7-A1]. When the joint is made, the anchor is carried by that frame
to world space and handed to the ball, hinge or hinge-2 (for the three-axis joint, to its ball) [J7-A1,
J7-A1b]. A slider has no anchor [J7-A1]. Joints built from the bone data have the anchor (0, 0, 0) in the second
element's frame (`bone` 3.1, `shells` 3.3) [J7-R1 (`bone` B5e, B6)].

### 2.3 Axes

Each axis record stores a direction with the frame it is given in, the same three frames as 2.2 [J7-A2]. When the
joint is made the direction is turned by that frame's rotation into world axes [J7-A2]. A new axis record has the
first element's frame and the direction (0, 0, 1), except that the second record of a two-axis hinge and of a
three-axis joint starts with (1, 0, 0) and the third of a three-axis joint with (0, 0, 0) [J7-A2,
J7-R1 (`bone` B5b, B5c)].

- **From the bone data**, the hinge's axis, the two-axis hinge's two axes and the three-axis joint's axes are given
  in the second element's frame, by `bone` 3.2 [J7-R1 (`bone` B5d, B6)].
- **Slider**: the bone data sets no direction, so both records keep (0, 0, 1). When the slider is made, both
  records are switched to the **first element's frame** when the first element gives a body, else to the second
  element's frame [J7-A4]. So the slide axis is the z axis of the first element's frame (of the second element's
  when the first is fixed).
- **Negated axis.** When the first element gives no body, the game negates (each component) the axis it hands
  over for: the hinge's axis [SR-B7], the two-axis hinge's first axis, the three-axis joint's axes 0 and 2, the
  slider's turning axis; it does not negate the two-axis hinge's second axis or the slide axis [J7-A3].

**Which axis turns with which body.** The three-axis joint's angular motor has axis 0 given relative to body 1 and
axis 2 relative to body 2; its axis 1 is not given [J7-A4b]. In the library's Euler mode, axis 1 is recomputed at
every step as axis 2 × axis 0, normalised (public 0.5.0, unchanged here: `library` 5.1, 3.5), with axis 0 turning
with body 1 and axis 2 with body 2 [J7-A4c]. So with `bone` 3.2's numbering (axes 1, 2, 3 of the joint type 2
table being the library's 0, 1, 2), the three-axis joint's **second axis is the cross product of its third and
first axes**, normalised, taken anew each step from the bodies' current orientations. The slider's angular motor
has axis 0 relative to body 1 when the first element gives a body, else relative to body 2 [J7-A4].

**The slider's turning.** In Euler mode the library's angular motor always has 3 axes, whatever is asked; the
slider's leaves axes 1 and 2 unset (zero); its axis-0 row acts along axis 1 × axis 2, which is then zero; and the
library's slider itself holds all relative rotation of its bodies and both directions across the slide [J7-A5].
So a slider's bodies cannot turn about the slide axis, whatever the turning limits (**believed** from public
0.5.0's rows, `library` 5.1: the angular motor adds no effective row). In the data every slider's turning limits
are 0 (`bone` 3.2).

## 3. Parameters handed over when a joint is made

### 3.1 Which parameters

| Kind | Parameters set, in order |
|---|---|
| ball | none |
| hinge | 0, 1 (stops); 3, 2 (maximum force, velocity) only when the axis's maximum force is above 0; 7, 8 (stop ERP and CFM); 6 (CFM) |
| two-axis hinge | first axis: 0, 1; 3, 2 when its maximum force is 0 or more; second axis: 0x100, 0x101; 0x103, 0x102 when its maximum force is 0 or more; 9, 10 (suspension ERP and CFM); 7, 8 |
| three-axis joint (its angular motor) | for axes 0, 1, 2: stops (0, 1 / 0x100, 0x101 / 0x200, 0x201) and, when the axis's maximum force is 0 or more, maximum force and velocity; then stop ERP and CFM of the three axes (7, 8, 0x107, 0x108, 0x207, 0x208); then CFM of the three (6, 0x106, 0x206) |
| slider | slider: 0, 1; 3, 2 when the maximum force is 0 or more; 7, 8; angular motor: 0, 1; 3, 2 when 0 or more; 7, 8; 6; then the slider's 6 |

[J7-P1, J7-P1b]. The values [J7-P1b]:

- **stops** (low, high): the axis record's limits, kept within −π … π as `bone` 3.2 states; axis record 0 for the
  hinge, the two-axis hinge's first axis and the slide, record 1 for the two-axis hinge's second axis and the
  slider's turning, records 0, 1, 2 for the three-axis joint;
- **maximum force** and **velocity**: the axis record's (section 4);
- **stop ERP and CFM**: the axis record's stop softness (`bone` 3.3: from the limit spring and limit damping
  factors; for a two-axis hinge 1 and 0);
- **CFM** (6 and its groups) and, for the two-axis hinge, **suspension ERP and CFM** (9, 10): the joint's own
  softness (`bone` 3.3: from spring and damping). The joint's own error reduction is handed over only as the
  two-axis hinge's suspension ERP.

The library accepts a low stop only when it is not above the high stop, and a high stop only when it is not below
the low stop (public 0.5.0) [J7-P2b]; the game sets low first, then high, so the stops it hands over (low ≤ 0 ≤
high) are always taken.

**Before anything sets them**, a joint's own error reduction and mixing, and every axis record's stop error
reduction and mixing, are *E* and *C* of the step in force when the joint is created (`world` 1.2: *E* = *S h* /
(*S h* + *D*), *C* = 1 / (*S h* + *D*)) [J7-P2]. The bone data sets the joint's own (types 1, 2, 3, 5) and the stop
softness of each axis it gives limits (`bone` 3.3) [J7-R1 (`bone` B6)].

### 3.2 An axis without limits

An axis record starts with the limits −∞ … +∞ [TD-J2]; the bone data gives limits only to an axis whose range is
below 2π (`bone` 3.2). Kept within −π … π by `bone` 3.2's rule, −∞ … +∞ becomes the stops **−∞ … π** (single
precision π) [J7-P3]. The library compares stops with π and −π in single precision [J7-P3], so (by public 0.5.0's
rule, `library` 5.1) such a hinge and such a three-axis axis are tested against a high stop at π: they reach it
only when their angle is exactly π (**believed** of no practical effect: the library's angles lie in −π … π). A
slide without limits would get a high stop at 3.1416 (none in the data: `bone` 3.2). The two-axis hinge's second
axis is never limited by the library, whatever its stops [J7-P2b].

In the data, of the 8,030 axes of the joints built from non-root bones with a used shape (the hinge's axis, the
three-axis joint's three, the two-axis hinge's first, the slider's two), 23 span 2π or more and get −∞ … π: 3
hinges and 20 axes of three-axis joints [J7-P4].

### 3.3 Which rows use the joint's own stiffness

In the library (public 0.5.0, `library` 5.1) [J7-P2b, J7-K1c]:

- a joint's **CFM** parameter acts only on the axis's **motor row**, which exists only while the axis's maximum
  force is above 0 (and has no motor part while the axis is at a stop with equal stops);
- **stop ERP and CFM** act only on the axis's **stop row**, while the axis is at a stop;
- the hinge-2's **suspension ERP and CFM** act on its one row along its first axis (the anchor's separation along
  that axis);
- every other row of every joint (the ball rows, the hinge's and slider's fixed rows, the hinge-2's other rows,
  and the hinge-2's motor rows, whose CFM the game does not set) uses the library-wide *E* and *C* (`world` 1.3).

So, by section 3.1 (derived from [J7-P1b, J7-P2b, J7-K1c]):

| Kind | Rows with the joint's own stiffness (spring, damping) | Rows with the stop softness (limit factors) |
|---|---|---|
| ball | none | none (no stops) |
| hinge | its motor row | its stop row |
| two-axis hinge | its suspension row (error reduction and mixing) | its first axis's stop row (ERP 1, CFM 0) |
| three-axis joint | its angular motor's motor rows | its angular motor's stop rows |
| slider | the slide's and the turn's motor rows | the slide's and the turn's stop rows |

As every joint built from the bone data has no motor (section 4), a bone's **spring and damping act only on a
two-axis hinge's suspension** until something gives the joint a motor; then they set that motor row's mixing. The
limit spring and limit damping factors act whenever an axis is at a stop.

## 4. Motors and joint friction

**At creation.** The bone-data build sets maximum force 0 and velocity 0 on every axis of every joint it makes
[J7-M1b, SR-B6b]; with these values the hinge sets no motor parameters (its condition is a force above 0) and
the other kinds set maximum force 0 and velocity 0 [SR-B6c, J7-P1b]. So a joint has no motor until something sets
one.

**Setting a motor on a made joint.** An axis's maximum force and velocity, set while the joint is made (the
scripts' `set_max_force_and_velocity`, `Y` 5.3; its waking of the shell: `resting`), go at once to [J7-M1]:

| Kind | Axis 0 | Axis 1 | Axis 2 |
|---|---|---|---|
| hinge | its motor | — | — |
| two-axis hinge | its first axis's motor | its second axis's motor | — |
| three-axis joint | the angular motor's axis 0 | its axis 1 | its axis 2 |
| slider | the slide's motor | the turn's motor | — |

**What a motor does** (public 0.5.0) [J7-M1c]: while the maximum force is above 0 and the axis is not at a stop,
the motor row drives the bodies' relative velocity about (or along) the axis toward the set velocity, with a force
or torque of at most the maximum force. With velocity 0 it resists relative motion up to the maximum force:
this is a **joint's friction**. The bone data's friction field is not read (`bone` 4) [J7-M1b], so no joint gets
friction from it. Which game behaviours set joint motors besides the scripts (`Y` 5.3) and the vehicles' wheels
(section 5: velocity 0, force 0 on a wheel's second axis) is **unestablished** here (**believed**: ragdolls, PH-15,
by the keys of `scope` 1.3).

## 5. Vehicles' door and wheel joints

For a vehicle (`[car_definition]` of the model's user data, PH-21) [J7-V1, J7-V1b, J7-V1c]:

- **A door** (a bone of `doors`): when the shell has no joint for the bone, the door is not set up (**believed**:
  the shell keeps a joint only for bones whose joint it made). When it has one, the joint's library joint must be
  a **hinge** (library type 2), else a failed check with the message "Wrong door joint!!! Only simple joint valid
  for a door and only one axis can be active, check other axes are zerro limited !!!" (fatal, `console-log` 3.8).
  Then the hinge's anchor and axis are read (their use: PH-21). A bone-data joint is a hinge only for joint type 2
  with two or three axes of equal limits (`bone` 3.2).
- **A wheel** (a bone of `driving_wheels`, `steering_wheels` or `breaking_wheels`): the bone must have an element,
  else the failed check "No Element was created for wheel. Check collision is set"; a joint, else "No wheel joint
  was set for a wheel"; and the joint must be a **hinge-2** (library type 6), else "No wheel join was set for a
  wheel, only wheel-joint valid!!!" (each fatal, `console-log` 3.8). So a wheel bone must be of joint type 3
  (section 1). The wheel's second axis then gets velocity 0 and maximum force 0 (no motor; the rest is PH-21).

In the data, 11 models have `[car_definition]` in their user data; all 25 listed door bones have joint type 0
(rigid: no joint of their own), and all 56 distinct listed wheel bones have joint type 3 and a used shape [J7-V2].
`spawns\all.spawn` uses two of them, `physics\vehicles\btr\veh_btr_u_01` (1 record) and
`physics\vehicles\btr\veh_btr_script_u_01` (5), both of class `SCRPTCAR` [J7-V2]. So no shipped door is set up
(**believed**, as above) and every shipped wheel passes its checks.

## 6. A hinge whose first element is fixed

### 6.1 What the library is given

For a hinge whose first element is fixed the game passes **no first body** and the **negated axis** to the
library (2.1, 2.3) [SR-B7]; the stops passed are the bone's limits unchanged, whatever the first element
[SR-B7d].

### 6.2 What the library does with it

In the library (public 0.5.0, unchanged here, `library` 5.1) attaching with no first body makes the second
body **body 1** and marks the joint reversed [SR-P1]. The stops and the motor act on the angle of body 1 about
the axis as stored in body 1's frame; the angle getter returns that angle negated [SR-P1].

### 6.3 What that gives (derived from SR-P1, SR-B7, SR-B7c, SR-B7d)

With φ the second element's rotation about the bone data's hinge axis (`bone` 3.2: the bone's y axis),
measured from its pose when the hinge was made (φ = 0), right-handed about that axis as built, and the bone's
limits *lo* … *hi*:

- the stops act on −φ: the body turns only within φ = −*hi* … −*lo* (as it would if the fixed body were body 1:
  the negated axis cancels the swap);
- a motor velocity *v* drives φ at −*v*;
- the scripts' hinge angle (`get_axis_angle`, `Y` 5.4) is φ; the scripts' limits for such a hinge come back
  negated and swapped, (−*hi*, −*lo*), because its first element is fixed [SR-B7c], matching the reversed getter.

For the other kinds with a fixed first element, what the library makes of the swapped bodies is public 0.5.0's
(`library` 5.1); it is not worked out here (**unestablished**).

## 7. Worked example: the trader's door

The door's model `door_trader.ogf` [SR-D2b]: root `link` (no shape, rigid), `door` (box, joint type 2, a hinge),
`lock` (no physics). The door's joint is a hinge made with the root's element (fixed, `shells` 3.5) as its first
element and the door's as its second [SR-B6]; so it joins the door's body to the static environment (2.1). Its
limits are −1.9199 … 0 [SR-B7d]. Its spring and damping are 1 and 1 and the limit spring and damping factors of
its axis (the bone's y axis) 1 and 1 [TD-J1], so its stops' error reduction and mixing are *E* and *C*, as stiff as
the world (`bone` 3.3), and its CFM parameter is *C* (section 3.1). By 6.3:

- the door turns only within φ = 0 … 1.9199;
- the door scheme's closing motor (velocity +1, `Y` 11) drives the door toward φ = 0, its opening motor
  (velocity −3) toward 1.9199; while a motor is set its row's mixing is *C* (3.3);
- the scripts' hinge angle runs from 0 to 1.9199, and the scripts' limits come back as (−0, 1.9199) (`Y` 11,
  step 3);
- the hinge has no motor until the scheme sets one (section 4).

So the door scheme's "closed" test (angle ≤ the low value received, −0, `Y` 11, step 5) holds only when φ ≤ 0: at
the pose the hinge was made in, or pressed past it by the motor within the stop's softness; not "at any angle
between the stops". That φ = 0 is the placed pose is **believed** (section 9).

## 8. Corrections to approved specifications

- `bone` 3.1 (the table: ball, "spring and damping apply") and 3.3 ("Spring and damping scale the stiffness of the
  joint (its error reduction and constraint-force mixing …)"): spring and damping set only the mixing of the
  joint's motor rows and, for the two-axis hinge, its suspension's error reduction and mixing; a ball has no
  parameters, so they do nothing on a ball; all other rows use the world's *E* and *C* (section 3.3).
- `bone` 3.1 (type 5, "with rotation about the same axis limited by the y limits"): the library's slider holds all
  rotation about the slide axis, so the turning limits allow no turning (2.3, **believed** as stated there).
- `bone` 3.1 (**believed**: the slider's axis is the z axis of the first body's frame): established, with the
  case of a fixed first element (2.3).
- `bone` 3.2 (**Disputed in review**: the three-axis joint's second axis): established in 2.3, the cross product of
  its third and first axes, normalised, recomputed each step.
- `Y` 5.5: the anchor and axis setters called "global" give their values in the shell's transform, not the world
  (2.2, 2.3).
- `shells` 3.3, "Which bodies a joint joins": it holds for every kind and for both elements (2.1); this spec is its
  home (the gap noted in the review of this spec's first version).

## 9. Unestablished and believed

- What the library makes of the swapped bodies of a ball, two-axis hinge, three-axis joint or slider whose first
  element is fixed (6.3).
- Which game behaviours other than the scripts and the vehicles' wheels set joint motors (section 4).
- The use of the angle the scripts' `set_limits` stores with an axis's limits (`Y` 5.2).
- **Believed**: that φ = 0 is the door's placed pose (section 7); that a hinge or three-axis axis without limits is
  in practice free (3.2); that the slider's angular motor adds no effective row (2.3); that a door bone without a
  joint of its own has no joint in the shell, so no shipped door is set up (section 5); that ragdolls set joint
  motors (section 4).

## 10. Provenance

- Date: 2026-12-02 (first version 2026-11-27).
- Edition: S.T.A.L.K.E.R.: Shadow of Chernobyl, Russian edition (GOG), archives `gamedata.db0` …
  `gamedata.dbd` (merged view); binaries `bin\xrGame.dll`, `bin\ode.dll`.
- Data examined: every `.ogf` model's bone physics data and user data (the joint types, limits, spring and damping;
  the vehicles' `[car_definition]`), the records of `spawns\all.spawn` (their visuals and classes), the trader's
  door's model; public ODE 0.5.0's sources (parameter numbers, the limit and motor rows, the stop rules, the hinge-2
  suspension rows, the angular motor's Euler mode, the slider's rows, the attach rule, the hinge angle).
- Analysis: static analysis of `bin\xrGame.dll` (headless decompilation and instruction listings with Ghidra) of
  the joints' creation per kind, their stored anchor, axes, limits, softness and motors and what is handed to the
  library, the stop keeping, the motor setters, the vehicles' door and wheel set-up, and the joints' defaults; of
  `bin\ode.dll` (disassembly and its constants) for the single-precision comparison of stops with π; constants
  read from the binaries. No execution or debugging; the game was not run. The checks in `checks/physics-joints/`
  reproduce every fact.
- No leaked source code, derived projects or third-party documentation of the engine were used.
