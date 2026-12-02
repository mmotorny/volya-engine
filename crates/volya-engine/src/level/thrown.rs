// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player's thrown grenades and bolts in the world
//! (docs/behavior/physics-throwing.md, cited by section; PH-17): the held
//! object a throw hands over (`throwing::Launch`) becomes a world object
//! with its visual and shell, launched from the player's point along its
//! direction (2) by the throwables' activation (4), flies and rests as any
//! item (5), and is removed at its destroy time as section 5 states.
//!
//! The level's instances are made at loading, so each throwable section
//! of the configuration gets [`INSTANCES`] of its visual then, offline;
//! a thrown object takes a free one and gives it back when it is removed.
// TODO(#1927): instances made at run time, so that every thrown
// object is drawn; past [`INSTANCES`] of a section in the world, a thrown
// object flies with its shell but is not drawn.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use crate::core::collision::geometry::Vec3;
use crate::core::config::{Config, value};
use crate::core::physics::launch::{launch_transform, launch_velocity, spin};
use crate::core::simulation::NO_ID;
use crate::core::weapons::throwing::{Launch, ThrowKind, Throwable};
use crate::level_physics::Thrown;
use crate::objects::LevelObject;

use super::LevelScreen;

/// The instances of each throwable section's visual made at loading.
pub const INSTANCES: usize = 8;

/// A throwable section of the configuration: its name, `visual` and kind.
#[derive(Clone, Debug, PartialEq)]
pub struct ThrownSection {
    pub section: String,
    pub visual: String,
    pub kind: ThrowKind,
}

/// The sections of `system` whose class is a throwable's
/// (throwing-hands.md 1) and that name a `visual`, by name.
pub fn thrown_sections(system: &Config) -> Vec<ThrownSection> {
    let mut sections: Vec<ThrownSection> = (system.sections())
        .filter_map(|s| {
            let class = value::unquote(s.get("class").flatten()?.trim());
            let kind = Throwable::of(class, 0)?.kind;
            let visual = value::unquote(s.get("visual").flatten()?.trim());
            (!visual.is_empty()).then(|| ThrownSection {
                section: s.name().to_owned(),
                visual: visual.to_owned(),
                kind,
            })
        })
        .collect();
    sections.sort_by(|a, b| a.section.cmp(&b.section));
    sections
}

/// The objects whose visuals are those of `sections`, [`INSTANCES`] each:
/// offline objects of no id with `player`'s record (as the first-person
/// models', [`crate::first_person_models::hud_objects`]), not drawn until
/// a thrown object takes one.
pub fn thrown_objects(player: &LevelObject, sections: &[ThrownSection]) -> Vec<LevelObject> {
    (sections.iter())
        .flat_map(|s| std::iter::repeat_n(&s.visual, INSTANCES))
        .map(|visual| LevelObject {
            id: NO_ID,
            index: u32::MAX,
            online: false,
            record: player.record.clone(),
            visual: Some(visual.clone()),
        })
        .collect()
}

/// `actor`'s `missile_throw_offset` (1): three floats, read when the
/// player's section is loaded. A missing key is an error of reading the
/// configuration.
pub fn missile_throw_offset(system: &Config, actor: &str) -> io::Result<Vec3> {
    Ok(value::floats(system.read(actor, "missile_throw_offset")?))
}

/// A thrown object in the world.
#[derive(Clone, Debug, PartialEq)]
struct InWorld {
    object: u16,
    section: String,
    kind: ThrowKind,
    /// The instance drawing it, if one was free.
    instance: Option<usize>,
    /// `time_global()` milliseconds (5).
    destroy_time: u32,
}

/// What the level keeps of the thrown objects.
#[derive(Debug, Default)]
pub struct ThrownObjects {
    /// Each throwable section's kind and free instances.
    kinds: HashMap<String, ThrowKind>,
    free: HashMap<String, Vec<usize>>,
    /// The section of each held object made and not yet launched.
    held: HashMap<u16, String>,
    /// The thrown objects in the world, in launch order.
    in_world: Vec<InWorld>,
    /// The player's `missile_throw_offset`.
    pub offset: Vec3,
}

