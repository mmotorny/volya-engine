// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The monsters' movement and motions (docs/behavior/monster-movement.md,
//! CH-12; `volya_engine_core::monster_movement`) on the scripts' objects:
//! each living monster's scheduled update over the level graph under its
//! restrictions (3, 8; character-paths.md 5, 6.1), and its frame (5 – 7,
//! 10) on its model, which moves it and turns it.
//!
//! What it is asked is its [`Monster::behaviour`](super::monsters::Monster),
//! which monster behaviour (CH-22) sets.

use volya_engine_core::monster_movement::{FrameAt, Ground, MonsterFatal};
use volya_engine_core::motion_playback::{AnimatedModel, Clock, Notified};
use volya_engine_core::simulation::level_graph::{Accessibility, LevelGraph};
use volya_engine_core::simulation::navigation;
use volya_engine_core::stalker_movement::{Pending, Situation};
use volya_engine_formats::level_ai::LevelAi;
use volya_engine_formats::model;

use super::GameObjects;
use super::movement::{StalkerPaths, position};
use crate::loader::Scripts;

/// The level's vertices' planes (CH-12 7.3).
struct Planes<'a>(&'a LevelAi);

impl Ground for Planes<'_> {
    fn plane_height(&self, vertex: u32, x: f32, z: f32) -> Option<f32> {
        self.0.plane_height(vertex, x, z)
    }
}

/// None: a frame without a level graph.
struct NoGround;

impl Ground for NoGround {
    fn plane_height(&self, _: u32, _: f32, _: f32) -> Option<f32> {
        None
    }
}

impl GameObjects {
    /// Living monster `id`'s scheduled update at `now` ms (CH-12 3, 8.1):
    /// its behaviour's request taken, its path built over the level graph
    /// under its restrictions. Nothing without a level graph or its
    /// configuration. Gives the lines for the log and a fatal error.
    pub fn monster_movement_update(&mut self, id: u16, now: u32) -> (Vec<String>, Option<Pending>) {
        let mut log = Vec::new();
        let Some(vertices) = self.level_graph.clone() else {
            return (log, None);
        };
        let Some((out, inside)) = self.combined_restrictions(id) else {
            return (log, None);
        };
        let accessibility = Accessibility::default();
        let graph = LevelGraph {
            ai: &vertices.ai,
            links: &vertices.links,
            accessibility: &accessibility,
        };
        let border = self.restrictors.border(&graph, &out, &inside);
        let text = |t: &[u8]| String::from_utf8_lossy(t).into_owned();
        let defaults = [
            text(&self.restrictors.default_out()),
            text(&self.restrictors.default_in()),
        ];
        let restrictors = &self.restrictors;
        let random = self.random.as_ref();
        let Some(o) = self.objects.get_mut(&id) else {
            return (log, None);
        };
        let health = o.entity.as_ref().map_or(1.0, |e| e.health);
        let (at_position, level_vertex) = (position(o), o.level_vertex);
        let name = text(o.name.as_deref().unwrap_or_default());
        let (Some(m), Some(f)) = (&mut o.movement.monster, &mut o.movement.fighter) else {
            return (log, None);
        };
        let Some(config) = m.config.clone().filter(|_| health > 0.0) else {
            return (log, None);
        };
        let at = Situation {
            position: at_position,
            level_vertex,
            enabled: f.movement_enabled != Some(false),
            outdated: f.path_outdated || f.detail_path_outdated,
            extrapolate_length: 0.0,
        };
        if at.enabled {
            f.path_outdated = false;
            f.detail_path_outdated = false;
        }
        let [default_out, default_in] = defaults;
        let mut paths = StalkerPaths {
            graph,
            order: vertices.order.as_deref(),
            restrictions: restrictors.restrictions(&out, &inside),
            border: &border,
            step: &mut f.level_path_step,
            level_path: &mut f.level_path,
            log: &mut log,
            patrol_paths: None,
            game: None,
            random,
            report: (name, [default_out, default_in, text(&out), text(&inside)]),
        };
        let behaviour = m.behaviour.clone();
        let pending = m
            .movement
            .update(&config, &behaviour, health, now, at, &mut paths);
        (log, pending)
    }

