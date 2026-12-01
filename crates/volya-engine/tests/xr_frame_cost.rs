// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Deterministic release-mode (`-c opt`) native benchmark of sustained 90 Hz
//! (`11 ms`) `xr_frame` `LevelScreen` CPU on `l01_escape` at the Rookie Village
//! `village_fire` stereo XR viewpoint (#1347).
//!
//! Measures `vis_distance = 1.0` and `1.5` (`detail_density = 0.2`) under both
//! stationary headset pose and natural 6DoF headset micro-tracking, warming up
//! 120 frames and timing 300 frames broken down by sub-phase (`details`,
//! `visibility.camera_pass`, `visibility.dynamic_items`,
//! `visibility.lights_finish`, `physics.shells_frame`,
//! `physics.player_and_world`, `physics.crosshair`, `poses`, `particles`,
//! `simulation`, `scene`, and total `LevelScreen` frame), plus heap
//! allocations per frame. Skips when `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]
#![allow(unsafe_code)]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::alloc::{GlobalAlloc, Layout};
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Instant;

use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata, Subscriber};
use volya_engine::core::camera::Angles;
use volya_engine::core::collision::CollisionWorld;
use volya_engine::core::input::Input;
use volya_engine::core::lights::LightSettings;
use volya_engine::core::memory_manager::MemoryManager;
use volya_engine::core::vfs::{StdVfs, Vfs, db::DbVfs};
use volya_engine::data::GameData;
use volya_engine::level::LevelScreen;
use volya_engine::render::xr::{
    FovTangents, Pose, StereoEyeInput, XR_UI_TARGET_HEIGHT, XR_UI_TARGET_WIDTH,
};
use volya_engine_formats::level::{SSA_LOD_A, SSA_LOD_B};
use volya_engine_formats::ui::Resolution;

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { MemoryManager.alloc(layout) };
        if !p.is_null() {
            ALLOCS.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { MemoryManager.dealloc(p, layout) };
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let q = unsafe { MemoryManager.realloc(p, layout, size) };
        if !q.is_null() && size > layout.size() {
            ALLOCS.fetch_add(1, Relaxed);
            ALLOC_BYTES.fetch_add(size - layout.size(), Relaxed);
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const FLAT_SIZE: Resolution = Resolution::new(2868, 1320);
const VR_EYE_SIZE: (u32, u32) = (2064, 2208);
const VR_IPD_M: f32 = 0.064;
const DETAIL_DENSITY: f32 = 0.2;
const WIND: f32 = 0.5;
const GEOMETRY_LOD: f32 = 1.2;
const GLOWS_PER_FRAME: u32 = 32;

const VILLAGE_ANCHOR_XZ: [f32; 2] = [-209.067, -132.083];
const EYE_HEIGHT_M: f32 = 1.53;
const CLOSE_DIST_M: f32 = 1.6;
const VILLAGE_DIST_M: f32 = 14.0;

const WARMUP_FRAMES: u64 = 120;
const TIMED_FRAMES: usize = 300;
const STEP_MS: u64 = 11;

const TRACKED_SPANS: &[&str] = &[
    "engine.details",
    "details.update",
    "details.select",
    "engine.visibility",
    "visibility.lights_prepare",
    "visibility.camera_pass",
    "camera_pass.occlusion_draw",
    "camera_pass.traverse",
    "camera_pass.static_visuals",
    "visibility.dynamic_items",
    "dynamic.static_draws",
    "dynamic.gather_sort",
    "dynamic.items_loop",
    "dynamic.projected",
    "visibility.lights_finish",
    "engine.physics",
    "physics.shells_frame",
    "physics.player_and_world",
    "physics.crosshair",
    "engine.poses",
    "engine.particles",
    "engine.simulation",
    "level.sky_rays",
];

struct SpanBenchState {
    recording: bool,
    frame_sums_ns: [u64; TRACKED_SPANS.len()],
    total_allocs: [usize; TRACKED_SPANS.len()],
    samples_us: Vec<Vec<f64>>,
    active: Vec<(usize, Instant, usize)>,
    slots: Vec<Option<usize>>,
}

impl SpanBenchState {
    fn new() -> Self {
        Self {
            recording: false,
            frame_sums_ns: [0; TRACKED_SPANS.len()],
            total_allocs: [0; TRACKED_SPANS.len()],
            samples_us: (0..TRACKED_SPANS.len())
                .map(|_| Vec::with_capacity(TIMED_FRAMES))
                .collect(),
            active: Vec::with_capacity(16),
            slots: vec![None; 64],
        }
    }

    fn reset(&mut self) {
        self.recording = false;
        self.frame_sums_ns = [0; TRACKED_SPANS.len()];
        self.total_allocs = [0; TRACKED_SPANS.len()];
        for s in &mut self.samples_us {
            s.clear();
        }
        self.active.clear();
    }

    fn begin_frame(&mut self) {
        self.frame_sums_ns = [0; TRACKED_SPANS.len()];
    }

    fn end_frame(&mut self) {
        if self.recording {
            for (i, &ns) in self.frame_sums_ns.iter().enumerate() {
                self.samples_us[i].push(ns as f64 / 1000.0);
            }
        }
    }
}

thread_local! {
    static BENCH: RefCell<SpanBenchState> = RefCell::new(SpanBenchState::new());
}

struct BenchSubscriber {
    next_id: AtomicU64,
}

impl BenchSubscriber {
    const fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
        }
    }
}

