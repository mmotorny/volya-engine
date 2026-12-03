// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-zoom.md on synthetic weapons and configurations.

use std::collections::BTreeMap;

use super::*;
use crate::character::inventory::ItemConfig;
use crate::weapons::hand::RELOAD;
use crate::weapons::{AmmoBox, Cycle, FireFrame, WeaponMotions};
use volya_engine_formats::ltx;

const INERTIA: &str = "[zoom_inertion_effector]\ncamera_move_epsilon = 0.03\ndisp_min = 0\n\
    speed_min = 0\nzoom_aim_disp_k = 0\nzoom_aim_speed_k = 0\ndelta_time = 2000\n";

const HUD: &str = "[w_hud]\nzoom_offset = -0.1, 0.02, -0.1\nzoom_rotate_x = 0.001\n\
    zoom_rotate_y = 0.02\ngrenade_normal_zoom_offset = -0.2, 0.01, 0\n\
    grenade_normal_zoom_rotate_x = 0\ngrenade_normal_zoom_rotate_y = 0.01\n";

/// Weapon section `[w]` of class `class` with `extra` lines, its hud
/// section, a scope addon and the inertia section.
fn system(class: &str, extra: &str) -> crate::config::Config {
    let text = format!(
        "[w]\nclass = {class}\ninv_weight = 1\nhud = w_hud\nsilencer_status = 0\n{extra}\n\
         [scope]\nscope_zoom_factor = 30\nscope_texture = wpn\\scope_a\n{HUD}{INERTIA}"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

fn read(class: &str, extra: &str) -> io::Result<ZoomConfig> {
    let system = system(class, extra);
    let item = ItemConfig::read(&system, "w").unwrap();
    ZoomConfig::read(&system, &item, WeaponKind::of(class).unwrap())
}

const RIFLE: &str = "zoom_enabled = true\nscope_status = 2\nscope_name = scope\n\
    scope_zoom_factor = 50\ngrenade_launcher_status = 2";

#[test]
fn zoom_enabled_has_no_default() {
    let e = read("WP_LR300", "scope_status = 0\ngrenade_launcher_status = 0").unwrap_err();
    assert!(e.to_string().contains("zoom_enabled"), "{e}");
}

/// 3.1: the sight factor is the weapon's own `scope_zoom_factor` without a
/// fitted scope; an attached scope gives the scope's (fov 22.5).
#[test]
fn the_zoom_factor_with_and_without_a_scope() {
    let z = read("WP_AK74", RIFLE).unwrap();
    assert_eq!(z.zoom_factor(0), 50.0);
    assert_eq!(z.zoom_factor(ADDON_SCOPE), 30.0);
    assert_eq!(z.sight_factor(ADDON_SCOPE), SIGHT_FACTOR);
    let z = read(
        "WP_SVD",
        "zoom_enabled = true\nscope_status = 1\nscope_zoom_factor = 15\nscope_texture = s\n\
         grenade_launcher_status = 0",
    )
    .unwrap();
    assert_eq!(z.zoom_factor(0), 15.0);
    let z = read(
        "WP_LR300",
        "zoom_enabled = true\nscope_status = 0\nscope_zoom_factor = 55\ngrenade_launcher_status = 0",
    )
    .unwrap();
    assert_eq!(
        (z.zoom_factor(ADDON_SCOPE), z.scope_factor(0)),
        (55.0, None)
    );
    // `zoom_enabled` false: `ironsight_zoom_factor`, else 50.
    let z = read(
        "WP_KNIFE",
        "zoom_enabled = false\nscope_status = 0\ngrenade_launcher_status = 0",
    )
    .unwrap();
    assert_eq!(
        (z.zoom_factor(0), z.aim, z.inertia),
        (SIGHT_FACTOR, None, None)
    );
    let z = read(
        "WP_KNIFE",
        "zoom_enabled = false\nscope_status = 0\ngrenade_launcher_status = 0\n\
         ironsight_zoom_factor = 40",
    )
    .unwrap();
    assert_eq!(z.zoom_factor(0), 40.0);
}

/// 6: the unprefixed keys, and `grenade_normal_` for a launcher-capable
/// rifle with launcher status 2 and the launcher attached.
#[test]
fn the_aim_offsets_follow_the_launcher() {
    let z = read("WP_AK74", RIFLE).unwrap();
    let plain = AimOffset {
        offset: [-0.1, 0.02, -0.1],
        rotate_x: 0.001,
        rotate_y: 0.02,
    };
    assert_eq!(z.aim_offset(0), Some(&plain));
    assert_eq!(
        z.aim_offset(ADDON_LAUNCHER).unwrap().offset,
        [-0.2, 0.01, 0.0]
    );
    assert_eq!(z.rotate_time, ROTATE_TIME);
    // Another kind does not read the prefixed keys.
    let z = read("WP_LR300", RIFLE).unwrap();
    assert_eq!(z.aim_offset(ADDON_LAUNCHER), Some(&plain));
    // A missing aim key is an error.
    let system = ltx::parse(
        format!(
            "[w]\nclass = WP_LR300\ninv_weight = 1\nhud = h\nsilencer_status = 0\n{RIFLE}\n\
             [scope]\nscope_zoom_factor = 30\nscope_texture = s\n[h]\nzoom_offset = 0, 0, 0\nzoom_rotate_x = 0\n\
             zoom_rotate_time = 0.5\n{INERTIA}"
        )
        .as_bytes(),
    )
    .unwrap();
    let item = ItemConfig::read(&system, "w").unwrap();
    let e = ZoomConfig::read(&system, &item, WeaponKind::Magazine).unwrap_err();
    assert!(e.to_string().contains("zoom_rotate_y"), "{e}");
}

/// 7: each key `ezi_` + key from the weapon's section when present, else
/// the inertia section's.
#[test]
fn the_inertia_keys_take_the_weapon_s_prefixed_keys() {
    let z = read(
        "WP_AK74",
        &format!("{RIFLE}\nezi_disp_min = 0.5\nezi_delta_time = 100"),
    )
    .unwrap();
    let (base, own) = z.inertia.unwrap();
    assert_eq!((base.disp_min, base.delta_time), (0.0, 2000));
    assert_eq!(
        (own.disp_min, own.delta_time, own.epsilon),
        (0.5, 100, 0.03)
    );
}

/// 3.2: `wpn_binoc`'s steps of 14 between 7.5 and 49.5.
#[test]
fn the_binoculars_zoom_steps() {
    let mut f = 7.5;
    let mut out = Vec::new();
    for _ in 0..4 {
        f = zoom_step(f, 7.5, false);
        out.push(f);
    }
    assert_eq!(out, [21.5, 35.5, 49.5, 49.5]);
    for _ in 0..4 {
        f = zoom_step(f, 7.5, true);
    }
    assert_eq!(f, 7.5);
}

/// A holder at `now` with installed addons and draws of 0.
struct Run {
    now: u32,
    addons: u8,
}

impl Run {
    fn with<R>(&self, f: impl FnOnce(&mut Holder<'_>) -> R) -> R {
        let mut boxes: Vec<AmmoBox> = Vec::new();
        f(&mut Holder {
            now: self.now,
            sprint: false,
            in_vehicle: false,
            rounds: 30,
            draw: &mut || 0,
            rand: &mut || 0,
            condition: 1.0,
            frame: FireFrame::default(),
            ammo_type: 0,
            silencer: false,
            weapon: 1,
            boxes: &mut boxes,
            addons: self.addons,
        })
    }

    fn act(&self, w: &mut Weapon, action: WeaponAction) -> bool {
        self.with(|h| w.action(action, h))
    }
}

fn motions() -> Arc<WeaponMotions> {
    let list = |name: &str| {
        vec![Cycle {
            name: name.to_owned(),
            stop_at_end: false,
            speed: 655,
            keys: 30,
        }]
    };
    let lists: BTreeMap<_, _> = [
        (("anim_idle", false), list("idle")),
        (("anim_idle_aim", false), list("idle_aim")),
    ]
    .into_iter()
    .collect();
    Arc::new(WeaponMotions::new(lists))
}

/// An idle AK-74 with the rifle's keys.
fn rifle() -> Weapon {
    let mut w = Weapon::new(WeaponKind::LauncherCapableRifle, IDLE);
    w.motions = Some(motions());
    w.set_zoom(Arc::new(read("WP_AK74", RIFLE).unwrap()), 0);
    w
}

fn played(w: &Weapon) -> &str {
    &w.played.as_ref().unwrap().motion
}

/// 2, 4, 10: zoomed while `wpn_zoom` is held; zooming in and out plays
/// idle again and adds and removes the zoom inertia.
#[test]
fn wpn_zoom_zooms_in_while_held() {
    let run = Run { now: 0, addons: 0 };
    let mut w = rifle();
    assert!(run.act(&mut w, WeaponAction::ZoomPress));
    assert!(w.zoomed && !w.hud.inertia);
    assert_eq!((w.zoom_factor, w.fov(0)), (50.0, 37.5));
    assert_eq!(played(&w), "idle_aim");
    let (base, own) = w.zoom.as_ref().unwrap().inertia.unwrap();
    assert_eq!(w.take_zoom_events(), [ZoomEvent::InertiaAdded(base, own)]);
    assert!(run.act(&mut w, WeaponAction::ZoomRelease));
    assert!(!w.zoomed && w.hud.inertia);
    assert_eq!((w.zoom_factor, w.fov(0)), (UNZOOMED, UNZOOMED));
    assert_eq!(played(&w), "idle");
    assert_eq!(w.take_zoom_events(), [ZoomEvent::InertiaRemoved]);
    // Released again: not zoomed, nothing happens, still taken.
    assert!(run.act(&mut w, WeaponAction::ZoomRelease));
    assert!(w.take_zoom_events().is_empty());
    // With the scope attached.
    let run = Run {
        now: 0,
        addons: ADDON_SCOPE,
    };
    run.act(&mut w, WeaponAction::ZoomPress);
    // view-projection.md 3.1: 67.5 while the zoom picture is in use and
    // the progress is below 1.
    assert_eq!(w.fov(ADDON_SCOPE), UNZOOMED);
    w.zoom_progress = 1.0;
    assert_eq!(w.fov(ADDON_SCOPE), 22.5);
}

/// 2: a press while busy zooms out instead of being ignored.
#[test]
fn a_press_while_busy_zooms_out() {
    let run = Run { now: 0, addons: 0 };
    let mut w = rifle();
    run.act(&mut w, WeaponAction::ZoomPress);
    w.state = RELOAD;
    w.busy = true;
    assert!(run.act(&mut w, WeaponAction::ZoomPress));
    assert!(!w.zoomed);
    assert!(run.act(&mut w, WeaponAction::ZoomPress));
    assert!(!w.zoomed);
}

/// 2: the zoom steps are taken only while zoomed, and change only the
/// binoculars' factor; with `zoom_enabled` false nothing is taken.
#[test]
fn the_zoom_steps_are_taken_while_zoomed() {
    let run = Run { now: 0, addons: 0 };
    let mut w = rifle();
    assert!(!run.act(&mut w, WeaponAction::ZoomDec));
    run.act(&mut w, WeaponAction::ZoomPress);
    assert!(run.act(&mut w, WeaponAction::ZoomDec));
    assert_eq!(w.zoom_factor, 50.0);
    let mut knife = Weapon::new(WeaponKind::Magazine, IDLE);
    let off = read(
        "WP_LR300",
        "zoom_enabled = off\nscope_status = 0\ngrenade_launcher_status = 0",
    );
    knife.set_zoom(Arc::new(off.unwrap()), 0);
    assert!(!run.act(&mut knife, WeaponAction::ZoomDec));
    run.act(&mut knife, WeaponAction::ZoomPress);
    assert!(!knife.zoomed);
}

const BINOCULARS: &str = "zoom_enabled = true\nscope_status = 1\nscope_zoom_factor = 7.5\n\
    scope_texture = wpn\\bino\ngrenade_launcher_status = 0";

fn binoculars_with(extra: &str) -> Weapon {
    let mut w = Weapon::new(WeaponKind::Binoculars, IDLE);
    w.motions = Some(motions());
    let z = read("WP_BINOC", &format!("{BINOCULARS}\n{extra}"));
    w.set_zoom(Arc::new(z.unwrap()), 0);
    w
}

fn binoculars() -> Weapon {
    binoculars_with("vision_present = false")
}

fn sounds(w: &mut Weapon) -> Vec<FireEffect> {
    w.take_fire_effects()
}

/// 2, 3.2, 4: the binoculars zoom by `wpn_fire`, step their factor, and
/// remember it when zoomed out with the progress at 1.
#[test]
fn the_binoculars_remember_their_factor() {
    let run = Run { now: 0, addons: 0 };
    let mut w = binoculars();
    assert_eq!(w.remembered_factor, 7.5);
    assert!(run.act(&mut w, WeaponAction::FirePress));
    assert_eq!((w.zoom_factor, w.zoomed), (7.5, true));
    assert_eq!(
        sounds(&mut w),
        [
            FireEffect::SoundStopped("snd_zoomout"),
            FireEffect::Sound("snd_zoomin")
        ]
    );
    run.act(&mut w, WeaponAction::ZoomDec);
    assert_eq!(w.zoom_factor, 21.5);
    // Released before the progress reaches 1: nothing remembered, no
    // sound.
    run.act(&mut w, WeaponAction::FireRelease);
    assert!(!w.zoomed && sounds(&mut w).is_empty());
    assert_eq!(w.remembered_factor, 7.5);
    run.act(&mut w, WeaponAction::ZoomPress);
    run.act(&mut w, WeaponAction::ZoomDec);
    run.act(&mut w, WeaponAction::ZoomDec);
    w.zoom_progress = 1.0;
    sounds(&mut w);
    run.act(&mut w, WeaponAction::ZoomRelease);
    assert_eq!(
        sounds(&mut w),
        [
            FireEffect::SoundStopped("snd_zoomin"),
            FireEffect::Sound("snd_zoomout")
        ]
    );
    assert_eq!(w.remembered_factor, 35.5);
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.zoom_factor, 35.5);
}

/// 5: at a steady 60 frames per second the progress grows by 1/15 per
/// update and reaches 1 at the 15th; it falls back as fast.
#[test]
fn the_aim_step_moves_the_progress_over_a_quarter_second() {
    let mut w = rifle();
    for i in 1..=15 {
        assert!(w.zoom_progress < 1.0, "{i}");
        w.aim_step(true, 1.0 / 60.0);
    }
    assert_eq!(w.zoom_progress, 1.0);
    w.aim_step(true, 1.0 / 60.0);
    assert_eq!(w.zoom_progress, 1.0);
    for _ in 0..15 {
        w.aim_step(false, 1.0 / 60.0);
    }
    assert!(w.zoom_progress < 1e-6);
    w.aim_step(false, 1.0 / 60.0);
    assert_eq!(w.zoom_progress, 0.0);
}

/// 4: putting away, a reload attempt and the empty state's entry zoom
/// out; leaving the holder only clears the flag.
#[test]
fn what_else_zooms_out() {
    let run = Run { now: 0, addons: 0 };
    let mut w = rifle();
    run.act(&mut w, WeaponAction::ZoomPress);
    w.take_zoom_events();
    w.put_away();
    assert!(!w.zoomed && w.zoom_factor == UNZOOMED);
    assert_eq!(w.take_zoom_events(), [ZoomEvent::InertiaRemoved]);
    let mut w = rifle();
    run.act(&mut w, WeaponAction::ZoomPress);
    w.take_zoom_events();
    w.leave_holder();
    assert!(!w.zoomed && !w.hud.inertia);
    assert_eq!(w.zoom_factor, 50.0);
    assert!(w.take_zoom_events().is_empty());
}

/// 4: a loaded saved game's zoom byte: any value but 0 zooms in, idle
/// played again at the next client update.
#[test]
fn a_saved_zoom_byte_zooms_in() {
    let mut w = Weapon::new(WeaponKind::LauncherCapableRifle, IDLE);
    w.motions = Some(motions());
    w.saved_zoom = Some(1);
    w.set_zoom(Arc::new(read("WP_AK74", RIFLE).unwrap()), 0);
    assert!(w.zoomed && w.played.is_none());
    Run { now: 0, addons: 0 }.with(|h| w.update(h));
    assert_eq!(played(&w), "idle_aim");
}

/// 6: the matrix turned by Rx · Ry and moved along its rows.
#[test]
fn the_aim_offset_moves_and_turns_the_model() {
    let a = AimOffset {
        offset: [1.0, 2.0, 3.0],
        rotate_x: 0.0,
        rotate_y: std::f32::consts::FRAC_PI_2,
    };
    let m = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [10.0, 0.0, 0.0, 1.0],
    ];
    let half = a.apply(m, 0.5);
    assert_eq!(half[3], [10.5, 1.0, 1.5, 1.0]);
    let full = a.apply(m, 1.0);
    let near = |x: f32, y: f32| (x - y).abs() < 1e-6;
    // Ry(π/2): right becomes −z, direction +x.
    assert!(near(full[0][0], 0.0) && near(full[0][2], -1.0));
    assert!(near(full[2][0], 1.0) && near(full[2][2], 0.0));
    assert_eq!(a.apply(m, 0.0), m);
}

/// 7: with the shipped keys the radius stays 0 and the direction is
/// unchanged; with a radius the offset follows the generator.
#[test]
fn zoom_inertia_sways_only_with_a_radius() {
    let keys = InertiaKeys {
        epsilon: 0.03,
        disp_min: 0.0,
        speed_min: 0.0,
        disp_k: 0.0,
        speed_k: 0.0,
        delta_time: 2000,
    };
    let mut z = ZoomInertia::new(keys);
    z.set_seed(12345);
    z.parameters(0.05);
    let d = [0.0, 0.0, 1.0];
    for _ in 0..5 {
        assert_eq!(z.process(d, 16), d);
    }
    let mut z = ZoomInertia::new(InertiaKeys {
        disp_min: 0.2,
        ..keys
    });
    z.set_seed(1);
    assert_eq!(z.process(d, 1000), d, "first processing: moved");
    // seed 1 → 2745024 (n 41), then 1210084175 (n 18467).
    let x = 41.0 * 0.2 * (1.0 / 32767.0) - 0.1;
    let y = 18467.0 * 0.2 * (1.0 / 32767.0) - 0.1;
    // Timer 1000 of 2000: half way from 0 to the first target.
    let out = z.process(d, 1000);
    assert!((out[0] - 0.5 * x).abs() < 1e-6 && (out[1] - 0.5 * y).abs() < 1e-6);
    // Moved by more than ε: no offset.
    assert_eq!(z.process([0.1, 0.0, 1.0], 10), [0.1, 0.0, 1.0]);
}

/// hud-zoom.md 1: the picture of `scope_status` 1, of 2 with the scope
/// attached, none otherwise; `scope_texture` is required where read.
#[test]
fn the_zoom_picture_follows_the_scope() {
    let z = read("WP_AK74", RIFLE).unwrap();
    assert_eq!(
        (z.picture(0), z.picture(ADDON_SCOPE)),
        (None, Some("wpn\\scope_a"))
    );
    let z = read("WP_BINOC", &format!("{BINOCULARS}\nvision_present = false")).unwrap();
    assert_eq!(z.picture(0), Some("wpn\\bino"));
    let z = read(
        "WP_LR300",
        "zoom_enabled = true\nscope_status = 0\nscope_zoom_factor = 55\nscope_texture = t\n\
         grenade_launcher_status = 0",
    )
    .unwrap();
    assert_eq!(z.picture(ADDON_SCOPE), None);
    let e = read(
        "WP_SVD",
        "zoom_enabled = true\nscope_status = 1\nscope_zoom_factor = 15\ngrenade_launcher_status = 0",
    )
    .unwrap_err();
    assert!(e.to_string().contains("scope_texture"), "{e}");
    // The binoculars' `vision_present` is required.
    let e = read("WP_BINOC", BINOCULARS).unwrap_err();
    assert!(e.to_string().contains("vision_present"), "{e}");
}

/// hud-zoom.md 2: drawn zoomed with the progress at 1, gone at once on
/// zooming out; weapon-zoom.md 5: the first-person model not drawn then.
#[test]
fn the_zoom_picture_is_drawn_at_full_progress() {
    let run = Run { now: 0, addons: 0 };
    let mut w = binoculars();
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.picture_drawn(0), None);
    assert!(w.draw_flag(w.scope_picture(0).is_some()));
    w.zoom_progress = 1.0;
    assert_eq!(w.picture_drawn(0), Some("wpn\\bino"));
    assert!(!w.draw_flag(w.scope_picture(0).is_some()));
    // The zoom steps change the factor, not the picture.
    run.act(&mut w, WeaponAction::ZoomDec);
    assert_eq!(w.picture_drawn(0), Some("wpn\\bino"));
    run.act(&mut w, WeaponAction::FireRelease);
    assert_eq!(w.picture_drawn(0), None);
}

