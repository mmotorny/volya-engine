// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The lists (trade-lists.md, cited by section) and the item panel
//! (trade-item-panel.md, "TR-3" and its section) on synthetic characters
//! of a synthetic configuration: filling and order, marks, the four moves
//! by double click and drag and drop, selection, the refresh, the panel's
//! values and the parameter blocks, the drawing.

use std::collections::BTreeMap;

use super::lists::{MARK, PARTNER_BAG, PARTNER_OFFER, PLAYER_BAG, PLAYER_OFFER};
use super::tests::{TRADE, window_of};
use super::*;
use crate::core::character::inventory::{InventoryConfig, InventoryItem, ItemConfig};
use crate::core::config::Config;
use crate::fixture;
use crate::talk_window::tests::{hero, wolf};
use volya_engine_formats::ltx;

const PLAYER_ID: u16 = 0;
const PARTNER_ID: u16 = 7;

/// The configuration: the inventory screen's items, a weapon passing the
/// weapon test, an artefact with an absorption section, the divisors.
fn system() -> Config {
    let extra = "\
        [wpn_test]\nclass = WP_AK74\ninv_name = wpn_test\ncost = 10\nvisual = v\nscope_status = 0\n\
        silencer_status = 0\ngrenade_launcher_status = 0\nslot = 2\ninv_weight = 3\ninv_grid_x = 5\n\
        inv_grid_y = 5\ninv_grid_width = 4\ninv_grid_height = 2\nfire_dispersion_base = 0.1\n\
        description = wpn_test_descr\n\
        [af_test]\nclass = ARTEFACT\ninv_name = af_test\ncost = 10\nvisual = v\nbelt = true\n\
        inv_weight = 0.5\ninv_grid_x = 1\ninv_grid_y = 1\ninv_grid_width = 1\ninv_grid_height = 1\n\
        af_actor_properties = true\nhealth_restore_speed = 0.0002\nradiation_restore_speed = 0.0005\n\
        satiety_restore_speed = 0\npower_restore_speed = -0.0018\nbleeding_restore_speed = 0.004\n\
        hit_absorbation_sect = af_test_absorbation\n\
        [af_test_absorbation]\nburn_immunity = 1.1\nstrike_immunity = 0.9\nshock_immunity = 1\n\
        wound_immunity = 1\nradiation_immunity = 1\ntelepatic_immunity = 1\n\
        chemical_burn_immunity = 1\nexplosion_immunity = 1\nfire_wound_immunity = 1\n\
        [actor_condition]\nsatiety_health_v = 0.0001\nradiation_v = 0.0001\nsatiety_v = 0.000015\n\
        satiety_power_v = 0.0001\nwound_incarnation_v = 0.003\n";
    let text = format!("{}{extra}", crate::inventory_screen::tests::ITEMS);
    ltx::parse(text.as_bytes()).unwrap()
}

/// The characters: their inventories, what they offer, the sections the
/// partner's buy lists name, its maximum weight.
struct Sides {
    inventories: BTreeMap<u16, Inventory>,
    offered: BTreeMap<u16, Vec<u16>>,
    buy_listed: Vec<&'static str>,
    max_weight: f32,
    weapon: [f32; 4],
    weapon_calls: Vec<String>,
}

impl TradeSides for Sides {
    fn inventory(&self, id: u16) -> Option<Inventory> {
        self.inventories.get(&id).cloned()
    }

    fn offered(&mut self, id: u16) -> io::Result<Vec<u16>> {
        Ok(self.offered.get(&id).cloned().unwrap_or_default())
    }

    fn buy_listed(&mut self, id: u16, section: &str) -> io::Result<bool> {
        assert_eq!(id, PARTNER_ID, "3.1: the talk partner's lists");
        Ok(self.buy_listed.contains(&section))
    }

    fn max_weight(&mut self, id: u16) -> io::Result<f32> {
        assert_eq!(id, PARTNER_ID);
        Ok(self.max_weight)
    }

    fn weapon_parameters(&mut self, section: &str) -> io::Result<[f32; 4]> {
        self.weapon_calls.push(section.into());
        Ok(self.weapon)
    }
}