impl ThrownObjects {
    /// With `sections` (as [`thrown_sections`]) drawn by the instances
    /// from `first` on, [`INSTANCES`] each in order, and the player's
    /// `offset`.
    pub fn new(sections: &[ThrownSection], first: usize, offset: Vec3) -> Self {
        let mut free = HashMap::new();
        for (j, s) in sections.iter().enumerate() {
            let at = first + j * INSTANCES;
            // Taken from the end: the first instance first.
            free.insert(s.section.clone(), (at..at + INSTANCES).rev().collect());
        }
        Self {
            kinds: (sections.iter())
                .map(|s| (s.section.clone(), s.kind))
                .collect(),
            free,
            offset,
            ..Self::default()
        }
    }

    /// Whether instance `k` is one of the thrown objects' (free or not).
    pub fn holds(&self, k: usize) -> bool {
        self.free.values().flatten().any(|&f| f == k)
            || self.in_world.iter().any(|t| t.instance == Some(k))
    }

    /// Held object `object`, of throwable section `section`, was made.
    pub fn held_made(&mut self, object: u16, section: &str) {
        self.held.insert(object, section.to_owned());
    }

    /// The thrown objects in the world, by id.
    pub fn objects(&self) -> impl Iterator<Item = u16> + '_ {
        self.in_world.iter().map(|t| t.object)
    }
}

