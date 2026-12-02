// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Reloading a weapon held by the player and changing its ammunition type
//! (docs/behavior/weapon-reloading.md, WP-3, cited by section): the
//! ammunition types and the magazine's rounds (1), the boxes in the
//! holder's inventory (2), `wpn_reload` and the attempt to reload (3), the
//! reload motion, filling the magazine and returning rounds (4),
//! `wpn_next` (5) and the cartridge-by-cartridge reload (6).
//!
//! Ammunition is never unlimited in single play (7: the setting flag that
//! would make it so starts off and nothing sets it), so the unlimited
//! branches of 3 – 6 never apply and are not made; nor is
//! `auto_spawn_ammo` read (8: believed, neither action testing it ever
//! runs). The holder, the player, always has an inventory, and the side
//! of the game that marks emptied boxes and makes new ones is the
//! server's (2, 4.3, believed always in single play).

use crate::character::inventory::{Inventory, ItemState, Place};
use crate::config::{Section, value};
use volya_engine_formats::object::Kind;

use super::hand::*;
use super::{FireConfig, FireEffect, Holder, ListKey, Weapon, WeaponKind};

/// The cartridge-by-cartridge reload's lists (6), in the order read.
pub const CARTRIDGE_LISTS: [&str; 3] = [
    "anim_open_weapon",
    "anim_add_cartridge",
    "anim_close_weapon",
];

/// Whether weapon section `s` of kind `kind` reloads cartridge by
/// cartridge (6): the double-barrel and shotgun kinds read
/// `tri_state_reload`, false when absent.
pub fn tri_state_reload(kind: WeaponKind, s: Section<'_>) -> bool {
    matches!(kind, WeaponKind::DoubleBarrel | WeaponKind::Shotgun)
        && s.get("tri_state_reload").flatten().is_some_and(value::bool)
}

/// The cartridge-by-cartridge reload's step (6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Open,
    Add,
    Close,
}

/// The ammunition name the weapon panel shows (1, HUD 5): the
/// `inv_name_short` of a section, untranslated as the weapon reads its
/// section, translated once a filling used a box of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownAmmo {
    Untranslated(String),
    Translated(String),
}

/// An ammunition item of the holder's belt or backpack (2): its object
/// id, section, rounds, capacity (its section's `box_size`) and whether it
/// is marked to be dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmmoBox {
    pub id: u16,
    pub section: String,
    pub rounds: u16,
    pub capacity: u16,
    pub marked: bool,
}

impl AmmoBox {
    /// A box is usable while its rounds are not 0.
    pub fn usable(&self) -> bool {
        self.rounds != 0
    }
}

/// The first usable box of `section` in `boxes` (2: the belt's, then the
/// backpack's).
fn find(boxes: &[AmmoBox], section: &str) -> Option<usize> {
    boxes
        .iter()
        .position(|b| b.section == section && b.usable())
}

impl Inventory {
    /// The ammunition items of the belt, then of the backpack, each in
    /// list order (2; items in slots are not searched).
    pub(super) fn ammo_boxes(&self) -> Vec<AmmoBox> {
        let belt = self.belt.iter().filter_map(|&id| self.item(id));
        let backpack = self.items.iter().filter(|i| i.place == Place::Backpack);
        (belt.chain(backpack))
            .filter(|i| i.config.class_id.kind() == Kind::Ammunition)
            .filter_map(|i| match i.state {
                ItemState::Ammunition { rounds_left } => Some(AmmoBox {
                    id: i.id,
                    section: i.config.section.clone(),
                    rounds: rounds_left,
                    capacity: i.config.box_size,
                    marked: i.drop_marked,
                }),
                _ => None,
            })
            .collect()
    }

    /// The boxes' rounds and marks back into their items.
    pub(super) fn apply_boxes(&mut self, boxes: Vec<AmmoBox>) {
        for b in boxes {
            if let Some(i) = self.items.iter_mut().find(|i| i.id == b.id) {
                i.state = ItemState::Ammunition {
                    rounds_left: b.rounds,
                };
                i.drop_marked = b.marked;
            }
        }
    }
}

impl Weapon {
    /// The magazine follows the count the holder reads (PS-7): rounds of
    /// the current type added at the end, or removed from the end, as
    /// `set_ammo_elapsed` does (script-api-inventory.md 7.3).
    pub(super) fn sync_magazine(&mut self, holder: &Holder<'_>) {
        let n = usize::from(holder.rounds);
        self.magazine.truncate(n);
        self.magazine.resize(n, holder.ammo_type);
    }

