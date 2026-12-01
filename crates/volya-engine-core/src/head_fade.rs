// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The VR view's fade as a tracked head enters level geometry
//! (docs/architecture/vr.md, Camera, movement and comfort): an approved
//! addition for unclamped 1:1 head tracking, not the original's
//! behaviour. The head's near sphere fades the view as a solid collision
//! triangle comes within [`RADIUS`] of the eye, fully black at
//! [`BLACK_RADIUS`]; a head whose path from the body's eye crosses a solid
//! triangle (put through a wall) sees black.

use crate::collision::CollisionWorld;
use crate::collision::geometry::{Vec3, closest_point, length, scale, segment_hits_triangle, sub};

/// Distance from the eye at which geometry starts fading the view, metres
/// (the stereo near plane's 0.1 m, `XR_WORLD_NEAR`: nearer geometry would
/// be clipped).
pub const RADIUS: f32 = 0.1;
/// Distance from the eye at which the view is black, metres.
pub const BLACK_RADIUS: f32 = 0.05;

/// How far the view at `eye` is faded to black, 0 (clear) … 1 (black):
/// by the nearest solid triangle of `world` within [`RADIUS`], and 1 when
/// the segment from `body_eye` (the eye the body carries, inside its
/// collision shape) to `eye` crosses one. `scratch` holds the triangles
/// queried.
pub fn fade(world: &CollisionWorld, body_eye: Vec3, eye: Vec3, scratch: &mut Vec<u32>) -> f32 {
    if eye.iter().chain(&body_eye).any(|v| !v.is_finite()) {
        return 0.0;
    }
    let min = std::array::from_fn(|k| body_eye[k].min(eye[k]) - RADIUS);
    let max = std::array::from_fn(|k| body_eye[k].max(eye[k]) + RADIUS);
    scratch.clear();
    world.query(min, max, scratch);
    let path = sub(eye, body_eye);
    let path_length = length(path);
    let direction = (path_length > 1e-6).then(|| scale(path, 1.0 / path_length));
    let mut nearest = f32::INFINITY;
    for &t in scratch.iter() {
        if !world.is_solid(t) {
            continue;
        }
        let corners = world.corners(t);
        if let Some(d) = direction
            && segment_hits_triangle(body_eye, d, path_length, &corners)
        {
            return 1.0;
        }
        nearest = nearest.min(length(sub(eye, closest_point(eye, &corners))));
    }
    ((RADIUS - nearest) / (RADIUS - BLACK_RADIUS)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::test_world::Builder;

    /// A solid wall in the plane x = 1 and a pass-through bush in x = −1.
    fn world() -> CollisionWorld {
        let mut b = Builder::default();
        b.wall_x(1.0, [0.0, 3.0], [-2.0, 2.0], true);
        b.quad(
            [
                [-1.0, 0.0, 2.0],
                [-1.0, 3.0, 2.0],
                [-1.0, 3.0, -2.0],
                [-1.0, 0.0, -2.0],
            ],
            2,
        );
        b.world()
    }

    fn at(eye: Vec3) -> f32 {
        fade(&world(), [0.0, 1.5, 0.0], eye, &mut Vec::new())
    }

    #[test]
    fn clear_away_from_geometry() {
        assert_eq!(at([0.0, 1.5, 0.0]), 0.0);
        assert_eq!(at([1.0 - RADIUS, 1.5, 0.0]), 0.0);
    }

    #[test]
    fn fades_as_the_near_sphere_enters_a_wall() {
        let half = 1.0 - (RADIUS + BLACK_RADIUS) / 2.0;
        assert!((at([half, 1.5, 0.0]) - 0.5).abs() < 1e-3);
        assert_eq!(at([1.0 - BLACK_RADIUS / 2.0, 1.5, 0.0]), 1.0);
    }

    #[test]
    fn black_through_a_wall() {
        assert_eq!(at([1.5, 1.5, 0.0]), 1.0);
    }

    #[test]
    fn pass_through_material_does_not_fade() {
        assert_eq!(at([-1.0, 1.5, 0.0]), 0.0);
        assert_eq!(at([-1.5, 1.5, 0.0]), 0.0);
    }
}
