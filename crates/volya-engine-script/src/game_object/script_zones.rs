// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script zones and smart zones (`ce_script_zone`, `ce_smart_zone`;
//! docs/behavior/script-api-script-and-smart-zones.md, cited by section):
//! the restrictor spawning's steps around the general one (2.1), a
//! script zone's contacts (5): its candidates (5.2), its contact update
//! after its binder's update (4.2, 5.3), the contact test (5.4), its
//! release notice and its contact part's release routine (5.5).

use super::callbacks::ObjectEvent;
use super::movement::StalkerBodies;
use super::spatial_index::Sphere;
use super::{GameObject, GameObjects, ObjectClass, Restrictor, SCRIPT_ZONE};
use crate::classes::OverrideFailure;
use crate::loader::Scripts;
use crate::object_factory::{class_id, id_text};
use volya_engine_formats::model::transform_point;
use volya_engine_formats::object::Kind;

/// The place update's threshold in a client update, m
/// (object-visibility.md 2.3; character-bodies.md 3.2).
pub const FRAME_TOLERANCE: f32 = 0.25;
/// The place update's threshold in a scheduled update, m.
pub const SCHEDULED_TOLERANCE: f32 = 0.05;
/// The positions a place update keeps.
const RECORDED_POSITIONS: usize = 4;

/// Object `o`'s position: its transform's origin.
fn position(o: &GameObject) -> [f32; 3] {
    transform_point(&o.placement, [0.0; 3])
}

/// The distance of two points.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The contact test's shape test (5.4): whether any shape of `shape` (in
/// level space) meets the sphere (`centre`, `radius`). Each box's face
/// planes are as the engine forms them: their directions point out of a
/// right-handed box and into a mirrored one, and a face of a flat box
/// without a direction has a signed distance that is not a number. A face
/// ends the box's test only when the distance is greater than the radius,
/// an ordered comparison, so such a face is passed.
pub fn in_contact(shape: &Restrictor, centre: [f32; 3], radius: f32) -> bool {
    (shape.spheres.iter()).any(|&(c, r)| distance(c, centre) < r + radius)
        || shape.boxes.iter().any(|planes| {
            planes.iter().all(|(n, d)| {
                let distance = n[0] * centre[0] + n[1] * centre[1] + n[2] * centre[2] + d;
                distance.partial_cmp(&radius) != Some(std::cmp::Ordering::Greater)
            })
        })
}

/// The class ids of the 38 weapons that enlarge a human character's
/// radius (5.4).
const WEAPONS: [&[u8]; 38] = [
    b"W_WMAGAZ",
    b"W_WMAGGL",
    b"W_FN2000",
    b"W_AK74",
    b"W_LR300",
    b"W_HPSA",
    b"W_PM",
    b"W_FORT",
    b"W_BINOC",
    b"W_SHOTGN",
    b"W_SVD",
    b"W_SVU",
    b"W_RPG7",
    b"W_VAL",
    b"W_VINT",
    b"W_WALTHR",
    b"W_USP45",
    b"W_GROZA",
    b"W_KNIFE",
    b"W_BM16",
    b"W_RG6",
    b"WP_AK74",
    b"WP_BINOC",
    b"WP_BM16",
    b"WP_GROZA",
    b"WP_HPSA",
    b"WP_KNIFE",
    b"WP_LR300",
    b"WP_PM",
    b"WP_RG6",
    b"WP_RPG7",
    b"WP_SHOTG",
    b"WP_SVD",
    b"WP_SVU",
    b"WP_USP45",
    b"WP_VAL",
    b"WP_VINT",
    b"WP_WALTH",
];

/// What held item `item` adds to a human character's radius (5.4): its
/// model's radius when it is one of the 38 weapons, else 0.
pub fn weapon_radius(item: &GameObject) -> f32 {
    let weapon = WEAPONS.iter().any(|&t| class_id(t) == item.class_id);
    (item.visual.as_ref())
        .filter(|_| weapon)
        .map_or(0.0, |v| v.radius)
}

/// How an object answers its centre and radius (5.4; object-visibility.md
/// 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// Its model's bounding sphere, centre mapped by its transform.
    Model,
    /// A human character: the default centre; its model's radius plus its
    /// active weapon's.
    Human,
    /// A restrictor kind: its shape's bounding sphere, centre mapped.
    Shape,
    /// A hanging lamp: the default with a model, otherwise its position
    /// and radius 10⁻⁵.
    HangingLamp,
    /// The mincer kinds, the further anomaly kind: its position, with its
    /// shape's radius (character-bodies.md 3.2).
    Mincer,
    /// A ladder: its position, with its own radius (character-bodies.md
    /// 3.2).
    Ladder,
}