/// An inventory of `items` (section, id), each taken into the backpack.
fn inventory(system: &Config, items: &[(&str, u16)]) -> Inventory {
    let mut inv = Inventory::new(InventoryConfig::read(system).unwrap());
    for &(section, id) in items {
        let item = InventoryItem::create(
            ItemConfig::read(system, section).unwrap(),
            id,
            None,
            0,
            "actor",
        );
        inv.take_stored(item, 3);
    }
    inv
}

struct Run {
    data: GameData,
    w: TradeWindow,
    sides: Sides,
}

impl Run {
    /// Set up and shown with the player character's `mine` and the
    /// partner's `theirs`, everything offered in that order.
    fn new(mine: &[(&str, u16)], theirs: &[(&str, u16)]) -> Self {
        let tree = fixture::tree();
        let mut data = fixture::data(&tree);
        data.system = system();
        let ids = |v: &[(&str, u16)]| v.iter().map(|&(_, id)| id).collect::<Vec<_>>();
        let sides = Sides {
            inventories: BTreeMap::from([
                (PLAYER_ID, inventory(&data.system, mine)),
                (PARTNER_ID, inventory(&data.system, theirs)),
            ]),
            offered: BTreeMap::from([(PLAYER_ID, ids(mine)), (PARTNER_ID, ids(theirs))]),
            buy_listed: Vec::new(),
            max_weight: 1000.0,
            weapon: [0.0; 4],
            weapon_calls: Vec::new(),
        };
        let w = window_of(TRADE);
        let mut r = Run { data, w, sides };
        r.set_up();
        r
    }

    fn set_up(&mut self) {
        let (player, partner) = (hero(), wolf());
        assert_eq!((player.id, partner.id), (PLAYER_ID, PARTNER_ID));
        (self.w)
            .set_up(&self.data, &player, &partner, [0, 7], &mut self.sides)
            .unwrap();
        self.w.show();
    }

    fn mouse(&mut self, e: Mouse) {
        self.w.mouse(&self.data, &mut self.sides, e).unwrap();
    }

    /// The centre of the cell item showing `id` in list `list`.
    fn at(&self, list: usize, id: u16) -> [f32; 2] {
        let l = &self.w.lists.lists[list];
        let r = l.cell_rect(l.find(id).unwrap());
        [r.x + r.width / 2.0, r.y + r.height / 2.0]
    }

    fn click(&mut self, p: [f32; 2], double: bool) {
        self.mouse(Mouse::Move(p));
        self.mouse(Mouse::Press {
            right: false,
            double,
        });
        self.mouse(Mouse::Release);
    }

    fn double_click(&mut self, list: usize, id: u16) {
        let p = self.at(list, id);
        self.click(p, false);
        self.click(p, true);
    }

    /// A drag of the cell item showing `id` in `list` to `to`.
    fn drag(&mut self, list: usize, id: u16, to: [f32; 2]) {
        let p = self.at(list, id);
        self.mouse(Mouse::Move(p));
        self.mouse(Mouse::Press {
            right: false,
            double: false,
        });
        self.mouse(Mouse::Move([p[0] + 1.0, p[1]]));
        assert_eq!(self.w.state().dragging, Some(id), "4.3: a drag");
        self.mouse(Mouse::Move(to));
        self.mouse(Mouse::Release);
    }

    /// List `list`'s cell items as their items.
    fn list(&self, list: usize) -> Vec<Vec<u16>> {
        self.w.state().lists[list]
            .iter()
            .map(|c| c.items.clone())
            .collect()
    }

    fn update(&mut self) {
        let standing = |_| None;
        (self.w)
            .update(&self.data, 1, 0.1, &standing, &mut self.sides)
            .unwrap();
    }

    /// The middle of list `list`'s rectangle.
    fn inside(&self, list: usize) -> [f32; 2] {
        let r = self.w.lists.lists[list].desc.rect;
        [r.x + r.width - 5.0, r.y + r.height - 5.0]
    }
}

