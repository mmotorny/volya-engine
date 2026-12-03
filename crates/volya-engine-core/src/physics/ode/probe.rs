// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The probing body of the search for a free place
//! (docs/behavior/item-physics.md 5.3.1, cited by section): one body of
//! total mass 1 with one box geometry of material 0, class word 0x4
//! (physics-contacts.md 1.3), whose geometry's contact callback records
//! the depth of the contacts it sees, summed or the deepest; its linear
//! speed limit, applied by stepping its body alone (physics-library.md
//! 4.4); and its post-step work. Also the search's limiting of a velocity
//! and the state it keeps of a body and gives back, which the other kinds
//! of object use too.

use super::collide::{Draft, Geom};
use super::{
    BodyId, DMass, DxBody, GroupId, Grouped, OdeSolver, Real, dBodyCreate, dBodyGetPosition,
    dBodySetGravityMode, dBodySetMass, dBodySetPosition, dMassSetSphereTotal,
};
use crate::collision::geometry::Vec3;
use crate::physics::contacts::level::LevelState;
use crate::physics::contacts::{self, Bounds, Class, class};
use crate::physics::shell::Shape;
use crate::physics::{Kind, Object, Params};

unsafe extern "C" {
    fn dBodySetRotation(b: *mut DxBody, r: *const Real);
    fn dBodyGetRotation(b: *mut DxBody) -> *const Real;
    fn dBodySetLinearVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetAngularVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyGetLinearVel(b: *mut DxBody) -> *const Real;
    fn dBodyGetAngularVel(b: *mut DxBody) -> *const Real;
    fn dBodyAddForce(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyEnable(b: *mut DxBody);
    fn dBodyDisable(b: *mut DxBody);
    fn dBodyIsEnabled(b: *mut DxBody) -> std::ffi::c_int;
    fn dxStepBody(b: *mut DxBody, h: Real);
    #[cfg(test)]
    fn dBodyGetMass(b: *mut DxBody, m: *mut DMass);
}

/// The radius of the sphere whose mass, adjusted to 1, the probe gets.
const MASS_RADIUS: f32 = 100_000.0;
/// The factor a contact's friction is multiplied by in the search's
/// steps: a stored value no code writes (believed 0).
const FRICTION_FACTOR: f32 = 0.0;
/// The soft ERP and CFM of the search steps' contacts.
const SOFT_ERP: f32 = 1.0;
const SOFT_CFM: f32 = 1e-10;

/// How the probe's contact callback records a contact's depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recording {
    /// Adds it to the recorded depth (item 2: the start depth).
    Sum,
    /// Keeps the deepest, and makes the contact frictionless and stiff
    /// (item 4).
    Deepest,
}

/// The probing body in a group of its own.
#[derive(Debug)]
pub struct OdeProbe {
    serial: u64,
    group: GroupId,
    body: *mut DxBody,
    half_size: Vec3,
    level: LevelState,
    bounds: Option<Bounds>,
    recording: Recording,
    depth: f32,
    /// The last finite value of each component of its position and
    /// velocity.
    finite: [Vec3; 2],
}

fn vec(p: *const Real) -> Vec3 {
    // SAFETY: ODE returns a live dVector3.
    let v = unsafe { std::slice::from_raw_parts(p, 3) };
    [v[0], v[1], v[2]]
}

/// Limiting a velocity (5.3.1): `u` above its limit `m` (|**u**| > `m`)
/// becomes **u** · (1 / (|**u**| / `m`)); `None` when not above it.
pub fn limited(u: Vec3, m: f32) -> Option<Vec3> {
    let n = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    (n > m).then(|| {
        let k = 1.0 / (n / m);
        u.map(|c| c * k)
    })
}

/// The linear limit `l` of the probe and of a character body after a step
/// of `h` (5.3.1): above it, the body's velocity set to **v**′ − **v** and
/// its angular velocity to 0, the body alone stepped by `h`, its velocity
/// then **v**′. Whether it was above.
///
/// # Safety
/// The body must live.
pub(super) unsafe fn limit_linear(body: *mut DxBody, l: f32, h: f32) -> bool {
    // SAFETY: the caller's.
    unsafe {
        let v = vec(dBodyGetLinearVel(body));
        let Some(lv) = limited(v, l) else {
            return false;
        };
        let d: Vec3 = std::array::from_fn(|i| lv[i] - v[i]);
        dBodySetLinearVel(body, d[0], d[1], d[2]);
        dBodySetAngularVel(body, 0.0, 0.0, 0.0);
        dxStepBody(body, h);
        dBodySetLinearVel(body, lv[0], lv[1], lv[2]);
    }
    true
}

