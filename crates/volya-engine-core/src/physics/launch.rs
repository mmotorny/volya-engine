// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The launch of a thrown grenade or bolt (docs/behavior/physics-throwing.md,
//! cited by section; PH-17): the player's launch point (2), the launch
//! transform (2, by weapon-launchers.md 4.2 step 2's placement rule), and
//! the launch activation's velocities, drags and velocity divisors (4).

use crate::collision::geometry::{Vec3, cross};
use crate::physics::shell::IDENTITY;
use volya_engine_formats::model::Mat4;

/// 4 step 2: the factors of the three draws, 32-bit: 2π / 32767, π / 32767
/// and π / 32767 one unit of the last place lower; and the least spin
/// speed, 2π (rad/s).
#[allow(clippy::excessive_precision)]
pub const SPIN_FACTORS: [f32; 3] = [0.000_191_753_45, 0.000_095_876_727, 0.000_095_876_72];
#[allow(clippy::excessive_precision)]
pub const SPIN_LEAST: f32 = 6.283_185_5;

/// 4 step 9: the launch's drags (linear, angular) and velocity divisors
/// (linear, angular).
pub const LAUNCH_DRAGS: (f32, f32) = (0.0, 0.0);
pub const LAUNCH_DIVISORS: (f32, f32) = (1.0, 1.0);
/// 4: the bolt's drags, set after the launch activation.
pub const BOLT_DRAGS: (f32, f32) = (0.0001, 0.05);

/// 2: the player's launch point: its camera manager's position `eye` moved
/// by `missile_throw_offset` `offset` along the rows `rows` of the player's
/// transform, *P* + R[0] · *o*x + R[1] · *o*y + R[2] · *o*z (32-bit floats).
pub fn launch_point(eye: Vec3, rows: [Vec3; 3], offset: Vec3) -> Vec3 {
    let mut p = eye;
    for (row, o) in rows.iter().zip(offset) {
        for c in 0..3 {
            p[c] += row[c] * o;
        }
    }
    p
}

/// 2: the launch transform at point `point` along direction `d` (kept as
/// it is): third row *d*; second row *u* by weapon-launchers.md 4.2 step
/// 2, (0, *d*z, −*d*y) / √(*d*y² + *d*z²) when |*d*x| < |*d*y|, else
/// (−*d*z, 0, *d*x) / √(*d*x² + *d*z²); first row *u* × *d*; position the
/// point.
pub fn launch_transform(point: Vec3, d: Vec3) -> Mat4 {
    let u = if d[0].abs() < d[1].abs() {
        let n = (d[1] * d[1] + d[2] * d[2]).sqrt();
        [0.0, d[2] / n, -d[1] / n]
    } else {
        let n = (d[0] * d[0] + d[2] * d[2]).sqrt();
        [-d[2] / n, 0.0, d[0] / n]
    };
    let first = cross(u, d);
    let mut m = IDENTITY;
    for (r, row) in [first, u, d].into_iter().enumerate() {
        m[r][..3].copy_from_slice(&row);
    }
    m[3][..3].copy_from_slice(&point);
    m
}

/// 4 step 1: the launch's linear velocity, `d` made a unit vector when its
/// squared length exceeds the smallest normal 32-bit float (else `d` as it
/// is) × `force`, the launch speed (m/s).
pub fn launch_velocity(d: Vec3, force: f32) -> Vec3 {
    let squared = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    let unit = if squared > f32::MIN_POSITIVE {
        let n = squared.sqrt();
        d.map(|c| c / n)
    } else {
        d
    };
    unit.map(|c| c * force)
}