struct NoTargets;

impl super::super::binocular_frames::Targets for NoTargets {
    fn seen(&mut self) -> Vec<u16> {
        vec![3]
    }
    fn body(&mut self, _: u16) -> Option<super::super::binocular_frames::Body> {
        None
    }
    fn relation(
        &mut self,
        _: u16,
    ) -> Result<Option<super::super::binocular_frames::Relation>, String> {
        Ok(None)
    }
}

/// hud-binocular-frames.md 2, 4.1: the set made at the zoom in with
/// `vision_present` true, updated only at full progress, kept by a zoom
/// out below it and removed by one at it.
#[test]
fn the_frame_set_lives_with_the_zoom() {
    const ID: [[f32; 4]; 4] = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let run = Run { now: 0, addons: 0 };
    let mut w = binoculars();
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.frames, None);
    let mut w = binoculars_with(
        "vision_present = true\nvis_frame_speed = 4\nvis_frame_color = 0.7, 0.7, 0.7, 1\n\
         found_snd = beep",
    );
    run.act(&mut w, WeaponAction::FirePress);
    assert!(w.frames.as_ref().is_some_and(|f| f.frames.is_empty()));
    assert!(!w.update_frames(&mut NoTargets, &ID, 0.1).unwrap());
    w.zoom_progress = 1.0;
    assert!(w.update_frames(&mut NoTargets, &ID, 0.1).unwrap());
    assert_eq!(w.frames_drawn().map(|f| f.frames.len()), Some(1));
    // Out below full progress: kept, with its frame.
    w.zoom_progress = 0.5;
    run.act(&mut w, WeaponAction::FireRelease);
    assert_eq!(w.frames.as_ref().map(|f| f.frames.len()), Some(1));
    assert!(w.frames_drawn().is_none());
    run.act(&mut w, WeaponAction::FirePress);
    w.zoom_progress = 1.0;
    run.act(&mut w, WeaponAction::FireRelease);
    assert_eq!(w.frames, None);
}
