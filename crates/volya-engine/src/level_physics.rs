// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's physics world (docs/behavior/physics-world.md, cited by
//! section): made under `st_client_spawning` (1.1) over the ODE solver,
//! its steps run with the player's movement steps (our order: the
//! player's body is one of its objects, docs/behavior/physics-contacts.md
//! 5, and the movement steps it in the player's update), following
//! `ph_frequency` and `ph_iterations` (2.3, 2.4), removed with the level;
//! the contacts of its objects with each other and the level's mesh
//! (physics-contacts.md); and its shells
//! (docs/behavior/physics-shells.md, cited as `shells`): those of the
//! physics objects, hanging lamps and skeleton objects, built as the client
//! creates its objects (`shells` 1, 7): those online at the start and those
//! coming online later (offline-simulation.md 6.3), deleted as they are
//! destroyed (script API L 6).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use crate::core::collision::CollisionWorld;
use crate::core::collision::body::PlayerBody;
use crate::core::collision::body::{BodyBox, BodyConfig, WorldStep};
use crate::core::collision::geometry::{Vec3, dot, normalize, sub};
use crate::core::config::{self, Config};
use crate::core::console::{Console, Value};
use crate::core::creature_body::CreatureBody;
use crate::core::movement::StepHook;
use crate::core::particles::random::Shared;
use crate::core::physics::bone_callbacks::{BoneCallbacks, bone_pose};
use crate::core::physics::collision_damage::{
    CollisionConstants, CollisionHit, NO_OBJECT, Receiver,
};
use crate::core::physics::contact_events::{
    CollideVolume, ContactSound, PairLists, Queue, Queued, Routine, Strike, effects,
};
use crate::core::physics::contacts::level::LevelState;
use crate::core::physics::contacts::{Bounds, Class, bounds, overlap, union};
use crate::core::physics::ode::character::{OdeCharacter, Restrictors, Spacing};
use crate::core::physics::ode::collide::{Draft, Geom};
use crate::core::physics::ode::probe::{KeptBody, OdeProbe, Recording};
use crate::core::physics::ode::shell::OdeShell;
use crate::core::physics::ode::{GroupId, Grouped, JointId, OdeSolver};
use crate::core::physics::shell::{
    self, BoneState, ItemBuild, LampRecord, PhysicsRecord, Shape, Shell, ShellModel, turn,
};
use crate::core::physics::{
    INITIAL_STEP, Kind, LIBRARY_ITERATIONS, Object, ObjectId, Params, Timers, World,
};
use crate::core::vfs::{self, Vfs};
use crate::data::GameData;
use crate::footsteps::MaterialPairs;
use crate::objects::{LevelObject, locate_model};
use crate::script::game_object::physics::{Body, PhysicsShell, PhysicsWorld};
use volya_engine_formats::gamemtl::GameMaterial;
use volya_engine_formats::ltx;
use volya_engine_formats::model::{self, Mat4, transform, transform_point};
use volya_engine_formats::object::{Object as Record, ObjectRecord, Skeleton};

/// What the level's world steps: shells, the player's body
/// (docs/behavior/physics-contacts.md 5) and the other creatures' bodies
/// (docs/behavior/character-bodies.md 4).
pub enum LevelBody {
    Shell(OdeShell),
    Character(OdeCharacter),
    /// The probing body of a search for a free place (item-physics.md
    /// 5.3.1), in the world only while the search runs.
    Probe(OdeProbe),
}

macro_rules! each {
    ($self:expr, $b:ident => $e:expr) => {
        match $self {
            LevelBody::Shell($b) => $e,
            LevelBody::Character($b) => $e,
            LevelBody::Probe($b) => $e,
        }
    };
}

/// The free-place search's angular limit (item-physics.md 5.3.1 item
/// 4.3): (1/h) times this, capped at [`ANGULAR_LIMIT`].
const ANGULAR_STEP: f32 = 0.0261799;
const ANGULAR_LIMIT: f32 = 9.817477;

/// What the free-place search keeps of an object (item-physics.md 5.3.1
/// item 4.5): its elements' states; a character body counts as one, the
/// probe has none.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    Shell(Vec<KeptBody>),
    Character(Option<KeptBody>),
    Probe,
}

impl LevelBody {
    /// item-physics.md 5.3.1 item 4.6: the speed limits `linear` and
    /// `angular` after a search step of `h`: the probe and a character
    /// body use only the linear one, a shell both on each element switched
    /// on.
    pub fn limit(&mut self, solver: &OdeSolver, linear: f32, angular: f32, h: f32) {
        match self {
            Self::Shell(s) => s.limit(solver, linear, angular, h),
            Self::Character(c) => c.limit(solver, linear, h),
            Self::Probe(p) => p.limit(linear, h),
        }
    }

    /// item-physics.md 5.3.1 item 4.5: what the search keeps of it.
    pub fn keep(&self, solver: &OdeSolver) -> Kept {
        match self {
            Self::Shell(s) => Kept::Shell(s.keep(solver)),
            Self::Character(c) => Kept::Character(c.keep(solver)),
            Self::Probe(_) => Kept::Probe,
        }
    }

    /// item-physics.md 5.3.1 item 5: `kept` given back. Whether it is then
    /// to be made active (`Some(true)`) or put to rest (`Some(false)`), as
    /// [`OdeShell::give_back`] says for a shell; `None` for the others.
    pub fn give_back(&mut self, solver: &OdeSolver, params: &Params, kept: &Kept) -> Option<bool> {
        match (self, kept) {
            (Self::Shell(s), Kept::Shell(k)) => s.give_back(solver, params, k),
            (Self::Character(c), Kept::Character(Some(k))) => {
                c.give_back(solver, k);
                None
            }
            _ => None,
        }
    }
}

impl Object for LevelBody {
    fn kind(&self) -> Kind {
        each!(self, b => b.kind())
    }
    fn has_geometry(&self) -> bool {
        each!(self, b => b.has_geometry())
    }
    fn height(&self) -> f32 {
        each!(self, b => b.height())
    }
    fn set_gravity(&mut self, on: bool) {
        each!(self, b => b.set_gravity(on))
    }
    fn add_force(&mut self, force: Vec3) {
        each!(self, b => b.add_force(force))
    }
    fn pre_step(&mut self, params: &Params) {
        each!(self, b => b.pre_step(params))
    }
    fn post_step(&mut self, params: &Params) -> bool {
        each!(self, b => b.post_step(params))
    }
    fn joined_active(&mut self) {
        each!(self, b => b.joined_active())
    }
    fn left_active(&mut self) {
        each!(self, b => b.left_active())
    }
    fn clear_level_contacts(&mut self) {
        each!(self, b => b.clear_level_contacts())
    }
}

impl Grouped for LevelBody {
    fn group(&self) -> GroupId {
        each!(self, b => Grouped::group(b))
    }
    fn before_solve(&mut self, solver: &mut OdeSolver, params: &Params) {
        each!(self, b => b.before_solve(solver, params))
    }
    fn after_solve(&mut self, solver: &OdeSolver) {
        each!(self, b => b.after_solve(solver))
    }
    fn class(&self) -> Class {
        each!(self, b => Grouped::class(b))
    }
    fn bounds(&self) -> Option<Bounds> {
        each!(self, b => b.bounds())
    }
    fn geometries(&self, solver: &OdeSolver, out: &mut Vec<Geom>) {
        each!(self, b => b.geometries(solver, out))
    }
    fn level_state(&mut self, geom: usize) -> Option<&mut LevelState> {
        each!(self, b => b.level_state(geom))
    }
    fn geometry_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        each!(self, b => b.geometry_contact(geom, first, d))
    }
    fn object_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        each!(self, b => b.object_contact(geom, first, d))
    }
    fn wake(&mut self, solver: &OdeSolver) {
        each!(self, b => Grouped::wake(b, solver))
    }
    fn triangle_routine(&self, geom: usize) -> Option<Routine> {
        each!(self, b => b.triangle_routine(geom))
    }
    fn receiver(&self, geom: usize) -> Option<(usize, f32)> {
        each!(self, b => b.receiver(geom))
    }
    fn bonce_damage_factor(&self) -> Option<f32> {
        each!(self, b => b.bonce_damage_factor())
    }
    fn ignored(&self, geom: usize) -> Option<ObjectId> {
        each!(self, b => b.ignored(geom))
    }
    fn ray_mark(&self) -> bool {
        each!(self, b => b.ray_mark())
    }
    fn spacing(&self) -> Option<Spacing> {
        each!(self, b => Grouped::spacing(b))
    }
    fn set_spacing(&mut self, spacing: Spacing) {
        each!(self, b => b.set_spacing(spacing))
    }
}

/// A level object's shell in the world.
struct LevelShell {
    /// The object's id.
    object: u16,
    id: ObjectId,
    /// The joints made, by the name of the bone each was made from.
    joints: Vec<(String, JointId)>,
    /// Its boxes in their elements' frames, with their materials and the
    /// bones that made their elements.
    boxes: Vec<(usize, Shape, u32, Option<usize>)>,
    /// Its physics part as scripts read it (script API M 5.4, `mass`).
    physics: crate::script::game_object::Physics,
    /// The shell as script API Y's members see it (`PhysicsShell::of_shell`).
    script_shell: Rc<PhysicsShell>,
    /// Its bone callbacks (`shells` 8.1).
    callbacks: BoneCallbacks,
    /// The object's transform as the shell holds it (`shells` 8.2), and the
    /// poses of the bones with a callback, by bone, as last updated.
    transform: Mat4,
    poses: Vec<(usize, Mat4)>,
    /// Its object takes its transform through the full path in its client
    /// update (physics-resting.md 6.2: a physics object of a physics type
    /// other than 0), and so stops being processed once its shell rests.
    full_transform: bool,
}

/// A thrown object's launch (physics-throwing.md 2, 4): its launch
/// transform, linear velocity (with its holder's motion) and angular
/// velocity, and whether it is the bolt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thrown {
    pub transform: Mat4,
    pub linear: Vec3,
    pub angular: Vec3,
    pub bolt: bool,
}

/// What is drawn of a level object's shell (`shells` 8): the object's
/// transform and the poses (model space) of the bones with a callback.
#[derive(Clone, Copy, Debug)]
pub struct DrawnShell<'a> {
    pub object: u16,
    pub transform: Mat4,
    pub poses: &'a [(usize, Mat4)],
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The console's physics values in force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsSettings {
    /// `ph_frequency`'s step `h`, s (2.3).
    pub step: f32,
    /// How often `ph_iterations` has run, and its value (2.4).
    pub iterations_runs: u64,
    pub iterations: u32,
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            step: INITIAL_STEP,
            iterations_runs: 0,
            iterations: LIBRARY_ITERATIONS,
        }
    }
}

