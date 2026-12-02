// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The active slot, the item in the hands and quick use
//! (docs/behavior/active-slot.md, cited by section; the activation request
//! is docs/behavior/script-api-inventory.md 4.1, cited as `S` 4.1): the
//! inventory's slot state (2), the request (2.1, `S` 4.1) and the update
//! that switches the item in the hands (3), what each item kind answers
//! (3.1), the slot keys (4), cycling (5.1), blocking (6), the other changes
//! of the active slot (7), loading (8) and the item quick use takes (9).
//! The game here is always single play.

use super::inventory::{
    GRENADE_SLOT, INACTIVE_SLOTS, Inventory, InventoryItem, ItemConfig, Place, SLOT_COUNT,
};
use crate::weapons::hand;
use crate::weapons::throwing::{self, ThrowHolder};

/// The cycle of `next_slot` and `prev_slot` (5.1): the knife, pistol,
/// rifle, grenade, binocular and artefact slots.
pub const CYCLE: [u8; 6] = [0, 1, 2, 3, 4, 10];
/// The slot keys `wpn_1` … `wpn_6` (4.2: `wpn_N` is slot N − 1).
pub const SLOT_KEYS: u8 = 6;
/// Event 40's mask of every slot (6).
pub const ALL_SLOTS: u32 = (1 << SLOT_COUNT) - 1;
/// Event 40's mask of slot 2, the rifle's (6: climbing and holders).
pub const RIFLE_SLOT_MASK: u32 = 1 << 2;
/// Quick use's object classes (9).
pub const BANDAGE_CLASS: &str = "II_BANDG";
pub const MEDKIT_CLASS: &str = "II_MEDKI";

/// The kind of the last accepted request (2): 1 for a slot key's (4.2 step
/// 4), 0 for every other (2 is multiplayer's, section 10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RequestKind {
    #[default]
    Other,
    SlotKey,
}

/// The inventory's slot state besides the active slot (2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotState {
    /// The slot accepted by the last request; `None` is "no slot".
    pub pending: Option<u8>,
    pub request_kind: RequestKind,
    /// Each slot's block count: above 0, the slot is blocked (6).
    pub blocks: [i32; SLOT_COUNT],
    /// The slot to take out again when blocking ends (6).
    pub restore: Option<u8>,
    /// The recorded slot and its marked frame after a load (8, `S` 4.1
    /// step 1).
    pub recorded: Option<(u8, u64)>,
    /// The current frame, for the marked frame ([`Inventory::set_frame`]).
    pub frame: u64,
    /// The player as its throwables read it this frame
    /// ([`Inventory::set_throw_holder`]).
    pub throw_holder: ThrowHolder,
}

/// How an item kind answers take out, put away, free and putting away
/// (3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandKind {
    /// The knife, guns, launchers and binoculars.
    Weapon,
    /// `G_F1`, `G_RGD5`.
    Grenade,
    /// `II_BOLT`.
    Bolt,
    Other,
}

impl ItemConfig {
    /// Its kind's answers (3.1).
    pub fn hand_kind(&self) -> HandKind {
        match self.class_id.as_str() {
            "G_F1" | "G_RGD5" => HandKind::Grenade,
            "II_BOLT" => HandKind::Bolt,
            _ if self.is_weapon() => HandKind::Weapon,
            _ => HandKind::Other,
        }
    }
}

impl InventoryItem {
    /// Told to take itself out (3.1): a weapon or a grenade requests
    /// *showing* and is *idle* at once, the bolt requests *showing* only
    /// (weapon-states.md 2, throwing-hands.md 2).
    pub fn take_out(&mut self) {
        if let Some(w) = &mut self.weapon {
            w.take_out();
        } else if let Some(t) = &mut self.throwable {
            t.take_out();
        }
    }

    /// Told to put itself away (3.1) by the player `holder`: a weapon or a
    /// grenade requests *hiding* and is *hidden* at once (a grenade in the
    /// middle of a throw thrown first, throwing-hands.md 7), the bolt
    /// requests *hiding* only.
    pub fn put_away(&mut self, holder: &ThrowHolder) {
        if let Some(w) = &mut self.weapon {
            w.put_away();
        } else if let Some(t) = &mut self.throwable {
            t.put_away(holder);
        }
    }

