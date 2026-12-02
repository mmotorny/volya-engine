// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-dispersion.md on synthetic weapons and
//! configurations.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::weapons::hand::IDLE;
use crate::weapons::{
    Cycle, FireConfig, FireEffect, FireFrame, WeaponAction, WeaponKind, WeaponMotions,
};
use volya_engine_formats::ltx;

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

const SYSTEM: &str = "[bullet_manager]\nair_resistance_k = 0.4\n\
    [ammo_a]\nk_dist = 1\nk_disp = 3\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 1\nimpair = 1\nwm_size = 0.05\ntracer = on\nbox_size = 30\n\
    [ammo_b]\nk_dist = 1\nk_disp = 2.5\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 3\nimpair = 1\nwm_size = 0.05\ntracer = on\nbox_size = 30\n\
    [muffler]\nfire_dispersion_base_k = 1.25\n\
    [w]\nclass = WP_AK74\nrpm = 600\nammo_class = ammo_a, ammo_b\nhit_power = 0.35\n\
    hit_impulse = 50\nfire_distance = 1000\nbullet_speed = 400\nuse_aim_bullet = false\n\
    fire_dispersion_base = 0.2\nfire_dispersion_condition_factor = 5\n\
    PDM_disp_base = 1.0\nPDM_disp_vel_factor = 1.3\nPDM_disp_accel_factor = 1.3\n\
    min_radius = 30\nmax_radius = 100\nsilencer_name = muffler\n\
    [actor]\ndisp_base = 0.8\ndisp_aim = 0.04\ndisp_vel_factor = 2.0\ndisp_accel_factor = 2.0\n\
    disp_crouch_factor = -0.2\ndisp_crouch_no_acc_factor = -0.4\n";

fn system() -> Config {
    ltx::parse(SYSTEM.as_bytes()).unwrap()
}

fn player() -> PlayerDispersion {
    PlayerDispersion::read(&system(), "actor").unwrap()
}

/// Section 5's weapon: `wpn_ak74`'s keys.
fn ak74() -> Weapon {
    let system = system();
    let cycle = |name: &str, keys| Cycle {
        name: name.to_owned(),
        stop_at_end: keys > 0,
        speed: 655,
        keys,
    };
    let lists = [
        (("anim_idle", false), vec![cycle("idle", 0)]),
        (("anim_shoot", false), vec![cycle("shoot", 5)]),
    ];
    let mut w = Weapon::new(WeaponKind::LauncherCapableRifle, IDLE);
    w.motions = Some(Arc::new(WeaponMotions::new(
        lists.into_iter().collect::<BTreeMap<_, _>>(),
    )));
    w.set_fire(Arc::new(FireConfig::read(&system, "w").unwrap().unwrap()));
    w.dispersion = Some(Arc::new(DispersionConfig::read(&system, "w").unwrap()));
    w
}

/// The holder's values a test sets.
struct Run {
    rounds: u16,
    ammo_type: u8,
    condition: f32,
    silencer: bool,
    frame: FireFrame,
    /// Each draw of the shared generator and of `rand`.
    draw: u32,
    rand: u32,
}