/// A shell element's limits after a step of `h` (5.3.1): its linear
/// velocity limited by `l` and its angular velocity by `a`; when either
/// was above its limit, both set to (limited − present), the body alone
/// stepped by `h`, both then set to the limited values. Whether either
/// was above.
///
/// # Safety
/// The body must live.
pub(super) unsafe fn limit_both(body: *mut DxBody, l: f32, a: f32, h: f32) -> bool {
    // SAFETY: the caller's.
    unsafe {
        let (v, w) = (vec(dBodyGetLinearVel(body)), vec(dBodyGetAngularVel(body)));
        let (lv, lw) = (limited(v, l), limited(w, a));
        if lv.is_none() && lw.is_none() {
            return false;
        }
        let (lv, lw) = (lv.unwrap_or(v), lw.unwrap_or(w));
        let dv: Vec3 = std::array::from_fn(|i| lv[i] - v[i]);
        let dw: Vec3 = std::array::from_fn(|i| lw[i] - w[i]);
        dBodySetLinearVel(body, dv[0], dv[1], dv[2]);
        dBodySetAngularVel(body, dw[0], dw[1], dw[2]);
        dxStepBody(body, h);
        dBodySetLinearVel(body, lv[0], lv[1], lv[2]);
        dBodySetAngularVel(body, lw[0], lw[1], lw[2]);
    }
    true
}

/// What the search gives back of a kept element state (5.3.1 items 4.5,
/// 5): its body's linear and angular velocity and on/off state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeptBody {
    pub linear: Vec3,
    pub angular: Vec3,
    pub on: bool,
}

impl KeptBody {
    /// Body `body`'s, as it is.
    ///
    /// # Safety
    /// The body must live.
    pub(super) unsafe fn of(body: *mut DxBody) -> Self {
        // SAFETY: the caller's.
        unsafe {
            Self {
                linear: vec(dBodyGetLinearVel(body)),
                angular: vec(dBodyGetAngularVel(body)),
                on: dBodyIsEnabled(body) != 0,
            }
        }
    }

    /// Its velocities written to body `body`, and, with `on_off`, its
    /// on/off state.
    ///
    /// # Safety
    /// The body must live.
    pub(super) unsafe fn write(&self, body: *mut DxBody, on_off: bool) {
        let (v, w) = (self.linear, self.angular);
        // SAFETY: the caller's.
        unsafe {
            dBodySetLinearVel(body, v[0], v[1], v[2]);
            dBodySetAngularVel(body, w[0], w[1], w[2]);
            if on_off {
                if self.on {
                    dBodyEnable(body);
                } else {
                    dBodyDisable(body);
                }
            }
        }
    }
}

impl OdeSolver {
    /// Item 2: a probing body at `centre`, rotated like `axes` (the rows
    /// of a transform's rotation: its axes in the world), a box of the
    /// full `lengths`, switched on, its gravity on (as every body is made,
    /// physics-world.md 1.4), recording the sum of depths.
    pub fn add_probe(&mut self, centre: Vec3, axes: [Vec3; 3], lengths: Vec3) -> OdeProbe {
        let group = self.add_group();
        let world = self.group_mut(group.0).world;
        let mut r = [0.0; 12];
        for i in 0..3 {
            for j in 0..3 {
                r[i * 4 + j] = axes[j][i];
            }
        }
        let mut m = DMass::default();
        // SAFETY: the world is this solver's and live; `r` is a dMatrix3.
        let body = unsafe {
            let body = dBodyCreate(world);
            dMassSetSphereTotal(&mut m, 1.0, MASS_RADIUS);
            dBodySetMass(body, &m);
            dBodySetPosition(body, centre[0], centre[1], centre[2]);
            dBodySetRotation(body, r.as_ptr());
            body
        };
        let g = self.group_mut(group.0);
        g.own.push(body);
        g.bodies += 1;
        self.bodies.insert(BodyId(body), group);
        let mut p = OdeProbe {
            serial: self.serial,
            group,
            body,
            half_size: lengths.map(|l| 0.5 * l),
            level: LevelState::default(),
            bounds: None,
            recording: Recording::Sum,
            depth: 0.0,
            finite: [centre, [0.0; 3]],
        };
        p.read();
        p
    }

    /// Removes a probe with its group.
    pub fn delete_probe(&mut self, probe: OdeProbe) {
        if probe.serial == self.serial {
            self.remove_group(probe.group);
        }
    }
}