impl LevelScreen {
    /// Held object `launch.object` left its throwable (3) and is launched
    /// (2, 4) with the player as its root holder: its velocity from the
    /// force along the direction, the spin from three draws of the shared
    /// generator (the player answers the inventory owner's test), the
    /// launch transform, the player's body velocity added (the player has
    /// a character body), then its shell ([`LevelPhysics::launch_item`])
    /// and its visual where the shell holds it. A build's fatal error is
    /// fatal.
    ///
    /// [`LevelPhysics::launch_item`]: crate::level_physics::LevelPhysics::launch_item
    pub(super) fn launch_thrown(&mut self, launch: Launch) {
        let section = self.thrown.held.remove(&launch.object).or_else(|| {
            let c = self.character.as_ref()?;
            Some(c.inventory.item(launch.throwable)?.config.section.clone())
        });
        let Some(section) = section else {
            return;
        };
        // TODO(#1928): a throwable put away during a throw launches
        // from its own position along its third axis (2); the player's
        // items have no transform of their own (#111), so it is not made.
        let Some(aim) = launch.aim else {
            return;
        };
        let Some(&kind) = self.thrown.kinds.get(&section) else {
            return;
        };
        // 4 steps 1 – 4.
        let mut linear = launch_velocity(aim.direction, launch.force);
        let draws = [(); 3].map(|_| self.random.next_k());
        let angular = spin(draws);
        let transform = launch_transform(aim.point, aim.direction);
        let body = self.player.body().velocity();
        for c in 0..3 {
            linear[c] += body[c];
        }
        let thrown = Thrown {
            transform,
            linear,
            angular,
            bolt: kind == ThrowKind::Bolt,
        };
        let made = (self.physics.borrow_mut()).launch_item(launch.object, &section, &thrown);
        match made {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                self.fatal.get_or_insert(e.to_string());
                return;
            }
        }
        let instance = self.thrown.free.get_mut(&section).and_then(Vec::pop);
        if let Some(k) = instance {
            self.instances.insert(launch.object, k);
            Arc::make_mut(&mut self.placements)[k] = Some(transform);
            // 4 step 10: the model's bones computed, the shell's first
            // callbacks.
            if let Err(e) = self.spawn_shells(&[launch.object]) {
                self.fatal.get_or_insert(e.to_string());
            }
        }
        self.thrown.in_world.push(InWorld {
            object: launch.object,
            section,
            kind,
            instance,
            destroy_time: launch.destroy_time,
        });
    }

    /// 5: the thrown objects' scheduled updates at `time_global()` `now`
    /// (ours: every frame, after the throwables' client updates): one
    /// without a holder, visible, with a shell, whose destroy time has
    /// come on the server time (believed `time_global()`: its corrections
    /// believed 0 in single play) acts: a grenade explodes, the bolt (the
    /// player's, local) is destroyed, its shell deleted and its visual
    /// hidden.
    pub(super) fn thrown_frame(&mut self, now: u32) {
        let mut k = 0;
        while k < self.thrown.in_world.len() {
            let t = &self.thrown.in_world[k];
            if now < t.destroy_time || t.kind == ThrowKind::Grenade {
                // TODO(#1758): a grenade's explosion (WP-15), which removes
                // it; it rests until then.
                k += 1;
                continue;
            }
            let t = self.thrown.in_world.remove(k);
            self.remove_thrown(&t);
        }
    }

    /// Thrown object `t` destroyed: its shell deleted, its instance hidden
    /// and freed.
    fn remove_thrown(&mut self, t: &InWorld) {
        if let Err(e) = self.physics.borrow_mut().destroy_shell(t.object) {
            self.fatal.get_or_insert(e.to_string());
        }
        let Some(k) = t.instance else {
            return;
        };
        self.instances.remove(&t.object);
        self.motions.destroyed(k);
        Arc::make_mut(&mut self.placements)[k] = None;
        self.thrown
            .free
            .entry(t.section.clone())
            .or_default()
            .push(k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Bindings, Controls};
    use crate::core::input::Input;
    use crate::core::movement::Settings;
    use volya_engine_formats::gamemtl::{DYNAMIC, GameMaterial};

    fn materials() -> Vec<GameMaterial> {
        vec![GameMaterial {
            name: "objects\\clothes".into(),
            flags: DYNAMIC,
            ..GameMaterial::default()
        }]
    }

    fn section(name: &str, kind: ThrowKind) -> ThrownSection {
        ThrownSection {
            section: name.to_owned(),
            visual: format!("{name}_visual"),
            kind,
        }
    }

    /// The throwables' sections (throwing-hands.md 1) with a `visual`.
    #[test]
    fn the_throwable_sections_with_their_visuals() {
        let system = volya_engine_formats::ltx::parse(
            b"[f1]\nclass = G_F1\nvisual = weapons\\f1\n\
              [knife]\nclass = WP_KNIFE\nvisual = weapons\\knife\n\
              [bolt]\nclass = II_BOLT\nvisual = \"weapons\\bolt\"\n\
              [rgd]\nclass = G_RGD5\n\
              [plain]\nvisual = x\n",
        )
        .unwrap();
        assert_eq!(
            thrown_sections(&system),
            [
                ThrownSection {
                    section: "bolt".into(),
                    visual: "weapons\\bolt".into(),
                    kind: ThrowKind::Bolt,
                },
                ThrownSection {
                    section: "f1".into(),
                    visual: "weapons\\f1".into(),
                    kind: ThrowKind::Grenade,
                },
            ]
        );
    }

    /// Each section's instances follow from the first, in order; a thrown
    /// object takes the first free one.
    #[test]
    fn each_section_has_its_instances() {
        let sections = [
            section("f1", ThrowKind::Grenade),
            section("bolt", ThrowKind::Bolt),
        ];
        let mut t = ThrownObjects::new(&sections, 10, [0.0; 3]);
        assert!(!t.holds(9) && t.holds(10) && t.holds(10 + 2 * INSTANCES - 1));
        assert!(!t.holds(10 + 2 * INSTANCES));
        assert_eq!(t.free["bolt"].last(), Some(&(10 + INSTANCES)));
        assert_eq!(t.free.get_mut("f1").and_then(Vec::pop), Some(10));
    }

    /// A level with the player holding a grenade of section `grenade_f1`,
    /// the thrown objects' models and kinds for it and `bolt`, without
    /// instances to draw them.
    fn level() -> LevelScreen {
        use crate::core::weapons::Cycle;
        use crate::core::weapons::throwing::{ThrowConfig, state};
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("grenade_f1", 7, 1)]);
        let cycle = |name: &str, stop_at_end| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys: 3,
        };
        let mut motions: Vec<_> = [
            state::SHOWING,
            state::HIDING,
            state::THROW_BEGIN,
            state::THROW_ACT,
            state::THROW_END,
        ]
        .iter()
        .map(|&s| (s, Some(cycle("m", true))))
        .collect();
        motions.push((state::IDLE, Some(cycle("idle", false))));
        let config = ThrowConfig::new([10.0, 25.0, 30.0, 15.0], 2500, motions);
        let item = &mut character.inventory.items[0];
        item.throwable.as_mut().unwrap().config = Some(Arc::new(config));
        let mut level = level.with_character(character);
        let sections = [
            section("grenade_f1", ThrowKind::Grenade),
            section("bolt", ThrowKind::Bolt),
        ];
        level.thrown = ThrownObjects::new(&sections, 0, [0.3, 0.5, 0.5]);
        level.thrown.free.clear();
        for s in ["grenade_f1", "bolt"] {
            let model = crate::level_physics::tests::item_model();
            (level.physics.borrow_mut()).set_thrown_model(s, model, materials());
        }
        level
    }

    /// The linear velocity of object `id`'s shell, if it has one.
    fn velocity(level: &LevelScreen, id: u16) -> Option<Vec3> {
        let physics = level.physics.borrow();
        let (shell, _) = physics.shell_of(id)?;
        Some(shell.body(physics.world().solver(), 0)?.linear)
    }

    /// 2 – 5: the grenade thrown with `wpn_fire` leaves at `force_const`
    /// along the camera's direction; it stays in the world past its
    /// destroy time (its explosion is WP-15's).
    #[test]
    fn a_thrown_grenade_flies_and_stays() {
        use crate::core::input::{Event, TouchButton};
        let mut level = level();
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        frames(&mut level, &mut input, 10);
        for pressed in [true, false] {
            let button = TouchButton::Fire;
            input.handle(Event::TouchButton { button, pressed });
        }
        frames(&mut level, &mut input, 40);
        let objects: Vec<u16> = level.thrown.objects().collect();
        assert_eq!(objects.len(), 1, "launched");
        let id = objects[0];
        assert_ne!(id, 7, "the held object, not the throwable");
        let look = level.fire_frame().direction;
        let v = velocity(&level, id).unwrap();
        // Flying without drags: across, still the launch's (the player's
        // body adds no horizontal velocity standing still).
        for c in [0, 2] {
            assert!((v[c] - 25.0 * look[c]).abs() < 1e-3, "{v:?} {look:?}");
        }
        assert_eq!(level.thrown.in_world[0].instance, None);
        frames(&mut level, &mut input, 200);
        assert!(level.thrown.objects().any(|o| o == id));
        assert!(velocity(&level, id).is_some());
    }

    /// 2, 5: the bolt is destroyed at the first scheduled update at or past
    /// its destroy time, its shell deleted; a throwable put away during a
    /// throw launches nothing here.
    #[test]
    fn a_thrown_bolt_is_removed_at_its_destroy_time() {
        use crate::core::weapons::throwing::Aim;
        let mut level = level();
        let launch = |object, aim| Launch {
            throwable: 3,
            object,
            force: 20.0,
            destroy_time: 3000,
            initiator: None,
            aim,
        };
        level.thrown.held_made(50, "bolt");
        let aim = Aim {
            point: [0.0, 10.0, 0.0],
            direction: [0.0, 0.0, 1.0],
        };
        level.launch_thrown(launch(50, Some(aim)));
        assert!(velocity(&level, 50).is_some_and(|v| (v[2] - 20.0).abs() < 1e-4));
        level.thrown.held_made(51, "bolt");
        level.launch_thrown(launch(51, None));
        assert!(velocity(&level, 51).is_none());
        level.thrown_frame(2999);
        assert!(velocity(&level, 50).is_some());
        level.thrown_frame(3000);
        assert!(velocity(&level, 50).is_none());
        assert_eq!(level.thrown.objects().count(), 0);
    }
}
