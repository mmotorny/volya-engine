// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/throwing-hands.md on synthetic inventories and models.

use super::*;
use crate::character::inventory::{InventoryConfig, ItemConfig};
use volya_engine_formats::ltx;

/// Stored speed 1: *q* = 655 (weapon-states.md 3.2's example), so *n*
/// keys last floor(*n* / 30 / 0.99948 · 1000 + 0.5) ms: 10 keys 334 ms, 3
/// keys 100 ms, 6 keys 200 ms, 11 keys 367 ms.
const SPEED_1: u16 = 655;

fn cycle(name: &str, stop_at_end: bool, keys: u32) -> Cycle {
    Cycle {
        name: name.to_owned(),
        stop_at_end,
        speed: SPEED_1,
        keys,
    }
}

/// The first-person model: show and hide 11 keys (367 ms), begin 10 (334
/// ms), act 3 (100 ms), end 6 (200 ms), playing 45 (1501 ms); idle and
/// throw idle loop.
fn model() -> ModelCycles {
    ModelCycles::new(vec![vec![
        cycle("draw", true, 11),
        cycle("holster_0", true, 11),
        cycle("idle_0", false, 30),
        cycle("idle_01", true, 45),
        cycle("attack_0_begin", true, 10),
        cycle("attack_0_idle", false, 30),
        cycle("attack_0_act", true, 3),
        cycle("attack_0_end", true, 6),
    ]])
}

const HUD: &str = "anim_show = draw\nanim_hide = holster_0\nanim_idle = idle_0\n\
                   anim_playing = idle_01\nanim_throw_begin = attack_0_begin\n\
                   anim_throw_idle = attack_0_idle\nanim_throw_act = attack_0_act\n\
                   anim_throw_end = attack_0_end\nvisual = hands\n";