impl PhysicsSettings {
    pub fn from_console(console: &Console) -> Self {
        let step = match console.value("ph_frequency") {
            Some(Value::Frequency(step)) => step,
            _ => INITIAL_STEP,
        };
        Self {
            step,
            iterations_runs: console.executions("ph_iterations"),
            iterations: console.number("ph_iterations") as u32,
        }
    }

    /// The iteration count the library has: the last one `ph_iterations`
    /// passed, or its own before the command first runs (2.4).
    fn library_iterations(&self) -> u32 {
        if self.iterations_runs > 0 {
            self.iterations
        } else {
            LIBRARY_ITERATIONS
        }
    }
}

/// The world as the engine interface reports it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct PhysicsReport {
    /// The steps run since it was made (3, item 2).
    pub steps: u64,
    /// The step `h`, s, and the iterative solver's iterations.
    pub step: f32,
    pub iterations: u32,
    /// The floor's height, m (4.5).
    pub floor: f32,
    /// The shells in the world, and those active (stepped).
    pub shells: usize,
    pub active: usize,
}

/// The world of one level.
pub struct LevelPhysics {
    world: World<LevelBody, OdeSolver>,
    /// The `ph_iterations` runs the world has followed.
    iterations_runs: u64,
    shells: Vec<LevelShell>,
    /// The models the shells are built from, by object (read at loading,
    /// or why not), and the game materials (`shells` 1, 7).
    models: HashMap<u16, Result<Rc<ShellModel>, String>>,
    /// The models the items' shells are built from as they leave their
    /// holders (item-physics.md 1.3), by item (read at loading, or why
    /// not).
    item_models: HashMap<u16, Result<Rc<ShellModel>, String>>,
    /// The models the thrown objects' shells are built from
    /// (physics-throwing.md 4 step 5), by throwable section (read at
    /// loading, or why not).
    thrown_models: HashMap<String, Result<Rc<ShellModel>, String>>,
    /// The destroyable physics objects' model user data, includes
    /// resolved (or why not), by object (collision-damage.md 4.2).
    user_data: HashMap<u16, UserData>,
    materials: Vec<GameMaterial>,
    /// The next collision-group number (`shells` 5.2, `not_collide_parts`).
    collision_groups: u32,
    /// The player's body in the world (physics-contacts.md 5).
    player: Option<ObjectId>,
    /// The other creatures' bodies and their stand-ins, by object
    /// (character-bodies.md 4), and the level's mesh their steps meet.
    creatures: BTreeMap<u16, LevelCreature>,
    level: Option<Arc<CollisionWorld>>,
    /// The frame's steps still to run, the next one's index, and the
    /// frame's start (2.2).
    pending: u32,
    next: u32,
    frame_ms: u64,
    /// Scratch buffer for element frames during `update_shell`, and indices
    /// of shells whose drawn pose updated since the last `take_changed_drawn`.
    scratch_frames: Vec<Option<Mat4>>,
    changed_shells: Vec<usize>,
    /// What the contacts' events and damage read (collision-damage.md);
    /// none in a level made without them (tests).
    collisions: Option<Collisions>,
    /// The camera's position the contact events measure from (2.1).
    camera: Vec3,
    /// The queued marks and particles (2.6), the collide sounds started
    /// and the receivers' hits since last taken (2.3, 4.4).
    queue: Queue,
    sounds: Vec<ContactSound>,
    hits: Vec<LevelHit>,
    /// The player's object.
    player_object: Option<u16>,
}

/// Another creature's body and its stand-in in the world
/// (character-bodies.md 4): the body is the creature movement's own solver
/// (`volya_engine_core::creature_body`), out while its walk runs.
struct LevelCreature {
    body: Option<CreatureBody>,
    id: ObjectId,
}

/// The physics class of a destroyable physics object
/// (collision-damage.md 4.2).
const DESTROYABLE: &str = "P_DSTRBL";

/// A model's user data read with its includes, or why not.
type UserData = Result<Option<Rc<Config>>, String>;

/// What the contacts' events and collision damage read
/// (docs/behavior/collision-damage.md, cited by section): the collide
/// volumes and constants of `system.ltx` (1), the player's
/// `bonce_damage_factor_for_objects` with its ragdoll values (4.3), the
/// material pairs (`pairs`) and the engine's shared generator.
pub struct Collisions {
    pub volume: CollideVolume,
    pub constants: CollisionConstants,
    pub player_bonce: Option<f32>,
    pub pairs: Arc<MaterialPairs>,
    pub random: Shared,
}

/// A receiver's hit on a level object (collision-damage.md 4.4), its
/// weapon the other object's id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelHit {
    pub object: u16,
    pub hit: CollisionHit,
}

impl LevelPhysics {
    /// 1.2: made with the settings in force, over a level whose bounding
    /// box's lowest y is `lowest_y`. The step hook the level installs does
    /// nothing (3, item 11): it has none.
    pub fn new(settings: PhysicsSettings, lowest_y: f32) -> Self {
        Self {
            world: World::new(
                OdeSolver::new(),
                settings.step,
                settings.library_iterations(),
                lowest_y,
            ),
            iterations_runs: settings.iterations_runs,
            shells: Vec::new(),
            models: HashMap::new(),
            item_models: HashMap::new(),
            thrown_models: HashMap::new(),
            user_data: HashMap::new(),
            materials: Vec::new(),
            collision_groups: 0,
            player: None,
            creatures: BTreeMap::new(),
            level: None,
            pending: 0,
            next: 0,
            frame_ms: 0,
            scratch_frames: Vec::new(),
            changed_shells: Vec::new(),
            collisions: None,
            camera: [0.0; 3],
            queue: Queue::default(),
            sounds: Vec::new(),
            hits: Vec::new(),
            player_object: None,
        }
    }

    /// What the contacts' events and collision damage read, read when the
    /// level's client starts spawning (collision-damage.md 1, [D1]).
    pub fn set_collisions(&mut self, collisions: Collisions) {
        self.collisions = Some(collisions);
    }

    /// The camera's position for the contact events of the steps to come
    /// (collision-damage.md 2.1, item 3).
    pub fn set_camera(&mut self, eye: Vec3) {
        self.camera = eye;
    }

    /// collision-damage.md 2.1 – 2.5: the effects of the triangle
    /// routines' strikes, in order: the collide sounds start, the marks and
    /// particles are queued (2.6).
    fn contact_events(&mut self, strikes: impl IntoIterator<Item = Strike>) {
        let Some(c) = &self.collisions else {
            return;
        };
        for strike in strikes {
            let d = sub(strike.position, self.camera);
            let pair = (c.pairs.table)
                .pair(strike.triangle_material, strike.geometry_material)
                .ok()
                .flatten()
                .and_then(|k| {
                    let l = c.pairs.lists.get(k)?;
                    let lists = PairLists {
                        marks: l.marks.len(),
                        sounds: l.collide.len(),
                        particles: l.particles.len(),
                    };
                    Some((k, lists))
                });
            let mut random = || c.random.next_k();
            let e = effects(&strike, dot(d, d), pair, &c.volume, &mut random);
            self.queue.extend(e.mark);
            self.sounds.extend(e.sound);
            self.queue.extend(e.particles);
            // 2.4: shells have no contact-sound holder; the player's is
            // unestablished (TODO(#1510)).
        }
    }

    /// The level's frame update runs the queued marks and particles once
    /// (collision-damage.md 2.6). TODO(#1509): a mark's drawing is
    /// unestablished; TODO(#1508): so is a particle effect's placement by
    /// its direction and its removal when finished.
    pub fn run_queued(&mut self) -> Vec<Queued> {
        self.queue.run().collect()
    }

    /// The marks and particles queued for the next frame update
    /// (collision-damage.md 2.6).
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The collide sounds started since last taken (collision-damage.md
    /// 2.3).
    pub fn take_contact_sounds(&mut self) -> Vec<ContactSound> {
        std::mem::take(&mut self.sounds)
    }

    /// The receivers' hits since last taken (collision-damage.md 4.4).
    /// TODO(#1511): what a hit does to a destroyable object is PH-14's.
    pub fn take_collision_hits(&mut self) -> Vec<LevelHit> {
        std::mem::take(&mut self.hits)
    }

    /// The step's strikes of the shells' geometries and the receivers'
    /// hits, their objects named by id.
    fn after_step(&mut self) {
        let strikes = self.world.solver_mut().take_strikes();
        self.contact_events(strikes.into_iter().map(|(_, s)| s));
        for h in self.world.solver_mut().take_hits() {
            let object = |id: ObjectId| {
                if Some(id) == self.player {
                    self.player_object
                } else {
                    let creature = self.creatures.iter().find(|(_, c)| c.id == id);
                    (self.shells.iter().find(|s| s.id == id).map(|s| s.object))
                        .or(creature.map(|(&o, _)| o))
                }
            };
            let Some(receiver) = object(h.object) else {
                continue;
            };
            let mut hit = h.hit;
            hit.weapon = h.other.and_then(object).unwrap_or(NO_OBJECT);
            self.hits.push(LevelHit {
                object: receiver,
                hit,
            });
        }
    }

    /// The level's mesh and materials the contacts are made with
    /// (physics-contacts.md 2.1, 3).
    pub fn set_level(&mut self, level: Arc<CollisionWorld>) {
        self.level = Some(Arc::clone(&level));
        self.world.solver_mut().set_level(level);
    }

    /// character-bodies.md 2.1, 4: creature `object`'s body enters the
    /// world, its stand-in of its mass and `spacing` placed where the body
    /// is, switched on as the body is.
    pub fn add_creature(&mut self, object: u16, body: CreatureBody, spacing: Spacing) {
        self.remove_creature(object);
        let mut c = self.world.solver_mut().add_creature(body.mass(), spacing);
        c.set_step(self.world.solver_mut(), body.stand_in());
        let id = self.world.add(LevelBody::Character(c));
        // A character body always has its shapes.
        let _ = self.world.activate(id);
        if !body.active() {
            self.world.put_to_rest(id);
        }
        let body = Some(body);
        self.creatures.insert(object, LevelCreature { body, id });
    }

    /// character-bodies.md 2.2: creature `object`'s body leaves the world
    /// with its stand-in; its spacing as the world left it.
    pub fn remove_creature(&mut self, object: u16) -> Option<Spacing> {
        let c = self.creatures.remove(&object)?;
        let (Some(LevelBody::Character(s)), solver) = self.world.with_solver(c.id) else {
            return None;
        };
        let spacing = s.spacing();
        let group = Grouped::group(s);
        solver.remove_group(group);
        self.world.remove(c.id);
        Some(spacing)
    }

    /// The creatures with a body in the world.
    pub fn creature_objects(&self) -> impl Iterator<Item = u16> + '_ {
        self.creatures.keys().copied()
    }

    /// Creature `object`'s body, unless its walk has it out.
    pub fn creature(&self, object: u16) -> Option<&CreatureBody> {
        self.creatures.get(&object)?.body.as_ref()
    }

