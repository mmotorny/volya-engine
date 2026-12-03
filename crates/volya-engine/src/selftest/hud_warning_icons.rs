// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The HUD's warning column (docs/behavior/hud-warning-icons.md) built
//! from the game's layout and thresholds and drawn for synthetic values
//! that show the five measured icons: each is drawn in its place of section
//! 5, tinted by its colour of 4.2 (no blue; the red icon without green, the
//! green ones without red), nothing beside them, the column's last unit
//! column clipped. Frames `hud-warning-icons` at 1024 × 768 and
//! `hud-warning-icons-16` on a wide screen (`maingame_16.xml`).

use super::{Context, Outcome, Run, capture, ensure};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::hud_warning_icons::{Column, Icon, Layout, Thresholds};
use crate::present::Presenter;
use crate::scene::Scene;
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("the warning column draws its icons in place", |c| {
        Box::pin(draws(c, Resolution::new(1024, 768), "hud-warning-icons"))
    }),
    ("the warning column draws on a wide screen", |c| {
        Box::pin(draws(c, Resolution::new(1366, 768), "hud-warning-icons-16"))
    }),
];

/// The values *v* (4.1), in the measured icons' order: a weapon of
/// condition 0.45 (green), radiation 1 (red), total bleeding 0.5, satiety
/// 0.5 (green) and psy health 0.7 (green).
const VALUES: [f32; 5] = [0.55, 1.0, 0.5, 0.5, 0.3];

async fn draws(cx: &Context<'_>, res: Resolution, frame: &str) -> Outcome {
    let tree = cx.tree;
    let data = GameData::read(tree, None, res).map_err(|e| format!("game data: {e}"))?;
    let mut assets = Assets::default();
    let mut ctx = Ctx {
        tree,
        data: &data,
        assets: &mut assets,
        resolution: res,
        surface: crate::draw::Surface::screen(res),
        clock_ms: 1000,
    };
    let layout = Layout::load(&ctx, res).map_err(|e| format!("layout: {e}"))?;
    let thresholds = Thresholds::read(&data.system).map_err(|e| format!("thresholds: {e}"))?;
    let mut column = Column::new(thresholds);
    column
        .update(5, VALUES, false)
        .map_err(|e| format!("update: {e}"))?;
    ensure!(
        column.shown() == Icon::MEASURED,
        "shown {:?}",
        column.shown()
    );
    let mut scene = Scene::new(res);
    (layout.draw(&mut ctx, &mut scene, &column)).map_err(|e| format!("draw: {e}"))?;
    let mut gpu = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut gpu, tree, &scene, 1000);
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    let (w, h) = (res.width, res.height);
    let pixels = capture(&mut gpu, &list, w, h).await?;
    cx.dump(frame, w, h, &pixels);
    let at = |x: u32, y: u32| -> [u8; 3] {
        let p = &pixels[((y * w + x) * 4) as usize..][..3];
        [p[0], p[1], p[2]]
    };
    // Each icon's pixels: its UI rectangle mapped to the screen and cut by
    // the column's (5).
    let (sx, sy) = res.scale();
    let column_rect = layout.rect();
    let right = ((column_rect.x + column_rect.width) * sx).floor() as u32;
    let boxes: Vec<(Icon, [u32; 4])> = (layout.places(column.shown()).into_iter())
        .map(|(icon, r)| {
            let x0 = (r.x * sx).floor() as u32;
            let y0 = (r.y * sy).floor() as u32;
            let x1 = (((r.x + r.width) * sx).floor() as u32).min(right);
            let y1 = ((r.y + r.height) * sy).floor() as u32;
            (icon, [x0, y0, x1, y1])
        })
        .collect();
    let lit = |p: [u8; 3]| p.iter().any(|&c| c > 24);
    let mut report = Vec::new();
    for (icon, [x0, y0, x1, y1]) in &boxes {
        let mut count = 0;
        for y in *y0..*y1 {
            for x in *x0..*x1 {
                let p = at(x, y);
                ensure!(p[2] <= 8, "{icon:?} blue at ({x}, {y}): {p:?}");
                match icon {
                    Icon::Radiation => ensure!(p[1] <= 8, "{icon:?} green at ({x}, {y}): {p:?}"),
                    Icon::Weapon | Icon::Hunger | Icon::PsyHealth => {
                        ensure!(p[0] <= 8, "{icon:?} red at ({x}, {y}): {p:?}")
                    }
                    _ => {}
                }
                if lit(p) {
                    count += 1;
                }
            }
        }
        ensure!(count > 0, "{icon:?} draws nothing");
        report.push(format!("{icon:?} {count}"));
    }
    // Nothing beside the icons (a pixel's margin for the scaled edges),
    // nor from the column's right edge on.
    let inside = |x: u32, y: u32| {
        x < right
            && (boxes.iter()).any(|(_, [x0, y0, x1, y1])| {
                (x0 - 1..x1 + 1).contains(&x) && (y0 - 1..y1 + 1).contains(&y)
            })
    };
    let x_from = ((column_rect.x - 40.0) * sx) as u32;
    let mut wrong = Vec::new();
    for y in 0..h {
        for x in x_from..w {
            let p = at(x, y);
            if lit(p) && !inside(x, y) {
                wrong.push((x, y, p));
            }
        }
    }
    ensure!(
        wrong.is_empty(),
        "{} pixels lit beside the icons: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    Ok(report.join(", "))
}