    /// The magazine's count back to the holder.
    fn set_count(&mut self, holder: &mut Holder<'_>) {
        holder.rounds = self.magazine.len().min(usize::from(u16::MAX)) as u16;
    }

    /// Whether it reloads cartridge by cartridge (6).
    pub(super) fn cartridge_by_cartridge(&self) -> bool {
        self.fire.as_ref().is_some_and(|c| c.tri_state_reload)
    }

    /// The first usable box of type `t` (2).
    fn box_of(config: &FireConfig, holder: &Holder<'_>, t: u8) -> Option<usize> {
        let round = config.rounds.get(usize::from(t))?;
        find(&holder.boxes[..], &round.section)
    }

    /// The first type in list order with an existing box, and its box.
    fn first_type_with_box(config: &FireConfig, holder: &Holder<'_>) -> Option<(u8, usize)> {
        (0..config.rounds.len().min(256) as u16)
            .map(|t| t as u8)
            .find_map(|t| Some((t, Self::box_of(config, holder, t)?)))
    }

    /// The step of `wpn_reload` (3.1) after the busy refusal: when the
    /// magazine's count is below its size or the weapon is jammed, the
    /// weapon tries to reload. The knife does not handle it.
    // TODO(#1755): a launcher-capable rifle in grenade mode (WP-12).
    pub(super) fn reload_step(&mut self, holder: &mut Holder<'_>) {
        if self.kind == WeaponKind::Knife {
            return;
        }
        let Some(config) = self.fire.clone() else {
            return;
        };
        if holder.rounds < config.magazine_size || self.jammed {
            self.try_reload(&config, holder);
        }
    }

    /// **The weapon tries to reload** (3.2; 6 for the cartridge-by-cartridge
    /// shotguns): it zooms out, then the common attempt.
    // TODO(#1754): zooming out (WP-11) beyond the flag.
    fn try_reload(&mut self, config: &FireConfig, holder: &mut Holder<'_>) {
        if config.tri_state_reload {
            self.cartridge_attempt(holder);
            return;
        }
        self.zoomed = false;
        self.common_attempt(holder);
    }

    /// The **common attempt** (3.2 steps 2 – 5): with a box of the current
    /// type, or jammed with rounds in the magazine, or else with a box of
    /// the first type in list order that has one (which becomes the
    /// current type), it **reloads**: the busy flag is set and reload
    /// requested. Otherwise idle is requested and it fails.
    pub(super) fn common_attempt(&mut self, holder: &mut Holder<'_>) -> bool {
        let Some(config) = self.fire.clone() else {
            self.request(IDLE);
            return false;
        };
        let reloads = if Self::box_of(&config, holder, holder.ammo_type).is_some()
            || (self.jammed && !self.magazine.is_empty())
        {
            true
        } else if let Some((t, _)) = Self::first_type_with_box(&config, holder) {
            holder.ammo_type = t;
            true
        } else {
            false
        };
        if reloads {
            self.busy = true;
            self.request(RELOAD);
        } else {
            self.request(IDLE);
        }
        reloads
    }

    /// The double-barrel reloads with `anim_reload_1` when its magazine
    /// holds exactly one round or fewer than two rounds are available
    /// (4.1).
    pub(super) fn one_barrel_reload(&mut self, holder: &mut Holder<'_>) -> bool {
        self.magazine.len() == 1 || !self.rounds_available(holder, 2)
    }

    /// **Rounds available** (*n*, 4.1, 6): the box of the current type, or
    /// else of the first type in list order with an existing box (which
    /// then becomes the current type), holds at least `n` rounds.
    fn rounds_available(&mut self, holder: &mut Holder<'_>, n: u16) -> bool {
        let Some(config) = self.fire.clone() else {
            return false;
        };
        let b = match Self::box_of(&config, holder, holder.ammo_type) {
            Some(b) => b,
            None => match Self::first_type_with_box(&config, holder) {
                Some((t, b)) => {
                    holder.ammo_type = t;
                    b
                }
                None => return false,
            },
        };
        holder.boxes[b].rounds >= n
    }

