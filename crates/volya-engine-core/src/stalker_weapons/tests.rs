// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::item_handler::{self, GoalError, Hands, ItemHandler, Key};
use super::*;
use crate::character::inventory::{Inventory, InventoryConfig, InventoryItem, ItemConfig};
use crate::weapons::hand;
use volya_engine_formats::ltx;

fn config() -> Config {
    let weapon = "visual = v\nscope_status = 0\nsilencer_status = 0\ngrenade_launcher_status = 0\n";
    let queues = "weapon_min_queue_size_far = 1\nweapon_max_queue_size_far = 6\n\
        weapon_min_queue_interval_far = 500\nweapon_max_queue_interval_far = 1000\n\
        weapon_min_queue_size_medium = 4\nweapon_max_queue_size_medium = 6\n\
        weapon_min_queue_interval_medium = 500\nweapon_max_queue_interval_medium = 750\n\
        weapon_min_queue_size_close = 4\nweapon_max_queue_size_close = 10\n\
        weapon_min_queue_interval_close = 300\nweapon_max_queue_interval_close = 500\n";
    let text = format!(
        "[rifle]\nclass = WP_BM16\nslot = 2\ninv_weight = 3\nammo_mag_size = 2\n{weapon}\
         [pistol]\nclass = WP_PM\nslot = 1\ninv_weight = 1\nammo_mag_size = 8\n{weapon}\
         [grenade]\nclass = G_RGD5\nvisual = v\nslot = 3\ninv_weight = 0.5\n\
         [inventory]\nmax_weight = 50\nmax_belt = 5\n\
         [walker]\ndisp_walk_stand = 8\ndisp_walk_crouch = 4\ndisp_run_stand = 14\n\
         disp_run_crouch = 6\ndisp_stand_stand = 4\ndisp_stand_crouch = 2\n\
         disp_stand_stand_zoom = 1.5\ndisp_stand_crouch_zoom = 1.25\n{queues}\
         [ranks_properties]\ndispersion_novice_k = 1.0\ndispersion_experienced_k = 0.1\n"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

// Section 1 and 4.

#[test]
fn keys_and_the_queue_by_distance() {
    let system = config();
    let keys = StalkerWeaponKeys::read(&system, "walker").unwrap();
    assert_eq!(keys.walk, [8.0, 4.0]);
    assert_eq!(keys.stand_zoom, [1.5, 1.25]);
    assert_eq!(keys.queues[2], Queue::new(4, 10, 300, 500));
    assert!(StalkerWeaponKeys::read(&system, "rifle").is_err());
    let q = |t, d| queue_by_distance(t, d, &keys);
    assert_eq!(q(Some(PISTOLS), 30.5), Queue::new(1, 1, 1_000, 1_250));
    assert_eq!(q(Some(PISTOLS), 30.0), Queue::new(2, 4, 750, 1_000));
    assert_eq!(q(Some(PISTOLS), 15.0), Queue::new(3, 5, 500, 750));
    assert_eq!(q(Some(SHOTGUNS), 20.0), Queue::new(1, 1, 750, 1_250));
    assert_eq!(q(Some(SNIPER_RIFLES), 2.0), Queue::new(1, 1, 3_000, 4_000));
    assert_eq!(q(Some(6), 40.0), keys.queues[0]);
    assert_eq!(q(None, 20.0), keys.queues[1]);
    assert_eq!(q(Some(9), 1.0), keys.queues[2]);
}

/// 4.4 and the worked example (10.3).
#[test]
fn the_dispersion_term() {
    let system = config();
    let keys = StalkerWeaponKeys::read(&system, "walker").unwrap();
    let ranks = RankDispersion::read(&system).unwrap();
    assert_eq!(ranks.factor(140), 0.1);
    assert!((ranks.factor(0) + 0.8).abs() < 1e-6);
    let f40 = ranks.factor(40);
    assert!((f40 + 0.44).abs() < 1e-6);
    let still = Posture {
        gait: Gait::Stand,
        crouched: false,
        path_built: false,
        path_completed: false,
        active_item: true,
        handler_state: Some(17),
    };
    let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert!(close(dispersion_term(&keys, 0.1, &still), 0.006_981_3));
    let idle = Posture {
        handler_state: Some(8),
        ..still
    };
    assert!(close(dispersion_term(&keys, 0.1, &idle), 0.002_618_0));
    let walking = Posture {
        gait: Gait::Walk,
        ..idle
    };
    assert!(close(dispersion_term(&keys, f40, &walking), -0.061_435_6));
    // A built path counts as standing whatever the gait; walking fails
    // the aiming test unless the path is completed.
    let built = Posture {
        path_built: true,
        handler_state: Some(17),
        ..walking
    };
    assert!(!built.aiming());
    assert_eq!(dispersion_term(&keys, 1.0, &built), 1.5 * DEGREE);
    let crouched = Posture {
        crouched: true,
        ..built
    };
    assert_eq!(dispersion_term(&keys, 1.0, &crouched), 2.0 * DEGREE);
    assert!(aiming_state(Some(21)) && !aiming_state(Some(18)) && !aiming_state(None));
}

#[test]
fn directions_and_the_origin_of_a_shot() {
    let (h, e) = heading_elevation(dir(0.3, -0.2));
    assert!((h - 0.3).abs() < 1e-6 && (e + 0.2).abs() < 1e-6);
    assert_eq!(
        heading_elevation([0.0, 1.0, 0.0]),
        (0.0, std::f32::consts::FRAC_PI_2)
    );
    let d = turned([0.0, 0.0, 1.0], Some(ShotOffsets { v: 0.1, h: 0.2 }));
    let (h, e) = heading_elevation(d);
    assert!((h - 0.2).abs() < 1e-6 && (e - 0.1).abs() < 1e-6);
    assert_eq!(
        bone_turning(Some(ShotOffsets { v: 0.1, h: 0.2 })),
        (-0.2, -0.1)
    );
    assert_eq!(bone_turning(None), (0.0, 0.0));
    let s = Aiming {
        position: [1.0, 2.0, 3.0],
        centre: [1.0, 3.0, 3.0],
        eye: ([1.0, 4.0, 3.0], [1.0, 0.0, 0.0]),
        head: (0.0, 0.0),
        alive: true,
        script_animations_empty: true,
        crouched: false,
        standing_still: false,
        effect: None,
    };
    assert_eq!(
        fire_origin(InHands::None, &s),
        ([1.0, 2.0, 3.0], [0.0, 0.0, 1.0])
    );
    assert_eq!(fire_origin(InHands::Other, &s), s.eye);
    let weapon = InHands::Weapon {
        fire_point: [9.0; 3],
        fire_direction: [0.0, 1.0, 0.0],
    };
    let walking = fire_origin(weapon, &s);
    assert_eq!(walking.0, [1.0, 3.5, 3.5]);
    let still = Aiming {
        standing_still: true,
        ..s
    };
    assert_eq!(fire_origin(weapon, &still), s.eye);
    let playing = Aiming {
        script_animations_empty: false,
        ..still
    };
    assert_eq!(fire_origin(weapon, &playing), ([9.0; 3], [0.0, 1.0, 0.0]));
}

/// 4.3: the five rays, the pass-through factor and the marks.
#[test]
fn the_line_of_fire_test() {
    assert_eq!(line_of_fire_range(None), 50.0);
    assert_eq!(line_of_fire_range(Some(70.0)), 71.0);
    assert_eq!(line_of_fire_range(Some(10.0)), 50.0);
    let wall = RayHit {
        distance: 5.0,
        pass_through: 0.5,
        entity_enemy: None,
    };
    let enemy = RayHit {
        distance: 20.0,
        pass_through: 1.0,
        entity_enemy: Some(true),
    };
    let friend = RayHit {
        distance: 10.0,
        pass_through: 1.0,
        entity_enemy: Some(false),
    };
    // Through a thin wall to the enemy on the first ray, a friend on the
    // second: both marks, no more rays.
    let mut rays = 0;
    let marks = line_of_fire([0.0; 3], [0.0, 0.0, 1.0], 50.0, 0.4, &mut |_, _, _| {
        rays += 1;
        if rays == 1 {
            vec![wall, enemy]
        } else {
            vec![friend]
        }
    });
    assert_eq!(rays, 2);
    assert_eq!(
        marks,
        LineOfFire {
            enemy: true,
            non_enemy: true,
            reach: 20.0,
        }
    );
    // A wall below the threshold stops each ray: five rays, no mark.
    let mut rays = 0;
    let marks = line_of_fire([0.0; 3], [0.0, 0.0, 1.0], 50.0, 0.6, &mut |_, _, _| {
        rays += 1;
        vec![wall, enemy]
    });
    let wall_only = LineOfFire {
        reach: 5.0,
        ..LineOfFire::default()
    };
    assert_eq!((rays, marks), (5, wall_only));
    // Nothing on the rays: they reach the range.
    let marks = line_of_fire([0.0; 3], [0.0, 0.0, 1.0], 50.0, 0.6, &mut |_, _, _| vec![]);
    assert_eq!(marks.reach, 50.0);
}

/// Section 5.
#[test]
fn the_throw() {
    let mut t = Throw::default();
    t.set_target([0.0, 0.0, 10.0]);
    t.update([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 10.0);
    // t = √2: v = (0, 5√2, 5√2).
    assert!((t.force - 10.0).abs() < 1e-4);
    assert!((t.direction[1] - t.direction[2]).abs() < 1e-6);
    // Valid: kept while nothing moved; a target within 0.1 m keeps it.
    t.set_target([0.0, 0.0, 10.05]);
    t.update([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 10.0);
    assert!((t.force - 10.0).abs() < 1e-4);
    t.set_target([0.0, 0.0, 40.0]);
    t.update([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], 10.0);
    assert!((t.force - 20.0).abs() < 1e-3);
}

/// 6.2 and 8.
#[test]
fn replacement_ammunition_and_ready_to_kill() {
    let mut r = Replacement::default();
    r.came_online(2);
    assert!(!r.box_left(true, "ammo", 20, true, true));
    r.came_online(1);
    assert!(!r.box_left(true, "ammo", 20, false, true));
    assert!(!r.box_left(false, "ammo", 20, true, true));
    assert!(r.box_left(true, "ammo", 20, true, true));
    assert_eq!((r.further_count("ammo"), r.further_count("other")), (20, 0));
    r.box_taken("ammo", false, true);
    assert_eq!(r.further_count("ammo"), 20);
    r.box_taken("ammo", true, true);
    assert_eq!(r.further_count("ammo"), 0);
    let w = ReadyWeapon {
        jammed: false,
        rounds: 4,
        magazine_size: 8,
        hand_state: hand::FIRE,
    };
    assert!(ready_to_kill(Some(w), false));
    assert!(!ready_to_kill(Some(w), true));
    assert!(ready_to_kill(Some(ReadyWeapon { rounds: 5, ..w }), true));
    assert!(!ready_to_kill(
        Some(ReadyWeapon {
            hand_state: hand::RELOAD,
            ..w
        }),
        false
    ));
    assert!(!ready_to_kill(
        Some(ReadyWeapon { jammed: true, ..w }),
        false
    ));
    assert!(!ready_to_kill(None, false));
}

// Sections 2 and 3: the item handler.

const RIFLE: u16 = 10;

struct Stalker {
    inventory: Inventory,
    now: u32,
    draws: Vec<u32>,
    strap: bool,
    ammo_total: u32,
    script_empty: bool,
    lof: LineOfFire,
    keys: Vec<(Key, bool)>,
    drops: Vec<u16>,
}

impl Hands for Stalker {
    fn inventory(&self) -> &Inventory {
        &self.inventory
    }
    fn inventory_mut(&mut self) -> &mut Inventory {
        &mut self.inventory
    }
    fn now(&self) -> u32 {
        self.now
    }
    fn draw(&mut self) -> u32 {
        self.draws.remove(0)
    }
    fn can_strap(&self, item: u16) -> bool {
        self.strap && item == RIFLE
    }
    fn ammo_total(&self, _: u16) -> u32 {
        self.ammo_total
    }
    fn has_first_person_part(&self, _: u16) -> bool {
        true
    }
    fn script_animations_empty(&self) -> bool {
        self.script_empty
    }
    fn line_of_fire(&mut self) -> LineOfFire {
        self.lof
    }
    fn key(&mut self, key: Key, pressed: bool) {
        self.keys.push((key, pressed));
    }
    fn drop_item(&mut self, item: u16) {
        self.drops.push(item);
    }
}

/// A stalker with `sections` taken (ids from 10), the first in its hands,
/// idle; its handler set up and told of them.
fn stalker(sections: &[&str]) -> (Stalker, ItemHandler) {
    let system = config();
    let mut inventory = Inventory::new(InventoryConfig::read(&system).unwrap());
    let mut handler = ItemHandler::new();
    for (k, s) in sections.iter().enumerate() {
        let item = InventoryItem::create(
            ItemConfig::read(&system, s).unwrap(),
            10 + k as u16,
            None,
            0,
            "",
        );
        inventory.take(item);
        handler.taken(inventory.items.last().unwrap());
    }
    inventory.update();
    for i in &mut inventory.items {
        if let Some(w) = &mut i.weapon {
            w.state = if inventory.active_slot == i.config.slot_number() {
                hand::IDLE
            } else {
                hand::HIDDEN
            };
        }
    }
    let s = Stalker {
        inventory,
        now: 1_000,
        draws: Vec::new(),
        strap: true,
        ammo_total: 2,
        script_empty: true,
        lof: LineOfFire::default(),
        keys: Vec::new(),
        drops: Vec::new(),
    };
    (s, handler)
}

fn weapon(s: &mut Stalker, id: u16) -> &mut crate::weapons::Weapon {
    let item = s.inventory.items.iter_mut().find(|i| i.id == id).unwrap();
    item.weapon.as_mut().unwrap()
}

/// 2.1: with nothing in its hands the idle goal plans the none-object's
/// plain action.
#[test]
fn set_up_idles_with_no_object() {
    let mut s = stalker(&[]).0;
    let mut h = ItemHandler::new();
    assert_eq!(h.state(), None);
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(item_handler::NONE_PLAIN));
    assert_eq!(h.state_object(), None);
    assert!(h.has_run());
}

/// Section 3 and the worked example (10.1): strapping plans 3, 4, 7, the
/// marks follow the torso's ends; unstrapping plans 5, 6, 8.
#[test]
fn strapping_and_unstrapping_follow_the_torso() {
    let (mut s, mut h) = stalker(&["rifle"]);
    h.set_goal(9, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(3));
    assert!(h.marks().strap_change && !h.strapped() && h.torso_registered());
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(3));
    h.torso_ended();
    assert!(h.strapped() && !h.torso_registered());
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(4));
    h.torso_ended();
    assert!(!h.marks().strap_change);
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(7));
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(7));
    // Unstrapping (goal idle on the weapon).
    h.set_goal(8, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(5));
    h.torso_ended();
    assert!(!h.strapped());
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(6));
    h.torso_ended();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(8));
}

