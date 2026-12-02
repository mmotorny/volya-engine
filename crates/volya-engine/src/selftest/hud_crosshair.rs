// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The HUD's cross (docs/behavior/hud-crosshair.md 5) drawn on synthetic
//! settings, no game data: section 7's first example at 1024 × 768, the
//! cross settled at 14.04 pixels, in red. Each line lights exactly the
//! pixels its quad covers and nothing beside them. Frame `hud-crosshair`.

use super::{Context, Outcome, Run, capture, ensure};
use crate::core::camera::Mat4;
use crate::core::weapons::dispersion;
use crate::hud_crosshair::{Cross, CursorSettings, RED};
use crate::present::Presenter;
use crate::scene::Scene;
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[("the crosshair's cross lights its pixels", |c| {
    Box::pin(cross_lights_its_pixels(c))
})];

const XGA: Resolution = Resolution::new(1024, 768);

/// The shipped `[hud_cursor]`'s values (1.1), written here.
const SETTINGS: CursorSettings = CursorSettings {
    cross_length: 0.015,
    min_radius: 0.0,
    max_radius: 1.0,
    radius_lerp_speed: 0.08,
};

/// Section 7's projection (view-projection.md 2: *a*/*T* = 1.122454).
fn projection() -> Mat4 {
    let (n, z) = (0.2_f32, 100.0_f32);
    [
        [1.122_454, 0.0, 0.0, 0.0],
        [0.0, 1.5, 0.0, 0.0],
        [0.0, 0.0, z / (z - n), 1.0],
        [0.0, 0.0, -n * z / (z - n), 0.0],
    ]
}

async fn cross_lights_its_pixels(cx: &Context<'_>) -> Outcome {
    let mut cross = Cross::new(SETTINGS);
    let target = dispersion::crosshair_radius(1.4_f32.to_radians(), &projection(), 1024.0);
    cross.set_target(target);
    for _ in 0..30 {
        let mut scratch = Scene::new(XGA);
        cross.draw(&mut scratch, 1024, 768, RED);
        cross.step(1024, 1.0 / 60.0);
    }
    ensure!(cross.current() == cross.target(), "not settled");
    let mut scene = Scene::new(XGA);
    cross.draw(&mut scene, 1024, 768, RED);
    let mut gpu = cx.renderer();
    let mut presenter = Presenter::new();
    let list = presenter.draw_list(&mut gpu, cx.tree, &scene, 0);
    let pixels = capture(&mut gpu, &list, 1024, 768).await?;
    let errors = presenter.take_errors();
    ensure!(errors.is_empty(), "{errors:?}");
    cx.dump("hud-crosshair", 1024, 768, &pixels);
    let at = |x: u32, y: u32| -> [u8; 3] {
        let p = &pixels[((y * 1024 + x) * 4) as usize..][..3];
        [p[0], p[1], p[2]]
    };
    let red = |p: [u8; 3]| p[0] > 200 && p[1] < 40 && p[2] < 40;
    // 5.1, with the lines' pixels by the diamond-exit rule: columns and
    // rows inclusive.
    let lines: [(u32, u32, u32, u32); 5] = [
        (513, 513, 398, 412),
        (513, 513, 356, 370),
        (527, 541, 384, 384),
        (484, 498, 384, 384),
        (512, 512, 384, 384),
    ];
    let lit = |x: u32, y: u32| {
        (lines.iter()).any(|&(x0, x1, y0, y1)| (x0..=x1).contains(&x) && (y0..=y1).contains(&y))
    };
    let mut wrong = Vec::new();
    let mut count = 0;
    for y in 340..430 {
        for x in 470..560 {
            let p = at(x, y);
            if lit(x, y) {
                count += 1;
                if !red(p) {
                    wrong.push((x, y, p));
                }
            } else if p.iter().any(|&c| c > 40) {
                wrong.push((x, y, p));
            }
        }
    }
    ensure!(
        wrong.is_empty(),
        "{} wrong pixels: {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(8)]
    );
    Ok(format!(
        "radius {target:.2}; {count} red pixels, none beside them"
    ))
}