/// The class ids of the kinds that always ask for a client update but the
/// player (object-visibility.md 2.3): the grenades (script API Y 2's
/// grenade classes) and the bolt.
const ALWAYS_ASK: [&[u8]; 3] = [b"G_F1", b"G_RGD5", b"II_BOLT"];

/// The class ids of the mincer kinds, the further anomaly kind's client
/// class (character-bodies.md 3.2; 5.4).
const MINCERS: [&[u8]; 4] = [b"Z_MINCER", b"Z_GALANT", b"ZS_MINCE", b"ZS_GALAN"];

/// Object `o`'s kind of answer, by its class id's kind (sav.md 7.4). The
/// multiplayer observer never spawns in a single-player game.
fn answer(o: &GameObject) -> Answer {
    let text = id_text(o.class_id);
    let kind = std::str::from_utf8(&text)
        .ok()
        .and_then(|t| Kind::from_class_id(t.trim_end()).ok());
    match kind {
        _ if o.class == ObjectClass::Player => Answer::Human,
        _ if MINCERS.iter().any(|&t| class_id(t) == o.class_id) => Answer::Mincer,
        Some(Kind::Climbable) => Answer::Ladder,
        Some(Kind::Player | Kind::Stalker) => Answer::Human,
        Some(
            Kind::Zone
            | Kind::Anomaly
            | Kind::VisualAnomaly
            | Kind::TorridZone
            | Kind::LevelChanger
            | Kind::Restrictor
            | Kind::SmartZone
            | Kind::TeamBase,
        ) => Answer::Shape,
        Some(Kind::HangingLamp) => Answer::HangingLamp,
        _ if o.restrictor.is_some() => Answer::Shape,
        _ => Answer::Model,
    }
}

impl GameObjects {
    /// Whether object `o` is of a kind whose answers read its model with
    /// no test that it has one (5.2): every kind but the restrictor kinds,
    /// the further anomaly kind (the mincer kinds), ladders and hanging
    /// lamps (the human characters included).
    pub fn reads_model(o: &GameObject) -> bool {
        matches!(answer(o), Answer::Model | Answer::Human)
    }

    /// Object `o`'s own centre and radius (5.4), which are also its index
    /// sphere (5.2; object-visibility.md 2.2). `None` for an object of a
    /// kind answering by its model whose model the engine didn't load
    /// (our engine's gap: one with no model at all ends the game as it
    /// spawns, [`GameObject::model_less`]); such an object isn't in the
    /// index.
    /// A ladder whose first shape isn't a box has none (our choice:
    /// character-bodies.md 3.2 has its radius unestablished; every shipped
    /// ladder's only shape is a box).
    pub fn answered_sphere(&self, o: &GameObject) -> Option<Sphere> {
        let model =
            || (o.visual.as_ref()).map(|v| (transform_point(&o.placement, v.centre), v.radius));
        let position = transform_point(&o.placement, [0.0; 3]);
        match answer(o) {
            Answer::Model => model(),
            Answer::Human => model().map(|(c, r)| (c, r + self.held_weapon_radius(o.id))),
            Answer::Shape => match &o.restrictor {
                Some(r) => Some(r.bound),
                None => (o.collision).map(|(c, r)| (transform_point(&o.placement, c), r)),
            },
            Answer::HangingLamp => model().or(Some((position, 1e-5))),
            Answer::Mincer => {
                let shape = (o.restrictor.as_ref().map(|r| r.bound)).or(o.collision);
                shape.map(|(_, r)| (position, r))
            }
            Answer::Ladder => o.ladder_radius.map(|r| (position, r)),
        }
    }

    /// The model radius of the item in human character `id`'s active
    /// inventory slot when it is one of the 38 weapons (5.4), else 0.
    fn held_weapon_radius(&self, id: u16) -> f32 {
        let inventories = self.inventories.borrow();
        let item = inventories.owner(id).and_then(|owner| {
            let slot = owner.inventory.active_slot?;
            owner
                .inventory
                .slots
                .get(usize::from(slot))
                .copied()
                .flatten()
        });
        item.and_then(|item| self.get(item))
            .map_or(0.0, weapon_radius)
    }

    /// The sphere the contact test takes object `o` as (5.4): with a
    /// model, its own centre and radius; without, its collision shape's
    /// bounding sphere, centre mapped by its transform; `None` with
    /// neither (never in contact).
    pub fn contact_sphere(&self, o: &GameObject) -> Option<Sphere> {
        if o.visual.is_some() {
            self.answered_sphere(o)
        } else {
            (o.collision).map(|(c, r)| (transform_point(&o.placement, c), r))
        }
    }

