// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The creatures' senses behind script API X's sight and memory members
//! (section 7 – 8): each creature's vision (docs/behavior/creature-vision.md,
//! cited as V), its memory and its enemy and danger choices
//! (creature-memory.md, cited as CM) over the group storage it shares
//! (CM 2.2), run at its scheduled update ([`Scripts::sense_update`]). The
//! rules are core's [`volya_engine_core::creature_vision`] and
//! [`volya_engine_core::creature_memory`]; here the objects answer them.
//!
//! The player's sight watcher (V 7, [`Watcher`]) runs the same sight pass
//! and accumulation from the player's camera, into seen records of its own
//! that `see` on the player reads.
//!
//! Left to other issues:
//! - TODO(#1807): V's unestablished points: the player's light level (seen
//!   here with ℓ = 1), the item-handling states that let a held item's
//!   factors apply (never here), the time before the first trace step (0
//!   here) and the random state of the point offsets (one per creature
//!   here).
//! - TODO(#961): a monster's head heading and pitch (CH-12): its body's
//!   heading and pitch 0 here.
//! - TODO(#1812): obstacle objects in the sight's transparency.
//! - TODO(#1813): the in-game interface's level of the player (V 5.2 step 7).
//! - TODO(#1809): the monsters' own memories and their sharing of enemies
//!   (V 4.4, CM 8).
//! - TODO(#1811): the sounds reaching the hearers (CH-14) and the sound
//!   records and heard-allies sharing that follow.
//! - TODO(#1891): the vehicles' sight watchers (V 7).
//! - TODO(#1890): the watchers' points V 7 leaves open.
//! - TODO(#1133): a monster under a controller's control sees nothing
//!   relevant (V 4.4); never controlled here.

use std::collections::BTreeMap;

use volya_engine_core::creature_memory::{
    self as cm, ALL_BITS, Creature, Danger, GroupMemory, Memory, Place,
};
use volya_engine_core::creature_vision::{
    self as cv, InSight, NEW_SIGHT_VALUE, Sighted, VisionParams, VisionSet, VisualMemory,
};
use volya_engine_formats::cp1251;
use volya_engine_formats::model::transform_point;

use super::evaluation_functions;
use super::{GameObject, GameObjects, Kinds};
use crate::loader::Scripts;
use crate::sound::creatures::bone_position;
use crate::{Error, ErrorKind};

/// A group's key: team, squad and group (CM 2.2).
pub type GroupKey = (u8, u8, u8);

/// A group's level entry (CM 2.2): its record lists, its members and its
/// coordinator's member list (stalkers, in the order they joined), with
/// the coordinator's combat set (CM 5.4; stalker-combat.md 8.1, in the
/// order they joined), its danger locations (stalker-danger.md 5.3) and
/// the group rating's kept time and value (stalker-combat.md 4.1: both 0
/// when the group's entry is made).
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub memory: GroupMemory,
    pub members: Vec<u16>,
    pub coordinator: Vec<u16>,
    pub combat: Vec<u16>,
    pub danger_locations: Vec<DangerLocation>,
    pub rating: (u32, u8),
}

/// A danger location of a coordinator (stalker-danger.md 5.3).
#[derive(Clone, Debug, PartialEq)]
pub struct DangerLocation {
    /// The cover point it was made at (the equality test, believed).
    pub cover: Option<crate::level::CoverPoint>,
    pub position: [f32; 3],
    pub start: u32,
    pub interval: u32,
    pub radius: f32,
    pub mask: u32,
}

impl Group {
    /// Adds a cover danger location (stalker-danger.md 5.3): one equal to
    /// a listed one (the same cover point) keeps the listed entry, whose
    /// start becomes the new one's and whose interval and radius the larger
    /// of the two.
    pub fn add_danger_location(&mut self, location: DangerLocation) {
        let same = (self.danger_locations.iter_mut())
            .find(|l| l.cover.is_some() && l.cover == location.cover);
        match same {
            Some(l) => {
                l.start = location.start;
                l.interval = l.interval.max(location.interval);
                l.radius = l.radius.max(location.radius);
            }
            None => self.danger_locations.push(location),
        }
    }
}

/// A cached ray of a sight record (V 4.6 step 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct CachedRay {
    start: [f32; 3],
    direction: [f32; 3],
    length: f32,
    transparency: f32,
}

/// A sight record (V 4.5).
#[derive(Clone, Debug, PartialEq)]
pub struct SightRecord {
    pub object: u16,
    pub value: f32,
    offset: [f32; 3],
    /// The object's and the eye's positions when last traced.
    traced: Option<([f32; 3], [f32; 3])>,
    ray: Option<CachedRay>,
    blocker: Option<[[f32; 3]; 3]>,
}

/// The state of a sight pass (V 4): its sight records, the kept list of
/// the last query step and the list the last trace step compared (4.5),
/// the eye's position at the last query step, the step counter, the time
/// of the last trace step and the point offsets' generator state.
#[derive(Clone, Debug, Default)]
pub struct SightPass {
    pub records: Vec<SightRecord>,
    kept: Vec<u16>,
    compared: Vec<u16>,
    eye: [f32; 3],
    step: u64,
    traced_at: Option<u32>,
    random: u32,
}

impl SightPass {
    /// A pass whose point offsets draw from a generator of state `seed`.
    fn new(seed: u32) -> Self {
        SightPass {
            random: seed,
            ..SightPass::default()
        }
    }
}

/// The member bit a sight watcher records with: its seen records are its
/// own (V 7), not a group's, so any one bit gives the same answers (our
/// choice).
pub const WATCHER_BIT: u32 = ALL_BITS;

