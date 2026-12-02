// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script zones and smart zones (`ce_script_zone`, `ce_smart_zone`;
//! docs/behavior/script-api-script-and-smart-zones.md, cited by section):
//! the restrictor spawning's steps around the general one (2.1), a
//! script zone's contacts (5): its candidates (5.2), its contact update
//! after its binder's update (4.2, 5.3), the contact test (5.4), its
//! release notice and its contact part's release routine (5.5).

use super::callbacks::ObjectEvent;
use super::spatial_index::Sphere;
use super::{GameObject, GameObjects, ObjectClass, Restrictor, SCRIPT_ZONE};
use crate::classes::OverrideFailure;
use crate::loader::Scripts;
use crate::object_factory::{class_id, id_text};
use volya_engine_formats::model::transform_point;
use volya_engine_formats::object::Kind;

/// The tolerance of an object's update each frame for its index sphere,
/// m (character-bodies.md 3.2).
pub const FRAME_TOLERANCE: f32 = 0.25;
/// The tolerance of an object's scheduled update for its index sphere, m
/// (character-bodies.md 3.2).
pub const SCHEDULED_TOLERANCE: f32 = 0.05;

/// The distance of two points.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The contact test's shape test (5.4): whether any shape of `shape` (in
/// level space) meets the sphere (`centre`, `radius`). Each box's face
/// planes are as the engine forms them: their directions point out of a
/// right-handed box and into a mirrored one.
pub fn in_contact(shape: &Restrictor, centre: [f32; 3], radius: f32) -> bool {
    (shape.spheres.iter()).any(|&(c, r)| distance(c, centre) < r + radius)
        || shape.boxes.iter().any(|planes| {
            planes
                .iter()
                .all(|(n, d)| n[0] * centre[0] + n[1] * centre[1] + n[2] * centre[2] + d <= radius)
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

/// The class ids of the mincer kinds (character-bodies.md 3.2).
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
    /// Object `o`'s own centre and radius (5.4), which are also its index
    /// sphere (5.2; object-visibility.md 2.2). `None` for an object of a
    /// kind answering by its model that has none, which isn't in the
    /// index: TODO(#1732), the spec believes reading the missing model
    /// ends the game, and for the human characters that is disputed. A
    /// ladder whose first shape isn't a box has none (character-bodies.md
    /// 3.2 believes it always is).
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
    /// without one leaves the index.
    pub(super) fn update_index_entry(&mut self, id: u16) {
        match self.get(id).and_then(|o| self.answered_sphere(o)) {
            Some(sphere) => self.index.update(id, sphere),
            None => self.index.remove(id),
        }
    }

    /// Object `id`'s index sphere as one of its common updates refreshes it
    /// (character-bodies.md 3.2), `tolerance` the update's
    /// ([`FRAME_TOLERANCE`], [`SCHEDULED_TOLERANCE`]): with no position
    /// recorded since its spawn, or its position moved from the recorded
    /// one by at least the tolerance on some axis, the position is recorded
    /// and the sphere refreshed; otherwise an object in the index has its
    /// sphere refreshed when its radius, or its centre on some axis,
    /// differs from the recorded one by at least the tolerance.
    pub(super) fn common_update(&mut self, id: u16, tolerance: f32) {
        let Some(o) = self.get(id) else {
            return;
        };
        let position = transform_point(&o.placement, [0.0; 3]);
        let apart = |a: [f32; 3], b: [f32; 3]| (0..3).any(|k| (a[k] - b[k]).abs() >= tolerance);
        let moved = o.index_position.is_none_or(|p| apart(p, position));
        if moved {
            if let Some(o) = self.get_mut(id) {
                o.index_position = Some(position);
            }
            self.update_index_entry(id);
            return;
        }
        let Some((c, r)) = self.index.sphere(id) else {
            return;
        };
        let stale = self
            .answered_sphere(o)
            .is_none_or(|(c2, r2)| (r2 - r).abs() >= tolerance || apart(c, c2));
        if stale {
            self.update_index_entry(id);
        }
    }

    /// Drops the entries of objects no longer listed, then gives every
    /// object, in id order, the index refresh of its update each frame
    /// ([`GameObjects::common_update`]): before each query (our choice of
    /// when, which objects get that update and in what order being
    /// unestablished).
    pub(super) fn refresh_index(&mut self) {
        let gone: Vec<u16> = (self.index.ids())
            .filter(|&id| self.get(id).is_none())
            .collect();
        for id in gone {
            self.index.remove(id);
        }
        let ids: Vec<u16> = self.iter().map(|o| o.id).collect();
        for id in ids {
            self.common_update(id, FRAME_TOLERANCE);
        }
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
        self.refresh_index();
        let kind_value_4 = |id: u16| self.get(id).is_some_and(|o| o.kind_value_4);
        (self.index.query(c, r, kind_value_4).into_iter())
            .filter(|&(_, (p, s))| distance(c, p) < r + s)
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
    use super::super::movement::{Creature, Sphere as Gathered, StalkerBodies};
    use super::super::{SpawnData, Visual};
    use super::*;
    use volya_engine_core::stalker_movement::{Aim, Walk};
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
    fn the_common_updates_refresh_the_sphere_by_their_tolerance() {
        let mut objects = GameObjects::new();
        objects.insert(with_model(object(1, b"O_PHYSIC", [0.0; 3]), 0.5));
        // Registered at its spawn: no position recorded for this yet.
        objects.update_index_entry(1);
        move_to(&mut objects, 1, [0.1, 0.0, 0.0]);
        objects.common_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.1, 1.0, 0.0], 0.5)));
        // Moved less than 0.25 m from the recorded position: kept.
        move_to(&mut objects, 1, [0.3, 0.0, 0.0]);
        objects.common_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.1, 1.0, 0.0], 0.5)));
        // The scheduled update's 0.05 m.
        objects.common_update(1, SCHEDULED_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.5)));
        // Not moved: the sphere itself compared with the recorded one.
        fn visual(o: &mut GameObjects) -> &mut Visual {
            o.get_mut(1).unwrap().visual.as_mut().unwrap()
        }
        visual(&mut objects).radius = 0.7;
        objects.common_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.5)));
        visual(&mut objects).radius = 0.75;
        objects.common_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.0, 0.0], 0.75)));
        visual(&mut objects).centre = [0.0, 1.25, 0.0];
        objects.common_update(1, FRAME_TOLERANCE);
        assert_eq!(objects.index.sphere(1), Some(([0.3, 1.25, 0.0], 0.75)));
    }

    #[derive(Default)]
    struct Recorded(Vec<Gathered>);

    impl StalkerBodies for Recorded {
        fn keep(&mut self, _: &[Creature], spheres: &[Gathered]) -> Result<(), String> {
            self.0 = spheres.to_vec();
            Ok(())
        }

        fn has_body(&self, _: u16) -> bool {
            false
        }

        fn walk(&mut self, _: u16, _: Walk, _: Option<&mut Aim>, _: f32) -> Option<[f32; 3]> {
            None
        }
    }

    #[test]
    fn the_walks_gather_the_marked_objects_as_the_index_recorded_them() {
        let mut objects = GameObjects::new();
        objects.insert(with_model(object(1, b"O_PHYSIC", [0.0; 3]), 0.5));
        let mut disabled = with_model(object(2, b"O_PHYSIC", [5.0, 0.0, 0.0]), 0.5);
        disabled.set_enabled(false);
        objects.insert(disabled);
        let mut attached = with_model(object(3, b"W_AK74", [0.0; 3]), 0.5);
        attached.parent = Some(1);
        objects.insert(attached);
        let mut ladder = object(4, b"O_CLMBL", [0.0, 0.0, 9.0]);
        ladder.ladder_radius = Some(2.0);
        objects.insert(ladder);
        // Without a sphere: not in the index.
        objects.insert(object(5, b"O_PHYSIC", [0.0; 3]));
        let mut bodies = Recorded::default();
        objects.stalker_movement_frame(0.02, &mut bodies).unwrap();
        let expected = |x: f32| {
            vec![
                Gathered {
                    id: 1,
                    centre: [x, 1.0, 0.0],
                    radius: 0.5,
                },
                Gathered {
                    id: 4,
                    centre: [0.0, 0.0, 9.0],
                    radius: 2.0,
                },
            ]
        };
        assert_eq!(bodies.0, expected(0.0));
        // Its update each frame keeps the recorded sphere within 0.25 m.
        move_to(&mut objects, 1, [0.2, 0.0, 0.0]);
        objects.stalker_movement_frame(0.02, &mut bodies).unwrap();
        assert_eq!(bodies.0, expected(0.0));
        move_to(&mut objects, 1, [0.25, 0.0, 0.0]);
        objects.stalker_movement_frame(0.02, &mut bodies).unwrap();
        assert_eq!(bodies.0, expected(0.25));
    }
}
