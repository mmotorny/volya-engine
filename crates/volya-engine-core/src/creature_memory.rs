// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What a creature remembers and chooses
//! (docs/behavior/creature-memory.md, CH-15; section numbers are its): the
//! group's seen, sound and hit records (2.2, 3), the memory update that
//! feeds them to the enemy, item and danger choices (4), the enemy choice
//! (5.1 – 5.3), the danger choice (6) and the item choice (7, with
//! docs/behavior/script-api-inventory.md 8.3's item memory, cited as S).
//! The engine answers what the choices ask of the objects through
//! [`World`].
//!
//! Not here: the coordinator's combat set and its assignments (5.4: a
//! stalker joins the set as its combat planner starts; the assignments
//! are TODO(#1856)), the grenade danger of an explosive offered to a
//! stalker's item choice (6.2, TODO(#1873)), the monsters' own
//! memories (8, TODO(#1809)) and the saved state (9, TODO(#1810)).

/// A level vertex none (3.1: −1).
pub const NO_VERTEX: u32 = u32::MAX;

/// All member bits: a monster's (V 5.1).
pub const ALL_BITS: u32 = u32::MAX;

/// A place (3.1): a level vertex and a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub vertex: u32,
    pub position: [f32; 3],
}

impl Place {
    /// The place of no object (3.1).
    pub const NONE: Place = Place {
        vertex: NO_VERTEX,
        position: [0.0; 3],
    };
}

impl Default for Place {
    fn default() -> Self {
        Place::NONE
    }
}

/// The common fields of a record (3.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub object: Option<u16>,
    pub level_time: u32,
    pub last_level_time: u32,
    pub enabled: bool,
    pub object_place: Place,
    pub own_place: Place,
    pub squad: u32,
}

impl Record {
    /// A record made by a refresh (3.1) with squad mask `squad`.
    fn new(
        object: Option<u16>,
        squad: u32,
        now: u32,
        object_place: Place,
        own_place: Place,
    ) -> Self {
        let mut r = Record {
            object,
            level_time: 0,
            last_level_time: 0,
            enabled: true,
            object_place,
            own_place,
            squad,
        };
        r.refresh(now, object_place, own_place);
        r
    }

    /// A refresh (3.1).
    fn refresh(&mut self, now: u32, object_place: Place, own_place: Place) {
        self.last_level_time = self.level_time;
        self.level_time = now;
        self.object_place = object_place;
        self.own_place = own_place;
        self.enabled = true;
    }
}

/// A seen record (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenRecord {
    pub record: Record,
    pub visible: u32,
}

/// A sound record (3.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundRecord {
    pub record: Record,
    pub sound_type: u32,
    pub power: f32,
}

/// A hit record (3.4). Its direction and bone index are unestablished (the
/// hit's are not stored, 3.4): a new record's are zero (TODO(#1808)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitRecord {
    pub record: Record,
    pub direction: [f32; 3],
    pub bone: u16,
    pub amount: f32,
}

/// Adds `item` to a list of `capacity` (3.3): appended, or over the record
/// with the smallest level time (the first of equal ones) when full.
fn add<T>(list: &mut Vec<T>, capacity: i32, item: T, record: fn(&T) -> &Record) {
    let capacity = usize::try_from(capacity).unwrap_or(0);
    if list.len() < capacity {
        list.push(item);
        return;
    }
    let oldest = (0..list.len()).fold(None, |best: Option<usize>, i| match best {
        Some(b) if record(&list[b]).level_time <= record(&list[i]).level_time => Some(b),
        _ => Some(i),
    });
    if let Some(i) = oldest {
        list[i] = item;
    }
}

/// The record lists of a group's level entry (2.2), shared by its members.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupMemory {
    pub seen: Vec<SeenRecord>,
    pub sounds: Vec<SoundRecord>,
    pub hits: Vec<HitRecord>,
}