/// A sight watcher of the player or a vehicle (V 7): its parameter set,
/// read from its owner's section (the player's `[actor]`) or the read's
/// failure, reported as fatal at first use (2.2's reading, ours for the
/// watcher, TODO(#1890)), its not-yet records, its own seen records (their
/// seer's place the owner's: ours, TODO(#1890)) and its sight pass.
#[derive(Clone, Debug)]
pub struct Watcher {
    pub set: Result<VisionSet, String>,
    pub visual: VisualMemory,
    pub seen: GroupMemory,
    pub sight: SightPass,
}

/// A creature's senses.
#[derive(Clone, Debug)]
pub struct CreatureSenses {
    /// Its vision parameters as read at load, or the read's failure,
    /// reported as fatal at first use (V 2.2: read without defaults).
    pub params: Result<VisionParams, String>,
    pub bone_head: Vec<u8>,
    pub visual: VisualMemory,
    pub memory: Memory,
    pub group: Option<GroupKey>,
    pub sight: SightPass,
    /// The clock (`time_global()`) at its last vision update, 0 before the
    /// first (stalker-combat.md 6.4, believed: its sensing's).
    pub vision_at: u32,
}

#[cfg(test)]
impl CreatureSenses {
    /// A creature's senses in group `group`, with nothing remembered.
    pub(crate) fn in_group(group: Option<GroupKey>) -> Self {
        CreatureSenses {
            params: Err("no vision parameters".into()),
            bone_head: Vec::new(),
            visual: VisualMemory::new(),
            memory: Memory::new(None, None, None),
            group,
            sight: SightPass::new(0),
            vision_at: 0,
        }
    }
}

/// Every creature's senses and the groups' entries.
#[derive(Clone, Debug, Default)]
pub struct Senses {
    pub creatures: BTreeMap<u16, CreatureSenses>,
    pub groups: BTreeMap<GroupKey, Group>,
    /// The sight watchers, by owner (V 7).
    pub watchers: BTreeMap<u16, Watcher>,
}

impl Senses {
    /// A creature's member bit (V 5.1, CM 2.2).
    pub fn bit(&self, id: u16) -> u32 {
        let Some(c) = self.creatures.get(&id) else {
            return 0;
        };
        let Some(g) = c.group.and_then(|k| self.groups.get(&k)) else {
            return 0;
        };
        match g.coordinator.iter().position(|&m| m == id) {
            Some(i) => 1u32 << (i % 32),
            None => ALL_BITS,
        }
    }

    /// The group storage of creature `id`.
    pub fn group_of(&self, id: u16) -> Option<&Group> {
        let key = self.creatures.get(&id)?.group?;
        self.groups.get(&key)
    }

    /// Seen now by creature `id` (V 6's `see`).
    pub fn sees(&self, id: u16, object: u16) -> bool {
        let bit = self.bit(id);
        self.group_of(id)
            .is_some_and(|g| g.memory.seen_now(object, bit))
    }

    /// Seen now by the sight watcher of `owner` (V 7: X 7.4's `see` on the
    /// player reads its watcher's records).
    pub fn watcher_sees(&self, owner: u16, object: u16) -> bool {
        (self.watchers.get(&owner)).is_some_and(|w| w.seen.seen_now(object, WATCHER_BIT))
    }

    /// Whether creature `id`'s group holds a seen record of an object of
    /// section `section` (V 6's `see(section)`).
    pub fn sees_section(&self, id: u16, objects: &GameObjects, section: &[u8]) -> bool {
        self.group_of(id).is_some_and(|g| {
            g.memory.seen.iter().any(|r| {
                (r.record.object)
                    .and_then(|o| objects.get(o))
                    .and_then(|o| o.section.as_deref())
                    == Some(section)
            })
        })
    }

    /// Creature `id` leaves its group (CM 2.2).
    fn leave(&mut self, id: u16) {
        let Some(c) = self.creatures.get_mut(&id) else {
            return;
        };
        c.visual.not_yet.clear();
        let Some(key) = c.group.take() else { return };
        if let Some(g) = self.groups.get_mut(&key) {
            g.members.retain(|&m| m != id);
            g.coordinator.retain(|&m| m != id);
            g.combat.retain(|&m| m != id);
            if g.members.is_empty() {
                self.groups.remove(&key);
            }
        }
    }
}