/// 1.1, 10: the lists' attributes; 8: the captions' phrases.
#[test]
fn the_lists_and_phrases_are_read() {
    let l = super::tests::layout_of(TRADE);
    let grid = |i: usize| {
        let d = &l.lists[i];
        (
            d.cell,
            d.cols,
            d.rows,
            d.unlimited,
            d.group_similar,
            d.custom_placement,
        )
    };
    assert_eq!(grid(0), ((41.0, 41.0), 6, 10, true, true, true));
    assert_eq!(grid(3), ((41.0, 41.0), 7, 4, true, true, true));
    let phrases: Vec<(f32, Option<&str>)> = (l.phrases.iter())
        .map(|p| (p.x, p.text.key.as_deref()))
        .collect();
    assert_eq!(
        phrases,
        [
            (0.0, Some("ui_st_your_items")),
            (175.0, Some("ui_st_price")),
            (230.0, None)
        ]
    );
}

/// 2.1: each bag list holds what its side offers, sorted wider, then
/// taller, then the higher id of one section first; similar items group;
/// the offers stay empty; a not offered item is in no list.
#[test]
fn the_bag_lists_hold_the_offered_items_in_order() {
    let mut r = Run::new(
        &[("bread", 1), ("wpn_ak74", 2), ("bread", 3), ("medkit", 4)],
        &[("af_medusa", 10), ("wpn_pm", 11), ("quest_doc", 12)],
    );
    r.sides.offered.insert(PARTNER_ID, vec![10, 11]);
    r.set_up();
    assert_eq!(r.list(PLAYER_BAG), [vec![2], vec![4], vec![3, 1]]);
    assert_eq!(r.list(PARTNER_BAG), [vec![11], vec![10]]);
    assert!(r.list(PLAYER_OFFER).is_empty() && r.list(PARTNER_OFFER).is_empty());
    let s = r.w.state();
    assert_eq!(s.lists[0][0].cell, (0, 0));
    assert_eq!(s.lists[0][1].cell, (0, 2), "the first free room");
    assert_eq!(s.lists[0][2].cell, (5, 0));
}

/// 3: an item in the partner's buy lists, or one whose weight the partner
/// could not take, is marked when the lists fill; the mark tints its icon.
#[test]
fn items_the_partner_does_not_accept_are_marked() {
    let mut r = Run::new(
        &[("bread", 1), ("medkit", 2), ("wpn_ak74", 3)],
        &[("wpn_pm", 10)],
    );
    r.sides.buy_listed = vec!["bread"];
    // W − P + w + O ≤ M: the partner carries 1; the rifle weighs 3.
    r.sides.max_weight = 3.5;
    r.set_up();
    let marked: Vec<(u16, bool)> = (r.w.state().lists[0].iter())
        .map(|c| (c.items[0], c.marked))
        .collect();
    assert_eq!(marked, [(3, true), (2, false), (1, true)]);
    assert!(r.w.state().lists[1].iter().all(|c| !c.marked), "2.1");
    // 4.1: a marked item stays; the medkit moves; then the offer's weight
    // counts against the partner: nothing more fits.
    r.double_click(PLAYER_BAG, 1);
    r.double_click(PLAYER_BAG, 3);
    assert_eq!(r.list(PLAYER_OFFER), Vec::<Vec<u16>>::new());
    r.double_click(PLAYER_BAG, 2);
    assert_eq!(r.list(PLAYER_OFFER), [vec![2]]);
    // 3.2: the mark is the filling's; a later test can pass.
    r.sides.max_weight = 100.0;
    r.double_click(PLAYER_BAG, 3);
    assert_eq!(r.list(PLAYER_OFFER), [vec![2], vec![3]]);
    assert!(r.w.state().lists[2][1].marked, "keeps its colour");
}

/// 4.1, 4.2: a double click moves one item between a bag list and its
/// offer, both ways, on both sides; a group gives up its shown item.
#[test]
fn a_double_click_moves_one_item() {
    let mut r = Run::new(
        &[("bread", 1), ("bread", 2)],
        &[("medkit", 10), ("medkit", 11)],
    );
    assert_eq!(r.list(PLAYER_BAG), [vec![2, 1]]);
    r.double_click(PLAYER_BAG, 2);
    assert_eq!(r.list(PLAYER_BAG), [vec![1]]);
    assert_eq!(r.list(PLAYER_OFFER), [vec![2]]);
    r.double_click(PLAYER_BAG, 1);
    assert_eq!(r.list(PLAYER_OFFER), [vec![2, 1]], "grouped");
    r.double_click(PLAYER_OFFER, 2);
    assert_eq!(r.list(PLAYER_BAG), [vec![2]]);
    r.double_click(PARTNER_BAG, 11);
    assert_eq!(r.list(PARTNER_OFFER), [vec![11]]);
    r.double_click(PARTNER_OFFER, 11);
    assert_eq!(r.list(PARTNER_BAG), [vec![10, 11]]);
    assert_eq!(r.w.state().selected, Some(11), "5.1");
    // A move changes no inventory.
    assert_eq!(r.sides.inventories[&PLAYER_ID].items.len(), 2);
}

