// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player's PDAs in a level (docs/behavior/sound-notifications.md,
//! "S23", over [`crate::core::pda`]): each PDA item (class id `D_PDA`)
//! that has been in the player character's inventory, its parent the
//! player's character while it is there (3.2), with its scheduled update
//! and range test (3.3, 3.4) and the reports to the player's character
//! (4), which the app takes ([`PlayerPdas::take_reports`]).
//!
//! Only a PDA carried by the controlled object runs a range test (3.3), so
//! another character's PDA keeps an empty contact list until the player
//! carries it; it is made as it enters the player's inventory: created,
//! come into the level with its item's original owner and given the player
//! as parent, which is the state it reaches from any earlier carrier (one
//! that lost its parent is off, 3.2). A PDA leaving the inventory loses its
//! parent; leaving the level (its object gone) empties its lists and it is
//! forgotten.

use std::io;

use crate::core::character::inventory::{InventoryItem, ItemState};
use crate::core::config::Config;
use crate::core::pda::{self, ContactWorld, NO_OWNER, Pda, Report};

/// The player's PDAs.
#[derive(Clone, Debug, Default)]
pub struct PlayerPdas {
    pdas: Vec<Pda>,
    reports: Vec<Report>,
}

impl PlayerPdas {
    /// Follows the player's inventory `items`, the player's character
    /// being `player` (3.2): a PDA item not yet known is made (its contact
    /// radius read from its section, fatal as reading it is, 3.1); a known
    /// one in the inventory has the player as parent, one out of it none;
    /// one whose object is no longer in the level (`in_level`) leaves it.
    pub fn sync(
        &mut self,
        system: &Config,
        player: u16,
        items: &[InventoryItem],
        in_level: impl Fn(u16) -> bool,
        world: &dyn ContactWorld,
    ) -> io::Result<()> {
        for p in &mut self.pdas {
            let carried = items.iter().any(|i| i.id == p.id);
            if carried && p.parent != Some(player) {
                p.set_parent(player);
            } else if !carried && p.parent.is_some() {
                p.lose_parent();
            }
        }
        self.pdas.retain_mut(|p| {
            let stays = p.parent.is_some() || in_level(p.id);
            if !stays {
                p.leave_level(world);
            }
            stays
        });
        for i in items {
            if !pda::is_pda(i.config.class_id.as_str()) || self.pdas.iter().any(|p| p.id == i.id) {
                continue;
            }
            let radius = pda::contact_radius(system, &i.config.section)?;
            let mut p = Pda::new(i.id, radius);
            let owner = match &i.state {
                ItemState::Pda {
                    original_owner_id, ..
                } => *original_owner_id,
                _ => NO_OWNER,
            };
            p.came_into_level(owner);
            p.set_parent(player);
            self.pdas.push(p);
        }
        Ok(())
    }

    /// The scheduler's pass at clock `clock` with the camera at `camera`
    /// (3.3): each PDA's scheduled update when due, its reports kept for
    /// [`PlayerPdas::take_reports`].
    pub fn scheduled(&mut self, clock: u32, camera: [f32; 3], world: &dyn ContactWorld) {
        for p in &mut self.pdas {
            p.scheduled(clock, camera, world, &mut self.reports);
        }
    }

    /// The reports to the player's character since last taken, in order
    /// (4.1, 4.2).
    pub fn take_reports(&mut self) -> Vec<Report> {
        std::mem::take(&mut self.reports)
    }

    /// PDA `id`'s state, when it is one of the player's.
    pub fn pda(&self, id: u16) -> Option<&Pda> {
        self.pdas.iter().find(|p| p.id == id)
    }

    /// The player's PDAs.
    pub fn pdas(&self) -> &[Pda] {
        &self.pdas
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::character::inventory::ItemConfig;

    struct Empty;

    impl ContactWorld for Empty {
        fn controlled(&self) -> Option<u16> {
            Some(0)
        }
        fn position(&self, _: u16) -> Option<[f32; 3]> {
            Some([0.0; 3])
        }
        fn health(&self, _: u16) -> Option<f32> {
            Some(1.0)
        }
        fn found(&self, _: [f32; 3], _: f32) -> Vec<u16> {
            vec![5]
        }
        fn passes(&self, _: u16, _: u16) -> bool {
            true
        }
    }

    const SYSTEM: &str = "[device_pda]\nclass = D_PDA\nradius = 50\nslot = 7\ninv_weight = 0.3\n\
         [bread]\nclass = II_FOOD\ninv_weight = 0.3\n";

    fn system() -> Config {
        volya_engine_formats::ltx::parse(SYSTEM.as_bytes()).unwrap()
    }

    fn item(system: &Config, section: &str, id: u16, owner: u16) -> InventoryItem {
        let config = ItemConfig::read(system, section).unwrap();
        InventoryItem::create(config, id, None, owner, "actor")
    }

    #[test]
    fn the_own_pda_is_on_and_another_off() {
        let system = system();
        let items = [
            item(&system, "device_pda", 10, 0),
            item(&system, "device_pda", 11, 7),
            item(&system, "bread", 12, 0),
        ];
        let mut pdas = PlayerPdas::default();
        pdas.sync(&system, 0, &items, |_| true, &Empty).unwrap();
        assert_eq!(pdas.pdas().len(), 2);
        assert!(pdas.pda(10).unwrap().on);
        assert_eq!(pdas.pda(10).unwrap().radius, 50.0);
        assert!(!pdas.pda(11).unwrap().on);
        pdas.scheduled(0, [0.0; 3], &Empty);
        assert_eq!(
            pdas.take_reports(),
            [Report::New {
                contact: 5,
                alive: true
            }]
        );
        assert!(pdas.take_reports().is_empty());
    }

    #[test]
    fn leaving_the_inventory_keeps_the_list_and_leaving_the_level_forgets() {
        let system = system();
        let items = [item(&system, "device_pda", 10, 0)];
        let mut pdas = PlayerPdas::default();
        pdas.sync(&system, 0, &items, |_| true, &Empty).unwrap();
        pdas.scheduled(0, [0.0; 3], &Empty);
        pdas.sync(&system, 0, &[], |_| true, &Empty).unwrap();
        let p = pdas.pda(10).unwrap();
        assert!(!p.on && p.parent.is_none());
        assert_eq!(p.contacts, [5]);
        // Taken back by its original owner: on again, its list kept.
        pdas.sync(&system, 0, &items, |_| true, &Empty).unwrap();
        assert!(pdas.pda(10).unwrap().on);
        assert_eq!(pdas.pda(10).unwrap().contacts, [5]);
        pdas.sync(&system, 0, &[], |_| false, &Empty).unwrap();
        assert!(pdas.pda(10).is_none());
    }
}
