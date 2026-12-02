// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/bullet-tracers.md on synthetic settings, bullets and
//! cameras.

use super::*;
use crate::weapons::Bullet;
use volya_engine_formats::ltx;

const SYSTEM: &[u8] = b"[bullet_manager]\ntracer_width = 0.08\ntracer_length_max = 10.0\n\
    tracer_length_min = 2\n\
    [tracers_color_table]\ncolor_0 = 1.0, 0.54, 0.0\ncolor_1 = 1.0, 1.0, 1.0\n\
    color_2 = 1.0, 0.1, 0.0\ncolor_3 = 0.3, 1.0, 0.3\ncolor_4 = 0.0, 0.0, 0.1\n\
    color_6 = 1, 1, 1\n";

fn tracers() -> Tracers {
    Tracers::read(&ltx::parse(SYSTEM).unwrap(), 33).unwrap()
}

/// A camera at `eye` looking along +z, up +y, right +x.
fn camera(eye: Vec3) -> TracerCamera {
    TracerCamera {
        eye,
        forward: [0.0, 0.0, 1.0],
        up: [0.0, 1.0, 0.0],
        right: [1.0, 0.0, 0.0],
    }
}

/// No planes: every sphere passes.
fn everywhere() -> Frustum {
    Frustum::new(&[])
}