impl GroupMemory {
    /// V 5.2 step 4's recording by the member of `bit`: a refresh with the
    /// bit added to both masks, or a new record with the bit as both
    /// (capacity `DynamicObjectsCount`, V 5.1).
    pub fn record_seen(
        &mut self,
        object: u16,
        bit: u32,
        capacity: i32,
        now: u32,
        object_place: Place,
        own_place: Place,
    ) {
        if let Some(r) = self
            .seen
            .iter_mut()
            .find(|r| r.record.object == Some(object))
        {
            r.record.squad |= bit;
            r.visible |= bit;
            r.record.refresh(now, object_place, own_place);
            return;
        }
        let record = Record::new(Some(object), bit, now, object_place, own_place);
        let seen = SeenRecord {
            record,
            visible: bit,
        };
        add(&mut self.seen, capacity, seen, |r| &r.record);
    }

    /// X 7.3's `make_object_visible_somewhen` (V 6): the object recorded as
    /// passed without the test, then the member's visible bit put back as
    /// it was. An existing record gets the bit in both masks and is
    /// enabled, without a refresh (V 6's text disputed in review: which is
    /// unestablished, TODO(#1807)); a new one is made with now's time and
    /// places.
    pub fn make_visible_somewhen(
        &mut self,
        object: u16,
        bit: u32,
        capacity: i32,
        now: u32,
        object_place: Place,
        own_place: Place,
    ) {
        if let Some(r) = self
            .seen
            .iter_mut()
            .find(|r| r.record.object == Some(object))
        {
            r.record.squad |= bit;
            r.record.enabled = true;
            return;
        }
        let record = Record::new(Some(object), bit, now, object_place, own_place);
        let seen = SeenRecord { record, visible: 0 };
        add(&mut self.seen, capacity, seen, |r| &r.record);
    }

    /// Seen now by the member of `bit` (conventions; V 6's `see`): a seen
    /// record of the object whose visible mask has the bit.
    pub fn seen_now(&self, object: u16, bit: u32) -> bool {
        self.seen
            .iter()
            .any(|r| r.record.object == Some(object) && r.visible & bit != 0)
    }

    /// A sound handed to a stalker's memory (3.3) by the member of `bit`:
    /// `ignored` when the source is the stalker, is held by it or is seen
    /// now by it (step 1).
    #[allow(clippy::too_many_arguments)]
    pub fn hear(
        &mut self,
        source: Option<u16>,
        sound_type: u32,
        position: [f32; 3],
        power: f32,
        bit: u32,
        capacity: i32,
        now: u32,
        source_place: Place,
        own_place: Place,
    ) {
        let found = self.sounds.iter_mut().find(|r| r.record.object == source);
        match found {
            None => {
                let record = Record::new(source, bit, now, source_place, own_place);
                let sound = SoundRecord {
                    record,
                    sound_type,
                    power,
                };
                add(&mut self.sounds, capacity, sound, |r| &r.record);
            }
            Some(r) => {
                r.record.squad |= bit;
                r.record.refresh(now, source_place, own_place);
                if source.is_none() {
                    r.record.object_place.position = position;
                }
                r.sound_type = sound_type;
                r.power = power;
            }
        }
    }

    /// A hit record of `hitter` entered by the member of `bit` (3.4 step
    /// 4).
    #[allow(clippy::too_many_arguments)]
    pub fn enter_hit(
        &mut self,
        hitter: u16,
        amount: f32,
        bit: u32,
        capacity: i32,
        now: u32,
        hitter_place: Place,
        own_place: Place,
    ) {
        if let Some(r) = self
            .hits
            .iter_mut()
            .find(|r| r.record.object == Some(hitter))
        {
            r.record.squad |= bit;
            r.record.refresh(now, hitter_place, own_place);
            r.amount = r.amount.max(amount);
            return;
        }
        let record = Record::new(Some(hitter), bit, now, hitter_place, own_place);
        let hit = HitRecord {
            record,
            direction: [0.0; 3],
            bone: 0,
            amount,
        };
        add(&mut self.hits, capacity, hit, |r| &r.record);
    }

    /// Removes every record of `object` (3.5, an object destroyed).
    pub fn forget(&mut self, object: u16) {
        self.seen.retain(|r| r.record.object != Some(object));
        self.sounds.retain(|r| r.record.object != Some(object));
        self.hits.retain(|r| r.record.object != Some(object));
    }