    /// Creature `object`'s body taken out for its walk, which may meet the
    /// world meanwhile ([`Self::creature_joins`]); put back with
    /// [`Self::put_creature`].
    pub fn take_creature(&mut self, object: u16) -> Option<CreatureBody> {
        self.creatures.get_mut(&object)?.body.take()
    }

    pub fn put_creature(&mut self, object: u16, body: CreatureBody) {
        if let Some(c) = self.creatures.get_mut(&object) {
            c.body = Some(body);
        }
    }

    /// Creature `object`'s spacing as it stands (player-body-contacts.md
    /// 3.5).
    pub fn creature_spacing(&self, object: u16) -> Option<Spacing> {
        match self.world.get(self.creatures.get(&object)?.id) {
            Some(LevelBody::Character(c)) => Some(c.spacing()),
            _ => None,
        }
    }

    /// character-bodies.md 3.3: whether a collision pass of creature
    /// `object`'s body alone, its stand-in placed as `step` has it, would
    /// join another body to it (physics-contacts.md 1.1: the objects whose
    /// boxes meet its own, the filter, the callbacks deciding which
    /// contacts are made), the player's body placed as `player` has it
    /// (where it is between the world's steps).
    pub fn creature_joins(
        &mut self,
        object: u16,
        step: WorldStep,
        player: Option<WorldStep>,
    ) -> bool {
        let Some(id) = self.creatures.get(&object).map(|c| c.id) else {
            return false;
        };
        let place = |world: &mut World<LevelBody, OdeSolver>, id, step: Option<WorldStep>| {
            let (o, solver) = world.with_solver(id);
            if let Some(LevelBody::Character(c)) = o {
                match step {
                    Some(s) => c.set_step(solver, s),
                    None => c.clear_step(),
                }
            }
        };
        place(&mut self.world, id, Some(step));
        let player_id = self.player.filter(|_| player.is_some());
        if let Some(p) = player_id {
            place(&mut self.world, p, player);
        }
        let joins = self.world.trial_pass(id);
        if let Some(p) = player_id {
            place(&mut self.world, p, None);
        }
        joins
    }

    /// Before a world step: each active creature body's common step
    /// against the level (character-bodies.md 3.4), its stand-in active in
    /// the world while the body is switched on and resting while it is
    /// off, placed where the body's step began (our order, as the
    /// player's: docs/architecture/simulation.md).
    fn creatures_before_step(&mut self) {
        for c in self.creatures.values_mut() {
            let Some(body) = c.body.as_mut() else {
                continue;
            };
            if body.active() {
                if let Some(level) = &self.level {
                    body.world_step(level);
                }
                let _ = self.world.activate(c.id);
            } else if self.world.is_active(c.id) {
                self.world.put_to_rest(c.id);
            }
            let (o, solver) = self.world.with_solver(c.id);
            if let Some(LevelBody::Character(s)) = o {
                s.set_step(solver, body.stand_in());
            }
        }
    }

    /// After a world step: each creature body takes its stand-in's
    /// reaction, and one a contact woke is switched on
    /// (physics-contacts.md 1.2, 1.5).
    fn creatures_after_step(&mut self) {
        for c in self.creatures.values_mut() {
            let Some(body) = c.body.as_mut() else {
                continue;
            };
            if self.world.is_active(c.id) && !body.active() {
                body.switch_on();
            }
            let (o, solver) = self.world.with_solver(c.id);
            if let Some(LevelBody::Character(s)) = o {
                body.react(s.take_reaction());
                // Where the body is until the next step, for the tries.
                s.set_step(solver, body.placed());
            }
        }
    }

    /// The player's body of `config`'s mass enters the world, active
    /// (physics-contacts.md 5), made with box 0 and so its restrictor
    /// cylinders of box 0's height (player-body-contacts.md 1.1: the game
    /// is single play); `object` the player's object.
    pub fn add_player(&mut self, config: &BodyConfig, object: u16) -> io::Result<()> {
        let mut c = self.world.solver_mut().add_character(config.mass);
        c.set_restrictors(Restrictors {
            length: 2.0 * config.boxes[0][1],
            radii: config.restrictor_radii,
        });
        c.set_bonce_damage_factor(self.collisions.as_ref().and_then(|c| c.player_bonce));
        self.player_object = Some(object);
        let id = self.world.add(LevelBody::Character(c));
        self.world.activate(id).map_err(|e| invalid(e.0))?;
        self.player = Some(id);
        Ok(())
    }

    /// 2.2: a frame of display frame time `dt_f` starting at `now_ms`
    /// begins: its steps run with the movement's ([`Self::steps`]), any
    /// left at [`Self::end_frame`].
    pub fn begin_frame(&mut self, dt_f: f32, now_ms: u64) {
        self.pending = self.world.frame_count(dt_f);
        self.next = 0;
        self.frame_ms = now_ms;
    }

    /// The frame's next step, if one is left, meeting the movement step
    /// `body` just ran: the player's body placed where that step began, and
    /// the reaction of its contacts with movable bodies handed back
    /// (physics-contacts.md 5, 7).
    pub fn player_step(&mut self, body: &mut PlayerBody) {
        // collision-damage.md 2.1: the creature routine of the player's
        // shapes in the movement step just run.
        let strikes = body.take_strikes();
        self.contact_events(strikes);
        if self.pending == 0 {
            return;
        }
        if let Some(id) = self.player {
            let (o, solver) = self.world.with_solver(id);
            if let Some(LevelBody::Character(c)) = o {
                c.set_step(solver, body.world_step());
            }
        }
        self.run_step();
        if let Some(id) = self.player
            && let Some(LevelBody::Character(c)) = self.world.get_mut(id)
        {
            body.react(c.take_reaction());
        }
    }

    fn run_step(&mut self) {
        self.creatures_before_step();
        self.world.frame_step(self.frame_ms, self.next);
        self.creatures_after_step();
        self.next += 1;
        self.pending -= 1;
        self.after_step();
    }

    /// The contacts of the player's body with movable bodies its rules
    /// kept since it entered the world (physics-contacts.md 5).
    pub fn player_contacts(&self) -> u64 {
        match self.player.and_then(|id| self.world.get(id)) {
            Some(LevelBody::Character(c)) => c.kept(),
            _ => 0,
        }
    }

    /// The frame's steps the movement's did not run (2.2).
    pub fn end_frame(&mut self) {
        while self.pending > 0 {
            self.run_step();
        }
    }