/// 4.3: a drop on the side's other list moves one item; within its list
/// it moves the whole cell item to the drop cell; on the other side's
/// lists or outside nothing happens.
#[test]
fn drag_and_drop_moves_within_a_side() {
    let mut r = Run::new(
        &[("bread", 1), ("bread", 2), ("medkit", 3)],
        &[("wpn_pm", 10)],
    );
    let offer = r.inside(PLAYER_OFFER);
    r.drag(PLAYER_BAG, 2, offer);
    assert_eq!(r.list(PLAYER_OFFER), [vec![2]]);
    assert_eq!(r.w.state().selected, Some(2));
    for to in [r.inside(PARTNER_BAG), r.inside(PARTNER_OFFER), [5.0, 5.0]] {
        r.drag(PLAYER_BAG, 3, to);
        r.drag(PARTNER_BAG, 10, r.inside(PLAYER_OFFER));
    }
    assert_eq!(r.list(PLAYER_BAG), [vec![3], vec![1]]);
    assert_eq!(r.list(PARTNER_BAG), [vec![10]]);
    assert!(r.list(PARTNER_OFFER).is_empty());
    // Within the list: to the drop cell of the picture's top-left (the
    // drag began one unit right of the cell item's centre).
    let bag = &r.w.lists.lists[PLAYER_BAG];
    let to = [
        bag.desc.rect.x + 4.0 * 41.0 + 41.0 + 1.0,
        bag.desc.rect.y + 3.0 * 41.0 + 20.0,
    ];
    r.drag(PLAYER_BAG, 3, to);
    let s = r.w.state();
    let medkit = s.lists[0].iter().find(|c| c.items == [3]).unwrap();
    assert_eq!(medkit.cell, (4, 3));
}

/// 4.4, 5: a right press selects and moves nothing; the panel is filled
/// only when the selection changes; showing clears it (TR-3 6).
#[test]
fn presses_select_and_fill_the_panel() {
    let mut r = Run::new(&[("wpn_test", 1), ("bread", 2)], &[("medkit", 10)]);
    r.sides.weapon = [150.0, -5.0, 50.0, 20.0];
    assert_eq!(r.w.state().item_panel, None, "TW 7.3: no item selected");
    let p = r.at(PLAYER_BAG, 1);
    r.mouse(Mouse::Move(p));
    r.mouse(Mouse::Press {
        right: true,
        double: false,
    });
    let panel = r.w.state().item_panel.unwrap();
    assert_eq!(panel.item, 1);
    assert_eq!(panel.name, "wpn_test");
    assert_eq!(panel.weight, "3.00 kg");
    assert_eq!(panel.cost, "", "#1464");
    assert_eq!(panel.description, "wpn_test_descr");
    // TR-3 4: accuracy, damage, handling, rate of fire, clamped.
    assert_eq!(panel.weapon, Some([0.0, 50.0, 20.0, 100.0]));
    assert!(r.list(PLAYER_OFFER).is_empty(), "4.4");
    r.mouse(Mouse::Press {
        right: false,
        double: false,
    });
    r.mouse(Mouse::Release);
    assert_eq!(r.sides.weapon_calls.len(), 1, "TR-3 6: the same cell item");
    r.click(r.at(PARTNER_BAG, 10), false);
    let panel = r.w.state().item_panel.unwrap();
    assert_eq!((panel.item, panel.weapon), (10, None));
    // TR-3 3.4: the condition bar's value.
    assert!((panel.condition - 100.0).abs() < 1e-3);
    r.w.hide();
    r.w.show();
    assert_eq!(r.w.state().item_panel, None);
    assert!(r.list(PLAYER_BAG).is_empty(), "TW 9.3 item 5");
}

