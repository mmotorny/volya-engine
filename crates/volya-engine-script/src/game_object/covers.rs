// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A stalker's cover searches over the level's cover points
//! (docs/behavior/stalker-danger.md 5.2, cited as SD; stalker-combat.md
//! 5.3 and 6.5, cited as SC; script API X 9): the common search of SD 5.2
//! and the plain search of SC 6.5, both starting from the cover point query
//! (level-graph.md 4.3, cited as LG), each valued by one of the stalker's
//! four evaluators ([`crate::level::cover_evaluators`], SC 5.6), which
//! keeps its previous result for X 9's reuse.
//!
//! The coordinator's enemy list the enemy test reads isn't kept yet
//! (TODO(#1856)): the test finds no enemy.

use super::{GameObject, GameObjects};
use crate::level::CoverPoint;
use crate::level::cover_evaluators::{
    Evaluator, Kind, Offer, START_BEST, Threat, danger_cover_value,
};
use volya_engine_core::simulation::level_graph::{Accessibility, LevelGraph};

/// How long a previous result may be reused, ms (X 9).
const REUSE_MS: u32 = 1_000;
/// X 9's tolerance of a repeated argument.
const SAME: f32 = 1e-5;

/// A search's tests: the plain search of SC 6.5 (SD 5.2's steps 1 and 2
/// without the reservation test, the enemy test, the weight and the
/// reservation), or SD 5.2's common search with its two flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tests {
    Plain,
    Common { enemy_test: bool, reserve: bool },
}

/// A cover search around `centre` within `radius`, valued by evaluator
/// `kind` given `threat` (and the safe evaluator's level vertex *V*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Search {
    pub kind: Kind,
    pub threat: Threat,
    pub vertex: Option<u32>,
    pub centre: [f32; 3],
    pub radius: f32,
    pub tests: Tests,
}

impl Search {
    /// The same arguments, each number within 10⁻⁵ (X 9). TODO(#1886):
    /// which arguments are compared; here all of them and both flags.
    fn same(&self, o: &Search) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= SAME;
        let near3 = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| near(a[i], b[i]));
        let (j, k) = (&self.threat, &o.threat);
        self.kind == o.kind
            && self.tests == o.tests
            && self.vertex == o.vertex
            && near3(self.centre, o.centre)
            && near(self.radius, o.radius)
            && near3(j.point, k.point)
            && near(j.min, k.min)
            && near(j.max, k.max)
            && near(j.third, k.third)
    }
}

/// What an evaluator keeps of its last search that was not reused (X 9).
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    search: Search,
    at: u32,
    restrictions: Option<(Vec<u8>, Vec<u8>)>,
}

/// One evaluator of a stalker: its previous result and what X 9's reuse
/// compares.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvaluatorState {
    pub previous: Option<CoverPoint>,
    kept: Option<Kept>,
}

impl EvaluatorState {
    /// Its time reset, so X 9's reuse does not apply (SD 3.1 step 2, SC
    /// 6.10's forgetting); the previous result stays.
    pub fn forget(&mut self) {
        self.kept = None;
    }
}

/// A stalker's four cover evaluators (SC 5.6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoverEvaluators {
    pub danger_cover: EvaluatorState,
    pub far: EvaluatorState,
    pub safe: EvaluatorState,
    pub best: EvaluatorState,
}

