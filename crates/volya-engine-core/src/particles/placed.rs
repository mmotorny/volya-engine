// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's particle objects. The effects a level places through
//! `level.ps_static` (docs/behavior/level-placed-effects.md): one instance
//! per record, placed once, played and updated once at the load, then
//! updated by the engine's scheduler with a period growing with the
//! camera's distance. The zones' idle effects
//! (docs/behavior/zone-idle-effects.md section 4.5: made at a zone's first
//! idle start, stopped and played again with its state) and the weather's
//! ambient effects (docs/behavior/weather-ambient-effects.md section 3: made
//! by the ambient rule, removed once they no longer play) are particle
//! objects of the same kind, scheduled and drawn as P8's (P9 4.5, P11 3.3).
//!
//! A weapon's shot effects (docs/behavior/shot-effects.md 4.1) are effect
//! objects of the same kind with a life, an auto-remove switch and a
//! transform of their own ([`PlacedEffects::add_with_life`],
//! [`PlacedEffects::place_fixed`]).
//!
//! The drawing update of section 5.3 is [`PlacedEffects::draw_update`],
//! which the level runs for the instances it draws. The scheduler's pass
//! and its time budget are [`crate::scheduler`]'s (autosave-timing.md
//! 2.3.2, 2.3.3): in the level the zones' tasks share the pass
//! ([`crate::zones::Zones::frame`]).

use std::sync::Arc;

use volya_engine_formats::particles::{Library, PlacedRecord};

use super::random::Shared;
use super::{
    EffectInstance, GroupInstance, IDENTITY, Matrix, Mode, Random, STEP_MS, Sphere, Vec3,
    place_point, sub,
};
use crate::collision::CollisionWorld;
use crate::scheduler;

/// What a record made (section 2).
#[derive(Clone, Debug)]
pub enum Instance {
    Effect(EffectInstance),
    Group(GroupInstance),
}

impl Instance {
    /// The instance of `name`: among the library's effects first, its
    /// groups second (P8 2, P9 4.5, P11 3.1). A name that is neither, or a
    /// group a member of which names no effect, is the game's assertion
    /// failure: an error here.
    pub fn make(library: &Library, name: &str) -> Result<Self, String> {
        if let Some(i) = library.effect(name) {
            Ok(Instance::Effect(EffectInstance::new(
                i,
                library.effect_at(i),
            )))
        } else if let Some(g) = library.group(name) {
            Ok(Instance::Group(
                GroupInstance::new(library, g).map_err(|e| format!("{name}: {e}"))?,
            ))
        } else {
            Err(format!("{name}: Particle effect or group doesn't exist"))
        }
    }

    /// Places it by `m` with velocity `w` (P2 5, P6 3).
    pub fn place(&mut self, m: &Matrix, w: Vec3, mode: Mode) {
        match self {
            Instance::Effect(i) => i.place(m, w, mode),
            Instance::Group(g) => g.place(m, w, mode),
        }
    }

    /// Play (P2 7, P6 3).
    pub fn play(&mut self) {
        match self {
            Instance::Effect(i) => i.play(),
            Instance::Group(g) => g.play(),
        }
    }

    /// Deferred stop (P2 7, P6 3).
    pub fn stop_deferred(&mut self) {
        match self {
            Instance::Effect(i) => i.stop_deferred(),
            Instance::Group(g) => g.stop_deferred(),
        }
    }

    /// Immediate stop (P2 7, P6 3).
    pub fn stop_immediate(&mut self) {
        match self {
            Instance::Effect(i) => i.stop_immediate(),
            Instance::Group(g) => g.stop_immediate(),
        }
    }

    fn update(
        &mut self,
        e: u32,
        library: &Library,
        random: &mut Random,
        world: Option<&CollisionWorld>,
    ) {
        match self {
            Instance::Effect(i) => i.update_in(e, random, world),
            Instance::Group(g) => g.update_in(e, library, random, world),
        }
    }

    pub fn sphere(&self) -> Sphere {
        match self {
            Instance::Effect(i) => i.sphere(),
            Instance::Group(g) => g.sphere(),
        }
    }