    /// The greatest level time among the seen, sound and hit records of
    /// `object` and the object place of the record holding it (the first in
    /// that order on a tie), for X 7.3's `memory_time` and
    /// `memory_position`.
    pub fn latest(&self, object: u16) -> Option<(u32, Place)> {
        let all = (self.seen.iter().map(|r| &r.record))
            .chain(self.sounds.iter().map(|r| &r.record))
            .chain(self.hits.iter().map(|r| &r.record));
        all.filter(|r| r.object == Some(object))
            .fold(None, |best: Option<&Record>, r| match best {
                Some(b) if b.level_time >= r.level_time => Some(b),
                _ => Some(r),
            })
            .map(|r| (r.level_time, r.object_place))
    }

    /// X 7.3's `enable_memory_object`: the enabled flag of the records of
    /// `object`.
    pub fn enable(&mut self, object: u16, on: bool) {
        let all = (self.seen.iter_mut().map(|r| &mut r.record))
            .chain(self.sounds.iter_mut().map(|r| &mut r.record))
            .chain(self.hits.iter_mut().map(|r| &mut r.record));
        for r in all.filter(|r| r.object == Some(object)) {
            r.enabled = on;
        }
    }
}

/// The danger types (X 8.2).
pub mod danger_type {
    pub const BULLET_RICOCHET: i32 = 0;
    pub const ATTACK_SOUND: i32 = 1;
    pub const ENTITY_ATTACKED: i32 = 2;
    pub const ENTITY_DEATH: i32 = 3;
    pub const ENTITY_CORPSE: i32 = 4;
    pub const ATTACKED: i32 = 5;
    pub const GRENADE: i32 = 6;
    pub const ENEMY_SOUND: i32 = 7;
}

/// The perceive types (X 8.2).
pub mod perceive_type {
    pub const VISUAL: i32 = 0;
    pub const SOUND: i32 = 1;
    pub const HIT: i32 = 2;
}

/// A danger (6.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Danger {
    pub object: Option<u16>,
    pub dependent: Option<u16>,
    pub position: [f32; 3],
    pub time: u32,
    pub danger_type: i32,
    pub perceive_type: i32,
}

impl Danger {
    /// The same danger (6.1).
    pub fn same(&self, other: &Danger) -> bool {
        self.object == other.object
            && self.danger_type == other.danger_type
            && self.perceive_type == other.perceive_type
    }

    /// Its weight *k* (6.4).
    fn weight(&self) -> u32 {
        use danger_type::*;
        match self.danger_type {
            GRENADE | ENEMY_SOUND => 1000,
            ENTITY_ATTACKED | ATTACKED => 2000,
            ENTITY_CORPSE => 2250,
            ATTACK_SOUND => 2500,
            _ => 3000,
        }
    }

    /// Its score at `now` (6.4): the age in ms plus 10 *k*.
    pub fn score(&self, now: u32) -> u32 {
        now.wrapping_sub(self.time).wrapping_add(10 * self.weight())
    }
}

/// The danger choice (6.3, 6.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DangerChoice {
    pub dangers: Vec<Danger>,
    pub ignored: Vec<u16>,
    /// Dangers older than it are dropped; set by the stalker's planner
    /// actions (6.4, CH-17 – CH-19).
    pub time_line: u32,
    pub chosen: Option<Danger>,
}

impl DangerChoice {
    fn ignore(&mut self, id: u16) {
        if !self.ignored.contains(&id) {
            self.ignored.push(id);
        }
    }

    fn useful(&self, d: &Danger) -> bool {
        let from = d
            .object
            .is_none_or(|o| d.dependent.is_some() || !self.ignored.contains(&o));
        from && d.time >= self.time_line
    }

    /// Adds a danger (6.3); `has_enemy` whether the creature currently has
    /// an enemy.
    pub fn add(&mut self, d: Danger, has_enemy: bool) {
        if has_enemy && let Some(o) = d.object {
            self.ignore(o);
        }
        if !self.useful(&d) {
            return;
        }
        match self.dangers.iter_mut().find(|x| x.same(&d)) {
            Some(x) => *x = d,
            None => self.dangers.push(d),
        }
    }

