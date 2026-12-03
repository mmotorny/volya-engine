// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A character body as an object of the physics world: the player's
//! (docs/behavior/physics-contacts.md 5, 7) or another creature's
//! (docs/behavior/character-bodies.md 4, cited as `cb`): class 0x4 | 0x10,
//! its four shapes (bottom sphere, torso cylinder, head sphere, outer
//! sphere; level-cform.md 5.1) meeting the movable bodies and the other
//! character bodies, the outer sphere's contacts only setting "blocked"
//! (player-body-contacts.md 6, cited as `pbc`), the others under the
//! body's rules (`pbc` 2.2) made joints of the two bodies; every contact
//! with a movable body reaching the rules sets the touch flag
//! (step-assistance-movable-bodies.md 2.1); the torso cylinder's by the
//! game's cylinder–box and cylinder–sphere colliders (physics-contacts.md
//! 4.3). A contact between two character bodies goes through both bodies'
//! rules (`pbc` 3.4). Another creature's callback then zeroes the friction
//! while its body moves or is airborne, and between character bodies sets
//! its touch flag and clears its obstacle contact (`cb` 4.1). The player's
//! body also carries its three restrictor cylinders (`pbc` 1.1, 1.2, 3.5),
//! met by the other creatures' bodies by their spacing types ([`Spacing`]).
//!
//! A character body is the movement's own solver
//! (docs/architecture/simulation.md), so in the library it is a stand-in
//! body of its mass that never turns, placed at each world step where its
//! movement step began, at the velocity it left, without gravity: the
//! other body receives the reaction, and the change the contacts made to
//! the stand-in's velocity goes back to the character's body
//! ([`crate::collision::body::PlayerBody::react`]). Its level contacts
//! stay the movement's (none here meets the level).

use super::collide::{Draft, Geom, bounds_of};
use super::probe::{KeptBody, limit_linear};
use super::{
    BodyId, Contact, ContactKind, DMass, DxBody, GroupId, Grouped, OdeSolver, Real, STEPPING,
};
use crate::collision::body::{
    self, OUTER_HEIGHT, OUTER_RADIUS, Reaction, Shape as Part, WorldStep,
};
use crate::collision::geometry::{Vec3, add, scale, sub};
use crate::physics::contacts::{Bounds, Class};
use crate::physics::shell::Shape;
use crate::physics::{Kind, Object, Params};

unsafe extern "C" {
    fn dBodyCreate(w: *mut super::DxWorld) -> *mut DxBody;
    fn dBodySetMass(b: *mut DxBody, mass: *const DMass);
    fn dBodySetPosition(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetRotation(b: *mut DxBody, r: *const Real);
    fn dBodySetLinearVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetAngularVel(b: *mut DxBody, x: Real, y: Real, z: Real);
    fn dBodySetGravityMode(b: *mut DxBody, mode: std::ffi::c_int);
    fn dMassSetSphereTotal(m: *mut DMass, total: Real, radius: Real);
}

/// The stand-in's inertia is its sphere's times this: it does not turn.
const STIFF_INERTIA: f32 = 1e8;
/// The outer sphere's position among the shapes, then the restrictor
/// cylinders' of kinds 0, 1, 2.
const OUTER: usize = 3;
const CYLINDERS: usize = 4;
const PARTS: [Part; 3] = [Part::Bottom, Part::Torso, Part::Head];

/// The spacing types (`pbc` 3.5).
pub const SPACING_STALKER: u8 = 0;
/// The type the kind-0 rule switches a stalker to.
pub const SPACING_HELD: u8 = 1;
pub const SPACING_MEDIUM_MONSTER: u8 = 2;
pub const SPACING_NONE: u8 = 3;
pub const SPACING_ACTOR: u8 = 4;
/// The kind-0 rule's radius factor and greatest depth (`pbc` 3.5).
const KIND_ZERO_FACTOR: f32 = 1.5;
const KIND_ZERO_DEPTH: f32 = 0.05;

/// A character body's spacing (`pbc` 3.5): its spacing type and requested
/// type, its body radius field and its setting (off for stalkers' bodies,
/// on for every other creature's, the player's included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub kind: u8,
    pub requested: u8,
    pub radius: f32,
    pub setting: bool,
}

