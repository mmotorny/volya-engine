// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A sequence's picture item (docs/behavior/hud-tutorials.md 3) drawn with
//! the game's data and synthetic content: a picture of an interface
//! texture with a text over it, in the game's fonts. Frame `sequence` at
//! 1024 × 768.

use std::sync::Arc;

use super::{Context, Outcome, Run, capture, ensure};
use crate::audio::Silent;
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::present::Presenter;
use crate::scene::Scene;
use crate::sequences::{Host, LAYER_PICTURE, LAYER_TEXT, Sequences};
use volya_engine_formats::lanims::ColourAnimations;
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[("sequence picture item draws", |c| Box::pin(draws(c)))];

const SEQUENCE: &str = r#"<w><s><item><length_sec>10</length_sec><main_wnd>
<auto_static start_time="0" length_sec="10" x="100" y="100" width="300" height="100" stretch="1">
  <texture x="0" y="470" width="157" height="48">ui\ui_common</texture>
  <text font="letterica18" r="255" g="255" b="255" a="255">A sequence's text.\nIts second line.</text>
</auto_static></main_wnd></item></s></w>"#;

/// A host that asks nothing of an app.
struct NoApp;

impl Host for NoApp {
    fn clock_paused(&self) -> bool {
        false
    }
    fn set_clock_paused(&mut self, _: bool) {}
    fn pause_sounds(&mut self, _: bool) {}
    fn place_cursor(&mut self, _: [f32; 2]) {}
    fn pda_section(&mut self, _: &str) {}
    fn close_pda(&mut self) {}
    fn windows_open(&self) -> Option<bool> {
        None
    }
    fn item_stopped(&mut self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn action(&mut self, _: &str) -> Option<usize> {
        None
    }
    fn action_key(&self, _: Option<usize>) -> u16 {
        0
    }
}

async fn draws(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let res = Resolution::new(1024, 768);
    let mut data = GameData::read(tree, None, res).map_err(|e| format!("game data: {e}"))?;
    let doc = volya_engine_formats::xml::parse(SEQUENCE.as_bytes())
        .map_err(|e| format!("sequence: {e}"))?;
    data.tutorials = Arc::new(doc);
    let mut sequences = Sequences::new();
    let (audio, host) = (&mut Silent, &mut NoApp);
    (sequences.start(b"s", tree, &data, 0, audio, host)).map_err(|e| format!("start: {e}"))?;
    sequences.frame(&data, 500, audio, host)?;
    let mut assets = Assets::default();
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: res,
        surface: crate::draw::Surface::screen(res),
        clock_ms: 500,
    };
    let mut scene = Scene::new(res);
    (sequences.draw(&mut ctx, &mut scene, &ColourAnimations::default()))
        .map_err(|e| format!("draw: {e}"))?;
    ensure!(
        scene.first(&format!("{LAYER_PICTURE} 0")).is_some(),
        "the picture"
    );
    let glyphs = (scene.sprites.iter())
        .filter(|s| s.layer == format!("{LAYER_TEXT} 0"))
        .count();
    ensure!(glyphs > 20, "the text's glyphs: {glyphs}");
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut r, tree, &scene, 500);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let pixels = capture(&mut r, &list, res.width, res.height).await?;
    // The picture covers (100, 100) … (400, 200), and nothing else is
    // drawn.
    let at = |x: usize, y: usize| pixels[(y * res.width as usize + x) * 4..][..3].to_vec();
    let outside = at(600, 500);
    let drawn = (100..400).any(|x| (100..200).any(|y| at(x, y) != outside));
    ensure!(drawn, "the picture and its text drawn over {outside:?}");
    cx.dump("sequence", res.width, res.height, &pixels);
    Ok(String::new())
}
