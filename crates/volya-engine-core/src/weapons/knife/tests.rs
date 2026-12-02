// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/knife.md on synthetic knives, models and configurations.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::weapons::{Cycle, FireFrame, ModelCycles, WeaponKind, WeaponMotions};
use volya_engine_formats::ltx;
use volya_engine_formats::skeletal_motions::quantize;

/// A knife section's text with `extra` lines (1.1, 1.2).
fn text(extra: &str) -> String {
    format!(
        "[k]\nclass = WP_KNIFE\nhud = k_hud\nhit_power = 1.8, 2.0, 2.2, 2.4\nhit_impulse = 120\n\
         fire_distance = 1.4\nbullet_speed = 1000\nuse_aim_bullet = false\nwm_size = 0.1\n\
         snd_shoot = weapons\\knife_1\n{extra}\n\
         [k_hud]\nvisual = weapons\\knife\nanim_idle = idle\nanim_hide = hide\nanim_draw = draw\n\
         anim_shoot1_start = shoot1_start\nanim_shoot2_start = shoot2_start\n\
         anim_shoot1_end = shoot1_end\nanim_shoot2_end = shoot2_end\n"
    )
}

fn system(extra: &str) -> Config {
    ltx::parse(text(extra).as_bytes()).unwrap()
}

const SECOND: &str = "hit_power_2 = 3\nhit_impulse_2 = 90\nhit_type = wound\nhit_type_2 = WOUND_2";

/// 1.1, 1.2: the attacks' values, the strike sounds and the mark size.
#[test]
fn the_knife_reads_its_attacks() {
    let c = KnifeConfig::read(
        &system(&format!("{SECOND}\nsnd_shoot1 = a\nsnd_shoot2 = b")),
        "k",
    )
    .unwrap();
    assert_eq!(
        c.attacks[0],
        Attack {
            powers: [2.4, 2.2, 2.0, 1.8],
            impulse: 120.0,
            hit_type: 3,
        }
    );
    // One value fills all four; the type name ignores case.
    assert_eq!(
        c.attacks[1],
        Attack {
            powers: [3.0; 4],
            impulse: 90.0,
            hit_type: 9,
        }
    );
    assert_eq!(c.strike_sounds, ["weapons\\knife_1", "a", "b"]);
    assert_eq!(
        (c.wm_size, c.fire_distance, c.bullet_speed),
        (0.1, 1.4, 1000.0)
    );
}

/// 1.1, 1.2: every key is required, any other type name is fatal and no
/// strike sound is an assertion failure.
#[test]
fn the_knife_refuses_missing_keys_and_unknown_types() {
    let missing = SECOND.replace("hit_impulse_2 = 90\n", "");
    let e = KnifeConfig::read(&system(&missing), "k").unwrap_err();
    assert!(e.to_string().contains("hit_impulse_2"), "{e}");
    let physic = SECOND.replace("WOUND_2", "physic_strike");
    let e = KnifeConfig::read(&system(&physic), "k").unwrap_err();
    assert!(e.to_string().contains("Unsupported hit type!"), "{e}");
    // snd_shoot1 alone still gives a sound; none at all is refused.
    let cfg = text(&format!("{SECOND}\nsnd_shoot1 = a"));
    let cfg = cfg.replace("snd_shoot = weapons\\knife_1\n", "");
    let c = KnifeConfig::read(&ltx::parse(cfg.as_bytes()).unwrap(), "k").unwrap();
    assert_eq!(c.strike_sounds, ["a"]);
    let cfg = cfg.replace("snd_shoot1 = a", "");
    let e = KnifeConfig::read(&ltx::parse(cfg.as_bytes()).unwrap(), "k").unwrap_err();
    assert!(e.to_string().contains("no strike sound"), "{e}");
}

