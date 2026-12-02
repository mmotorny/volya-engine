// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The first-person model (docs/behavior/hud-first-person-model.md, HUD 26,
//! cited by section): what a hud item reads for it (1.1), the record of a
//! hud section with its offset matrix *O* (1.2), the per-item hud state
//! (1.3) and its marks (2), the motions it starts (3), the placement
//! update with the inertia step (4) and whether the item's model is drawn
//! (5.2). The model instance, its tracks update and the drawing are the
//! level's and the renderer's.
//!
//! Matrices are row-vector (a point **p** is mapped by [**p** 1] · *M*).

use std::io;
use std::sync::Arc;

use crate::character::inventory::Inventory;
use crate::config::{Config, value};
use crate::weapons::Played;

/// A row-vector 4 × 4 matrix.
pub type Mat4 = [[f32; 4]; 4];
pub type Vec3 = [f32; 3];

pub const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Degrees to radians as 1.2 multiplies them: f32(π / 180).
const RADIANS: f32 = 0.017_453_292;

/// The limit |**L**|² must exceed for step 1 of the inertia step (4.2).
const TINY: f32 = 1.175_494_4e-38;

/// What a hud section gives its record (1.2) and its items (1.1 step 2).
#[derive(Clone, Debug, PartialEq)]
pub struct HudRecord {
    /// The hud section's name.
    pub section: String,
    /// `visual`: the model file `meshes\<visual>.ogf`.
    pub visual: String,
    /// The offset matrix *O* of `position` and `orientation`.
    pub offset: Mat4,
    /// `allow_inertion` (true when absent): each item reads it from its
    /// hud section, so every item of one hud section has the same.
    pub allow_inertion: bool,
}

impl HudRecord {
    /// The record of hud section `section` (1.2): `position`,
    /// `orientation` and `visual` required (a missing key is a reading
    /// error), `allow_inertion` read when present (1.1 step 2).
    // TODO(#1752): the points of shot-effects.md 2.4.
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let position = value::floats::<3>(s.read("position")?);
        let orientation = value::floats::<3>(s.read("orientation")?);
        let visual = s.read("visual")?.to_owned();
        let allow_inertion = s.get("allow_inertion").flatten().is_none_or(value::bool);
        Ok(Self {
            section: section.to_owned(),
            visual,
            offset: offset_matrix(position, orientation),
            allow_inertion,
        })
    }
}

/// The hud section an item section names (1.1 step 1): its `hud`, `None`
/// without it.
pub fn hud_section<'a>(system: &'a Config, section: &str) -> Option<&'a str> {
    system.get(section, "hud").flatten()
}

