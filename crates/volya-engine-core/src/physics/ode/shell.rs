// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A [`Shell`] activated in an [`OdeSolver`] (docs/behavior/physics-shells.md,
//! cited by section; `joints` is docs/behavior/physics-joints.md, `resting`
//! docs/behavior/physics-resting.md): its elements' bodies placed and given
//! their masses (2.1, 2.3), the elements without geometry fixed (5.1), its
//! joints made after them (3.3), its fixed bones fixed again (4.4), switched
//! off when asked (`resting` 1), woken by a joint's motor (`resting` 2), and
//! each element's post-step work: its motion parameters (2.4) and the rest
//! test that switches it off (`resting` 5.5 – 5.7); its processing count
//! (`resting` 6.2); forces, fixing and releasing as the scripts ask them
//! (`script` is
//! docs/behavior/script-api-physics-vehicles-helicopter-and-lamps.md).

use std::ffi::c_int;

use super::collide::Geom;
use super::probe::{KeptBody, limit_both};
use super::{
    DMass, DxBody, DxJoint, DxWorld, GroupId, Grouped, JointId, OdeSolver, Real, STEPPING,
    dBodyCreate, dBodyGetPosition, dBodySetGravityMode, dBodySetMass, dBodySetPosition,
    dJointAttach,
};
use crate::collision::body::{WORLD_DAMPING, WORLD_SPRING};
use crate::collision::geometry::Vec3;
use crate::physics::collision_damage::Receiver;
use crate::physics::contact_events::Routine;
use crate::physics::contacts::level::LevelState;
use crate::physics::contacts::{self, Bounds, Class};
use crate::physics::rest::{BodySample, RestState, RestValues};
use crate::physics::shell::{IDENTITY, JointKind, MassPiece, Motion, Shape, Shell, turn};
use crate::physics::{Kind, Object, ObjectId, Params};
use volya_engine_formats::model::{Mat4, multiply, transform_point};