    /// The choice at `now` (6.4).
    pub fn update(&mut self, now: u32) {
        let mut kept = Vec::with_capacity(self.dangers.len());
        for d in std::mem::take(&mut self.dangers) {
            if self.useful(&d) {
                kept.push(d);
            } else if d.danger_type == danger_type::ENTITY_CORPSE
                && let Some(o) = d.object
            {
                self.ignore(o);
            }
        }
        self.dangers = kept;
        self.chosen = self
            .dangers
            .iter()
            .fold(None, |best: Option<&Danger>, d| match best {
                Some(b) if b.score(now) <= d.score(now) => Some(b),
                _ => Some(d),
            })
            .copied();
    }

    /// Reinitialisation (2.1): the dangers, the ignored ids and the time
    /// line cleared.
    pub fn clear(&mut self) {
        *self = DangerChoice::default();
    }

    /// An object destroyed leaves the choice (3.5).
    pub fn forget(&mut self, id: u16) {
        self.dangers
            .retain(|d| d.object != Some(id) && d.dependent != Some(id));
        if self
            .chosen
            .is_some_and(|d| d.object == Some(id) || d.dependent == Some(id))
        {
            self.chosen = None;
        }
    }
}

/// The enemy choice (5).
#[derive(Clone, Debug, PartialEq)]
pub struct EnemyChoice {
    pub candidates: Vec<u16>,
    pub enemy: Option<u16>,
    /// The time of the last change (5.3 step 4).
    pub last_change: u32,
    /// The see check (5.3 step 2): on when the choice is made; the
    /// stalker's get-ready-to-kill action turns it off while it runs
    /// (stalker-combat.md 6.2).
    pub see_check: bool,
    pub last_enemy_time: u32,
    pub last_enemy: Option<u16>,
    /// Set when a re-choice takes another enemy than the current one, none
    /// included (5.3 step 5: the creature is told); the creature clears it
    /// as it is told.
    pub changed: bool,
}

impl Default for EnemyChoice {
    fn default() -> Self {
        EnemyChoice {
            candidates: Vec::new(),
            enemy: None,
            last_change: 0,
            see_check: true,
            last_enemy_time: 0,
            last_enemy: None,
            changed: false,
        }
    }
}

/// The item choice (7; S 8.3's item memory): the list of candidates and
/// the selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemChoice {
    pub candidates: Vec<u16>,
    pub chosen: Option<u16>,
}

/// What the memory asks of the objects, for one creature.
pub trait World {
    /// The object has health (stalkers, monsters, the trader, the player).
    fn living(&self, id: u16) -> bool;
    /// Its health is above 0.
    fn alive(&self, id: u16) -> bool;
    /// It is marked for destruction.
    fn destroying(&self, id: u16) -> bool;
    /// The object holding it.
    fn parent(&self, id: u16) -> Option<u16>;
    /// Its spatial kind has the seen-by-creatures bit (V 4.3).
    fn seen_by_creatures(&self, id: u16) -> bool;
    /// The creature's relation to it (Q 4).
    fn relation(&mut self, id: u16) -> Result<i32, String>;
    /// Its level vertex is valid.
    fn valid_vertex(&self, id: u16) -> bool;
    /// It answers human (conventions).
    fn human(&self, id: u16) -> bool;
    fn stalker(&self, id: u16) -> bool;
    fn player(&self, id: u16) -> bool;
    /// A stalker in the `wounded` state (AS 3).
    fn wounded(&self, id: u16) -> bool;
    /// Its position and level vertex are accessible to the creature (CP 3,
    /// radius 0.001).
    fn accessible(&self, id: u16) -> bool;
    fn position(&self, id: u16) -> [f32; 3];
    /// EF's function 66 for (creature, it) (5.2).
    fn victory(&mut self, id: u16) -> Result<f32, String>;
    /// Whether the class index of EF's function 68 with 2 classes for
    /// (creature, it) is not 0 (5.1).
    fn expedient(&mut self, id: u16) -> Result<bool, String>;
    /// The enemy callback's result (OC 7), true when none is stored.
    fn enemy_callback(&mut self, id: u16) -> Result<bool, String>;
    /// A dead living object's killer (6.2).
    fn killer(&self, id: u16) -> Option<u16>;
    /// The stalker's item test of the object (7; S 8.3: the common test,
    /// then the stalker's own).
    fn stalker_item(&mut self, id: u16) -> Result<bool, String>;
}

