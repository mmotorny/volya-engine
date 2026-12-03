// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trade window (docs/behavior/trade-window.md) built from the game's
//! data and drawn without errors, set up for two synthetic characters and
//! shown. Every texture id and string key it draws exists. Frame `trade`
//! at 1024 × 768, frame `trade-16` on a wide screen (`trade_16.xml`, 13).

use super::{Context, Outcome, Run, capture, ensure};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::present::Presenter;
use crate::scene::Scene;
use crate::talk_window::{Character, Icon};
use crate::trade_window::TradeWindow;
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
    window.set_up(
        &data,
        &character(0, "Player"),
        &character(1, "Partner"),
        [0, 1],
    );
    window.show();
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