/// The offset matrix *O* (1.2) of position **t** and `orientation`
/// `degrees`: each angle times f32(π / 180) gives *a*, *b*, *c*; the
/// rotation is Rz(−*c*) · Rx(−*b*) · Ry(−*a*), the translation **t**.
pub fn offset_matrix(t: Vec3, degrees: Vec3) -> Mat4 {
    let [a, b, c] = degrees.map(|d| d * RADIANS);
    let (sa, ca) = a.sin_cos();
    let (sb, cb) = b.sin_cos();
    let (sc, cc) = c.sin_cos();
    [
        [
            cc * ca - sc * sa * sb,
            -sc * cb,
            sc * ca * sb + cc * sa,
            0.0,
        ],
        [cc * sa * sb + sc * ca, cc * cb, sc * sa - cc * ca * sb, 0.0],
        [-cb * sa, sb, cb * ca, 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// The player's camera matrix *C* (4.1): rows right **r**₀, up **r**₁,
/// direction **d**, position **c**.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraFrame {
    pub right: Vec3,
    pub up: Vec3,
    pub direction: Vec3,
    pub position: Vec3,
}

impl CameraFrame {
    /// The camera frame of matrix `m`'s rows.
    pub fn of(m: &Mat4) -> Self {
        let row = |r: usize| [m[r][0], m[r][1], m[r][2]];
        Self {
            right: row(0),
            up: row(1),
            direction: row(2),
            position: row(3),
        }
    }

    /// *C* as a matrix.
    pub fn matrix(&self) -> Mat4 {
        let row = |v: Vec3, w: f32| [v[0], v[1], v[2], w];
        [
            row(self.right, 0.0),
            row(self.up, 0.0),
            row(self.direction, 0.0),
            row(self.position, 1.0),
        ]
    }
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a` + `k` · `b`.
fn add_scaled(a: Vec3, k: f32, b: Vec3) -> Vec3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

/// The pitch *p* of direction `d` (4.2 step 3).
pub fn pitch(d: Vec3) -> f32 {
    const SMALL: f32 = 1e-7;
    let [x, y, z] = d;
    let vertical = || {
        if y <= 0.0 {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        }
    };
    if x.abs() >= SMALL || z.abs() >= SMALL {
        let h = (x * x + z * z).sqrt();
        if h >= SMALL {
            (y / h).atan()
        } else {
            vertical()
        }
    } else if y.abs() >= SMALL {
        vertical()
    } else {
        0.0
    }
}

/// The **trailing direction** **L** of the inertia step (4.2): one value
/// for the whole program, shared by every item, (0, 0, 0) at its start.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Inertia {
    pub trailing: Vec3,
}

impl Inertia {
    /// The inertia step (4.2) on camera `c` with display frame time
    /// `dt_f`: the position moved, the rows **r**₀, **r**₁, **d** kept.
    pub fn step(&mut self, c: &mut CameraFrame, dt_f: f32) {
        let d = c.direction;
        let l = self.trailing;
        // Step 1. With |L|² not above the limit, L is zero here (believed,
        // section 8), for which either outcome is the same.
        let length2 = dot(l, l);
        if length2 > TINY {
            let n = length2.sqrt();
            let normal = [l[0] / n, l[1] / n, l[2] / n];
            if dot(normal, d) < 1e-5 {
                self.trailing = cross(d, cross(l, d));
            }
        }
        // Step 2.
        let l = self.trailing;
        let e = [d[0] - l[0], d[1] - l[1], d[2] - l[2]];
        self.trailing = add_scaled(l, dt_f * 5.0, e);
        c.position = add_scaled(c.position, -0.05, e);
        // Steps 3 and 4.
        let p = pitch(d);
        let offset = add_scaled(
            add_scaled(
                [
                    -0.017 * c.right[0],
                    -0.017 * c.right[1],
                    -0.017 * c.right[2],
                ],
                -0.012,
                c.up,
            ),
            -0.02,
            d,
        );
        c.position = add_scaled(c.position, p, offset);
    }
}

/// `a` · `b`, row-vector.
pub fn multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// A hud item's own hud state (1.3), its marks (2) and what it starts on
/// the model instance (3).
#[derive(Clone, Debug, PartialEq)]
pub struct HudState {
    /// The hidden mark: the model is not drawn while it is set (5.2).
    pub hidden: bool,
    /// The active mark: motions are started (and the tracks advanced) only
    /// while it is set.
    pub active: bool,
    /// Where the model is drawn, *H* (4).
    pub transform: Mat4,
    /// The first-person flag (shot-effects.md 3.1).
    pub first_person: bool,
    /// The draw flag: weapons only change it (5.2).
    pub draw: bool,
    /// The inertia switch (weapon-zoom.md 4).
    pub inertia: bool,
    /// The record of its hud section, once read; without it nothing is
    /// placed.
    pub record: Option<Arc<HudRecord>>,
    /// The motions started on the model instance and not yet taken by
    /// the level, in their order.
    started: Vec<Played>,
}

impl Default for HudState {
    fn default() -> Self {
        Self::new()
    }
}

impl HudState {
    /// The state at creation (1.3): hidden, not active, *H* the identity,
    /// the first-person flag clear, the draw flag and the inertia switch
    /// set.
    pub fn new() -> Self {
        Self {
            hidden: true,
            active: false,
            transform: IDENTITY,
            first_person: false,
            draw: true,
            inertia: true,
            record: None,
            started: Vec::new(),
        }
    }

    /// Taken by a holder (2): the first-person flag cleared, the active
    /// mark set when `view_player` (the holder is the player and the
    /// level's current view object), else cleared.
    pub fn taken(&mut self, view_player: bool) {
        self.first_person = false;
        self.active = view_player;
    }

    /// Leaving the holder (2): the first-person flag and the active mark
    /// cleared; a weapon's model is marked hidden (`weapon`).
    pub fn left_holder(&mut self, weapon: bool) {
        self.first_person = false;
        self.active = false;
        if weapon {
            self.hidden = true;
        }
    }

    /// Going offline (2): the first-person flag and the active mark
    /// cleared (the item disarms its end report).
    pub fn offline(&mut self) {
        self.first_person = false;
        self.active = false;
    }

    /// A motion played with its end report (2, 3; weapon-states.md 3.2):
    /// the hidden mark cleared first, whether or not active; the motion
    /// started on the model instance only while active.
    pub fn play(&mut self, motion: &str, mixing: bool) {
        self.hidden = false;
        if self.active {
            self.started.push(Played {
                motion: motion.to_owned(),
                mixing,
            });
        }
    }

    /// The motions started since last taken, in their order.
    pub fn take_started(&mut self) -> Vec<Played> {
        std::mem::take(&mut self.started)
    }

    /// The motions started and not yet taken.
    pub fn started(&self) -> &[Played] {
        &self.started
    }

    /// The **placement update** (4.1) in a client update, the item in its
    /// hidden state when `in_hidden_state`, its holder the player when
    /// `camera` is given (the player's camera matrix *C*): with the
    /// first-person flag set, the flag is cleared in the hidden state (the
    /// update goes on); for the player's item the inertia step (4.2)
    /// changes *C* when allowed, then `aim` (weapon-zoom.md 5 – 6; none
    /// for grenades and the bolt), then *H* := *O* · *C*. Without its
    /// record read yet, neither the inertia step nor *H* is computed
    /// (nothing draws it then). Whether the player's placement ran (and
    /// with it `aim`).
    pub fn place(
        &mut self,
        in_hidden_state: bool,
        camera: Option<CameraFrame>,
        inertia: &mut Inertia,
        dt_f: f32,
        aim: impl FnOnce(&mut CameraFrame),
    ) -> bool {
        if !self.first_person {
            return false;
        }
        if in_hidden_state {
            self.first_person = false;
        }
        let Some(mut c) = camera else { return false };
        let record = self.record.as_ref();
        if record.is_some_and(|r| r.allow_inertion) && self.inertia {
            inertia.step(&mut c, dt_f);
        }
        aim(&mut c);
        if let Some(r) = record {
            self.transform = multiply(&r.offset, &c.matrix());
        }
        true
    }

    /// Whether the model instance is submitted with *H* when the item is
    /// drawn in first-person mode (5.2): the first-person flag set, the
    /// hidden mark clear, the item not in its hidden state and the draw
    /// flag set. (Otherwise its world model would be drawn, which the
    /// player's attachable items never are: nothing.)
    pub fn shown(&self, in_hidden_state: bool) -> bool {
        self.record.is_some() && self.first_person && !self.hidden && !in_hidden_state && self.draw
    }
}

impl Inventory {
    /// The placement updates (4.1) of the player's items' first-person
    /// models, in their client updates' order (the weapons', then the
    /// grenades' and the bolt's, each in inventory order), with the
    /// player's camera `camera`, its aiming flag `aiming` and the display
    /// frame time `dt_f`. A weapon's aim step (weapon-zoom.md 5) changes
    /// *C* there: its aim offset (6) applied with the zoom progress *k*
    /// while aiming or *k* > 0, then *k* moved.
    pub fn place_first_person_models(
        &mut self,
        camera: CameraFrame,
        aiming: bool,
        inertia: &mut Inertia,
        dt_f: f32,
    ) {
        let weapons = (0..self.items.len()).filter(|&k| self.items[k].weapon.is_some());
        let throwables = (0..self.items.len())
            .filter(|&k| self.items[k].weapon.is_none() && self.items[k].throwable.is_some());
        let order: Vec<usize> = weapons.chain(throwables).collect();
        for k in order {
            let item = &mut self.items[k];
            let hidden = item.in_hidden_state();
            let addons = crate::weapons::addons_of(&item.state);
            if let Some(w) = item.weapon.as_mut() {
                let (offset, progress) = (w.aim_offset(addons).copied(), w.zoom_progress);
                let aim = |c: &mut CameraFrame| {
                    if let Some(a) = offset.filter(|_| aiming || progress > 0.0) {
                        *c = CameraFrame::of(&a.apply(c.matrix(), progress));
                    }
                };
                if w.hud.place(hidden, Some(camera), inertia, dt_f, aim) {
                    w.aim_step(aiming, dt_f);
                }
            } else if let Some(hud) = item.hud_mut() {
                hud.place(hidden, Some(camera), inertia, dt_f, |_| {});
            }
        }
    }
}

#[cfg(test)]
mod tests;
