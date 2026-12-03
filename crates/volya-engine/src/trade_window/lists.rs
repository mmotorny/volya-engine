// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window's four item lists (docs/behavior/trade-lists.md, cited
//! by section; TR-2): the two bag lists filled with what each side offers
//! (2), the mark of the player character's items the partner does not
//! accept (3), the four moves between a bag list and its offer (4) and the
//! refresh of a side whose inventory changed (6). The lists are the
//! inventory screen's ([`ItemList`], `inv` 3.2, 4.3); each side's lists
//! hold that side's items, looked up in its inventory.

use std::collections::BTreeSet;
use std::io;

use super::TradeSides;
use crate::core::character::inventory::{Inventory, InventoryItem, placement_order};
use crate::inventory_screen::layout::ListDesc;
use crate::inventory_screen::list::ItemList;
use volya_engine_formats::ui::Color;

/// The lists, in the window's order (1.1).
pub const PLAYER_BAG: usize = 0;
pub const PARTNER_BAG: usize = 1;
pub const PLAYER_OFFER: usize = 2;
pub const PARTNER_OFFER: usize = 3;
/// The sides: the player character's and the partner's.
pub const PLAYER: usize = 0;
pub const PARTNER: usize = 1;
/// The colour of a cell item the partner does not accept (3.2).
pub const MARK: Color = Color::rgba(255, 100, 100, 255);

/// The side list `list` is on.
pub fn side(list: usize) -> usize {
    list % 2
}

/// Whether a move goes from list `from` to list `to` (4.1): between a bag
/// list and its own side's offer.
pub fn is_move(from: usize, to: usize) -> bool {
    from != to && side(from) == side(to)
}

/// The other list of `list`'s side: its bag list's offer, its offer's bag
/// list (4.1, 4.2).
pub fn counterpart(list: usize) -> usize {
    (list + 2) % 4
}

/// The partner as the acceptance test reads it (3.1): `talk`, the talk
/// partner given to the set-up, whose buy item lists are asked; `listed`,
/// the character whose inventory the partner's bag lists (`TW` 7.2 item
/// 3), whose maximum weight is *M*. The same character with the shipped
/// talks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Partner {
    pub talk: u16,
    pub listed: u16,
}

/// The four lists with the sides' inventories.
#[derive(Clone, Debug, PartialEq)]
pub struct TradeLists {
    pub lists: [ItemList; 4],
    /// Each side's inventory as last read, `None` before it is made.
    pub inventories: [Option<Inventory>; 2],
    /// The items whose cell items carry the mark (3.2): a cell item keeps
    /// the colour it was given when it was made.
    pub marked: BTreeSet<u16>,
}

/// The ids of `inv`'s items, sorted: what the refresh compares (6).
pub fn item_ids(inv: Option<&Inventory>) -> Vec<u16> {
    let mut ids: Vec<u16> = inv.map_or(Vec::new(), |i| i.items.iter().map(|i| i.id).collect());
    ids.sort_unstable();
    ids
}

impl TradeLists {
    pub fn new(descs: [ListDesc; 4]) -> Self {
        Self {
            lists: descs.map(ItemList::new),
            inventories: [None, None],
            marked: BTreeSet::new(),
        }
    }

    /// Side `side`'s inventory, when made.
    pub fn inventory(&self, side: usize) -> Option<&Inventory> {
        self.inventories[side].as_ref()
    }

    /// The four lists emptied (`TW` 7.2 item 4, 9.3 item 5).
    pub fn clear(&mut self) {
        for l in &mut self.lists {
            l.clear();
        }
        self.marked.clear();
    }

    /// Side `side`'s bag list and offer emptied (6 item 1).
    pub fn clear_side(&mut self, side: usize) {
        for l in [side, side + 2] {
            for id in self.lists[l].items().collect::<Vec<_>>() {
                self.marked.remove(&id);
            }
            self.lists[l].clear();
        }
    }

    /// The weight of the items in list `list` (3.1: *P*, *O*), grouped
    /// items included.
    fn list_weight(&self, list: usize) -> f32 {
        let Some(inv) = self.inventory(side(list)) else {
            return 0.0;
        };
        (self.lists[list].items())
            .filter_map(|id| inv.item(id))
            .map(|i| i.config.inv_weight)
            .sum()
    }

    /// Whether the partner `partner` accepts the player character's item
    /// `id` (3.1): its section in neither of the talk partner's buy item
    /// lists, and *W* − *P* + *w* + *O* ≤ *M*, *W* and *M* of the listed
    /// partner's inventory.
    pub fn accepted(
        &self,
        sides: &mut dyn TradeSides,
        partner: Partner,
        id: u16,
    ) -> io::Result<bool> {
        let Some(item) = self.inventory(PLAYER).and_then(|i| i.item(id)) else {
            return Ok(false);
        };
        if sides.buy_listed(partner.talk, &item.config.section)? {
            return Ok(false);
        }
        let w = self.inventory(PARTNER).map_or(0.0, Inventory::weight);
        let p = self.list_weight(PARTNER_OFFER);
        let o = self.list_weight(PLAYER_OFFER);
        let m = sides.max_weight(partner.listed)?;
        Ok(w - p + item.config.inv_weight + o <= m)
    }