fn alive(o: &GameObject) -> bool {
    o.entity.as_ref().is_some_and(|e| e.health > 0.0)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// The direction of heading `h` and pitch `q` (V conventions).
fn direction(h: f32, q: f32) -> [f32; 3] {
    [h.sin() * q.cos(), -q.sin(), h.cos() * q.cos()]
}

/// An object's position.
fn position(o: &GameObject) -> [f32; 3] {
    transform_point(&o.placement, [0.0; 3])
}

/// The two-sided test of the cached blocker (V 4.6 step 2): whether the
/// segment crosses the triangle, the determinant outside ±10⁻⁵, at a
/// distance strictly between 0 and `l`.
fn crosses(start: [f32; 3], dir: [f32; 3], l: f32, t: &[[f32; 3]; 3]) -> bool {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() <= 1e-5 {
        return false;
    }
    let inv = 1.0 / det;
    let s = sub(start, t[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let q = cross(s, e1);
    let v = dot(dir, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let d = dot(e2, q) * inv;
    d > 0.0 && d < l
}

impl GameObjects {
    /// An object's place (CM 3.1).
    pub fn place_of(&self, id: u16) -> Place {
        let Some(o) = self.get(id) else {
            return Place::NONE;
        };
        let p = position(o);
        let centre = self.index_sphere(id).map_or(p, |(c, _)| c);
        let vertex = o.level_vertex;
        let graph = self.level_graph.as_ref();
        let valid = graph.is_some_and(|g| (vertex as usize) < g.ai.len());
        if !valid {
            return Place {
                vertex: cm::NO_VERTEX,
                position: [p[0], centre[1], p[2]],
            };
        }
        let ai = &graph.expect("valid").ai;
        if ai.in_cell(vertex, p) {
            return Place {
                vertex,
                position: [p[0], centre[1], p[2]],
            };
        }
        let v = ai.position(vertex).unwrap_or(p);
        Place {
            vertex,
            position: [v[0], p[1], v[2]],
        }
    }

    /// Whether an object's level vertex is valid (CM 5.1 item 3).
    fn valid_vertex(&self, id: u16) -> bool {
        let Some(o) = self.get(id) else { return false };
        (self.level_graph.as_ref()).is_some_and(|g| (o.level_vertex as usize) < g.ai.len())
    }

    /// Creature `id`'s sight eye (V 3.1): its position and direction, the
    /// eye and yaw offsets being 0; `None` without its senses.
    pub(crate) fn sight_eye(&self, id: u16) -> Option<([f32; 3], [f32; 3])> {
        let o = self.get(id)?;
        let senses = self.senses.creatures.get(&id)?;
        let (eye, dir, _, _) = self.eye(o, &senses.bone_head);
        Some((eye, dir))
    }

    /// The sight eye or the memory eye of creature `o` (V 3.1): position
    /// and direction, with the head's heading.
    fn eye(&self, o: &GameObject, bone: &[u8]) -> ([f32; 3], [f32; 3], f32, f32) {
        let (h, q) = match o.movement.stalker.as_ref() {
            Some(s) => (s.movement.head.heading, s.movement.head.pitch),
            None => {
                let k = o.placement[2];
                (k[0].atan2(k[2]), 0.0)
            }
        };
        (bone_position(o, bone), direction(h, q), h, q)
    }
}

/// The world of one creature's memory: the objects' answers.
struct World<'a> {
    s: &'a mut Scripts,
    me: u16,
}

impl World<'_> {
    fn with<T>(&self, id: u16, f: impl FnOnce(&GameObject) -> T) -> Option<T> {
        let objects = self.s.game_objects().ok()?;
        let objects = objects.borrow();
        objects.get(id).map(f)
    }
}

impl cm::World for World<'_> {
    fn living(&self, id: u16) -> bool {
        self.with(id, |o| o.kinds.has(Kinds::LIVING))
            .unwrap_or(false)
    }
    fn alive(&self, id: u16) -> bool {
        self.with(id, alive).unwrap_or(false)
    }
    fn destroying(&self, id: u16) -> bool {
        self.with(id, |o| o.destroying).unwrap_or(true)
    }
    fn parent(&self, id: u16) -> Option<u16> {
        self.with(id, |o| o.parent).flatten()
    }
    fn seen_by_creatures(&self, id: u16) -> bool {
        self.with(id, |o| o.seen_by_creatures).unwrap_or(false)
    }
    fn relation(&mut self, id: u16) -> Result<i32, String> {
        self.s.relation_between(self.me, id)
    }
    fn valid_vertex(&self, id: u16) -> bool {
        let Ok(objects) = self.s.game_objects() else {
            return false;
        };
        objects.borrow().valid_vertex(id)
    }
    fn human(&self, id: u16) -> bool {
        self.with(id, |o| {
            o.kinds.has(Kinds::STALKER) || o.kinds.has(Kinds::PLAYER)
        })
        .unwrap_or(false)
    }
    fn stalker(&self, id: u16) -> bool {
        self.with(id, |o| o.kinds.has(Kinds::STALKER))
            .unwrap_or(false)
    }
    fn player(&self, id: u16) -> bool {
        self.with(id, |o| o.kinds.has(Kinds::PLAYER))
            .unwrap_or(false)
    }
    fn wounded(&self, id: u16) -> bool {
        self.with(id, |o| o.stalker.as_ref().is_some_and(|s| s.wounded))
            .unwrap_or(false)
    }
    fn accessible(&self, id: u16) -> bool {
        let Ok(objects) = self.s.game_objects() else {
            return true;
        };
        let mut objects = objects.borrow_mut();
        let Some((p, k)) = objects.get(id).map(|o| (position(o), o.level_vertex)) else {
            return false;
        };
        // Without a level graph nothing is restricted (our choice, as the
        // scripts' `accessible`).
        (objects.with_restrictions(self.me, |g, r, _| {
            r.accessible_vertex(g, k) && r.accessible_position(g, p)
        }))
        .unwrap_or(true)
    }
    fn position(&self, id: u16) -> [f32; 3] {
        self.with(id, position).unwrap_or([0.0; 3])
    }
    fn victory(&mut self, id: u16) -> Result<f32, String> {
        self.evaluate(id, 66, None).map(|v| v as f32)
    }
    fn expedient(&mut self, id: u16) -> Result<bool, String> {
        self.evaluate(id, 68, Some(2)).map(|v| v != 0.0)
    }
    fn enemy_callback(&mut self, id: u16) -> Result<bool, String> {
        self.s.enemy_callback(self.me, id).map_err(|e| e.message)
    }
    fn killer(&self, id: u16) -> Option<u16> {
        self.with(id, |o| o.entity.as_ref().and_then(|e| e.killer))
            .flatten()
    }
    fn stalker_item(&mut self, id: u16) -> Result<bool, String> {
        // A state without the inventory has nothing a stalker could take.
        match self.s.inventory_context() {
            Ok(ctx) => crate::inventory::stalker_item_test(&ctx, self.me, id),
            Err(_) => Ok(false),
        }
    }
}

impl World<'_> {
    /// EF's function `number` for (this creature, `id`) (CM 5.1, 5.2).
    fn evaluate(&mut self, id: u16, number: usize, classes: Option<u32>) -> Result<f64, String> {
        let ctx = self.s.object_context().map_err(|e| e.message)?;
        let (store, files) = {
            let r = self.s.registered().map_err(|e| e.message)?;
            (r.evaluation_store.clone(), r.files.clone())
        };
        evaluation_functions::online(&ctx, &store, &files, (self.me, id), number, classes)
    }
}