    /// Places object `id` in the spatial index, or updates its place
    /// (object-visibility.md 2.3), with its answered sphere; an object
    /// without one, or attached to a parent (2.1), leaves the index.
    pub(super) fn update_index_entry(&mut self, id: u16) {
        let o = self.get(id).filter(|o| o.parent.is_none());
        match o.and_then(|o| self.answered_sphere(o)) {
            Some(sphere) => self.index.update(id, sphere),
            None => self.index.remove(id),
        }
    }

    /// Object `id` asks for a client update (object-visibility.md 2.3),
    /// served by the next walk.
    pub fn ask(&mut self, id: u16) {
        self.asks.push(id);
    }

    /// Object `id` is attached to `parent` (an item taken into an
    /// inventory or a hand): it leaves the spatial index
    /// (object-visibility.md 2.1; character-bodies.md 3.2) and asks for a
    /// client update (2.3).
    pub fn attach(&mut self, id: u16, parent: u16) {
        let Some(o) = self.get_mut(id) else {
            return;
        };
        o.parent = Some(parent);
        self.index.remove(id);
        self.ask(id);
    }

    /// Object `id` becomes independent of its parent: it is placed in the
    /// spatial index again, its sphere taken anew (object-visibility.md
    /// 2.1; character-bodies.md 3.2), and asks for a client update (2.3).
    pub fn detach(&mut self, id: u16) {
        let Some(o) = self.get_mut(id) else {
            return;
        };
        o.parent = None;
        self.update_index_entry(id);
        self.ask(id);
    }

    /// Object `id`'s place update (object-visibility.md 2.3; 5.2), in its
    /// client update (threshold [`FRAME_TOLERANCE`]) or its
    /// scheduled update ([`SCHEDULED_TOLERANCE`]) at the server
    /// time: with no position recorded, or its position at least the
    /// threshold from the last recorded on some axis, the position is
    /// recorded (up to 4 kept, each with the time) and the place updated;
    /// otherwise the last record takes the time, and an object in the
    /// index has its place updated when its radius answer, or its centre
    /// answer on some axis, is at least the threshold from its entry's.
    pub fn place_update(&mut self, id: u16, threshold: f32) {
        let time = self.server_time;
        let Some(o) = self.get_mut(id) else {
            return;
        };
        let p = position(o);
        let records = &mut o.recorded_positions;
        let far = |last: &[f32; 3]| (0..3).any(|k| (p[k] - last[k]).abs() >= threshold);
        if records.last().is_none_or(|(last, _)| far(last)) {
            if records.len() == RECORDED_POSITIONS {
                records.remove(0);
            }
            records.push((p, time));
            self.update_index_entry(id);
            return;
        }
        if let Some(last) = records.last_mut() {
            last.1 = time;
        }
        let entry = self.index.sphere(id);
        let answered = self.get(id).and_then(|o| self.answered_sphere(o));
        if let (Some((ec, er)), Some((c, r))) = (entry, answered)
            && ((r - er).abs() >= threshold || (0..3).any(|k| (c[k] - ec[k]).abs() >= threshold))
        {
            self.update_index_entry(id);
        }
    }

    /// Object `id`'s sphere in the spatial index, when it is placed.
    pub fn index_sphere(&self, id: u16) -> Option<Sphere> {
        self.index.sphere(id)
    }

    /// The object list's walk of a frame at engine time `now` ms
    /// (object-visibility.md 2.3; character-bodies.md 3.2): the stalkers'
    /// bodies kept ([`StalkerBodies::keep`]), then a client update for
    /// each object that asked since the previous walk, in the order they
    /// asked, each once, an object's parent first. An object's client
    /// update is its place update, then its own ask (below), then, for a
    /// living stalker, its walking step ([`GameObjects::stalker_step`])
    /// with the frame time since its previous client update (whole ms ×
    /// 0.001 s). Asks made during the walk are served by the next one.
    ///
    /// An object asks in its own client update when its parent is the
    /// player (the level's current view entity), when its kind always asks
    /// (the player, grenades, bolts), or when its position is less than
    /// 30 m from the camera ([`GameObjects::camera`]). Which states of
    /// anomalous zones and vehicles ask is unestablished: none here.
    /// TODO(#1784): the asks of drawn objects, of processing switches and
    /// of the launchers' rockets.
    ///
    /// A creature's first frame time after its spawn is unestablished
    /// (character-bodies.md 3.2): its first client update only records
    /// the time here (our choice). An error is fatal.
    pub fn client_updates(
        &mut self,
        now: u32,
        bodies: &mut dyn StalkerBodies,
    ) -> Result<(), String> {
        for id in self.client_update_order(bodies)? {
            self.client_update(id, now, bodies)?;
        }
        Ok(())
    }

