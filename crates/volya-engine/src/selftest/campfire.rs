// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Rookie Village campfire GPU and CPU frame-cost measurement (#1336):
//! `l01_escape` advanced 120 frames (16 ms steps) at Extreme quality settings,
//! measured without `readPixels` across `close_fire` (~1.6 m), `village_fire`
//! (~14 m looking across Rookie Village through the campfire), and
//! `village_away` (~14 m turned 180° away) on both Flat Extreme (`2868×1320`,
//! `r__supersample = 2`, Extreme's -> `2048×1866` offscreen target) and VR Stereo
//! Multiview (`2×2064×2208` `TEXTURE_2D_ARRAY`, `r__supersample = 1`; falling
//! back to `4128×2208` side-by-side `XRWebGLLayer` where the host WebGL 2
//! context lacks `OVR_multiview2` / `OCULUS_multiview`).

use std::cell::RefCell;

use super::{Context, Outcome, Problem, Run, ensure, ensure_eq, now_ms};
use crate::core::camera::Angles;
use crate::core::input::Input;
use crate::core::lights::LightSettings;
use crate::data::GameData;
use crate::level::LevelScreen;
use crate::present::Presenter;
use crate::render::gl::{Consts as C, Owner, TexFormat};
use crate::render::present::Presentation;
use crate::render::stats::{FrameStats, Part};
use crate::render::world::Filtering;
use crate::render::xr::{
    FovTangents, Pose, StereoEyeInput, TheatreQuad, XR_UI_TARGET_HEIGHT, XR_UI_TARGET_WIDTH,
    XrEyeView,
};
use crate::render::{Color, Destination, DrawList, Renderer, XrTarget};
use volya_engine_formats::level::{SSA_LOD_A, SSA_LOD_B};
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("flat Extreme: scene & viewpoints", |c| {
        Box::pin(flat_step(c, 0))
    }),
    ("flat Extreme: close_fire (effects on)", |c| {
        Box::pin(flat_step(c, 1))
    }),
    ("flat Extreme: close_fire (effects off)", |c| {
        Box::pin(flat_step(c, 2))
    }),
    ("flat Extreme: close_fire (fire delta)", |c| {
        Box::pin(flat_step(c, 3))
    }),
    ("flat Extreme: village_fire (effects on)", |c| {
        Box::pin(flat_step(c, 4))
    }),
    ("flat Extreme: village_fire (effects off)", |c| {
        Box::pin(flat_step(c, 5))
    }),
    ("flat Extreme: village_fire (fire delta)", |c| {
        Box::pin(flat_step(c, 6))
    }),
    ("flat Extreme: village_away (effects on)", |c| {
        Box::pin(flat_step(c, 7))
    }),
    ("VR stereo: scene & mode", |c| Box::pin(vr_step(c, 0))),
    ("VR stereo: close_fire (effects on)", |c| {
        Box::pin(vr_step(c, 1))
    }),
    ("VR stereo: close_fire (effects off)", |c| {
        Box::pin(vr_step(c, 2))
    }),
    ("VR stereo: close_fire (fire delta)", |c| {
        Box::pin(vr_step(c, 3))
    }),
    ("VR stereo: village_fire (effects on)", |c| {
        Box::pin(vr_step(c, 4))
    }),
    ("VR stereo: village_fire (effects off)", |c| {
        Box::pin(vr_step(c, 5))
    }),
    ("VR stereo: village_fire (fire delta)", |c| {
        Box::pin(vr_step(c, 6))
    }),
    ("VR stereo: village_away (effects on)", |c| {
        Box::pin(vr_step(c, 7))
    }),
];

const REPORT_LINES: usize = 8;

thread_local! {
    static FLAT_LINES: RefCell<Option<[String; REPORT_LINES]>> = const { RefCell::new(None) };
    static VR_LINES: RefCell<Option<[String; REPORT_LINES]>> = const { RefCell::new(None) };
}

const FLAT_SIZE: Resolution = Resolution::new(2868, 1320);
const VR_EYE_SIZE: (u32, u32) = (2064, 2208);
const VR_IPD_M: f32 = 0.064;