unsafe extern "C" {
    fn dBodySetRotation(b: *mut DxBody, r: *const Real);
    fn dBodyGetRotation(b: *mut DxBody) -> *const Real;
    fn dBodySetLinearVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetAngularVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyGetLinearVel(b: *mut DxBody) -> *const Real;
    fn dBodyGetAngularVel(b: *mut DxBody) -> *const Real;
    fn dBodySetForce(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetTorque(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyAddForce(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyAddTorque(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodyGetForce(b: *mut DxBody) -> *const Real;
    fn dBodyGetTorque(b: *mut DxBody) -> *const Real;
    fn dBodyEnable(b: *mut DxBody);
    fn dBodyDisable(b: *mut DxBody);
    fn dBodyIsEnabled(b: *mut DxBody) -> c_int;
    fn dBodyGetMass(b: *mut DxBody, m: *mut DMass);

    fn dMassSetZero(m: *mut DMass);
    fn dMassSetSphere(m: *mut DMass, density: Real, radius: Real);
    fn dMassSetBox(m: *mut DMass, density: Real, lx: Real, ly: Real, lz: Real);
    fn dMassSetCylinder(m: *mut DMass, density: Real, direction: c_int, radius: Real, length: Real);
    fn dMassAdjust(m: *mut DMass, total: Real);
    fn dMassTranslate(m: *mut DMass, x: Real, y: Real, z: Real);
    fn dMassRotate(m: *mut DMass, r: *const Real);
    fn dMassAdd(a: *mut DMass, b: *const DMass);

    fn dJointCreateHinge(w: *mut DxWorld, g: *mut std::ffi::c_void) -> *mut DxJoint;
    fn dJointSetHingeAnchor(j: *mut DxJoint, x: Real, y: Real, z: Real);
    fn dJointSetHingeAxis(j: *mut DxJoint, x: Real, y: Real, z: Real);
    fn dJointSetHingeParam(j: *mut DxJoint, parameter: c_int, value: Real);
    fn dJointGetHingeParam(j: *mut DxJoint, parameter: c_int) -> Real;
    fn dJointGetHingeAngle(j: *mut DxJoint) -> Real;
    fn dJointGetHingeAnchor(j: *mut DxJoint, result: *mut Real);
    fn dJointGetHingeAxis(j: *mut DxJoint, result: *mut Real);
}

/// The library's joint parameters (public 0.5.0's numbering, `library`
/// 5.1).
pub mod param {
    pub const LO_STOP: i32 = 0;
    pub const HI_STOP: i32 = 1;
    pub const VEL: i32 = 2;
    pub const F_MAX: i32 = 3;
    pub const CFM: i32 = 6;
    pub const STOP_ERP: i32 = 7;
    pub const STOP_CFM: i32 = 8;
}

/// A fixed element's mass (5.1).
pub const FIXED_MASS: f32 = 1e8;
/// The sphere a fixed element's mass is made from before it is adjusted:
/// its radius is open (TODO(#947)); nothing acts on a fixed body
/// (5.1), so it changes nothing seen.
const FIXED_SPHERE: (f32, f32) = (1.0, 1.0);

/// `bone` 3.3: a joint's (or its stops') error reduction and constraint
/// force mixing from its spring and damping factors at step `h`, for every
/// joint but the two-axis hinge.
pub fn stiffness(spring: f32, damping: f32, h: f32) -> (f32, f32) {
    let k = WORLD_SPRING * spring * h;
    let d = WORLD_DAMPING * damping;
    (k / (k + d), 1.0 / (k + d))
}

/// ODE's rotation (row-major `dMatrix3`, `world = R · local`) of a frame's
/// rotation in row vectors (`world = local · M`): `R = Mᵀ`.
fn rotation_of(m: &Mat4) -> [Real; 12] {
    let mut r = [0.0; 12];
    for i in 0..3 {
        for j in 0..3 {
            r[i * 4 + j] = m[j][i];
        }
    }
    r
}

/// An element of an activated shell.
#[derive(Clone, Debug)]
struct ElementBody {
    body: *mut DxBody,
    /// Its mass centre in its frame (2.1).
    centre: Vec3,
    fixed: bool,
    motion: Motion,
    /// Its mass as set (2.3; 0 without geometry), and the library's mass
    /// it was given, which releasing it gives back (`script` 4.3).
    mass: f32,
    own: Option<DMass>,
    /// Its world frame after each of the last two steps, earlier first, and
    /// whether a step has run since its frame was last read for drawing
    /// (8.2).
    steps: [Mat4; 2],
    stepped: bool,
    /// Its rest values and rest state (`resting` 5.1, 5.2).
    rest_values: RestValues,
    rest: RestState,
}

impl ElementBody {
    /// Its world frame (2.1): its body's pose moved back by the rotated
    /// mass centre.
    ///
    /// # Safety
    /// The body must live.
    unsafe fn frame(&self) -> Mat4 {
        // SAFETY: the caller's.
        let (position, r) = unsafe {
            (
                vec(dBodyGetPosition(self.body)),
                std::slice::from_raw_parts(dBodyGetRotation(self.body), 12),
            )
        };
        let mut m = IDENTITY;
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = r[j * 4 + i];
            }
        }
        let off = turn(&m, self.centre);
        for k in 0..3 {
            m[3][k] = position[k] - off[k];
        }
        m
    }

    /// `resting` 5.6: its post-step work with step `h` and rest-pass
    /// countdown `countdown`, while its body is switched on.
    ///
    /// # Safety
    /// The body must live.
    unsafe fn post_step(&mut self, h: f32, countdown: u32) {
        let m = self.motion;
        // SAFETY: the caller's.
        unsafe {
            if dBodyIsEnabled(self.body) == 0 {
                return;
            }
            // 1. The velocities divided by their divisors.
            let v = vec(dBodyGetLinearVel(self.body)).map(|v| v / m.linear_divisor);
            let w = vec(dBodyGetAngularVel(self.body)).map(|w| w / m.angular_divisor);
            dBodySetLinearVel(self.body, v[0], v[1], v[2]);
            dBodySetAngularVel(self.body, w[0], w[1], w[2]);
            // 2. Each speed above its limit limited: how is open
            // (TODO(#947)).
            // 3. The rest test, with the accumulators as they are (the
            // steppers clear them, `resting` 3).
            let squared = |p: *const Real| vec(p).iter().map(|c| c * c).sum::<f32>();
            let accumulating =
                squared(dBodyGetForce(self.body)) > 0.0 || squared(dBodyGetTorque(self.body)) > 0.0;
            let sample = sample(self.body);
            if (self.rest).test(&self.rest_values, &sample, accumulating, countdown) {
                // 5.7: both step poses at its pose, then switched off.
                let frame = self.frame();
                self.steps = [frame; 2];
                self.stepped = true;
                dBodyDisable(self.body);
                return;
            }
            // 4. The drags (2.4), for the next step: a torque
            // −(angular drag) × ω and a force −k × v with
            // k = (linear drag) × speed, at most mass / h; then its pose
            // the latest of the two step poses (8.2).
            let t = w.map(|w| -m.angular_drag * w);
            dBodyAddTorque(self.body, t[0], t[1], t[2]);
            let mut mass = DMass::default();
            dBodyGetMass(self.body, &mut mass);
            let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let k = (m.linear_drag * speed).min(mass.mass / h);
            dBodyAddForce(self.body, -k * v[0], -k * v[1], -k * v[2]);
            let frame = self.frame();
            self.steps = [self.steps[1], frame];
            self.stepped = true;
        }
    }
}

/// What the rest test reads of a body (`resting` 5.3).
///
/// # Safety
/// The body must live.
unsafe fn sample(body: *mut DxBody) -> BodySample {
    // SAFETY: the caller's; a dMatrix3 is 12 reals.
    unsafe {
        BodySample {
            position: vec(dBodyGetPosition(body)),
            velocity: vec(dBodyGetLinearVel(body)),
            orientation: BodySample::orientation_entries(std::slice::from_raw_parts(
                dBodyGetRotation(body),
                12,
            )),
            angular_velocity: vec(dBodyGetAngularVel(body)),
        }
    }
}

/// A shell in the world: its group, bodies and joints.
#[derive(Debug)]
pub struct OdeShell {
    /// Its solver's serial and its group.
    serial: u64,
    group: GroupId,
    elements: Vec<ElementBody>,
    /// Its joints as made: the shell's joint index and the joint.
    joints: Vec<(usize, JointId)>,
    has_geometry: bool,
    /// The y of the first element's body, as last read (`world` 4.5).
    height: f32,
    /// Its processing count, and its owner object's processing references
    /// when it has an owner (`resting` 6.2).
    processing: i32,
    owner: Option<i32>,
    /// A gravity switch for its next solving (`world` 1.4).
    gravity: Option<bool>,
    /// Its geometries (2.2): the element, the shape in the element's frame
    /// and the element's material; their level states (physics-contacts.md
    /// 3.2, 3.3), its collision class (1.3) and its box as last updated
    /// (1.1).
    geoms: Vec<(usize, Shape, u32)>,
    level: Vec<LevelState>,
    class: Class,
    bounds: Option<Bounds>,
    /// Whether an element's pose changed since the last settled draw read.
    dirty_draw: bool,
    /// Per geometry, the bone and factor of the collision-damage
    /// receiver's callback it carries (collision-damage.md 4.2).
    receivers: Vec<Option<(usize, f32)>>,
    /// Every geometry's ignored object, with the holder rule among its own
    /// contact callbacks (physics-throwing.md 4.1).
    ignored: Option<ObjectId>,
    /// The ray mark (physics-contacts.md 1.4).
    ray_mark: bool,
}

impl OdeSolver {
    /// Activates `shell` in a group of its own (2.1; 3.3, 4.4, `resting` 1):
    /// every element's body first, then the joints, then the fixed bones'
    /// elements fixed again, with the world's parameters `params` in force
    /// for the joints' defaults (`library` 5.2, item 3). The group requests
    /// the exact solver when the shell does (3.5).
    pub fn activate_shell(&mut self, params: &Params, shell: &Shell) -> OdeShell {
        let group = self.add_group();
        let world = self.group_mut(group.0).world;
        let _turn = STEPPING.lock().unwrap_or_else(|e| e.into_inner());
        Self::apply(params);
        let mut elements = Vec::with_capacity(shell.elements.len());
        let mut frames = Vec::with_capacity(shell.elements.len());
        for e in &shell.elements {
            let frame = multiply(&e.frame, &shell.transform);
            let centre = if e.has_geometry() {
                e.mass_centre().1
            } else {
                [0.0; 3]
            };
            let at = transform_point(&frame, centre);
            let r = rotation_of(&frame);
            let own = e.has_geometry().then(|| mass(&e.mass_pieces()));
            // SAFETY: the world is this solver's and live; `r` is a dMatrix3.
            let body = unsafe {
                let body = dBodyCreate(world);
                if let Some(m) = &own {
                    dBodySetMass(body, m);
                }
                dBodySetPosition(body, at[0], at[1], at[2]);
                dBodySetRotation(body, r.as_ptr());
                dBodySetLinearVel(body, 0.0, 0.0, 0.0);
                dBodySetAngularVel(body, 0.0, 0.0, 0.0);
                if shell.switched_off {
                    dBodyDisable(body);
                }
                body
            };
            // `resting` 5.1, 5.2: made with the default values at N + W;
            // activating it resets the samples alike.
            let rest_values = RestValues::default();
            // SAFETY: the body was just made.
            let at_rest = unsafe { sample(body) };
            let mut element = ElementBody {
                body,
                centre,
                fixed: false,
                motion: e.motion,
                mass: if e.has_geometry() {
                    e.mass_centre().0
                } else {
                    0.0
                },
                own,
                steps: [frame; 2],
                stepped: false,
                rest_values,
                rest: RestState::new(&rest_values, &at_rest, params.rest_countdown),
            };
            if !e.has_geometry() {
                fix(&mut element);
            }
            elements.push(element);
            frames.push(frame);
        }
        let mut joints = Vec::new();
        for (index, j) in shell.joints.iter().enumerate() {
            let JointKind::Hinge { axis, limits } = j.kind else {
                // TODO(#1479): the other joint kinds (physics-joints.md 1).
                continue;
            };
            let second = &elements[j.second];
            let frame = &frames[j.second];
            let anchor = [frame[3][0], frame[3][1], frame[3][2]];
            let mut dir = [0.0; 3];
            dir[axis as usize] = 1.0;
            let mut along = turn(frame, dir);
            // 3.3: a first element fixed (or without a body) gives no
            // first body and the negated axis.
            let first = &elements[j.first];
            let first = if first.fixed {
                along = along.map(|v| -v);
                std::ptr::null_mut()
            } else {
                first.body
            };
            let (stop_erp, stop_cfm) =
                stiffness(limits.spring_factor, limits.damping_factor, params.step);
            let (_, cfm) = stiffness(j.spring, j.damping, params.step);
            // SAFETY: the world and both bodies are this solver's and live.
            let joint = unsafe {
                let joint = dJointCreateHinge(world, std::ptr::null_mut());
                dJointAttach(joint, first, second.body);
                dJointSetHingeAnchor(joint, anchor[0], anchor[1], anchor[2]);
                dJointSetHingeAxis(joint, along[0], along[1], along[2]);
                if limits.limited() {
                    let (low, high) = limits.kept();
                    dJointSetHingeParam(joint, param::LO_STOP, low);
                    dJointSetHingeParam(joint, param::HI_STOP, high);
                }
                dJointSetHingeParam(joint, param::STOP_ERP, stop_erp);
                dJointSetHingeParam(joint, param::STOP_CFM, stop_cfm);
                // `joints` 3.1: a hinge's own error reduction is not
                // handed over.
                dJointSetHingeParam(joint, param::CFM, cfm);
                // `joints` 1: no motor at creation.
                dJointSetHingeParam(joint, param::F_MAX, 0.0);
                dJointSetHingeParam(joint, param::VEL, 0.0);
                joint
            };
            let id = JointId(joint);
            let g = self.group_mut(group.0);
            g.own_joints.push(joint);
            g.joints += 1;
            self.joints.insert(id, group);
            joints.push((index, id));
        }
        for &e in &shell.fixed {
            fix(&mut elements[e]);
        }
        // `resting` 5.1: the build gives the shell's rest values after
        // activation, leaving the rest state.
        for (element, e) in elements.iter_mut().zip(&shell.elements) {
            element.rest_values = e.rest;
        }
        let g = self.group_mut(group.0);
        g.own.extend(elements.iter().map(|e| e.body));
        g.bodies += elements.len();
        g.requests = shell.exact_solver;
        g.marks = shell.exact_solver;
        for e in &elements {
            self.bodies.insert(super::BodyId(e.body), group);
        }
        let geoms: Vec<(usize, Shape, u32)> = (shell.elements.iter().enumerate())
            .flat_map(|(i, e)| e.geometries.iter().map(move |g| (i, g.shape, e.material)))
            .collect();
        let mut s = OdeShell {
            serial: self.serial,
            group,
            elements,
            joints,
            has_geometry: shell.has_geometry(),
            height: 0.0,
            // `resting` 6.2: 0 when made, lowered by the activation (only
            // while a flag of the shell is clear, which flag is open,
            // TODO(#1474)).
            processing: -1,
            owner: None,
            gravity: None,
            level: vec![LevelState::default(); geoms.len()],
            geoms,
            class: Class::shell(shell),
            bounds: None,
            dirty_draw: true,
            receivers: Vec::new(),
            ignored: None,
            ray_mark: false,
        };
        s.read(self);
        s
    }

    /// Deletes an activated shell (its object destroyed): its group goes,
    /// with its bodies and joints. Not while a step's contacts are made.
    pub fn delete_shell(&mut self, shell: OdeShell) {
        if shell.serial == self.serial {
            self.remove_group(shell.group);
        }
    }

    /// Sets a hinge's motor on its axis (script API Y 5.3): its maximum force
    /// and target velocity.
    pub fn set_hinge_motor(&mut self, joint: JointId, force: f32, velocity: f32) {
        if self.joints.contains_key(&joint) {
            // SAFETY: the joint is this solver's.
            unsafe {
                dJointSetHingeParam(joint.0, param::F_MAX, force);
                dJointSetHingeParam(joint.0, param::VEL, velocity);
            }
        }
    }

    /// Sets a hinge's parameter (`script` 5.2 – 5.6), if the joint is this
    /// solver's.
    pub fn set_hinge_param(&mut self, joint: JointId, parameter: i32, value: f32) {
        if self.joints.contains_key(&joint) {
            // SAFETY: the joint is this solver's.
            unsafe { dJointSetHingeParam(joint.0, parameter, value) };
        }
    }

    /// A hinge's parameter, if the joint is this solver's.
    pub fn hinge_param(&self, joint: JointId, parameter: i32) -> Option<f32> {
        self.joints.contains_key(&joint).then(|| {
            // SAFETY: the joint is this solver's.
            unsafe { dJointGetHingeParam(joint.0, parameter) }
        })
    }

    /// A hinge's anchor and axis in the world, as the library's getters
    /// give them (on its body 1).
    pub fn hinge_anchor_axis(&self, joint: JointId) -> Option<(Vec3, Vec3)> {
        self.joints.contains_key(&joint).then(|| {
            let (mut p, mut a) = ([0.0; 4], [0.0; 4]);
            // SAFETY: the joint is this solver's; both are dVector3s.
            unsafe {
                dJointGetHingeAnchor(joint.0, p.as_mut_ptr());
                dJointGetHingeAxis(joint.0, a.as_mut_ptr());
            }
            ([p[0], p[1], p[2]], [a[0], a[1], a[2]])
        })
    }

    /// A hinge's angle (the library's getter, `joints` 2.2).
    pub fn hinge_angle(&self, joint: JointId) -> Option<f32> {
        self.joints.contains_key(&joint).then(|| {
            // SAFETY: the joint is this solver's.
            unsafe { dJointGetHingeAngle(joint.0) }
        })
    }

    /// Whether the exact solver solves a group marked for it this step.
    pub fn marked_exact(&self, group: GroupId) -> bool {
        self.group(group).is_some_and(|g| g.marks)
    }
}

/// The mass of an element's pieces (2.3): each geometry's volume at its
/// density, turned to the geometry's axes and moved to its offset from the
/// mass centre, added up.
fn mass(pieces: &[MassPiece]) -> DMass {
    let mut total = DMass::default();
    // SAFETY: the dMass values are valid and local; rotations are dMatrix3s.
    unsafe {
        dMassSetZero(&mut total);
        for p in pieces {
            let mut m = DMass::default();
            let axes = match p.shape {
                Shape::Box {
                    axes, half_size, ..
                } => {
                    let [x, y, z] = half_size.map(|h| 2.0 * h);
                    dMassSetBox(&mut m, p.density, x, y, z);
                    Some(axes)
                }
                Shape::Sphere { radius, .. } => {
                    dMassSetSphere(&mut m, p.density, radius);
                    None
                }
                Shape::Cylinder {
                    direction,
                    height,
                    radius,
                    ..
                } => {
                    // A flat-ended cylinder along z, turned to the
                    // direction (the volume of 2.3; believed).
                    dMassSetCylinder(&mut m, p.density, 3, radius, height);
                    Some(basis(direction))
                }
            };
            if let Some(axes) = axes {
                let mut r = [0.0; 12];
                for i in 0..3 {
                    for j in 0..3 {
                        r[i * 4 + j] = axes[j][i];
                    }
                }
                dMassRotate(&mut m, r.as_ptr());
            }
            dMassTranslate(&mut m, p.offset[0], p.offset[1], p.offset[2]);
            dMassAdd(&mut total, &m);
        }
    }
    total
}

/// Axes whose third is the unit `z`.
fn basis(z: Vec3) -> [Vec3; 3] {
    use crate::collision::geometry::{cross, normalize};
    let other = if z[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let x = normalize(cross(other, z)).unwrap_or([1.0, 0.0, 0.0]);
    [x, cross(z, x), z]
}

/// Fixes an element (5.1): a sphere mass adjusted to
/// [`FIXED_MASS`], gravity off, zero velocities, force and torque.
fn fix(e: &mut ElementBody) {
    e.fixed = true;
    let mut m = DMass::default();
    // SAFETY: the body is live; `m` is a valid dMass.
    unsafe {
        dMassSetSphere(&mut m, FIXED_SPHERE.0, FIXED_SPHERE.1);
        dMassAdjust(&mut m, FIXED_MASS);
        dBodySetMass(e.body, &m);
        dBodySetGravityMode(e.body, 0);
        dBodySetLinearVel(e.body, 0.0, 0.0, 0.0);
        dBodySetAngularVel(e.body, 0.0, 0.0, 0.0);
        dBodySetForce(e.body, 0.0, 0.0, 0.0);
        dBodySetTorque(e.body, 0.0, 0.0, 0.0);
    }
}

fn vec(p: *const Real) -> Vec3 {
    // SAFETY: ODE returns a live dVector3.
    let v = unsafe { std::slice::from_raw_parts(p, 3) };
    [v[0], v[1], v[2]]
}

impl OdeShell {
    /// collision-damage.md 4.2: the receiver set up for `shell`, the shell
    /// this one was activated from.
    pub fn set_receiver(&mut self, receiver: &Receiver, shell: &Shell) {
        self.receivers = receiver.geometries(shell);
    }

    pub fn group(&self) -> GroupId {
        self.group
    }

    pub fn elements(&self) -> usize {
        self.elements.len()
    }

    /// Its joints as made, by the shell's joint index.
    pub fn joints(&self) -> impl Iterator<Item = (usize, JointId)> + '_ {
        self.joints.iter().copied()
    }

    pub fn fixed(&self, element: usize) -> bool {
        self.elements[element].fixed
    }

    /// Reads what the world needs of its bodies.
    fn read(&mut self, solver: &OdeSolver) {
        if solver.live(self.serial, self.group) {
            // SAFETY: the bodies live while their group does.
            unsafe { self.update() };
        }
    }

    /// Reads the first body's height and the box (`world` 4.5,
    /// `contacts` 1.1).
    ///
    /// # Safety
    /// The bodies must live.
    unsafe fn update(&mut self) {
        // SAFETY: the caller's.
        unsafe {
            self.height = self
                .elements
                .first()
                .map_or(0.0, |e| vec(dBodyGetPosition(e.body))[1]);
        }
        let mut acc: Option<Bounds> = None;
        for &(e, shape, _) in &self.geoms {
            // SAFETY: the caller's.
            let frame = unsafe { self.elements[e].frame() };
            let b = contacts::bounds(&shape.moved(&frame));
            acc = Some(match acc {
                None => b,
                Some(prev) => contacts::union(&prev, &b),
            });
        }
        self.bounds = acc;
    }

    /// Whether any element's drawn frame may have changed since the last
    /// settled full draw update.
    pub fn dirty_draw(&self) -> bool {
        self.dirty_draw
    }

    /// Marks the shell's drawn pose settled when none of its elements stepped
    /// in the read just finished.
    pub fn settle_dirty_draw(&mut self) {
        if !self.elements.iter().any(|e| e.stepped) {
            self.dirty_draw = false;
        }
    }

    /// Its world bounds, if any.
    pub fn world_bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    /// Its geometries where its bodies hold them.
    fn place(&self, solver: &OdeSolver, out: &mut Vec<Geom>) {
        for &(e, shape, material) in &self.geoms {
            let Some(frame) = self.frame(solver, e) else {
                continue;
            };
            out.push(Geom {
                shape: shape.moved(&frame),
                body: Some(super::BodyId(self.elements[e].body)),
                material,
                meets_level: true,
            });
        }
    }

    /// Its collision class (physics-contacts.md 1.3).
    pub fn class(&self) -> Class {
        self.class
    }

    /// An element's body: its position (the mass centre), rotation (rows
    /// of ODE's `R`), mass, and linear and angular velocity; `None`
    /// without its group in `solver`.
    pub fn body(&self, solver: &OdeSolver, element: usize) -> Option<BodyState> {
        if !solver.live(self.serial, self.group) {
            return None;
        }
        let e = self.elements.get(element)?;
        let mut m = DMass::default();
        // SAFETY: the body lives while its group does.
        unsafe {
            let r = std::slice::from_raw_parts(dBodyGetRotation(e.body), 12);
            dBodyGetMass(e.body, &mut m);
            Some(BodyState {
                position: vec(dBodyGetPosition(e.body)),
                rotation: std::array::from_fn(|i| [r[i * 4], r[i * 4 + 1], r[i * 4 + 2]]),
                mass: m.mass,
                inertia: std::array::from_fn(|i| [m.i[i * 4], m.i[i * 4 + 1], m.i[i * 4 + 2]]),
                linear: vec(dBodyGetLinearVel(e.body)),
                angular: vec(dBodyGetAngularVel(e.body)),
                enabled: dBodyIsEnabled(e.body) != 0,
                gravity: super::body_gravity(e.body),
            })
        }
    }

    /// An element's world frame (2.1): its body's pose moved back by the
    /// rotated mass centre.
    pub fn frame(&self, solver: &OdeSolver, element: usize) -> Option<Mat4> {
        if !solver.live(self.serial, self.group) {
            return None;
        }
        let e = self.elements.get(element)?;
        // SAFETY: the body lives while its group does.
        Some(unsafe { e.frame() })
    }

    /// 8.2: an element's frame for drawing, brought up to date: blended
    /// between its states of the last two steps by `fraction` when a step
    /// has run since it was last read, otherwise read from its body. How
    /// the two are blended is open (our choice: the origin linearly, the
    /// rotation along the shorter arc between them).
    pub fn drawn_frame(
        &mut self,
        solver: &OdeSolver,
        element: usize,
        fraction: f32,
    ) -> Option<Mat4> {
        let body = self.frame(solver, element)?;
        let e = &mut self.elements[element];
        if !std::mem::take(&mut e.stepped) {
            return Some(body);
        }
        self.dirty_draw = true;
        Some(blend(&e.steps[0], &e.steps[1], fraction))
    }

    /// 8.1: an element's body re-placed at world frame `frame` (the bone
    /// callback's first call): its origin at the element's mass centre
    /// carried by the frame, with the frame's rotation (2.1); placing it
    /// resets its rest samples at the countdown of `params` (`resting` 5.2).
    pub fn place_element(
        &mut self,
        solver: &OdeSolver,
        params: &Params,
        element: usize,
        frame: &Mat4,
    ) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        let Some(e) = self.elements.get_mut(element) else {
            return;
        };
        let at = transform_point(frame, e.centre);
        let r = rotation_of(frame);
        // SAFETY: the body lives while its group does; `r` is a dMatrix3.
        unsafe {
            dBodySetPosition(e.body, at[0], at[1], at[2]);
            dBodySetRotation(e.body, r.as_ptr());
            let at = sample(e.body);
            e.rest.reset(&e.rest_values, &at, params.rest_countdown);
        }
        e.steps = [*frame; 2];
        self.dirty_draw = true;
        self.read(solver);
    }

    /// Wakes it as a whole (`resting` 2, 7.4): every body switched on. The
    /// world makes it active.
    pub fn wake(&mut self, solver: &OdeSolver) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        for e in &self.elements {
            // SAFETY: the body lives while its group does.
            unsafe { dBodyEnable(e.body) };
        }
        self.dirty_draw = true;
    }

    /// `script` 4.1, `resting` 7.3: adding a force to an element, only when
    /// it is not fixed: its body switched on, then the force added. Whether
    /// it acted, so the world is to make the shell active. How the body's
    /// accumulated force and torque are then limited is open (PH-9;
    /// TODO(#990)).
    pub fn apply_element_force(&mut self, solver: &OdeSolver, element: usize, force: Vec3) -> bool {
        solver.live(self.serial, self.group) && self.element_force(element, force)
    }

    /// [`OdeShell::apply_element_force`] on a live shell.
    fn element_force(&mut self, element: usize, force: Vec3) -> bool {
        let Some(e) = self.elements.get(element).filter(|e| !e.fixed) else {
            return false;
        };
        // SAFETY: the caller checked the body lives.
        unsafe {
            dBodyEnable(e.body);
            dBodyAddForce(e.body, force[0], force[1], force[2]);
        }
        self.dirty_draw = true;
        true
    }

    /// `script` 3.1, `resting` 7.3: a force shared over the elements in
    /// proportion to their masses (as set, 2.3), each along its direction
    /// through the element's force setter; nothing below a size of 10⁻⁷.
    /// Whether it acted, so the world is to make the shell active.
    pub fn apply_force(&mut self, solver: &OdeSolver, force: Vec3) -> bool {
        solver.live(self.serial, self.group) && self.shell_force(force)
    }

    /// [`OdeShell::apply_force`] on a live shell.
    fn shell_force(&mut self, force: Vec3) -> bool {
        let f = (force[0] * force[0] + force[1] * force[1] + force[2] * force[2]).sqrt();
        if f < 1e-7 {
            return false;
        }
        let total: f32 = self.elements.iter().map(|e| e.mass).sum();
        let direction = force.map(|c| c / f);
        for i in 0..self.elements.len() {
            let size = f * self.elements[i].mass / total;
            self.element_force(i, direction.map(|d| d * size));
        }
        true
    }

    /// item-physics.md 3, 5.3: every element's linear velocity set to
    /// `velocity` (m/s, world axes).
    pub fn set_linear_velocity(&mut self, solver: &OdeSolver, velocity: Vec3) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        for e in &self.elements {
            // SAFETY: the body lives while its group does.
            unsafe { dBodySetLinearVel(e.body, velocity[0], velocity[1], velocity[2]) };
        }
    }

    /// physics-throwing.md 4 step 6: every element's angular velocity set
    /// to `velocity` (rad/s, world axes).
    pub fn set_angular_velocity(&mut self, solver: &OdeSolver, velocity: Vec3) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        for e in &self.elements {
            // SAFETY: the body lives while its group does.
            unsafe { dBodySetAngularVel(e.body, velocity[0], velocity[1], velocity[2]) };
        }
    }

    /// physics-throwing.md 4 step 8, 4.1: the holder rule added to every
    /// geometry's own contact callbacks, `object` (the root holder's body,
    /// none when it is not a living being) every geometry's ignored object.
    pub fn set_ignored(&mut self, object: Option<ObjectId>) {
        self.ignored = object;
    }

    /// physics-throwing.md 4 step 7: the ray mark (physics-contacts.md
    /// 1.4).
    pub fn set_ray_mark(&mut self) {
        self.ray_mark = true;
    }

    /// Every element's body moved by `by` (world axes), its rotation kept,
    /// through [`OdeShell::place_element`].
    pub fn translate(&mut self, solver: &OdeSolver, params: &Params, by: Vec3) {
        for e in 0..self.elements.len() {
            if let Some(mut frame) = self.frame(solver, e) {
                for (c, d) in by.iter().enumerate() {
                    frame[3][c] += d;
                }
                self.place_element(solver, params, e, &frame);
            }
        }
    }

    /// item-physics.md 5.5 (event 29): the first element's state read and
    /// written back (`resting` 7.5) with its position and its previous
    /// position (its kept poses for drawing) replaced by `to`: its body's
    /// position set to `to`, its orientation, velocities, force and torque
    /// set again to the values read, its body's on/off state to what was
    /// read; its rest samples reset. Whether its body is switched on, so
    /// the world is to make the shell active; `None` without the element.
    pub fn put_first_at(&mut self, solver: &OdeSolver, params: &Params, to: Vec3) -> Option<bool> {
        if !solver.live(self.serial, self.group) {
            return None;
        }
        let e = self.elements.first_mut()?;
        // SAFETY: the body lives while its group does; a dMatrix3 is 12
        // reals.
        let on = unsafe {
            let on = dBodyIsEnabled(e.body) != 0;
            let mut r = [0.0; 12];
            r.copy_from_slice(std::slice::from_raw_parts(dBodyGetRotation(e.body), 12));
            let (v, w) = (
                vec(dBodyGetLinearVel(e.body)),
                vec(dBodyGetAngularVel(e.body)),
            );
            let (f, t) = (vec(dBodyGetForce(e.body)), vec(dBodyGetTorque(e.body)));
            dBodySetPosition(e.body, to[0], to[1], to[2]);
            dBodySetRotation(e.body, r.as_ptr());
            dBodySetLinearVel(e.body, v[0], v[1], v[2]);
            dBodySetAngularVel(e.body, w[0], w[1], w[2]);
            dBodySetForce(e.body, f[0], f[1], f[2]);
            dBodySetTorque(e.body, t[0], t[1], t[2]);
            if on {
                dBodyEnable(e.body);
            } else {
                dBodyDisable(e.body);
            }
            let at = sample(e.body);
            e.rest.reset(&e.rest_values, &at, params.rest_countdown);
            let origin = e.frame()[3];
            for s in &mut e.steps {
                s[3] = origin;
            }
            on
        };
        self.dirty_draw = true;
        self.read(solver);
        Some(on)
    }

    /// item-physics.md 5.3.1 item 4.6: the limits `l` (linear) and `a`
    /// (angular) after a search step of `h`, for each element whose body
    /// is switched on ([`limit_both`]); an element stepped alone is then
    /// read again.
    pub fn limit(&mut self, solver: &OdeSolver, l: f32, a: f32, h: f32) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        let mut moved = false;
        for e in &mut self.elements {
            // SAFETY: the body lives while its group does.
            unsafe {
                if dBodyIsEnabled(e.body) != 0 && limit_both(e.body, l, a, h) {
                    e.steps[1] = e.frame();
                    e.stepped = true;
                    moved = true;
                }
            }
        }
        if moved {
            self.dirty_draw = true;
            self.read(solver);
        }
    }

    /// item-physics.md 5.3.1 item 4.5: what the search keeps of each
    /// element, in element order (none without its group in `solver`).
    pub fn keep(&self, solver: &OdeSolver) -> Vec<KeptBody> {
        if !solver.live(self.serial, self.group) {
            return Vec::new();
        }
        // SAFETY: the bodies live while their group does.
        (self.elements.iter())
            .map(|e| unsafe { KeptBody::of(e.body) })
            .collect()
    }

    /// item-physics.md 5.3.1 item 5: each element's kept state `kept`
    /// (from [`OdeShell::keep`]) given back, in element order, through
    /// `resting` 7.5's application of a saved element state with its
    /// position, orientation, force and torque as they now are: its
    /// velocities set; a not-fixed element's body switched on by the force
    /// setters, the shell to be made active; then, kept on, its body
    /// switched on, the shell to be made active, or, kept off with its
    /// body on, the shell to be put to rest (`resting` 6.1 items 1 – 4)
    /// and its body switched off; its rest samples reset at the countdown
    /// of `params`. Whether the shell is then to be active (`None` when no
    /// element said).
    pub fn give_back(
        &mut self,
        solver: &OdeSolver,
        params: &Params,
        kept: &[KeptBody],
    ) -> Option<bool> {
        if !solver.live(self.serial, self.group) {
            return None;
        }
        let mut active = None;
        for (e, k) in self.elements.iter_mut().zip(kept) {
            // SAFETY: the body lives while its group does.
            unsafe {
                k.write(e.body, false);
                if !e.fixed {
                    dBodyEnable(e.body);
                    active = Some(true);
                }
                if k.on {
                    dBodyEnable(e.body);
                    active = Some(true);
                } else if dBodyIsEnabled(e.body) != 0 {
                    active = Some(false);
                    dBodyDisable(e.body);
                }
                let at = sample(e.body);
                e.rest.reset(&e.rest_values, &at, params.rest_countdown);
            }
        }
        self.dirty_draw = true;
        active
    }

    /// `script` 4.3: fixes an element as 5.1 does.
    pub fn fix_element(&mut self, solver: &OdeSolver, element: usize) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        if let Some(e) = self.elements.get_mut(element) {
            fix(e);
        }
    }

    /// `script` 4.3: a fixed element no longer fixed, its body given back
    /// its own mass; its gravity stays off.
    pub fn release_fixed(&mut self, solver: &OdeSolver, element: usize) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        let Some(e) = self.elements.get_mut(element).filter(|e| e.fixed) else {
            return;
        };
        e.fixed = false;
        if let Some(m) = &e.own {
            // SAFETY: the body lives while its group does; `m` is a dMass.
            unsafe { dBodySetMass(e.body, m) };
        }
    }

    /// `resting` 6.2: the shell has an owner object, whose spawn gave the
    /// object's processing one reference.
    pub fn set_owner(&mut self) {
        self.owner = Some(1);
    }

    /// `resting` 6.2: the shell's transform taken for its object through
    /// the full path (every element's frame brought up to date).
    pub fn transform_taken(&mut self) {
        if self.processing < 0
            && let Some(refs) = &mut self.owner
        {
            *refs -= 1;
            self.processing = 0;
        }
    }

    /// `resting` 6.2: whether its owner object is processed (its processing
    /// references above 0); without an owner, true.
    pub fn processed(&self) -> bool {
        self.owner.is_none_or(|refs| refs > 0)
    }

    /// Its processing count (`resting` 6.2).
    pub fn processing(&self) -> i32 {
        self.processing
    }

    /// Whether any element's body is switched on (`resting` 3).
    pub fn any_switched_on(&self, solver: &OdeSolver) -> bool {
        solver.live(self.serial, self.group)
            // SAFETY: the bodies live while their group does.
            && self.elements.iter().any(|e| unsafe { dBodyIsEnabled(e.body) } != 0)
    }

    /// An element's rest state (`resting` 5.2).
    pub fn rest_state(&self, element: usize) -> Option<&RestState> {
        self.elements.get(element).map(|e| &e.rest)
    }
}