    /// Free (3.1): *hidden*; any other kind always.
    pub fn hand_free(&self) -> bool {
        if let Some(w) = &self.weapon {
            return w.state == hand::HIDDEN;
        }
        self.throwable
            .as_ref()
            .is_none_or(throwing::Throwable::free)
    }

    /// Putting away (3.1): *hiding*; any other kind never.
    pub fn putting_away(&self) -> bool {
        if let Some(w) = &self.weapon {
            return w.state == hand::HIDING;
        }
        (self.throwable.as_ref()).is_some_and(throwing::Throwable::putting_away)
    }
}

/// Whether slot `slot` can ever be active (`pstate` 3.3).
pub fn can_be_active(slot: u8) -> bool {
    usize::from(slot) < SLOT_COUNT && !INACTIVE_SLOTS.contains(&slot)
}

impl Inventory {
    /// The current frame (`S` 4.1 step 1's marked frame); the level sets it
    /// each frame.
    pub fn set_frame(&mut self, frame: u64) {
        self.slot_state.frame = frame;
    }

    /// The pending slot (2).
    pub fn pending_slot(&self) -> Option<u8> {
        self.slot_state.pending
    }

    /// Whether `slot` is blocked: its block count is above 0 (2).
    pub fn is_blocked(&self, slot: u8) -> bool {
        (self.slot_state.blocks.get(usize::from(slot))).is_some_and(|&b| b > 0)
    }

    /// Available: it can be active and is not blocked (2).
    pub fn is_available(&self, slot: u8) -> bool {
        can_be_active(slot) && !self.is_blocked(slot)
    }

    fn holds(&self, slot: u8) -> bool {
        (self.slots.get(usize::from(slot))).is_some_and(Option::is_some)
    }

    fn item_mut(&mut self, id: u16) -> Option<&mut InventoryItem> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    fn in_hands_mut(&mut self) -> Option<&mut InventoryItem> {
        let id = self.in_hands()?;
        self.item_mut(id)
    }

    /// The first backpack item whose section's slot is 3 (`S` 4.1 step 6).
    fn backpack_grenade(&self) -> Option<u16> {
        (self.items.iter())
            .find(|i| i.place == Place::Backpack && i.config.slot_number() == Some(GRENADE_SLOT))
            .map(|i| i.id)
    }

    /// Puts backpack item `id` into slot `slot` (out of the backpack),
    /// which requests the slot by 7.
    pub(crate) fn place_in_slot(&mut self, id: u16, slot: u8) {
        self.slots[usize::from(slot)] = Some(id);
        if let Some(i) = self.item_mut(id) {
            i.place = Place::Slot(slot);
        }
        self.put_into_slot(slot);
    }

    /// **A request for slot `n`** (2.1, `S` 4.1 steps 1–8; `None` is "no
    /// slot") of kind `kind`: whether it is accepted, `n` becoming the
    /// pending slot. A slot number outside the slots is refused here (`S`
    /// 4.1 step 3's failed check is the caller's).
    pub fn request(&mut self, n: Option<u8>, kind: RequestKind) -> bool {
        // Step 1: in the marked frame only the recorded slot, holding an
        // item; accepting it clears the mark.
        let s = &self.slot_state;
        if let Some((recorded, frame)) = s.recorded
            && frame == s.frame
        {
            match n {
                Some(n) if n == recorded && self.holds(n) => self.slot_state.recorded = None,
                // TODO(#1774): "no slot" in the marked frame is unestablished
                // (2.1): refused here.
                _ => return false,
            }
        }
        if let Some(slot) = n {
            // Steps 2 and 3.
            if self.is_blocked(slot) || !can_be_active(slot) {
                return false;
            }
            // Step 4: activated again.
            if self.active_slot == Some(slot) && self.holds(slot) {
                if let Some(i) = self.in_hands_mut() {
                    i.take_out();
                }
                return false;
            }
        }
        // Step 5.
        let putting_away = (self.in_hands())
            .and_then(|id| self.item(id))
            .is_some_and(InventoryItem::putting_away);
        if self.slot_state.pending == n && putting_away {
            return false;
        }
        match (self.active_slot, n) {
            // Step 6: an empty slot is refused, but for slot 3 the first
            // backpack grenade is put into it (which requests it by 7).
            (None, Some(slot)) if !self.holds(slot) => {
                if slot == GRENADE_SLOT
                    && let Some(grenade) = self.backpack_grenade()
                {
                    self.place_in_slot(grenade, GRENADE_SLOT);
                }
                return false;
            }
            // TODO(#1774): "no slot" with no active slot is unestablished
            // (2.1): refused here.
            (None, None) => return false,
            (None, Some(_)) => {}
            // Step 7.
            (Some(_), Some(slot)) if !self.holds(slot) => return false,
            (Some(_), _) => {
                let holder = self.slot_state.throw_holder;
                if let Some(i) = self.in_hands_mut() {
                    i.put_away(&holder);
                }
            }
        }
        // Step 8.
        self.slot_state.pending = n;
        self.slot_state.request_kind = kind;
        true
    }