/// `r__supersample` as `rspec_extreme` and the shipped `user.ltx` set it
/// (docs/behavior/options-screens.md): at 2868 × 1320 the target is
/// 2048 × 1866 (frame-presentation.md 1.1).
const EXTREME_SUPERSAMPLE: u32 = 2;
const EXTREME_DETAIL_DENSITY: f32 = 0.2;
const EXTREME_WIND: f32 = 0.5;
const EXTREME_VIS_DISTANCE: f32 = 1.5;
const EXTREME_GEOMETRY_LOD: f32 = 1.2;
const EXTREME_GLOWS_PER_FRAME: u32 = 32;
const EXTREME_FILTERING: Filtering = Filtering {
    anisotropy: 16,
    mip_bias: 0.0,
};

/// A point beside the Rookie Village campfire (`esc_lager1`'s record's position).
const VILLAGE_ANCHOR_XZ: [f32; 2] = [-209.067, -132.083];
const EYE_HEIGHT_M: f32 = 1.53;
const CLOSE_DIST_M: f32 = 1.6;
const VILLAGE_DIST_M: f32 = 14.0;

const STEADY_STATE_STEPS: u64 = 120;
const WARMUP_FRAMES: usize = 20;
const BURST_FRAMES: usize = 100;
const TIMER_FRAMES: usize = 30;

#[derive(Clone, Copy)]
struct Viewpoint {
    name: &'static str,
    eye: [f32; 3],
    angles: Angles,
    measure_off: bool,
}