/// TR-3 5: the artefact block's lines, their signs, units and colour
/// codes; key 2 red when positive, key 5 negated.
#[test]
fn the_artefact_block_shows_its_lines() {
    let mut r = Run::new(&[("af_test", 1)], &[]);
    r.click(r.at(PLAYER_BAG, 1), false);
    let panel = r.w.state().item_panel.unwrap();
    assert_eq!(
        panel.artefact,
        [
            "ui_inv_health %c[green] +200 %",
            "ui_inv_radiation %c[red] +5 ",
            "ui_inv_power %c[red] -18 ",
            "ui_inv_bleeding %c[green] -133 %",
            "ui_inv_outfit_burn_protection %c[red] -10 %",
            "ui_inv_outfit_strike_protection %c[green] +10 %",
        ]
    );
}

/// 6: a side whose inventory changed has its bag list and offer filled
/// again; the other side's lists stay; the panel keeps its item (TR-3 6).
#[test]
fn a_changed_inventory_refreshes_its_side() {
    let mut r = Run::new(
        &[("bread", 1), ("medkit", 2)],
        &[("medkit", 10), ("wpn_pm", 11)],
    );
    r.double_click(PLAYER_BAG, 1);
    r.double_click(PARTNER_BAG, 10);
    r.update();
    assert_eq!(r.list(PLAYER_OFFER), [vec![1]], "unchanged: nothing");
    let partner = r.sides.inventories.get_mut(&PARTNER_ID).unwrap();
    partner.remove(11);
    r.update();
    assert_eq!(r.list(PARTNER_BAG), [vec![10]]);
    assert!(r.list(PARTNER_OFFER).is_empty());
    assert_eq!(r.list(PLAYER_OFFER), [vec![1]]);
    assert_eq!(r.w.state().item_panel.map(|p| p.item), Some(10));
}

/// 1.2, 3.2, 8: the lists draw their cell items, a marked one tinted; the
/// captions' phrases, the partner's first replaced; the item panel while
/// it holds an item, with its captions after its parts (TR-3 1).
#[test]
fn the_lists_captions_and_panel_draw() {
    let mut r = Run::new(&[("bread", 1), ("af_test", 2)], &[("medkit", 10)]);
    r.sides.buy_listed = vec!["bread"];
    r.set_up();
    let tree = fixture::tree();
    let mut assets = fixture::assets();
    let res = Resolution::new(1024, 768);
    let draw = |w: &TradeWindow, data: &GameData, assets: &mut crate::data::Assets| {
        let mut ctx = Ctx {
            tree: &tree,
            data,
            assets,
            resolution: res,
            surface: crate::draw::Surface::screen(res),
            clock_ms: 0,
        };
        let mut s = Scene::new(res);
        w.draw(&mut ctx, &mut s).unwrap();
        s
    };
    let s = draw(&r.w, &r.data, &mut assets);
    let items: Vec<_> = (s.sprites.iter())
        .filter(|sp| sp.layer == "trade list 0 item")
        .collect();
    assert_eq!(items.len(), 2);
    let tinted: Vec<bool> = items.iter().map(|sp| sp.color == MARK).collect();
    // The artefact first (the higher section name sorts later: `af_test`
    // before `bread`), the bread marked.
    assert_eq!(tinted, [false, true]);
    assert!(s.sprites.iter().any(|sp| sp.layer == "trade list 1 item"));
    assert!(
        s.sprites
            .iter()
            .any(|sp| sp.layer == "trade caption 1 phrase 0")
    );
    assert!(
        !s.sprites
            .iter()
            .any(|sp| sp.layer.starts_with("trade panel"))
    );
    r.click(r.at(PLAYER_BAG, 2), false);
    r.update();
    let s = draw(&r.w, &r.data, &mut assets);
    let layers: Vec<&str> = s.sprites.iter().map(|sp| sp.layer.as_str()).collect();
    let first = |name: &str| layers.iter().position(|l| *l == name);
    let name = first("trade panel name text").unwrap();
    let line = first("trade panel artefact line 0 text").unwrap();
    let caption = first("trade panel caption 0 text").unwrap();
    assert!(name < line && line < caption, "{layers:?}");
    assert!(first("trade panel condition_progress").is_some());
}