fn fatal(message: String) -> Error {
    Error {
        kind: ErrorKind::Fatal,
        message,
    }
}

fn api(message: String) -> Error {
    Error {
        kind: ErrorKind::Api,
        message,
    }
}

impl Scripts {
    /// A hit reaching stalker `id`'s memory (CM 3.4; creature-hits.md 5.5)
    /// with `amount` from `hitter`: whether script callback 16 is raised.
    /// The caller tests that it is alive and not being destroyed.
    pub fn memory_hit(&mut self, id: u16, hitter: Option<u16>, amount: f32) -> Result<bool, Error> {
        let objects = self.game_objects()?;
        let now = self.registered()?.services.borrow().device.time_global();
        let senses = objects.borrow_mut().senses.creatures.remove(&id);
        let Some(mut senses) = senses else {
            return Ok(false);
        };
        let (creature, key, hitter_place, own_place) = {
            let o = objects.borrow();
            let bit = o.senses.bit_of(id, &senses);
            let x = o.get(id).ok_or_else(|| api(format!("no object {id}")))?;
            let creature = Creature {
                id,
                bit,
                monster: false,
                human: true,
                position: position(x),
                vision: senses.visual.enabled,
                // Stalker-combat.md 2.3: the combat planner joins and
                // leaves the set.
                combat: (senses.group)
                    .and_then(|k| o.senses.groups.get(&k))
                    .is_some_and(|g| g.combat.contains(&id)),
                ignore_threshold: 1.0,
                ignore_distance: 0.0,
            };
            let hitter_place = hitter.map_or(Place::NONE, |h| o.place_of(h));
            let own_place = o.place_of(id);
            (creature, senses.group, hitter_place, own_place)
        };
        let mut group = {
            let o = objects.borrow();
            key.and_then(|k| o.senses.groups.get(&k))
                .map_or_else(GroupMemory::default, |g| g.memory.clone())
        };
        let mut world = World { s: self, me: id };
        let raised = senses.memory.hit(
            &creature,
            &mut group,
            &mut world,
            hitter,
            amount,
            now,
            hitter_place,
            own_place,
        );
        let mut o = objects.borrow_mut();
        if let Some(g) = key.and_then(|k| o.senses.groups.get_mut(&k)) {
            g.memory = group;
        }
        o.senses.creatures.insert(id, senses);
        raised.map_err(api)
    }

    /// Creature `id` dies (creature-hits.md 6.3): it leaves its group (CM
    /// 2.2).
    pub(crate) fn senses_die(&mut self, id: u16) -> Result<(), Error> {
        let objects = self.game_objects()?;
        objects.borrow_mut().senses.leave(id);
        Ok(())
    }

    /// Creature `id`'s senses as it comes online: its vision parameters
    /// read from its section (V 2.2, our placement as for the other keys
    /// of script API X), its memory's counts (CM 2.1), and, alive, its
    /// registration in its group (CM 2.2; its team, squad and group as
    /// script API Q gives them).
    pub(crate) fn senses_come_online(&mut self, id: u16) -> Result<(), Error> {
        self.watcher_comes_online(id)?;
        let objects = self.game_objects()?;
        let system = self.physics_state()?.borrow().system.clone();
        let mut objects = objects.borrow_mut();
        let Some(o) = objects.get(id) else {
            return Ok(());
        };
        if !o.kinds.has(Kinds::FIGHTER) {
            return Ok(());
        }
        let section = cp1251::decode(o.section.as_deref().unwrap_or_default());
        let stalker = o.kinds.has(Kinds::STALKER);
        let key = o
            .relations
            .team
            .as_ref()
            .map(|t| (t.team, t.squad, t.group));
        let living = alive(o);
        let count = |key| {
            system
                .as_deref()
                .and_then(|s| s.get(&section, key).flatten())
                .map(|v| volya_engine_core::config::value::int(v) as i32)
        };
        let params = match system.as_deref() {
            Some(s) => VisionParams::read(s, &section, stalker),
            None => Err("no system configuration".into()),
        };
        let bone_head = system
            .as_deref()
            .and_then(|s| s.get(&section, "bone_head").flatten())
            .map_or(b"bip01_head".to_vec(), |b| b.trim().as_bytes().to_vec());
        // X 7.4: the eye's raw values, which `set_fov`, `set_range` change.
        if let (Ok(p), Some(eye)) = (
            &params,
            objects.get_mut(id).and_then(|o| o.movement.eye.as_mut()),
        ) {
            eye.fov = Some(p.eye_fov);
            eye.range = Some(p.eye_range);
        }
        let senses = CreatureSenses {
            params,
            bone_head,
            visual: VisualMemory::new(),
            memory: Memory::new(
                count("DynamicObjectsCount"),
                count("DynamicSoundsCount"),
                count("DynamicHitCount"),
            ),
            group: None,
            sight: SightPass::new(u32::from(id)),
            vision_at: 0,
        };
        let all = &mut objects.senses;
        all.creatures.insert(id, senses);
        if let (true, Some(key)) = (living, key) {
            let g = all.groups.entry(key).or_default();
            g.members.push(id);
            if stalker {
                g.coordinator.push(id);
            }
            if let Some(c) = all.creatures.get_mut(&id) {
                c.group = Some(key);
            }
        }
        Ok(())
    }

