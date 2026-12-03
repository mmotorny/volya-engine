// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The PDA's statistics tab (docs/behavior/pda-statistics.md) built from
//! the game's data and drawn without errors: filled with the player of
//! the specific character `actor` (character-identity.md 7) and 11's
//! example statistics, the cursor resting on «Убийство мутантов» (its
//! highlight, 4.3). Every texture id and string key it draws exists; the
//! ratings of character-ratings.md 2 read. Frame `pda-statistics`.

use super::{Context, Outcome, Run, capture, ensure};
use crate::characters::Characters;
use crate::core::input::{Event, Input};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::pda_window::statistics::StatisticsPlayer;
use crate::pda_window::{Frame, Keys, PdaWindow, STATISTICS_TAB};
use crate::present::Presenter;
use crate::scene::Scene;
use crate::script::relations::{Detail, StatisticsSection};
use volya_engine_formats::object::TraderLike;
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[("pda statistics draws", |c| Box::pin(draws(c)))];

const XGA: Resolution = Resolution::new(1024, 768);

fn detail(key: &str, count: i32, points: i32) -> Detail {
    Detail {
        key: key.as_bytes().to_vec(),
        count,
        points,
        text: Vec::new(),
    }
}

async fn draws(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let fonts = assets
        .fonts(tree, &data, XGA.height)
        .map_err(|e| format!("fonts: {e}"))?;
    let mut window =
        PdaWindow::load(tree, &data, XGA, fonts).map_err(|e| format!("pda window: {e}"))?;
    let tab = window.statistics().ok_or("no statistics tab")?;
    let (textures, strings) = tab.layout().references();
    for id in &textures {
        ensure!(data.descriptions.get(id).is_some(), "texture id {id}");
    }
    for key in &strings {
        ensure!(data.strings.get(key) != key.as_str(), "string {key}");
    }
    // The player's panel (character-ratings.md 3.2): an unset-free record.
    let ratings = crate::character_ratings::Ratings::load(tree, &data.aliases, &data.system)
        .map_err(|e| format!("ratings: {e}"))?;
    let record = TraderLike {
        money: 0,
        specific_character: "actor".into(),
        trader_flags: 0,
        character_profile: "actor".into(),
        community: 0,
        rank: 0,
        reputation: 0,
        character_name: "Меченый".into(),
    };
    let mut characters = Characters::new(tree, &data);
    let icon = characters
        .specific_character("actor")
        .map_err(|e| format!("actor: {e}"))?
        .icon
        .clone();
    let character = (ratings.character(0, &record, &icon)).map_err(|e| format!("panel: {e}"))?;
    let mut sections = vec![StatisticsSection {
        key: b"stalkerkills".to_vec(),
        details: vec![
            detail("bandit_novice", 2, 10),
            detail("dolg_experienced", 1, 20),
        ],
    }];
    window.switch_to(STATISTICS_TAB);
    window.open([512.0, 384.0]);
    let mut player = StatisticsPlayer {
        character,
        sections: &mut sections,
    };
    (window.serve_statistics(&data, &mut player)).map_err(|e| format!("serve: {e}"))?;
    let s = window.state().statistics.ok_or("no statistics state")?;
    let values: Vec<&str> = s.rows.iter().map(|r| r.value.as_str()).collect();
    ensure!(values[1..] == ["40", "0", "0", "40"], "values {values:?}");
    ensure!(
        s.detail_title.as_deref() == Some(data.strings.get("st_detail_list_for_stalkerkills")),
        "detail title {:?}",
        s.detail_title
    );
    ensure!(s.details.len() == 2, "detail rows {:?}", s.details);
    ensure!(
        s.details[0].texts[1] == data.strings.get("bandit_novice"),
        "caption {:?}",
        s.details[0].texts
    );
    // The cursor rests on the third row's caption.
    let row = &s.rows[2];
    let at = [row.at[0] + 20.0, row.at[1] + 10.0];
    let mut input = Input::new();
    input.handle(Event::PointerMoved { at });
    let keys = Keys::default();
    for now in (16..=1600).step_by(16) {
        let out = window.update(Frame {
            data: &data,
            tree: cx.tree,
            info: None,
            keys: &keys,
            game_time: 0,
            now,
            global_ms: now,
            input: &input,
            paused: false,
            alive: true,
            player: None,
            tasks: None,
        });
        ensure!(!out.closed, "closed");
        input.end_frame();
    }
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: XGA,
        surface: crate::draw::Surface::screen(XGA),
        clock_ms: 1000,
    };
    let mut scene = Scene::new(XGA);
    window
        .draw(&mut ctx, &mut scene)
        .map_err(|e| format!("draw: {e}"))?;
    ensure!(
        scene.first("pda statistics detail 1 text_3 text").is_some(),
        "the detail rows drawn"
    );
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
    cx.dump("pda-statistics", XGA.width, XGA.height, &pixels);
    Ok(String::new())
}