impl Spacing {
    /// The player's: type 4, its setting on.
    pub const ACTOR: Self = Self {
        kind: SPACING_ACTOR,
        requested: SPACING_ACTOR,
        radius: 0.0,
        setting: true,
    };

    /// `pbc` 3.5's kind-0 rule for this other creature's body, the kind-0
    /// cylinder of `radius`, a contact of `depth`. The second branch's
    /// 0.825 is taken as the first's 1.5 × the kind-0 radius
    /// (TODO(#2023)).
    pub fn kind_zero_rule(&mut self, radius: f32, depth: f32) {
        let limit = KIND_ZERO_FACTOR * radius;
        if self.kind == SPACING_STALKER && self.radius < limit {
            self.kind = SPACING_HELD;
            self.requested = SPACING_HELD;
        } else if self.kind == SPACING_HELD && self.radius > limit {
            self.requested = SPACING_STALKER;
            if depth <= KIND_ZERO_DEPTH {
                self.kind = SPACING_STALKER;
            }
        }
    }
}

/// The player's three restrictor cylinders (player-body-contacts.md 1.1):
/// vertical, of the `length` `E.y` of the box the body was made with,
/// centred `E.y / 2` above the body centre, of the kinds' `radii`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Restrictors {
    pub length: f32,
    pub radii: [f32; 3],
}

impl Restrictors {
    /// Their shapes for a body centred at `c`.
    fn shapes(&self, c: Vec3) -> impl Iterator<Item = Shape> + '_ {
        let centre = add(c, [0.0, 0.5 * self.length, 0.0]);
        self.radii.iter().map(move |&radius| Shape::Cylinder {
            centre,
            direction: [0.0, 1.0, 0.0],
            height: self.length,
            radius,
        })
    }
}

/// The player's body in the world.
#[derive(Debug)]
pub struct OdeCharacter {
    serial: u64,
    group: GroupId,
    body: BodyId,
    /// The movement step this world step meets, taken by its solving.
    step: Option<WorldStep>,
    geoms: Vec<Geom>,
    bounds: Option<Bounds>,
    /// Its restrictor cylinders, in single play.
    restrictors: Option<Restrictors>,
    /// Another creature's body, not the player's (`cb` 4.1).
    creature: bool,
    spacing: Spacing,
    /// The solving's change to the stand-in's velocity, whether a contact
    /// set "blocked", the touch flag and the contacts the rules handled as
    /// made, since last taken.
    reaction: Reaction,
    /// The contacts its rules kept, since it was made.
    kept: u64,
    /// The creature's `bonce_damage_factor_for_objects` with its ragdoll
    /// values (collision-damage.md 4.3, item 2).
    bonce: Option<f32>,
}

impl OdeSolver {
    /// The player's body of mass `mass` in a group of its own.
    pub fn add_character(&mut self, mass: f32) -> OdeCharacter {
        self.add_character_body(mass, false, Spacing::ACTOR)
    }

    /// Another creature's body of mass `mass` and spacing `spacing` in a
    /// group of its own (`cb` 4).
    pub fn add_creature(&mut self, mass: f32, spacing: Spacing) -> OdeCharacter {
        self.add_character_body(mass, true, spacing)
    }