/// Section 3 step 1: a strapping finished before the torso's end leaves
/// mark 2 as it was.
#[test]
fn a_strapping_cut_short_unregisters() {
    let (mut s, mut h) = stalker(&["rifle"]);
    h.set_goal(9, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(3));
    // Mark 3 is set, so idle needs unstrapping to idle first.
    h.set_goal(8, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(6));
    h.torso_ended();
    assert!(!h.strapped() && !h.marks().strap_change);
}

/// 2.2: a weapon that cannot be strapped idles instead; the pistol of
/// 10.2 asked for no object is hidden.
#[test]
fn a_weapon_that_cannot_be_strapped() {
    let (mut s, mut h) = stalker(&["pistol"]);
    s.strap = false;
    h.set_goal(9, Some(10), NO_ENEMY, &mut s).unwrap();
    assert_eq!(
        h.goal().properties()[0].condition,
        item_handler::id(10, item_handler::property::IDLE)
    );
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(8));
    h.set_goal(8, None, NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!((h.state(), h.state_object()), (Some(1), Some(10)));
    assert_eq!(s.inventory.pending_slot(), None);
    assert_eq!(
        h.set_goal(2, None, NO_ENEMY, &mut s),
        Err(GoalError::Unestablished(2))
    );
    assert_eq!(
        h.set_goal(23, None, NO_ENEMY, &mut s),
        Err(GoalError::Unknown(23))
    );
}