impl OdeProbe {
    /// Its box where its body holds it.
    fn shape(&self) -> Shape {
        // SAFETY: the body lives while its group does; a dMatrix3.
        let (centre, r) = unsafe {
            (
                vec(dBodyGetPosition(self.body)),
                std::slice::from_raw_parts(dBodyGetRotation(self.body), 12),
            )
        };
        Shape::Box {
            axes: std::array::from_fn(|k| [r[k], r[4 + k], r[8 + k]]),
            centre,
            half_size: self.half_size,
        }
    }

    /// Its box's bounds read again.
    fn read(&mut self) {
        self.bounds = Some(contacts::bounds(&self.shape()));
    }

    /// Its body's position.
    pub fn position(&self) -> Vec3 {
        // SAFETY: the body lives while its group does.
        vec(unsafe { dBodyGetPosition(self.body) })
    }

    /// Its body's linear velocity.
    pub fn velocity(&self) -> Vec3 {
        // SAFETY: the body lives while its group does.
        vec(unsafe { dBodyGetLinearVel(self.body) })
    }

    /// Sets its body's linear velocity.
    pub fn set_velocity(&mut self, v: Vec3) {
        // SAFETY: the body lives while its group does.
        unsafe { dBodySetLinearVel(self.body, v[0], v[1], v[2]) };
    }

    /// The recorded depth, set to 0, its callback recording by `recording`.
    pub fn record(&mut self, recording: Recording) {
        self.recording = recording;
        self.depth = 0.0;
    }

    /// The recorded depth.
    pub fn depth(&self) -> f32 {
        self.depth
    }

    /// The probe's use of the linear limit `l` after a step of `h`
    /// ([`limit_linear`]).
    pub fn limit(&mut self, l: f32, h: f32) {
        // SAFETY: the body lives while its group does.
        if unsafe { limit_linear(self.body, l, h) } {
            self.read();
        }
    }
}

impl Grouped for OdeProbe {
    fn group(&self) -> GroupId {
        self.group
    }

    fn class(&self) -> Class {
        Class {
            word: class::DYNAMIC,
            group: 0,
        }
    }

    fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    fn geometries(&self, solver: &OdeSolver, out: &mut Vec<Geom>) {
        if solver.live(self.serial, self.group) {
            out.push(Geom {
                shape: self.shape(),
                body: Some(BodyId(self.body)),
                material: 0,
                meets_level: true,
            });
        }
    }

    fn level_state(&mut self, _geom: usize) -> Option<&mut LevelState> {
        Some(&mut self.level)
    }

    /// Item 4.2 and 4.4: a contact still made, neither of whose materials
    /// is pass-through, recorded.
    fn geometry_contact(&mut self, _geom: usize, _first: bool, d: &mut Draft) {
        if !d.made || d.pass_through.0 || d.pass_through.1 {
            return;
        }
        let depth = d.contact.depth;
        match self.recording {
            Recording::Sum => self.depth += depth,
            Recording::Deepest => {
                if depth > self.depth {
                    self.depth = depth;
                }
                let s = &mut d.contact.surface;
                s.mu *= FRICTION_FACTOR;
                s.soft_erp = SOFT_ERP;
                s.soft_cfm = SOFT_CFM;
            }
        }
    }

    fn wake(&mut self, solver: &OdeSolver) {
        if solver.live(self.serial, self.group) {
            // SAFETY: the body lives while its group does.
            unsafe { dBodyEnable(self.body) };
        }
    }
}

impl Object for OdeProbe {
    fn kind(&self) -> Kind {
        Kind::Shell
    }

    fn has_geometry(&self) -> bool {
        true
    }

    fn height(&self) -> f32 {
        self.position()[1]
    }

    fn set_gravity(&mut self, on: bool) {
        // SAFETY: the body lives while its group does.
        unsafe { dBodySetGravityMode(self.body, std::ffi::c_int::from(on)) };
    }

    fn add_force(&mut self, force: Vec3) {
        // SAFETY: the body lives while its group does.
        unsafe { dBodyAddForce(self.body, force[0], force[1], force[2]) };
    }

    fn pre_step(&mut self, _: &Params) {}