struct CaseMetrics {
    view: &'static str,
    effects_on: bool,
    wall_ms: f64,
    gpu_ms: Option<f64>,
    passes: Vec<(&'static str, f64)>,
    encode_ms: f64,
    stats: FrameStats,
    particle_sprites: usize,
    particle_vb_bytes: u64,
    target: Option<((u32, u32), bool)>,
}

struct PreparedBenchmark {
    screen: LevelScreen,
    now: u64,
    fire_name: String,
    fire_pos: [f32; 3],
    fire_particles: usize,
    views: [Viewpoint; 3],
}

async fn flat_step(cx: &Context<'_>, index: usize) -> Outcome {
    if index == 0 || FLAT_LINES.with(|c| c.borrow().is_none()) {
        let lines = measure_flat_extreme(cx).await?;
        FLAT_LINES.with(|c| *c.borrow_mut() = Some(lines));
    }
    let out = FLAT_LINES.with(|c| {
        let borrow = c.borrow();
        borrow.as_ref().map(|l| l[index].clone())
    });
    if index + 1 == REPORT_LINES {
        FLAT_LINES.with(|c| *c.borrow_mut() = None);
    }
    out.ok_or_else(|| Problem::Fail("missing flat Extreme report line".into()))
}

async fn vr_step(cx: &Context<'_>, index: usize) -> Outcome {
    if index == 0 || VR_LINES.with(|c| c.borrow().is_none()) {
        let lines = measure_vr_multiview(cx).await?;
        VR_LINES.with(|c| *c.borrow_mut() = Some(lines));
    }
    let out = VR_LINES.with(|c| {
        let borrow = c.borrow();
        borrow.as_ref().map(|l| l[index].clone())
    });
    if index + 1 == REPORT_LINES {
        VR_LINES.with(|c| *c.borrow_mut() = None);
    }
    out.ok_or_else(|| Problem::Fail("missing VR stereo report line".into()))
}

fn wrap_pi(mut a: f32) -> f32 {
    while a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    while a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

fn clear_sight(
    collision: &crate::core::collision::CollisionWorld,
    from: [f32; 3],
    to: [f32; 3],
    end_margin: f32,
) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= end_margin + 0.05 {
        return true;
    }
    let dir = [d[0] / len, d[1] / len, d[2] / len];
    !collision.ray_hits(from, dir, len - end_margin)
}

fn prepare_benchmark(cx: &Context<'_>) -> Result<PreparedBenchmark, Problem> {
    let tree = cx.tree;
    let data = GameData::read(tree, cx.root, FLAT_SIZE).map_err(|e| format!("game data: {e}"))?;
    let mut screen = LevelScreen::load(tree, &data, 0).map_err(|e| format!("level: {e}"))?;

    let light_settings = LightSettings::from_statuses(Some("on"), Some("150."), None);
    screen.set_light_settings(light_settings, EXTREME_GLOWS_PER_FRAME);
    screen.set_detail_settings(EXTREME_DETAIL_DENSITY, EXTREME_WIND);
    screen.set_vis_distance(EXTREME_VIS_DISTANCE);
    screen.set_geometry_lod(EXTREME_GEOMETRY_LOD, SSA_LOD_A, SSA_LOD_B);
    screen.set_view_size(FLAT_SIZE);
    screen.set_supersample(EXTREME_SUPERSAMPLE);

    let flames: Vec<_> = screen
        .zones_report()
        .zones
        .into_iter()
        .filter(|z| z.section == "zone_flame_small")
        .collect();
    ensure_eq!(flames.len(), 11, "l01_escape zone_flame_small count");

    let fire = flames
        .into_iter()
        .min_by(|a, b| {
            let da =
                (a.position[0] - VILLAGE_ANCHOR_XZ[0]).hypot(a.position[2] - VILLAGE_ANCHOR_XZ[1]);
            let db =
                (b.position[0] - VILLAGE_ANCHOR_XZ[0]).hypot(b.position[2] - VILLAGE_ANCHOR_XZ[1]);
            da.total_cmp(&db)
        })
        .ok_or("Rookie Village zone_flame_small")?;
    let [fx, fy, fz] = fire.position;
    ensure!(
        (-225.0..-190.0).contains(&fx) && (-155.0..-115.0).contains(&fz),
        "unexpected Rookie Village campfire coordinates: {} at {:?}",
        fire.name,
        fire.position
    );

    // Pick a deterministic outdoor axis through the Rookie Village campfire
    // with unobstructed line-of-sight at both 1.6 m and 14.0 m and the richest
    // village view behind the fire.
    let mut best: Option<(usize, f32, [f32; 3], [f32; 3])> = None;
    for k in 0..32u32 {
        let yaw = k as f32 * std::f32::consts::TAU / 32.0;
        let (sx, cz_cos) = yaw.sin_cos();
        let (cx, cz) = (fx - CLOSE_DIST_M * sx, fz - CLOSE_DIST_M * cz_cos);
        let (vx, vz) = (fx - VILLAGE_DIST_M * sx, fz - VILLAGE_DIST_M * cz_cos);
        let (cg, vg) = {
            let c = screen.collision();
            let Some((cg, _)) = c.floor_below(cx, cz, fy + 4.0, fy - 4.0) else {
                continue;
            };
            let Some((vg, _)) = c.floor_below(vx, vz, fy + 6.0, fy - 6.0) else {
                continue;
            };
            if (cg - fy).abs() > 2.5 || (vg - fy).abs() > 4.5 {
                continue;
            }
            let close_eye = [cx, cg + EYE_HEIGHT_M, cz];
            let village_eye = [vx, vg + EYE_HEIGHT_M, vz];
            let flame_aim = [fx, fy + 0.65, fz];
            if c.ray_hits(close_eye, [0.0, 1.0, 0.0], 30.0)
                || c.ray_hits(village_eye, [0.0, 1.0, 0.0], 30.0)
                || !clear_sight(c, close_eye, flame_aim, 0.35)
                || !clear_sight(c, village_eye, flame_aim, 0.75)
            {
                continue;
            }
            (cg, vg)
        };
        let close_eye = [cx, cg + EYE_HEIGHT_M, cz];
        let village_eye = [vx, vg + EYE_HEIGHT_M, vz];
        let pitch = ((village_eye[1] - (fy + 0.55)) / VILLAGE_DIST_M).atan();
        screen.set_camera(
            village_eye,
            Angles {
                yaw,
                pitch,
                roll: 0.0,
            },
        );
        let draws = screen.state().draws;
        if best.is_none_or(|b| draws > b.0) {
            best = Some((draws, yaw, close_eye, village_eye));
        }
    }
    let (_, yaw, close_eye, village_eye) =
        best.ok_or("no unobstructed outdoor village viewpoint around campfire")?;

    let close_angles = Angles {
        yaw,
        pitch: ((close_eye[1] - (fy + 0.45)) / CLOSE_DIST_M).atan(),
        roll: 0.0,
    };
    let village_angles = Angles {
        yaw,
        pitch: ((village_eye[1] - (fy + 0.55)) / VILLAGE_DIST_M).atan(),
        roll: 0.0,
    };
    let away_angles = Angles {
        yaw: wrap_pi(yaw + std::f32::consts::PI),
        pitch: 0.05,
        roll: 0.0,
    };

    // Advance 120 frames (16 ms steps = 1,920 ms) so all zones, campfire
    // particle group members, stalkers, lamps, and detail caches reach steady
    // state.
    let mut now = 0u64;
    let _ = screen.scene(FLAT_SIZE);
    for step in 1..=STEADY_STATE_STEPS {
        now = 16 * step;
        screen.set_camera(close_eye, close_angles);
        screen.update(now, &Input::new());
    }
    let _ = screen.scene(FLAT_SIZE);
    for _ in 0..3 {
        now += 16;
        screen.paused(now);
        let _ = screen.scene(FLAT_SIZE);
    }

    let fire_state = screen
        .zones_report()
        .zones
        .into_iter()
        .find(|z| z.id == fire.id)
        .ok_or("Rookie Village campfire vanished")?;
    ensure!(
        fire_state.playing && fire_state.particles > 0,
        "Rookie Village campfire {} not active after {} steps: playing={}, particles={}",
        fire_state.name,
        STEADY_STATE_STEPS,
        fire_state.playing,
        fire_state.particles
    );

    let views = [
        Viewpoint {
            name: "close_fire",
            eye: close_eye,
            angles: close_angles,
            measure_off: true,
        },
        Viewpoint {
            name: "village_fire",
            eye: village_eye,
            angles: village_angles,
            measure_off: true,
        },
        Viewpoint {
            name: "village_away",
            eye: village_eye,
            angles: away_angles,
            measure_off: false,
        },
    ];

    Ok(PreparedBenchmark {
        screen,
        now,
        fire_name: fire_state.name,
        fire_pos: fire_state.position,
        fire_particles: fire_state.particles,
        views,
    })
}

fn vr_stage_rig(
    pitch: f32,
    multiview: bool,
) -> (Pose, [StereoEyeInput; 2], TheatreQuad, [XrEyeView; 2]) {
    let (sp, cp) = (pitch * 0.5).sin_cos();
    let head = Pose {
        position: [0.0, 0.0, 0.0],
        orientation: [sp, 0.0, 0.0, cp],
    };
    let half_ipd = VR_IPD_M * 0.5;
    let right_x = if multiview { 0 } else { VR_EYE_SIZE.0 as i32 };
    let eye_inputs = [
        StereoEyeInput {
            pose: Pose {
                position: [-half_ipd, 0.0, 0.0],
                orientation: head.orientation,
            },
            fov: FovTangents {
                left: -1.25,
                right: 1.05,
                up: 1.10,
                down: -1.25,
            },
            viewport: [0, 0, VR_EYE_SIZE.0 as i32, VR_EYE_SIZE.1 as i32],
        },
        StereoEyeInput {
            pose: Pose {
                position: [half_ipd, 0.0, 0.0],
                orientation: head.orientation,
            },
            fov: FovTangents {
                left: -1.05,
                right: 1.25,
                up: 1.10,
                down: -1.25,
            },
            viewport: [right_x, 0, VR_EYE_SIZE.0 as i32, VR_EYE_SIZE.1 as i32],
        },
    ];
    let quad = TheatreQuad::anchor(head);
    let xr_views = eye_inputs.map(XrEyeView::from_input);
    (head, eye_inputs, quad, xr_views)
}

async fn run_bursts(
    r: &mut Renderer,
    list: &DrawList,
    view: &'static str,
    effects_on: bool,
    mut draw_one: impl FnMut(&mut Renderer, &DrawList),
) -> Result<CaseMetrics, Problem> {
    r.set_gpu_timing(false);
    for _ in 0..WARMUP_FRAMES {
        draw_one(r, list);
    }
    r.sync_gpu().await;

    r.take_frame_stats();
    draw_one(r, list);
    let stats = r.take_frame_stats();
    let (particle_sprites, particle_vb_bytes) = r.last_particle_upload();
    let target = r.presentation_target();
    r.sync_gpu().await;

    let t0 = now_ms();
    for _ in 0..BURST_FRAMES {
        draw_one(r, list);
    }
    let encode_total_ms = now_ms() - t0;
    r.sync_gpu().await;
    let wall_total_ms = now_ms() - t0;
    let encode_ms = encode_total_ms / BURST_FRAMES as f64;
    let wall_ms = wall_total_ms / BURST_FRAMES as f64;
    ensure_eq!(
        r.gl().context().get_error(),
        C::NO_ERROR,
        "WebGL error after untimed burst ({view} fx={effects_on})"
    );

    let (gpu_ms, passes) = if r.can_time_gpu() {
        r.set_gpu_timing(true);
        ensure_eq!(
            r.gl().context().get_error(),
            C::NO_ERROR,
            "WebGL error after set_gpu_timing(true) ({view})"
        );
        for _ in 0..TIMER_FRAMES {
            draw_one(r, list);
        }
        ensure_eq!(
            r.gl().context().get_error(),
            C::NO_ERROR,
            "WebGL error after timed draws ({view})"
        );
        r.sync_gpu().await;
        let frame_times = r.take_gpu_times();
        let raw_passes = r.take_gpu_pass_times();
        ensure_eq!(
            r.gl().context().get_error(),
            C::NO_ERROR,
            "WebGL error after take_gpu_times ({view})"
        );
        r.set_gpu_timing(false);

        let frames_n = frame_times.len();
        let mean_gpu = (frames_n > 0).then(|| frame_times.iter().sum::<f64>() / frames_n as f64);
        let mut agg: Vec<(&'static str, f64)> = Vec::new();
        if frames_n > 0 {
            for (name, ms) in raw_passes {
                match agg.iter_mut().find(|p| p.0 == name) {
                    Some(p) => p.1 += ms,
                    None => agg.push((name, ms)),
                }
            }
            for p in &mut agg {
                p.1 /= frames_n as f64;
            }
        }
        (mean_gpu, agg)
    } else {
        (None, Vec::new())
    };

    Ok(CaseMetrics {
        view,
        effects_on,
        wall_ms,
        gpu_ms,
        passes,
        encode_ms,
        stats,
        particle_sprites,
        particle_vb_bytes,
        target,
    })
}

fn format_case(m: &CaseMetrics) -> String {
    let t = m.stats.total();
    let p_part = m.stats.part(Part::Particles);
    let s_part = m.stats.part(Part::Screen);
    let w0 = m.stats.part(Part::WorldEarly).draws + m.stats.part(Part::WorldLate).draws;
    let det = m.stats.part(Part::Details).draws;
    let lgt = m.stats.part(Part::Lights).draws;

    let gpu_str = match m.gpu_ms {
        Some(ms) => {
            let pass_str: Vec<String> = m
                .passes
                .iter()
                .map(|(n, v)| format!("{n}={v:.2}"))
                .collect();
            format!("gpu={ms:.2}ms ({})", pass_str.join("+"))
        }
        None => "gpu=n/a".into(),
    };
    let tgt_str = match m.target {
        Some(((w, h), true)) => format!("offscreen={w}x{h}"),
        _ => "direct".into(),
    };
    let _ = m.effects_on;
    let _ = m.view;
    format!(
        "wall={:.2}ms {gpu_str} encode={:.2}ms draws={} (world={w0} det={det} lgt={lgt} \
         particles={}/{}p screen={}/{}p) pipes={} bg={} buf={} passes={} ({tgt_str}) \
         sprites={} vb={}B",
        m.wall_ms,
        m.encode_ms,
        t.draws,
        p_part.draws,
        p_part.pipelines,
        s_part.draws,
        s_part.pipelines,
        t.pipelines,
        t.bind_groups,
        t.buffers,
        m.stats.passes,
        m.particle_sprites,
        m.particle_vb_bytes,
    )
}

fn format_delta(on: &CaseMetrics, off: &CaseMetrics) -> String {
    let d_wall = on.wall_ms - off.wall_ms;
    let d_enc = on.encode_ms - off.encode_ms;
    let d_draws = on.stats.total().draws as i64 - off.stats.total().draws as i64;
    let d_passes = on.stats.passes as i64 - off.stats.passes as i64;
    let d_sprites = on.particle_sprites as i64 - off.particle_sprites as i64;
    let d_vb = on.particle_vb_bytes as i64 - off.particle_vb_bytes as i64;
    let gpu_delta = match (on.gpu_ms, off.gpu_ms) {
        (Some(a), Some(b)) => format!("fire_delta_gpu={:+.2}ms", a - b),
        _ => "fire_delta_gpu=n/a".into(),
    };
    format!(
        "fire_delta_wall={d_wall:+.2}ms {gpu_delta} encode={d_enc:+.2}ms draws={d_draws:+} \
         passes={d_passes:+} sprites={d_sprites:+} vb={d_vb:+}B",
    )
}

fn header_summary(prep: &PreparedBenchmark) -> String {
    let [fx, fy, fz] = prep.fire_pos;
    let v_str: Vec<String> = prep
        .views
        .iter()
        .map(|v| {
            format!(
                "{}@({:.1},{:.1},{:.1} yaw={:.2} pitch={:.2})",
                v.name, v.eye[0], v.eye[1], v.eye[2], v.angles.yaw, v.angles.pitch
            )
        })
        .collect();
    format!(
        "fire={}({fx:.1},{fy:.1},{fz:.1} {}p) views=[{}]",
        prep.fire_name,
        prep.fire_particles,
        v_str.join(", "),
    )
}

async fn measure_flat_extreme(cx: &Context<'_>) -> Result<[String; REPORT_LINES], Problem> {
    let mut prep = prepare_benchmark(cx)?;
    let tree = cx.tree;
    let mut r = cx.renderer();
    let _ = r.gl().context().get_error();
    let prev_canvas = r.set_canvas_size(FLAT_SIZE.width, FLAT_SIZE.height);
    if prev_canvas.is_some() {
        ensure_eq!(
            (
                r.gl().context().drawing_buffer_width() as u32,
                r.gl().context().drawing_buffer_height() as u32,
            ),
            (FLAT_SIZE.width, FLAT_SIZE.height),
            "flat Extreme backing canvas size"
        );
    }

    let result = async {
        let mut presenter = Presenter::new();
        let mut items = Vec::with_capacity(REPORT_LINES);
        items.push(format!(
            "2868x1320 ss=2 (offscreen=2048x1866) timer_query={} {}",
            r.can_time_gpu(),
            header_summary(&prep),
        ));
        let presentation = Presentation {
            supersample: EXTREME_SUPERSAMPLE,
            frame_time: 0.016,
            ..Default::default()
        };

        for vp in prep.views {
            let variants: &[bool] = if vp.measure_off {
                &[true, false]
            } else {
                &[true]
            };
            let mut on_metrics: Option<CaseMetrics> = None;
            for &effects_on in variants {
                prep.screen.set_stereo_view(None);
                prep.screen.set_view_size(FLAT_SIZE);
                prep.screen.set_supersample(EXTREME_SUPERSAMPLE);
                prep.screen.set_effects_drawn(effects_on);
                prep.screen.set_camera(vp.eye, vp.angles);
                let _ = prep.screen.scene(FLAT_SIZE);
                for _ in 0..3 {
                    prep.now += 16;
                    prep.screen.paused(prep.now);
                    let _ = prep.screen.scene(FLAT_SIZE);
                }

                let mut scene = prep.screen.scene(FLAT_SIZE);
                scene.presentation = presentation;
                scene.filtering = EXTREME_FILTERING;
                scene.geometry_lod = EXTREME_GEOMETRY_LOD;
                let list = presenter.draw_list(&mut r, tree, &scene, prep.now);
                let errors = presenter.take_errors();
                ensure!(errors.is_empty(), "presenter errors: {errors:?}");
                ensure_eq!(
                    r.gl().context().get_error(),
                    C::NO_ERROR,
                    "WebGL error after draw_list ({})",
                    vp.name
                );

                let dst = Destination::Canvas((FLAT_SIZE.width, FLAT_SIZE.height));
                let size = (FLAT_SIZE.width, FLAT_SIZE.height);
                let metrics = run_bursts(&mut r, &list, vp.name, effects_on, |r, l| {
                    r.render_scaled(&dst, l, Color::BLACK, size);
                })
                .await?;
                ensure_eq!(
                    r.gl().context().get_error(),
                    C::NO_ERROR,
                    "WebGL error after bursts ({} fx={})",
                    vp.name,
                    effects_on
                );

                ensure_eq!(
                    metrics.target,
                    Some(((2048, 1866), true)),
                    "flat Extreme ss=2 offscreen target"
                );
                if effects_on && vp.name != "village_away" {
                    ensure!(
                        metrics.particle_sprites > 0 && metrics.particle_vb_bytes > 0,
                        "{} effects=on must upload campfire sprites",
                        vp.name
                    );
                }
                items.push(format_case(&metrics));
                if effects_on {
                    on_metrics = Some(metrics);
                } else if let Some(on) = &on_metrics {
                    items.push(format_delta(on, &metrics));
                }
            }
        }

        let gl_err = r.gl().context().get_error();
        ensure_eq!(gl_err, C::NO_ERROR, "WebGL error after flat Extreme");
        items
            .try_into()
            .map_err(|_| Problem::Fail("flat report line count mismatch".into()))
    }
    .await;

    if let Some((w, h)) = prev_canvas {
        r.set_canvas_size(w, h);
    }
    result
}

async fn measure_vr_multiview(cx: &Context<'_>) -> Result<[String; REPORT_LINES], Problem> {
    let mut r = cx.renderer();
    let _ = r.gl().context().get_error();
    r.set_multiview_enabled(true);
    r.set_xr_oversample(1.0);
    let mv_mode = r.multiview_mode();
    let has_mv = mv_mode.is_some();

    let mut prep = prepare_benchmark(cx)?;
    let tree = cx.tree;
    let max_tex = r.max_texture_size();
    let xr_swapchain = has_mv.then(|| {
        r.gl().owning(Owner::Targets, || {
            r.gl()
                .texture_array(TexFormat::Rgba8, VR_EYE_SIZE.0, VR_EYE_SIZE.1, 1, 2)
        })
    });

    // When the host WebGL 2 context lacks `OCULUS_multiview` / `OVR_multiview2`
    // (macOS ANGLE Metal; `docs/architecture/vr.md`), measure the `2×2064×2208`
    // (`4128×2208` side-by-side) `XRWebGLLayer` stereo path so VR numbers are
    // still reported on headless desktop Chrome.
    let sbs_size = ((VR_EYE_SIZE.0 * 2).min(max_tex), VR_EYE_SIZE.1.min(max_tex));
    let sbs_layer = if !has_mv {
        let raw = r.gl().context();
        let color = raw.create_texture().ok_or("no VR fallback color texture")?;
        raw.bind_texture(C::TEXTURE_2D, Some(&color));
        raw.tex_storage_2d(
            C::TEXTURE_2D,
            1,
            C::RGBA8,
            sbs_size.0 as i32,
            sbs_size.1 as i32,
        );
        let depth = raw.create_texture().ok_or("no VR fallback depth texture")?;
        raw.bind_texture(C::TEXTURE_2D, Some(&depth));
        raw.tex_storage_2d(
            C::TEXTURE_2D,
            1,
            C::DEPTH_COMPONENT24,
            sbs_size.0 as i32,
            sbs_size.1 as i32,
        );
        let fb = raw
            .create_framebuffer()
            .ok_or("no VR fallback framebuffer")?;
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&fb));
        raw.framebuffer_texture_2d(
            C::DRAW_FRAMEBUFFER,
            C::COLOR_ATTACHMENT0,
            C::TEXTURE_2D,
            Some(&color),
            0,
        );
        raw.framebuffer_texture_2d(
            C::DRAW_FRAMEBUFFER,
            C::DEPTH_ATTACHMENT,
            C::TEXTURE_2D,
            Some(&depth),
            0,
        );
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        r.gl().reset_state();
        Some((fb, color, depth))
    } else {
        None
    };