    /// The bounding box (P2 8.3 step 5, P6 5.5).
    pub fn bounds(&self) -> super::Bounds {
        match self {
            Instance::Effect(i) => i.bounds(),
            Instance::Group(g) => g.bounds(),
        }
    }

    pub fn is_playing(&self) -> bool {
        match self {
            Instance::Effect(i) => i.is_playing(),
            Instance::Group(g) => g.is_playing(),
        }
    }

    /// Its length (P2 7; a group's, P6 4).
    pub fn length(&self) -> f32 {
        match self {
            Instance::Effect(i) => i.length(),
            Instance::Group(g) => g.length(),
        }
    }

    /// Every effect instance it holds.
    pub fn effects(&self) -> impl Iterator<Item = &EffectInstance> + '_ {
        // Not boxed: no allocation in a running frame.
        let (one, group) = match self {
            Instance::Effect(i) => (Some(i), None),
            Instance::Group(g) => (None, Some(g.effects())),
        };
        one.into_iter().chain(group.into_iter().flatten())
    }
}

/// The most particles the instance of `name` can hold at once: an
/// effect's maximum, or the sum over a group's members and the children
/// their member flags use (P1 6.1). `None` for a name of neither.
pub fn particle_capacity(library: &Library, name: &str) -> Option<usize> {
    use volya_engine_formats::particles::member_flags as m;
    let max = |n: &str| {
        library
            .effect(n)
            .map_or(0, |i| library.effect_at(i).max_particles as usize)
    };
    if let Some(i) = library.effect(name) {
        return Some(library.effect_at(i).max_particles as usize);
    }
    let g = library.group(name)?;
    Some(
        library
            .group_at(g)
            .members
            .iter()
            .map(|member| {
                let mut n = max(member.effect);
                for (bit, child) in [
                    (m::PER_PARTICLE_CHILD, member.per_particle_child),
                    (m::BIRTH_CHILD, member.birth_child),
                    (m::DEATH_CHILD, member.death_child),
                ] {
                    if member.flags & bit != 0 {
                        n += max(child);
                    }
                }
                n
            })
            .sum(),
    )
}

/// What made a particle object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// A record of `level.ps_static` (P8).
    Placed,
    /// A zone's idle effect (P9 4.5).
    Zone,
    /// The weather's ambient effect (P11 3).
    Weather,
    /// An artefact's idle effect (P10 4).
    Artefact,
    /// A bullet impact's effect (bullet-impacts.md 4.6, 4.7).
    Impact,
    /// A weapon's shot effect (shot-effects.md 4).
    Weapon,
}

/// The assertion failure of an auto-remove object whose effect has no
/// length (shot-effects.md 4.1).
pub const LOOPED_AUTO_REMOVE: &str = "Can't set auto-remove flag for looped particle system.";

/// An effect object's life (shot-effects.md 4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Life {
    /// Milliseconds left; 0 for a looped object.
    pub ms: i64,
    /// Destroyed by its scheduled update once its life is below 1.
    pub auto_remove: bool,
    /// Its effect's length was 0 or less at its creation.
    pub looped: bool,
}

/// One particle object: its instance with its update times.
#[derive(Clone, Debug)]
pub struct PlacedEffect {
    pub name: String,
    pub origin: Origin,
    pub instance: Instance,
    /// The last-update time (clock, ms).
    last: u32,
    /// When the scheduler next runs it (clock, ms).
    due: u32,
    /// The latest period (ms).
    period: u32,
    /// The sphere handed to the renderer's spatial index (5.4).
    registered: Option<Sphere>,
    /// Updates it has had.
    updates: u64,
    /// Its life, for the objects made with one (shot-effects.md 4.1).
    pub life: Option<Life>,
    /// Its transform *T* (particle-drawing.md 7.1): the identity until a
    /// local-mode placement sets it.
    transform: Matrix,
    /// When the scheduler last ran it, or its registration (clock, ms).
    scheduled: u32,
}

impl PlacedEffect {
    /// The visibility sphere as registered (section 5.4).
    pub fn registered(&self) -> Option<Sphere> {
        self.registered
    }