impl Run {
    fn new() -> Self {
        Self {
            rounds: 30,
            ammo_type: 0,
            condition: 1.0,
            silencer: false,
            frame: FireFrame {
                dt: 1.0 / 60.0,
                ..FireFrame::default()
            },
            draw: 0,
            rand: 0,
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Holder<'_>) -> R) -> R {
        let (d, r) = (self.draw, self.rand);
        let mut h = Holder {
            now: 10_000,
            sprint: false,
            in_vehicle: false,
            rounds: self.rounds,
            draw: &mut || d,
            rand: &mut || r,
            condition: self.condition,
            frame: self.frame,
            ammo_type: self.ammo_type,
            silencer: self.silencer,
            weapon: 7,
            boxes: &mut [],
            addons: 0,
        };
        let out = f(&mut h);
        self.rounds = h.rounds;
        out
    }
}

#[test]
fn the_weapon_section_gives_its_keys() {
    let c = DispersionConfig::read(&system(), "w").unwrap();
    assert!(close(c.base, 0.2 * DEGREES, 1e-9));
    assert_eq!((c.condition_factor, c.silencer_k), (5.0, 1.25));
    // Absent factors are 1.
    let f = c.factors;
    assert_eq!(
        (f.base, f.vel, f.accel, f.crouch, f.crouch_no_acc),
        (1.0, 1.3, 1.3, 1.0, 1.0)
    );
    assert_eq!((c.min_radius, c.max_radius), (30.0, 100.0));
    // Without a silencer section its factor is 1.
    let s = ltx::parse(
        b"[k]\nfire_dispersion_base = 1\nfire_dispersion_condition_factor = 0\n\
          min_radius = 0\nmax_radius = 50\n",
    )
    .unwrap();
    let k = DispersionConfig::read(&s, "k").unwrap();
    assert_eq!((k.silencer_k, k.factors), (1.0, PdmFactors::default()));
    // A missing key without a default is an error.
    let s =
        ltx::parse(b"[k]\nfire_dispersion_base = 1\nmin_radius = 0\nmax_radius = 50\n").unwrap();
    assert!(DispersionConfig::read(&s, "k").is_err());
    let s = ltx::parse(b"[actor]\ndisp_base = 0.8\n").unwrap();
    assert!(PlayerDispersion::read(&s, "actor").is_err());
}

/// Section 5: *W* = 0.2 × 3 = 0.6 degrees; at condition 0.5, 2.1; the
/// silencer's factor multiplies the base.
#[test]
fn the_weapons_part_grows_with_wear() {
    let c = DispersionConfig::read(&system(), "w").unwrap();
    assert!(close(c.weapon_part(1.0, 3.0, false), 0.010472, 1e-6));
    assert!(close(c.weapon_part(0.5, 3.0, false), 2.1 * DEGREES, 1e-6));
    assert!(close(c.weapon_part(0.0, 3.0, false), 3.6 * DEGREES, 1e-6));
    assert!(close(c.weapon_part(1.0, 3.0, true), 0.75 * DEGREES, 1e-6));
}

/// 1.3: 1 at creation; the current type's as the weapon comes online with
/// rounds; the next round's at each computation; kept with an empty
/// magazine.
#[test]
fn the_weapon_remembers_k_disp() {
    let mut w = ak74();
    assert_eq!(w.k_disp, 1.0);
    w.came_online(0, 1);
    assert_eq!(w.k_disp, 1.0);
    w.came_online(10, 1);
    assert_eq!(w.k_disp, 2.5);
    let mut run = Run::new();
    let theta = run.with(|h| w.dispersion(h));
    assert_eq!(w.k_disp, 3.0);
    assert!(close(theta, 0.010472, 1e-6));
    // Empty: kept.
    run.rounds = 0;
    run.ammo_type = 1;
    run.with(|h| w.dispersion(h));
    assert_eq!(w.k_disp, 3.0);
    // θ is the weapon's part plus the holder's term (1.1).
    run.frame.dispersion = 0.8 * DEGREES;
    let theta = run.with(|h| w.dispersion(h));
    assert!(close(theta, 1.4 * DEGREES, 1e-6));
    // A weapon without its keys has the holder's term alone.
    let mut bare = Weapon::new(WeaponKind::Knife, IDLE);
    assert!(close(run.with(|h| bare.dispersion(h)), 0.8 * DEGREES, 1e-9));
}

/// Section 5's player terms.
#[test]
fn the_players_term_follows_its_movement() {
    let p = player();
    let factors = DispersionConfig::read(&system(), "w").unwrap().factors;
    let still = PlayerAim {
        weapon: Some((factors, 0.0)),
        ..PlayerAim::default()
    };
    assert!(close(p.term(&still), 0.8 * DEGREES, 1e-7));
    // Aiming, the zoom progress at 1.
    let aimed = PlayerAim {
        aiming: true,
        weapon: Some((factors, 1.0)),
        ..still
    };
    assert!(close(p.term(&aimed), 0.04 * DEGREES, 1e-9));
    // Before the progress reaches 1 the formula applies.
    let aiming = PlayerAim {
        weapon: Some((factors, 0.5)),
        ..aimed
    };
    assert!(close(p.term(&aiming), 0.8 * DEGREES, 1e-7));
    // Running with both speeds 3.57 m/s: 6.697 degrees.
    let running = PlayerAim {
        runs: true,
        body_speed: 3.57,
        camera_speed: 3.57,
        ..still
    };
    assert!(close(p.term(&running) / DEGREES, 6.697, 1e-3));
    // Walking with both speeds 1.7 m/s: 1.6635 degrees.
    let walking = PlayerAim {
        body_speed: 1.7,
        camera_speed: 1.7,
        ..still
    };
    assert!(close(p.term(&walking) / DEGREES, 1.6635, 1e-3));
    // Crouched in walk mode, still: 0.384 degrees; crouched running 0.64.
    let crouched = PlayerAim {
        crouched: true,
        ..still
    };
    assert!(close(p.term(&crouched) / DEGREES, 0.384, 1e-5));
    let crouch_run = PlayerAim {
        runs: true,
        ..crouched
    };
    assert!(close(p.term(&crouch_run) / DEGREES, 0.64, 1e-5));
    // Without an active weapon every factor is 1.
    let bare = PlayerAim {
        weapon: None,
        ..walking
    };
    let expected = 0.8 * (1.0 + 1.7 * 0.1 * 2.0_f32).powi(2);
    assert!(close(p.term(&bare) / DEGREES, expected, 1e-4));
}

/// `PM` 4.1's rule: aiming makes the player walk unless exempt.
#[test]
fn aiming_stops_the_run_unless_exempt() {
    let f = Flags::default();
    assert!(runs(true, &f, false));
    assert!(!runs(true, &f, true));
    let accel = Flags { accel: true, ..f };
    assert!(!runs(true, &accel, false));
    assert!(runs(false, &accel, false));
    for exempt in [
        Flags { crouch: true, ..f },
        Flags { jump: true, ..f },
        Flags { landing: true, ..f },
        Flags {
            climbing: true,
            ..f
        },
    ] {
        assert!(runs(true, &exempt, true));
    }
}

/// 1.7: the first update measures from (0, 0, 1); a paused frame changes
/// nothing.
#[test]
fn the_camera_speed_is_measured_between_updates() {
    let mut c = CameraSpeed::default();
    assert_eq!(c.speed, 0.0);
    c.update([0.0, 1.0, 1.0], 0.1);
    assert!(close(c.speed, 10.0, 1e-5));
    c.update([0.3, 1.0, 1.4], 0.1);
    assert!(close(c.speed, 5.0, 1e-5));
    c.update([9.0, 9.0, 9.0], 0.0);
    assert!(close(c.speed, 5.0, 1e-5));
    c.update([0.3, 1.0, 1.4], 0.05);
    assert_eq!(c.speed, 0.0);
}

/// Draws taken from `values` in order, counted.
fn draws(
    values: &[u32],
) -> (
    impl FnMut() -> u32 + '_,
    std::rc::Rc<std::cell::Cell<usize>>,
) {
    let n = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = n.clone();
    let f = move || {
        let i = count.get();
        count.set(i + 1);
        values[i]
    };
    (f, n)
}

fn angle(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [a, b] = [a, b].map(|v| v.map(f64::from));
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let sin = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    sin.atan2(dot) as f32
}

/// 2.2: θ 0 draws only the turn and leaves the direction as it is.
#[test]
fn no_dispersion_keeps_the_direction() {
    let (mut draw, n) = draws(&[5000]);
    let (mut rand, m) = draws(&[]);
    let d = [0.6, 0.0, 0.8];
    let b = deviate(d, 0.0, &mut draw, &mut rand);
    assert_eq!((n.get(), m.get()), (1, 0));
    assert!(b.iter().zip(d).all(|(x, y)| close(*x, y, 1e-6)));
}

/// 2.2: a rejected pair is drawn again; *α* = ±1.2539185 × *e* × *s* by
/// the parity of `rand`; the turn's angle φ = *g₃* × π/32767 about **d**.
#[test]
fn a_bullet_turns_by_the_drawn_angle() {
    let theta = 0.1;
    // (1, 32767) is rejected: e = 10.4, exp(−(e − 1)²/2) ≈ 0 < 1. Then
    // u₁ = 12054/32767 gives e ≈ 1, accepted with u₂ 0; φ = 0.
    let (mut draw, n) = draws(&[1, 32767, 12054, 0, 0]);
    let (mut rand, m) = draws(&[7]);
    let d = [0.0, 0.0, 1.0];
    let b = deviate(d, theta, &mut draw, &mut rand);
    assert_eq!((n.get(), m.get()), (5, 1));
    let e = -(12054.0_f64 / 32767.0).ln() as f32;
    let alpha = 1.253_918_5 * e * (theta * 0.333_333_34);
    assert!(close(angle(b, d), alpha, 1e-6));
    // v₁ = (−1, 0, 0), v₂ = v₁ × d = (0, 1, 0): with φ 0 the bullet turns
    // toward +y for an odd draw, −y for an even one.
    assert!(b[1] > 0.0 && close(b[0], 0.0, 1e-7));
    let (mut draw, _) = draws(&[12054, 0, 0]);
    let (mut rand, _) = draws(&[8]);
    let b = deviate(d, theta, &mut draw, &mut rand);
    assert!(b[1] < 0.0 && close(angle(b, d), alpha, 1e-6));
    // φ = π/2 turns along v₁.
    let (mut draw, _) = draws(&[12054, 0, 16384]);
    let (mut rand, _) = draws(&[1]);
    let b = deviate(d, theta, &mut draw, &mut rand);
    assert!(b[0] < 0.0 && close(b[1], 0.0, 1e-4));
    // The result is a unit vector.
    assert!(close(b.iter().map(|c| c * c).sum::<f32>(), 1.0, 1e-6));
}

/// 2.2: the angle is limited to θ; a u₁ of 0 is kept only with a u₂ of
/// 0 (the spec's main text, #1838).
#[test]
fn the_angle_is_limited_to_the_dispersion() {
    let theta = 0.05;
    let d = [0.0, 1.0, 0.0];
    // u₁ = 1/32767 with u₂ 0: e = 10.4, far past θ.
    let (mut draw, _) = draws(&[1, 0, 0]);
    let b = deviate(d, theta, &mut draw, &mut || 1);
    assert!(close(angle(b, d), theta, 1e-6));
    // u₁ 0: rejected with u₂ > 0, kept with u₂ 0 and limited.
    let (mut draw, n) = draws(&[0, 5, 0, 0, 0]);
    let b = deviate(d, theta, &mut draw, &mut || 2);
    assert_eq!(n.get(), 5);
    assert!(close(angle(b, d), theta, 1e-6));
    // |d.x| < |d.y|: v₁ = (0, d.z, −d.y)/…, so φ 0 turns along v₂ =
    // v₁ × d = (1, 0, 0) for an odd draw.
    let (mut draw, _) = draws(&[12054, 0, 0]);
    let b = deviate(d, theta, &mut draw, &mut || 1);
    assert!(b[0] > 0.0 && close(b[2], 0.0, 1e-7));
}

/// 2.3: the angle before the limit is normal with standard deviation
/// 0.41797 θ, so |α| / θ has mean 0.3312 over the generator's draws.
#[test]
fn the_angles_are_normally_distributed() {
    let mut g = crate::sound::random::SharedRandom::new(1);
    let mut c = crate::sound::random::SharedRandom::new(7);
    let theta = 1.0_f32.to_radians();
    let d = [0.0, 0.0, 1.0];
    let n = 20_000;
    let (mut sum, mut limited) = (0.0_f64, 0);
    for _ in 0..n {
        let b = deviate(d, theta, &mut || g.draw(), &mut || c.draw());
        let a = angle(b, d) / theta;
        sum += f64::from(a);
        if a > 0.9999 {
            limited += 1;
        }
    }
    let mean = sum / f64::from(n);
    assert!((mean - 0.3312).abs() < 0.01, "{mean}");
    let share = f64::from(limited) / f64::from(n);
    assert!((share - 0.0167).abs() < 0.005, "{share}");
}

/// 3: the target radius of section 5's example, 14.04 pixels.
#[test]
fn the_crosshair_radius_follows_the_projection() {
    let (a_t, n, z) = (1.122_454_f32, 0.2_f32, 100.0_f32);
    let projection = [
        [a_t, 0.0, 0.0, 0.0],
        [0.0, 1.5, 0.0, 0.0],
        [0.0, 0.0, z / (z - n), 1.0],
        [0.0, 0.0, -n * z / (z - n), 0.0],
    ];
    let r = crosshair_radius(1.4 * DEGREES, &projection, 1024.0);
    assert!(close(r, 14.04, 0.01), "{r}");
    assert_eq!(crosshair_radius(0.0, &projection, 1024.0), 0.0);
}

/// 2.1: the trace computes θ once, after its round's `k_disp`, and turns
/// each bullet within it.
#[test]
fn the_trace_turns_its_bullets() {
    let mut w = ak74();
    let mut run = Run::new();
    run.frame.dispersion = 0.8 * DEGREES;
    // Every pair accepted (e ≈ 1, u₂ ≈ 0.37 under exp(−(e − 1)²/2) ≈ 1),
    // φ ≈ 1.156, odd `rand`.
    run.draw = 12054;
    run.rand = 1;
    run.ammo_type = 1;
    run.with(|h| {
        w.action(WeaponAction::FirePress, h);
    });
    run.with(|h| w.update(h));
    let bullets: Vec<_> = (w.take_fire_effects().into_iter())
        .filter_map(|e| match e {
            FireEffect::Bullet(b) => Some(b),
            _ => None,
        })
        .collect();
    assert_eq!(bullets.len(), 3);
    assert_eq!(w.k_disp, 2.5);
    let theta = 0.2 * 2.5 * DEGREES + 0.8 * DEGREES;
    let e = -(12054.0_f64 / 32767.0).ln() as f32;
    let alpha = 1.253_918_5 * e * (theta * 0.333_333_34);
    for b in &bullets {
        assert!(close(angle(b.direction, [0.0, 0.0, 1.0]), alpha, 1e-5));
    }
}
