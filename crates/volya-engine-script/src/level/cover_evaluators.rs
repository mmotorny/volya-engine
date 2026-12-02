// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalker's cover evaluators (docs/behavior/stalker-combat.md 5.6):
//! danger-cover, far, safe and best, each valuing the cover points one
//! cover search (stalker-danger.md 5.2, [`crate::game_object::covers`]) offers it, in the
//! search's order. An [`Evaluator`] is one search's: it is made with the
//! search's threat point, limits and centre, and keeps the best value and
//! the result.

use std::f32::consts::{FRAC_2_PI, FRAC_PI_2, PI, TAU};

use volya_engine_core::simulation::level_graph::LevelGraph;

use super::vertices::cover_in_direction;

type Vec3 = [f32; 3];

/// The best value a search starts with (5.6).
pub const START_BEST: f32 = 1_000.0;

/// The danger-cover evaluator's weight threshold (5.6, SD 5.2 step 3).
const WEIGHT_EPSILON: f32 = 1e-7;

/// The bonus of the step test (5.6).
const STEP_BONUS: f32 = 10.0;

/// The squared length below which the safe evaluator leaves a vector
/// unnormalised (5.6): `f32::MIN_POSITIVE`.
const TINY: f32 = 1.175_494_4e-38;

/// Which evaluator (5.6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    DangerCover,
    Far,
    /// With the safe direction found at the search's start.
    Safe,
    Best,
}

/// What a search gives its evaluator (5.6): the threat point *P*, the
/// minimum *m*, the maximum *M* and the third value *k*.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Threat {
    pub point: Vec3,
    pub min: f32,
    pub max: f32,
    pub third: f32,
}

/// A cover point a search offers: its place in the level's cover data,
/// its position and level vertex, and the search's weight *w* for it (SD
/// 5.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub index: usize,
    pub position: Vec3,
    pub level_vertex: u32,
    pub weight: f32,
}