    /// The end handler for a recorded reload (`WS` 4.6, 4.1): the
    /// cartridge-by-cartridge shotguns' own (6); every other weapon fills
    /// its magazine (4.2) and requests idle.
    // TODO(#1755): the launcher-capable rifles' and the RPG-7's launcher
    // steps after filling (WP-12).
    pub(super) fn reload_end(&mut self, holder: &mut Holder<'_>) {
        if self.cartridge_by_cartridge() {
            self.cartridge_end(holder);
            return;
        }
        if let Some(config) = self.fire.clone() {
            self.fill(&config, holder);
        }
        self.request(IDLE);
    }

    /// **Filling** the magazine (4.2).
    fn fill(&mut self, config: &FireConfig, holder: &mut Holder<'_>) {
        // Step 1; step 2: the player always has an inventory.
        self.jammed = false;
        self.shown_ammo = None;
        // Step 3.
        if let Some(t) = self.pending_type.take() {
            holder.ammo_type = t;
        }
        let mut first = true;
        loop {
            // Step 4: only the first round switches the type.
            let b = match Self::box_of(config, holder, holder.ammo_type) {
                Some(b) => b,
                None if first => match Self::first_type_with_box(config, holder) {
                    Some((t, b)) => {
                        holder.ammo_type = t;
                        b
                    }
                    None => break,
                },
                None => break,
            };
            // Step 5.
            let section = holder.boxes[b].section.clone();
            let last = (self.magazine.last()).and_then(|&t| config.rounds.get(usize::from(t)));
            if first && last.is_some_and(|r| r.section != section) {
                self.return_rounds(config, holder);
            }
            // Step 6 is the round of the current type's section, which
            // `config` holds. Step 7.
            let t = holder.ammo_type;
            let b = &mut holder.boxes[b];
            while self.magazine.len() < usize::from(config.magazine_size) && b.rounds > 0 {
                b.rounds -= 1;
                self.magazine.push(t);
            }
            // Step 8.
            self.shown_ammo = Some(ShownAmmo::Translated(section));
            if b.rounds == 0 {
                b.marked = true;
            }
            // Step 9.
            if self.magazine.len() >= usize::from(config.magazine_size) {
                break;
            }
            first = false;
        }
        self.set_count(holder);
    }

    /// **Returning rounds** (4.3): the magazine emptied from the end, its
    /// rounds counted per section; each section's first usable box filled
    /// up to its capacity, the rest made into new boxes of the holder,
    /// full ones and one with the remainder.
    // TODO(#1842): the order of the sections is unestablished; the order
    // their first round left the magazine stands in.
    fn return_rounds(&mut self, config: &FireConfig, holder: &mut Holder<'_>) {
        let mut counts: Vec<(usize, u32)> = Vec::new();
        while let Some(t) = self.magazine.pop() {
            let Some(round) = config.rounds.get(usize::from(t)) else {
                continue;
            };
            let k = (config.rounds.iter())
                .position(|r| r.section == round.section)
                .unwrap_or(usize::from(t));
            match counts.iter_mut().find(|(s, _)| *s == k) {
                Some((_, c)) => *c += 1,
                None => counts.push((k, 1)),
            }
        }
        for (k, mut c) in counts {
            let round = &config.rounds[k];
            if let Some(b) = find(&holder.boxes[..], &round.section) {
                let b = &mut holder.boxes[b];
                let given = c.min(u32::from(b.capacity.saturating_sub(b.rounds)));
                b.rounds += given as u16;
                c -= given;
            }
            let full = u32::from(round.box_size).max(1);
            while c > 0 {
                let n = c.min(full);
                self.boxes_made.push((round.section.clone(), n as u16));
                c -= n;
            }
        }
        self.set_count(holder);
        self.show_rocket(holder.rounds);
    }

    /// A press of `wpn_next` (5), not busy: from the type after the
    /// current one, wrapping around, the first type with a box becomes the
    /// pending type and the weapon tries to reload; nothing when only the
    /// current type has one.
    pub(super) fn next_press(&mut self, holder: &mut Holder<'_>) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        let n = config.rounds.len();
        let current = usize::from(holder.ammo_type);
        for k in 1..n {
            let t = ((current + k) % n) as u8;
            if usize::from(t) == current {
                break;
            }
            if Self::box_of(&config, holder, t).is_some() {
                self.pending_type = Some(t);
                self.try_reload(&config, holder);
                return;
            }
        }
    }