    /// Its post-step work: its rotation the identity and its angular
    /// velocity 0; a component of its position or velocity that is not a
    /// finite number replaced by the last finite one kept. It never rests.
    fn post_step(&mut self, _: &Params) -> bool {
        const IDENTITY: [Real; 12] = [
            1.0, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0,
        ];
        let (mut p, mut v) = (self.position(), self.velocity());
        for (now, kept) in [&mut p, &mut v].into_iter().zip(&mut self.finite) {
            for (c, k) in now.iter_mut().zip(kept.iter_mut()) {
                if c.is_finite() {
                    *k = *c;
                } else {
                    *c = *k;
                }
            }
        }
        // SAFETY: the body lives while its group does.
        unsafe {
            dBodySetRotation(self.body, IDENTITY.as_ptr());
            dBodySetAngularVel(self.body, 0.0, 0.0, 0.0);
            dBodySetPosition(self.body, p[0], p[1], p[2]);
            dBodySetLinearVel(self.body, v[0], v[1], v[2]);
        }
        self.read();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXES: [Vec3; 3] = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];

    fn shape(p: &OdeProbe, solver: &OdeSolver) -> Geom {
        let mut geoms = Vec::new();
        p.geometries(solver, &mut geoms);
        let [g] = geoms[..] else { panic!("{geoms:?}") };
        g
    }

    #[test]
    fn made_as_the_search_needs() {
        let mut solver = OdeSolver::new();
        let p = solver.add_probe([1.0, 2.0, 3.0], AXES, [0.2, 0.4, 0.6]);
        assert_eq!(p.position(), [1.0, 2.0, 3.0]);
        assert_eq!(p.class().word, class::DYNAMIC);
        let g = shape(&p, &solver);
        assert_eq!(g.material, 0);
        assert!(g.meets_level);
        let Shape::Box {
            axes, half_size, ..
        } = g.shape
        else {
            panic!("{g:?}")
        };
        // Through the library's quaternion: within its rounding.
        let near = (0..3).all(|i| (0..3).all(|j| (axes[i][j] - AXES[i][j]).abs() < 1e-6));
        assert!(near, "{axes:?}");
        assert_eq!(half_size, [0.1, 0.2, 0.3]);
        let mut m = DMass::default();
        // SAFETY: the probe's body lives.
        unsafe { dBodyGetMass(p.body, &mut m) };
        assert_eq!(m.mass, 1.0);
        // item-physics.md 5.3.1: the item search's probe keeps its gravity
        // (physics-world.md 1.4: only an explosive's search switches it).
        assert!(super::super::body_gravity(p.body));
        solver.delete_probe(p);
    }

    #[test]
    fn the_limit_moves_it_as_if_at_the_limited_speed() {
        let mut solver = OdeSolver::new();
        let mut p = solver.add_probe([0.0; 3], AXES, [0.2; 3]);
        // Not above the limit: nothing.
        p.set_velocity([3.0, 0.0, 4.0]);
        p.limit(5.0, 0.01);
        assert_eq!((p.position(), p.velocity()), ([0.0; 3], [3.0, 0.0, 4.0]));
        // Above: stepped alone by (v′ − v) · h, then at v′.
        p.limit(2.5, 0.01);
        let v = p.velocity();
        assert!(
            (v[0] - 1.5).abs() < 1e-6 && (v[2] - 2.0).abs() < 1e-6,
            "{v:?}"
        );
        let at = p.position();
        assert!(
            (at[0] + 0.015).abs() < 1e-6 && (at[2] + 0.02).abs() < 1e-6,
            "{at:?}"
        );
    }

    #[test]
    fn limiting_a_velocity() {
        assert_eq!(limited([3.0, 0.0, 4.0], 5.0), None);
        assert_eq!(limited([3.0, 0.0, 4.0], 6.0), None);
        let u = limited([3.0, 0.0, 4.0], 2.5).unwrap();
        assert!(
            (u[0] - 1.5).abs() < 1e-6 && (u[2] - 2.0).abs() < 1e-6,
            "{u:?}"
        );
    }

