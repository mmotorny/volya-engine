// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Bullet tracers (docs/behavior/bullet-tracers.md, WP-8, cited by
//! section): the settings and the colour table (1), the copy of the
//! bullets taken at the hand-over that the frame's tracers are drawn from
//! (3), and one tracer's length, width, visibility, colour and two quads
//! (4.1 – 4.6). Which bullets carry the tracer flag and colour index (2)
//! is the shot's ([`super::firing`]); the drawing state (4.7) is the
//! renderer's.
//!
//! TODO(#1734): which depth buffer the tracers are tested against when
//! the frame goes through a target of its own, and the view and
//! projection they are drawn with (ours: the frame's, in the world pass
//! after every step of static-shading.md 10.3).

use std::io;

use crate::collision::geometry::{Vec3, add, cross, dot, scale, sub};
use crate::config::{Config, value};
use crate::visibility::Frustum;

use super::flight::FlyingBullet;

/// `[bullet_manager]`'s tracer keys (1.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TracerSettings {
    /// `tracer_width`, m.
    pub width: f32,
    /// `tracer_length_max`, m.
    pub length_max: f32,
    /// `tracer_length_min`, m: shorter tracers are not drawn.
    pub length_min: f32,
}

impl TracerSettings {
    /// `[bullet_manager]` of `system`; a missing key is an error of
    /// reading the configuration (ltx-config.md).
    pub fn read(system: &Config) -> io::Result<Self> {
        let s = |key: &str| system.read("bullet_manager", key).map(value::float);
        Ok(Self {
            width: s("tracer_width")?,
            length_max: s("tracer_length_max")?,
            length_min: s("tracer_length_min")?,
        })
    }
}

/// The section of the colour table (1.2).
const COLOUR_SECTION: &str = "tracers_color_table";

/// The most keys the table reads (1.2).
const MOST_COLOURS: usize = 255;

/// The colour table (1.2): each colour as `0xAARRGGBB`, alpha 255.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TracerColours(pub Vec<u32>);

impl TracerColours {
    /// `[tracers_color_table]` of `system`: `color_0`, `color_1`, … up to
    /// the first missing key, at most 255.
    pub fn read(system: &Config) -> io::Result<Self> {
        let mut colours = Vec::new();
        for n in 0..MOST_COLOURS {
            let key = format!("color_{n}");
            let Some(v) = system.get(COLOUR_SECTION, &key) else {
                break;
            };
            colours.push(colour(v.unwrap_or_default()).ok_or_else(|| {
                // TODO(#1854): what a value that is not three numbers gives
                // is unestablished; ours fails the reading.
                super::invalid(format!(
                    "[{COLOUR_SECTION}] {key}: not three numbers: {v:?}"
                ))
            })?);
        }
        Ok(Self(colours))
    }

    /// The colour of index `index` (4.5): entry 0 for an index not below
    /// the number of colours; `None` for an empty table.
    pub fn colour(&self, index: u8) -> Option<u32> {
        // TODO(#1854): an empty table's entry 0 is unestablished; ours
        // draws no tracer.
        (self.0.get(usize::from(index)).or_else(|| self.0.first())).copied()
    }
}

/// A colour value (1.2): red, green and blue each times 255 in single
/// precision, rounded toward minus infinity and kept within 0 … 255.
fn colour(v: &str) -> Option<u32> {
    let mut parts = value::list(v);
    let mut byte = || {
        let (x, _) = value::scan_double(parts.next()?)?;
        Some(((x as f32 * 255.0).floor().clamp(0.0, 255.0)) as u32)
    };
    let (r, g, b) = (byte()?, byte()?, byte()?);
    if parts.next().is_some() {
        return None;
    }
    Some(0xff00_0000 | r << 16 | g << 8 | b)
}

/// A bullet of the copy taken at the hand-over (3) that gets a tracer: its
/// tracer flag set and stepped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TracerBullet {
    /// **P**.
    pub position: Vec3,
    /// **D**, a unit vector.
    pub direction: Vec3,
    /// *v*.
    pub speed: f32,
    /// The colour index.
    pub colour: u8,
}

/// The copy of the bullet list at the hand-over (3) into `out`, in the
/// list's order: the bullets whose tracer flag is set and that have
/// stepped.
pub fn copy(bullets: &[FlyingBullet], out: &mut Vec<TracerBullet>) {
    out.clear();
    out.extend(
        (bullets.iter())
            .filter(|b| b.made.tracer && b.stepped)
            .map(|b| TracerBullet {
                position: b.position,
                direction: b.direction,
                speed: b.speed,
                colour: b.made.tracer_color,
            }),
    );
}