    fn add_character_body(&mut self, mass: f32, creature: bool, spacing: Spacing) -> OdeCharacter {
        let group = self.add_group();
        let g = self.group_mut(group.0);
        let mut m = DMass::default();
        // SAFETY: the world is live; `m` is a valid dMass.
        let body = unsafe {
            let b = dBodyCreate(g.world);
            dMassSetSphereTotal(&mut m, mass, 0.5);
            for k in [0, 5, 10] {
                m.i[k] *= STIFF_INERTIA;
            }
            dBodySetMass(b, &m);
            dBodySetGravityMode(b, 0);
            b
        };
        g.own.push(body);
        g.bodies += 1;
        let id = BodyId(body);
        self.bodies.insert(id, group);
        OdeCharacter {
            serial: self.serial,
            group,
            body: id,
            step: None,
            geoms: Vec::new(),
            bounds: None,
            restrictors: None,
            creature,
            spacing,
            reaction: Reaction::default(),
            kept: 0,
            bonce: None,
        }
    }
}

impl OdeCharacter {
    /// The creature's `bonce_damage_factor_for_objects`, when it has its
    /// ragdoll values (collision-damage.md 4.3, item 2).
    pub fn set_bonce_damage_factor(&mut self, bonce: Option<f32>) {
        self.bonce = bonce;
    }

    pub fn body(&self) -> BodyId {
        self.body
    }

    /// Its spacing as it stands (`pbc` 3.5; `cb` 4.3).
    pub fn spacing(&self) -> Spacing {
        self.spacing
    }

    /// Its restrictor cylinders (player-body-contacts.md 1.1), which its
    /// object box reaches from the next step (1.2).
    pub fn set_restrictors(&mut self, restrictors: Restrictors) {
        self.restrictors = Some(restrictors);
    }

    /// item-physics.md 5.3.1 item 4.6: the linear limit `l` after a search
    /// step of `h` on its body, as the probe's ([`limit_linear`]).
    pub fn limit(&mut self, solver: &OdeSolver, l: f32, h: f32) {
        if solver.live(self.serial, self.group) {
            // SAFETY: the body lives while its group does.
            unsafe { limit_linear(self.body.0, l, h) };
        }
    }

    /// item-physics.md 5.3.1 item 4.5: what the search keeps of its body,
    /// one element (`None` without its group in `solver`).
    pub fn keep(&self, solver: &OdeSolver) -> Option<KeptBody> {
        // SAFETY: the body lives while its group does.
        (solver.live(self.serial, self.group)).then(|| unsafe { KeptBody::of(self.body.0) })
    }

    /// item-physics.md 5.3.1 item 5: its kept state given back. What the
    /// writing does for a character body is unestablished (our choice: its
    /// velocities and on/off state set as kept, nothing else).
    pub fn give_back(&mut self, solver: &OdeSolver, kept: &KeptBody) {
        if solver.live(self.serial, self.group) {
            // SAFETY: the body lives while its group does.
            unsafe { kept.write(self.body.0, true) };
        }
    }

    /// The movement step the next world step meets: the stand-in placed
    /// where it began, at the velocity it left, and the shapes there.
    pub fn set_step(&mut self, solver: &mut OdeSolver, step: WorldStep) {
        if !solver.live(self.serial, self.group) {
            return;
        }
        let c = step.centre;
        let v = step.velocity;
        let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        {
            let _turn = STEPPING.lock().unwrap_or_else(|e| e.into_inner());
            // SAFETY: the body lives while its group does.
            unsafe {
                dBodySetPosition(self.body.0, c[0], c[1], c[2]);
                dBodySetRotation(self.body.0, identity.as_ptr());
                dBodySetLinearVel(self.body.0, v[0], v[1], v[2]);
                dBodySetAngularVel(self.body.0, 0.0, 0.0, 0.0);
            }
        }
        let s = step.shapes;
        let (torso_at, torso_half) = s.torso();
        let up = [0.0, 1.0, 0.0];
        let geom = |shape| Geom {
            shape,
            body: Some(self.body),
            material: step.material,
            meets_level: false,
        };
        self.spacing.radius = s.r;
        self.geoms = vec![
            geom(Shape::Sphere {
                centre: c,
                radius: s.r,
            }),
            geom(Shape::Cylinder {
                centre: add(c, [0.0, torso_at, 0.0]),
                direction: up,
                height: 2.0 * torso_half,
                radius: s.small_radius(),
            }),
            geom(Shape::Sphere {
                centre: add(c, [0.0, s.h, 0.0]),
                radius: s.small_radius(),
            }),
            geom(Shape::Sphere {
                centre: add(c, scale(up, OUTER_HEIGHT * s.r)),
                radius: OUTER_RADIUS * s.r,
            }),
        ];
        // `pbc` 1.1, 1.2: the restrictor cylinders, in the same space, not
        // meeting the level; the box of the space, all its shapes'. Their
        // material is unestablished: index 0, the shapes' when made
        // (TODO(#2023)).
        if let Some(r) = self.restrictors {
            self.geoms.extend(r.shapes(c).map(|shape| Geom {
                shape,
                body: Some(self.body),
                material: 0,
                meets_level: false,
            }));
        }
        self.bounds = bounds_of(&self.geoms);
        self.step = Some(step);
    }