/// One search's evaluator (5.6).
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluator {
    kind: Kind,
    threat: Threat,
    /// The distance *s* from the search's centre to *P*.
    s: f32,
    best: f32,
    /// The result's place in the level's cover data.
    result: Option<usize>,
    /// The safe direction **D**.
    safe: Option<Vec3>,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length2(v: Vec3) -> f32 {
    v[0] * v[0] + v[1] * v[1] + v[2] * v[2]
}

impl Evaluator {
    /// The danger-cover, far or best evaluator of a new search around
    /// `centre` (5.6). The safe evaluator is made by [`Evaluator::safe`].
    pub fn new(kind: Kind, threat: Threat, centre: Vec3) -> Self {
        Evaluator {
            kind,
            threat,
            s: length2(sub(centre, threat.point)).sqrt(),
            best: START_BEST,
            result: None,
            safe: None,
        }
    }

    /// The safe evaluator of a new search around `centre`, given the cover
    /// values `cover` of the level vertex *V* (5.6): the safe direction is
    /// found, and the best becomes −1 (steps 1 – 3): the covers are valued
    /// against that −1, never against the greatest windowed cover.
    pub fn safe(threat: Threat, centre: Vec3, cover: [u8; 4]) -> Self {
        Evaluator {
            kind: Kind::Safe,
            best: -1.0,
            safe: Some(safe_direction(cover).0),
            ..Evaluator::new(Kind::Safe, threat, centre)
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The best value so far.
    pub fn best(&self) -> f32 {
        self.best
    }

    /// The result so far: the taken cover's place in the level's cover
    /// data.
    pub fn result(&self) -> Option<usize> {
        self.result
    }

    /// The limits (5.6): whether cover `c` at squared distance `d2` from
    /// *P* is skipped. The comparison with the minimum uses the root before
    /// it is rounded to single precision.
    fn skipped(&self, d2: f32) -> bool {
        let root = f64::from(d2).sqrt();
        let d = root as f32;
        let t = &self.threat;
        (root <= f64::from(t.min) && d < self.s) || (d >= t.max && d > self.s)
    }

    /// Whether cover `c` is skipped without a value: the limits, and for
    /// the danger-cover evaluator only the weight test (a weight below
    /// 10⁻⁷; the far, safe and best evaluators value such a cover).
    pub fn skips(&self, c: &Offer) -> bool {
        self.skipped(length2(sub(self.threat.point, c.position)))
            || (self.kind == Kind::DangerCover && c.weight.abs() < WEIGHT_EPSILON)
    }

    /// Values cover `c` (5.6), with `graph` the level graph its vertex
    /// belongs to (the danger-cover evaluator reads its cover values and
    /// the step test); whether it was taken.
    pub fn offer(&mut self, c: &Offer, graph: &LevelGraph) -> Result<bool, String> {
        let p = self.threat.point;
        let d2 = length2(sub(p, c.position));
        if self.skipped(d2) {
            return Ok(false);
        }
        let d = d2.sqrt();
        let taken = match self.kind {
            Kind::DangerCover => {
                if c.weight.abs() < WEIGHT_EPSILON {
                    return Ok(false);
                }
                let Some(value) = danger_cover_value(graph, c.level_vertex, sub(p, c.position))
                else {
                    return Err(format!(
                        "the danger-cover evaluator: the cover's level vertex {} is beyond the level",
                        c.level_vertex
                    ));
                };
                let value = value / c.weight;
                // A tie is taken when the cover is listed no later than
                // the result (believed); with no result yet, a value equal
                // to the starting best is not taken.
                let taken = value < self.best
                    || (value == self.best && self.result.is_some_and(|r| c.index <= r));
                self.take(taken, c.index, value)
            }
            Kind::Far => {
                let taken = d < self.s + self.threat.third && d < self.best;
                self.take(taken, c.index, d)
            }
            Kind::Best => {
                let taken = d > self.s - self.threat.third && -d < self.best;
                self.take(taken, c.index, -d)
            }
            Kind::Safe => {
                let direction = self.safe.unwrap_or([0.0, 0.0, 1.0]);
                let mut v = sub(c.position, p);
                let l2 = length2(v);
                if l2 > TINY {
                    let k = 1.0 / l2.sqrt();
                    v = v.map(|x| x * k);
                }
                let value = direction[2] * v[2] + direction[1] * v[1] + direction[0] * v[0];
                self.take(value >= self.best, c.index, value)
            }
        };
        Ok(taken)
    }

    fn take(&mut self, taken: bool, index: usize, value: f32) -> bool {
        if taken {
            self.result = Some(index);
            self.best = value;
        }
        taken
    }
}

/// The danger-cover evaluator's numerator (5.6): `level.cover_in_direction`
/// of `vertex` in direction `u` (N 3.4), plus 10 when the step test from
/// it in that direction holds (LG 3.4); `None` for a vertex beyond the
/// level.
pub fn danger_cover_value(graph: &LevelGraph, vertex: u32, u: Vec3) -> Option<f32> {
    let cover = graph.links.cover(vertex)?;
    let bonus = if graph.step_test(vertex, u) {
        STEP_BONUS
    } else {
        0.0
    };
    Some(cover_in_direction(cover, u) + bonus)
}

/// The cover values the safe evaluator reads for vertex `vertex` (5.6):
/// a valid vertex's own; for −1 (a record without a level vertex), which
/// nothing tests for, those of "vertex −1", the 21 bytes before vertex 0
/// in `level.ai` read in place: its cover bytes are the eighth and ninth
/// bytes of the header's level identifier (LG 1.2, OS 3). `None` for any
/// other vertex beyond the level.
pub fn safe_vertex_cover(graph: &LevelGraph, vertex: u32) -> Option<[u8; 4]> {
    if vertex == volya_engine_core::creature_memory::NO_VERTEX {
        let id = graph.ai.header.identifier;
        let c = u16::from_le_bytes([id[7], id[8]]);
        return Some(std::array::from_fn(|i| ((c >> (4 * i)) & 15) as u8));
    }
    graph
        .valid(vertex)
        .then(|| graph.links.cover(vertex))
        .flatten()
}

/// The windowed cover *W*(*a*) of a vertex whose cover values divided by
/// 15 are `n` (5.6), single precision.
pub fn windowed_cover(n: [f32; 4], a: f32) -> f32 {
    let three_halves = 3.0 * FRAC_PI_2;
    let (start, c, e, q) = if a < FRAC_PI_2 {
        (0.0, n[1], n[0], n[2])
    } else if a < PI {
        (FRAC_PI_2, n[0], n[3], n[1])
    } else if a < three_halves {
        (PI, n[3], n[2], n[0])
    } else {
        (three_halves, n[2], n[1], n[3])
    };
    let t = a - start;
    let g = FRAC_2_PI;
    let (e_slope, q_slope, r) = ((e - c) * g, (q - c) * g, (n[3] - e) * g);
    let b = FRAC_PI_2 - t;
    let f = (t + FRAC_PI_2) - FRAC_PI_2;
    let pi2_8 = (std::f64::consts::PI.powi(2) / 8.0) as f32;
    let pi_4 = std::f32::consts::FRAC_PI_4;
    let pi3_48 = (std::f64::consts::PI.powi(3) / 48.0) as f32;
    b * (c * c / 2.0 + q_slope * b * (c / 2.0 + q_slope * b / 6.0))
        + ((c * (e_slope * pi2_8 + c * pi_4) + e_slope * e_slope * pi3_48)
            + f * (e * e / 2.0 + r * f * (e / 2.0 + r * f / 6.0)))
}

/// The safe direction of a vertex with cover values `cover` (5.6 steps 2
/// and 3): **D** = (−sin *a*\*, 0, cos *a*\*), *a*\* the first heading, in
/// steps of π/180 from 0 while below 2π, with the greatest windowed cover
/// (0 when none is greater than −1); with that greatest value (−1 when
/// none is greater).
pub fn safe_direction(cover: [u8; 4]) -> (Vec3, f32) {
    let n = cover.map(|c| f32::from(c) / 15.0);
    let step = PI / 180.0;
    let (mut greatest, mut at) = (-1.0f32, 0.0f32);
    let mut a = 0.0f32;
    while a < TAU {
        let w = windowed_cover(n, a);
        if w > greatest {
            greatest = w;
            at = a;
        }
        a += step;
    }
    ([-at.sin(), 0.0, at.cos()], greatest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_core::simulation::level_graph::Accessibility;
    use volya_engine_formats::level_ai::{LevelAi, LevelAiHeader, LevelAiLinks, NO_LINK};

    /// Three vertices in a row along +x, the middle one with cover values
    /// `cover`.
    fn level(cover: [u8; 4]) -> (LevelAi, LevelAiLinks) {
        let header = LevelAiHeader {
            vertex_count: 3,
            cell_size: 0.7,
            height_range: 10.0,
            box_min: [0.0; 3],
            box_max: [1.4, 10.0, 0.0],
            identifier: [0; 16],
        };
        let ai = LevelAi::new(header, &[(0, 0), (1, 0), (2, 0)]);
        let links = LevelAiLinks::new(&[
            ([NO_LINK, NO_LINK, 1, NO_LINK], [0; 4]),
            ([0, NO_LINK, 2, NO_LINK], cover),
            ([1, NO_LINK, NO_LINK, NO_LINK], [0; 4]),
        ]);
        (ai, links)
    }

    fn offer(index: usize, position: Vec3) -> Offer {
        Offer {
            index,
            position,
            level_vertex: 1,
            weight: 1.0,
        }
    }

    fn threat(min: f32, max: f32, third: f32) -> Threat {
        Threat {
            point: [0.0; 3],
            min,
            max,
            third,
        }
    }

    /// The limits: nearer than the minimum and nearer than the centre, or
    /// farther than the maximum and farther than the centre, is skipped;
    /// otherwise it is valued.
    #[test]
    fn limits() {
        let (ai, links) = level([0; 4]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        // The centre 5 m from P.
        let mut e = Evaluator::new(Kind::Far, threat(3.0, 8.0, 100.0), [5.0, 0.0, 0.0]);
        assert_eq!(e.offer(&offer(0, [2.0, 0.0, 0.0]), &g), Ok(false));
        assert_eq!(e.offer(&offer(1, [9.0, 0.0, 0.0]), &g), Ok(false));
        assert_eq!(e.offer(&offer(2, [6.0, 0.0, 0.0]), &g), Ok(true));
        // With the centre nearer than the minimum, a nearer cover is still
        // valued.
        let mut e = Evaluator::new(Kind::Far, threat(3.0, 8.0, 100.0), [1.0, 0.0, 0.0]);
        assert_eq!(e.offer(&offer(0, [2.0, 0.0, 0.0]), &g), Ok(true));
    }

    /// Far takes the cover nearest to P within s + k, ties keeping the
    /// earlier; best the farthest beyond s − k.
    #[test]
    fn far_and_best() {
        let (ai, links) = level([0; 4]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        let mut far = Evaluator::new(Kind::Far, threat(0.0, 170.0, 10.0), [5.0, 0.0, 0.0]);
        for (i, x) in [20.0, 6.0, 4.0, 4.0, 14.0].into_iter().enumerate() {
            far.offer(&offer(i, [x, 0.0, 0.0]), &g).unwrap();
        }
        assert_eq!((far.result(), far.best()), (Some(2), 4.0));
        let mut best = Evaluator::new(Kind::Best, threat(0.0, 300.0, 0.0), [5.0, 0.0, 0.0]);
        for (i, x) in [4.0, 9.0, 9.0, 7.0].into_iter().enumerate() {
            best.offer(&offer(i, [x, 0.0, 0.0]), &g).unwrap();
        }
        assert_eq!((best.result(), best.best()), (Some(1), -9.0));
        // Nothing beyond s − k: no result.
        let mut best = Evaluator::new(Kind::Best, threat(0.0, 300.0, 0.0), [5.0, 0.0, 0.0]);
        best.offer(&offer(0, [3.0, 0.0, 0.0]), &g).unwrap();
        assert_eq!(best.result(), None);
    }

    /// Danger-cover: (cover in direction + 10 with the step test) / w, the
    /// smallest winning; a weight below 10⁻⁷ skipped.
    #[test]
    fn danger_cover() {
        // Cover values toward −x, +z, +x, −z: 15 toward −x.
        let (ai, links) = level([15, 0, 0, 0]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        // P at −x of the cover: cover 1 in that direction; the step test
        // toward −x reaches vertex 0.
        let u = [-1.0, 0.0, 0.0];
        let value = danger_cover_value(&g, 1, u).unwrap();
        assert_eq!(value, cover_in_direction([15, 0, 0, 0], u) + 10.0);
        let mut e = Evaluator::new(
            Kind::DangerCover,
            Threat {
                point: [-20.0, 0.0, 0.0],
                ..threat(3.0, 170.0, 3.0)
            },
            [0.0; 3],
        );
        let weighted = Offer {
            weight: 2.0,
            ..offer(0, [0.7, 0.0, 0.0])
        };
        assert_eq!(e.offer(&weighted, &g), Ok(true));
        assert_eq!(e.best(), value / 2.0);
        let skipped = Offer {
            weight: 1e-8,
            ..offer(1, [0.7, 0.0, 0.0])
        };
        assert_eq!(e.offer(&skipped, &g), Ok(false));
        // The same value again from a later cover: not taken; from an
        // earlier one: taken.
        assert_eq!(
            e.offer(
                &Offer {
                    index: 3,
                    ..weighted
                },
                &g
            ),
            Ok(false)
        );
        assert_eq!(
            e.offer(
                &Offer {
                    index: 0,
                    ..weighted
                },
                &g
            ),
            Ok(true)
        );
        // A larger value is not taken.
        assert_eq!(e.offer(&offer(4, [0.7, 0.0, 0.0]), &g), Ok(false));
        assert_eq!(e.result(), Some(0));
    }

    /// With no result yet, a danger-cover value equal to the starting
    /// best is not taken; a later smaller one is.
    #[test]
    fn danger_cover_equal_to_the_start() {
        let (ai, links) = level([0; 4]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        let mut e = Evaluator::new(
            Kind::DangerCover,
            Threat {
                point: [-20.0, 0.0, 0.0],
                ..threat(3.0, 170.0, 3.0)
            },
            [0.0; 3],
        );
        // Cover 0 and the step test toward −x: 10 / 0.01 = 1,000.
        assert_eq!(10.0f32 / 0.01, START_BEST);
        let at_start = Offer {
            weight: 0.01,
            ..offer(0, [0.7, 0.0, 0.0])
        };
        assert_eq!(e.offer(&at_start, &g), Ok(false));
        assert_eq!((e.result(), e.best()), (None, START_BEST));
        assert_eq!(e.offer(&offer(5, [0.7, 0.0, 0.0]), &g), Ok(true));
        assert_eq!((e.result(), e.best()), (Some(5), 10.0));
    }

    /// The far, safe and best evaluators value a cover whose weight is
    /// below 10⁻⁷; the danger-cover evaluator skips it.
    #[test]
    fn the_weight_test_is_danger_cover_only() {
        let (ai, links) = level([0; 4]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        let light = Offer {
            weight: 0.0,
            ..offer(0, [0.0, 0.0, 5.0])
        };
        let t = threat(0.0, 170.0, 10.0);
        for kind in [Kind::Far, Kind::Best] {
            let mut e = Evaluator::new(kind, t, [0.0; 3]);
            assert!(!e.skips(&light));
            assert_eq!(e.offer(&light, &g), Ok(true), "{kind:?}");
        }
        let mut e = Evaluator::safe(t, [0.0; 3], [0; 4]);
        assert_eq!(e.offer(&light, &g), Ok(true));
        let mut e = Evaluator::new(Kind::DangerCover, t, [0.0; 3]);
        assert!(e.skips(&light));
        assert_eq!(e.offer(&light, &g), Ok(false));
    }

    /// The windowed cover of uniform cover 1 is half the integral of 1
    /// over π: π/2; the safe direction of a vertex covered only toward −x
    /// (heading π/2 in N 3.4's sense) points there.
    #[test]
    fn safe() {
        let w = windowed_cover([1.0; 4], 0.3);
        assert!((w - FRAC_PI_2).abs() < 1e-5, "{w}");
        let (d, greatest) = safe_direction([0; 4]);
        assert_eq!(d, [0.0, 0.0, 1.0]);
        assert_eq!(greatest, 0.0);
        let (d, _) = safe_direction([15, 0, 0, 0]);
        assert!(d[0] < -0.99 && d[2].abs() < 0.1, "{d:?}");
        let (ai, links) = level([0; 4]);
        let a = Accessibility::default();
        let g = LevelGraph {
            ai: &ai,
            links: &links,
            accessibility: &a,
        };
        // No cover anywhere: D = +z, the greatest windowed cover 0. The
        // cover straight along +z from P wins; a later tie wins.
        let mut e = Evaluator::safe(threat(0.0, 170.0, 0.0), [0.0; 3], [0; 4]);
        e.offer(&offer(0, [5.0, 0.0, 0.0]), &g).unwrap();
        e.offer(&offer(1, [0.0, 0.0, 5.0]), &g).unwrap();
        e.offer(&offer(2, [0.0, 0.0, 7.0]), &g).unwrap();
        e.offer(&offer(3, [-5.0, 0.0, 0.0]), &g).unwrap();
        assert_eq!(e.result(), Some(2));
        // The covers are valued against the best of −1, not the greatest
        // windowed cover (0 here): a cover whose value is below 0 is
        // taken.
        let mut e = Evaluator::safe(threat(0.0, 170.0, 0.0), [0.0; 3], [0; 4]);
        assert_eq!(e.best(), -1.0);
        assert_eq!(e.offer(&offer(0, [3.0, 0.0, -4.0]), &g), Ok(true));
        assert_eq!((e.result(), e.best()), (Some(0), -0.8));
    }
}
