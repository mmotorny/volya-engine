// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window (docs/behavior/trade-window.md) built from the game's
//! data and drawn without errors, set up for two synthetic characters and
//! shown. Every texture id and string key it draws exists. The characters
//! carry items of the game's own sections (a weapon, an artefact and any
//! other item, found by their keys): the lists draw them (trade-lists.md),
//! one is moved to its offer, and the artefact is selected for the item
//! panel (trade-item-panel.md); the offer totals, money texts and the
//! panel price show, and a deal the partner's money refuses draws its
//! money message, whose text translates (trade-transfers.md). Frame
//! `trade` at 1024 × 768, frame `trade-16` on a wide screen (`trade_16.xml`, 13).

use super::{Context, Outcome, Run, capture, ensure};
use crate::core::character::inventory::{Inventory, InventoryConfig, InventoryItem, ItemConfig};
use crate::core::config::Config;
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::present::Presenter;
use crate::scene::Scene;
use crate::talk_window::{Character, Icon};
use crate::trade_window::{Mouse, TradeSides, TradeWindow};
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("trade window draws", |c| {
        Box::pin(draws(c, Resolution::new(1024, 768), "trade"))
    }),
    ("trade window draws on a wide screen", |c| {
        Box::pin(draws(c, Resolution::new(1366, 768), "trade-16"))
    }),
];

fn character(id: u16, name: &str) -> Character {
    Character {
        id,
        name: name.into(),
        rank: "novice".into(),
        community: "stalker".into(),
        reputation: "good".into(),
        icon: Some(Icon {
            texture: "ui\\ui_inventory2".into(),
            rect: Some([0.0, 0.0, 210.0, 218.0]),
        }),
    }
}

/// The player character's inventory and the partner's; everything
/// offered, nothing in the buy lists.
struct Sides([Inventory; 2]);

impl TradeSides for Sides {
    fn inventory(&self, id: u16) -> Option<Inventory> {
        self.0.get(usize::from(id)).cloned()
    }

    fn offered(&mut self, id: u16) -> std::io::Result<Vec<u16>> {
        Ok(self
            .inventory(id)
            .map_or(Vec::new(), |i| i.items.iter().map(|i| i.id).collect()))
    }

    fn buy_listed(&mut self, _: u16, _: &str) -> std::io::Result<bool> {
        Ok(false)
    }

    fn max_weight(&mut self, _: u16) -> std::io::Result<f32> {
        Ok(1000.0)
    }

    fn weapon_parameters(&mut self, _: &str) -> std::io::Result<[f32; 4]> {
        Ok([60.0, 40.0, 50.0, 70.0])
    }

    /// Every item at 1500 on either side.
    fn price(&mut self, _: u16, _: u16, _: u16, _: bool) -> std::io::Result<i32> {
        Ok(1500)
    }

    /// The player character has 2000, the partner 1000, `infinitive`.
    fn money(&self, id: u16) -> (u32, bool) {
        (if id == 1 { 1000 } else { 2000 }, id == 1)
    }

    fn hand_over(&mut self, _: u16, _: u16, _: u16, _: i32) -> std::io::Result<()> {
        Ok(())
    }