    /// The walk's start ([`GameObjects::client_updates`]): the stalkers'
    /// bodies kept, then the objects that asked, in their order.
    pub(crate) fn client_update_order(
        &mut self,
        bodies: &mut dyn StalkerBodies,
    ) -> Result<Vec<u16>, String> {
        self.keep_bodies(bodies)?;
        let asked = std::mem::take(&mut self.asks);
        let mut order: Vec<u16> = Vec::new();
        let mut done = std::collections::BTreeSet::new();
        for id in asked {
            // Its parents not yet updated, nearest first.
            let mut chain = Vec::new();
            let mut next = Some(id);
            while let Some(k) = next.filter(|k| self.get(*k).is_some() && done.insert(*k)) {
                chain.push(k);
                next = self.get(k).and_then(|o| o.parent);
            }
            order.extend(chain.into_iter().rev());
        }
        Ok(order)
    }

    /// Object `id`'s client update in the walk
    /// ([`GameObjects::client_updates`]), after its item handler's when
    /// it is a stalker (the caller's, stalker-weapons.md 2.1).
    pub(crate) fn client_update(
        &mut self,
        id: u16,
        now: u32,
        bodies: &mut dyn StalkerBodies,
    ) -> Result<(), String> {
        // An earlier object's update may have destroyed it.
        if self.get(id).is_none() {
            return Ok(());
        }
        self.place_update(id, FRAME_TOLERANCE);
        if self.asks_itself(id) {
            self.ask(id);
        }
        let Some(o) = self.get_mut(id) else {
            return Ok(());
        };
        let previous = o.client_updated_at.replace(now);
        if let Some(previous) = previous {
            let dt = now.wrapping_sub(previous) as f32 * 0.001;
            self.stalker_step(id, dt, bodies)?;
        }
        Ok(())
    }

    /// Whether object `id` asks for a client update in its own client
    /// update (object-visibility.md 2.3; [`GameObjects::client_updates`]).
    fn asks_itself(&self, id: u16) -> bool {
        let Some(o) = self.get(id) else {
            return false;
        };
        let held_by_player =
            (o.parent.and_then(|p| self.get(p))).is_some_and(|p| p.class == ObjectClass::Player);
        let always =
            o.class == ObjectClass::Player || ALWAYS_ASK.iter().any(|&t| class_id(t) == o.class_id);
        let p = position(o);
        let d = [0, 1, 2].map(|k| p[k] - self.camera[k]);
        held_by_player || always || d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 900.0
    }

    /// The contact candidates of script zone `zone` (5.2): one query of
    /// the spatial index for the entries of kind value 4 whose sphere's
    /// box meets the box of half-size the zone's bounding-sphere radius
    /// about its centre, in the query's order (5.2.2); of these, those
    /// whose sphere's centre is nearer that centre than the two radii
    /// summed.
    fn contact_candidates(&mut self, zone: u16) -> Vec<u16> {
        let Some((c, r)) = self
            .get(zone)
            .and_then(|z| z.restrictor.as_ref())
            .map(|s| s.bound)
        else {
            return Vec::new();
        };
        let kind_value_4 = |id: u16| self.get(id).is_some_and(|o| o.kind_value_4);
        (self.index.query(c, r, kind_value_4).into_iter())
            .filter(|&(_, (p, s))| distance(c, p) < r + s)
            .map(|(id, _)| id)
            .collect()
    }

    /// A carried device's range test search at `q` with the radius `rho`
    /// (sound-detector.md 4.2 step 1): the objects enabled with a collision
    /// shape (the spatial index's entries of kind value 4) and not marked
    /// for destruction whose sphere satisfies the range test's f32
    /// inequality, gathered first by the box `q` ± `rho` (believed to
    /// remove none that passes), in the index's order.
    pub fn found_in_range(&self, q: [f32; 3], rho: f32) -> Vec<u16> {
        let keep = |id: u16| {
            self.get(id)
                .is_some_and(|o| o.kind_value_4 && !o.destroying)
        };
        (self.index.query(q, rho, keep).into_iter())
            .filter(|&(_, (c, r))| volya_engine_core::detector::in_range(q, c, r, rho))
            .map(|(id, _)| id)
            .collect()
    }

    /// Whether object `id` is in contact with script zone `zone` (5.4).
    fn touches(&self, zone: u16, id: u16) -> bool {
        let shape = self.get(zone).and_then(|z| z.restrictor.as_ref());
        let sphere = self.get(id).and_then(|o| self.contact_sphere(o));
        match (shape, sphere) {
            (Some(shape), Some((c, r))) => in_contact(shape, c, r),
            _ => false,
        }
    }

    /// Whether object `id` is marked for destruction (an object no longer
    /// listed counts as marked).
    fn marked(&self, id: u16) -> bool {
        self.get(id).is_none_or(|o| o.destroying)
    }