/// `a` blended toward `b` by `f` (8.2): origins linearly, rotations along
/// the shorter arc between them.
fn blend(a: &Mat4, b: &Mat4, f: f32) -> Mat4 {
    let (qa, qb) = (quaternion(a), quaternion(b));
    let mut c: f32 = (0..4).map(|i| qa[i] * qb[i]).sum();
    let sign = if c < 0.0 {
        c = -c;
        -1.0
    } else {
        1.0
    };
    let (wa, wb) = if c > 1.0 - 1e-6 {
        (1.0 - f, f)
    } else {
        let theta = c.min(1.0).acos();
        let s = theta.sin();
        (((1.0 - f) * theta).sin() / s, (f * theta).sin() / s)
    };
    let q: [f32; 4] = std::array::from_fn(|i| wa * qa[i] + sign * wb * qb[i]);
    let mut m = rotation_matrix(q);
    for k in 0..3 {
        m[3][k] = a[3][k] + f * (b[3][k] - a[3][k]);
    }
    m
}

/// The unit quaternion (x, y, z, w) of a frame's rotation (row vectors).
fn quaternion(m: &Mat4) -> [f32; 4] {
    let t = m[0][0] + m[1][1] + m[2][2];
    let q = if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        [
            (m[1][2] - m[2][1]) / s,
            (m[2][0] - m[0][2]) / s,
            (m[0][1] - m[1][0]) / s,
            0.25 * s,
        ]
    } else if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt() * 2.0;
        [
            0.25 * s,
            (m[1][0] + m[0][1]) / s,
            (m[2][0] + m[0][2]) / s,
            (m[1][2] - m[2][1]) / s,
        ]
    } else if m[1][1] > m[2][2] {
        let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt() * 2.0;
        [
            (m[1][0] + m[0][1]) / s,
            0.25 * s,
            (m[2][1] + m[1][2]) / s,
            (m[2][0] - m[0][2]) / s,
        ]
    } else {
        let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt() * 2.0;
        [
            (m[2][0] + m[0][2]) / s,
            (m[2][1] + m[1][2]) / s,
            0.25 * s,
            (m[0][1] - m[1][0]) / s,
        ]
    };
    let len = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    q.map(|c| c / len)
}