    pub fn period(&self) -> u32 {
        self.period
    }

    pub fn updates(&self) -> u64 {
        self.updates
    }

    /// Its transform *T* (particle-drawing.md 7.1).
    pub fn transform(&self) -> &Matrix {
        &self.transform
    }

    /// The elapsed-time update of section 5.1 at `clock`.
    fn update(
        &mut self,
        clock: u32,
        library: &Library,
        random: &mut Random,
        world: Option<&CollisionWorld>,
    ) {
        let e = clock.wrapping_sub(self.last);
        if e != 0 {
            self.instance.update(e, library, random, world);
            self.last = clock;
            self.updates += 1;
        }
    }

    /// The visibility sphere after an update (section 5.4), its centre
    /// mapped by the object's transform (particle-drawing.md 7.1).
    fn register(&mut self) {
        let mut s = self.instance.sphere();
        s.centre = place_point(s.centre, &self.transform);
        let fine = |v: f32| v.is_normal() || v == 0.0;
        if !(s.centre.iter().all(|&c| fine(c)) && fine(s.radius)) {
            return;
        }
        match &mut self.registered {
            None => self.registered = Some(s),
            Some(r) => {
                let moved = (0..3)
                    .any(|i| (s.centre[i] - r.centre[i]).abs() >= f32::from_bits(0x3C23_D70B));
                if moved || (s.radius - r.radius).abs() >= f32::from_bits(0x3E19_999A) {
                    *r = s;
                }
            }
        }
    }
}

/// The 0.01 added to the transform's y (section 3).
const LIFT: f32 = f32::from_bits(0x3C23_D70A);
/// The scale per metre of the camera's distance (section 5.2).
const SCALE_PER_METRE: f32 = f32::from_bits(0x3BA3_D70A);

/// The scheduled period at `distance` metres from the camera (section
/// 5.2): *lo* = 30, *hi* = 525. The distance and *s* are formed in
/// extended precision and only (*hi* − *lo*) · *s* is rounded to `f32`
/// (the review gap of P8).
pub fn period(distance: f64) -> u32 {
    let (lo, hi) = (30i64, 525i64);
    let s = distance * f64::from(SCALE_PER_METRE);
    let product = ((hi - lo) as f64 * s) as f32;
    (lo + product.trunc() as i64).clamp(lo, hi) as u32
}

/// The level's particle objects with the library they come from, their
/// generators and the world clock they run on.
#[derive(Clone, Debug)]
pub struct PlacedEffects {
    library: Arc<Library>,
    /// The level's collision mesh the effects' collision rays are cast
    /// against (particle-collision.md); none in checks without a level.
    world: Option<Arc<CollisionWorld>>,
    random: Random,
    /// The objects; a deleted one leaves its slot to the next made.
    effects: Vec<Option<PlacedEffect>>,
    /// Objects asked to be destroyed, deleted at the next frame's start
    /// (P11 3.5).
    queued: Vec<usize>,
    /// The world clock (autosave-timing.md section 1), ms: it advances
    /// only by [`PlacedEffects::advance`], so it stands still while the
    /// game is paused or the page hidden.
    clock: u32,
    /// The performance counter the scheduler's budget reads, ms.
    counter: fn() -> f64,
    /// The pass's due objects, kept between frames.
    due: Vec<(u32, usize)>,
}

impl PlacedEffects {
    /// Makes, places and starts every record in file order (sections 2 –
    /// 4) at world clock `clock`. A name that is neither an effect nor a
    /// group, or a group a member of which names no effect, is the game's
    /// assertion failure: an error here.
    pub fn new(
        library: Arc<Library>,
        records: &[PlacedRecord],
        clock: u32,
    ) -> Result<Self, String> {
        Self::new_in(library, records, clock, None, Shared::new(1))
    }