/// The creature a memory belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Creature {
    pub id: u16,
    /// Its member bit (V 5.1, 2.2): all bits for a monster.
    pub bit: u32,
    pub monster: bool,
    pub human: bool,
    pub position: [f32; 3],
    /// The vision flag (V 5.2 step 1).
    pub vision: bool,
    /// In its coordinator's combat set (4 step 3; monsters: off).
    pub combat: bool,
    /// The ignore threshold and distance (2.1, X 8.1).
    pub ignore_threshold: f32,
    pub ignore_distance: f32,
}

/// A creature's memory (2.1): the capacities, the choices and the last
/// hitter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    /// `DynamicObjectsCount`, `DynamicSoundsCount`, `DynamicHitCount`.
    pub seen_capacity: i32,
    pub sound_capacity: i32,
    pub hit_capacity: i32,
    pub enemy: EnemyChoice,
    pub danger: DangerChoice,
    pub items: ItemChoice,
    pub last_hitter: Option<u16>,
}

/// The weapon-shoot, bullet-hit, injure and death bits of a sound type
/// (6.2; S1 7.2).
const BULLET_HIT: u32 = 0x0008_0000;
const WEAPON_SHOOT: u32 = 0x8020_0000;
const MONSTER_INJURE: u32 = 0x0001_0000;
const MONSTER_DIE: u32 = 0x0002_0000;