    /// The movement's step hook running the frame's steps (2.2) from
    /// `now_ms`.
    pub fn steps(&mut self, now_ms: u64) -> PhysicsSteps<'_> {
        PhysicsSteps {
            physics: self,
            now_ms,
        }
    }

    pub fn world(&self) -> &World<LevelBody, OdeSolver> {
        &self.world
    }

    /// The console's values before a frame, `dt_f` the display frame time
    /// as it stands: a new step resets the accumulator (2.3); each run of
    /// `ph_iterations` passes its value (2.4).
    pub fn follow(&mut self, settings: PhysicsSettings, dt_f: f32) {
        if settings.step != self.world.params().step {
            self.world.set_step(settings.step, dt_f);
        }
        if settings.iterations_runs != self.iterations_runs {
            self.iterations_runs = settings.iterations_runs;
            self.world.set_iterations(settings.iterations);
        }
    }

    pub fn report(&self) -> PhysicsReport {
        let w = &self.world;
        PhysicsReport {
            steps: w.counter(),
            step: w.params().step,
            iterations: w.params().iterations,
            floor: w.floor(),
            shells: self.shells.len(),
            active: (self.shells.iter()).filter(|s| w.is_active(s.id)).count(),
        }
    }

    /// 2.2: the frame's steps, `dt_f` the display frame time and `now_ms`
    /// the millisecond clock at the frame's start; returns the steps run.
    pub fn frame(&mut self, dt_f: f32, now_ms: u64) -> u32 {
        let n = self.world.frame(dt_f, now_ms);
        self.after_step();
        n
    }

    /// The statistics overlay's physics timers since last taken (6).
    pub fn take_timers(&mut self) -> Timers {
        self.world.take_timers()
    }

    /// The shells of `objects` online at the start (`shells` 1): physics
    /// objects by their physics type (4), hanging lamps with a shell (5.3)
    /// and skeleton objects, each model read once; `materials` the game
    /// materials (the collision world's). The models of those that may
    /// come online later (`objects`' others) are read now too, as their
    /// visuals are, for [`Self::spawn_shell`]; one that fails to read
    /// fails that object's spawn. An object without a model has none (our
    /// choice: none in the data).
    pub fn load_shells(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        dir: &str,
        objects: &[LevelObject],
        materials: &[GameMaterial],
    ) -> io::Result<()> {
        self.materials = materials.to_vec();
        let mut models: HashMap<String, Result<Rc<ShellModel>, String>> = HashMap::new();
        let mut users: HashMap<String, UserData> = HashMap::new();
        for o in objects {
            let visual = match &o.record.object {
                Record::PhysicsObject(p) => &p.visual,
                Record::HangingLamp(l) => &l.visual,
                Record::SkeletonObject(s) => &s.visual,
                _ => continue,
            };
            if visual.model.is_empty() {
                continue;
            }
            let path = locate_model(tree, data, dir, &visual.model)?;
            let model = match models.get(&path) {
                Some(m) => m.clone(),
                None => {
                    let m = (vfs::read(tree, &path))
                        .and_then(|bytes| ShellModel::read(&bytes))
                        .map(Rc::new)
                        .map_err(|e| format!("{path}: {e}"));
                    models.insert(path.clone(), m.clone());
                    m
                }
            };
            self.models.insert(o.id, model);
            // collision-damage.md 4.2: a destroyable physics object's model
            // user data, its includes resolved against `config\`, for its
            // receiver at spawn.
            if o.record.class_id.as_str() == DESTROYABLE {
                let user = match users.get(&path) {
                    Some(u) => u.clone(),
                    None => {
                        let base = data.aliases.dir("$game_config$")?;
                        let u = (vfs::read(tree, &path))
                            .and_then(|bytes| model::user_data(&bytes))
                            .and_then(|text| match text {
                                Some(t) => config::parse_in(tree, &t, base).map(Some),
                                None => Ok(None),
                            })
                            .map(|u| u.map(Rc::new))
                            .map_err(|e| format!("{path}: {e}"));
                        users.insert(path, u.clone());
                        u
                    }
                };
                self.user_data.insert(o.id, user);
            }
        }
        for o in objects.iter().filter(|o| o.online) {
            self.spawn_shell(o.id, &o.record)?;
        }
        Ok(())
    }

    /// The models of `items`, the items that may leave their holders in
    /// play (item-physics.md 1.3: each item's shell comes from its model's
    /// bone data), each file read once; one without a visual has none. A
    /// model that fails to read fails that item's drop.
    pub fn load_item_models(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        dir: &str,
        items: &[LevelObject],
    ) -> io::Result<()> {
        let mut models: HashMap<String, Result<Rc<ShellModel>, String>> = HashMap::new();
        for o in items {
            let Some(name) = crate::objects::visual_name(o) else {
                continue;
            };
            let path = locate_model(tree, data, dir, &name)?;
            let model = models
                .entry(path.clone())
                .or_insert_with(|| {
                    (vfs::read(tree, &path))
                        .and_then(|bytes| ShellModel::read(&bytes))
                        .map(Rc::new)
                        .map_err(|e| format!("{path}: {e}"))
                })
                .clone();
            self.item_models.insert(o.id, model);
        }
        Ok(())
    }

    /// The models of the throwables' sections `sections` (section, visual
    /// name), for the shells of the objects they throw
    /// (physics-throwing.md 4 step 5, item-physics.md 1.3), each file read
    /// once. A model that fails to read fails that section's launches.
    pub fn load_thrown_models(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        dir: &str,
        sections: &[(String, String)],
    ) -> io::Result<()> {
        let mut models: HashMap<String, Result<Rc<ShellModel>, String>> = HashMap::new();
        for (section, name) in sections {
            let path = locate_model(tree, data, dir, name)?;
            let model = models
                .entry(path.clone())
                .or_insert_with(|| {
                    (vfs::read(tree, &path))
                        .and_then(|bytes| ShellModel::read(&bytes))
                        .map(Rc::new)
                        .map_err(|e| format!("{path}: {e}"))
                })
                .clone();
            self.thrown_models.insert(section.clone(), model);
        }
        Ok(())
    }

    /// Section `section`'s thrown objects built from `model` with
    /// `materials` (tests).
    #[cfg(test)]
    pub(crate) fn set_thrown_model(
        &mut self,
        section: &str,
        model: ShellModel,
        materials: Vec<GameMaterial>,
    ) {
        self.thrown_models
            .insert(section.to_owned(), Ok(Rc::new(model)));
        self.materials = materials;
    }

    /// physics-throwing.md 4 steps 5 – 9: thrown object `object` of
    /// throwable section `section`, without a shell yet, gets its shell by
    /// the item build (item-physics.md 1.2) at the launch transform,
    /// activated there, not switched off, every element's body with the
    /// launch's linear and angular velocities, without the free-place
    /// search; it carries the ray mark, its holder rule ignores the
    /// player's body (the root holder, a living being), and its drags are
    /// 0 / 0 (the bolt's then 0.0001 / 0.05) with velocity divisors 1.
    /// The drags and divisors are set before the activation, which no step
    /// separates from them. Whether one was made (none without a model
    /// read for the section, or with a shell already). Its transform is
    /// read back by the frame's update (section 5, item-physics.md 7).
    pub fn launch_item(&mut self, object: u16, section: &str, launch: &Thrown) -> io::Result<bool> {
        use crate::core::physics::launch::{BOLT_DRAGS, LAUNCH_DIVISORS, LAUNCH_DRAGS};
        if self.shell(object).is_some() {
            return Ok(false);
        }
        let Some(model) = self.thrown_models.get(section) else {
            return Ok(false);
        };
        let model = model.clone().map_err(invalid)?;
        let mut shell = shell::item(&model, ItemBuild::Item, launch.transform, &self.materials)?;
        shell.switched_off = false;
        shell.set_drags(if launch.bolt {
            BOLT_DRAGS
        } else {
            LAUNCH_DRAGS
        });
        for e in &mut shell.elements {
            (e.motion.linear_divisor, e.motion.angular_divisor) = LAUNCH_DIVISORS;
        }
        let params = *self.world.params();
        let mut body = self.world.solver_mut().activate_shell(&params, &shell);
        let solver = self.world.solver();
        body.set_linear_velocity(solver, launch.linear);
        body.set_angular_velocity(solver, launch.angular);
        body.set_ray_mark();
        body.set_ignored(self.player);
        self.add_activated(object, body, &shell, &model, false)?;
        Ok(true)
    }

    /// item-physics.md 5.3: item `object`, its transform `x`, gets its
    /// shell by `build` (section 1) when it has a model and no shell yet,
    /// activated at `x`, not switched off (step 2); the free-place search
    /// ([`Self::free_place`]) moves it by the probe's displacement (step
    /// 5); every element's linear velocity is then **v** = R[2] · 2 · 2 (its
    /// third axis times 4), its angular velocity zero (step 6). Whether one
    /// was made. The shell's transform is read back by the level's frame
    /// update (step 7, section 7: the blended read). The search's fatal
    /// errors are errors.
    pub fn drop_item(&mut self, object: u16, build: ItemBuild, x: Mat4) -> io::Result<bool> {
        if self.shell(object).is_some() {
            return Ok(false);
        }
        let Some(model) = self.item_models.get(&object) else {
            return Ok(false);
        };
        let model = model.clone().map_err(invalid)?;
        let mut shell = shell::item(&model, build, x, &self.materials)?;
        let params = *self.world.params();
        let mut body = self.world.solver_mut().activate_shell(&params, &shell);
        // The shell enters the world after the search: out of the spatial
        // registry while it runs (5.3.1 item 3), and set aside by the
        // freezing, it is neither met nor stepped.
        let by = self.free_place(&body, &x)?;
        body.translate(self.world.solver(), &params, by);
        for (c, d) in by.iter().enumerate() {
            shell.transform[3][c] += d;
        }
        self.add_activated(object, body, &shell, &model, false)?;
        let v = [x[2][0], x[2][1], x[2][2]].map(|c| c * 2.0 * 2.0);
        self.with_ode_shell(object, |s, solver| s.set_linear_velocity(solver, v));
        Ok(true)
    }

    /// item-physics.md 5.3.1: the search for a free place for the shell
    /// `body` activated at `x`, out of the world: a probing box of the
    /// shell's extents along `x`'s axes, stepped alone in the frozen world
    /// until its contacts are shallower than 0.01 (up to 10 rounds of 15
    /// steps). The probe's displacement (its final position − its starting
    /// centre), by which the shell is to move whether or not the search
    /// succeeded. The world's fatal errors are errors.
    ///
    /// The probe's gravity stays on, as every body is made. Every active
    /// object is given the two speed limits after each step
    /// ([`LevelBody::limit`]); the objects active when the steps begin
    /// (the probe and those the contacts-only pass woke) have their
    /// elements' velocities and on/off states kept then and given back
    /// after the last step ([`LevelBody::keep`], [`LevelBody::give_back`]).
    fn free_place(&mut self, body: &OdeShell, x: &Mat4) -> io::Result<Vec3> {
        let fatal = |e: crate::core::physics::Fatal| invalid(e.0);
        let axes: [Vec3; 3] = std::array::from_fn(|k| [x[k][0], x[k][1], x[k][2]]);
        // 1. The extents along the axes.
        let mut geoms = Vec::new();
        body.geometries(self.world.solver(), &mut geoms);
        if geoms.is_empty() {
            return Ok([0.0; 3]);
        }
        let mut least = [f32::INFINITY; 3];
        let mut greatest = [f32::NEG_INFINITY; 3];
        for g in &geoms {
            for (k, axis) in axes.iter().enumerate() {
                let (lo, hi) = extent(&g.shape, *axis);
                least[k] = least[k].min(lo);
                greatest[k] = greatest[k].max(hi);
            }
        }
        let lengths: Vec3 = std::array::from_fn(|k| greatest[k] - least[k]);
        let centre: Vec3 = std::array::from_fn(|c| {
            (0..3)
                .map(|k| axes[k][c] * (least[k] + greatest[k]) * 0.5)
                .sum()
        });
        // 2. The probe.
        let made = self.world.solver_mut().add_probe(centre, axes, lengths);
        let id = self.world.add(LevelBody::Probe(made));
        // 4.1.
        self.world.activate(id).map_err(fatal)?;
        self.world.freeze().map_err(fatal)?;
        self.world.activate(id).map_err(fatal)?;
        // 4.2: the start depth, the sum of the depths.
        if let Some(p) = probe(&mut self.world, id) {
            p.record(Recording::Sum);
        }
        self.world.contacts_only();
        let d = probe(&mut self.world, id).map_or(0.0, |p| p.depth());
        // 4.3: the two limits.
        let h = self.world.params().step;
        let longest = lengths.into_iter().fold(f32::NEG_INFINITY, f32::max);
        let linear = ((1.0 / h) * d / 15.0).min(((1.0 / h) * longest / 15.0).min(150.0));
        let angular = ((1.0 / h) * ANGULAR_STEP).min(ANGULAR_LIMIT);
        // 4.5: the kept state.
        let kept: Vec<_> = (self.world.active().into_iter())
            .map(|o| (o, self.world.get(o).map(|b| b.keep(self.world.solver()))))
            .collect();
        // 4.4, 4.6.
        'rounds: for _ in 0..10 {
            for _ in 0..15 {
                if let Some(p) = probe(&mut self.world, id) {
                    p.record(Recording::Deepest);
                }
                self.world.step(self.frame_ms, self.frame_ms);
                for o in self.world.active() {
                    if let (Some(b), solver) = self.world.with_solver(o) {
                        b.limit(solver, linear, angular, h);
                    }
                }
                let Some(p) = probe(&mut self.world, id) else {
                    break 'rounds;
                };
                if p.depth() < 0.01 {
                    break 'rounds;
                }
            }
        }
        // 5: the given-back state.
        let params = *self.world.params();
        for (o, k) in kept {
            let Some(k) = k else { continue };
            let active = match self.world.with_solver(o) {
                (Some(b), solver) => b.give_back(solver, &params, &k),
                _ => None,
            };
            match active {
                Some(true) => self.world.activate(o).map_err(fatal)?,
                Some(false) => self.world.put_to_rest(o),
                None => {}
            }
        }
        // 6.
        self.world.unfreeze().map_err(fatal)?;
        let end = probe(&mut self.world, id).map_or(centre, |p| p.position());
        self.world.deactivate(id).map_err(fatal)?;
        if let Some(LevelBody::Probe(p)) = self.world.remove(id) {
            self.world.solver_mut().delete_probe(p);
        }
        Ok(std::array::from_fn(|c| end[c] - centre[c]))
    }

    /// item-physics.md 5.5, event 29: item `object`'s shell's first element
    /// put at `to` ([`OdeShell::put_first_at`]), its rotation, velocities
    /// and on/off state kept; switched on, its shell is made active. The
    /// object's transform follows in the frame's update (section 7).
    /// Whether it has a shell (without one nothing happens).
    pub fn put_item(&mut self, object: u16, to: Vec3) -> bool {
        let Some(k) = self.shells.iter().position(|s| s.object == object) else {
            return false;
        };
        let id = self.shells[k].id;
        let params = *self.world.params();
        let on = match self.world.with_solver(id) {
            (Some(LevelBody::Shell(s)), solver) => s.put_first_at(solver, &params, to),
            _ => None,
        };
        if on == Some(true) {
            // Never frozen here: the world is frozen only inside its
            // procedures.
            let _ = self.world.activate(id);
        }
        true
    }

    /// `shells` 1, 7: object `object` spawns from its record `record`
    /// (online at the start, or coming online later, offline-simulation.md
    /// 6.3: built from its records): its shell built by its kind from the
    /// model read at loading, then activated. Whether one was built: none
    /// for an object of another kind, without a model, one already with a
    /// shell, or whose model the level did not read. The build's fatal
    /// errors (9) are errors.
    pub fn spawn_shell(&mut self, object: u16, record: &ObjectRecord) -> io::Result<bool> {
        if self.shell(object).is_some() {
            return Ok(false);
        }
        let Some(model) = self.models.get(&object) else {
            return Ok(false);
        };
        let model = model.clone().map_err(invalid)?;
        let h = &record.header;
        let named = |e: io::Error| invalid(format!("{}: {e}", h.name.as_str()));
        let materials = &self.materials;
        let (custom, skeleton) = match &record.object {
            Record::PhysicsObject(p) => (&p.object.custom_data, &p.skeleton),
            Record::HangingLamp(l) => (&l.object.custom_data, &l.skeleton),
            Record::SkeletonObject(s) => (&s.object.custom_data, &s.skeleton),
            _ => return Ok(false),
        };
        // Custom data that is not LTX text has no keys (our choice).
        let custom = ltx::parse(custom.as_bytes()).ok();
        let x = transform(h.position, h.angles);
        let state = bone_state(skeleton);
        let shell = match &record.object {
            Record::PhysicsObject(p) => {
                let r = PhysicsRecord {
                    physics_type: p.physics_type,
                    mass: p.mass,
                    fixed_bones: &p.fixed_bones,
                    skeleton_flags: p.skeleton.flags,
                    startup_animation: &p.skeleton.startup_animation,
                    custom_data: custom.as_ref(),
                    transform: x,
                    bone_state: state,
                };
                let Some(mut s) = shell::physics_object(&model, &r, materials).map_err(named)?
                else {
                    return Ok(false);
                };
                shell::apply_parts_keys(&mut s, &model, &mut self.collision_groups);
                s
            }
            Record::HangingLamp(l) => {
                let r = LampRecord {
                    light_flags: l.light_flags,
                    fixed_bones: &l.fixed_bones,
                    custom_data: custom.as_ref(),
                    transform: x,
                    bone_state: state,
                };
                let Some(s) = shell::hanging_lamp(&model, &r, materials).map_err(named)? else {
                    return Ok(false);
                };
                s
            }
            _ => shell::skeleton_object(&model, skeleton.flags, x, state, materials)
                .map_err(named)?,
        };
        let full_transform =
            matches!(&record.object, Record::PhysicsObject(p) if p.physics_type != 0);
        (self.add_shell(object, &shell, &model, full_transform)).map_err(named)?;
        // collision-damage.md 4.2: a destroyable physics object's receiver
        // at its spawn; a fatal set-up error is an error.
        let user = match self.user_data.get(&object) {
            Some(u) => u.clone().map_err(invalid)?,
            None => None,
        };
        if let Some(user) = user
            && let Some(r) = Receiver::read(&model, &user).map_err(|e| named(invalid(e.0)))?
            && let Some(s) = self.shells.last()
            && let Some(LevelBody::Shell(body)) = self.world.get_mut(s.id)
        {
            body.set_receiver(&r, &shell);
        }
        Ok(true)
    }

    /// physics-shells.md 1.1: object `object`'s destroying (or going
    /// offline) deletes its shell, alike for physics objects, skeleton
    /// objects and hanging lamps. The shell, activated ([`Self::add_shell`],
    /// switched off or not), is first taken out of the simulation
    /// (physics-world.md 5, with its fatal checks: errors here), leaving the
    /// resting list (4.4); then it is destroyed, its bodies and joints with
    /// it, and its per-step actions removed (4.3). Nothing of it is written
    /// back into the object's record. Whether a shell was deleted.
    pub fn destroy_shell(&mut self, object: u16) -> io::Result<bool> {
        let Some(k) = self.shells.iter().position(|s| s.object == object) else {
            return Ok(false);
        };
        let id = self.shells[k].id;
        self.world.deactivate(id).map_err(|e| invalid(e.0))?;
        let s = self.shells.remove(k);
        if let Some(LevelBody::Shell(body)) = self.world.remove(s.id) {
            self.world.solver_mut().delete_shell(body);
        }
        self.changed_shells.retain(|&c| c != k);
        for c in &mut self.changed_shells {
            if *c > k {
                *c -= 1;
            }
        }
        Ok(true)
    }

    /// Activates object `object`'s shell built from `model` (`shells` 2.1):
    /// active unless switched off (physics-resting.md 1), the object its
    /// owner (6.2); `full_transform` when the object takes its transform
    /// through the full path ([`LevelShell::full_transform`]).
    pub fn add_shell(
        &mut self,
        object: u16,
        shell: &Shell,
        model: &ShellModel,
        full_transform: bool,
    ) -> io::Result<()> {
        let params = *self.world.params();
        let body = self.world.solver_mut().activate_shell(&params, shell);
        self.add_activated(object, body, shell, model, full_transform)
    }

    /// [`Self::add_shell`] for `body`, `shell` already activated in the
    /// solver, `shell`'s transform where its bodies are.
    fn add_activated(
        &mut self,
        object: u16,
        mut body: OdeShell,
        shell: &Shell,
        model: &ShellModel,
        full_transform: bool,
    ) -> io::Result<()> {
        body.set_owner();
        let joints = body
            .joints()
            .map(|(j, id)| (model.bones[shell.joints[j].bone].name.clone(), id))
            .collect();
        let id = self.world.add(LevelBody::Shell(body));
        if !shell.switched_off {
            self.world.activate(id).map_err(|e| invalid(e.0))?;
        }
        let boxes = (shell.elements.iter().enumerate())
            .flat_map(|(i, e)| {
                (e.geometries.iter())
                    .filter(|g| matches!(g.shape, Shape::Box { .. }))
                    .map(move |g| (i, g.shape, e.material, e.bone))
            })
            .collect();
        let step = self.world.params().step;
        self.shells.push(LevelShell {
            object,
            id,
            joints,
            boxes,
            physics: crate::script::game_object::Physics::of_shell(shell),
            script_shell: Rc::new(PhysicsShell::of_shell(shell, Some(model), step)),
            callbacks: BoneCallbacks::of(shell),
            transform: shell.transform,
            poses: Vec::new(),
            full_transform,
        });
        Ok(())
    }

    /// Whether object `object` builds a shell when it spawns: one of the
    /// kinds with a shell whose model the level read (a physics object
    /// whose physics type builds none excepted).
    pub fn builds_shell(&self, object: u16) -> bool {
        self.models.get(&object).is_some_and(Result::is_ok)
    }

    /// The objects with a shell, in the order they were built.
    pub fn shell_objects(&self) -> impl Iterator<Item = u16> + '_ {
        self.shells.iter().map(|s| s.object)
    }

    /// `shells` 7, 8.1: the bones of object `object`'s model computed at
    /// spawn, `pose` every bone's pose (model space): the first call of its
    /// shell's bone callbacks, each element's body re-placed at its bone's
    /// pose followed by the shell's transform; then the object's transform
    /// read back from the shell if it is active (7).
    pub fn first_callbacks(&mut self, object: u16, pose: &[Mat4]) {
        let Some(k) = self.shells.iter().position(|s| s.object == object) else {
            return;
        };
        let params = *self.world.params();
        let s = &mut self.shells[k];
        let placed = s.callbacks.first_call(pose, &s.transform);
        let id = s.id;
        if let (Some(LevelBody::Shell(body)), solver) = self.world.with_solver(id) {
            for (e, frame) in placed {
                // A body already there is left (the bind pose of a rigid
                // model: where activation placed it).
                if body.frame(solver, e).is_some_and(|f| f != frame) {
                    body.place_element(solver, &params, e, &frame);
                }
            }
        }
        let active = self.world.is_active(id);
        self.update_shell(k, active);
    }

    /// `shells` 8.2: the objects' frame updates, before the frame's steps:
    /// every shell's elements' frames brought up to date (blended by the
    /// world's accumulator over the step, `world` 2.2, believed), the
    /// object's transform from the root element and the bones with a
    /// callback from their elements (8.1). An object taking its transform
    /// through the full path does so while it is processed, which may end
    /// its processing (physics-resting.md 6.2); the others' updates leave
    /// what is drawn as it is while their shells rest.
    pub fn frame_update(&mut self) {
        for k in 0..self.shells.len() {
            let id = self.shells[k].id;
            let (dirty, processed) = match self.world.get(id) {
                Some(LevelBody::Shell(body)) => (body.dirty_draw(), body.processed()),
                _ => (false, false),
            };
            if self.shells[k].full_transform {
                if processed {
                    self.update_shell(k, true);
                    if let Some(LevelBody::Shell(body)) = self.world.get_mut(id) {
                        body.transform_taken();
                    }
                }
            } else if dirty || self.world.is_active(id) {
                self.update_shell(k, true);
            }
        }
    }

    /// Whether object `object` is processed (physics-resting.md 6.2): its
    /// shell's owner references; `None` without a shell.
    pub fn processed(&self, object: u16) -> Option<bool> {
        let (body, _) = self.ode_shell(object)?;
        Some(body.processed())
    }

    /// Shell `k`'s elements' frames brought up to date and its bones with
    /// a callback posed from them, the object's transform taken from it
    /// when `transform`.
    fn update_shell(&mut self, k: usize, transform: bool) {
        let params = *self.world.params();
        let fraction = self.world.accumulator() / params.step;
        let mut frames = std::mem::take(&mut self.scratch_frames);
        frames.clear();
        let s = &mut self.shells[k];
        let (Some(LevelBody::Shell(body)), solver) = self.world.with_solver(s.id) else {
            self.scratch_frames = frames;
            return;
        };
        let n = body.elements();
        frames.reserve(n);
        for e in 0..n {
            frames.push(body.drawn_frame(solver, e, fraction));
        }
        if transform {
            body.settle_dirty_draw();
        }
        let Some(Some(root)) = frames.first() else {
            self.scratch_frames = frames;
            return;
        };
        if transform {
            s.transform = s.callbacks.object_transform(root);
        }
        s.poses.clear();
        for (bone, frame) in s.callbacks.bones().iter().zip(&frames) {
            if let (Some(bone), Some(frame)) = (bone, frame) {
                s.poses.push((*bone, bone_pose(frame, &s.transform)));
            }
        }
        if !self.changed_shells.contains(&k) {
            self.changed_shells.push(k);
        }
        self.scratch_frames = frames;
    }

    /// Visits and clears the shells whose drawn transform or bone poses
    /// updated since the previous call.
    pub fn drain_changed_drawn(&mut self, mut visit: impl FnMut(DrawnShell<'_>)) {
        let mut changed = std::mem::take(&mut self.changed_shells);
        for &k in &changed {
            let s = &self.shells[k];
            visit(DrawnShell {
                object: s.object,
                transform: s.transform,
                poses: &s.poses,
            });
        }
        changed.clear();
        self.changed_shells = changed;
    }

    /// What is drawn of each shell (`shells` 8), as last updated.
    pub fn drawn(&self) -> impl Iterator<Item = DrawnShell<'_>> {
        self.shells.iter().map(|s| DrawnShell {
            object: s.object,
            transform: s.transform,
            poses: &s.poses,
        })
    }

    /// What is drawn of object `object`'s shell, as last updated.
    pub fn drawn_of(&self, object: u16) -> Option<DrawnShell<'_>> {
        self.drawn().find(|d| d.object == object)
    }

    fn shell(&self, object: u16) -> Option<&LevelShell> {
        self.shells.iter().find(|s| s.object == object)
    }

    /// The joint of object `object`'s shell made from bone `bone`.
    fn joint(&self, object: u16, bone: &str) -> Option<(ObjectId, JointId)> {
        let s = self.shell(object)?;
        let (_, j) = s
            .joints
            .iter()
            .find(|(b, _)| b.eq_ignore_ascii_case(bone))?;
        Some((s.id, *j))
    }

    /// A joint's motor on its axis (script API Y 5.3: `set_max_force_and_velocity`
    /// on a hinge): it wakes the shell (physics-resting.md 2), then sets the hinge's
    /// maximum force and velocity. Nothing without the joint.
    pub fn set_max_force_and_velocity(
        &mut self,
        object: u16,
        bone: &str,
        force: f32,
        velocity: f32,
    ) -> io::Result<()> {
        let Some((id, joint)) = self.joint(object, bone) else {
            return Ok(());
        };
        let (body, solver) = self.world.with_solver(id);
        if let Some(LevelBody::Shell(s)) = body {
            s.wake(solver);
        }
        solver.set_hinge_motor(joint, force, velocity);
        self.world.activate(id).map_err(|e| invalid(e.0))
    }

    /// Object `object`'s shell, and whether it is active.
    pub fn shell_of(&self, object: u16) -> Option<(&OdeShell, bool)> {
        let s = self.shell(object)?;
        let Some(LevelBody::Shell(body)) = self.world.get(s.id) else {
            return None;
        };
        Some((body, self.world.is_active(s.id)))
    }

    /// The physics part of object `object`'s shell as scripts read it
    /// (script API M 5.4): its elements' masses summed.
    pub fn script_physics(&self, object: u16) -> Option<crate::script::game_object::Physics> {
        self.shell(object).map(|s| s.physics)
    }

    /// Object `object`'s shell as script API Y's members see it, as built.
    pub fn script_shell(&self, object: u16) -> Option<Rc<PhysicsShell>> {
        self.shell(object).map(|s| Rc::clone(&s.script_shell))
    }

    /// The joint of object `object`'s shell made from bone `bone`.
    pub fn joint_of(&self, object: u16, bone: &str) -> Option<JointId> {
        self.joint(object, bone).map(|(_, j)| j)
    }

    /// The hinge angle of the joint of object `object`'s shell made from
    /// bone `bone` (physics-joints.md 2.2).
    pub fn hinge_angle(&self, object: u16, bone: &str) -> Option<f32> {
        let (_, joint) = self.joint(object, bone)?;
        self.world.solver().hinge_angle(joint)
    }

    /// The motor of the hinge of object `object`'s shell made from bone
    /// `bone` (physics-joints.md 2.3): its maximum force and target
    /// velocity.
    pub fn hinge_motor(&self, object: u16, bone: &str) -> Option<[f32; 2]> {
        use crate::core::physics::ode::shell::param;
        let (_, joint) = self.joint(object, bone)?;
        let solver = self.world.solver();
        Some([
            solver.hinge_param(joint, param::F_MAX)?,
            solver.hinge_param(joint, param::VEL)?,
        ])
    }

    /// The boxes of object `object`'s shell where its bodies hold them
    /// (`shells` 2.1, 2.2).
    pub fn boxes(&self, object: u16) -> Vec<BodyBox> {
        let mut out = Vec::new();
        if let Some(s) = self.shell(object) {
            self.shell_boxes(s, |b| out.push(b));
        }
        out
    }

    /// Every shell's boxes where its bodies hold them, with its object's
    /// id (`shells` 2.1, 2.2).
    pub fn each_box(&self, mut visit: impl FnMut(u16, BodyBox)) {
        for s in &self.shells {
            self.shell_boxes(s, |b| visit(s.object, b));
        }
    }

    /// Whether any of `shapes` meets a geometry of a shell by the library's
    /// colliders (character-bodies.md 3.3's joining test, the shells' part):
    /// a pair of a shell whose box overlaps theirs.
    pub fn meets_shells(&mut self, shapes: &[Shape]) -> bool {
        let Some(reach) = shapes.iter().map(bounds).reduce(|a, b| union(&a, &b)) else {
            return false;
        };
        let mut geoms = Vec::new();
        for s in &self.shells {
            if let Some(LevelBody::Shell(body)) = self.world.get(s.id)
                && body.world_bounds().is_none_or(|w| overlap(&w, &reach))
            {
                body.geometries(self.world.solver(), &mut geoms);
            }
        }
        let solver = self.world.solver_mut();
        let mut out = Vec::new();
        geoms.iter().any(|g| {
            shapes.iter().any(|s| {
                solver.pair_contacts(s, &g.shape, 1, &mut out);
                !out.is_empty()
            })
        })
    }

    /// The world's solver, for tests of shapes against one another.
    pub fn solver_mut(&mut self) -> &mut OdeSolver {
        self.world.solver_mut()
    }

    /// Tests the crosshair ray (`origin`, `dir`) against the boxes of online
    /// shells (`online(id)`), skipping shells whose world bounds do not meet
    /// the ray within `best.distance`, and updating `best` on any closer hit.
    pub fn pick_ray(
        &self,
        origin: Vec3,
        dir: Vec3,
        mut online: impl FnMut(u16) -> bool,
        best: &mut crate::crosshair::Pick,
    ) {
        let inv_dir = dir.map(|d| 1.0 / d);
        for s in &self.shells {
            if s.boxes.is_empty() || !online(s.object) {
                continue;
            }
            let Some(LevelBody::Shell(body)) = self.world.get(s.id) else {
                continue;
            };
            if let Some(bounds) = body.world_bounds()
                && !crate::crosshair::ray_aabb(origin, dir, inv_dir, bounds, best.distance, 1e-4)
            {
                continue;
            }
            let mut min_d: Option<f32> = None;
            self.shell_boxes(s, |b| {
                if let Some(d) = b.ray(origin, dir)
                    && min_d.is_none_or(|m| d < m)
                {
                    min_d = Some(d);
                }
            });
            if let Some(d) = min_d.filter(|&d| d < best.distance) {
                *best = crate::crosshair::Pick {
                    object: Some(s.object),
                    distance: d,
                };
            }
        }
    }

    /// The shells whose world bounds the segment from `origin` along the
    /// unit `dir` for `length` metres meets, of online objects
    /// (`online(id)`): their objects' ids and their indices for
    /// [`LevelPhysics::shell_entries`].
    pub fn shells_along(
        &self,
        origin: Vec3,
        dir: Vec3,
        length: f32,
        mut online: impl FnMut(u16) -> bool,
        mut visit: impl FnMut(u16, usize),
    ) {
        let inv_dir = dir.map(|d| 1.0 / d);
        for (k, s) in self.shells.iter().enumerate() {
            if s.boxes.is_empty() || !online(s.object) {
                continue;
            }
            let Some(LevelBody::Shell(body)) = self.world.get(s.id) else {
                continue;
            };
            if let Some(bounds) = body.world_bounds()
                && !crate::crosshair::ray_aabb(origin, dir, inv_dir, bounds, length, 1e-4)
            {
                continue;
            }
            visit(s.object, k);
        }
    }

    /// Every box of shell `k` (of [`LevelPhysics::shells_along`]) whose
    /// element a bone made, where its body holds it: the distance along
    /// the unit `dir` from `origin` where the ray enters it from outside,
    /// with the bone, the material's index and the box's centre.
    pub fn shell_entries(
        &self,
        k: usize,
        origin: Vec3,
        dir: Vec3,
        mut visit: impl FnMut(f32, usize, u32, Vec3),
    ) {
        let Some(s) = self.shells.get(k) else {
            return;
        };
        self.shell_boxes_of_bones(s, |b, bone| {
            if let Some(bone) = bone
                && let Some(d) = b.ray(origin, dir).filter(|&d| d > 0.0)
            {
                visit(d, bone, b.material, b.centre);
            }
        });
    }

    fn shell_boxes(&self, s: &LevelShell, mut visit: impl FnMut(BodyBox)) {
        self.shell_boxes_of_bones(s, |b, _| visit(b));
    }

    /// [`LevelPhysics::shell_boxes`] with the bone that made each box's
    /// element.
    fn shell_boxes_of_bones(&self, s: &LevelShell, mut visit: impl FnMut(BodyBox, Option<usize>)) {
        let Some(LevelBody::Shell(body)) = self.world.get(s.id) else {
            return;
        };
        let solver = self.world.solver();
        for &(e, shape, material, bone) in &s.boxes {
            let Shape::Box {
                axes,
                centre,
                half_size,
            } = shape
            else {
                continue;
            };
            let Some(frame) = body.frame(solver, e) else {
                continue;
            };
            let b = BodyBox {
                centre: transform_point(&frame, centre),
                axes: axes.map(|a| {
                    let w = turn(&frame, a);
                    normalize(w).unwrap_or(w)
                }),
                half_size,
                material,
            };
            visit(b, bone);
        }
    }
}