impl Subscriber for BenchSubscriber {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if metadata.is_span()
            && (metadata.target().starts_with("volya") || metadata.target() == "bench")
            && TRACKED_SPANS.contains(&metadata.name())
        {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_span()
            && (metadata.target().starts_with("volya") || metadata.target() == "bench")
            && TRACKED_SPANS.contains(&metadata.name())
    }

    fn new_span(&self, attrs: &Attributes<'_>) -> Id {
        let name = attrs.metadata().name();
        let idx = TRACKED_SPANS.iter().position(|&n| n == name);
        let raw = self.next_id.fetch_add(1, Relaxed);
        BENCH.with(|b| {
            let mut b = b.borrow_mut();
            let slot = (raw as usize) % b.slots.len();
            b.slots[slot] = idx;
        });
        Id::from_u64(raw)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, _: &Event<'_>) {}

    fn enter(&self, span: &Id) {
        BENCH.with(|b| {
            let mut b = b.borrow_mut();
            if !b.recording {
                return;
            }
            let slot = (span.into_u64() as usize) % b.slots.len();
            if let Some(idx) = b.slots[slot] {
                b.active.push((idx, Instant::now(), ALLOCS.load(Relaxed)));
            }
        });
    }

    fn exit(&self, span: &Id) {
        BENCH.with(|b| {
            let mut b = b.borrow_mut();
            if !b.recording {
                return;
            }
            let slot = (span.into_u64() as usize) % b.slots.len();
            if let Some(idx) = b.slots[slot]
                && let Some(pos) = b.active.iter().rposition(|&(k, _, _)| k == idx)
            {
                let (_, started, allocs0) = b.active.remove(pos);
                b.frame_sums_ns[idx] += started.elapsed().as_nanos() as u64;
                b.total_allocs[idx] += ALLOCS.load(Relaxed) - allocs0;
            }
        });
    }
}

fn clear_sight(collision: &CollisionWorld, from: [f32; 3], to: [f32; 3], end_margin: f32) -> bool {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= end_margin + 0.05 {
        return true;
    }
    let dir = [d[0] / len, d[1] / len, d[2] / len];
    !collision.ray_hits(from, dir, len - end_margin)
}

fn find_village_fire_view(screen: &mut LevelScreen) -> ([f32; 3], Angles) {
    let fire = screen
        .zones_report()
        .zones
        .into_iter()
        .filter(|z| z.section == "zone_flame_small")
        .min_by(|a, b| {
            let da =
                (a.position[0] - VILLAGE_ANCHOR_XZ[0]).hypot(a.position[2] - VILLAGE_ANCHOR_XZ[1]);
            let db =
                (b.position[0] - VILLAGE_ANCHOR_XZ[0]).hypot(b.position[2] - VILLAGE_ANCHOR_XZ[1]);
            da.total_cmp(&db)
        })
        .expect("Rookie Village zone_flame_small");
    let [fx, fy, fz] = fire.position;

    let mut best: Option<(usize, f32, [f32; 3])> = None;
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
        let _ = cg;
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
        let draws = screen
            .scene(FLAT_SIZE)
            .world
            .and_then(|w| w.seen)
            .map_or(0, |s| s.items.iter().filter(|&&b| b).count());
        if best.is_none_or(|b| draws > b.0) {
            best = Some((draws, yaw, village_eye));
        }
    }
    let (_, yaw, village_eye) = best.expect("unobstructed village_fire viewpoint");
    let pitch = ((village_eye[1] - (fy + 0.55)) / VILLAGE_DIST_M).atan();
    (
        village_eye,
        Angles {
            yaw,
            pitch,
            roll: 0.0,
        },
    )
}