    /// Side `side`'s bag list filled (2.1): the items its character `id`
    /// offers, in the backpack order over all of them, each placed without
    /// a position; the player character's each marked when `partner` does
    /// not accept it then (3.2).
    pub fn fill(
        &mut self,
        sides: &mut dyn TradeSides,
        side: usize,
        id: u16,
        partner: Partner,
    ) -> io::Result<()> {
        let offered = sides.offered(id)?;
        let Some(inv) = self.inventories[side].clone() else {
            return Ok(());
        };
        let mut items: Vec<&InventoryItem> = offered.iter().filter_map(|&i| inv.item(i)).collect();
        // 2.1: the order of different sections of one grid size is
        // unestablished; `placement_order` orders them by name.
        items.sort_by(|a, b| placement_order(a, b));
        for item in items {
            if side == PLAYER && !self.accepted(sides, partner, item.id)? {
                self.marked.insert(item.id);
            }
            self.lists[side].place(&inv, item.id, None)?;
        }
        Ok(())
    }

    /// One item, `id`, taken out of list `from` and added to list `to`
    /// without a position (4.1): a group gives up that item and keeps the
    /// rest.
    pub fn move_item(&mut self, from: usize, to: usize, id: u16) -> io::Result<()> {
        let Some(inv) = self.inventories[side(to)].as_ref() else {
            return Ok(());
        };
        if !self.lists[from].remove_item(id) {
            return Ok(());
        }
        let inv = inv.clone();
        self.lists[to].place(&inv, id, None)
    }

    /// The move of 4.1 from list `from` for its cell item showing `id`:
    /// the player character's bag list's only when `partner` accepts the
    /// item then; a refused move changes nothing. Whether it moved.
    pub fn try_move(
        &mut self,
        sides: &mut dyn TradeSides,
        partner: Partner,
        from: usize,
        to: usize,
        id: u16,
    ) -> io::Result<bool> {
        if !is_move(from, to) {
            return Ok(false);
        }
        if from == PLAYER_BAG && !self.accepted(sides, partner, id)? {
            return Ok(false);
        }
        self.move_item(from, to, id)?;
        Ok(true)
    }

    /// Item `id` of offer `from` handed over in a deal (7 items 1, 2): taken
    /// out of its cell item and added to bag list `to` of the other side
    /// without a position, keeping its mark. The inventories change later
    /// (trade-transfers.md 4.3), so it is placed by [`Self::view`].
    pub fn hand_over(&mut self, from: usize, to: usize, id: u16) -> io::Result<()> {
        if !self.lists[from].remove_item(id) {
            return Ok(());
        }
        match self.view(side(to)) {
            Some(inv) => self.lists[to].place(&inv, id, None),
            None => Ok(()),
        }
    }

    /// Side `side`'s inventory as last read with the other side's items
    /// added: what its lists' cells show while a deal's items have changed
    /// lists and not yet owners (7, trade-transfers.md 4.3).
    pub fn view(&self, side: usize) -> Option<Inventory> {
        let mut inv = self.inventories[side].clone()?;
        if let Some(o) = &self.inventories[1 - side] {
            inv.items.extend(o.items.iter().cloned());
        }
        Some(inv)
    }

    /// Whether a cell of side `side`'s lists shows an item its inventory
    /// as last read does not hold.
    pub fn shows_other_items(&self, side: usize) -> bool {
        let inv = self.inventory(side);
        [side, side + 2]
            .iter()
            .any(|&l| (self.lists[l].items()).any(|id| inv.is_none_or(|i| i.item(id).is_none())))
    }

    /// The cell item showing `id` moved, with every item grouped in it, to
    /// cell `at` of its list `list` (4.3 case 2, `inv` 5.3).
    pub fn place_at(&mut self, list: usize, id: u16, at: Option<(usize, usize)>) -> io::Result<()> {
        let (Some(i), Some(inv)) = (
            self.lists[list].find(id),
            self.inventories[side(list)].clone(),
        ) else {
            return Ok(());
        };
        if self.lists[list].desc.custom_placement {
            self.lists[list].move_cell(&inv, i, at)?;
        }
        Ok(())
    }

    /// The list and cell item under `p`.
    pub fn cell_at(&self, p: [f32; 2]) -> Option<(usize, usize)> {
        (0..4).find_map(|l| self.lists[l].cell_at(p).map(|i| (l, i)))
    }

    /// The list whose rectangle holds `p` (4.3: the target list).
    pub fn list_at(&self, p: [f32; 2]) -> Option<usize> {
        (0..4).find(|&l| self.lists[l].contains(p))
    }
}