fn system() -> Config {
    let grenade = "slot = 3\ninv_weight = 0.5\nvisual = g\nforce_min = 10\nforce_const = 25\n\
                   force_max = 30\nforce_grow_speed = 15\ndestroy_time = 2500\n\
                   snd_checkout = s\n";
    let text = format!(
        "[grenade_f1]\nclass = G_F1\nhud = grenade_hud\n{grenade}\
         [grenade_rgd5]\nclass = G_RGD5\nhud = grenade_hud\n{grenade}\
         [bolt]\nclass = II_BOLT\nhud = bolt_hud\nslot = 5\ninv_weight = 0\nvisual = b\n\
         force_min = 10\nforce_const = 20\nforce_max = 30\nforce_grow_speed = 3\n\
         destroy_time = 3000\n\
         [wpn_pm]\nclass = WP_PM\nslot = 1\ninv_weight = 1\nvisual = v\nammo_mag_size = 0\n\
         scope_status = 0\nsilencer_status = 0\ngrenade_launcher_status = 0\n\
         [grenade_hud]\n{HUD}[bolt_hud]\n{HUD}\
         [inventory]\nmax_weight = 50\nmax_belt = 5\n"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

/// The player's inventory and clock.
struct Rig {
    system: Config,
    inv: Inventory,
    now: u32,
    dead: bool,
    next_id: u16,
    events: Vec<ThrowEvent>,
}

const PLAYER: u16 = 0;

impl Rig {
    /// The inventory that took `sections`, ids from 1, their keys and
    /// motions loaded, after one frame.
    fn new(sections: &[&str]) -> Self {
        let system = system();
        let inv = Inventory::new(InventoryConfig::read(&system).unwrap());
        let mut rig = Self {
            system,
            inv,
            now: 1000,
            dead: false,
            next_id: 100,
            events: Vec::new(),
        };
        for (n, s) in sections.iter().enumerate() {
            let item = rig.item(s, n as u16 + 1);
            rig.inv.take(item);
        }
        rig.frame(0);
        rig
    }

    fn item(&self, section: &str, id: u16) -> InventoryItem {
        let config = ItemConfig::read(&self.system, section).unwrap();
        let mut i = InventoryItem::create(config, id, None, PLAYER, "");
        if let Some(t) = &mut i.throwable {
            let c = ThrowConfig::read(&self.system, section, &model()).unwrap();
            t.config = Some(Arc::new(c));
        }
        i
    }

    fn holder(&self, time_delta: u32) -> ThrowHolder {
        ThrowHolder {
            now: self.now,
            time_delta,
            dead: self.dead,
            id: PLAYER,
            eye: [1.0, 2.0, 3.0],
            look: [0.0, 0.0, 2.0],
            rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            offset: [0.3, 0.5, 0.5],
        }
    }

    /// A frame `dt` ms after the last: the holder set, the inventory's
    /// update, the throwables' client updates; a held object spawned is
    /// given its id at once, as the level does.
    fn frame(&mut self, dt: u32) {
        self.now += dt;
        self.inv.set_throw_holder(self.holder(dt));
        self.inv.update();
        for e in self.inv.update_throwables() {
            if let ThrowEvent::SpawnHeld { throwable, .. } = &e {
                self.inv.held_arrived(*throwable, self.next_id);
                self.next_id += 1;
            }
            self.events.push(e);
        }
    }

    /// Frames of 16 ms for `ms` milliseconds.
    fn run(&mut self, ms: u32) {
        for _ in 0..ms.div_ceil(16) {
            self.frame(16);
        }
    }

    fn action(&mut self, action: WeaponAction) {
        self.inv.set_throw_holder(self.holder(0));
        self.inv.throwable_action(action);
    }

    fn t(&self, id: u16) -> &Throwable {
        self.inv.item(id).unwrap().throwable.as_ref().unwrap()
    }

    fn take_events(&mut self) -> Vec<ThrowEvent> {
        std::mem::take(&mut self.events)
    }

    fn launches(&mut self) -> Vec<Launch> {
        (self.take_events().into_iter())
            .filter_map(|e| match e {
                ThrowEvent::Launched(l) => Some(l),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn the_keys_and_motions_are_read() {
    let system = system();
    let c = ThrowConfig::read(&system, "bolt", &model()).unwrap();
    assert_eq!(
        (c.force_min, c.force_const, c.force_max, c.force_grow_speed),
        (10.0, 20.0, 30.0, 3.0)
    );
    assert_eq!(c.destroy_time, 3000);
    assert_eq!(c.motion(SHOWING).unwrap().delay(), 367);
    assert_eq!(c.motion(THROW_BEGIN).unwrap().delay(), 334);
    assert_eq!(c.motion(THROW_ACT).unwrap().delay(), 100);
    assert_eq!(c.motion(THROW_END).unwrap().delay(), 200);
    assert_eq!(c.motion(IDLE).unwrap().delay(), 0, "loops");
    // A missing key is an error; a grenade also reads `snd_checkout`.
    let text = format!(
        "[g]\nclass = G_F1\nhud = h\nforce_min = 1\nforce_const = 1\nforce_max = 1\n\
         force_grow_speed = 1\ndestroy_time = 1\n[b]\nclass = II_BOLT\nhud = h\n\
         force_min = 1\nforce_const = 1\nforce_max = 1\nforce_grow_speed = 1\n\
         destroy_time = 1\n[c]\nclass = II_BOLT\nhud = h\n[h]\n{HUD}"
    );
    let system = ltx::parse(text.as_bytes()).unwrap();
    assert!(ThrowConfig::read(&system, "g", &model()).is_err());
    assert!(ThrowConfig::read(&system, "b", &model()).is_ok());
    assert!(ThrowConfig::read(&system, "c", &model()).is_err());
    // A motion the model lacks plays nothing.
    let none = ThrowConfig::read(&system, "b", &ModelCycles::default()).unwrap();
    assert!(none.motion(SHOWING).is_none());
}

/// 2, 4: a grenade taken out is idle at once and requests showing, whose
/// motion makes it visible at its end; the bolt only requests showing.
#[test]
fn taking_out_shows_the_throwable() {
    let mut r = Rig::new(&["grenade_f1", "bolt"]);
    let g = r.t(1);
    assert_eq!((g.state, g.visible, g.hud.hidden), (SHOWING, false, false));
    assert_eq!(g.played.as_ref().unwrap().motion, "draw");
    assert!(!g.played.as_ref().unwrap().mixing && g.busy);
    assert_eq!(g.report_due(), Some(1000 + 367));
    r.run(400);
    let g = r.t(1);
    assert_eq!((g.state, g.visible, g.busy), (IDLE, true, false));
    assert_eq!(g.played.as_ref().unwrap().motion, "idle_0");
    // The bolt, not in the hands: hidden, invisible.
    assert_eq!((r.t(2).state, r.t(2).visible), (HIDDEN, false));
    r.inv.slot_key(6);
    r.frame(16);
    assert_eq!((r.inv.in_hands(), r.t(2).state), (Some(2), SHOWING));
    let mut bolt = Throwable::new(ThrowKind::Bolt, 2);
    bolt.take_out();
    assert_eq!(bolt.state, HIDDEN, "showing requested only");
    assert_eq!(bolt.requested().collect::<Vec<_>>(), [SHOWING]);
}

/// 10's second example: the bolt thrown with `wpn_fire` at `force_const`;
/// its next held object spawned at the throw, then it is shown again.
#[test]
fn the_bolt_is_thrown_with_wpn_fire() {
    let mut r = Rig::new(&["bolt"]);
    r.run(600);
    assert_eq!(r.t(1).state, IDLE);
    r.take_events();
    r.action(WeaponAction::FirePress);
    let t = r.t(1);
    assert!(t.constant_force && t.throw_flag);
    assert_eq!(t.requested().collect::<Vec<_>>(), [THROW_BEGIN]);
    r.action(WeaponAction::FireRelease);
    r.frame(16);
    assert_eq!((r.t(1).state, r.t(1).force), (THROW_BEGIN, 10.0));
    assert!(r.take_events().is_empty(), "the bolt has no checkout sound");
    // Begin's end (334 ms): a held object spawned, act requested.
    r.run(340);
    assert_eq!(r.t(1).held, Some(100));
    assert_eq!(r.t(1).state, THROW_ACT);
    assert!(!r.t(1).throw_flag);
    // Act's end (100 ms): thrown at force_const, the force back to
    // force_min, the next held object spawned, throw end at once.
    r.run(110);
    assert_eq!(r.t(1).state, THROW_END);
    assert_eq!(r.t(1).force, 10.0);
    assert_eq!(r.t(1).held, Some(101), "the new one held");
    // Event 3 comes back at the next update.
    r.frame(16);
    assert_eq!(r.t(1).held, Some(101), "still held");
    let launches = r.launches();
    assert_eq!(
        launches,
        [Launch {
            throwable: 1,
            object: 100,
            force: 20.0,
            destroy_time: launches[0].destroy_time,
            initiator: None,
            // physics-throwing.md 2: the eye moved by the offset along the
            // player's rows; the camera's direction as it is.
            aim: Some(Aim {
                point: [1.3, 2.5, 3.5],
                direction: [0.0, 0.0, 2.0],
            }),
        }]
    );
    // End's end (200 ms): showing at once, then idle.
    r.run(210);
    assert_eq!(r.t(1).state, SHOWING);
    r.run(400);
    assert_eq!(r.t(1).state, IDLE);
    assert_eq!(r.inv.in_hands(), Some(1), "the bolt stays in the hands");
}

/// The destroy time is `time_global()` + `destroy_time` at the throw.
#[test]
fn the_throw_sets_the_destroy_time() {
    let mut r = Rig::new(&["bolt"]);
    r.run(600);
    r.action(WeaponAction::FirePress);
    r.frame(16);
    r.run(340);
    r.take_events();
    // Act ends at the first update after its 100 ms.
    let begun = r.t(1).report_due().unwrap() - 100;
    let mut thrown = None;
    while thrown.is_none() {
        r.frame(16);
        if r.t(1).state == THROW_END {
            thrown.get_or_insert(r.now);
        }
    }
    r.frame(16);
    let launch = r.launches()[0];
    assert!(begun + 100 < thrown.unwrap());
    assert_eq!(launch.destroy_time, thrown.unwrap() + 3000);
}

/// 10's first example: `wpn_zoom` held, the force grows to `force_max`
/// with the indicator; released, the grenade is thrown at the force
/// reached, then the next F1 of the backpack is taken out and the thrown
/// one destroyed.
#[test]
fn a_grenade_is_thrown_by_holding_wpn_zoom() {
    let mut r = Rig::new(&["grenade_f1", "grenade_rgd5", "grenade_f1"]);
    assert_eq!(r.inv.slots[3], Some(1));
    r.run(400);
    r.take_events();
    r.action(WeaponAction::ZoomPress);
    assert!(!r.t(1).constant_force && !r.t(1).throw_flag);
    r.frame(16);
    assert_eq!(r.t(1).state, THROW_BEGIN);
    assert_eq!(r.take_events(), [ThrowEvent::Checkout { throwable: 1 }]);
    assert_eq!(r.t(1).indicator(), None);
    r.run(340);
    assert_eq!((r.t(1).state, r.t(1).held), (THROW_IDLE, Some(100)));
    assert_eq!(r.t(1).played.as_ref().unwrap().motion, "attack_0_idle");
    // 0.24 a 16 ms update.
    let before = r.t(1).force;
    r.frame(16);
    assert!((r.t(1).force - before - 0.24).abs() < 1e-5);
    let progress = r.t(1).indicator().unwrap();
    assert!((progress - (r.t(1).force - 10.0) / 20.0).abs() < 1e-6);
    // After 1.33 s, 30 and no more.
    r.run(1400);
    assert_eq!(r.t(1).force, 30.0);
    assert_eq!(r.t(1).indicator(), Some(1.0));
    r.action(WeaponAction::ZoomRelease);
    assert_eq!(r.t(1).indicator(), None, "not drawn after the release");
    r.frame(16);
    assert_eq!(r.t(1).state, THROW_ACT);
    r.run(110);
    assert_eq!(r.t(1).state, THROW_END);
    assert!(r.t(1).thrown);
    r.frame(16);
    let launch = r.launches()[0];
    assert_eq!((launch.object, launch.force), (100, 30.0));
    assert_eq!(launch.initiator, Some(PLAYER));
    assert_eq!(r.t(1).held, None);
    // End's end: hidden requested; when it comes back, 6.2.
    while r.inv.item(1).is_some() {
        r.frame(16);
    }
    assert!(r.take_events().contains(&ThrowEvent::Destroyed { id: 1 }));
    // The next F1 (3, not the RGD-5) put into slot 3 and taken out (twice,
    // as event 34 comes back), its showing come back in the same update.
    assert_eq!(r.inv.slots[3], Some(3));
    assert_eq!(
        (r.inv.active_slot, r.inv.pending_slot()),
        (Some(3), Some(3))
    );
    assert_eq!(r.inv.item(2).unwrap().place, Place::Backpack);
    assert_eq!((r.t(3).state, r.t(3).visible), (SHOWING, false));
    r.run(400);
    assert_eq!((r.t(3).state, r.t(3).visible), (IDLE, true));
}

/// 5.1: `wpn_zoom` released during the begin motion lets go at its end
/// with `force_min`; `wpn_fire` while holding `wpn_zoom` lets go at once
/// with `force_const`.
#[test]
fn the_force_follows_the_keys() {
    let mut r = Rig::new(&["grenade_f1", "grenade_f1"]);
    r.run(400);
    r.action(WeaponAction::ZoomPress);
    r.frame(16);
    r.action(WeaponAction::ZoomRelease);
    assert!(r.t(1).throw_flag);
    r.run(340);
    assert_eq!(r.t(1).state, THROW_ACT);
    r.run(130);
    assert_eq!(r.launches()[0].force, 10.0);
    // The next grenade: zoom held into throw idle, then wpn_fire.
    r.run(800);
    assert_eq!((r.inv.in_hands(), r.t(2).state), (Some(2), IDLE));
    r.action(WeaponAction::ZoomPress);
    r.run(500);
    assert_eq!(r.t(2).state, THROW_IDLE);
    r.action(WeaponAction::FirePress);
    assert!(r.t(2).constant_force && r.t(2).throw_flag);
    // Requested at the next update, entered at the one after.
    r.frame(16);
    assert_eq!(r.t(2).requested().collect::<Vec<_>>(), [THROW_ACT]);
    r.frame(16);
    assert_eq!(r.t(2).state, THROW_ACT);
    r.run(130);
    assert_eq!(r.launches()[0].force, 25.0);
    // wpn_zoom pressed in throw idle sets the throw flag again.
    let mut t = Throwable::new(ThrowKind::Bolt, 9);
    t.state = THROW_IDLE;
    assert!(t.action(WeaponAction::ZoomPress));
    assert!(t.throw_flag && !t.constant_force);
    // No other action is taken.
    assert!(!t.action(WeaponAction::NextPress));
    assert!(!t.action(WeaponAction::Reload));
}

/// 6.2: without a grenade of the same section, the first backpack grenade
/// of slot 3; without any, the hands are empty at the next update.
#[test]
fn after_the_last_grenade_the_hands_are_empty() {
    let mut r = Rig::new(&["grenade_f1", "grenade_rgd5"]);
    r.run(400);
    r.action(WeaponAction::FirePress);
    r.run(1200);
    assert_eq!(r.inv.in_hands(), Some(2), "the RGD-5 next");
    r.run(600);
    r.action(WeaponAction::FirePress);
    r.run(800);
    assert!(r.inv.item(2).is_none());
    assert_eq!(r.inv.slots[3], None);
    assert_eq!(r.inv.active_slot, None);
}

/// 7: a grenade put away during a throw with a held grenade is thrown
/// first; dead, at force 0 and not constant. The bolt is not.
#[test]
fn a_grenade_put_away_during_a_throw_is_thrown() {
    let mut r = Rig::new(&["grenade_f1", "wpn_pm"]);
    r.run(400);
    r.action(WeaponAction::ZoomPress);
    r.run(500);
    assert_eq!(r.t(1).state, THROW_IDLE);
    let force = r.t(1).force;
    r.take_events();
    r.inv.slot_key(2);
    let t = r.t(1);
    assert!(t.thrown && t.report_due().is_none());
    assert_eq!((t.state, t.next), (HIDDEN, HIDDEN));
    // The pistol is taken out at the next update; the grenade's hiding
    // motion, then hidden and 6.2.
    r.frame(16);
    assert_eq!(r.inv.in_hands(), Some(2));
    let launch = r.launches()[0];
    assert_eq!(launch.force, force);
    // Not the active item: no aim from the player (physics-throwing.md 2).
    assert_eq!(launch.aim, None);
    assert_eq!(r.t(1).state, HIDING);
    r.run(400);
    assert!(r.inv.item(1).is_none());
    // Dead: force 0, not constant.
    let mut r = Rig::new(&["grenade_f1", "wpn_pm"]);
    r.run(400);
    r.action(WeaponAction::FirePress);
    r.run(370);
    assert_eq!(r.t(1).state, THROW_ACT);
    r.dead = true;
    r.inv.set_throw_holder(r.holder(0));
    r.inv.slot_key(2);
    assert!(!r.t(1).constant_force);
    r.frame(16);
    assert_eq!(r.launches()[0].force, 0.0);
    // The bolt keeps its held object.
    let mut r = Rig::new(&["bolt", "wpn_pm"]);
    r.run(600);
    r.action(WeaponAction::ZoomPress);
    r.run(500);
    assert_eq!(r.t(1).state, THROW_IDLE);
    r.inv.slot_key(2);
    r.run(400);
    assert_eq!(r.t(1).held, Some(100));
    assert!(r.launches().is_empty());
    assert_eq!(r.t(1).state, HIDDEN);
}

/// 5.1: no held object is spawned for a dead holder, so the throw does
/// nothing.
#[test]
fn a_dead_holder_throws_nothing() {
    let mut r = Rig::new(&["grenade_f1"]);
    r.run(400);
    r.action(WeaponAction::FirePress);
    r.dead = true;
    r.run(800);
    assert_eq!(r.t(1).held, None);
    assert!(!r.t(1).thrown);
    assert!(r.launches().is_empty());
    assert_eq!(r.t(1).state, HIDDEN, "throw end still ends in hidden");
}

/// 4 step 3: after 10 s of idle the playing motion runs once.
#[test]
fn a_long_idle_plays_the_playing_motion() {
    let mut r = Rig::new(&["grenade_f1"]);
    r.run(400);
    assert_eq!(r.t(1).state, IDLE);
    r.run(10_000);
    assert_eq!(r.t(1).state, PLAYING);
    assert_eq!(r.t(1).played.as_ref().unwrap().motion, "idle_01");
    r.run(1520);
    assert_eq!(r.t(1).state, IDLE);
    assert!(r.t(1).state_time < 100, "a new state time");
}

/// `wpn_next` a grenade does not take switches the grenade type
/// (active-slot.md 7); with the bolt, nothing.
#[test]
fn wpn_next_switches_the_grenade_type() {
    let mut r = Rig::new(&["grenade_f1", "grenade_rgd5"]);
    r.run(400);
    r.action(WeaponAction::NextPress);
    r.frame(16);
    assert_eq!(r.inv.in_hands(), Some(2));
    let mut r = Rig::new(&["bolt", "grenade_f1"]);
    r.run(600);
    r.action(WeaponAction::NextPress);
    r.frame(16);
    assert_eq!(r.inv.in_hands(), Some(1));
}

/// The bolt's held objects (review gap): when the next one arrives before
/// the thrown one's release comes back, the new one stays held.
#[test]
fn a_release_clears_only_its_own_object() {
    let mut t = Throwable::new(ThrowKind::Bolt, 1);
    t.arrive(5);
    t.state = THROW_ACT;
    t.throw(&ThrowHolder::default(), true);
    assert_eq!(t.effects, [Effect::SpawnHeld]);
    t.arrive(6);
    t.update(&ThrowHolder::default());
    assert_eq!(t.held, Some(6));
}