fn vr_stereo_pose(pitch: f32, yaw_delta: f32, pos_offset: [f32; 3]) -> (Pose, [StereoEyeInput; 2]) {
    let (sp, cp) = (pitch * 0.5).sin_cos();
    let (sy, cy) = (yaw_delta * 0.5).sin_cos();
    // q_yaw * q_pitch: (x = cy*sp, y = sy*cp, z = -sy*sp, w = cy*cp).
    let orientation = [cy * sp, sy * cp, -sy * sp, cy * cp];
    let head = Pose {
        position: pos_offset,
        orientation,
    };
    let half_ipd = VR_IPD_M * 0.5;
    let [rx, ry, rz] = head.right();
    let eyes = [
        StereoEyeInput {
            pose: Pose {
                position: [
                    pos_offset[0] - half_ipd * rx,
                    pos_offset[1] - half_ipd * ry,
                    pos_offset[2] - half_ipd * rz,
                ],
                orientation,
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
                position: [
                    pos_offset[0] + half_ipd * rx,
                    pos_offset[1] + half_ipd * ry,
                    pos_offset[2] + half_ipd * rz,
                ],
                orientation,
            },
            fov: FovTangents {
                left: -1.05,
                right: 1.25,
                up: 1.10,
                down: -1.25,
            },
            viewport: [0, 0, VR_EYE_SIZE.0 as i32, VR_EYE_SIZE.1 as i32],
        },
    ];
    (head, eyes)
}

fn stats(samples: &[f64]) -> (f64, f64, f64, f64, f64) {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let mean = sorted.iter().sum::<f64>() / n as f64;
    (
        mean,
        sorted[n / 2],
        sorted[n * 95 / 100],
        sorted[n * 99 / 100],
        sorted[n - 1],
    )
}