    /// No movement step met: no shapes until the next is set.
    pub fn clear_step(&mut self) {
        self.step = None;
        self.geoms.clear();
        self.bounds = None;
    }

    /// The contacts with movable bodies its rules kept since it was made
    /// (the group limits may still have left some unmade).
    pub fn kept(&self) -> u64 {
        self.kept
    }

    /// What the world's contacts left since last taken: the change to the
    /// velocity, "blocked", the touch flag and the count of contacts made.
    pub fn take_reaction(&mut self) -> Reaction {
        std::mem::take(&mut self.reaction)
    }
}

impl Grouped for OdeCharacter {
    fn group(&self) -> GroupId {
        self.group
    }

    fn after_solve(&mut self, solver: &OdeSolver) {
        let Some(step) = self.step.take() else {
            return;
        };
        if let Some(v) = solver.linear_velocity(self.body) {
            self.reaction.velocity = add(self.reaction.velocity, sub(v, step.velocity));
        }
        self.geoms.clear();
        self.bounds = None;
    }

    fn class(&self) -> Class {
        Class::CHARACTER
    }

    fn bonce_damage_factor(&self) -> Option<f32> {
        self.bonce
    }

    fn bounds(&self) -> Option<Bounds> {
        self.bounds
    }

    fn geometries(&self, _: &OdeSolver, out: &mut Vec<Geom>) {
        out.extend_from_slice(&self.geoms);
    }

    fn spacing(&self) -> Option<Spacing> {
        Some(self.spacing)
    }

    fn set_spacing(&mut self, spacing: Spacing) {
        self.spacing = spacing;
    }

    /// The outer sphere's callback (`pbc` 6): no contact, the step
    /// "blocked". A restrictor cylinder's (`pbc` 3.5): not made unless
    /// both geometries are on character bodies; then the kind-0 rule for
    /// the kind-0 cylinder, and not made unless the other creature's type
    /// is the cylinder's kind (the cylinder's callback only marks a
    /// contact not made, TODO(#2023)).
    fn geometry_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        if geom == OUTER {
            d.made = false;
            self.reaction.blocked = true;
        }
        let (Some(r), Some(k)) = (self.restrictors, geom.checked_sub(CYLINDERS)) else {
            return;
        };
        let other = if first {
            d.characters.1
        } else {
            d.characters.0
        };
        let Some(mut other) = other.filter(|_| d.bodies) else {
            d.made = false;
            return;
        };
        if k == 0 {
            let before = other;
            other.kind_zero_rule(r.radii[0], d.contact.depth);
            if other != before {
                d.respaced = Some(other);
            }
        }
        if usize::from(other.kind) != k {
            d.made = false;
        }
    }

    /// The body's rules (`pbc` 2.2; physics-contacts.md 5: the normal
    /// points towards its shape when it is the first geometry), every
    /// contact of its shapes, made or not, reaching them; the player's
    /// restrictor cylinders' contacts handled apart (`pbc` 1.3, 3.5);
    /// another creature's additions after its rules (`cb` 4.1).
    fn object_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        if geom >= CYLINDERS {
            self.cylinder_contact(first, d);
            return;
        }
        self.rules(geom, first, d);
        if self.creature {
            self.creature_additions(d);
        }
    }
}

