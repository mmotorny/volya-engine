// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Render checks for the on-screen HUD touch controls and console key strip on
//! `<canvas>` from game data (`#1327`).

use super::title_menu::{key, step};
use super::{Context, Outcome, Run, capture_scaled_with_overlay, ensure, ensure_eq, pixel};
use crate::app::{App, AppState};
use crate::core::input::{Input, Key};
use crate::data::GameData;
use crate::present::Presenter;
use crate::render::gl::Owner;
use crate::render::{Color, DrawList, Quad, Rect};
use crate::touch_art::TouchArt;
use crate::touch_controls::{
    ButtonId, EngineControlState, SafeInsets, StripOrientation, TouchControls, ViewportLayout,
    VisualViewport,
};
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[(
    "touch controls overlay draws HUD instruments from game data",
    |c| Box::pin(touch_controls_from_game_data(c)),
)];

const XGA: Resolution = Resolution::new(1024, 768);

fn count_rect_matching(
    image: &[u8],
    width: u32,
    [rx, ry, rw, rh]: [f32; 4],
    mut pred: impl FnMut([u8; 4]) -> bool,
) -> usize {
    let x0 = (rx.floor().max(0.0) as u32).min(width);
    let x1 = ((rx + rw).ceil().max(0.0) as u32).min(width);
    let height = (image.len() as u32) / (width * 4);
    let y0 = (ry.floor().max(0.0) as u32).min(height);
    let y1 = ((ry + rh).ceil().max(0.0) as u32).min(height);
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            if pred(pixel(image, width, x, y)) {
                n += 1;
            }
        }
    }
    n
}