    /// Living monster `id`'s frame at `clock` (CH-12 5 – 7, 10) on its
    /// `model`, `notified` the ends its model reached, `draw` the shared
    /// generator: its motions, then its speed, turning and walk; it is
    /// placed where the walk leads (TODO(#1718): its body moves it) with
    /// its body's rotation, its level vertex brought up to date as a
    /// stalker's (level-graph.md 2.3). Nothing for another object or the
    /// first frame's time; the motions' fatal error is returned.
    pub fn monster_frame(
        &mut self,
        id: u16,
        model: &mut AnimatedModel,
        notified: &[Notified],
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
    ) -> Result<(), MonsterFatal> {
        let vertices = self.level_graph.clone();
        let Some(o) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        let alive = o.entity.as_ref().is_none_or(|e| e.health > 0.0);
        if !alive || o.destroying || o.parent.is_some() {
            return Ok(());
        }
        let enabled =
            (o.movement.fighter.as_ref()).is_none_or(|f| f.movement_enabled != Some(false));
        let from = position(o);
        let level_vertex = o.level_vertex;
        let Some(m) = o.movement.monster.as_mut() else {
            return Ok(());
        };
        let Some(config) = m.config.clone() else {
            return Ok(());
        };
        let at = FrameAt {
            position: from,
            level_vertex,
            enabled,
            // TODO(#1718): monsters have no bodies yet; each walks as on
            // open ground.
            body: true,
        };
        m.movement
            .motions(&config, &at, model, notified, clock, draw)?;
        let previous = m.frame_at.replace(clock.time_global);
        let Some(dt) = previous.map(|p| clock.time_global.wrapping_sub(p)) else {
            return Ok(());
        };
        let walk = match &vertices {
            Some(v) => m.movement.step(&config, dt, &at, &Planes(&v.ai)),
            None => m.movement.step(&config, dt, &at, &NoGround),
        };
        let moved = walk.position();
        let p = moved.unwrap_or(from);
        let [right, up, forward] = m.movement.rotation();
        o.placement = [
            [right[0], right[1], right[2], 0.0],
            [up[0], up[1], up[2], 0.0],
            [forward[0], forward[1], forward[2], 0.0],
            [p[0], p[1], p[2], 1.0],
        ];
        if moved.is_some()
            && let Some(v) = &vertices
        {
            let centre = o.visual.as_ref().map_or([0.0; 3], |v| v.centre);
            let y = model::transform_point(&o.placement, centre)[1];
            let k = navigation::vertex_for_point(
                &v.ai,
                Some(&v.links),
                v.order.as_deref(),
                o.level_vertex,
                [p[0], y, p[2]],
            );
            if let Some(k) = k {
                o.level_vertex = k;
            }
        }
        Ok(())
    }
}

impl Scripts {
    /// Monster `id`'s movement at its scheduled update, at the device's
    /// `time_global()` ([`GameObjects::monster_movement_update`]), its
    /// lines written to the log; its fatal error is fatal.
    pub fn monster_movement_update(&mut self, id: u16) -> Result<(), crate::Error> {
        let now = self.registered()?.services.borrow().device.time_global();
        let objects = self.game_objects()?;
        let (log, pending) = objects.borrow_mut().monster_movement_update(id, now);
        self.write_log(log);
        match pending {
            Some(Pending::Fatal(message)) => Err(self.movement_fatal(message)),
            _ => Ok(()),
        }
    }

    /// Monster `id`'s frame ([`GameObjects::monster_frame`]); its fatal
    /// error, after its log line, is fatal.
    pub fn monster_frame(
        &mut self,
        id: u16,
        model: &mut AnimatedModel,
        notified: &[Notified],
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
    ) -> Result<(), crate::Error> {
        let objects = self.game_objects()?;
        let framed = (objects.borrow_mut()).monster_frame(id, model, notified, clock, draw);
        let Err(fatal) = framed else {
            return Ok(());
        };
        self.write_log(fatal.log().into_iter().collect());
        Err(self.movement_fatal(fatal.to_string()))
    }
}