    #[test]
    fn an_elements_limits_step_it_as_if_at_the_limited_velocities() {
        let mut solver = OdeSolver::new();
        let p = solver.add_probe([0.0; 3], AXES, [0.2; 3]);
        // SAFETY: the probe's body lives.
        let state = |b| unsafe { KeptBody::of(b) };
        // SAFETY: as above.
        unsafe {
            dBodySetLinearVel(p.body, 3.0, 0.0, 4.0);
            dBodySetAngularVel(p.body, 0.0, 1.0, 0.0);
            // Neither above: nothing.
            assert!(!limit_both(p.body, 5.0, 1.0, 0.01));
            let k = state(p.body);
            assert_eq!((k.linear, k.angular), ([3.0, 0.0, 4.0], [0.0, 1.0, 0.0]));
            // Only the angular one above: both set to their limited
            // values, the linear one as it was; the body stepped by
            // (limited − present) · h, so not moved.
            assert!(limit_both(p.body, 5.0, 0.5, 0.01));
            let k = state(p.body);
            assert_eq!(k.linear, [3.0, 0.0, 4.0]);
            assert!((k.angular[1] - 0.5).abs() < 1e-6, "{k:?}");
            assert_eq!(p.position(), [0.0; 3]);
            // The linear one above too.
            assert!(limit_both(p.body, 2.5, 0.5, 0.01));
            let k = state(p.body);
            assert!((k.linear[0] - 1.5).abs() < 1e-6 && (k.linear[2] - 2.0).abs() < 1e-6);
            let at = p.position();
            assert!(
                (at[0] + 0.015).abs() < 1e-6 && (at[2] + 0.02).abs() < 1e-6,
                "{at:?}"
            );
        }
    }

    #[test]
    fn a_kept_body_state_is_written_back() {
        let mut solver = OdeSolver::new();
        let p = solver.add_probe([0.0; 3], AXES, [0.2; 3]);
        // SAFETY: the probe's body lives.
        unsafe {
            dBodySetLinearVel(p.body, 1.0, 2.0, 3.0);
            dBodySetAngularVel(p.body, 0.0, 0.5, 0.0);
            let kept = KeptBody::of(p.body);
            assert_eq!(
                kept,
                KeptBody {
                    linear: [1.0, 2.0, 3.0],
                    angular: [0.0, 0.5, 0.0],
                    on: true,
                }
            );
            dBodySetLinearVel(p.body, 0.0, 0.0, 0.0);
            dBodySetAngularVel(p.body, 0.0, 0.0, 0.0);
            dBodyDisable(p.body);
            kept.write(p.body, false);
            let now = KeptBody::of(p.body);
            assert_eq!(
                (now.linear, now.angular, now.on),
                (kept.linear, kept.angular, false)
            );
            kept.write(p.body, true);
            assert_eq!(KeptBody::of(p.body), kept);
        }
    }

    #[test]
    fn its_post_step_work() {
        let mut solver = OdeSolver::new();
        let mut p = solver.add_probe([1.0, 2.0, 3.0], AXES, [0.2; 3]);
        p.set_velocity([1.0, f32::NAN, 0.0]);
        // SAFETY: the probe's body lives.
        unsafe {
            dBodySetAngularVel(p.body, 1.0, 1.0, 1.0);
            dBodySetPosition(p.body, f32::INFINITY, 5.0, 6.0);
        }
        assert!(!p.post_step(&Params::new(0.01, 20)));
        assert_eq!(p.position(), [1.0, 5.0, 6.0]);
        assert_eq!(p.velocity(), [1.0, 0.0, 0.0]);
        let Shape::Box { axes, .. } = shape(&p, &solver).shape else {
            panic!()
        };
        assert_eq!(axes, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    }

    #[test]
    fn its_contact_callback_records_the_depths() {
        let mut solver = OdeSolver::new();
        let mut p = solver.add_probe([0.0; 3], AXES, [0.2; 3]);
        let draft = |depth: f32, made: bool, pass: bool| Draft {
            contact: super::super::Contact {
                depth,
                surface: super::super::Surface {
                    mu: 2.0,
                    ..Default::default()
                },
                ..Default::default()
            },
            made,
            materials: (0, 0),
            level: true,
            bodies: false,
            pass_through: (false, pass),
            characters: (None, None),
            respaced: None,
            capped: None,
        };
        p.record(Recording::Sum);
        for d in [0.1, 0.2] {
            p.geometry_contact(0, false, &mut draft(d, true, false));
        }
        p.geometry_contact(0, false, &mut draft(1.0, false, false));
        p.geometry_contact(0, false, &mut draft(1.0, true, true));
        assert!((p.depth() - 0.3).abs() < 1e-6);
        p.record(Recording::Deepest);
        assert_eq!(p.depth(), 0.0);
        let mut d = draft(0.2, true, false);
        p.geometry_contact(0, true, &mut d);
        p.geometry_contact(0, true, &mut draft(0.1, true, false));
        assert_eq!(p.depth(), 0.2);
        let s = d.contact.surface;
        assert_eq!((s.mu, s.soft_erp, s.soft_cfm), (0.0, 1.0, 1e-10));
    }
}