/// The frame of rotation `q` ([`quaternion`]'s inverse) at the origin.
fn rotation_matrix(q: [f32; 4]) -> Mat4 {
    let len = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    let [x, y, z, w] = q.map(|c| c / len);
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + w * z),
            2.0 * (x * z - w * y),
            0.0,
        ],
        [
            2.0 * (x * y - w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + w * x),
            0.0,
        ],
        [
            2.0 * (x * z + w * y),
            2.0 * (y * z - w * x),
            1.0 - 2.0 * (x * x + y * y),
            0.0,
        ],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// An element's body as the library holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyState {
    pub position: Vec3,
    /// ODE's `R` (`world = R · local`), by rows.
    pub rotation: [Vec3; 3],
    pub mass: f32,
    pub inertia: [Vec3; 3],
    pub linear: Vec3,
    pub angular: Vec3,
    pub enabled: bool,
    pub gravity: bool,
}

impl Grouped for OdeShell {
    fn group(&self) -> GroupId {
        self.group
    }

    fn before_solve(&mut self, solver: &mut OdeSolver, _: &Params) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        if let Some(on) = self.gravity.take() {
            for e in self.elements.iter().filter(|e| !e.fixed) {
                // SAFETY: the body lives while its group does.
                unsafe { dBodySetGravityMode(e.body, c_int::from(on)) };
            }
        }
    }

    fn class(&self) -> Class {
        self.class
    }

    fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    fn geometries(&self, solver: &OdeSolver, out: &mut Vec<Geom>) {
        self.place(solver, out);
    }

    fn level_state(&mut self, geom: usize) -> Option<&mut LevelState> {
        self.level.get_mut(geom)
    }

    fn wake(&mut self, solver: &OdeSolver) {
        OdeShell::wake(self, solver);
    }

    /// collision-damage.md 2.1: every shell geometry carries the shell
    /// routine.
    fn triangle_routine(&self, _geom: usize) -> Option<Routine> {
        Some(Routine::Shell)
    }

    fn receiver(&self, geom: usize) -> Option<(usize, f32)> {
        self.receivers.get(geom).copied().flatten()
    }

    fn ignored(&self, _geom: usize) -> Option<ObjectId> {
        self.ignored
    }

    fn ray_mark(&self) -> bool {
        self.ray_mark
    }
}