impl CoverEvaluators {
    pub fn get_mut(&mut self, kind: Kind) -> &mut EvaluatorState {
        match kind {
            Kind::DangerCover => &mut self.danger_cover,
            Kind::Far => &mut self.far,
            Kind::Safe => &mut self.safe,
            Kind::Best => &mut self.best,
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn distance2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    distance2(a, b).sqrt()
}

fn position(o: &GameObject) -> [f32; 3] {
    let p = o.placement[3];
    [p[0], p[1], p[2]]
}

/// A cover point offered to an evaluator with weight `weight`; its place
/// in the level's cover data is its vertex (the points are made in vertex
/// order, LG 2.4; that a lower vertex lies earlier in memory is believed,
/// SD 5.1).
fn offer(c: CoverPoint, weight: f32) -> Offer {
    Offer {
        index: c.level_vertex as usize,
        position: c.position,
        level_vertex: c.level_vertex,
        weight,
    }
}

/// One search's evaluator with the cover it last took.
struct Valuing {
    evaluator: Evaluator,
    taken: Option<CoverPoint>,
}

impl Valuing {
    /// A new search's evaluator; the safe evaluator reads *V*'s cover
    /// values in `g`.
    fn new(search: &Search, g: &LevelGraph) -> Result<Self, String> {
        let evaluator = match search.kind {
            Kind::Safe => {
                let cover = (search.vertex)
                    .filter(|&v| g.valid(v))
                    .and_then(|v| g.links.cover(v))
                    .ok_or_else(|| {
                        "the safe cover evaluator: what it reads for a record without a level \
                         vertex is not followed yet (TODO(#1895))"
                            .to_owned()
                    })?;
                Evaluator::safe(search.threat, search.centre, cover)
            }
            kind => Evaluator::new(kind, search.threat, search.centre),
        };
        Ok(Valuing {
            evaluator,
            taken: None,
        })
    }

    fn offer(&mut self, g: &LevelGraph, c: CoverPoint, weight: f32) -> Result<(), String> {
        if self.evaluator.offer(&offer(c, weight), g)? {
            self.taken = Some(c);
        }
        Ok(())
    }

    fn result(&self) -> Result<Option<CoverPoint>, String> {
        self.evaluator.result()?;
        Ok(self.taken)
    }
}

/// What the common search reads of the stalker's coordinator.
struct Coordinator {
    bit: u32,
    /// The other members' positions and covers.
    members: Vec<([f32; 3], Option<CoverPoint>)>,
    locations: Vec<super::senses::DangerLocation>,
}

impl Coordinator {
    /// The weight *w* of cover `c` (SD 5.2).
    fn weight(&self, now: u32, c: CoverPoint) -> f32 {
        let mut w = 1.0f32;
        for l in &self.locations {
            let active = u64::from(now) <= u64::from(l.start) + u64::from(l.interval);
            if active
                && l.mask & self.bit != 0
                && distance(l.position, c.position) + 1.0 <= l.radius
            {
                w *= now.wrapping_sub(l.start) as f32 / l.interval as f32;
            }
        }
        w
    }

    /// The reservation test (SD 5.2) of cover `c` for the stalker at `me`;
    /// with `enemy_test`, the coordinator's enemy list too (TODO(#1856):
    /// not kept, so no enemy is found). TODO(#1888): "within" taken as
    /// inclusive.
    fn passes(&self, me: [f32; 3], c: CoverPoint, _enemy_test: bool) -> bool {
        let mine = distance2(me, c.position) + 2.0;
        !self.members.iter().any(|&(at, cover)| {
            cover.is_some_and(|m| {
                distance2(m.position, c.position) <= 25.0 && distance2(at, m.position) <= mine
            })
        })
    }
}

impl GameObjects {
    /// Stalker `id`'s evaluator `kind`.
    fn evaluator(&mut self, id: u16, kind: Kind) -> Result<&mut EvaluatorState, String> {
        (self.get_mut(id).and_then(|o| o.stalker.as_mut()))
            .map(|s| s.cover_evaluators.get_mut(kind))
            .ok_or_else(|| format!("the cover search: object {id} is not a stalker"))
    }

    /// Forgets stalker `id`'s evaluator `kind`'s time (SD 3.1 step 2).
    pub fn forget_cover(&mut self, id: u16, kind: Kind) -> Result<(), String> {
        self.evaluator(id, kind).map(EvaluatorState::forget)
    }

    fn coordinator(&self, id: u16) -> Coordinator {
        let bit = self.senses.bit(id);
        let Some(group) = self.senses.group_of(id) else {
            return Coordinator {
                bit,
                members: Vec::new(),
                locations: Vec::new(),
            };
        };
        let members = (group.coordinator.iter())
            .filter(|&&m| m != id)
            .filter_map(|&m| self.get(m))
            .map(|o| {
                let cover = o.stalker.as_ref().and_then(|s| s.coordinator_cover);
                (position(o), cover)
            })
            .collect();
        Coordinator {
            bit,
            members,
            locations: group.danger_locations.clone(),
        }
    }

    fn stalker_position(&self, id: u16) -> Result<[f32; 3], String> {
        (self.get(id).map(position)).ok_or_else(|| format!("the cover search: object {id} is gone"))
    }

    /// A cover search of stalker `id` at time `now` (SD 5.2; SC 6.5's
    /// plain search): its evaluator's result, `None` when nothing was
    /// found.
    pub fn cover_search(
        &mut self,
        id: u16,
        search: Search,
        now: u32,
    ) -> Result<Option<CoverPoint>, String> {
        // TODO(#1886): the restrictions' change test compares the
        // combined texts.
        let restrictions = self.combined_restrictions(id);
        let state = self.evaluator(id, search.kind)?.clone();
        // Step 1.
        if let Some(k) = &state.kept
            && k.search.same(&search)
            && now.wrapping_sub(k.at) < REUSE_MS
            && k.restrictions == restrictions
        {
            return Ok(state.previous);
        }
        // Step 2: without a level graph there are no cover points.
        let result = match self.level_graph.clone() {
            None => None,
            Some(level) => {
                let found = (level.cover_points)
                    .query(search.centre, search.radius)
                    .map_err(|_| {
                        "the cover search: the level's cover points exceed their storage \
                         (unestablished, TODO(#1889))"
                            .to_owned()
                    })?;
                let accessibility = Accessibility::default();
                let g = LevelGraph {
                    ai: &level.ai,
                    links: &level.links,
                    accessibility: &accessibility,
                };
                let me = self.stalker_position(id)?;
                let coordinator = self.coordinator(id);
                let mut valuing = Valuing::new(&search, &g)?;
                let common = match search.tests {
                    Tests::Plain => None,
                    Tests::Common { enemy_test, .. } => Some(enemy_test),
                };
                let weight = |c: CoverPoint| match common {
                    Some(_) => coordinator.weight(now, c),
                    None => 1.0,
                };
                // The previous result first, when within 3 × radius.
                // TODO(#1888): with no further test.
                let r = search.radius;
                if let Some(p) = state.previous
                    && distance2(p.position, search.centre) <= 9.0 * r * r
                {
                    valuing.offer(&g, p, weight(p))?;
                }
                // TODO(#1888): "within" taken as inclusive.
                let centre = search.centre;
                let candidates: Vec<CoverPoint> = (found.into_iter())
                    .filter(|c| distance2(c.position, centre) <= r * r)
                    .filter(|c| (c.position[1] - centre[1]).abs() <= 3.0)
                    .collect();
                // TODO(#1888): the accessibility of the cover point's
                // vertex (CH-9 3.3).
                let accessible = self
                    .with_restrictions(id, |g, r, _| {
                        (candidates.iter())
                            .map(|c| r.accessible_vertex(g, c.level_vertex))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_else(|| vec![true; candidates.len()]);
                for (c, ok) in candidates.into_iter().zip(accessible) {
                    if !ok {
                        continue;
                    }
                    if let Some(enemy_test) = common
                        && !coordinator.passes(me, c, enemy_test)
                    {
                        continue;
                    }
                    valuing.offer(&g, c, weight(c))?;
                }
                valuing.result()?
            }
        };
        let state = self.evaluator(id, search.kind)?;
        state.previous = result;
        state.kept = Some(Kept {
            search,
            at: now,
            restrictions,
        });
        // Step 4.
        if let Tests::Common { reserve: true, .. } = search.tests {
            self.reserve(id, result);
        }
        Ok(result)
    }

    /// The reservation (SD 5.2 step 4): stalker `id`'s cover becomes
    /// `result`, and every other member whose cover lies within 5 m of it
    /// loses its cover (TODO(#1888): inclusive).
    fn reserve(&mut self, id: u16, result: Option<CoverPoint>) {
        if let Some(s) = self.get_mut(id).and_then(|o| o.stalker.as_mut()) {
            s.coordinator_cover = result;
        }
        let Some(r) = result else {
            return;
        };
        let members: Vec<u16> = (self.senses.group_of(id))
            .map(|g| g.coordinator.iter().copied().filter(|&m| m != id).collect())
            .unwrap_or_default();
        for m in members {
            if let Some(s) = self.get_mut(m).and_then(|o| o.stalker.as_mut())
                && s.coordinator_cover
                    .is_some_and(|c| distance2(c.position, r.position) <= 25.0)
            {
                s.coordinator_cover = None;
            }
        }
    }

    /// The danger-cover evaluator's value now of `cover` for stalker `id`
    /// given `threat` (SC 5.3 step 1): its best after valuing the cover,
    /// with *s* the distance from the stalker to *P* and the cover's
    /// weight: the smaller of the cover's value and 1,000, or 1,000 when it
    /// skips the cover. The cover, when taken (a value below 1,000), or
    /// none becomes the evaluator's previous result (TODO(#1886): nothing
    /// else it keeps changes).
    pub fn cover_value_now(
        &mut self,
        id: u16,
        threat: Threat,
        cover: CoverPoint,
        now: u32,
    ) -> Result<f32, String> {
        let level = (self.level_graph.clone())
            .ok_or("the cover search: a cover point without a level graph")?;
        let accessibility = Accessibility::default();
        let g = LevelGraph {
            ai: &level.ai,
            links: &level.links,
            accessibility: &accessibility,
        };
        let me = self.stalker_position(id)?;
        let w = self.coordinator(id).weight(now, cover);
        let evaluator = Evaluator::new(Kind::DangerCover, threat, me);
        let value = if evaluator.skips(&offer(cover, w)) {
            START_BEST
        } else {
            let u = sub(threat.point, cover.position);
            let value = danger_cover_value(&g, cover.level_vertex, u)
                .ok_or("the cover search: a cover point beyond the level")?
                / w;
            value.min(START_BEST)
        };
        let taken = value < START_BEST;
        self.evaluator(id, Kind::DangerCover)?.previous = taken.then_some(cover);
        Ok(value)
    }
}

#[cfg(test)]
mod tests;
