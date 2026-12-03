// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A PDA's contacts (docs/behavior/sound-notifications.md, "S23", cited by
//! section): its contact radius (3.1), on and off (3.2), the scheduled
//! update that runs the range test with the contact test (3.3, 3.4), the
//! new and gone reports to its parent (4.1, 4.2), and the living-contact
//! list rebuilt after each range test and when it leaves the level (the
//! review gap; pda-contacts.md 4.2).
//!
//! The level's objects are a [`ContactWorld`]; the reports go to the
//! caller, which notifies the HUD and the PDA window (4.1).

use std::io;

use crate::config::{Config, value};
use crate::detector::{ListSound, sound_list};
use crate::zones;

/// A PDA's class id (3.1).
pub const CLASS_ID: &str = "D_PDA";

/// The original owner a PDA is created with (3.2).
pub const NO_OWNER: u16 = 0xFFFF;

/// Whether an item of `class_id` is a PDA (3.1).
pub fn is_pda(class_id: &str) -> bool {
    class_id == CLASS_ID
}

/// The contact radius *ρ* of a PDA of section `section` (3.1): `radius`, a
/// required float (reading a missing key is fatal, ltx-config.md).
pub fn contact_radius(system: &Config, section: &str) -> io::Result<f32> {
    let radius = system
        .read(section, "radius")
        .map_err(|e| io::Error::new(e.kind(), format!("[{section}]: {e}")))?;
    Ok(value::float(radius))
}

/// The new-contact sound list (2.2): the sound list (S21 2.2) of the key
/// prefix `snd_new_contact` in `[maingame_ui]`. An empty list is an
/// assertion failure, and a missing section fatal (ltx-config.md).
pub fn new_contact_list(system: &Config) -> io::Result<Vec<ListSound>> {
    let section = system
        .section("maingame_ui")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no section [maingame_ui]"))?;
    sound_list(section, "snd_new_contact")
}

/// A report of the range test to the PDA's parent (4.1, 4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// A new contact, `alive` whether its health was > 0 as it was
    /// reported (4.1 step 1).
    New {
        contact: u16,
        alive: bool,
    },
    Gone(u16),
}

/// The level's objects as a PDA's scheduled update sees them.
pub trait ContactWorld {
    /// The level's controlled object (3.3).
    fn controlled(&self) -> Option<u16>;
    /// Object `id`'s position (row 3 of its matrix).
    fn position(&self, id: u16) -> Option<[f32; 3]>;
    /// Object `id`'s health when it is a living object, `None` otherwise.
    fn health(&self, id: u16) -> Option<f32>;
    /// The range test's search (S21 4.2 step 1): the objects found at `q`
    /// with the radius `rho`, in the order found.
    fn found(&self, q: [f32; 3], rho: f32) -> Vec<u16>;
    /// The contact test (3.4) of object `id` for the PDA `pda`.
    fn passes(&self, id: u16, pda: u16) -> bool;
}

/// One PDA's state (3).
#[derive(Clone, Debug, PartialEq)]
pub struct Pda {
    /// Its object id.
    pub id: u16,
    /// *ρ* (m).
    pub radius: f32,
    pub original_owner: u16,
    pub on: bool,
    pub parent: Option<u16>,
    /// Its position: its parent's at its latest scheduled update.
    pub position: [f32; 3],
    /// The contact list (3.4), in order.
    pub contacts: Vec<u16>,
    /// The living-contact list: the contacts with health > 0, in the
    /// contact list's order (review gap).
    pub living: Vec<u16>,
    /// The next scheduled update's clock; `None` before the first, which
    /// is due at once.
    due: Option<u32>,
}

impl Pda {
    /// A PDA as it is created (3.2): off, with the original owner 0xFFFF.
    pub fn new(id: u16, radius: f32) -> Self {
        Self {
            id,
            radius,
            original_owner: NO_OWNER,
            on: false,
            parent: None,
            position: [0.0; 3],
            contacts: Vec::new(),
            living: Vec::new(),
            due: None,
        }
    }