/// The frame's camera as drawn (conventions): position **E**, direction
/// **F**, up **U** and right **R**.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TracerCamera {
    pub eye: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub right: Vec3,
}

/// The head's texture coordinates, by vertex (4.6).
pub const HEAD_UV: [[f32; 2]; 4] = [[0.0, 1.0], [0.0, 0.0], [1.0, 1.0], [1.0, 0.0]];

/// The trail's texture coordinates, by vertex (4.6).
pub const TRAIL_UV: [[f32; 2]; 4] = [[0.0, 1.0], [0.0, 0.5], [1.0, 1.0], [1.0, 0.5]];

/// One tracer's two quads (4.6), each drawn as the triangles (0, 1, 2)
/// and (3, 2, 1), the head first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tracer {
    pub head: [Vec3; 4],
    pub trail: [Vec3; 4],
    /// Every vertex's colour, `0xAARRGGBB` (4.5).
    pub colour: u32,
}

/// The least squared distance from the camera at which a tracer keeps its
/// width (4.2).
const NARROWING: f32 = 1.0;
/// The least squared distance the narrowing takes (4.2).
const NARROWEST: f32 = 0.09;
/// How much shorter than the distance to the camera a tracer near it is
/// (4.3).
const NEAR_GAP: f32 = 0.3;

/// The tracers' settings and colours, with the bullets' step.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracers {
    pub settings: TracerSettings,
    pub colours: TracerColours,
    /// `time_step`, ms (bullet-flight.md 1.3).
    pub time_step: u32,
}

impl Tracers {
    /// Settings, colours and the step read from `system`.
    pub fn read(system: &Config, time_step: u32) -> io::Result<Self> {
        Ok(Self {
            settings: TracerSettings::read(system)?,
            colours: TracerColours::read(system)?,
            time_step,
        })
    }

    /// The frame's tracers (4.1 – 4.6) of `bullets`, in their order, for
    /// `camera` and the camera pass's frustum `frustum`, into `out`.
    pub fn frame(
        &self,
        bullets: &[TracerBullet],
        camera: &TracerCamera,
        frustum: &Frustum,
        out: &mut Vec<Tracer>,
    ) {
        out.clear();
        out.extend((bullets.iter()).filter_map(|b| self.tracer(b, camera, frustum)));
    }

    /// One bullet's tracer, `None` when it has none this frame.
    pub fn tracer(
        &self,
        b: &TracerBullet,
        camera: &TracerCamera,
        frustum: &Frustum,
    ) -> Option<Tracer> {
        let s = &self.settings;
        let (p, d, e) = (b.position, b.direction, camera.eye);
        // 4.1: compared before rounding to single precision.
        let l = f64::from(self.time_step) * f64::from(b.speed) * 0.001;
        if f64::from(s.length_min) > l {
            return None;
        }
        let mut l = (l as f32).min(s.length_max);
        // 4.2.
        let mut w = s.width;
        let to_eye = sub(e, p);
        let dl = scale(d, l);
        let t = dot(to_eye, dl);
        let nearest = if t <= 0.0 {
            p
        } else if t >= l * l {
            add(p, dl)
        } else {
            add(p, scale(dl, t / (l * l)))
        };
        let off = sub(e, nearest);
        let d2 = dot(off, off);
        if d2 < NARROWING {
            w *= d2.max(NARROWEST).sqrt();
        }
        // 4.3.
        let eye2 = dot(to_eye, to_eye);
        if eye2 < l * l {
            l = eye2.sqrt() - NEAR_GAP;
        }
        // 4.4.
        let c = add(p, scale(d, -0.5 * l));
        if !frustum.meets(c, 0.5 * l) {
            return None;
        }
        // 4.5.
        let colour = self.colours.colour(b.colour)?;
        // 4.6.
        let h = w / 2.0;
        let (u, r) = (scale(camera.up, h), scale(camera.right, h));
        let head = [
            sub(sub(p, u), r),
            sub(add(p, u), r),
            add(sub(p, u), r),
            add(add(p, u), r),
        ];
        let mut side = cross(d, camera.forward);
        let s2 = dot(side, side);
        if s2 > f32::MIN_POSITIVE {
            side = scale(side, 1.0 / s2.sqrt());
        }
        let a = scale(side, h);
        let half = scale(d, l / 2.0);
        let trail = [
            sub(sub(c, half), a),
            sub(add(c, half), a),
            add(sub(c, half), a),
            add(add(c, half), a),
        ];
        Some(Tracer {
            head,
            trail,
            colour,
        })
    }
}

#[cfg(test)]
mod tests;