    fn contact_list(&mut self, zone: u16) -> Option<&mut Vec<u16>> {
        self.get_mut(zone)?.contacts.as_mut()
    }

    /// The restrictor spawning's steps after a successful general
    /// spawning of zone `id` (2.1 steps 7, 8): it is made disabled and
    /// invisible, then, if the level graph is loaded, registered by its
    /// name (character-paths.md 2.1: a restrictor of type 3 isn't).
    pub(super) fn restrictor_spawned(&mut self, id: u16) {
        let Some(o) = self.get_mut(id) else {
            return;
        };
        o.set_enabled(false);
        o.visible = false;
        let name = o.name.clone().unwrap_or_default();
        let restrictor = o.restrictor.clone();
        if self.level_graph.is_some()
            && let Some(r) = restrictor
        {
            (self.restrictors).register(id, name, r.restrictor_type, r.shape);
        }
    }

    /// Whether the spawning `token` spawns from a simulation object of
    /// the space-restrictor kind (2.1 step 2): the spawn data has one and
    /// the engine gives the object a restrictor ([`super::EngineState`]).
    pub(super) fn spawns_restrictor(&self, token: u32) -> bool {
        self.pending.get(&token).is_some_and(|(data, _)| {
            data.server.is_some()
                && (self.prepared.get(&data.id)).is_some_and(|s| s.restrictor.is_some())
        })
    }
}

impl Scripts {
    /// Script zone `zone`'s contact update (5.3), after its binder's
    /// update (4.2): each candidate not marked for destruction, in
    /// contact and not yet listed is appended to the contact list and
    /// raises `zone_enter`; then each listed object marked for
    /// destruction, no longer in contact or no longer a candidate leaves
    /// the list, raising `zone_exit` unless marked (5.5). Nothing adds to
    /// a script zone's refusal list, so its steps (1, 3) have no effect.
    pub(super) fn contact_update(&mut self, zone: u16) -> Result<(), OverrideFailure> {
        let objects = self.game_objects()?;
        let candidates = objects.borrow_mut().contact_candidates(zone);
        for &id in &candidates {
            let new = {
                let o = objects.borrow();
                !o.marked(id)
                    && o.touches(zone, id)
                    && (o.get(zone).and_then(|z| z.contacts.as_ref()))
                        .is_some_and(|list| !list.contains(&id))
            };
            if !new {
                continue;
            }
            match objects.borrow_mut().contact_list(zone) {
                Some(list) => list.push(id),
                None => return Ok(()),
            }
            self.raise(zone, &ObjectEvent::ZoneEnter { object: Some(id) })?;
        }
        let listed = (objects.borrow().get(zone))
            .and_then(|z| z.contacts.clone())
            .unwrap_or_default();
        for id in listed {
            let (lost, marked) = {
                let o = objects.borrow();
                let marked = o.marked(id);
                (
                    marked || !o.touches(zone, id) || !candidates.contains(&id),
                    marked,
                )
            };
            if !lost {
                continue;
            }
            if let Some(list) = objects.borrow_mut().contact_list(zone) {
                list.retain(|&k| k != id);
            }
            if !marked {
                self.raise(zone, &ObjectEvent::ZoneExit { object: Some(id) })?;
            }
        }
        Ok(())
    }

    /// Script zone `zone`'s release notice for `released` (5.5), in place
    /// of the general one (its binder never gets `net_Relcase`): when
    /// `released` is in its contact list, `zone_exit` with it, the list
    /// left unchanged.
    pub(super) fn zone_release_notice(
        &mut self,
        zone: u16,
        released: u16,
    ) -> Result<(), OverrideFailure> {
        let listed = (self.game_objects()?.borrow().get(zone))
            .and_then(|z| z.contacts.as_ref())
            .is_some_and(|list| list.contains(&released));
        if listed {
            let event = ObjectEvent::ZoneExit {
                object: Some(released),
            };
            self.raise(zone, &event)?;
        }
        Ok(())
    }