/// 2.2: the queue and interval drawn; the same request again before the
/// interval has run out draws nothing.
#[test]
fn the_queue_and_interval() {
    let (mut s, mut h) = stalker(&["rifle"]);
    s.draws = vec![5, 7];
    h.set_goal(6, Some(RIFLE), Queue::new(4, 10, 300, 500), &mut s)
        .unwrap();
    assert_eq!(weapon(&mut s, RIFLE).trigger.queue, 9);
    s.now += 306;
    h.set_goal(6, Some(RIFLE), Queue::new(4, 10, 300, 500), &mut s)
        .unwrap();
    assert!(s.draws.is_empty());
    // Equal bounds draw nothing; a queue size below 1 is 1.
    h.set_goal(6, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    assert_eq!(weapon(&mut s, RIFLE).trigger.queue, 1);
}

/// 2.5, 2.7: aim for 500 ms, fire, a queue wait when the queue ends, fire
/// again; the line-of-fire test's non-enemy releases.
#[test]
fn firing_aims_waits_between_queues_and_holds_fire() {
    let (mut s, mut h) = stalker(&["rifle"]);
    h.set_goal(6, Some(RIFLE), Queue::new(2, 2, 400, 400), &mut s)
        .unwrap();
    h.update(&mut s).unwrap();
    assert!(matches!(h.state(), Some(9 | 11 | 23)));
    s.now += 499;
    h.update(&mut s).unwrap();
    assert!(!h.marks().aimed_1);
    s.now += 1;
    h.update(&mut s).unwrap();
    assert!(h.marks().aimed_1);
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(17));
    assert_eq!(s.keys.last(), Some(&(Key::Fire, true)));
    // The queue ends: a queue wait, the trigger released.
    weapon(&mut s, RIFLE).trigger.queue_done = true;
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(21));
    assert_eq!(s.keys.last(), Some(&(Key::Fire, false)));
    s.now += 400;
    h.update(&mut s).unwrap();
    assert!(!weapon(&mut s, RIFLE).trigger.queue_done);
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(17));
    // A friend in the line of fire.
    s.lof.non_enemy = true;
    s.keys.clear();
    h.update(&mut s).unwrap();
    assert_eq!(s.keys, [(Key::Fire, false)]);
}