/// The knife's attack motions as in 1.3's data (stored speed 2): 19, 40,
/// 30 and 29 keys.
fn attack_cycles() -> Vec<Cycle> {
    let cycle = |name: &str, keys| Cycle {
        name: name.to_owned(),
        stop_at_end: true,
        speed: quantize(2.0),
        keys,
    };
    vec![
        cycle("shoot1_start", 19),
        cycle("shoot1_end", 40),
        cycle("shoot2_start", 30),
        cycle("shoot2_end", 29),
    ]
}

/// 1.1 step 2, 1.3: the attack lists are built and required; their delays.
#[test]
fn the_knife_builds_its_attack_lists() {
    let mut cycles = vec![
        Cycle {
            name: "idle".into(),
            stop_at_end: false,
            speed: quantize(1.0),
            keys: 30,
        },
        Cycle {
            name: "hide".into(),
            stop_at_end: true,
            speed: quantize(1.0),
            keys: 30,
        },
        Cycle {
            name: "draw".into(),
            stop_at_end: true,
            speed: quantize(1.0),
            keys: 30,
        },
    ];
    cycles.extend(attack_cycles());
    let s = system(SECOND);
    let m = WeaponMotions::read(
        &s,
        "k",
        WeaponKind::Knife,
        &ModelCycles::new(vec![cycles.clone()]),
    )
    .unwrap();
    let delays: Vec<u32> = ATTACK_LISTS
        .iter()
        .map(|&k| m.list((k, false)).unwrap()[0].delay())
        .collect();
    assert_eq!(delays, [317, 500, 667, 484]);
    cycles.retain(|c| c.name != "shoot2_end");
    let e = WeaponMotions::read(&s, "k", WeaponKind::Knife, &ModelCycles::new(vec![cycles]));
    assert!(e.unwrap_err().to_string().contains("anim_shoot2_end"));
}

/// A knife in idle with its keys and lists (1.3's data and timings).
fn knife() -> Weapon {
    let mut w = Weapon::new(WeaponKind::Knife, IDLE);
    let mut lists: BTreeMap<_, _> = [("anim_idle", "idle", false), ("anim_hide", "hide", true)]
        .into_iter()
        .map(|(key, name, stop)| {
            let c = Cycle {
                name: name.into(),
                stop_at_end: stop,
                speed: quantize(1.0),
                keys: 30,
            };
            ((key, false), vec![c])
        })
        .collect();
    for c in attack_cycles() {
        let key = ATTACK_LISTS
            .into_iter()
            .find(|k| k.ends_with(&c.name))
            .unwrap();
        lists.insert((key, false), vec![c]);
    }
    w.motions = Some(Arc::new(WeaponMotions::new(lists)));
    w.set_knife(Arc::new(KnifeConfig::read(&system(SECOND), "k").unwrap()));
    w
}

/// The player at `now` with `rounds` in the knife's magazine, its camera at
/// `origin` looking along `direction`, at difficulty `difficulty`; draws
/// counted.
struct Run {
    now: u32,
    rounds: u16,
    difficulty: Option<u8>,
    draws: u32,
}

impl Run {
    fn new() -> Self {
        Self {
            now: 0,
            rounds: 0,
            difficulty: Some(0),
            draws: 0,
        }
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut Holder<'_>) -> T) -> T {
        let mut draws = 0;
        let mut draw = || {
            draws += 1;
            0
        };
        let mut h = Holder {
            now: self.now,
            sprint: false,
            in_vehicle: false,
            rounds: self.rounds,
            draw: &mut draw,
            rand: &mut || 0,
            condition: 1.0,
            frame: FireFrame {
                origin: [1.0, 2.0, 3.0],
                direction: [0.0, 0.0, 2.0],
                difficulty: self.difficulty,
                holder: 7,
                ..FireFrame::default()
            },
            ammo_type: 0,
            silencer: false,
            weapon: 9,
            boxes: &mut [],
            addons: 0,
        };
        let out = f(&mut h);
        self.rounds = h.rounds;
        self.draws += draws;
        out
    }

    fn update(&mut self, w: &mut Weapon) {
        self.with(|h| w.update(h));
    }

    fn action(&mut self, w: &mut Weapon, a: WeaponAction) -> bool {
        self.with(|h| w.action(a, h))
    }