    /// **The update** (3), the first step of the player's scheduled
    /// update: once the item in the hands is free, the pending slot's item
    /// is told to take itself out and the pending slot becomes the active
    /// one. Then every item marked to be dropped in a slot, on the belt or
    /// in the backpack (an emptied ammunition box, weapon-reloading.md 2)
    /// is dropped by its holder: it leaves the inventory (what becomes of
    /// it is unestablished; TODO(#111): it lies where the player's dropped
    /// items do). Hand-state requests come back in the items' client updates
    /// ([`Inventory::update_weapons`], [`Inventory::update_throwables`]).
    pub fn update(&mut self) {
        let busy = (self.in_hands())
            .and_then(|id| self.item(id))
            .is_some_and(|i| !i.hand_free());
        let pending = self.slot_state.pending;
        if pending != self.active_slot && !busy {
            if let Some(id) = pending.and_then(|p| self.slots[usize::from(p)])
                && let Some(i) = self.item_mut(id)
            {
                i.take_out();
            }
            self.active_slot = pending;
        }
        let marked: Vec<u16> = (self.items.iter())
            .filter(|i| i.drop_marked && i.place != Place::None)
            .map(|i| i.id)
            .collect();
        for id in marked {
            self.remove(id);
        }
    }

    /// **An item put into its slot** `slot` (7): the slot is requested
    /// (kind 0) when it is the active slot or when there is neither an
    /// active nor a pending slot.
    pub(crate) fn put_into_slot(&mut self, slot: u8) {
        if self.active_slot == Some(slot)
            || (self.active_slot.is_none() && self.slot_state.pending.is_none())
        {
            self.request(Some(slot), RequestKind::Other);
        }
    }

    /// A press of slot key `wpn_<key>` (4.2), `key` 1 … 6, in single play.
    pub fn slot_key(&mut self, key: u8) {
        if !(1..=SLOT_KEYS).contains(&key) {
            return;
        }
        let slot = key - 1;
        if self.active_slot == Some(slot) {
            // Step 2: a toggle; step 3: an empty active slot, nothing.
            if self.holds(slot) {
                self.request(None, RequestKind::Other);
            }
        } else {
            self.request(Some(slot), RequestKind::SlotKey);
        }
    }

    /// The slot `next_slot` (`next`) or `prev_slot` finds (5.1 steps 1–3),
    /// without wrapping; `None` for nothing.
    pub fn cycle_slot(&self, next: bool) -> Option<u8> {
        let current = (self.active_slot).or(self.slot_state.restore).unwrap_or(0);
        let at = CYCLE.iter().position(|&s| s == current)?;
        let holds = |&&s: &&u8| self.holds(s);
        if next {
            CYCLE[at + 1..].iter().find(holds).copied()
        } else {
            CYCLE[..at].iter().rev().find(holds).copied()
        }
    }

    /// A press of `next_slot` (`next`) or `prev_slot` (5.1): the found
    /// slot's key pressed by 4.2. Slot 10's is `artefact`, multiplayer's
    /// (in single play slot 10 is always empty): nothing.
    pub fn cycle(&mut self, next: bool) {
        if let Some(slot) = self.cycle_slot(next)
            && slot < SLOT_KEYS
        {
            self.slot_key(slot + 1);
        }
    }