    /// As [`PlacedEffects::new`], the effects colliding with `world`
    /// (particle-collision.md), drawing from the shared generator `random`.
    pub fn new_in(
        library: Arc<Library>,
        records: &[PlacedRecord],
        clock: u32,
        world: Option<Arc<CollisionWorld>>,
        random: Shared,
    ) -> Result<Self, String> {
        let mut effects = Self {
            library,
            world,
            random: Random::sharing(random),
            effects: Vec::with_capacity(records.len()),
            queued: Vec::new(),
            clock,
            counter: crate::perf_counter::now_ms,
            due: Vec::new(),
        };
        for r in records {
            let i = effects.add(&r.name, Origin::Placed)?;
            let mut m = r.transform;
            m[3][1] += LIFT;
            effects.start(i, &m, [0.0; 3]);
        }
        Ok(effects)
    }

    /// Makes the object of `name` (P8 2, P9 4.5, P11 3.1), not yet placed
    /// or playing, and returns its index; errors as [`Instance::make`].
    pub fn add(&mut self, name: &str, origin: Origin) -> Result<usize, String> {
        let instance = Instance::make(&self.library, name)?;
        let object = PlacedEffect {
            name: name.to_owned(),
            origin,
            instance,
            last: self.clock,
            due: self.clock,
            period: 0,
            registered: None,
            updates: 0,
            life: None,
            transform: IDENTITY,
            scheduled: self.clock,
        };
        Ok(match self.effects.iter().position(Option::is_none) {
            Some(i) => {
                self.effects[i] = Some(object);
                i
            }
            None => {
                self.effects.push(Some(object));
                self.effects.len() - 1
            }
        })
    }