impl OdeCharacter {
    /// `pbc` 3.5: the player's object callback on a restrictor cylinder's
    /// contact: "blocked" and friction 0; one still made with a creature
    /// whose setting is off becomes a capped joint on the player's body
    /// alone (the other side the fixed world, its normal towards the
    /// player) and is marked not made, the traction × 0.1; none reaches
    /// the rules.
    fn cylinder_contact(&mut self, first: bool, d: &mut Draft) {
        self.reaction.blocked = true;
        d.contact.surface.mu = 0.0;
        let other = if first {
            d.characters.1
        } else {
            d.characters.0
        };
        if d.made && other.is_some_and(|o| !o.setting) {
            let n = d.contact.normal;
            let contact = Contact {
                kind: ContactKind::Special,
                normal: if first { n } else { scale(n, -1.0) },
                ..d.contact
            };
            d.capped = Some((first, contact));
            d.made = false;
            self.reaction.capped += 1;
        }
    }

    /// `cb` 4.1: another creature's callback after its rules: friction 0
    /// while its body moves or is airborne (a jump is never in progress
    /// for its body); between two character bodies, its touch flag set and
    /// its obstacle contact cleared.
    fn creature_additions(&mut self, d: &mut Draft) {
        let Some(step) = &self.step else {
            return;
        };
        if step.moving || step.airborne {
            d.contact.surface.mu = 0.0;
        }
        if d.bodies && d.characters.0.is_some() && d.characters.1.is_some() {
            self.reaction.touch = true;
            self.reaction.characters = true;
        }
    }

    /// `pbc` 2.2: the body's contact rules on a contact of its shape
    /// `geom`.
    fn rules(&mut self, geom: usize, first: bool, d: &mut Draft) {
        let Some(step) = &self.step else {
            return;
        };
        // step-assistance-movable-bodies.md 2.1: the touch flag, unless the
        // other shape's material is pass-through and the contact not made.
        let other_passes = if first {
            d.pass_through.1
        } else {
            d.pass_through.0
        };
        if d.bodies && !(other_passes && !d.made) {
            self.reaction.touch = true;
        }
        let Some(&part) = PARTS.get(geom) else {
            return;
        };
        if !d.made {
            return;
        }
        let n = d.contact.normal;
        let towards = if first { n } else { scale(n, -1.0) };
        let blocked = step.blocked || self.reaction.blocked;
        let s = &mut d.contact.surface;
        let pair = (s.soft_erp, s.soft_cfm, s.mu);
        let at = (towards, d.contact.position, first);
        match body::movable_contact(part, at, pair, blocked, step) {
            None => d.made = false,
            Some(c) => {
                s.soft_erp = c.erp;
                s.soft_cfm = c.cfm;
                if s.mu.is_finite() {
                    s.mu = c.friction;
                }
                if let Some((normal, depth)) = c.replaced {
                    d.contact.normal = if first { normal } else { scale(normal, -1.0) };
                    d.contact.depth = depth;
                }
                self.reaction.blocked |= c.blocked;
                self.reaction.made += 1;
                self.kept += 1;
            }
        }
    }
}

impl Object for OdeCharacter {
    fn kind(&self) -> Kind {
        Kind::Character
    }

    fn has_geometry(&self) -> bool {
        true
    }

    fn height(&self) -> f32 {
        self.step.map_or(f32::INFINITY, |s| s.centre[1])
    }

    fn set_gravity(&mut self, _: bool) {}

    fn add_force(&mut self, _: Vec3) {}

    fn pre_step(&mut self, _: &Params) {}

    fn post_step(&mut self, _: &Params) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