impl Object for OdeShell {
    fn kind(&self) -> Kind {
        Kind::Shell
    }

    fn has_geometry(&self) -> bool {
        self.has_geometry
    }

    fn height(&self) -> f32 {
        self.height
    }

    /// Takes effect at its next solving (a resting shell is not stepped
    /// before); a fixed element keeps its gravity off (5.1).
    fn set_gravity(&mut self, on: bool) {
        self.gravity = Some(on);
    }

    /// A constant force's step (`world` 4.3): the shell's own force
    /// application, [`OdeShell::apply_force`] (`script` 2.2). The world
    /// calls it on active shells, whose bodies live.
    fn add_force(&mut self, force: Vec3) {
        self.shell_force(force);
    }

    fn pre_step(&mut self, _: &Params) {}

    /// `resting` 5.6: every element's post-step work, in order (an active
    /// shell's bodies live), then its box updated (`contacts` 1.5); whether
    /// no body is left switched on, so the shell comes to rest
    /// (`resting` 3, 6.1).
    fn post_step(&mut self, params: &Params) -> bool {
        // SAFETY: an active shell's group, and so its bodies, live.
        unsafe {
            for e in &mut self.elements {
                e.post_step(params.step, params.rest_countdown);
            }
            self.update();
        }
        self.dirty_draw = true;
        // SAFETY: as above.
        self.elements
            .iter()
            .all(|e| unsafe { dBodyIsEnabled(e.body) } == 0)
    }

    /// `resting` 6.2: it grows by 1; at 1 or more with an owner it becomes 0
    /// and the owner's processing gains a reference.
    fn joined_active(&mut self) {
        self.processing += 1;
        if self.processing >= 1
            && let Some(refs) = &mut self.owner
        {
            self.processing = 0;
            *refs += 1;
        }
    }

    /// `resting` 6.2: it drops by 1. Coming to rest tells the owner, which
    /// does nothing in single play; the breaking check (PH-13) and the
    /// "ignore characters once at rest" mark (none in the data,
    /// `contacts` 1.3) are not made (`resting` 6.1).
    fn left_active(&mut self) {
        self.processing -= 1;
    }

    fn clear_level_contacts(&mut self) {
        self.level.iter_mut().for_each(LevelState::clear);
    }
}

#[cfg(test)]
mod tests;