fn bullet(position: Vec3, speed: f32) -> TracerBullet {
    TracerBullet {
        position,
        direction: [1.0, 0.0, 0.0],
        speed,
        colour: 0,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

fn close3(a: Vec3, b: Vec3) -> bool {
    a.iter().zip(b).all(|(x, y)| close(*x, y))
}

/// The trail's length: from vertex 0 to vertex 1.
fn length(t: &Tracer) -> f32 {
    let d = sub(t.trail[1], t.trail[0]);
    dot(d, d).sqrt()
}

/// The head's width: from vertex 0 to vertex 2.
fn width(t: &Tracer) -> f32 {
    let d = sub(t.head[2], t.head[0]);
    dot(d, d).sqrt()
}

#[test]
fn settings_and_the_colour_table_are_read() {
    let t = tracers();
    assert_eq!(
        t.settings,
        TracerSettings {
            width: 0.08,
            length_max: 10.0,
            length_min: 2.0,
        }
    );
    // 1.2: ×255, toward minus infinity; the first missing key (color_5)
    // ends the table.
    assert_eq!(
        t.colours.0,
        [
            0xffff_8900,
            0xffff_ffff,
            0xffff_1900,
            0xff4c_ff4c,
            0xff00_0019
        ]
    );
    // Kept within 0 … 255.
    let c =
        TracerColours::read(&ltx::parse(b"[tracers_color_table]\ncolor_0 = 2, -1, 0.5\n").unwrap())
            .unwrap();
    assert_eq!(c.0, [0xffff_007f]);
    // No table: no colours.
    assert!(
        TracerColours::read(&ltx::parse(b"").unwrap())
            .unwrap()
            .0
            .is_empty()
    );
    // A missing setting fails.
    assert!(
        TracerSettings::read(&ltx::parse(b"[bullet_manager]\ntracer_width = 1\n").unwrap())
            .is_err()
    );
}

#[test]
fn a_value_not_of_three_numbers_fails_the_table() {
    for v in ["1, 1", "1, x, 1", "1, 1, 1, 1"] {
        let text = format!("[tracers_color_table]\ncolor_0 = {v}\n");
        assert!(
            TracerColours::read(&ltx::parse(text.as_bytes()).unwrap()).is_err(),
            "{v}"
        );
    }
}

#[test]
fn an_index_past_the_table_takes_entry_0() {
    let c = tracers().colours;
    assert_eq!(c.colour(3), Some(0xff4c_ff4c));
    assert_eq!(c.colour(5), Some(0xffff_8900));
    assert_eq!(c.colour(255), Some(0xffff_8900));
    assert_eq!(TracerColours::default().colour(0), None);
}

#[test]
fn the_copy_keeps_stepped_tracer_bullets_in_order() {
    let made = |tracer, tracer_color| Bullet {
        origin: [0.0; 3],
        direction: [0.0, 0.0, 2.0],
        speed: 300.0,
        power: 0.5,
        impulse: 50.0,
        distance: 1000.0,
        hit_type: 8,
        k_pierce: 1.0,
        k_ap: 0.0,
        air_resistance: 0.4,
        wm_size: 0.05,
        tracer,
        tracer_color,
        explosive: false,
        ricochets: true,
        hit: true,
        holder: 0,
        weapon: 20,
        aimed: false,
        material: crate::weapons::impacts::BULLET_MATERIAL,
    };
    let mut bullets = vec![
        FlyingBullet::new(made(true, 1), 0),
        FlyingBullet::new(made(false, 0), 0),
        FlyingBullet::new(made(true, 2), 0),
        FlyingBullet::new(made(true, 3), 0),
    ];
    bullets[0].stepped = true;
    bullets[1].stepped = true;
    bullets[2].stepped = true;
    bullets[2].position = [1.0, 2.0, 3.0];
    let mut out = vec![bullet([0.0; 3], 1.0)];
    copy(&bullets, &mut out);
    assert_eq!(out.iter().map(|b| b.colour).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(out[1].position, [1.0, 2.0, 3.0]);
    assert_eq!(out[1].direction, [0.0, 0.0, 1.0]);
    assert_eq!(out[1].speed, 300.0);
}

#[test]
fn the_length_is_one_steps_flight_within_the_limits() {
    let t = tracers();
    let eye = camera([0.0, 50.0, -100.0]);
    let at = |v| t.tracer(&bullet([0.0; 3], v), &eye, &everywhere());
    // 5: 200 m/s gives 6.6 m; 888.12 m/s 10 m.
    assert!(close(length(&at(200.0).unwrap()), 6.6));
    assert!(close(length(&at(888.12).unwrap()), 10.0));
    // Drawn from 60.61 m/s; below, shorter than 2 m.
    assert!(at(60.61).is_some());
    assert!(at(60.6).is_none());
    // 4.1: the comparison is made before rounding to single precision:
    // the fastest speed below the limit gives a product that rounds to 2.
    let product = |v: f32| 33.0 * f64::from(v) * 0.001;
    let mut v = (2.0f64 / 0.033) as f32;
    while product(v) >= 2.0 {
        v = f32::from_bits(v.to_bits() - 1);
    }
    while product(f32::from_bits(v.to_bits() + 1)) < 2.0 {
        v = f32::from_bits(v.to_bits() + 1);
    }
    assert_eq!(product(v) as f32, 2.0);
    assert!(at(v).is_none());
    assert!(at(f32::from_bits(v.to_bits() + 1)).is_some());
}

#[test]
fn a_tracer_near_the_camera_narrows() {
    let t = tracers();
    // The segment runs from P along D: x 0 … 10.
    let w = |eye: Vec3| {
        width(
            &t.tracer(&bullet([0.0; 3], 900.0), &camera(eye), &everywhere())
                .unwrap(),
        )
    };
    // 5: 0.5 m away: 0.04; 0.3 m or nearer: 0.024.
    assert!(close(w([5.0, 0.5, 0.0]), 0.04));
    assert!(close(w([5.0, 0.2, 0.0]), 0.024));
    assert!(close(w([5.0, 0.0, 0.3]), 0.024));
    // Beyond 1 m: the full width.
    assert!(close(w([5.0, 1.0, 0.0]), 0.08));
    // The nearest point is P behind the bullet, the end ahead of it.
    assert!(close(w([-0.5, 0.0, 0.0]), 0.04));
    assert!(close(w([10.5, 0.0, 0.0]), 0.04));
}

#[test]
fn a_tracer_near_the_camera_shortens() {
    let t = tracers();
    let at = |eye: Vec3| {
        t.tracer(&bullet([0.0; 3], 900.0), &camera(eye), &everywhere())
            .unwrap()
    };
    // 4.3: |E − P| = 5 < 10: L = 4.7.
    let tr = at([0.0, 3.0, 4.0]);
    assert!(close(length(&tr), 4.7));
    assert!(close3(tr.trail[0], [-4.7, 0.04, 0.0]));
    // Within 0.3 m the length is negative: the trail runs ahead.
    let tr = at([0.0, 0.0, 0.2]);
    assert!(close(tr.trail[1][0] - tr.trail[0][0], -0.1));
}

#[test]
fn the_quads_face_the_camera() {
    let t = tracers();
    let tr = t
        .tracer(
            &bullet([10.0, 2.0, 5.0], 900.0),
            &camera([0.0, 2.0, -100.0]),
            &everywhere(),
        )
        .unwrap();
    let h = 0.04;
    // 4.6, the head: P ∓ h U ∓ h R.
    assert_eq!(
        tr.head,
        [
            [10.0 - h, 2.0 - h, 5.0],
            [10.0 - h, 2.0 + h, 5.0],
            [10.0 + h, 2.0 - h, 5.0],
            [10.0 + h, 2.0 + h, 5.0],
        ]
    );
    // 5: C = (5, 2, 5), the trail spans x 0 … 10 (v 1 at 0, 0.5 at the
    // bullet); S = D × F = (0, −1, 0).
    assert!(close3(tr.trail[0], [0.0, 2.0 + h, 5.0]));
    assert!(close3(tr.trail[1], [10.0, 2.0 + h, 5.0]));
    assert!(close3(tr.trail[2], [0.0, 2.0 - h, 5.0]));
    assert!(close3(tr.trail[3], [10.0, 2.0 - h, 5.0]));
    assert_eq!((TRAIL_UV[0], TRAIL_UV[1]), ([0.0, 1.0], [0.0, 0.5]));
    assert_eq!(tr.colour, 0xffff_8900);
    // Flying along the view: D × F is 0 and used as it is.
    let mut b = bullet([0.0, 0.0, 50.0], 900.0);
    b.direction = [0.0, 0.0, 1.0];
    let tr = t.tracer(&b, &camera([0.0; 3]), &everywhere()).unwrap();
    assert_eq!(tr.trail[0], tr.trail[2]);
}

#[test]
fn a_tracer_outside_the_frustum_is_not_drawn() {
    let t = tracers();
    let eye = camera([0.0, 50.0, -100.0]);
    // One plane keeping x ≤ 0 (inside-positive, as the frustum keeps
    // them): the sphere about C = P − 5 D, radius 5.
    let frustum = Frustum::new(&[[-1.0, 0.0, 0.0, 0.0]]);
    let at = |x: f32| t.tracer(&bullet([x, 0.0, 0.0], 900.0), &eye, &frustum);
    assert!(at(10.0).is_some());
    assert!(at(10.01).is_none());
    // The frame keeps the bullets' order and drops those without one.
    let mut out = Vec::new();
    let bullets = [
        bullet([1.0, 0.0, 0.0], 900.0),
        bullet([20.0, 0.0, 0.0], 900.0),
        bullet([2.0, 0.0, 0.0], 900.0),
    ];
    t.frame(&bullets, &eye, &frustum, &mut out);
    assert_eq!(
        out.iter().map(|t| t.head[0][0].round()).collect::<Vec<_>>(),
        [1.0, 2.0]
    );
}