/// The level's physics world as script API Y's members reach it
/// (docs/architecture/scripts.md, Physics, vehicles and lamps): object
/// `object`'s shell is the one the level built for it, its elements and
/// joints by their build indices (`shells` 3).
pub struct ScriptWorld(pub Rc<RefCell<LevelPhysics>>);

impl LevelPhysics {
    /// Object `object`'s shell in the world and the world's id of it.
    fn ode_shell(&self, object: u16) -> Option<(&OdeShell, ObjectId)> {
        let s = self.shell(object)?;
        match self.world.get(s.id) {
            Some(LevelBody::Shell(body)) => Some((body, s.id)),
            _ => None,
        }
    }

    /// Runs `f` on object `object`'s shell in the world; nothing without
    /// one.
    fn with_ode_shell(&mut self, object: u16, f: impl FnOnce(&mut OdeShell, &mut OdeSolver)) {
        let Some(id) = self.shell(object).map(|s| s.id) else {
            return;
        };
        if let (Some(LevelBody::Shell(s)), solver) = self.world.with_solver(id) {
            f(s, solver);
        }
    }

    /// Makes object `object`'s shell active when `on` (physics-resting.md
    /// 7.1).
    fn activate_shell(&mut self, object: u16, on: bool) {
        if let (true, Some((_, id))) = (on, self.ode_shell(object)) {
            // A shell the level built has geometry (`shells` 2.1: one
            // without is not made), so activating it can't fail.
            let _ = self.world.activate(id);
        }
    }