    /// Updates at `now`.
    fn at(&mut self, w: &mut Weapon, now: u32) {
        self.now = now;
        self.update(w);
    }
}

fn played(w: &Weapon) -> (&str, bool) {
    let p = w.played.as_ref().unwrap();
    (p.motion.as_str(), p.mixing)
}

fn bullets(effects: &[FireEffect]) -> Vec<&Bullet> {
    (effects.iter())
        .filter_map(|e| match e {
            FireEffect::Bullet(b) => Some(b),
            _ => None,
        })
        .collect()
}

/// Section 6's example: the first attack at `gd_novice`, its start motion,
/// the strike at its end report and idle after the end motion.
#[test]
fn the_first_attack_strikes_after_its_start_motion() {
    let mut w = knife();
    let mut run = Run::new();
    assert!(run.action(&mut w, WeaponAction::FirePress));
    assert!(w.trigger.held);
    assert_eq!(w.requested().collect::<Vec<_>>(), [FIRE]);
    run.update(&mut w);
    assert_eq!((w.state, played(&w)), (FIRE, ("shoot1_start", false)));
    assert!(w.busy && w.strike.swing);
    assert_eq!(
        (w.strike.hit_type, w.strike.power, w.strike.impulse),
        (3, 2.4, 120.0)
    );
    assert_eq!(w.report_due(), Some(317));
    // A press while busy is not taken.
    assert!(!run.action(&mut w, WeaponAction::FirePress));
    assert!(w.requested().next().is_none());
    w.take_fire_effects();
    let draws = run.draws;
    run.at(&mut w, 317);
    assert!(bullets(&w.take_fire_effects()).is_empty());
    run.at(&mut w, 318);
    assert_eq!(played(&w), ("shoot1_end", true));
    assert!(!w.strike.swing && w.busy);
    // One draw for the end list, one for the strike sound.
    assert_eq!(run.draws - draws, 2);
    let effects = w.take_fire_effects();
    assert_eq!(
        effects[0],
        FireEffect::StrikeSound {
            draw: 0,
            origin: [1.0, 2.0, 3.0]
        }
    );
    assert_eq!(
        bullets(&effects),
        [&Bullet {
            origin: [1.0, 2.0, 3.0],
            direction: [0.0, 0.0, 1.0],
            speed: 1000.0,
            power: 2.4,
            impulse: 120.0,
            distance: 1.4,
            hit_type: 3,
            k_pierce: 1.0,
            k_ap: 0.0,
            air_resistance: 0.0,
            wm_size: 0.1,
            tracer: false,
            tracer_color: 0,
            explosive: false,
            ricochets: false,
            hit: true,
            holder: 7,
            weapon: 9,
            aimed: false,
            material: KNIFE_MATERIAL,
        }]
    );
    // 4.2 step 1: the magazine holds two rounds after the strike.
    assert_eq!((run.rounds, w.magazine.len()), (2, 2));
    // The end motion's report requests idle; idle clears busy.
    run.at(&mut w, 318 + 668);
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
    run.update(&mut w);
    assert_eq!((w.state, played(&w)), (IDLE, ("idle", true)));
    assert!(!w.busy);
    assert!(bullets(&w.take_fire_effects()).is_empty());
}

/// 2, 3.3: `wpn_zoom` attacks with the second attack, busy or not; during
/// the first attack's start motion it makes the strike the second's.
#[test]
fn the_second_attack_takes_over_a_starting_first() {
    let mut w = knife();
    let mut run = Run::new();
    run.difficulty = Some(3);
    run.action(&mut w, WeaponAction::FirePress);
    run.update(&mut w);
    assert!(run.action(&mut w, WeaponAction::ZoomPress));
    assert!(w.strike.second_attack);
    run.update(&mut w);
    // The entry sets the values but plays nothing.
    assert_eq!(
        (w.state, played(&w)),
        (SECOND_FIRE, ("shoot1_start", false))
    );
    assert_eq!((w.strike.hit_type, w.strike.power), (9, 3.0));
    assert!(run.action(&mut w, WeaponAction::ZoomRelease));
    assert!(!w.strike.second_attack);
    w.take_fire_effects();
    run.at(&mut w, 318);
    assert_eq!(played(&w), ("shoot2_end", true));
    let effects = w.take_fire_effects();
    let b = bullets(&effects);
    assert_eq!((b.len(), b[0].hit_type, b[0].power), (1, 9, 3.0));
}

