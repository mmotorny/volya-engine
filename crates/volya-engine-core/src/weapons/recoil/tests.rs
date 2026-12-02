// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-recoil.md on synthetic keys and effects.

use super::*;
use volya_engine_formats::ltx;

const D: f32 = DEGREES;

fn keys(text: &str, section: &str) -> io::Result<RecoilKeys> {
    RecoilKeys::read(&ltx::parse(text.as_bytes()).unwrap(), section)
}

/// The values of a weapon's effect, angles in degrees.
fn values(m: f32, r: f32, f: f32, mh: f32, sh: f32) -> EffectValues {
    EffectValues {
        max_angle: m * D,
        relax_speed: r * D,
        frac: f,
        max_angle_horz: mh * D,
        step_angle_horz: sh * D,
    }
}

/// The LCG of section 2 run `n` times from `s`.
fn draws(mut s: u32, n: usize) -> u32 {
    for _ in 0..n {
        s = s.wrapping_mul(214_013).wrapping_add(2_531_011);
    }
    s
}

#[test]
fn the_keys_are_read_in_degrees_with_their_defaults() {
    let text = "[w]\nclass = WP_AK74\ncam_max_angle = 10\ncam_relax_speed = 5\n\
        cam_max_angle_horz = 20\ncam_step_angle_horz = 1.1\ncam_dispersion = 0.15\n\
        silencer_name = s\n[s]\ncam_dispersion_k = 0.8\n\
        [k]\nclass = WP_KNIFE\ncam_max_angle = -10\ncam_relax_speed = -5\n\
        cam_relax_speed_ai = 120\ncam_max_angle_horz = 20\ncam_step_angle_horz = 1\n\
        cam_dispertion_frac = -0.5\nsilencer_name = t\n[t]\ncam_dispersion_k = 3\n";
    let w = keys(text, "w").unwrap();
    assert_eq!(w.max_angle, 10.0 * D);
    assert_eq!(w.relax_speed, 5.0 * D);
    // Absent: the converted `cam_relax_speed`, f32(0.7) and 0.
    assert_eq!(w.relax_speed_ai, w.relax_speed);
    assert_eq!(w.dispertion_frac, 0.7);
    assert_eq!(
        w.kick,
        Some(KickKeys {
            dispersion: 0.15 * D,
            dispersion_inc: 0.0
        })
    );
    assert_eq!(w.silencer_k, 0.8);
    // The knife reads no kick; `cam_dispersion_k` is kept within 0 … 1;
    // the effect takes the magnitudes.
    let k = keys(text, "k").unwrap();
    assert_eq!((k.kick, k.silencer_k), (None, 1.0));
    assert_eq!(k.relax_speed_ai, 120.0 * D);
    assert_eq!(k.values(), values(10.0, 5.0, 0.5, 20.0, 1.0));
    assert_eq!(k.stalker_values().relax_speed, 120.0 * D);
    assert_eq!(k.angle(3, false), None);
    // A missing key without a default is an error.
    assert!(keys("[w]\nclass = WP_PM\ncam_max_angle = 1\n", "w").is_err());
    let no_dispersion = "[w]\nclass = WP_PM\ncam_max_angle = 1\ncam_relax_speed = 1\n\
        cam_max_angle_horz = 1\ncam_step_angle_horz = 1\n";
    assert!(keys(no_dispersion, "w").is_err());
}

#[test]
fn the_angle_grows_with_the_counter_and_the_silencer_scales_it() {
    let text = "[w]\nclass = WP_AK74\ncam_max_angle = 10\ncam_relax_speed = 5\n\
        cam_max_angle_horz = 20\ncam_step_angle_horz = 1.1\ncam_dispersion = 0.15\n\
        cam_dispersion_inc = 0.3\nsilencer_name = s\n[s]\ncam_dispersion_k = 0.8\n";
    let w = keys(text, "w").unwrap();
    // 11: 0.15 + 1 × 0.3 = 0.45°; the 10th shot 3.15°.
    assert!((w.angle(1, false).unwrap() - 0.45 * D).abs() < 1e-8);
    assert!((w.angle(10, false).unwrap() - 3.15 * D).abs() < 1e-7);
    let silenced = w.angle(1, true).unwrap();
    assert!((silenced - 0.45 * 0.8 * D).abs() < 1e-8, "{silenced}");
}