    /// The cartridge-by-cartridge attempt (6): with one round available
    /// the step becomes open and reload is requested.
    fn cartridge_attempt(&mut self, holder: &mut Holder<'_>) {
        if self.rounds_available(holder, 1) {
            self.step = Step::Open;
            self.request(RELOAD);
        }
    }

    /// The cartridge-by-cartridge entry of reload (6): with the magazine
    /// full or no round available, the close actions and the step close;
    /// then the step's actions.
    pub(super) fn cartridge_entry(&mut self, holder: &mut Holder<'_>) {
        let size = self.fire.as_ref().map_or(0, |c| c.magazine_size);
        if self.magazine.len() >= usize::from(size) || !self.rounds_available(holder, 1) {
            self.close_actions(holder);
            self.step = Step::Close;
        }
        let (sound, list) = match self.step {
            Step::Open => ("snd_open_weapon", "anim_open_weapon"),
            Step::Add => ("snd_add_cartridge", "anim_add_cartridge"),
            Step::Close => {
                self.close_actions(holder);
                return;
            }
        };
        if self.rounds_available(holder, 1) {
            self.cartridge_motion(sound, list, holder);
        }
    }

    /// The open and add actions (6): the sound, the list played mixing
    /// with the weapon told, the busy flag set.
    fn cartridge_motion(
        &mut self,
        sound: &'static str,
        list: &'static str,
        holder: &mut Holder<'_>,
    ) {
        self.effects.push(FireEffect::Sound(sound));
        self.play((list, false), true, true, holder);
        self.busy = true;
    }

    /// The close actions (6): the busy flag cleared, the sound, the list
    /// played mixing with the weapon told.
    fn close_actions(&mut self, holder: &mut Holder<'_>) {
        self.busy = false;
        self.effects.push(FireEffect::Sound("snd_close_weapon"));
        let key: ListKey = ("anim_close_weapon", false);
        self.play(key, true, true, holder);
    }

    /// The cartridge-by-cartridge end handler of reload (6).
    fn cartridge_end(&mut self, holder: &mut Holder<'_>) {
        match self.step {
            Step::Open => {
                self.step = Step::Add;
                self.request(RELOAD);
            }
            Step::Add => {
                let (available, added) = self.add_rounds(holder, 1);
                if available && added == 0 {
                    self.step = Step::Close;
                }
                self.request(RELOAD);
            }
            Step::Close => {
                self.step = Step::Open;
                self.request(IDLE);
            }
        }
    }

    /// **Adding rounds** (6), up to `n`: the jam cleared, a pending type
    /// made current; with one round available, rounds taken from the box
    /// and added at the end of the magazine, the shown name and an emptied
    /// box as in filling. Whether a round was available, and how many were
    /// added.
    // TODO(#1755): the RG-6's object of the type's `fake_grenade_name` for
    // every round added (WP-12, WP-13).
    fn add_rounds(&mut self, holder: &mut Holder<'_>, n: u16) -> (bool, u16) {
        self.jammed = false;
        if let Some(t) = self.pending_type.take() {
            holder.ammo_type = t;
        }
        let Some(config) = self.fire.clone() else {
            return (false, 0);
        };
        if !self.rounds_available(holder, 1) {
            return (false, 0);
        }
        let t = holder.ammo_type;
        let Some(b) = Self::box_of(&config, holder, t) else {
            return (true, 0);
        };
        let b = &mut holder.boxes[b];
        let mut added = 0;
        while added < n && b.rounds > 0 {
            b.rounds -= 1;
            self.magazine.push(t);
            added += 1;
        }
        self.shown_ammo = Some(ShownAmmo::Translated(b.section.clone()));
        if b.rounds == 0 {
            b.marked = true;
        }
        self.set_count(holder);
        (true, added)
    }

    /// A `wpn_fire` press the busy flag refused (6): in the
    /// cartridge-by-cartridge reload's add step, one round is added at
    /// once and the step becomes close.
    pub(super) fn refused_fire_press(&mut self, holder: &mut Holder<'_>) {
        if self.cartridge_by_cartridge() && self.state == RELOAD && self.step == Step::Add {
            self.add_rounds(holder, 1);
            self.step = Step::Close;
        }
    }

    /// The shown name as the weapon reads its section (1): the first listed
    /// type's.
    pub(super) fn read_shown_ammo(&mut self, config: &FireConfig) {
        self.shown_ammo =
            (config.rounds.first()).map(|r| ShownAmmo::Untranslated(r.section.clone()));
    }
}

#[cfg(test)]
mod tests;