/// 3.3: the second attack from idle: 500 ms, then its end motion.
#[test]
fn the_second_attack_from_idle() {
    let mut w = knife();
    let mut run = Run::new();
    run.action(&mut w, WeaponAction::ZoomPress);
    run.update(&mut w);
    assert_eq!(played(&w), ("shoot2_start", false));
    assert_eq!(w.report_due(), Some(500));
    run.at(&mut w, 501);
    assert_eq!(played(&w), ("shoot2_end", true));
    assert_eq!(bullets(&w.take_fire_effects())[0].hit_type, 9);
    assert_eq!(w.report_due(), Some(501 + 484));
}

/// 2: the release clears the trigger and tells the holder; reload, the
/// fire modes and the zoom steps are not taken.
#[test]
fn the_knife_takes_only_its_actions() {
    let mut w = knife();
    let mut run = Run::new();
    run.action(&mut w, WeaponAction::FirePress);
    assert!(run.action(&mut w, WeaponAction::FireRelease));
    assert!(!w.trigger.held);
    assert!(w.take_fire_effects().contains(&FireEffect::FiringStopped));
    for a in [
        WeaponAction::Reload,
        WeaponAction::FiremodePrev,
        WeaponAction::FiremodeNext,
        WeaponAction::ZoomInc,
        WeaponAction::ZoomDec,
    ] {
        assert!(!run.action(&mut w, a), "{a:?}");
    }
    assert!(run.action(&mut w, WeaponAction::NextPress));
}

/// 3.3: put away during the start motion, the hiding entry stops the
/// attack and its motion replaces the attack's: no strike follows.
#[test]
fn putting_the_knife_away_stops_the_attack() {
    let mut w = knife();
    let mut run = Run::new();
    run.action(&mut w, WeaponAction::FirePress);
    run.update(&mut w);
    w.take_fire_effects();
    w.put_away();
    run.at(&mut w, 100);
    assert_eq!((w.state, played(&w)), (HIDING, ("hide", true)));
    let effects = w.take_fire_effects();
    assert!(effects.contains(&FireEffect::FiringStopped));
    assert!(!w.trigger.held);
    run.at(&mut w, 2000);
    run.update(&mut w);
    assert_eq!(w.state, HIDDEN);
    assert!(!w.busy);
    assert!(bullets(&w.take_fire_effects()).is_empty());
}

/// 3.3: the start motion's end report before the hiding entry: the end
/// handler finds the hand state 6 and strikes with the second end list.
#[test]
fn a_report_before_the_hiding_entry_still_strikes() {
    let mut w = knife();
    let mut run = Run::new();
    run.action(&mut w, WeaponAction::FirePress);
    run.update(&mut w);
    w.take_fire_effects();
    // The hand state becomes 6 at once; the hiding request is still on its
    // way back when the report is handled.
    w.state = HIDDEN;
    run.now = 400;
    run.with(|h| w.end(FIRE, h));
    assert_eq!(played(&w), ("shoot2_end", true));
    assert_eq!(bullets(&w.take_fire_effects()).len(), 1);
}

/// 3.2: without the swing mark, the end of an attack state requests idle.
#[test]
fn an_attack_end_without_the_swing_mark_requests_idle() {
    let mut w = knife();
    let mut run = Run::new();
    w.state = FIRE;
    run.with(|h| w.end(FIRE, h));
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
    // Reload, hidden, misfire and empty: nothing.
    for s in [RELOAD, HIDDEN, MISFIRE, EMPTY] {
        run.with(|h| w.end(s, h));
    }
    assert_eq!(w.requested().count(), 1);
}