    /// It comes into the level (3.2): its original owner becomes its
    /// simulation object's.
    pub fn came_into_level(&mut self, original_owner: u16) {
        self.original_owner = original_owner;
    }

    /// It gets the parent `parent` (3.2): switched on when that is its
    /// original owner, left as it is otherwise.
    pub fn set_parent(&mut self, parent: u16) {
        self.parent = Some(parent);
        if parent == self.original_owner {
            self.on = true;
        }
    }

    /// It loses its parent (3.2): switched off, its contact list kept.
    pub fn lose_parent(&mut self) {
        self.parent = None;
        self.on = false;
    }

    /// It leaves the level (3.2): switched off, its contact list emptied
    /// and the living-contact list rebuilt from it (review gap).
    pub fn leave_level(&mut self, world: &dyn ContactWorld) {
        self.on = false;
        self.contacts.clear();
        self.rebuild_living(world);
    }

    fn rebuild_living(&mut self, world: &dyn ContactWorld) {
        self.living.clear();
        let alive = |id: u16| world.health(id).is_some_and(|h| h > 0.0);
        self.living
            .extend(self.contacts.iter().copied().filter(|&id| alive(id)));
    }

    /// The range test at its position (3.4; S21 4.2): the objects found
    /// that pass the contact test and are not yet contacts are appended and
    /// reported new, in the order found; then the contacts no longer found
    /// or no longer passing are removed and reported gone, in list order.
    /// The order of the contact list is unestablished (believed: new
    /// contacts appended, the others' order kept, pda-contacts.md 4.2).
    fn range_test(&mut self, world: &dyn ContactWorld, out: &mut Vec<Report>) {
        let found: Vec<u16> = (world.found(self.position, self.radius).into_iter())
            .filter(|&id| world.passes(id, self.id))
            .collect();
        for &id in &found {
            if !self.contacts.contains(&id) {
                self.contacts.push(id);
                let alive = world.health(id).is_some_and(|h| h > 0.0);
                out.push(Report::New { contact: id, alive });
            }
        }
        self.contacts.retain(|id| {
            let kept = found.contains(id);
            if !kept {
                out.push(Report::Gone(*id));
            }
            kept
        });
        self.rebuild_living(world);
    }

    /// A scheduled update at clock `clock` if one is due (3.3; the general
    /// object schedule, S21 4.1, next due by the distance from the camera
    /// `camera` to its position after the update): with a parent its
    /// position becomes the parent's; then, when it is on, has a parent and
    /// the parent is the level's controlled object, the range test runs if
    /// the parent is a living object with health > 0 and it is switched off
    /// otherwise. The reports go to `out` in order.
    pub fn scheduled(
        &mut self,
        clock: u32,
        camera: [f32; 3],
        world: &dyn ContactWorld,
        out: &mut Vec<Report>,
    ) {
        if self
            .due
            .is_some_and(|due| (clock.wrapping_sub(due) as i32) < 0)
        {
            return;
        }
        if let Some(parent) = self.parent
            && let Some(p) = world.position(parent)
        {
            self.position = p;
        }
        if self.on
            && let Some(parent) = self.parent
            && world.controlled() == Some(parent)
        {
            if world.health(parent).is_some_and(|h| h > 0.0) {
                self.range_test(world, out);
            } else {
                self.on = false;
            }
        }
        // That the PDA does not change its interval is believed (3.3); the
        // next due time is reckoned from the position after the update, as
        // the detector's (S21, TODO(#398)).
        let p = self.position;
        let d = (0..3)
            .map(|k| f64::from(camera[k] - p[k]).powi(2))
            .sum::<f64>()
            .sqrt();
        self.due = Some(clock.wrapping_add(zones::scheduled_period(d)));
    }
}

#[cfg(test)]
mod tests;