#[test]
fn a_new_effect_draws_from_its_own_state_one() {
    let mut e = ShotEffect::new(values(20.0, 8.0, 1.0, 5.0, 1.0));
    assert_eq!((e.v, e.h, e.active, e.mode), (-1e-7, 0.0, false, false));
    assert_eq!(e.seed_state(), (1, 0));
    // 4: *r*₁ and *r*₃ below the limit (TODO(#1922)).
    e.kick(0.4 * D);
    assert_eq!(e.seed_state(), (draws(1, 2), 0));
}

/// 11: `wpn_pm` kicks exactly 0.4° up (`cam_dispertion_frac` 1), sideways
/// at most (0.4 / 20) × 1°, and returns at 8°/s within 0.05 s.
#[test]
fn a_pistol_kicks_by_its_angle_and_relaxes() {
    let mut e = ShotEffect::new(values(20.0, 8.0, 1.0, 5.0, 1.0));
    e.kick(0.4 * D);
    assert!(e.active && e.delta);
    assert!((e.v - 0.4 * D).abs() < 1e-6 && (e.dv - 0.4 * D).abs() < 1e-6);
    assert!(e.h.abs() <= 0.4 / 20.0 * D && e.dh == e.h);
    e.relax(0.025);
    assert!(e.active && (e.v - 0.2 * D).abs() < 1e-6, "{}", e.v);
    // h reaches 0 together with v.
    assert!(e.h.abs() <= 0.2 / 20.0 * D + 1e-9);
    e.relax(0.026);
    assert!(!e.active && !e.delta);
    assert_eq!((e.v, e.h, e.dv, e.dh), (0.0, 0.0, 0.0, 0.0));
    assert_eq!(e.seed_state().1, 0);
}

/// 11: `wpn_ak74`'s first shot of a burst kicks 0.36° … 0.45°, sideways at
/// most (0.45 / 10) × 1.1°.
#[test]
fn a_fraction_below_one_spreads_the_kick() {
    for seed in [1, 7, 1234, 99_999, 0xdead_beef] {
        let mut e = ShotEffect::new(values(10.0, 5.0, 0.9, 20.0, 1.1));
        e.take_seed(seed);
        e.kick(0.45 * D);
        assert!(
            e.dv >= 0.36 * D - 1e-6 && e.dv <= 0.45 * D + 1e-6,
            "{}",
            e.dv
        );
        assert!(e.dh.abs() <= 0.0495 * D + 1e-7);
    }
}

#[test]
fn at_the_upper_limit_a_further_draw_scales_the_offset() {
    let mut e = ShotEffect::new(values(0.1, 8.0, 1.0, 5.0, 1.0));
    e.kick(1.0 * D);
    assert_eq!(e.seed_state().0, draws(1, 3));
    let m = 0.1 * D;
    assert!(e.v >= 0.9 * m - 1e-9 && e.v <= 1.1 * m + 1e-9, "{}", e.v);
    // Below −M the offset is kept at −M.
    let mut e = ShotEffect::new(values(0.1, 8.0, 1.0, 5.0, 1.0));
    e.kick(-D);
    assert_eq!((e.v, e.seed_state().0), (-m, draws(1, 2)));
}

#[test]
fn processing_turns_the_direction_up_and_left() {
    let mut e = ShotEffect::new(values(20.0, 8.0, 1.0, 5.0, 1.0));
    // Inactive: nothing.
    assert_eq!(e.process([0.0, 0.0, 1.0], 0.0), [0.0, 0.0, 1.0]);
    e.active = true;
    e.delta = true;
    e.mode = true;
    (e.v, e.h, e.dv, e.dh) = (0.05, 0.0, 0.01, 0.02);
    let d = e.process([0.0, 0.0, 1.0], 0.0);
    assert!((d[1] - 0.01f32.sin()).abs() < 1e-7 && d[0] < 0.0, "{d:?}");
    assert!((d[0] + 0.02f32.sin() * 0.01f32.cos()).abs() < 1e-7);
    // The mode flag set and the delta flag clear: the camera's own view.
    e.delta = false;
    assert_eq!(e.process([0.0, 0.0, 1.0], 0.0), [0.0, 0.0, 1.0]);
    // The mode flag clear: by the offsets.
    e.mode = false;
    let d = e.process([0.0, 0.0, 1.0], 0.0);
    assert!((d[1] - 0.05f32.sin()).abs() < 1e-7 && d[0] == 0.0, "{d:?}");
}

