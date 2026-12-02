// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script zones and smart zones (`ce_script_zone`, `ce_smart_zone`;
//! docs/behavior/script-api-script-and-smart-zones.md, cited by section):
//! the restrictor spawning's steps around the general one (2.1), a
//! script zone's contacts (5): its contact update after its binder's
//! update (4.2, 5.3), the contact test (5.4), its release notice and its
//! contact part's release routine (5.5).

use super::callbacks::ObjectEvent;
use super::{GameObject, GameObjects, Restrictor, SCRIPT_ZONE};
use crate::classes::OverrideFailure;
use crate::loader::Scripts;
use volya_engine_formats::model::transform_point;

/// The distance of two points.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The contact test's shape test (5.4): whether any shape of `shape` (in
/// level space) meets the sphere (`centre`, `radius`). A box's face planes
/// are positive outside it. TODO(#1701): a mirrored box.
pub fn in_contact(shape: &Restrictor, centre: [f32; 3], radius: f32) -> bool {
    (shape.spheres.iter()).any(|&(c, r)| distance(c, centre) < r + radius)
        || shape.boxes.iter().any(|planes| {
            planes
                .iter()
                .all(|(n, d)| n[0] * centre[0] + n[1] * centre[1] + n[2] * centre[2] + d <= radius)
        })
}

/// The sphere the contact test takes object `o` as (5.4): with a model,
/// its model's bounding sphere, centre mapped by its transform; without,
/// its collision shape's bounding sphere likewise; `None` with neither
/// (never in contact). TODO(#1703): the classes that answer otherwise
/// than by their model.
pub fn contact_sphere(o: &GameObject) -> Option<([f32; 3], f32)> {
    match (&o.visual, o.collision) {
        (Some(v), _) => Some((transform_point(&o.placement, v.centre), v.radius)),
        (None, Some((c, r))) => Some((transform_point(&o.placement, c), r)),
        (None, None) => None,
    }
}

/// Object `o`'s index sphere (object-visibility.md 2.2): a restrictor's
/// shape's bounding sphere, otherwise its model's bounding sphere, centre
/// mapped by its transform. TODO(#1703): a human character's added item
/// radius; the sphere of an object without a model.
fn index_sphere(o: &GameObject) -> Option<([f32; 3], f32)> {
    match (&o.restrictor, &o.visual) {
        (Some(r), _) => Some(r.bound),
        (None, Some(v)) => Some((transform_point(&o.placement, v.centre), v.radius)),
        (None, None) => None,
    }
}

/// Whether object `o`'s index entry has kind value 4 (5.2): while it is
/// enabled and has a collision shape. TODO(#1703): which objects the
/// engine gives a collision shape.
fn has_kind_4(o: &GameObject) -> bool {
    o.enabled && o.collision.is_some()
}

impl GameObjects {
    /// The contact candidates of script zone `zone` (5.2): the objects
    /// whose index entry has kind value 4 and whose index sphere's centre
    /// is nearer the zone's bounding-sphere centre than the two radii
    /// summed (the query's box, of half-size the zone's radius about that
    /// centre, keeps every such object). In id order: TODO(#1703), the
    /// query's order.
    fn contact_candidates(&self, zone: u16) -> Vec<u16> {
        let Some((c, r)) = self
            .get(zone)
            .and_then(|z| z.restrictor.as_ref())
            .map(|s| s.bound)
        else {
            return Vec::new();
        };
        (self.iter())
            .filter(|o| has_kind_4(o))
            .filter(|o| index_sphere(o).is_some_and(|(p, s)| distance(c, p) < r + s))
            .map(|o| o.id)
            .collect()
    }

    /// Whether object `id` is in contact with script zone `zone` (5.4).
    fn touches(&self, zone: u16, id: u16) -> bool {
        let shape = self.get(zone).and_then(|z| z.restrictor.as_ref());
        let sphere = self.get(id).and_then(contact_sphere);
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
        o.enabled = false;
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
    /// the list, raising `zone_exit` unless marked (5.5). The refusal list
    /// (steps 1, 3) stays empty: TODO(#1703), what adds to it.
    pub(super) fn contact_update(&mut self, zone: u16) -> Result<(), OverrideFailure> {
        let objects = self.game_objects()?;
        let candidates = objects.borrow().contact_candidates(zone);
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