    /// The script zones' contact parts' release routine for `released`
    /// (5.5): it leaves every contact list, its lost contact raising
    /// nothing (it is queued, so marked for destruction).
    pub(super) fn contact_release(&mut self, released: u16) -> Result<(), OverrideFailure> {
        let objects = self.game_objects()?;
        let mut o = objects.borrow_mut();
        let zones: Vec<u16> = (o.iter())
            .filter(|z| z.class.is(SCRIPT_ZONE))
            .map(|z| z.id)
            .collect();
        for zone in zones {
            if let Some(list) = o.contact_list(zone) {
                list.retain(|&k| k != released);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::movement::{Creature, Sphere as Gathered};
    use super::super::{SpawnData, Visual};
    use super::*;
    use volya_engine_core::stalker_movement::{Aim, MovementConfig, MovementSpeeds, Walk};
    use volya_engine_formats::model::transform;

    fn object(id: u16, id_text: &[u8], at: [f32; 3]) -> GameObject {
        let class = class_id(id_text);
        let data = SpawnData {
            id,
            name: Vec::new(),
            section: b"section".to_vec(),
            class_id: class,
            story_id: -1,
            custom_data: Vec::new(),
            parent: None,
            placement: transform(at, [0.0; 3]),
            level_vertex: 0,
            game_vertex: 0,
            health: None,
            server: None,
        };
        GameObject::new(ObjectClass::Unnamed(class), &data, 0)
    }

    fn with_model(mut o: GameObject, radius: f32) -> GameObject {
        o.visual = Some(Visual {
            centre: [0.0, 1.0, 0.0],
            radius,
            ..Visual::default()
        });
        o
    }

    fn move_to(objects: &mut GameObjects, id: u16, at: [f32; 3]) {
        objects.get_mut(id).unwrap().placement = transform(at, [0.0; 3]);
    }

    #[test]
    fn the_collidable_mark() {
        // character-bodies.md 3.2: marked when made; disabling clears it;
        // enabling sets it only with a collision form.
        let mut o = object(1, b"O_PHYSIC", [0.0; 3]);
        assert!(o.collidable);
        o.set_enabled(true);
        assert!(o.collidable, "kept without a collision form");
        o.set_enabled(false);
        assert!(!o.collidable);
        o.set_enabled(true);
        assert!(!o.collidable, "enabled without a collision form");
        o.collision = Some(([0.0; 3], 0.5));
        o.set_enabled(true);
        assert!(o.collidable);
    }

    #[test]
    fn the_range_search_takes_enabled_objects_with_a_shape_by_their_sphere() {
        // sound-detector.md 4.2 step 1.
        let mut objects = GameObjects::new();
        for (id, x) in [(1, 10.0), (2, 11.4), (3, 11.6), (4, 5.0), (5, 6.0)] {
            let mut o = with_model(object(id, b"O_PHYSIC", [x, -1.0, 0.0]), 0.5);
            o.collision = Some(([0.0; 3], 0.5));
            objects.insert(o);
            objects.get_mut(id).unwrap().set_enabled(true);
            objects.update_index_entry(id);
        }
        // Disabled, or marked for destruction: not found.
        objects.get_mut(4).unwrap().set_enabled(false);
        objects.get_mut(5).unwrap().destroying = true;
        // 11.4 − 0.5 < 11 < 11.6 − 0.5.
        assert_eq!(objects.found_in_range([0.0; 3], 11.0), [1, 2]);
    }

    #[test]
    fn the_mincers_and_ladders_spheres() {
        let objects = GameObjects::new();
        // A mincer kind: its position, its collision form's radius.
        let mut mincer = object(1, b"Z_MINCER", [0.0, 0.0, 5.0]);
        mincer.collision = Some(([1.0, 0.0, 0.0], 2.0));
        assert_eq!(
            objects.answered_sphere(&mincer),
            Some(([0.0, 0.0, 5.0], 2.0))
        );
        let mut galantine = object(2, b"ZS_GALAN", [0.0, 0.0, 5.0]);
        galantine.restrictor = Some(Restrictor {
            bound: ([1.0, 0.0, 5.0], 3.0),
            ..Restrictor::default()
        });
        assert_eq!(
            objects.answered_sphere(&galantine),
            Some(([0.0, 0.0, 5.0], 3.0))
        );
        // Another anomaly kind: its shape's sphere, placed.
        let mut radiation = object(3, b"Z_RADIO", [0.0, 0.0, 5.0]);
        radiation.collision = Some(([1.0, 0.0, 0.0], 2.0));
        assert_eq!(
            objects.answered_sphere(&radiation),
            Some(([1.0, 0.0, 5.0], 2.0))
        );
        // A ladder: its position, its own radius.
        let mut ladder = with_model(object(4, b"O_CLMBL", [1.0, 2.0, 3.0]), 9.0);
        assert_eq!(objects.answered_sphere(&ladder), None);
        ladder.ladder_radius = Some(3.5);
        assert_eq!(
            objects.answered_sphere(&ladder),
            Some(([1.0, 2.0, 3.0], 3.5))
        );
    }

    #[test]
    fn the_place_updates_refresh_the_sphere_by_their_tolerance() {
        let mut objects = GameObjects::new();
        objects.insert(with_model(object(1, b"O_PHYSIC", [0.0; 3]), 0.5));
        // Registered at its spawn: no position recorded for this yet.
        objects.update_index_entry(1);
        move_to(&mut objects, 1, [0.1, 0.0, 0.0]);
        objects.place_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.1, 1.0, 0.0], 0.5)));
        // Moved less than 0.25 m from the recorded position: kept.
        move_to(&mut objects, 1, [0.3, 0.0, 0.0]);
        objects.place_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.1, 1.0, 0.0], 0.5)));
        // The scheduled update's 0.05 m.
        objects.place_update(1, SCHEDULED_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.5)));
        // Not moved: the sphere itself compared with the recorded one.
        fn visual(o: &mut GameObjects) -> &mut Visual {
            o.get_mut(1).unwrap().visual.as_mut().unwrap()
        }
        visual(&mut objects).radius = 0.7;
        objects.place_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.5)));
        visual(&mut objects).radius = 0.75;
        objects.place_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.75)));
        visual(&mut objects).centre = [0.0, 1.25, 0.0];
        objects.place_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.25, 0.0], 0.75)));
    }

    /// Stalkers' bodies that record the spheres each walk was given.
    #[derive(Default)]
    struct Recorded(Vec<(u16, Vec<Gathered>)>);

    impl StalkerBodies for Recorded {
        fn keep(&mut self, _: &[Creature]) -> Result<(), String> {
            Ok(())
        }

        fn has_body(&self, _: u16) -> bool {
            false
        }

        fn walk(
            &mut self,
            id: u16,
            _: Walk,
            _: Option<&mut Aim>,
            _: f32,
            spheres: &[Gathered],
        ) -> Option<[f32; 3]> {
            self.0.push((id, spheres.to_vec()));
            None
        }
    }

    /// A walking stalker at `at`, its model's radius 0.5.
    fn stalker(id: u16, at: [f32; 3]) -> GameObject {
        let data = SpawnData {
            id,
            name: Vec::new(),
            section: b"stalker".to_vec(),
            class_id: class_id(b"AI_STL_S"),
            story_id: -1,
            custom_data: Vec::new(),
            parent: None,
            placement: transform(at, [0.0; 3]),
            level_vertex: 0,
            game_vertex: 0,
            health: None,
            server: None,
        };
        let o = GameObject::new(ObjectClass::Named("CAI_Stalker"), &data, 0);
        let mut o = with_model(o, 0.5);
        let speeds = MovementSpeeds([1.0; 19]);
        o.movement.stalker.as_mut().unwrap().config =
            Some(std::rc::Rc::new(MovementConfig::new(speeds, None, None)));
        o
    }

    fn gathered(id: u16, centre: [f32; 3], radius: f32) -> Gathered {
        Gathered { id, centre, radius }
    }

    #[test]
    fn the_walks_gather_the_marked_objects_in_the_index() {
        let mut objects = GameObjects::new();
        objects.insert(stalker(1, [0.0, 0.0, 20.0]));
        let mut disabled = with_model(object(2, b"O_PHYSIC", [5.0, 0.0, 0.0]), 0.5);
        disabled.set_enabled(false);
        objects.insert(disabled);
        let mut ladder = object(4, b"O_CLMBL", [0.0, 0.0, 9.0]);
        ladder.ladder_radius = Some(2.0);
        objects.insert(ladder);
        // Without a sphere: not in the index.
        objects.insert(object(5, b"O_PHYSIC", [0.0; 3]));
        // Marked for destruction, it stays in the index until destroyed.
        let mut marked = with_model(object(6, b"O_PHYSIC", [0.0; 3]), 0.5);
        marked.destroying = true;
        objects.insert(marked);
        let mut bodies = Recorded::default();
        // The stalker's first client update records the time only.
        objects.client_updates(0, &mut bodies).unwrap();
        assert!(bodies.0.is_empty());
        objects.client_updates(20, &mut bodies).unwrap();
        let expected = vec![
            gathered(1, [0.0, 1.0, 20.0], 0.5),
            gathered(4, [0.0, 0.0, 9.0], 2.0),
            gathered(6, [0.0, 1.0, 0.0], 0.5),
        ];
        assert_eq!(bodies.0, [(1, expected)]);
    }

    #[test]
    fn attached_objects_leave_the_index_until_they_are_independent() {
        let mut objects = GameObjects::new();
        objects.insert(with_model(object(1, b"O_PHYSIC", [0.0; 3]), 0.5));
        objects.insert(with_model(object(3, b"W_AK74", [4.0, 0.0, 0.0]), 0.25));
        objects.update_index_entry(1);
        objects.update_index_entry(3);
        assert!(objects.index_sphere(3).is_some());
        objects.attach(3, 1);
        assert_eq!(objects.index_sphere(3), None);
        // No place update puts it back while it is attached.
        move_to(&mut objects, 3, [8.0, 0.0, 0.0]);
        objects.place_update(3, SCHEDULED_TOLERANCE);
        assert_eq!(objects.index_sphere(3), None);
        // Independent again: placed anew, its sphere taken now.
        move_to(&mut objects, 3, [9.0, 0.0, 0.0]);
        objects.detach(3);
        assert_eq!(objects.index_sphere(3), Some(([9.0, 1.0, 0.0], 0.25)));
        assert_eq!(objects.get(3).unwrap().parent, None);
    }

    /// The objects given a client update in the walk at `now`, by
    /// increasing id: those whose last recorded position took that time.
    fn walked(objects: &mut GameObjects, now: u32) -> Vec<u16> {
        objects.server_time = now;
        let mut bodies = Recorded::default();
        objects.client_updates(now, &mut bodies).unwrap();
        (objects.iter())
            .filter(|o| o.recorded_positions.last().is_some_and(|r| r.1 == now))
            .map(|o| o.id)
            .collect()
    }

    #[test]
    fn only_the_objects_that_asked_get_a_client_update() {
        let mut objects = GameObjects::new();
        let mut player = with_model(object(0, b"O_ACTOR", [100.0, 0.0, 0.0]), 0.5);
        player.class = ObjectClass::Player;
        objects.insert(player);
        // Less than 30 m from the camera, 30 m from it, a bolt and an item
        // the player holds, both far.
        objects.insert(with_model(object(1, b"O_PHYSIC", [29.9, 0.0, 0.0]), 0.5));
        objects.insert(with_model(object(2, b"O_PHYSIC", [30.0, 0.0, 0.0]), 0.5));
        objects.insert(with_model(object(3, b"II_BOLT", [50.0, 0.0, 0.0]), 0.1));
        objects.insert(with_model(object(4, b"W_AK74", [60.0, 0.0, 0.0]), 0.1));
        objects.attach(4, 0);
        // Every object asked as it was made.
        assert_eq!(walked(&mut objects, 10), [0, 1, 2, 3, 4]);
        assert_eq!(walked(&mut objects, 20), [0, 1, 3, 4]);
        // An ask made before the walk (a scheduled update's) is served by
        // it.
        objects.ask(2);
        assert_eq!(walked(&mut objects, 30), [0, 1, 2, 3, 4]);
        // Asks made during a walk wait for the next.
        assert_eq!(walked(&mut objects, 40), [0, 1, 3, 4]);
    }

    #[test]
    fn a_walk_sees_the_spheres_recorded_so_far() {
        let mut objects = GameObjects::new();
        // The camera far away: only the asks below.
        objects.camera = [1000.0, 0.0, 0.0];
        objects.insert(with_model(object(1, b"O_PHYSIC", [0.0, 0.0, 5.0]), 0.5));
        objects.insert(stalker(2, [0.0; 3]));
        objects.insert(with_model(object(3, b"O_PHYSIC", [0.0, 0.0, 9.0]), 0.5));
        let mut bodies = Recorded::default();
        objects.client_updates(0, &mut bodies).unwrap();
        // Each moved by 1 m; the walk serves 3, the stalker, then 1.
        for (id, z) in [(1, 6.0), (2, 1.0), (3, 10.0)] {
            move_to(&mut objects, id, [0.0, 0.0, z]);
        }
        for id in [3, 2, 1] {
            objects.ask(id);
        }
        objects.client_updates(20, &mut bodies).unwrap();
        // The stalker's own sphere is refreshed before its walk, as is the
        // object before it in the walk; the one after it not yet.
        let expected = vec![
            gathered(1, [0.0, 1.0, 5.0], 0.5),
            gathered(2, [0.0, 1.0, 1.0], 0.5),
            gathered(3, [0.0, 1.0, 10.0], 0.5),
        ];
        assert_eq!(bodies.0, [(2, expected)]);
        assert_eq!(objects.index_sphere(1), Some(([0.0, 1.0, 6.0], 0.5)));
    }

    #[test]
    fn a_creature_walks_with_the_time_since_its_previous_client_update() {
        let mut objects = GameObjects::new();
        objects.camera = [1000.0, 0.0, 0.0];
        objects.insert(stalker(1, [0.0; 3]));
        objects.insert(with_model(object(2, b"O_PHYSIC", [0.0, 0.0, 5.0]), 0.5));
        let mut bodies = Recorded::default();
        objects.client_updates(0, &mut bodies).unwrap();
        // Far from the camera and not asking: no walk.
        objects.client_updates(20, &mut bodies).unwrap();
        assert!(bodies.0.is_empty());
        // Its item asks as it is attached: the parent's client update
        // comes first, and the stalker walks.
        objects.attach(2, 1);
        objects.client_updates(100, &mut bodies).unwrap();
        assert_eq!(bodies.0.len(), 1);
        assert_eq!(objects.get(1).unwrap().client_updated_at, Some(100));
    }
}