async fn touch_controls_from_game_data(cx: &Context<'_>) -> Outcome {
    let tree = cx.tree;
    let data = GameData::load(tree, cx.root, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut gpu = cx.renderer();
    let art = TouchArt::from_game(&gpu, tree, &data);
    ensure!(
        art.is_game_art(),
        "TouchArt::from_game must report is_game_art"
    );
    ensure!(
        art.missing().is_empty(),
        "game UI textures missing from TouchArt: {:?}",
        art.missing()
    );
    ensure_eq!(
        gpu.gpu_live_of(Owner::Level).texture_bytes,
        0,
        "TouchArt must not allocate under Owner::Level"
    );
    ensure_eq!(
        gpu.gpu_live_of(Owner::Level).buffer_bytes,
        0,
        "OverlayPass must not allocate under Owner::Level"
    );

    // -----------------------------------------------------------------------
    // 1. `View::Level` at 19.5:9 widescreen (`956 × 440`, `dpr = 2.0` ->
    //    `1912 × 880` device px) with safe-area insets, sprint lock target,
    //    Crouch/Torch/NightVision active, and Use shown.
    // -----------------------------------------------------------------------
    let mut tc = TouchControls::new(true);
    tc.set_layout(ViewportLayout {
        width: 956.0,
        height: 440.0,
        dpr: 2.0,
        turned: false,
        physical_insets: SafeInsets {
            top: 0.0,
            right: 44.0,
            bottom: 21.0,
            left: 44.0,
        },
        visual_viewport: None,
    });
    tc.sync_state(
        EngineControlState {
            capture: true,
            level: true,
            crouch: true,
            sprint: true,
            torch: Some(true),
            night_vision: Some(true),
            usable: true,
            ..Default::default()
        },
        0.0,
    );
    tc.show_stick([124.0, 359.0], Some([0.0, -1.6]));

    let level_draw = tc.draw(0.0);
    ensure_eq!(level_draw.buttons.len(), 9, "all 9 level buttons shown");
    let level_overlay = art.build_overlay(&level_draw);

    let bg_tex = gpu.owning(Owner::Images, || {
        gpu.create_rgba_texture(1, 1, &[18, 22, 28, 255])
    });
    let mut level_scene = DrawList::default();
    level_scene.quads.push(Quad::new(Rect::SCREEN, &bg_tex));

    let (cw, ch) = (1912u32, 880u32);
    let base_pixels = capture_scaled_with_overlay(
        &mut gpu,
        &level_scene,
        Color::BLACK,
        (1024, 768),
        (cw, ch),
        None,
    )
    .await?;
    let hud_pixels = capture_scaled_with_overlay(
        &mut gpu,
        &level_scene,
        Color::BLACK,
        (1024, 768),
        (cw, ch),
        Some(&level_overlay),
    )
    .await?;
    cx.dump("touch-controls-level", cw, ch, &hud_pixels);

    // 4:3 letterbox in 1912 × 880 spans x = 369..1542; sidebars are pure black in `base_pixels`.
    ensure_eq!(
        pixel(&base_pixels, cw, 200, 440),
        [0, 0, 0, 255],
        "left sidebar black"
    );
    ensure_eq!(
        pixel(&base_pixels, cw, 1700, 440),
        [0, 0, 0, 255],
        "right sidebar black"
    );

    for b in &level_draw.buttons {
        let dev_rect = b.rect.map(|v| v * 2.0);
        if matches!(
            b.id,
            ButtonId::Menu
                | ButtonId::Console
                | ButtonId::Inventory
                | ButtonId::Pda
                | ButtonId::Use
                | ButtonId::Jump
        ) {
            let in_sidebar = dev_rect[0] + dev_rect[2] <= 369.0 || dev_rect[0] >= 1543.0;
            ensure!(
                in_sidebar,
                "button {:?} ({dev_rect:?}) expected in widescreen sidebar",
                b.id
            );
        }
        let lit_pixels = count_rect_matching(&hud_pixels, cw, dev_rect, |p| {
            p[0] > 45 || p[1] > 45 || p[2] > 45
        });
        ensure!(
            lit_pixels > 200,
            "button {:?} drew too few HUD pixels ({lit_pixels})",
            b.id
        );
        if b.active {
            let teal_pixels = count_rect_matching(&hud_pixels, cw, dev_rect, |p| {
                p[1] > p[0].saturating_add(25) && p[2] > p[0].saturating_add(15)
            });
            ensure!(
                teal_pixels > 80,
                "active toggle {:?} missing bright teal pixels ({teal_pixels})",
                b.id
            );
        }
    }

    let stick = level_draw.stick.as_ref().ok_or("missing level stick")?;
    let stick_rect = [
        (stick.centre[0] - stick.radius) * 2.0,
        (stick.centre[1] - stick.radius) * 2.0,
        stick.radius * 4.0,
        stick.radius * 4.0,
    ];
    let stick_lit = count_rect_matching(&hud_pixels, cw, stick_rect, |p| p[1] > 40 || p[0] > 40);
    ensure!(
        stick_lit > 800,
        "stick base/segments drew too few pixels ({stick_lit})"
    );

    let lock = stick.sprint_lock.as_ref().ok_or("missing sprint lock")?;
    let lock_rect = [
        (lock.target_centre[0] - lock.target_size * 0.5) * 2.0,
        (lock.target_centre[1] - lock.target_size * 0.5) * 2.0,
        lock.target_size * 2.0,
        lock.target_size * 2.0,
    ];
    let lock_teal = count_rect_matching(&hud_pixels, cw, lock_rect, |p| p[1] > 60 && p[2] > 50);
    ensure!(
        lock_teal > 60,
        "sprint lock target missing spot/figure pixels ({lock_teal})"
    );

    // -----------------------------------------------------------------------
    // 2. Console open over the title menu: landscape (`console_lift > 0`) and
    //    upright portrait (`turned = true`, rotated strip, `console_lift == 0`).
    // -----------------------------------------------------------------------
    let mut app = App::new(data).map_err(|e| format!("app: {e}"))?;
    let mut input = Input::new();
    for &t in &[1000.0, 3500.0] {
        step(&mut app, &mut input, t);
    }
    key(&mut input, Key::Escape);
    step(&mut app, &mut input, 3600.0);
    key(&mut input, Key::Enter);
    step(&mut app, &mut input, 3700.0);
    key(&mut input, Key::Escape);
    key(&mut input, Key::Escape);
    for &t in &[4000.0, 6000.0] {
        step(&mut app, &mut input, t);
    }
    key(&mut input, Key::Escape);
    for &t in &[7000.0, 12_000.0, 12_600.0] {
        step(&mut app, &mut input, t);
    }
    ensure!(
        matches!(app.state(), AppState::Menu { .. }),
        "not in title menu"
    );
    app.exec("bind console kGRAVE");
    key(&mut input, Key::Grave);
    step(&mut app, &mut input, 13_100.0);
    ensure!(app.console_open(), "console did not open");

    let scene = app.scene(tree, XGA).map_err(|e| format!("scene: {e}"))?;
    let mut presenter = Presenter::new();
    let console_list = presenter.draw_list(&mut gpu, tree, &scene, app.clock());

    // 2a. Landscape with on-screen keyboard (`visual_viewport.height = 220` in `956 × 440`):
    //     `console_lift = 44.0` CSS px (`88.0` device px).
    tc.set_layout(ViewportLayout {
        width: 956.0,
        height: 440.0,
        dpr: 2.0,
        turned: false,
        physical_insets: SafeInsets::default(),
        visual_viewport: Some(VisualViewport {
            offset_left: 0.0,
            offset_top: 0.0,
            width: 956.0,
            height: 220.0,
        }),
    });
    tc.sync_state(
        EngineControlState::from_app(&app, true, false, true, false),
        13_100.0,
    );
    tc.set_preview_strip_key_down(Some(Key::Tab));
    let land_draw = tc.draw(13_100.0);
    ensure_eq!(land_draw.console_lift, 44.0, "landscape console_lift");
    let land_overlay = art.build_overlay(&land_draw);
    ensure_eq!(
        land_overlay.console_lift_px,
        88.0,
        "landscape console_lift_px"
    );

    let unlifted_console = capture_scaled_with_overlay(
        &mut gpu,
        &console_list,
        Color::BLACK,
        (1024, 768),
        (cw, ch),
        None,
    )
    .await?;
    let lifted_console = capture_scaled_with_overlay(
        &mut gpu,
        &console_list,
        Color::BLACK,
        (1024, 768),
        (cw, ch),
        Some(&land_overlay),
    )
    .await?;
    cx.dump("touch-controls-console-landscape", cw, ch, &lifted_console);

    // Unlifted prompt blue glyphs sit in `y = 410..438`; lifted by 88 px they move to `y = 322..350`.
    let is_prompt_blue = |p: [u8; 4]| p[2] > 140 && p[0] < 120;
    let blue_unlifted = count_rect_matching(
        &unlifted_console,
        cw,
        [380.0, 410.0, 400.0, 28.0],
        is_prompt_blue,
    );
    let blue_lifted = count_rect_matching(
        &lifted_console,
        cw,
        [380.0, 322.0, 400.0, 28.0],
        is_prompt_blue,
    );
    ensure!(
        blue_unlifted > 20 && blue_lifted > 20,
        "console prompt did not shift upward by 88 px (unlifted {blue_unlifted}, lifted {blue_lifted})"
    );

    let land_strip = land_draw
        .console_strip
        .as_ref()
        .ok_or("missing landscape strip")?;
    ensure_eq!(land_strip.orientation, StripOrientation::Upright);
    for k in &land_strip.keys {
        let cap_dev = k.cap_rect.map(|v| v * 2.0);
        let label_bright = count_rect_matching(&lifted_console, cw, cap_dev, |p| {
            p[0] > 135 && p[1] > 135 && p[2] > 135
        });
        ensure!(
            label_bright > 40,
            "landscape key {} ({:?}) missing bright rim/label pixels ({label_bright})",
            k.label,
            cap_dev
        );
    }

    // 2b. Upright portrait (`852 × 393`, `dpr = 2.0`, `turned = true`):
    //     rotated `-90°` CCW key strip, `console_lift == 0.0`.
    let (pw, ph) = (1704u32, 786u32);
    tc.set_layout(ViewportLayout {
        width: 852.0,
        height: 393.0,
        dpr: 2.0,
        turned: true,
        physical_insets: SafeInsets::default(),
        visual_viewport: Some(VisualViewport {
            offset_left: 0.0,
            offset_top: 0.0,
            width: 393.0,
            height: 520.0,
        }),
    });
    tc.sync_state(
        EngineControlState::from_app(&app, true, false, true, false),
        13_100.0,
    );
    let port_draw = tc.draw(13_100.0);
    ensure_eq!(
        port_draw.console_lift,
        0.0,
        "portrait console_lift must be 0"
    );
    let port_strip = port_draw
        .console_strip
        .as_ref()
        .ok_or("missing portrait strip")?;
    ensure_eq!(
        port_strip.orientation,
        StripOrientation::TurnedCounterClockwise
    );
    let port_overlay = art.build_overlay(&port_draw);
    let port_pixels = capture_scaled_with_overlay(
        &mut gpu,
        &console_list,
        Color::BLACK,
        (1024, 768),
        (pw, ph),
        Some(&port_overlay),
    )
    .await?;
    cx.dump("touch-controls-console-portrait", pw, ph, &port_pixels);

    for k in &port_strip.keys {
        let cap_dev = k.cap_rect.map(|v| v * 2.0);
        ensure!(
            cap_dev[3] > cap_dev[2],
            "portrait keycap {} should be vertical in canvas space: {cap_dev:?}",
            k.label
        );
        // Inner label region (inset past the 3 px border) must contain bright glyph pixels.
        let inner = [
            cap_dev[0] + 6.0,
            cap_dev[1] + 6.0,
            (cap_dev[2] - 12.0).max(2.0),
            (cap_dev[3] - 12.0).max(2.0),
        ];
        let label_px = count_rect_matching(&port_pixels, pw, inner, |p| {
            p[0] > 120 && p[1] > 120 && p[2] > 120
        });
        ensure!(
            label_px > 20,
            "portrait rotated key {} missing inner label pixels ({label_px})",
            k.label
        );
    }

    ensure_eq!(
        gpu.gpu_live_of(Owner::Level).texture_bytes,
        0,
        "Owner::Level texture_bytes stayed 0 after all overlay passes"
    );
    Ok(format!(
        "palette teal={:?} grey={:?}, {} level primitives",
        art.palette().teal,
        art.palette().grey,
        level_overlay.primitives.len()
    ))
}