    let xr_ui_res = Resolution::new(
        XR_UI_TARGET_WIDTH.min(max_tex),
        XR_UI_TARGET_HEIGHT.min(max_tex),
    );
    let vr_eye_res = Resolution::new(VR_EYE_SIZE.0, VR_EYE_SIZE.1);
    let presentation = Presentation {
        supersample: 1,
        frame_time: 0.016,
        ..Default::default()
    };

    let result = async {
        let mut presenter = Presenter::new();
        let mode_label = match mv_mode {
            Some(m) => m.name().to_owned(),
            None => format!(
                "sbs_fallback({}x{} no_multiview_ext)",
                sbs_size.0, sbs_size.1
            ),
        };
        let mut items = Vec::with_capacity(REPORT_LINES);
        items.push(format!(
            "2x{}x{} mode={} timer_query={} {}",
            VR_EYE_SIZE.0,
            VR_EYE_SIZE.1,
            mode_label,
            r.can_time_gpu(),
            header_summary(&prep),
        ));

        for vp in prep.views {
            let variants: &[bool] = if vp.measure_off {
                &[true, false]
            } else {
                &[true]
            };
            let (head, eye_inputs, quad, xr_views) = vr_stage_rig(vp.angles.pitch, has_mv);
            let mut on_metrics: Option<CaseMetrics> = None;

            for &effects_on in variants {
                prep.screen.set_stereo_view(None);
                prep.screen.set_view_size(vr_eye_res);
                prep.screen.set_supersample(1);
                prep.screen.set_effects_drawn(effects_on);
                prep.screen.set_camera(
                    vp.eye,
                    Angles {
                        yaw: vp.angles.yaw,
                        pitch: vp.angles.pitch,
                        roll: 0.0,
                    },
                );
                prep.screen.set_stereo_view(Some((head, eye_inputs)));
                let _ = prep.screen.scene(xr_ui_res);
                for _ in 0..3 {
                    prep.now += 16;
                    prep.screen.paused(prep.now);
                    let _ = prep.screen.scene(xr_ui_res);
                }

                let mut scene = prep.screen.scene(xr_ui_res);
                scene.presentation = presentation;
                scene.filtering = EXTREME_FILTERING;
                scene.geometry_lod = EXTREME_GEOMETRY_LOD;
                ensure!(
                    scene.world.as_ref().and_then(|w| w.stereo).is_some(),
                    "VR scene must carry stereo eye views"
                );
                let list = presenter.draw_list(&mut r, tree, &scene, prep.now);
                let errors = presenter.take_errors();
                ensure!(errors.is_empty(), "presenter errors: {errors:?}");

                let metrics = if let Some(arr) = &xr_swapchain {
                    let swapchain_tex = arr.raw();
                    run_bursts(&mut r, &list, vp.name, effects_on, |r, l| {
                        r.render_xr(
                            XrTarget::TextureArray(swapchain_tex, VR_EYE_SIZE),
                            l,
                            Color::BLACK,
                            &quad,
                            &xr_views,
                            None,
                        );
                    })
                    .await?
                } else {
                    let (fb, _, _) = sbs_layer.as_ref().expect("sbs fallback");
                    run_bursts(&mut r, &list, vp.name, effects_on, |r, l| {
                        r.render_xr(
                            XrTarget::Framebuffer(fb, sbs_size),
                            l,
                            Color::BLACK,
                            &quad,
                            &xr_views,
                            None,
                        );
                    })
                    .await?
                };

                ensure_eq!(
                    r.gl().context().get_error(),
                    C::NO_ERROR,
                    "WebGL error after VR bursts ({} fx={})",
                    vp.name,
                    effects_on
                );
                if effects_on && vp.name != "village_away" {
                    ensure!(
                        metrics.particle_sprites > 0 && metrics.particle_vb_bytes > 0,
                        "VR {} effects=on must upload campfire sprites",
                        vp.name
                    );
                }
                items.push(format_case(&metrics));
                if effects_on {
                    on_metrics = Some(metrics);
                } else if let Some(on) = &on_metrics {
                    items.push(format_delta(on, &metrics));
                }
            }
        }

        let gl_err = r.gl().context().get_error();
        ensure_eq!(gl_err, C::NO_ERROR, "WebGL error after VR stereo");
        items
            .try_into()
            .map_err(|_| Problem::Fail("VR report line count mismatch".into()))
    }
    .await;

    if let Some((fb, color, depth)) = sbs_layer {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&fb));
        raw.delete_texture(Some(&depth));
        raw.delete_texture(Some(&color));
        r.gl().reset_state();
    }
    result
}