fn enemy_relation(r: i32) -> bool {
    r == 2 || r == 3
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

impl Memory {
    /// What the memory reads when the creature's section is loaded (2.1):
    /// each count, 1 when absent.
    pub fn new(seen: Option<i32>, sounds: Option<i32>, hits: Option<i32>) -> Self {
        Memory {
            seen_capacity: seen.unwrap_or(1),
            sound_capacity: sounds.unwrap_or(1),
            hit_capacity: hits.unwrap_or(1),
            ..Default::default()
        }
    }

    /// Reinitialisation (2.1).
    pub fn reinit(&mut self) {
        self.enemy = EnemyChoice::default();
        self.danger.clear();
        self.items = ItemChoice::default();
        self.last_hitter = None;
    }

    /// An object destroyed while the creature is alive (3.5).
    pub fn forget(&mut self, id: u16) {
        self.enemy.candidates.retain(|&c| c != id);
        if self.enemy.enemy == Some(id) {
            self.enemy.enemy = None;
        }
        self.items.candidates.retain(|&c| c != id);
        if self.items.chosen == Some(id) {
            self.items.chosen = None;
        }
        self.danger.forget(id);
    }

    /// Whether the object is dangerous (5.1).
    fn dangerous(&self, w: &mut impl World, group: &GroupMemory, id: u16) -> Result<bool, String> {
        Ok(w.expedient(id)? || group.hits.iter().any(|r| r.record.object == Some(id)))
    }

    /// The candidate's score (5.2); lower is better.
    pub fn score(
        &self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        id: u16,
    ) -> Result<f32, String> {
        let d2 = distance_squared(c.position, w.position(id));
        if w.wounded(id) && w.accessible(id) {
            // The coordinator's assignment (score 0) is never made yet
            // (5.4, TODO(#1856)).
            return Ok(d2);
        }
        let hitter = self.last_hitter == Some(id);
        let mut b: f32 = match (hitter, w.player(id)) {
            (true, true) => 8500.0,
            (true, false) => 9500.0,
            _ => 10_000.0,
        };
        if group.seen_now(id, c.bit) {
            b -= 1000.0;
        }
        // TODO(#1420): scoring the player marks the creature for the
        // automatic save's suppression counter (AS 3).
        Ok(b + 0.01 * (w.victory(id)? + d2))
    }

    /// The candidate test (5.1).
    fn candidate(
        &self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        id: u16,
    ) -> Result<bool, String> {
        if !w.alive(id) || !w.seen_by_creatures(id) || id == c.id {
            return Ok(false);
        }
        if !enemy_relation(w.relation(id)?) || !w.valid_vertex(id) {
            return Ok(false);
        }
        // Item 4, the coordinator's assignment while in the combat set:
        // no assignment is made yet (TODO(#1856)).
        if c.human && !w.human(id) && !self.dangerous(w, group, id)? {
            let distance = distance_squared(c.position, w.position(id)).sqrt();
            if self.score(c, group, w, id)? >= c.ignore_threshold && distance >= c.ignore_distance {
                return Ok(false);
            }
        }
        w.enemy_callback(id)
    }

    /// Offers an enemy candidate (4): added once when the test passes.
    fn offer_enemy(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        id: u16,
    ) -> Result<bool, String> {
        if self.enemy.candidates.contains(&id) {
            return Ok(true);
        }
        if self.candidate(c, group, w, id)? {
            self.enemy.candidates.push(id);
            return Ok(true);
        }
        Ok(false)
    }

    /// Offers an object to the item choice (4, 7; S 8.3 step 2): added
    /// once, at the end, when the creature's item test takes it: a
    /// monster's takes an accessible dead living object (a body), a
    /// stalker's is [`World::stalker_item`]. The grenade danger of an
    /// offered explosive (6.2) is TODO(#1873).
    fn offer_item(&mut self, c: &Creature, w: &mut impl World, id: u16) -> Result<(), String> {
        if self.items.candidates.contains(&id) {
            return Ok(());
        }
        let taken = if c.monster {
            w.accessible(id) && w.living(id) && !w.alive(id)
        } else {
            w.stalker_item(id)?
        };
        if taken {
            self.items.candidates.push(id);
        }
        Ok(())
    }

    /// The item choice's update (7; S 8.3 step 3): the candidate of the
    /// smallest value, the first of equal ones, none without one; a
    /// monster's values are 0, a stalker's the squared distance (0.001
    /// below 10⁻⁷). Then the selection is dropped when it is not
    /// accessible (S 8.3: believed in the same update, while the creature
    /// is alive, as every update is).
    pub fn choose_item(&mut self, c: &Creature, w: &mut impl World) {
        let mut best: Option<(u16, f32)> = None;
        for &id in &self.items.candidates {
            let v = if c.monster {
                0.0
            } else {
                let d2 = distance_squared(c.position, w.position(id));
                if d2 < 1e-7 { 0.001 } else { d2 }
            };
            if best.is_none_or(|(_, b)| v < b) {
                best = Some((id, v));
            }
        }
        self.items.chosen = best.map(|(id, _)| id).filter(|&id| w.accessible(id));
    }

    /// The danger a record offers (6.2).
    fn offer_danger(&mut self, d: Danger) {
        let has_enemy = self.enemy.enemy.is_some();
        self.danger.add(d, has_enemy);
    }

    /// A hit reaching the memory (3.4): `hitter`, `amount`; the place of
    /// the hitter and the creature's own. Returns whether OC's script
    /// callback 16 `hit` is raised. The caller tests that the creature is a
    /// stalker that is alive and not being destroyed.
    #[allow(clippy::too_many_arguments)]
    pub fn hit(
        &mut self,
        c: &Creature,
        group: &mut GroupMemory,
        w: &mut impl World,
        hitter: Option<u16>,
        amount: f32,
        now: u32,
        hitter_place: Place,
        own_place: Place,
    ) -> Result<bool, String> {
        if hitter == Some(c.id) {
            return Ok(false);
        }
        if hitter.is_some() && amount.abs() >= 1e-7 {
            self.last_hitter = hitter;
        }
        if let Some(h) = hitter
            && w.living(h)
            && w.relation(h)? != 0
        {
            let bit = if c.monster { ALL_BITS } else { c.bit };
            group.enter_hit(
                h,
                amount,
                bit,
                self.hit_capacity,
                now,
                hitter_place,
                own_place,
            );
        }
        Ok(true)
    }

    /// The memory update (4) after the seen records' (step 1, V 5.2).
    pub fn update(
        &mut self,
        c: &Creature,
        group: &mut GroupMemory,
        w: &mut impl World,
        now: u32,
    ) -> Result<(), String> {
        group
            .sounds
            .retain(|r| r.record.object.is_none_or(|o| w.parent(o).is_none()));
        group.hits.retain(|r| {
            r.record
                .object
                .is_none_or(|o| !w.destroying(o) && w.parent(o).is_none())
        });
        let combat = c.combat && !c.monster;
        self.enemy.candidates.clear();
        self.items.candidates.clear();
        if c.vision {
            self.feed_seen(c, group, w)?;
        }
        self.feed_sounds(c, group, w, combat)?;
        self.feed_hits(c, group, w, combat)?;
        self.choose_enemy(c, group, w, now)?;
        // Step 8, the coordinator's redistribution, is TODO(#1856).
        self.choose_item(c, w);
        self.danger.update(now);
        Ok(())
    }

    fn takes(&self, c: &Creature, r: &Record) -> bool {
        r.enabled && (c.monster || r.squad & c.bit != 0)
    }

    fn feed_seen(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
    ) -> Result<(), String> {
        for r in &group.seen {
            let r = r.record;
            let Some(o) = r.object else { continue };
            if !self.takes(c, &r) {
                continue;
            }
            if w.living(o) && !w.alive(o) && w.killer(o).is_some() {
                self.offer_danger(Danger {
                    object: Some(o),
                    dependent: None,
                    position: w.position(o),
                    time: r.level_time,
                    danger_type: danger_type::ENTITY_CORPSE,
                    perceive_type: perceive_type::VISUAL,
                });
            }
            if w.living(o) && self.offer_enemy(c, group, w, o)? {
                continue;
            }
            if c.monster || !w.stalker(o) {
                self.offer_item(c, w, o)?;
            }
        }
        Ok(())
    }

    fn feed_sounds(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        combat: bool,
    ) -> Result<(), String> {
        use danger_type::*;
        for s in &group.sounds {
            let r = s.record;
            if !self.takes(c, &r) {
                continue;
            }
            let t = s.sound_type;
            let living = r.object.filter(|&o| w.living(o));
            let injured = t & MONSTER_INJURE != 0
                && match r.object {
                    Some(o) if w.player(o) => enemy_relation(w.relation(o)?),
                    _ => true,
                };
            let kind = if t & BULLET_HIT != 0 {
                Some(BULLET_RICOCHET)
            } else if t & WEAPON_SHOOT == WEAPON_SHOOT {
                Some(ATTACK_SOUND)
            } else if injured {
                Some(ENTITY_ATTACKED)
            } else if t & MONSTER_DIE != 0 {
                Some(ENTITY_DEATH)
            } else if let Some(o) = living
                && enemy_relation(w.relation(o)?)
            {
                Some(ENEMY_SOUND)
            } else {
                None
            };
            if let Some(kind) = kind {
                self.offer_danger(Danger {
                    object: living,
                    dependent: None,
                    position: r.object_place.position,
                    time: r.level_time,
                    danger_type: kind,
                    perceive_type: perceive_type::SOUND,
                });
            }
            if let Some(o) = r.object {
                self.offer_other(c, group, w, o, combat)?;
            }
        }
        Ok(())
    }

    fn feed_hits(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        combat: bool,
    ) -> Result<(), String> {
        for h in &group.hits {
            let r = h.record;
            let Some(o) = r.object else { continue };
            if !self.takes(c, &r) {
                continue;
            }
            if h.amount.abs() >= 1e-7 && o != c.id {
                self.offer_danger(Danger {
                    object: Some(o),
                    dependent: None,
                    position: w.position(o),
                    time: r.level_time,
                    danger_type: danger_type::ATTACKED,
                    perceive_type: perceive_type::HIT,
                });
            }
            self.offer_other(c, group, w, o, combat)?;
        }
        Ok(())
    }

    /// A sound or hit record's object (4): the enemy choice asked only with
    /// the combat flag on.
    fn offer_other(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        o: u16,
        combat: bool,
    ) -> Result<(), String> {
        if combat && w.living(o) && self.offer_enemy(c, group, w, o)? {
            return Ok(());
        }
        if c.monster || !w.stalker(o) {
            self.offer_item(c, w, o)?;
        }
        Ok(())
    }

    /// The enemy choice's update (5.3).
    pub fn choose_enemy(
        &mut self,
        c: &Creature,
        group: &GroupMemory,
        w: &mut impl World,
        now: u32,
    ) -> Result<(), String> {
        let all_wounded = self
            .enemy
            .candidates
            .iter()
            .all(|&id| w.stalker(id) && w.wounded(id));
        if !all_wounded {
            let kept: Vec<u16> = (self.enemy.candidates.iter().copied())
                .filter(|&id| !(w.stalker(id) && w.wounded(id)))
                .collect();
            self.enemy.candidates = kept;
        }
        let e = self.enemy.enemy;
        let e_wounded = e.is_some_and(|e| w.stalker(e) && w.wounded(e));
        let rechoose = match e {
            None => true,
            Some(e) => {
                !w.alive(e)
                    || (self.enemy.see_check && !group.seen_now(e, c.bit))
                    || (e_wounded && !all_wounded)
            }
        };
        if rechoose {
            let candidates = self.enemy.candidates.clone();
            let mut best: Option<(u16, f32)> = None;
            for id in candidates {
                let s = self.score(c, group, w, id)?;
                if best.is_none_or(|(_, b)| s < b) {
                    best = Some((id, s));
                }
            }
            let n = best.map(|(id, _)| id);
            let chosen = match (n, e) {
                (Some(n), Some(e)) if n != e => {
                    let recent = if w.player(n) {
                        self.enemy.last_change >= now
                    } else if w.player(e) {
                        self.enemy.last_change.wrapping_add(6000) >= now
                    } else {
                        self.enemy.last_change.wrapping_add(3000) >= now
                    };
                    let n_wounded = w.stalker(n) && w.wounded(n);
                    let take = !recent || !w.alive(e) || (!n_wounded && e_wounded);
                    if take {
                        self.enemy.last_change = now;
                        Some(n)
                    } else {
                        Some(e)
                    }
                }
                (Some(n), Some(_)) => Some(n),
                _ => {
                    self.enemy.last_change = now;
                    n
                }
            };
            // Step 5: a stalker told of a change clears two values of its
            // own, unestablished (CH-17, CH-18); S 8.4 names one: the best
            // weapon's mark "chosen".
            if chosen != e {
                self.enemy.changed = true;
            }
            self.enemy.enemy = chosen;
        }
        if let Some(e) = self.enemy.enemy {
            self.enemy.last_enemy_time = now;
            self.enemy.last_enemy = Some(e);
        }
        Ok(())
    }
}

/// The seen-allies sharing of a stalker without an enemy (5.5), at its
/// scheduled update: `ally` gives another stalker's enemy and chosen
/// danger. Returns the enemy to record as seen by this stalker as X 7.3's
/// `make_object_visible_somewhen` does, when one is found.
pub fn seen_allies(
    memory: &mut Memory,
    c: &Creature,
    group: &GroupMemory,
    w: &mut impl World,
    ally: impl Fn(u16) -> Option<(Option<u16>, Option<Danger>)>,
) -> Result<Option<u16>, String> {
    if memory.enemy.enemy.is_some() {
        return Ok(None);
    }
    for r in &group.seen {
        let Some(o) = r.record.object else { continue };
        if o == c.id || r.visible & c.bit == 0 {
            continue;
        }
        if !w.stalker(o) || !w.alive(o) || enemy_relation(w.relation(o)?) {
            continue;
        }
        let Some((enemy, danger)) = ally(o) else {
            continue;
        };
        if let Some(e) = enemy {
            return Ok(Some(e));
        }
        if memory.danger.chosen.is_none()
            && let Some(d) = danger
        {
            memory.danger.add(d, false);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