    /// Object `id` is destroyed: a creature leaves its group (CM 2.2), and
    /// every live creature forgets the object (CM 3.5); its sight watcher
    /// goes with it (a watcher's records of the object go at its next
    /// update, V 5.2 step 6).
    pub(crate) fn senses_forget(&mut self, id: u16) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let mut objects = objects.borrow_mut();
        let alive_ids: Vec<u16> = (objects.senses.creatures.keys().copied())
            .filter(|&c| objects.get(c).is_some_and(alive))
            .collect();
        let senses = &mut objects.senses;
        senses.leave(id);
        senses.creatures.remove(&id);
        senses.watchers.remove(&id);
        for c in alive_ids {
            let Some(s) = senses.creatures.get_mut(&c) else {
                continue;
            };
            s.memory.forget(id);
            s.sight.records.retain(|r| r.object != id);
            if let Some(g) = s.group.and_then(|k| senses.groups.get_mut(&k)) {
                g.memory.forget(id);
            }
        }
        Ok(())
    }

    /// Creature `id`'s sensing at its scheduled update with `delta` ms
    /// (stalker-planner.md 5.1 step 1, believed the same for monsters):
    /// alive, its sight step (V 4), the accumulation (V 5.2), a stalker's
    /// taking an enemy or danger from a group member (CM 5.5), then the
    /// memory update (CM 4). `far_plane` and `fog_density` are the
    /// current weather's (SS 9.2). A missing vision key is fatal (V 2.2).
    /// The player's sight watcher, a scheduled object of its own (V 7),
    /// updates here with its owner's `delta` (the scheduler is our choice,
    /// as the objects', script API L 5.2).
    pub fn sense_update(
        &mut self,
        id: u16,
        delta: u32,
        far_plane: f32,
        fog_density: f32,
    ) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let (senses, watcher) = {
            let mut o = objects.borrow_mut();
            let live = o.get(id).is_some_and(|x| alive(x) && !x.destroying);
            if !live {
                return Ok(());
            }
            (
                o.senses.creatures.remove(&id),
                o.senses.watchers.remove(&id),
            )
        };
        if let Some(mut watcher) = watcher {
            let result = self.watcher_update(id, &mut watcher, delta, far_plane);
            objects.borrow_mut().senses.watchers.insert(id, watcher);
            result?;
        }
        let Some(mut senses) = senses else {
            return Ok(());
        };
        let result = self.sense(id, &mut senses, delta, far_plane, fog_density);
        objects.borrow_mut().senses.creatures.insert(id, senses);
        result
    }

    fn sense(
        &mut self,
        id: u16,
        senses: &mut CreatureSenses,
        delta: u32,
        far: f32,
        fog: f32,
    ) -> Result<(), Error> {
        let params = match &senses.params {
            Ok(p) => p.clone(),
            Err(e) => {
                let ctx = self.object_context()?;
                return Err(fatal(ctx.fatal("CInifile::r_float", line!(), e, "")));
            }
        };
        let objects = self.game_objects()?;
        let now = self.registered()?.services.borrow().device.time_global();
        senses.vision_at = now;
        let (mental_danger, eye_fov, eye_range, stalker) = {
            let o = objects.borrow();
            let x = o.get(id).ok_or_else(|| api(format!("no object {id}")))?;
            let danger = x
                .movement
                .stalker
                .as_ref()
                .is_some_and(|s| s.current.mental_state == super::movement::DANGER);
            let eye = x.movement.eye.clone().unwrap_or_default();
            (
                danger,
                eye.fov.unwrap_or(params.eye_fov),
                eye.range.unwrap_or(params.eye_range),
                x.kinds.has(Kinds::STALKER),
            )
        };
        let set = *params.in_force(mental_danger);
        // V 4: the sight pass's step, alternating.
        if senses.sight.step.is_multiple_of(2) {
            self.query_step(id, senses, &params, &set, (eye_fov, eye_range), (far, fog))?;
        } else {
            let server = objects.borrow().server_time;
            self.trace_step(&mut senses.sight, set.transparency, server)?;
        }
        senses.sight.step += 1;
        let bit;
        // V 5.2: the accumulation into the group's seen records.
        {
            let mut o = objects.borrow_mut();
            bit = o.senses.bit_of(id, senses);
            let x = o.get(id).ok_or_else(|| api(format!("no object {id}")))?;
            let (eye, dir, _, _) = o.eye(x, &senses.bone_head);
            let own = o.place_of(id);
            let pair = params.effective(eye_range, eye_fov.to_radians(), None, far, fog);
            let mut in_sight = Vec::new();
            let mut histories = Vec::new();
            for r in senses
                .sight
                .records
                .iter()
                .filter(|r| cv::in_sight(r.value))
            {
                let Some(target) = o.get(r.object) else {
                    continue;
                };
                let centre = o
                    .index_sphere(r.object)
                    .map_or(position(target), |(c, _)| c);
                let to = sub(centre, eye);
                let sighted = Sighted {
                    object: r.object,
                    distance: length(to),
                    angle: cv::angle_to(dir, to),
                    // TODO(#1807): the player's ℓ; 1 here, so λ = 1.
                    light: 1.0,
                    destroying: target.destroying,
                };
                histories.push(target.recorded_positions.clone());
                in_sight.push((sighted, o.place_of(r.object)));
            }
            let list: Vec<InSight> = in_sight
                .iter()
                .zip(&histories)
                .map(|((s, place), h)| (*s, h.as_slice(), *place, own))
                .collect();
            let capacity = senses.memory.seen_capacity;
            let mut group = senses
                .group
                .and_then(|k| o.senses.groups.get(&k))
                .map(|g| g.memory.clone());
            let dt = delta as f32 * 0.001;
            match group.as_mut() {
                Some(g) => cv::update(
                    &mut senses.visual,
                    g,
                    bit,
                    capacity,
                    &set,
                    pair,
                    &list,
                    dt,
                    now,
                ),
                None => {
                    let mut g = GroupMemory::default();
                    cv::update(
                        &mut senses.visual,
                        &mut g,
                        bit,
                        capacity,
                        &set,
                        pair,
                        &list,
                        dt,
                        now,
                    );
                }
            }
            // V 5.2 step 6.
            let gone = |o: &GameObjects, id: Option<u16>| {
                id.and_then(|i| o.get(i))
                    .is_none_or(|x| x.destroying || x.parent.is_some())
            };
            senses.visual.not_yet.retain(|n| !gone(&o, Some(n.object)));
            if let Some(g) = group.as_mut() {
                g.seen.retain(|r| !gone(&o, r.record.object));
            }
            if let (Some(g), Some(k)) = (group, senses.group)
                && let Some(entry) = o.senses.groups.get_mut(&k)
            {
                entry.memory = g;
            }
        }
        let creature = {
            let o = objects.borrow();
            let x = o.get(id).ok_or_else(|| api(format!("no object {id}")))?;
            let (threshold, distance) = x.movement.stalker.as_ref().map_or((1.0, 0.0), |s| {
                (s.ignore_monster_threshold, s.max_ignore_monster_distance)
            });
            Creature {
                id,
                bit,
                monster: !stalker,
                human: stalker,
                position: position(x),
                vision: senses.visual.enabled,
                // Stalker-combat.md 2.3: the combat planner joins and
                // leaves the set.
                combat: (senses.group)
                    .and_then(|k| o.senses.groups.get(&k))
                    .is_some_and(|g| g.combat.contains(&id)),
                ignore_threshold: threshold,
                ignore_distance: distance,
            }
        };
        let Some(key) = senses.group else {
            return Ok(());
        };
        let mut group = {
            let o = objects.borrow();
            (o.senses.groups.get(&key)).map_or_else(GroupMemory::default, |g| g.memory.clone())
        };
        // CM 5.5: seen allies, for a stalker.
        if stalker {
            let allies: BTreeMap<u16, (Option<u16>, Option<Danger>)> = {
                let o = objects.borrow();
                (o.senses.creatures.iter())
                    .map(|(&k, c)| (k, (c.memory.enemy.enemy, c.memory.danger.chosen)))
                    .collect()
            };
            let mut world = World { s: self, me: id };
            let found = cm::seen_allies(&mut senses.memory, &creature, &group, &mut world, |a| {
                allies.get(&a).copied()
            })
            .map_err(api)?;
            if let Some(enemy) = found {
                let o = objects.borrow();
                let (op, sp) = (o.place_of(enemy), o.place_of(id));
                group.make_visible_somewhen(enemy, bit, senses.memory.seen_capacity, now, op, sp);
            }
        }
        // CM 4.
        let mut world = World { s: self, me: id };
        let updated = senses.memory.update(&creature, &mut group, &mut world, now);
        if let Some(g) = objects.borrow_mut().senses.groups.get_mut(&key) {
            g.memory = group;
        }
        // A change of enemy told (CM 5.3 step 5): the best weapon's mark
        // "chosen" is cleared (script-api-inventory.md 8.4).
        if std::mem::take(&mut senses.memory.enemy.changed) {
            let inventories = objects.borrow().inventories();
            inventories.borrow_mut().enemy_changed(id);
        }
        // The choices the stalker's planner reads (stalker-planner.md 1.2).
        if let Some(s) = (objects.borrow_mut().get_mut(id)).and_then(|o| o.stalker.as_mut()) {
            let e = &senses.memory.enemy;
            s.choices.enemy = e.enemy;
            if e.enemy.is_some() {
                s.choices.enemy_chosen_at = e.last_enemy_time;
            }
            s.choices.danger = senses.memory.danger.chosen.is_some();
            s.choices.item = senses.memory.items.chosen;
        }
        updated.map_err(|e| self.error_of(e))
    }

    /// An error of the memory's answers: fatal when the state is stopped.
    fn error_of(&self, message: String) -> Error {
        let kind = if self.fatal_flag().borrow().is_some() {
            ErrorKind::Fatal
        } else {
            ErrorKind::Api
        };
        Error { kind, message }
    }

    /// V 4.2: the query step's kept list.
    fn query_step(
        &mut self,
        id: u16,
        senses: &mut CreatureSenses,
        params: &VisionParams,
        set: &cv::VisionSet,
        (eye_fov, eye_range): (f32, f32),
        (far, fog): (f32, f32),
    ) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let (candidates, eye, stalker) = {
            let o = objects.borrow();
            let x = o.get(id).ok_or_else(|| api(format!("no object {id}")))?;
            let (eye, dir, h, q) = o.eye(x, &senses.bone_head);
            let (r, fov) = params.effective(set.max * eye_range, eye_fov, None, far, fog);
            let half = (fov.to_radians() / 2.0).max(0.0);
            let up = [h.sin() * q.sin(), q.cos(), h.cos() * q.sin()];
            let frustum = Frustum {
                eye,
                dir,
                up,
                far: r,
                half_width: half,
                half_height: half,
            };
            (
                o.frustum_entries(&frustum),
                eye,
                x.kinds.has(Kinds::STALKER),
            )
        };
        let mut kept = Vec::new();
        for k in candidates {
            if kept.contains(&k) || !self.relevant(id, k, stalker)? {
                continue;
            }
            kept.push(k);
        }
        senses.sight.kept = kept;
        senses.sight.eye = eye;
        Ok(())
    }

    /// V 4.4: whether creature `id` finds object `k` relevant.
    fn relevant(&mut self, id: u16, k: u16, stalker: bool) -> Result<bool, Error> {
        let objects = self.game_objects()?;
        let (kinds, living, team, my_team) = {
            let o = objects.borrow();
            let Some(x) = o.get(k) else { return Ok(false) };
            let team = |o: &GameObject| o.relations.team.as_ref().map(|t| t.team);
            (x.kinds, alive(x), team(x), o.get(id).and_then(team))
        };
        if stalker {
            return Ok(kinds.has(Kinds::LIVING) || kinds.has(Kinds::ITEM));
        }
        if !kinds.has(Kinds::ENTITY) {
            return Ok(false);
        }
        if kinds.has(Kinds::LIVING) && living {
            let enemy = my_team != team && self.relation_between(id, k).map_err(api)? == 2;
            return Ok(enemy);
        }
        Ok(true)
    }

    /// V 4.5: the trace step of `pass` at `now` (ms; the server clock for
    /// a creature, the global clock for a sight watcher, V 7), with the
    /// set's transparency `tau`.
    fn trace_step(&mut self, pass: &mut SightPass, tau: f32, now: u32) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let dt = pass
            .traced_at
            .map_or(0.0, |t| now.wrapping_sub(t) as f32 * 0.001);
        pass.traced_at = Some(now);
        for &k in &pass.kept {
            if !pass.compared.contains(&k) {
                pass.records.push(SightRecord {
                    object: k,
                    value: NEW_SIGHT_VALUE,
                    offset: [0.0; 3],
                    traced: None,
                    ray: None,
                    blocker: None,
                });
            }
        }
        let kept = pass.kept.clone();
        pass.records.retain(|r| kept.contains(&r.object));
        pass.compared = kept;
        let physics = self.physics_state()?;
        let physics = physics.borrow();
        let o = objects.borrow();
        let eye = pass.eye;
        for r in &mut pass.records {
            let Some(x) = o.get(r.object) else { continue };
            let Some((lo, hi)) = x.model_box.filter(|_| x.visual.is_some()) else {
                r.value = -1.0;
                continue;
            };
            let p = position(x);
            let moved = |a: [f32; 3], b: [f32; 3]| (0..3).any(|i| (a[i] - b[i]).abs() >= 0.1);
            if !r.value.is_sign_negative()
                && r.traced
                    .is_some_and(|(op, ep)| !moved(op, p) && !moved(ep, eye))
            {
                continue;
            }
            r.traced = Some((p, eye));
            let c = [
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                (lo[2] + hi[2]) / 2.0,
            ];
            let s = [
                (hi[0] - lo[0]) / 2.0,
                (hi[1] - lo[1]) / 2.0,
                (hi[2] - lo[2]) / 2.0,
            ];
            let local = [
                c[0] + s[0] * r.offset[0],
                c[1] + s[1] * r.offset[1],
                c[2] + s[2] * r.offset[2],
            ];
            let vis = transform_point(&x.placement, local);
            let d = sub(vis, eye);
            let l = length(d);
            if l <= 0.001 {
                r.value = cv::traced_value(r.value, true, dt);
                continue;
            }
            let dir = [d[0] / l, d[1] / l, d[2] / l];
            let t = transparency(r, physics.level.as_deref(), eye, dir, l, tau);
            if t >= tau {
                r.value = cv::traced_value(r.value, true, dt);
            } else {
                r.value = cv::traced_value(r.value, false, dt);
                r.offset = cv::point_offset(&mut pass.random);
            }
        }
        Ok(())
    }

    /// The sight watcher of `owner` as it comes online (V 7): the player's,
    /// with its section's set (`[actor]`'s keys, read as 2.2 reads a set:
    /// our reading). A vehicle's watcher looks through the vehicle's own
    /// camera, which Volya Engine doesn't have (TODO(#1891)).
    pub(crate) fn watcher_comes_online(&mut self, owner: u16) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let system = self.physics_state()?.borrow().system.clone();
        let mut objects = objects.borrow_mut();
        let Some(o) = objects.get(owner) else {
            return Ok(());
        };
        if !o.kinds.has(Kinds::PLAYER) {
            return Ok(());
        }
        let section = cp1251::decode(o.section.as_deref().unwrap_or_default());
        let set = match system.as_deref() {
            Some(s) => VisionSet::read(s, &section),
            None => Err("no system configuration".into()),
        };
        let watcher = Watcher {
            set,
            visual: VisualMemory::new(),
            seen: GroupMemory::default(),
            sight: SightPass::new(u32::from(owner)),
        };
        objects.senses.watchers.insert(owner, watcher);
        Ok(())
    }

    /// The sight watcher of `owner` at its scheduled update with `delta` ms
    /// (V 7): the query step or the trace step of V 4 from the player's
    /// active camera (the device's, script API B 3.2), the query's far
    /// plane the weather's `far`, then the accumulation of V 5.2 with its
    /// set, the camera's position and direction its eye and (`far`, the
    /// camera's field of view) its effective pair.
    fn watcher_update(
        &mut self,
        owner: u16,
        watcher: &mut Watcher,
        delta: u32,
        far: f32,
    ) -> Result<(), Error> {
        let set = match &watcher.set {
            Ok(s) => *s,
            Err(e) => {
                let ctx = self.object_context()?;
                return Err(fatal(ctx.fatal("CInifile::r_float", line!(), e, "")));
            }
        };
        let (now, camera) = {
            let services = self.registered()?.services.borrow();
            (services.device.time_global(), services.device.camera())
        };
        let objects = self.game_objects()?;
        let fov = camera.fov.to_radians();
        if watcher.sight.step.is_multiple_of(2) {
            // V 4.2 over the camera's frustum: its vertical field of view
            // and the aspect factor of its projection (horizontal scale
            // over vertical, view-projection.md 2).
            let half_height = (fov / 2.0).max(0.0);
            let aspect = if camera.aspect_ratio > 0.0 {
                camera.aspect_ratio
            } else {
                1.0
            };
            let half_width = (half_height.tan() / aspect).atan();
            let frustum = Frustum {
                eye: camera.pos,
                dir: camera.dir,
                up: camera.top,
                far,
                half_width,
                half_height,
            };
            let o = objects.borrow();
            let player = o.get(owner).is_some_and(|x| x.kinds.has(Kinds::PLAYER));
            let mut kept = Vec::new();
            for k in o.frustum_entries(&frustum) {
                let Some(x) = o.get(k) else { continue };
                // V 4.4: the player's watcher finds living entities
                // relevant, a vehicle's only the player.
                let relevant = if player {
                    x.kinds.has(Kinds::LIVING)
                } else {
                    x.kinds.has(Kinds::PLAYER)
                };
                if relevant && !kept.contains(&k) {
                    kept.push(k);
                }
            }
            watcher.sight.kept = kept;
            watcher.sight.eye = camera.pos;
        } else {
            self.trace_step(&mut watcher.sight, set.transparency, now)?;
        }
        watcher.sight.step += 1;
        let o = objects.borrow();
        let own = o.place_of(owner);
        let mut in_sight = Vec::new();
        let mut histories = Vec::new();
        for r in watcher
            .sight
            .records
            .iter()
            .filter(|r| cv::in_sight(r.value))
        {
            let Some(target) = o.get(r.object) else {
                continue;
            };
            let centre = (o.index_sphere(r.object)).map_or(position(target), |(c, _)| c);
            let to = sub(centre, camera.pos);
            let sighted = Sighted {
                object: r.object,
                distance: length(to),
                angle: cv::angle_to(camera.dir, to),
                // TODO(#1807): the player's ℓ; 1 here, so λ = 1.
                light: 1.0,
                destroying: target.destroying,
            };
            histories.push(target.recorded_positions.clone());
            in_sight.push((sighted, o.place_of(r.object)));
        }
        let list: Vec<InSight> = (in_sight.iter().zip(&histories))
            .map(|((s, place), h)| (*s, h.as_slice(), *place, own))
            .collect();
        // TODO(#1890): the capacity of a watcher's seen records isn't
        // established; unbounded here.
        cv::update(
            &mut watcher.visual,
            &mut watcher.seen,
            WATCHER_BIT,
            i32::MAX,
            &set,
            (far, fov),
            &list,
            delta as f32 * 0.001,
            now,
        );
        // V 5.2 step 6; step 7 is a creature's only.
        let gone = |id: u16| o.get(id).is_none_or(|x| x.destroying || x.parent.is_some());
        (watcher.visual.not_yet).retain(|n| !gone(n.object));
        (watcher.seen.seen).retain(|r| r.record.object.is_some_and(|i| !gone(i)));
        Ok(())
    }
}