    /// The library joint made for joint `joint` (its build index) of object
    /// `object`'s shell: only hinges are made (TODO(#1479)).
    fn made_joint(&self, object: u16, joint: usize) -> Option<JointId> {
        let (s, _) = self.ode_shell(object)?;
        s.joints().find(|(j, _)| *j == joint).map(|(_, id)| id)
    }
}

impl PhysicsWorld for ScriptWorld {
    fn step(&self) -> f32 {
        self.0.borrow().world.params().step
    }

    fn has_shell(&self, object: u16) -> bool {
        self.0.borrow().ode_shell(object).is_some()
    }

    fn body(&self, object: u16, element: usize) -> Option<Body> {
        let p = self.0.borrow();
        let (s, _) = p.ode_shell(object)?;
        let solver = p.world.solver();
        let b = s.body(solver, element)?;
        Some(Body {
            linear: b.linear,
            angular: b.angular,
            switched_on: b.enabled,
            frame: s.frame(solver, element)?,
        })
    }

    /// physics-resting.md 7.3: the force given, then the shell made
    /// active.
    fn apply_force(&mut self, object: u16, force: Vec3) {
        let mut p = self.0.borrow_mut();
        let mut acted = false;
        p.with_ode_shell(object, |s, solver| acted = s.apply_force(solver, force));
        p.activate_shell(object, acted);
    }