fn run_case(tree: &dyn Vfs, data: &GameData, vis_distance: f32, head_tracking: bool) {
    let mut screen = LevelScreen::load(tree, data, 0).unwrap();
    let light_settings = LightSettings::from_statuses(Some("on"), Some("150."), None);
    screen.set_light_settings(light_settings, GLOWS_PER_FRAME);
    screen.set_detail_settings(DETAIL_DENSITY, WIND);
    screen.set_vis_distance(vis_distance);
    screen.set_geometry_lod(GEOMETRY_LOD, SSA_LOD_A, SSA_LOD_B);
    screen.set_view_size(Resolution::new(VR_EYE_SIZE.0, VR_EYE_SIZE.1));
    screen.set_supersample(1);

    let (village_eye, village_angles) = find_village_fire_view(&mut screen);
    screen.set_camera(village_eye, village_angles);
    let (head0, eyes0) = vr_stereo_pose(village_angles.pitch, 0.0, [0.0; 3]);
    screen.set_stereo_view(Some((head0, eyes0)));

    let xr_ui_res = Resolution::new(XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT);
    let input = Input::new();
    let mut now = 0u64;

    // Warm up 120 frames at 11 ms (90 Hz) at the Rookie Village stereo viewpoint.
    for step in 1..=WARMUP_FRAMES {
        now = step * STEP_MS;
        if head_tracking {
            let phase = step as f32 * 0.07;
            let (s, c) = phase.sin_cos();
            let (head, eyes) = vr_stereo_pose(
                village_angles.pitch + 0.002 * s,
                0.003 * c,
                [0.0025 * s, 0.0015 * c, 0.002 * c],
            );
            screen.set_stereo_view(Some((head, eyes)));
        }
        screen.update(now, &input);
        let scene = screen.scene(xr_ui_res);
        drop(scene);
    }

    let subscriber = BenchSubscriber::new();
    let mut update_us = Vec::with_capacity(TIMED_FRAMES);
    let mut scene_us = Vec::with_capacity(TIMED_FRAMES);
    let mut total_us = Vec::with_capacity(TIMED_FRAMES);
    let mut total_allocs = 0usize;
    let mut total_alloc_bytes = 0usize;
    let mut max_allocs = 0usize;
    let mut static_drawn = 0usize;
    let mut dynamic_drawn = 0usize;
    let mut detail_instances = 0usize;

    tracing::subscriber::with_default(subscriber, || {
        BENCH.with(|b| {
            let mut b = b.borrow_mut();
            b.reset();
            b.recording = true;
        });

        for frame_idx in 0..TIMED_FRAMES {
            now += STEP_MS;
            if head_tracking {
                let phase = (WARMUP_FRAMES as usize + frame_idx + 1) as f32 * 0.07;
                let (s, c) = phase.sin_cos();
                let (head, eyes) = vr_stereo_pose(
                    village_angles.pitch + 0.002 * s,
                    0.003 * c,
                    [0.0025 * s, 0.0015 * c, 0.002 * c],
                );
                screen.set_stereo_view(Some((head, eyes)));
            }

            BENCH.with(|b| b.borrow_mut().begin_frame());
            let allocs0 = ALLOCS.load(Relaxed);
            let bytes0 = ALLOC_BYTES.load(Relaxed);

            let t0 = Instant::now();
            screen.update(now, &input);
            let t1 = Instant::now();
            let scene = screen.scene(xr_ui_res);
            let t2 = Instant::now();

            if frame_idx + 1 == TIMED_FRAMES
                && let Some(w) = &scene.world
            {
                if let Some(seen) = &w.seen {
                    static_drawn = seen.items.iter().filter(|&&b| b).count();
                    dynamic_drawn = seen.objects.iter().filter(|&&b| b).count();
                }
                if let Some(det) = &w.details {
                    detail_instances = det.frame.instances.len();
                }
            }
            drop(scene);

            let da = ALLOCS.load(Relaxed) - allocs0;
            let db = ALLOC_BYTES.load(Relaxed) - bytes0;
            total_allocs += da;
            total_alloc_bytes += db;
            max_allocs = max_allocs.max(da);

            BENCH.with(|b| b.borrow_mut().end_frame());
            update_us.push((t1 - t0).as_secs_f64() * 1e6);
            scene_us.push((t2 - t1).as_secs_f64() * 1e6);
            total_us.push((t2 - t0).as_secs_f64() * 1e6);
        }

        BENCH.with(|b| b.borrow_mut().recording = false);
    });

    let state = screen.state();
    let active_shells = state.physics.active;
    let total_shells = state.physics.shells;

    let label = if head_tracking {
        "6dof_tracking"
    } else {
        "stationary"
    };
    let (tot_mean, tot_p50, tot_p95, tot_p99, tot_max) = stats(&total_us);
    let (upd_mean, upd_p50, upd_p95, upd_p99, upd_max) = stats(&update_us);
    let (scn_mean, scn_p50, scn_p95, scn_p99, scn_max) = stats(&scene_us);

    eprintln!(
        "\n=== l01_escape Rookie Village XR CPU ({label}, vis_distance={vis_distance:.1}, detail_density={DETAIL_DENSITY:.1}, {TIMED_FRAMES} frames @ {STEP_MS} ms) ==="
    );
    eprintln!(
        "  eye=({:.2}, {:.2}, {:.2}) static_draws={static_drawn} dynamic_objs={dynamic_drawn} detail_insts={detail_instances} shells={active_shells}/{total_shells} online={}",
        state.eye[0], state.eye[1], state.eye[2], state.objects.online,
    );
    eprintln!(
        "  allocs/frame: mean {:.1} ({:.1} KB/frame), max {max_allocs}",
        total_allocs as f64 / TIMED_FRAMES as f64,
        total_alloc_bytes as f64 / TIMED_FRAMES as f64 / 1024.0,
    );
    eprintln!(
        "  {:<28} {:>9} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "phase", "mean µs", "p50 µs", "p95 µs", "p99 µs", "max µs", "allocs/f"
    );
    eprintln!(
        "  {:<28} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
        "TOTAL LevelScreen frame",
        tot_mean,
        tot_p50,
        tot_p95,
        tot_p99,
        tot_max,
        total_allocs as f64 / TIMED_FRAMES as f64
    );
    eprintln!(
        "  {:<28} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
        "LevelScreen::update", upd_mean, upd_p50, upd_p95, upd_p99, upd_max
    );
    BENCH.with(|b| {
        let b = b.borrow();
        for (i, &name) in TRACKED_SPANS.iter().enumerate() {
            let (m, p50, p95, p99, mx) = stats(&b.samples_us[i]);
            eprintln!(
                "    {:<26} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
                name,
                m,
                p50,
                p95,
                p99,
                mx,
                b.total_allocs[i] as f64 / TIMED_FRAMES as f64
            );
        }
    });
    eprintln!(
        "  {:<28} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}",
        "LevelScreen::scene", scn_mean, scn_p50, scn_p95, scn_p99, scn_max
    );
}

#[test]
fn l01_escape_rookie_village_xr_frame_cpu() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let data = GameData::read(&tree, None, FLAT_SIZE).unwrap();

    for vis_distance in [1.0f32, 1.5] {
        for head_tracking in [false, true] {
            run_case(&tree, &data, vis_distance, head_tracking);
        }
    }
}