/// A view frustum (V 4.2 step 3): from `eye` along the unit `dir` with the
/// unit `up`, its far plane at `far` and the half angles of its width and
/// height; its left, right, top, bottom and far planes are used.
struct Frustum {
    eye: [f32; 3],
    dir: [f32; 3],
    up: [f32; 3],
    far: f32,
    half_width: f32,
    half_height: f32,
}

impl GameObjects {
    /// V 4.2 step 4: the spatial index's entries of the seen-by-creatures
    /// kind whose spheres are not outside `f`.
    fn frustum_entries(&self, f: &Frustum) -> Vec<u16> {
        let dir = f.dir;
        let right = cross(f.up, dir);
        let plane = |a: [f32; 3], half: f32, sign: f32| {
            let (c, s) = (half.cos() * sign, half.sin());
            [
                a[0] * c + dir[0] * s,
                a[1] * c + dir[1] * s,
                a[2] * c + dir[2] * s,
            ]
        };
        let sides = [
            plane(right, f.half_width, 1.0),
            plane(right, f.half_width, -1.0),
            plane(f.up, f.half_height, 1.0),
            plane(f.up, f.half_height, -1.0),
        ];
        let (tw, th) = (f.half_width.tan(), f.half_height.tan());
        let reach = f.far * (1.0 + tw * tw + th * th).sqrt();
        let found = self.index.query(f.eye, reach.max(0.0), |k| {
            self.get(k).is_some_and(|x| x.seen_by_creatures)
        });
        (found.into_iter())
            .filter(|&(_, (centre, radius))| {
                let d = sub(centre, f.eye);
                sides.iter().all(|n| dot(*n, d) >= -radius) && dot(dir, d) - f.far <= radius
            })
            .map(|(k, _)| k)
            .collect()
    }
}