/// 4 step 2: the spin of an inventory owner's launch from three draws of
/// the shared generator `r` (in order): φ = *r*1 · 2π / 32767, θ = *r*2 ·
/// π / 32767, ω = 2π + *r*3 · (π / 32767, one unit of the last place
/// lower); **w** = (cos φ sin θ ω, sin φ sin θ ω, cos θ ω), rad/s.
pub fn spin(r: [u32; 3]) -> Vec3 {
    let [phi, theta, extra] = std::array::from_fn(|k| r[k] as f32 * SPIN_FACTORS[k]);
    let omega = SPIN_LEAST + extra;
    [
        phi.cos() * theta.sin() * omega,
        phi.sin() * theta.sin() * omega,
        theta.cos() * omega,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|c| (a[c] - b[c]).abs() < 1e-5)
    }

    /// 7: with `missile_throw_offset` 0.3, 0.5, 0.5 a throw starts 0.3 m
    /// to the side, 0.5 m up and 0.5 m forward of the eye, along the
    /// player's own axes.
    #[test]
    fn the_launch_point_is_the_eye_moved_along_the_player_axes() {
        let rows = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let p = launch_point([10.0, 1.7, 5.0], rows, [0.3, 0.5, 0.5]);
        assert!(near(p, [10.5, 2.2, 4.7]), "{p:?}");
    }

    /// 2, weapon-launchers.md 4.2 step 2: third row d, second row u by
    /// the larger of |dx| and |dy|, first u × d.
    #[test]
    fn the_launch_transform_follows_the_placement_rule() {
        let d = [0.6, 0.0, 0.8];
        let m = launch_transform([1.0, 2.0, 3.0], d);
        assert!(near([m[2][0], m[2][1], m[2][2]], d));
        // |dx| ≥ |dy|: u = (−dz, 0, dx) / √(dx² + dz²).
        assert!(near([m[1][0], m[1][1], m[1][2]], [-0.8, 0.0, 0.6]));
        assert!(near(
            [m[0][0], m[0][1], m[0][2]],
            cross([-0.8, 0.0, 0.6], d)
        ));
        assert_eq!([m[3][0], m[3][1], m[3][2], m[3][3]], [1.0, 2.0, 3.0, 1.0]);
        // |dx| < |dy|: u = (0, dz, −dy) / √(dy² + dz²).
        let m = launch_transform([0.0; 3], [0.0, 0.6, 0.8]);
        assert!(near([m[1][0], m[1][1], m[1][2]], [0.0, 0.8, -0.6]));
        // d is kept as it is, not made a unit vector.
        let m = launch_transform([0.0; 3], [0.0, 0.0, 2.0]);
        assert_eq!([m[2][0], m[2][1], m[2][2]], [0.0, 0.0, 2.0]);
    }

    /// 4 step 1: the force is the launch speed along d made a unit vector;
    /// a d too short is kept as it is.
    #[test]
    fn the_force_is_the_launch_speed() {
        assert!(near(
            launch_velocity([0.0, 3.0, 4.0], 30.0),
            [0.0, 18.0, 24.0]
        ));
        let tiny = [f32::MIN_POSITIVE / 2.0, 0.0, 0.0];
        assert_eq!(launch_velocity(tiny, 2.0), [f32::MIN_POSITIVE, 0.0, 0.0]);
    }

    /// 4 step 2: the draws' factors and the spin's speed between 2π and 3π.
    #[test]
    fn the_spin_has_a_speed_between_two_and_three_pi() {
        let pi = std::f32::consts::PI;
        assert_eq!(SPIN_FACTORS[0], 2.0 * pi / 32767.0);
        assert_eq!(SPIN_FACTORS[1], pi / 32767.0);
        assert_eq!(SPIN_FACTORS[2].to_bits(), SPIN_FACTORS[1].to_bits() - 1);
        assert_eq!(SPIN_LEAST, 2.0 * pi);
        // θ = 0: about +z, whatever φ.
        assert_eq!(spin([123, 0, 0]), [0.0, 0.0, SPIN_LEAST]);
        let w = spin([8191, 16383, 32767]);
        let speed = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        assert!((speed - (SPIN_LEAST + 32767.0 * SPIN_FACTORS[2])).abs() < 1e-4);
        assert!((speed - 3.0 * pi).abs() < 1e-4, "about 3π at most");
        // φ ≈ π / 2, θ ≈ π / 2: about +y.
        assert!(w[1] > 0.99 * speed, "{w:?}");
    }
}