    /// physics-resting.md 7.3: a not-fixed element's body switched on and
    /// the shell made active, then the force given.
    fn apply_element_force(&mut self, object: u16, element: usize, force: Vec3) {
        let mut p = self.0.borrow_mut();
        let mut acted = false;
        p.with_ode_shell(object, |s, solver| {
            acted = s.apply_element_force(solver, element, force)
        });
        p.activate_shell(object, acted);
    }

    fn wake(&mut self, object: u16) {
        let mut p = self.0.borrow_mut();
        p.with_ode_shell(object, |s, solver| s.wake(solver));
        p.activate_shell(object, true);
    }

    fn fix(&mut self, object: u16, element: usize) {
        (self.0.borrow_mut()).with_ode_shell(object, |s, solver| s.fix_element(solver, element));
    }

    fn release_fixed(&mut self, object: u16, element: usize) {
        (self.0.borrow_mut()).with_ode_shell(object, |s, solver| s.release_fixed(solver, element));
    }

    fn constant_force(&mut self, object: u16, direction: Vec3, size: f32, ms: u32) {
        let mut p = self.0.borrow_mut();
        if let Some((_, id)) = p.ode_shell(object) {
            p.world.constant_force(id, direction, size, ms);
        }
    }

    fn joint_made(&self, object: u16, joint: usize) -> bool {
        self.0.borrow().made_joint(object, joint).is_some()
    }

    fn set_joint_param(&mut self, object: u16, joint: usize, parameter: i32, value: f32) {
        let mut p = self.0.borrow_mut();
        // Only hinges are made: their one axis's parameters.
        if let Some(id) = p.made_joint(object, joint).filter(|_| parameter < 256) {
            p.world.solver_mut().set_hinge_param(id, parameter, value);
        }
    }

    fn joint_angle(&self, object: u16, joint: usize, _: i32) -> Option<f32> {
        let p = self.0.borrow();
        p.world.solver().hinge_angle(p.made_joint(object, joint)?)
    }

    fn joint_axis(&self, object: u16, joint: usize, _: i32) -> Option<Vec3> {
        let p = self.0.borrow();
        let id = p.made_joint(object, joint)?;
        p.world.solver().hinge_anchor_axis(id).map(|(_, axis)| axis)
    }

    fn joint_anchor(&self, object: u16, joint: usize) -> Option<Vec3> {
        let p = self.0.borrow();
        let id = p.made_joint(object, joint)?;
        p.world
            .solver()
            .hinge_anchor_axis(id)
            .map(|(anchor, _)| anchor)
    }
}

/// The level's physics steps run with the movement's
/// ([`LevelPhysics::steps`]).
pub struct PhysicsSteps<'a> {
    physics: &'a mut LevelPhysics,
    now_ms: u64,
}

impl StepHook for PhysicsSteps<'_> {
    fn frame(&mut self, dt_f: f32) {
        self.physics.begin_frame(dt_f, self.now_ms);
    }

    fn step(&mut self, body: &mut PlayerBody) {
        self.physics.player_step(body);
    }
}

/// The root and visible bones of a Skeleton block (`shells` 3.1).
/// The probing body `id` of `world`'s search for a free place, while there.
fn probe(world: &mut World<LevelBody, OdeSolver>, id: ObjectId) -> Option<&mut OdeProbe> {
    match world.get_mut(id) {
        Some(LevelBody::Probe(p)) => Some(p),
        _ => None,
    }
}

/// item-physics.md 5.3.1 item 1: the least and greatest extent of world
/// shape `shape` along unit `axis`.
fn extent(shape: &Shape, axis: Vec3) -> (f32, f32) {
    let (centre, reach) = match *shape {
        Shape::Box {
            axes,
            centre,
            half_size,
        } => {
            let r = (0..3)
                .map(|k| (half_size[k] * dot(axes[k], axis)).abs())
                .sum();
            (centre, r)
        }
        Shape::Sphere { centre, radius } => (centre, radius),
        Shape::Cylinder {
            centre,
            direction,
            height,
            radius,
        } => {
            let along = dot(direction, axis);
            let across = (1.0 - along * along).max(0.0).sqrt();
            (centre, 0.5 * height * along.abs() + radius * across)
        }
    };
    let c = dot(centre, axis);
    (c - reach, c + reach)
}