/// 2.7: an empty magazine reloads; with no spare rounds the plain action
/// stays.
#[test]
fn an_empty_magazine_reloads() {
    let (mut s, mut h) = stalker(&["rifle"]);
    if let crate::character::inventory::ItemState::Weapon(w) = &mut s.inventory.items[0].state {
        w.ammo_in_magazine = 0;
    }
    h.set_goal(6, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert!(matches!(h.state(), Some(13 | 15)));
    assert_eq!(s.keys, [(Key::Reload, true), (Key::Reload, true)]);
    s.ammo_total = 0;
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(25));
}

/// 2.7, section 7: a goal on another weapon hides the one in the hands,
/// then shows it.
#[test]
fn changing_weapons_hides_then_shows() {
    let (mut s, mut h) = stalker(&["pistol", "rifle"]);
    assert_eq!(s.inventory.in_hands(), Some(10));
    h.set_goal(8, Some(11), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!((h.state(), h.state_object()), (Some(1), Some(10)));
    // The pistol puts itself away; once hidden the inventory's update
    // leaves no slot active, and the rifle is shown.
    weapon(&mut s, 10).state = hand::HIDDEN;
    s.inventory.update();
    assert_eq!(s.inventory.active_slot, None);
    h.update(&mut s).unwrap();
    assert_eq!((h.state(), h.state_object()), (Some(0), Some(11)));
    assert_eq!(s.inventory.pending_slot(), Some(2));
}

/// 2.5: drop sends event 3; a missile's fire presses until throw begin.
#[test]
fn dropping_and_throwing() {
    let (mut s, mut h) = stalker(&["rifle"]);
    h.set_goal(10, Some(RIFLE), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(2));
    assert_eq!(s.drops, [RIFLE]);
    let (mut s, mut h) = stalker(&["grenade"]);
    let state = s.inventory.items[0].throwable.as_ref().map(|t| t.state);
    assert!(state.is_some());
    s.inventory.items[0].throwable.as_mut().unwrap().state = throwing_state::IDLE;
    h.set_goal(6, Some(10), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(27));
    assert_eq!(s.keys.last(), Some(&(Key::Fire, true)));
    s.inventory.items[0].throwable.as_mut().unwrap().state = throwing_state::THROW_BEGIN;
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(28));
    assert_eq!(s.keys.last(), Some(&(Key::Fire, false)));
}

use crate::weapons::throwing::state as throwing_state;

/// 2.1: an update that fails (a goal on an item it has no entries for)
/// idles with no object and updates again.
#[test]
fn a_failed_update_idles() {
    let (mut s, mut h) = stalker(&["rifle"]);
    h.set_goal(8, Some(99), NO_ENEMY, &mut s).unwrap();
    h.update(&mut s).unwrap();
    assert_eq!((h.state(), h.state_object()), (Some(1), Some(RIFLE)));
    // A lost item's entries go.
    h.lost(RIFLE);
    s.inventory.remove(RIFLE);
    h.update(&mut s).unwrap();
    assert_eq!(h.state(), Some(item_handler::NONE_PLAIN));
}