    /// Makes the object of `name` with a life and auto-remove switch
    /// `auto_remove` (shot-effects.md 4.1): with *L* its effect's or
    /// group's length, *L* ≤ 0 gives life 0 and the looped mark (with
    /// auto-remove, the game's assertion failure: an error here),
    /// otherwise a life of trunc(f32(*L* × 1000)) ms.
    pub fn add_with_life(
        &mut self,
        name: &str,
        origin: Origin,
        auto_remove: bool,
    ) -> Result<usize, String> {
        let length = Instance::make(&self.library, name)?.length();
        let life = if length <= 0.0 {
            if auto_remove {
                return Err(LOOPED_AUTO_REMOVE.to_owned());
            }
            Life {
                ms: 0,
                auto_remove,
                looped: true,
            }
        } else {
            Life {
                ms: (length * 1000.0).trunc() as i64,
                auto_remove,
                looped: false,
            }
        };
        let i = self.add(name, origin)?;
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.life = Some(life);
        }
        Ok(i)
    }

    /// Sets object `i`'s auto-remove switch (shot-effects.md 5.2).
    pub fn set_auto_remove(&mut self, i: usize) {
        if let Some(Some(p)) = self.effects.get_mut(i)
            && let Some(life) = &mut p.life
        {
            life.auto_remove = true;
        }
    }

    /// The **fixed placement** of object `i` by `m` (shot-effects.md 4.1):
    /// its instance placed in local mode by `m` with velocity (0, 0, 0),
    /// `m` kept as its transform, its visibility sphere renewed
    /// (particle-drawing.md 7.1).
    pub fn place_fixed(&mut self, i: usize, m: &Matrix) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.place(m, [0.0; 3], Mode::Local);
            p.transform = *m;
            p.register();
        }
    }

    /// The **moving placement** of object `i` by `m` with velocity `w`
    /// (shot-effects.md 4.1): world mode; its visibility sphere renewed
    /// (particle-drawing.md 7.1).
    pub fn place_moving(&mut self, i: usize, m: &Matrix, w: Vec3) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.place(m, w, Mode::World);
            p.register();
        }
    }

    /// Whether object `i` exists and is not asked to be destroyed.
    pub fn is_live(&self, i: usize) -> bool {
        self.get(i).is_some() && !self.queued.contains(&i)
    }

    /// Places object `i` by `m` with velocity `w` in world mode, plays it,
    /// updates it at once with 33 ms (its last-update time the clock minus
    /// 33) and registers its visibility sphere (P8 3, 4, 5.1, 5.4; P9 4.1,
    /// 4.5; P11 3.2).
    pub fn start(&mut self, i: usize, m: &Matrix, w: Vec3) {
        let clock = self.clock;
        let Some(Some(p)) = self.effects.get_mut(i) else {
            return;
        };
        p.instance.place(m, w, Mode::World);
        p.instance.play();
        p.last = clock.wrapping_sub(STEP_MS);
        p.update(
            clock,
            &self.library,
            &mut self.random,
            self.world.as_deref(),
        );
        p.register();
    }

    /// Places object `i` by `m` with velocity `w` in world mode and
    /// registers its visibility sphere (P10 4.2 step 5, 4.4 step 1).
    pub fn place_registered(&mut self, i: usize, m: &Matrix, w: Vec3) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.place(m, w, Mode::World);
            p.register();
        }
    }

    /// Plays object `i` with its immediate 33 ms update, its last-update
    /// time the clock minus 33, and registers its visibility sphere (P9
    /// 4.5, P8 5.4).
    pub fn play(&mut self, i: usize) {
        let clock = self.clock;
        let Some(Some(p)) = self.effects.get_mut(i) else {
            return;
        };
        p.instance.play();
        p.last = clock.wrapping_sub(STEP_MS);
        p.update(
            clock,
            &self.library,
            &mut self.random,
            self.world.as_deref(),
        );
        p.register();
    }

    /// Places object `i` again (the moving zone, P9 5).
    pub fn place(&mut self, i: usize, m: &Matrix, w: Vec3) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.place(m, w, Mode::World);
        }
    }

    /// Stops object `i` immediately (P9 4.2).
    pub fn stop_immediate(&mut self, i: usize) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.stop_immediate();
        }
    }

    /// Stops object `i` with a deferred stop (P11 3.4).
    pub fn stop_deferred(&mut self, i: usize) {
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.instance.stop_deferred();
        }
    }

    /// Asks object `i` to be destroyed (P11 3.5): the scheduler no longer
    /// updates it, and it is deleted at the start of the next frame.
    pub fn remove(&mut self, i: usize) {
        if !self.queued.contains(&i) {
            self.queued.push(i);
        }
    }

    /// Deletes the objects asked to be destroyed (P11 3.5).
    pub fn delete_queued(&mut self) {
        for i in std::mem::take(&mut self.queued) {
            if let Some(slot) = self.effects.get_mut(i) {
                *slot = None;
            }
        }
    }

    /// The level's generators (P2 2.1), which the zones' lights draw from
    /// too (P9 4.4).
    pub fn random_mut(&mut self) -> &mut Random {
        &mut self.random
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// The library, shared.
    pub fn shared_library(&self) -> Arc<Library> {
        self.library.clone()
    }

    /// Object `i`.
    pub fn get(&self, i: usize) -> Option<&PlacedEffect> {
        self.effects.get(i).and_then(Option::as_ref)
    }

    /// Every object.
    pub fn effects(&self) -> impl Iterator<Item = &PlacedEffect> {
        self.effects.iter().flatten()
    }

    /// Every object with its index.
    pub fn indexed(&self) -> impl Iterator<Item = (usize, &PlacedEffect)> {
        (self.effects.iter().enumerate()).filter_map(|(i, p)| p.as_ref().map(|p| (i, p)))
    }

    /// The world clock, ms.
    pub fn clock(&self) -> u32 {
        self.clock
    }

    /// The world clock moves on by `ms`.
    pub fn advance(&mut self, ms: u64) {
        self.clock = self.clock.wrapping_add(ms as u32);
    }

    /// The performance counter the scheduler's budget reads, ms
    /// ([`crate::perf_counter::now_ms`] unless set).
    pub fn set_perf_counter(&mut self, counter: fn() -> f64) {
        self.counter = counter;
    }

    /// The performance counter the scheduler's budget reads.
    pub fn perf_counter(&self) -> fn() -> f64 {
        self.counter
    }

    /// Adds to `out` every object the scheduler's pass takes (section 5.2,
    /// autosave-timing.md 2.3.2): its due time is less than the clock;
    /// those asked to be destroyed are no longer scheduled (P11 3.5).
    pub fn due_tasks<T>(&self, out: &mut Vec<(u32, T)>, task: impl Fn(usize) -> T) {
        for (i, p) in self.effects.iter().enumerate() {
            let Some(p) = p else { continue };
            if scheduler::is_due(p.due, self.clock) && !self.queued.contains(&i) {
                out.push((p.due, task(i)));
            }
        }
    }

    /// The scheduled run of object `i` (section 5.2) with the camera at
    /// `camera`: the period from the camera's distance, the update of 5.1,
    /// the visibility sphere, and the next due time.
    ///
    /// An object with a life has it lowered by the milliseconds since its
    /// previous scheduled run (since its registration for the first), at
    /// least 1 and at most 1000; an auto-remove one whose life is then
    /// below 1 is destroyed (shot-effects.md 4.1).
    pub fn run_scheduled(&mut self, i: usize, camera: Vec3) {
        let clock = self.clock;
        let Some(Some(p)) = self.effects.get_mut(i) else {
            return;
        };
        let elapsed = clock.wrapping_sub(p.scheduled).clamp(1, 1000);
        p.scheduled = clock;
        if let Some(life) = &mut p.life {
            life.ms -= i64::from(elapsed);
            if life.auto_remove && life.ms < 1 {
                self.remove(i);
                return;
            }
        }
        let c = p.instance.sphere().centre;
        let d = sub(c, camera).map(f64::from);
        p.period = period((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
        p.update(
            clock,
            &self.library,
            &mut self.random,
            self.world.as_deref(),
        );
        p.register();
        p.due = clock.wrapping_add(p.period);
    }

    /// The scheduler's pass of a frame over these objects alone (section
    /// 5.2; autosave-timing.md 2.3.2, 2.3.3) with the camera at `camera`:
    /// the due ones earliest due first, until the pass stops on its budget.
    pub fn schedule(&mut self, camera: Vec3) {
        let mut pass = scheduler::Pass::begin(self.counter);
        let mut due = std::mem::take(&mut self.due);
        due.clear();
        self.due_tasks(&mut due, |i| i);
        scheduler::sort_due(&mut due, self.clock);
        for &(_, i) in &due {
            if pass.stopped() {
                break;
            }
            self.run_scheduled(i, camera);
            pass.ran();
        }
        pass.end();
        self.due = due;
    }

    /// The drawing update of object `i` (section 5.3): advanced to the
    /// clock before it is drawn; the visibility sphere is left as it was
    /// (5.1, as disputed in review).
    pub fn draw_update(&mut self, i: usize) {
        let clock = self.clock;
        if let Some(Some(p)) = self.effects.get_mut(i) {
            p.update(
                clock,
                &self.library,
                &mut self.random,
                self.world.as_deref(),
            );
        }
    }

    /// A frame's start: the clock moves on by `elapsed` ms and the objects
    /// asked to be destroyed are deleted (P11 3.6).
    pub fn begin_frame(&mut self, elapsed: u64) {
        self.advance(elapsed);
        self.delete_queued();
    }

    /// One frame of these objects alone: [`PlacedEffects::begin_frame`],
    /// then the scheduler's pass.
    pub fn frame(&mut self, elapsed: u64, camera: Vec3) {
        self.begin_frame(elapsed);
        self.schedule(camera);
    }

    /// The fatal error a group met (particle-groups.md 2.3): the game ends
    /// with it.
    pub fn fatal(&self) -> Option<&str> {
        self.effects().find_map(|p| match &p.instance {
            Instance::Group(g) => g.fatal(),
            Instance::Effect(_) => None,
        })
    }

    /// Every effect instance of every object, for drawing.
    pub fn instances(&self) -> impl Iterator<Item = &EffectInstance> {
        self.effects().flat_map(|p| p.instance.effects())
    }

    /// A copy holding only the objects of `origin` (tests and benches).
    pub fn copy_of(&self, origin: Origin) -> Self {
        Self {
            library: self.library.clone(),
            world: self.world.clone(),
            random: self.random.detached(),
            effects: (self.effects())
                .filter(|p| p.origin == origin)
                .cloned()
                .map(Some)
                .collect(),
            queued: Vec::new(),
            clock: self.clock,
            counter: self.counter,
            due: Vec::new(),
        }
    }

    /// Live particles of every instance.
    pub fn particle_count(&self) -> usize {
        self.instances().map(|i| i.particles().len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture::muhi;
    use super::*;

    #[test]
    fn periods_grow_with_distance() {
        // P8 8.
        let got: Vec<u32> = [0.0, 10.0, 50.0, 100.0, 150.0, 200.0, 1000.0]
            .into_iter()
            .map(period)
            .collect();
        assert_eq!(got, [30, 54, 153, 277, 401, 525, 525]);
    }

    /// Steps per second of an effect updated only by the schedule at a
    /// fixed `period`, over `seconds` (P8 8).
    fn rate(period: u32, seconds: u32) -> f64 {
        let mut accumulator = 0u32;
        let mut steps = 0u64;
        let updates = seconds * 1000 / period;
        for _ in 0..updates {
            accumulator += period;
            let n = accumulator / 33;
            accumulator %= 33;
            steps += u64::from(n.min(3));
        }
        steps as f64 / f64::from(seconds)
    }

    #[test]
    fn scheduled_steps_per_second_are_p8s() {
        assert!((rate(30, 10) - 30.2).abs() < 0.05, "{}", rate(30, 10));
        // Disputed in review: the long-run rate at 30 ms is 30.3.
        assert!((rate(30, 10_000) - 30.3).abs() < 0.01);
        assert!((rate(99, 1000) - 30.3).abs() < 0.01);
        assert!((rate(153, 1000) - 19.6).abs() < 0.01);
        assert!((rate(525, 1000) - 5.71).abs() < 0.01);
    }

    fn level() -> PlacedEffects {
        let library = Arc::new(Library::new(vec![muhi()], Vec::new()));
        let mut transform = super::super::IDENTITY;
        transform[3] = [
            f32::from_bits(0xC37F_B655),
            f32::from_bits(0xC196_A9EA),
            f32::from_bits(0xC2FE_7DA2),
            1.0,
        ];
        let records = [PlacedRecord {
            name: "tests\\muhi".into(),
            transform,
        }];
        PlacedEffects::new(library, &records, 1000).unwrap()
    }

    #[test]
    fn the_first_levels_effect_is_lifted_placed_and_started() {
        let p = level();
        let Instance::Effect(e) = &p.get(0).unwrap().instance else {
            panic!()
        };
        // P8 8: placed with y bits 0xC196956F.
        assert_eq!(e.position()[1].to_bits(), 0xC196_956F);
        assert!(e.is_playing());
        // The start update ran one step: the source's first births.
        assert_eq!(p.get(0).unwrap().updates, 1);
        assert!(p.get(0).unwrap().registered.is_some());
    }

    #[test]
    fn the_schedule_runs_past_due_and_stands_still_with_the_clock() {
        let mut p = level();
        let camera = p.get(0).unwrap().instance.sphere().centre;
        // Due at the load clock: not run until the clock is past it.
        p.schedule(camera);
        assert_eq!(p.get(0).unwrap().updates, 1);
        p.frame(16, camera);
        assert_eq!(p.get(0).unwrap().updates, 2);
        assert_eq!(p.get(0).unwrap().period, 30);
        // A paused frame does not move the clock: nothing runs.
        for _ in 0..10 {
            p.frame(0, camera);
        }
        assert_eq!(p.get(0).unwrap().updates, 2);
        for _ in 0..120 {
            p.frame(16, camera);
        }
        assert!(p.particle_count() > 0);
        assert!(p.get(0).unwrap().instance.is_playing());
    }

    #[test]
    fn a_far_camera_updates_less_often() {
        let mut near = level();
        let mut far = level();
        let c = near.get(0).unwrap().instance.sphere().centre;
        for _ in 0..600 {
            near.frame(16, c);
            far.frame(16, [c[0] + 500.0, c[1], c[2]]);
        }
        assert_eq!(far.get(0).unwrap().period, 525);
        assert!(far.get(0).unwrap().updates * 10 < near.get(0).unwrap().updates);
    }

    thread_local! {
        static TICKS: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
    }

    /// A counter advancing 100 ms per reading: past any budget at its
    /// first test.
    fn slow() -> f64 {
        TICKS.with(|t| {
            t.set(t.get() + 100.0);
            t.get()
        })
    }

    fn updates(p: &PlacedEffects) -> Vec<u64> {
        p.effects().map(PlacedEffect::updates).collect()
    }

    #[test]
    fn a_pass_past_its_budget_stops_after_its_third_task() {
        // autosave-timing.md 2.3.2: the budget test follows the 3rd task;
        // the tasks still due stay due and are taken first at the next pass.
        let library = Arc::new(Library::new(vec![muhi()], Vec::new()));
        let records: Vec<PlacedRecord> = (0..5)
            .map(|_| PlacedRecord {
                name: "tests\\muhi".into(),
                transform: super::super::IDENTITY,
            })
            .collect();
        let mut p = PlacedEffects::new(library, &records, 0).unwrap();
        p.set_perf_counter(slow);
        let camera = [0.0, 0.01, 0.0];
        p.frame(16, camera);
        assert_eq!(updates(&p), [2, 2, 2, 1, 1]);
        // The two left over (due at 0) come before the others (due at 46).
        p.frame(16, camera);
        assert_eq!(updates(&p), [2, 2, 2, 2, 2]);
        // At 48 the first three are due: all three run, then the pass stops.
        p.frame(16, camera);
        assert_eq!(updates(&p), [3, 3, 3, 2, 2]);
        // Each pass that stopped raised the target (2.3.3): three passes,
        // the second one not stopped.
        let b = scheduler::Budget::START
            .adapted(true)
            .adapted(false)
            .adapted(true);
        assert_eq!(scheduler::budget(), b);
    }

    #[test]
    fn a_pass_within_its_budget_runs_every_due_object() {
        let library = Arc::new(Library::new(vec![muhi()], Vec::new()));
        let records: Vec<PlacedRecord> = (0..7)
            .map(|_| PlacedRecord {
                name: "tests\\muhi".into(),
                transform: super::super::IDENTITY,
            })
            .collect();
        let mut p = PlacedEffects::new(library, &records, 0).unwrap();
        p.set_perf_counter(|| 0.0);
        p.frame(16, [0.0, 0.01, 0.0]);
        assert_eq!(updates(&p), [2; 7]);
    }

    #[test]
    fn a_fixed_placement_keeps_its_transform_for_the_culling_sphere() {
        // particle-drawing.md 7.1: T becomes M at a local-mode placement;
        // a world-mode one leaves it.
        let library = Arc::new(Library::new(vec![muhi()], Vec::new()));
        let mut p = PlacedEffects::new(library, &[], 0).unwrap();
        let i = p
            .add_with_life("tests\\muhi", Origin::Weapon, false)
            .unwrap();
        let mut m = super::super::IDENTITY;
        m[3] = [5.0, 6.0, 7.0, 1.0];
        p.place_fixed(i, &m);
        p.play(i);
        let o = p.get(i).unwrap();
        assert_eq!(*o.transform(), m);
        let local = o.instance.sphere().centre;
        let s = o.registered().unwrap();
        assert_eq!(s.centre, place_point(local, &m));
        p.place_moving(i, &super::super::IDENTITY, [0.0; 3]);
        assert_eq!(*p.get(i).unwrap().transform(), m);
        // A looped effect: life 0 and the looped mark (shot-effects.md 4.1).
        assert_eq!(
            p.get(i).unwrap().life,
            Some(Life {
                ms: 0,
                auto_remove: false,
                looped: true
            })
        );
    }

    #[test]
    fn an_unknown_name_is_an_error() {
        let library = Arc::new(Library::new(vec![muhi()], Vec::new()));
        let records = [PlacedRecord {
            name: "nope".into(),
            transform: super::super::IDENTITY,
        }];
        assert!(PlacedEffects::new(library, &records, 0).is_err());
    }
}