fn bone_state(skeleton: &Skeleton) -> BoneState {
    skeleton
        .bone_state
        .as_ref()
        .map_or_else(BoneState::default, |s| BoneState {
            root: usize::from(s.root_bone),
            visible: s.bones_mask,
        })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn made_with_the_settings_in_force() {
        let p = LevelPhysics::new(PhysicsSettings::default(), -5.0);
        let w = p.world();
        assert_eq!((w.params().step, w.params().iterations), (0.01, 20));
        assert_eq!(w.floor(), -35.0);
        // ph_iterations ran before: its value; E and C from the step.
        let settings = PhysicsSettings {
            step: 0.005,
            iterations_runs: 1,
            iterations: 18,
        };
        let p = LevelPhysics::new(settings, 0.0);
        let params = p.world().params();
        assert_eq!(params.iterations, 18);
        assert_eq!(*params, Params::new(0.005, 18));
    }

    #[test]
    fn follows_the_console() {
        let mut p = LevelPhysics::new(PhysicsSettings::default(), 0.0);
        let (erp, cfm) = (p.world().params().erp, p.world().params().cfm);
        let mut s = PhysicsSettings {
            step: 0.005,
            ..PhysicsSettings::default()
        };
        p.follow(s, 0.017);
        let w = p.world();
        assert_eq!(w.params().step, 0.005);
        assert!((w.accumulator() - 0.002).abs() < 1e-6);
        assert_eq!((w.params().erp, w.params().cfm), (erp, cfm));
        // Each run passes the value, the same or not.
        s.iterations_runs = 1;
        s.iterations = 20;
        p.follow(s, 0.0);
        assert_eq!(p.world().params().iterations, 20);
        s.iterations = 30;
        p.follow(s, 0.0);
        assert_eq!(p.world().params().iterations, 20);
        s.iterations_runs = 2;
        p.follow(s, 0.0);
        assert_eq!(p.world().params().iterations, 30);
    }

    /// collision-damage.md 2.1 – 2.6: a strike of the pair's materials
    /// starts a collide sound near the camera and queues the mark and the
    /// particles, run once at the next frame update; without a pair,
    /// nothing.
    #[test]
    fn strikes_make_contact_events() {
        use crate::core::physics::contact_events::Routine;
        use crate::footsteps::PairLists;
        use volya_engine_formats::gamemtl::{MaterialPair, NO_LINK, PairTable};
        let materials: Vec<GameMaterial> = (0..3)
            .map(|id| GameMaterial {
                id,
                ..GameMaterial::default()
            })
            .collect();
        let pair = MaterialPair {
            first: 1,
            second: 2,
            id: 0,
            link: NO_LINK,
            fifth_word: 0,
            breaking: String::new(),
            step: String::new(),
            collide: String::new(),
            particles: String::new(),
            marks: String::new(),
        };
        let names = |n: &str| vec![n.to_owned(), format!("{n}2")];
        let pairs = MaterialPairs {
            lists: vec![PairLists {
                collide: names("hit"),
                particles: names("dust"),
                marks: names("mark"),
                ..PairLists::default()
            }],
            table: PairTable::build(&materials, &[pair]).unwrap(),
        };
        let mut p = LevelPhysics::new(PhysicsSettings::default(), 0.0);
        p.set_collisions(Collisions {
            volume: CollideVolume {
                min: 0.1,
                max: 200.0,
            },
            constants: CollisionConstants {
                object_damage_factor_squared: 1.44,
                bonce_damage_factor_for_objects: 1.0,
            },
            player_bonce: Some(1.0),
            pairs: Arc::new(pairs),
            random: Shared::new(1),
        });
        p.set_camera([0.0, 0.0, 10.0]);
        let strike = Strike {
            routine: Routine::Shell,
            strength: 70.7,
            position: [0.0; 3],
            direction: [0.0, 1.0, 0.0],
            triangle: 3,
            triangle_material: 1,
            geometry_material: 2,
            pass_through: false,
        };
        let unpaired = Strike {
            geometry_material: 0,
            ..strike
        };
        p.contact_events([strike, unpaired]);
        let sounds = p.take_contact_sounds();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].pair, 0);
        assert!((sounds[0].volume - 1.043).abs() < 1e-3, "{:?}", sounds[0]);
        assert_eq!(p.queued(), 2);
        let run = p.run_queued();
        assert!(matches!(run[0], Queued::Mark { triangle: 3, .. }));
        assert!(matches!(
            run[1],
            Queued::Particles {
                direction: [0.0, 1.0, 0.0],
                ..
            }
        ));
        assert_eq!(p.queued(), 0);
        // 70 m and more: the mark only.
        p.set_camera([0.0, 0.0, 70.0]);
        p.contact_events([strike]);
        assert!(p.take_contact_sounds().is_empty());
        assert_eq!(p.queued(), 1);
    }

    /// A one-bone item model: a box of material `objects\clothes`,
    /// mass 10 (item-physics.md 8's medkit, synthetic).
    pub(crate) fn item_model() -> ShellModel {
        use volya_engine_formats::bone_physics::{
            AxisLimits, BonePhysics, BoxShape, Cylinder, JointType, Shape as BoneShape, ShapeType,
            Sphere,
        };
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let physics = BonePhysics {
            version: 1,
            material: "objects\\clothes".into(),
            shape: BoneShape {
                kind: ShapeType::Box,
                flags: 0,
                cuboid: BoxShape {
                    axes,
                    centre: [0.0; 3],
                    half_size: [0.1, 0.05, 0.1],
                },
                sphere: Sphere {
                    centre: [0.0; 3],
                    radius: 0.1,
                },
                cylinder: Cylinder {
                    centre: [0.0; 3],
                    direction: [0.0, 0.0, 1.0],
                    height: 0.1,
                    radius: 0.1,
                },
            },
            joint: JointType::Rigid,
            limits: [AxisLimits {
                low: 0.0,
                high: 0.0,
                spring_factor: 1.0,
                damping_factor: 1.0,
            }; 3],
            spring: 1.0,
            damping: 1.0,
            joint_flags: 0,
            break_force: 0.0,
            break_torque: 0.0,
            friction: None,
            mass: 10.0,
            centre_of_mass: [0.0; 3],
        };
        ShellModel {
            header: volya_engine_formats::model::Header {
                kind: 10,
                shader: 0,
                box_min: [-0.1, -0.05, -0.1],
                box_max: [0.1, 0.05, 0.1],
                sphere_centre: [0.0; 3],
                sphere_radius: 0.15,
            },
            bones: vec![volya_engine_formats::model::Bone {
                name: "bone01".into(),
                parent: None,
                box_rotation: axes,
                box_centre: [0.0; 3],
                box_half_size: [0.0; 3],
                bind_rotation: [0.0; 3],
                bind_position: [0.0; 3],
                physics,
            }],
            user_data: None,
        }
    }

    #[test]
    fn a_dropped_item_gets_its_shell_moving_along_its_third_axis() {
        let mut p = LevelPhysics::new(PhysicsSettings::default(), -100.0);
        p.materials = vec![GameMaterial {
            name: "objects\\clothes".into(),
            flags: volya_engine_formats::gamemtl::DYNAMIC,
            ..GameMaterial::default()
        }];
        // Without a model read for it: no shell.
        let x = transform([1.0, 2.0, 3.0], [0.0, std::f32::consts::FRAC_PI_2, 0.0]);
        assert!(!p.drop_item(7, ItemBuild::Item, x).unwrap());
        p.item_models.insert(7, Ok(Rc::new(item_model())));
        assert!(p.drop_item(7, ItemBuild::Item, x).unwrap());
        // Only once.
        assert!(!p.drop_item(7, ItemBuild::Item, x).unwrap());
        let (body, id) = p.ode_shell(7).unwrap();
        assert!(p.world.is_active(id));
        let b = body.body(p.world.solver(), 0).unwrap();
        // 5.3: v = R[2] · 4, zero angular velocity, switched on; the item
        // build's drags (1.2).
        let v = [x[2][0] * 4.0, x[2][1] * 4.0, x[2][2] * 4.0];
        assert!(
            (0..3).all(|c| (b.linear[c] - v[c]).abs() < 1e-5),
            "{:?}",
            b.linear
        );
        assert_eq!(b.angular, [0.0; 3]);
        assert!(b.enabled);
        assert!((0..3).all(|c| (b.position[c] - x[3][c]).abs() < 1e-5));
        // Nothing met: the search leaves it where it was activated, and
        // the probe is gone.
        assert!((0..3).all(|c| (b.position[c] - x[3][c]).abs() < 1e-5));
        assert!(!p.world.frozen());
        assert_eq!(p.world.object_count(), 1);
        // Event 29 (5.5): its first element at the position, its rotation,
        // velocity and on/off state kept; drawn there after the frame's
        // update.
        assert!(p.put_item(7, [5.0, 6.0, 7.0]));
        let (body, _) = p.ode_shell(7).unwrap();
        let c = body.body(p.world.solver(), 0).unwrap();
        assert!((0..3).all(|k| (c.position[k] - [5.0, 6.0, 7.0][k]).abs() < 1e-5));
        assert!((0..3).all(|k| (c.linear[k] - v[k]).abs() < 1e-5));
        assert!((0..3).all(|i| (0..3).all(|j| (c.rotation[i][j] - b.rotation[i][j]).abs() < 1e-5)));
        assert!(c.enabled);
        p.frame_update();
        let drawn = p.drawn_of(7).unwrap().transform;
        assert!((0..3).all(|c| (drawn[3][c] - [5.0, 6.0, 7.0][c]).abs() < 1e-5));
        // Without a shell nothing happens.
        assert!(!p.put_item(8, [0.0; 3]));
        // Taken: deleted (4.3).
        assert!(p.destroy_shell(7).unwrap());
        assert!(p.ode_shell(7).is_none());
    }

    /// physics-throwing.md 4: a thrown object's shell is built from its
    /// section's model and activated at the launch transform with the
    /// launch's velocities, without the free-place search; drags 0 and
    /// divisors 1 leave its horizontal flight untouched, the bolt's drag
    /// slows it; it carries the ray mark and ignores the player's body.
    #[test]
    fn a_launched_item_flies_from_the_launch_transform() {
        use crate::core::physics::launch::launch_transform;
        let mut p = LevelPhysics::new(PhysicsSettings::default(), -1000.0);
        p.materials = vec![GameMaterial {
            name: "objects\\clothes".into(),
            flags: volya_engine_formats::gamemtl::DYNAMIC,
            ..GameMaterial::default()
        }];
        let config = BodyConfig {
            boxes: [[0.35, 0.9, 0.35]; 3],
            mass: 80.0,
            restrictor_radii: [0.55, 0.55, 0.1],
        };
        p.add_player(&config, 1).unwrap();
        let x = launch_transform([0.0, 50.0, 0.0], [0.0, 0.0, 1.0]);
        let mut t = Thrown {
            transform: x,
            linear: [0.0, 0.0, 30.0],
            angular: [0.0, 7.0, 0.0],
            bolt: false,
        };
        // Without a model read for its section: no shell.
        assert!(!p.launch_item(9, "grenade", &t).unwrap());
        p.thrown_models
            .insert("grenade".into(), Ok(Rc::new(item_model())));
        assert!(p.launch_item(9, "grenade", &t).unwrap());
        assert!(!p.launch_item(9, "grenade", &t).unwrap(), "only once");
        t.bolt = true;
        assert!(p.launch_item(10, "grenade", &t).unwrap());
        let (body, id) = p.ode_shell(9).unwrap();
        assert!(p.world.is_active(id));
        assert!(body.ray_mark());
        assert_eq!(body.ignored(0), p.player);
        assert!(p.player.is_some());
        let b = body.body(p.world.solver(), 0).unwrap();
        assert_eq!(
            (b.linear, b.angular, b.enabled),
            (t.linear, t.angular, true)
        );
        assert!((0..3).all(|c| (b.position[c] - x[3][c]).abs() < 1e-5));
        for _ in 0..10 {
            p.world.step(0, 0);
        }
        let speed = |p: &LevelPhysics, id| {
            let (body, _) = p.ode_shell(id).unwrap();
            body.body(p.world.solver(), 0).unwrap().linear[2]
        };
        assert_eq!(speed(&p, 9), 30.0);
        assert!(speed(&p, 10) < 30.0, "{}", speed(&p, 10));
        p.frame_update();
        let drawn = p.drawn_of(9).unwrap().transform;
        assert!(drawn[3][2] > 2.5 && drawn[3][1] < 50.0, "{drawn:?}");
    }

    #[test]
    fn the_free_place_search_moves_a_dropped_item_out_of_what_it_overlaps() {
        let mut p = LevelPhysics::new(PhysicsSettings::default(), -100.0);
        p.materials = vec![GameMaterial {
            name: "objects\\clothes".into(),
            flags: volya_engine_formats::gamemtl::DYNAMIC,
            friction: 1.0,
            spring: 1.0,
            damping: 1.0,
            ..GameMaterial::default()
        }];
        let materials = p.materials.clone();
        p.world.solver_mut().set_materials(materials);
        for id in [7, 8] {
            p.item_models.insert(id, Ok(Rc::new(item_model())));
        }
        let x = transform([0.0; 3], [0.0; 3]);
        assert!(p.drop_item(7, ItemBuild::Item, x).unwrap());
        p.with_ode_shell(7, |s, solver| s.set_linear_velocity(solver, [0.0; 3]));
        assert!(p.drop_item(8, ItemBuild::Item, x).unwrap());
        let at = |p: &LevelPhysics, id| {
            let (body, _) = p.ode_shell(id).unwrap();
            body.body(p.world.solver(), 0).unwrap().position
        };
        let (a, b) = (at(&p, 7), at(&p, 8));
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        // The two boxes (half sizes 0.1, 0.05, 0.1) no longer overlap
        // deeply: moved apart along some axis.
        assert!(
            d[0].abs() > 0.15 || d[1].abs() > 0.08 || d[2].abs() > 0.15,
            "{a:?} {b:?}"
        );
        // The first, woken by the probe's contacts-only pass, was stepped
        // and pushed, and got back the velocities and on/off state kept
        // before the steps (item 5).
        let (body, id) = p.ode_shell(7).unwrap();
        let s = body.body(p.world.solver(), 0).unwrap();
        assert_ne!(s.position, [0.0; 3]);
        assert_eq!((s.linear, s.angular, s.enabled), ([0.0; 3], [0.0; 3], true));
        assert!(p.world.is_active(id));
        assert!(!p.world.frozen());
        assert_eq!(p.world.object_count(), 2);
    }

    #[test]
    fn extents_along_an_axis() {
        let x = [1.0, 0.0, 0.0];
        let cuboid = Shape::Box {
            axes: [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            centre: [2.0, 0.0, 0.0],
            half_size: [0.1, 0.5, 0.2],
        };
        assert_eq!(extent(&cuboid, x), (1.5, 2.5));
        let sphere = Shape::Sphere {
            centre: [1.0, 0.0, 0.0],
            radius: 0.5,
        };
        assert_eq!(extent(&sphere, x), (0.5, 1.5));
        let cylinder = Shape::Cylinder {
            centre: [0.0; 3],
            direction: [0.0, 1.0, 0.0],
            height: 2.0,
            radius: 0.25,
        };
        assert_eq!(extent(&cylinder, x), (-0.25, 0.25));
        assert_eq!(extent(&cylinder, [0.0, 1.0, 0.0]), (-1.0, 1.0));
    }

    #[test]
    fn steps_by_the_frame_time() {
        let mut p = LevelPhysics::new(PhysicsSettings::default(), 0.0);
        assert_eq!(p.frame(0.035, 0), 3);
        assert_eq!(p.frame(0.0, 0), 0);
        assert_eq!(p.world().counter(), 3);
        assert_eq!(p.take_timers().steps, 3);
    }
}