    fn send_money(&mut self, _: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn raise(
        &mut self,
        _: u16,
        _: &crate::script::game_object::callbacks::ObjectEvent,
    ) -> std::io::Result<()> {
        Ok(())
    }
}

/// The first item section of `system` with key `key` and none of `not`
/// that reads as an item with a grid.
fn section_with(system: &Config, key: &str, not: &[&str]) -> Option<String> {
    system
        .sections()
        .filter(|s| s.get(key).is_some() && not.iter().all(|k| s.get(k).is_none()))
        .map(|s| s.name().to_owned())
        .find(|name| ItemConfig::read(system, name).is_ok_and(|c| c.inv_grid.is_some()))
}

async fn draws(cx: &Context<'_>, res: Resolution, frame: &str) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, res).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let mut window =
        TradeWindow::load(tree, &data, res).map_err(|e| format!("trade window: {e}"))?;
    let (textures, strings) = window.layout().references();
    for id in &textures {
        let path = id.contains('\\');
        ensure!(
            path || data.descriptions.get(id).is_some(),
            "texture id {id}"
        );
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    let key = crate::trade_window::PARTNER_ITEMS;
    ensure!(data.strings.get(key) != key, "string {key}");
    let system = &data.system;
    let (fire, af) = ("fire_dispersion_base", "af_actor_properties");
    let weapon = section_with(system, fire, &[af]);
    let artefact = section_with(system, "hit_absorbation_sect", &[fire]);
    let other = section_with(system, "inv_weight", &[fire, af]);
    let (Some(weapon), Some(artefact), Some(other)) = (weapon, artefact, other) else {
        return Err("no weapon, artefact or other item section".into());
    };
    let config = InventoryConfig::read(system).map_err(|e| format!("inventory: {e}"))?;
    let mut inventories = [Inventory::new(config), Inventory::new(config)];
    let items = [&artefact, &weapon, &other, &other];
    for (i, section) in items.into_iter().enumerate() {
        let c = ItemConfig::read(system, section).map_err(|e| format!("{section}: {e}"))?;
        let item = InventoryItem::create(c, 100 + i as u16, None, 0, "actor");
        inventories[i % 2].take_stored(item, 3);
    }
    let mut sides = Sides(inventories);
    window
        .set_up(
            &data,
            &character(0, "Player"),
            &character(1, "Partner"),
            [0, 1],
            &mut sides,
        )
        .map_err(|e| format!("set-up: {e}"))?;
    window.show();
    // The player character's first cell item moved to its offer by a
    // double click, then the artefact selected.
    let state = window.state();
    ensure!(state.lists[0].len() >= 2, "lists: {:?}", state.lists);
    let centre = |w: &TradeWindow, list: usize, id: u16| {
        let r = w.cell_rect(list, id).unwrap_or_default();
        [r.x + r.width / 2.0, r.y + r.height / 2.0]
    };
    let mut mouse = |w: &mut TradeWindow, e| w.mouse(&data, &mut sides, e);
    let moved = state.lists[0][1].items[0];
    let p = centre(&window, 0, moved);
    for double in [false, true] {
        mouse(&mut window, Mouse::Move(p)).map_err(|e| e.to_string())?;
        let press = Mouse::Press {
            right: false,
            double,
        };
        mouse(&mut window, press).map_err(|e| e.to_string())?;
        mouse(&mut window, Mouse::Release).map_err(|e| e.to_string())?;
    }
    ensure!(window.state().lists[2].len() == 1, "moved to the offer");
    let list = (0..4)
        .find(|&l| window.cell_rect(l, 100).is_some())
        .unwrap_or(0);
    let p = centre(&window, list, 100);
    mouse(&mut window, Mouse::Move(p)).map_err(|e| e.to_string())?;
    let press = Mouse::Press {
        right: true,
        double: false,
    };
    mouse(&mut window, press).map_err(|e| e.to_string())?;
    let panel = window.state().item_panel;
    ensure!(
        panel.as_ref().is_some_and(|p| p.item == 100),
        "selected: {panel:?}"
    );
    let panel = window.panel_layout();
    ensure!(
        panel.weapon.is_some() && panel.artefact.is_some(),
        "panel blocks"
    );
    // The totals, money texts and panel price (trade-transfers.md 2,
    // trade-item-panel.md 3.3).
    let state = window.state();
    ensure!(
        state.totals == Some([1500, 0]),
        "totals: {:?}",
        state.totals
    );
    ensure!(
        state.money_texts == ["2000 RU", "---"],
        "money: {:?}",
        state.money_texts
    );
    let cost = state.item_panel.map(|p| p.cost);
    ensure!(cost.as_deref() == Some("1500 RU"), "panel price: {cost:?}");
    // The money messages' texts translate (trade-transfers.md 3.3, 8).
    let messages = crate::trade_window::load_messages(tree, &data, res)
        .map_err(|e| format!("money messages: {e}"))?;
    for (_, text) in &messages {
        ensure!(
            !text.is_empty() && !text.starts_with("st_"),
            "message text {text:?}"
        );
    }
    // A deal the partner's money refuses: its message drawn (3.2, 3.3).
    (window.deal(&mut sides, 0, true)).map_err(|e| e.to_string())?;
    let state = window.state();
    ensure!(
        state.message == Some("not_enough_money_other") && state.lists[2].len() == 1,
        "refused: {:?}",
        state.message
    );
    // An update draws the bars (trade-item-panel.md 3.4).
    (window.update(&data, 1, 0.0, 0, &|_| None, &mut sides)).map_err(|e| e.to_string())?;
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: res,
        surface: crate::draw::Surface::screen(res),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(res);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let pixels = capture(&mut r, &list, res.width, res.height).await?;
    cx.dump(frame, res.width, res.height, &pixels);
    Ok(String::new())
}