    /// **Event 40** (6): the slots of `mask` (bit *n* slot *n*, the low 16
    /// bits used) blocked (`on`) or unblocked by one more step; if one
    /// changed between available and not, the restore slot is taken out
    /// again with no active slot, or an active slot no longer available is
    /// put away and remembered.
    pub fn block_slots(&mut self, mask: u32, on: bool) {
        let mask = mask & 0xFFFF;
        let mut changed = false;
        for slot in 0..SLOT_COUNT as u8 {
            if mask & (1 << slot) == 0 {
                continue;
            }
            let before = self.is_available(slot);
            self.slot_state.blocks[usize::from(slot)] += if on { 1 } else { -1 };
            changed |= before != self.is_available(slot);
        }
        if !changed {
            return;
        }
        match self.active_slot {
            None => {
                if let Some(restore) = self.slot_state.restore
                    && self.is_available(restore)
                    && self.request(Some(restore), RequestKind::Other)
                {
                    self.slot_state.restore = None;
                }
            }
            Some(active) if !self.is_available(active) => {
                if self.request(None, RequestKind::Other) {
                    self.slot_state.restore = Some(active);
                }
            }
            Some(_) => {}
        }
    }

    /// **The grenade type** (7, `wpn_next` with a grenade in the hands):
    /// the first backpack grenade of another section replaces the one in
    /// the hands, which goes to the backpack; the active and the pending
    /// slot become none at once, and the other grenade is put into slot 3,
    /// which requests it. Whether one was found. `wpn_next` reaches it
    /// when the grenade's own handling did not take it
    /// ([`Inventory::throwable_action`]).
    pub fn switch_grenade_type(&mut self) -> bool {
        let Some((held, other)) = self.other_grenade_type() else {
            return false;
        };
        self.move_to_backpack(held);
        self.active_slot = None;
        self.slot_state.pending = None;
        self.place_in_slot(other, GRENADE_SLOT);
        true
    }

    /// Whether the grenade type would switch ([`Self::switch_grenade_type`]):
    /// a grenade is in the hands and the backpack holds one of another
    /// section.
    pub fn grenade_type_switches(&self) -> bool {
        self.other_grenade_type().is_some()
    }

    /// The grenade in the hands and the first backpack grenade of another
    /// section (7).
    fn other_grenade_type(&self) -> Option<(u16, u16)> {
        let held = (self.in_hands()).and_then(|id| self.item(id))?;
        if held.config.hand_kind() != HandKind::Grenade {
            return None;
        }
        let other = (self.items.iter()).find(|i| {
            i.place == Place::Backpack
                && i.config.hand_kind() == HandKind::Grenade
                && i.config.section != held.config.section
        })?;
        Some((held.id, other.id))
    }

    /// **After a throw** (7; throwing-hands.md 6.2 steps 1, 2): thrown
    /// grenade `id` reached *hidden*: it goes to the backpack (event 36,
    /// which requests "no slot" while it is in the hands), and the next
    /// grenade ([`throwing::next_grenade`]), if any, is put into slot 3,
    /// which requests slot 3 while it is still the active slot (taking the
    /// grenade out); then slot 3 is the active and the pending slot. The
    /// server's event 34 comes back (at once here): the grenade put into
    /// its slot again, taken out once more while slot 3 is active.
    pub(crate) fn after_throw(&mut self, id: u16) {
        let Some(section) = self.item(id).map(|i| i.config.section.clone()) else {
            return;
        };
        self.move_to_backpack(id);
        let Some(next) = throwing::next_grenade(&self.items, &section, id) else {
            return;
        };
        self.place_in_slot(next, GRENADE_SLOT);
        self.active_slot = Some(GRENADE_SLOT);
        self.slot_state.pending = Some(GRENADE_SLOT);
        self.put_into_slot(GRENADE_SLOT);
    }

    /// **The player going offline** (7): the active and the pending slot
    /// become none.
    pub fn go_offline(&mut self) {
        self.active_slot = None;
        self.slot_state.pending = None;
    }

    /// **Loading** (8): the client data's active-slot byte `byte`: 0xFF
    /// makes the active and the pending slot none; another value is the
    /// recorded slot, marked in the current frame.
    pub fn restore_saved_slot(&mut self, byte: u8) {
        if byte == 0xFF {
            self.go_offline();
        } else {
            self.slot_state.recorded = Some((byte, self.slot_state.frame));
        }
    }

    /// The item quick use takes for object class `class` (9 step 3): the
    /// first of all items, in the order taken, of that class whose take
    /// flag is set and that has portions left.
    pub fn quick_use_item(&self, class: &str) -> Option<u16> {
        (self.items.iter())
            .find(|i| {
                i.config.class_id.as_str() == class
                    && i.config.can_take
                    && i.config.is_eatable()
                    && i.portions != Some(0)
            })
            .map(|i| i.id)
    }
}

#[cfg(test)]
mod tests;
