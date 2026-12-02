// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Frame presentation (once in `tests/presentation.rs`, which keeps
//! section 5's verification facts): the first level's start view drawn
//! through the supersampled target, against the same view at
//! `r__supersample` 1, with frame times, and the start view drawn with the
//! level's screen effects against the identity
//! (docs/behavior/frame-presentation.md). Frames `supersample` and
//! `screen-effect`.

use super::{Context, Outcome, Run, capture, ensure, ensure_eq, now_ms};
use crate::data::GameData;
use crate::level::LevelScreen;
use crate::present::Presenter;
use crate::render::present::{EffectValues, Presentation};
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("start view supersampled", |c| {
        Box::pin(start_view_supersampled(c))
    }),
    ("the level hands over its screen effects", |c| {
        Box::pin(screen_effects_handed_over(c))
    }),
];

const SIZE: Resolution = Resolution::new(1024, 768);

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let se: f64 = a
        .chunks(4)
        .zip(b.chunks(4))
        .flat_map(|(x, y)| (0..3).map(move |c| (f64::from(x[c]) - f64::from(y[c])).powi(2)))
        .sum();
    10.0 * (255.0f64.powi(2) / (se / (a.len() / 4 * 3) as f64)).log10()
}

/// The start view at r__supersample 2 against 1.
pub async fn start_view_supersampled(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, SIZE).map_err(|e| format!("game data: {e}"))?;
    let mut screen = LevelScreen::load(tree, &data, 0).map_err(|e| format!("level: {e}"))?;
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let mut frames = Vec::new();
    let mut notes = Vec::new();
    for supersample in [1, 2] {
        screen.set_supersample(supersample);
        let mut scene = screen.scene(SIZE);
        scene.presentation = Presentation {
            supersample,
            ..Default::default()
        };
        let list = presenter.draw_list(&mut r, tree, &scene, 0);
        capture(&mut r, &list, SIZE.width, SIZE.height).await?;
        let start = now_ms();
        const FRAMES: u32 = 10;
        let mut pixels = Vec::new();
        for _ in 0..FRAMES {
            let list = presenter.draw_list(&mut r, tree, &scene, 0);
            pixels = capture(&mut r, &list, SIZE.width, SIZE.height).await?;
        }
        let time = (now_ms() - start) / f64::from(FRAMES);
        let target = r.presentation_target();
        notes.push(format!(
            "r__supersample {supersample}: target {target:?}, {time:.1} ms per frame with \
             readback"
        ));
        // At 1 the frame goes through the target only after a distortion
        // pass (3.1): the start view has the level's distorting effect.
        let want = if supersample == 1 {
            (1024, 768)
        } else {
            (1448, 1086)
        };
        ensure_eq!(target.map(|t| t.0), Some(want));
        ensure!(supersample == 1 || target.is_some_and(|t| t.1));
        frames.push(pixels);
    }
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    cx.dump("supersample", SIZE.width, SIZE.height, &frames[1]);
    // The same picture, resampled: close, not equal.
    let q = psnr(&frames[0], &frames[1]);
    notes.push(format!("PSNR of r__supersample 2 against 1: {q:.1} dB"));
    ensure!(q > 22.0 && frames[0] != frames[1], "{q:.1} dB");
    Ok(notes.join("; "))
}

/// The start view with the level's screen effects set to color_base 0.25
/// (byte 64), against the identity (byte 128): the set the level holds
/// is what the renderer draws with (frame-presentation.md 2.2 step 5),
/// and color_base scales the picture (3.4: out = image · base · 2), so
/// each channel is half the identity's where that one is not clamped.
/// Frame `screen-effect`.
pub async fn screen_effects_handed_over(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, SIZE).map_err(|e| format!("game data: {e}"))?;
    let mut screen = LevelScreen::load(tree, &data, 0).map_err(|e| format!("level: {e}"))?;
    screen.set_supersample(1);
    let mut r = cx.renderer();
    let mut presenter = Presenter::new();
    let mut frames = Vec::new();
    let darker = EffectValues {
        color_base: [0.25; 3],
        ..EffectValues::IDENTITY
    };
    for set in [EffectValues::IDENTITY, darker] {
        screen.set_screen_effects(set);
        let mut scene = screen.scene(SIZE);
        scene.presentation = Presentation {
            supersample: 1,
            ..Default::default()
        };
        let list = presenter.draw_list(&mut r, tree, &scene, 0);
        frames.push(capture(&mut r, &list, SIZE.width, SIZE.height).await?);
    }
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    cx.dump("screen-effect", SIZE.width, SIZE.height, &frames[1]);
    let (mut compared, mut off, mut worst) = (0u64, 0u64, 0i32);
    for (a, b) in frames[0].chunks(4).zip(frames[1].chunks(4)) {
        for c in 0..3 {
            if a[c] >= 250 {
                continue;
            }
            compared += 1;
            let d = (i32::from(b[c]) - (i32::from(a[c]) + 1) / 2).abs();
            worst = worst.max(d);
            if d > 2 {
                off += 1;
            }
        }
    }
    ensure!(compared > 0, "no unclamped channel");
    // Rounding at 8 bits in each frame: within 2 of half for almost all.
    let share = off as f64 / compared as f64;
    ensure!(
        share < 0.001,
        "{off} of {compared} channels off by more than 2, worst {worst}"
    );
    Ok(format!(
        "{compared} channels, {off} off by more than 2, worst {worst}"
    ))
}