impl Senses {
    /// The bit of creature `id` whose senses `s` are taken out of the map.
    fn bit_of(&self, id: u16, s: &CreatureSenses) -> u32 {
        let Some(g) = s.group.and_then(|k| self.groups.get(&k)) else {
            return 0;
        };
        match g.coordinator.iter().position(|&m| m == id) {
            Some(i) => 1u32 << (i % 32),
            None => ALL_BITS,
        }
    }
}

/// V 4.6: the transparency between the eye and the vis point.
fn transparency(
    r: &mut SightRecord,
    level: Option<&dyn super::physics::LevelQueries>,
    start: [f32; 3],
    dir: [f32; 3],
    l: f32,
    tau: f32,
) -> f32 {
    if let Some(c) = r.ray
        && (0..3).all(|i| (c.start[i] - start[i]).abs() <= 0.001)
        && (dot(c.direction, dir) - 1.0).abs() <= 1e-5
        && (c.length - l).abs() <= 1e-5
    {
        return c.transparency;
    }
    if let Some(t) = &r.blocker
        && crosses(start, dir, l, t)
    {
        return 0.0;
    }
    let mut hits = level.map_or_else(Vec::new, |q| q.sight_hits(start, dir, l));
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    let mut t = 1.0f32;
    for h in &hits {
        t *= h.transparency;
        if h.transparency.abs() < 1e-7 {
            r.blocker = Some(h.triangle);
        }
        if t <= tau {
            break;
        }
    }
    r.ray = (!hits.is_empty()).then_some(CachedRay {
        start,
        direction: dir,
        length: l,
        transparency: t,
    });
    t
}