#[test]
fn the_heading_and_elevation_invert_dir() {
    for (a, b) in [(0.3, 0.2), (-1.0, -0.4), (2.5, 0.1), (4.0, 1.2)] {
        let (h, e) = heading_elevation(dir(a, b));
        assert!(
            (h - a).abs() < 1e-5 && (e - b).abs() < 1e-5,
            "{a} {b}: {h} {e}"
        );
    }
    assert_eq!(heading_elevation([0.0, 1.0, 0.0]), (0.0, FRAC_PI_2));
    assert_eq!(heading_elevation([1.0, 0.0, 0.0]), (-FRAC_PI_2, 0.0));
}

fn kick(angle: f32, single: bool) -> Kick {
    Kick {
        values: values(10.0, 5.0, 0.9, 20.0, 1.1),
        angle,
        single,
    }
}

/// 3: in fire mode 1 the effect stays active and a later shot first moves
/// the deltas left into the camera; the seed is taken while the mark is
/// 0.
#[test]
fn single_fire_turns_the_view_and_a_second_shot_moves_the_rest() {
    let mut e = ShotEffect::new(values(10.0, 5.0, 0.9, 20.0, 1.1));
    let mut turns = Vec::new();
    e.player_shot(&kick(0.4 * D, true), 1234, &mut |dv, dh| {
        turns.push((dv, dh))
    });
    assert!(turns.is_empty() && e.active && e.mode);
    assert_eq!(e.seed_state(), (draws(1234, 2), 1234));
    e.relax(0.01);
    let (dv, dh) = (e.dv, e.dh);
    e.player_shot(&kick(0.4 * D, true), 99, &mut |dv, dh| turns.push((dv, dh)));
    assert_eq!(turns, [(dv, dh)]);
    // The mark is kept: no new seed.
    assert_eq!(e.seed_state().1, 1234);
}

/// 3, 11: in automatic fire each kick turns the camera at once, the
/// effect stays inactive and its offsets grow to the limit, then sit at
/// 0.9 … 1.1 × M; firing stopped resets them.
#[test]
fn automatic_fire_turns_the_camera_and_firing_stopped_resets() {
    let mut e = ShotEffect::new(values(10.0, 5.0, 0.9, 20.0, 1.1));
    let mut pitch = 0.0;
    for n in 1..=9 {
        let a = n as f32 * 0.3 * D + 0.15 * D;
        e.player_shot(&kick(a, false), 77, &mut |dv, _| pitch -= dv);
        assert!(!e.active && !e.mode);
    }
    let m = 10.0 * D;
    assert!(e.v >= 0.9 * m - 1e-6 && e.v <= 1.1 * m + 1e-6, "{}", e.v);
    assert!((-pitch - (e.v + 1e-7)).abs() < 1e-5);
    // Inactive: processing changes nothing.
    assert_eq!(e.process([0.0, 0.0, 1.0], 1.0), [0.0, 0.0, 1.0]);
    e.firing_stopped();
    assert_eq!((e.v, e.h, e.seed_state().1), (0.0, 0.0, 0));
    // An active effect is left as it is.
    let mut e = ShotEffect::new(values(10.0, 5.0, 0.9, 20.0, 1.1));
    e.player_shot(&kick(0.4 * D, true), 5, &mut |_, _| {});
    let before = e.clone();
    e.firing_stopped();
    assert_eq!(e, before);
}

#[test]
fn a_seed_of_zero_leaves_the_mark_zero() {
    let mut e = ShotEffect::new(values(10.0, 5.0, 0.9, 20.0, 1.1));
    e.player_shot(&kick(0.4 * D, true), 0, &mut |_, _| {});
    assert_eq!(e.seed_state(), (draws(0, 2), 0));
    e.player_shot(&kick(0.4 * D, true), 8, &mut |_, _| {});
    assert_eq!(e.seed_state(), (draws(8, 2), 8));
}

/// stalker-weapons.md 4.5: set up from a weapon, kicked with no mode
/// handling so it stays active, its offsets read until it relaxes.
#[test]
fn a_stalkers_effect_stays_active_until_relaxed() {
    let mut e = ShotEffect::new(EffectValues::default());
    e.set_up(values(10.0, 120.0, 1.0, 20.0, 1.1));
    assert_eq!(e.offsets(), None);
    e.stalker_shot(0.45 * D, 3);
    e.stalker_shot(0.75 * D, 3);
    let o = e.offsets().unwrap();
    assert!((o.v - 1.2 * D).abs() < 1e-6 && e.active, "{o:?}");
    e.relax(1.2 / 120.0 + 0.001);
    assert_eq!(e.offsets(), None);
}
