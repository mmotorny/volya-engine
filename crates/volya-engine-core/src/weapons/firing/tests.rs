// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-firing.md on synthetic weapons and configurations.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::weapons::{Cycle, WeaponMotions};
use volya_engine_formats::ltx;

/// A cycle of `keys` keys at stored speed 1 that stops at end (`keys` 0:
/// loops).
fn cycle(name: &str, keys: u32) -> Cycle {
    Cycle {
        name: name.to_owned(),
        stop_at_end: keys > 0,
        speed: 655,
        keys,
    }
}

/// Lists of one cycle each: idle loops, the rest 5 keys (167 ms).
fn motions(keys: &[ListKey]) -> Arc<WeaponMotions> {
    let lists = (keys.iter())
        .map(|&key| {
            let name = format!("{}{}", key.0, if key.1 { "_r" } else { "" });
            let keys = if key.0.starts_with("anim_idle") || key.0 == "anim_empty" {
                0
            } else {
                5
            };
            (key, vec![cycle(&name, keys)])
        })
        .collect::<BTreeMap<_, _>>();
    Arc::new(WeaponMotions::new(lists))
}

const AMMO: &str = "[bullet_manager]\nair_resistance_k = 0.4\n\
    [ammo_a]\nk_dist = 1\nk_disp = 1\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 1\nimpair = 1\nwm_size = 0.05\ntracer = on\nbox_size = 30\n\
    [ammo_b]\nk_dist = 0.5\nk_disp = 2\nk_hit = 2\nk_impulse = 3\nk_pierce = 0.7\nk_ap = 0.1\n\
    tracer_color_ID = 4\nk_air_resistance = 0.2\nbuck_shot = 3\nimpair = 1\nwm_size = 0.1\n\
    tracer = off\nexplosive = on\nbox_size = 10\n";

/// A weapon section of class `class` with `rpm` and `extra` lines.
fn section(class: &str, rpm: u32, extra: &str) -> String {
    format!(
        "[w]\nclass = {class}\nrpm = {rpm}\nammo_class = ammo_a, ammo_b\n\
         hit_power = 0.30, 0.34, 0.37, 0.40\nhit_impulse = 50\nfire_distance = 1000\n\
         bullet_speed = 400\nuse_aim_bullet = true\ntime_to_aim = 1.0\n\
         fire_dispersion_base = 0.5\n{extra}\n{AMMO}"
    )
}

fn config(class: &str, rpm: u32, extra: &str) -> FireConfig {
    let system = ltx::parse(section(class, rpm, extra).as_bytes()).unwrap();
    FireConfig::read(&system, "w").unwrap().unwrap()
}

/// A weapon of `kind` and class `class`, idle, with its lists and keys.
fn weapon(kind: WeaponKind, class: &str, rpm: u32, extra: &str) -> Weapon {
    let mut w = Weapon::new(kind, IDLE);
    w.motions = Some(motions(&[
        ("anim_idle", false),
        ("anim_shoot", false),
        ("anim_shot_last", false),
        ("anim_empty", false),
        ("anim_shoot_1", false),
        ("anim_reload", false),
    ]));
    w.set_fire(Arc::new(config(class, rpm, extra)));
    w
}

fn ak74() -> Weapon {
    weapon(
        WeaponKind::LauncherCapableRifle,
        "WP_AK74",
        600,
        "fire_modes = 1, -1",
    )
}

/// A holder at `now` ms with `rounds`, `dt` 1/60 s.
struct Run {
    now: u32,
    rounds: u16,
    frame: FireFrame,
    ammo_type: u8,
    silencer: bool,
    boxes: Vec<crate::weapons::AmmoBox>,
}

impl Run {
    fn new(rounds: u16) -> Self {
        Self {
            now: 10_000,
            rounds,
            frame: FireFrame {
                dt: 1.0 / 60.0,
                ..FireFrame::default()
            },
            ammo_type: 0,
            silencer: false,
            boxes: Vec::new(),
        }
    }

    fn with(&mut self, f: impl FnOnce(&mut Holder<'_>)) {
        let mut draw = || 0;
        let mut h = Holder {
            now: self.now,
            sprint: false,
            in_vehicle: false,
            rounds: self.rounds,
            draw: &mut draw,
            rand: &mut || 0,
            condition: 1.0,
            frame: self.frame,
            ammo_type: self.ammo_type,
            silencer: self.silencer,
            weapon: 7,
            boxes: &mut self.boxes,
            addons: 0,
        };
        f(&mut h);
        self.rounds = h.rounds;
    }

    fn act(&mut self, w: &mut Weapon, action: WeaponAction) {
        self.with(|h| {
            w.action(action, h);
        });
    }

    /// One frame: the clock advances by `dt`, then the client update.
    fn frame(&mut self, w: &mut Weapon) {
        self.now += (self.frame.dt * 1000.0).round() as u32;
        self.with(|h| w.update(h));
    }
}

fn bullets(effects: &[FireEffect]) -> Vec<&Bullet> {
    (effects.iter())
        .filter_map(|e| match e {
            FireEffect::Bullet(b) => Some(b),
            _ => None,
        })
        .collect()
}

fn shots(effects: &[FireEffect]) -> usize {
    effects
        .iter()
        .filter(|e| matches!(e, FireEffect::Shot(_)))
        .count()
}

#[test]
fn class_ids_fire_in_three_ways() {
    use FiringKind::*;
    let cases = [
        ("WP_LR300", Some((AutomaticCapable, None))),
        ("WP_GROZA", Some((AutomaticCapable, None))),
        ("WP_WALTH", Some((Pistol, None))),
        ("WP_BM16", Some((SingleShot, None))),
        ("WP_SVD", Some((SingleShot, Some(Addition::Svd)))),
        ("WP_RPG7", Some((SingleShot, Some(Addition::Rpg7)))),
        ("WP_RG6", Some((SingleShot, Some(Addition::Rg6)))),
        ("WP_KNIFE", None),
    ];
    for (class, kind) in cases {
        assert_eq!(FiringKind::of(class), kind, "{class}");
    }
}

#[test]
fn the_configuration_reads_the_firing_keys() {
    let c = config(
        "WP_AK74",
        600,
        "fire_modes = 1, 2, -1\ndispersion_start = 2",
    );
    assert!((c.period - 0.1).abs() < 1e-6);
    assert_eq!(c.fire_modes, [1, 2, -1]);
    assert_eq!((c.preferred_fire_mode, c.dispersion_start), (-1, 2));
    // By difficulty novice … master: v4, v3, v2, v1.
    assert_eq!(c.hit_power, [0.40, 0.37, 0.34, 0.30]);
    assert_eq!(
        (c.time_to_aim, c.tracers, c.tracers_color),
        (1.0, true, 255)
    );
    let [a, b] = &c.rounds[..] else { panic!() };
    assert_eq!((a.k_ap, a.tracer_color, a.air_resistance), (0.0, 0, 0.4));
    assert_eq!((b.k_ap, b.tracer_color, b.air_resistance), (0.1, 4, 0.2));
    assert_eq!((b.buck_shot, b.tracer, b.explosive), (3, false, true));
    // One value fills all four; fire modes only for the automatic kind.
    assert_eq!(hit_power("0.5"), [0.5; 4]);
    let pm = config("WP_PM", 260, "fire_modes = 1, -1");
    assert!(pm.fire_modes.is_empty());
    // A missing key the spec gives no default for is an error.
    let system = ltx::parse(b"[w]\nclass = WP_PM\nammo_class = a\n").unwrap();
    assert!(FireConfig::read(&system, "w").is_err());
    let knife = ltx::parse(b"[k]\nclass = WP_KNIFE\n").unwrap();
    assert_eq!(FireConfig::read(&knife, "k").unwrap(), None);
}

/// Section 8's example: the AK-74 on automatic fires a shot every 0.1 s
/// while the trigger is held; the release ends the fire state.
#[test]
fn an_automatic_weapon_fires_while_the_trigger_is_held() {
    let mut w = ak74();
    assert_eq!(
        (w.trigger.queue, w.fire_mode_label()),
        (-1, Some(" (A)".into()))
    );
    let mut run = Run::new(30);
    run.act(&mut w, WeaponAction::FirePress);
    assert!(w.trigger.held);
    assert_eq!(w.next, FIRE);
    // The event comes back: the fire entry owes a shot; the first shot.
    run.frame(&mut w);
    assert_eq!((w.state, w.trigger.counter, run.rounds), (FIRE, 1, 29));
    let effects = w.take_fire_effects();
    assert_eq!(
        effects[..2],
        [FireEffect::Sound("snd_shoot"), FireEffect::Shot(None)]
    );
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_shoot");
    let b = bullets(&effects);
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].power, b[0].speed, b[0].hit_type), (0.30, 400.0, 8));
    assert_eq!((b[0].impulse, b[0].distance), (50.0, 1000.0));
    assert_eq!((b[0].weapon, b[0].aimed, b[0].tracer), (7, true, true));
    // About one shot every 0.1 s: six or seven frames.
    let mut fired = 1;
    for _ in 0..60 {
        run.frame(&mut w);
        fired += shots(&w.take_fire_effects());
    }
    assert!((10..=11).contains(&fired), "{fired}");
    assert_eq!(run.rounds, 30 - fired as u16);
    // Release: firing stops; the next update with τ ≤ 0 ends the fire
    // state, and the idle entry clears busy.
    run.act(&mut w, WeaponAction::FireRelease);
    assert!(!w.trigger.held);
    assert!(w.take_fire_effects().contains(&FireEffect::FiringStopped));
    for _ in 0..7 {
        run.frame(&mut w);
    }
    assert_eq!(shots(&w.take_fire_effects()), 0);
    assert_eq!((w.state, w.busy), (IDLE, false));
}

#[test]
fn a_burst_stops_at_its_queue() {
    let mut w = ak74();
    let mut run = Run::new(30);
    run.act(&mut w, WeaponAction::FiremodeNext);
    assert_eq!((w.trigger.queue, w.fire_mode()), (1, 1));
    assert_eq!(w.fire_mode_label(), Some(" (1)".into()));
    run.act(&mut w, WeaponAction::FirePress);
    for _ in 0..30 {
        run.frame(&mut w);
    }
    // One shot; the queue complete, the fire state ends with the trigger
    // still held.
    assert_eq!(run.rounds, 29);
    assert!(w.trigger.queue_done);
    assert_eq!(w.state, IDLE);
    // Cycling back: next and prev wrap.
    run.act(&mut w, WeaponAction::FiremodePrev);
    assert_eq!(w.trigger.queue, -1);
    run.act(&mut w, WeaponAction::FiremodePrev);
    assert_eq!(w.trigger.queue, 1);
}

#[test]
fn fire_modes_change_only_in_idle_and_not_busy() {
    let mut w = ak74();
    let mut run = Run::new(30);
    w.busy = true;
    run.act(&mut w, WeaponAction::FiremodeNext);
    assert_eq!(w.trigger.queue, -1);
    w.busy = false;
    w.state = RELOAD;
    w.next = RELOAD;
    run.act(&mut w, WeaponAction::FiremodeNext);
    assert_eq!(w.trigger.queue, -1);
    // A pistol has none.
    let mut pm = weapon(WeaponKind::Pistol, "WP_PM", 260, "");
    run.act(&mut pm, WeaponAction::FiremodeNext);
    assert_eq!(
        (pm.trigger.queue, pm.fire_mode(), pm.fire_mode_label()),
        (-1, 1, None)
    );
}

/// Section 8: each press of a pistol fires one shot; a press during the
/// period pulls again and its shot comes once τ reaches 0; the shot that
/// empties the magazine plays `shoot_last` and opens the slide.
#[test]
fn a_pistol_fires_once_per_pull() {
    let mut w = weapon(WeaponKind::Pistol, "WP_PM", 260, "");
    let mut run = Run::new(3);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(run.rounds, 2);
    assert!(!w.trigger.held);
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_shoot");
    assert!(!w.played.as_ref().unwrap().mixing);
    assert!(!w.slide_open);
    // Holding fires no more.
    for _ in 0..30 {
        run.frame(&mut w);
    }
    assert_eq!((run.rounds, w.state), (2, IDLE));
    // A pull in the fire state, before the period has passed: its shot
    // comes once τ reaches 0 (T ≈ 0.231 s, 14 frames).
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(run.rounds, 1);
    run.frame(&mut w);
    run.act(&mut w, WeaponAction::FirePress);
    let mut frames = 0;
    while run.rounds == 1 && frames < 30 {
        run.frame(&mut w);
        frames += 1;
    }
    assert_eq!((run.rounds, frames), (0, 13));
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_shot_last");
    assert!(w.slide_open);
    // Once idle, it idles open; a pull clicks.
    for _ in 0..30 {
        run.frame(&mut w);
    }
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_empty");
    w.take_fire_effects();
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.take_fire_effects(), [FireEffect::Sound("snd_empty")]);
}

#[test]
fn a_release_of_a_single_shot_weapon_waits_for_the_timer() {
    let mut w = weapon(WeaponKind::Magazine, "WP_SVD", 120, "");
    let mut run = Run::new(10);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    // The SVD is busy from its fire entry.
    assert!(w.busy);
    assert_eq!(run.rounds, 9);
    w.take_fire_effects();
    // τ > 0: the release does nothing at all.
    run.act(&mut w, WeaponAction::FireRelease);
    assert!(w.busy);
    assert!(w.take_fire_effects().is_empty());
    // Refused while busy.
    run.act(&mut w, WeaponAction::FirePress);
    assert!(!w.trigger.held);
    // Once τ ≤ 0 the release clears busy.
    w.trigger.timer = 0.0;
    run.act(&mut w, WeaponAction::FireRelease);
    assert!(!w.busy);
    assert_eq!(w.take_fire_effects(), [FireEffect::FiringStopped]);
}

#[test]
fn the_svd_shot_motions_end_clears_busy() {
    let mut w = weapon(WeaponKind::Magazine, "WP_SVD", 60, "");
    let mut run = Run::new(10);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert!(w.busy);
    // `anim_shoot` is 167 ms: its end report clears busy while the period
    // (1 s) still runs.
    for _ in 0..12 {
        run.frame(&mut w);
    }
    assert_eq!((w.state, w.busy), (FIRE, false));
}

#[test]
fn an_empty_magazine_clicks_in_idle_and_asks_for_empty_otherwise() {
    let mut w = ak74();
    let mut run = Run::new(0);
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.take_fire_effects(), [FireEffect::Sound("snd_empty")]);
    assert!(!w.trigger.held);
    assert_eq!(w.next, IDLE);
    // In reload: nothing.
    w.state = RELOAD;
    w.next = RELOAD;
    run.act(&mut w, WeaponAction::FirePress);
    assert!(w.take_fire_effects().is_empty());
    assert_eq!(w.requested().count(), 0);
    // Showing: empty requested, once.
    w.state = SHOWING;
    w.next = SHOWING;
    run.act(&mut w, WeaponAction::FirePress);
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.requested().collect::<Vec<_>>(), [EMPTY]);
    // The empty entry: zoomed out; with no box to reload from, idle
    // requested and the empty click (weapon-reloading.md 3.3).
    w.zoomed = true;
    run.frame(&mut w);
    assert_eq!(w.state, EMPTY);
    assert!(!w.zoomed);
    assert_eq!(w.take_fire_effects(), [FireEffect::Sound("snd_empty")]);
    run.frame(&mut w);
    assert_eq!(w.state, IDLE);
}

/// 3.3: the shot that empties the magazine; the fire state's next update
/// requests empty, then idle, which come back in that order.
#[test]
fn the_last_shot_leaves_through_empty() {
    let mut w = ak74();
    let mut run = Run::new(1);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(run.rounds, 0);
    for _ in 0..10 {
        run.frame(&mut w);
        if w.requested().count() > 0 {
            break;
        }
    }
    assert_eq!(w.requested().collect::<Vec<_>>(), [EMPTY, IDLE]);
    assert!(w.busy);
    run.frame(&mut w);
    assert_eq!((w.state, w.busy), (IDLE, false));
}

#[test]
fn a_pull_is_refused_while_busy_or_in_some_states() {
    let mut w = ak74();
    let mut run = Run::new(30);
    w.busy = true;
    run.act(&mut w, WeaponAction::FirePress);
    assert!(!w.trigger.held);
    w.busy = false;
    for state in [RELOAD, SHOWING, HIDING, MISFIRE] {
        w.state = state;
        run.act(&mut w, WeaponAction::FirePress);
        assert!(!w.trigger.held, "{state}");
    }
    // An automatic weapon's held trigger: a pull does nothing more.
    w.state = IDLE;
    run.act(&mut w, WeaponAction::FirePress);
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!(w.requested().count(), 1);
}

#[test]
fn the_timer_counts_down_in_idle_floored_at_zero() {
    let mut w = ak74();
    let mut run = Run::new(30);
    w.trigger.timer = 0.02;
    run.frame(&mut w);
    assert!((w.trigger.timer - (0.02 - 1.0 / 60.0)).abs() < 1e-6);
    run.frame(&mut w);
    assert_eq!(w.trigger.timer, 0.0);
    // Not while a request is pending.
    w.trigger.timer = 0.02;
    w.request(IDLE);
    w.next = SHOWING;
    run.frame(&mut w);
    assert_eq!(w.trigger.timer, 0.02);
}

#[test]
fn several_shots_fall_in_one_frame_when_the_period_is_short() {
    // rpm 6000: T = 0.01 s, below the frame time.
    let mut w = weapon(WeaponKind::Magazine, "WP_LR300", 6000, "fire_modes = -1");
    let mut run = Run::new(30);
    run.act(&mut w, WeaponAction::FirePress);
    let per_frame: Vec<usize> = (0..4)
        .map(|_| {
            run.frame(&mut w);
            shots(&w.take_fire_effects())
        })
        .collect();
    // τ after each frame's shots: 0.01, 0.0033, then from −0.0133 two.
    assert_eq!(per_frame[..3], [1, 1, 2]);
}

#[test]
fn dispersion_start_keeps_the_bursts_first_direction() {
    let mut w = weapon(
        WeaponKind::Magazine,
        "WP_LR300",
        60000,
        "fire_modes = -1\ndispersion_start = 2",
    );
    let mut run = Run::new(30);
    run.frame.direction = [0.0, 0.0, 2.0];
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    run.frame.direction = [1.0, 0.0, 0.0];
    run.frame.origin = [5.0, 0.0, 0.0];
    run.frame(&mut w);
    let effects = w.take_fire_effects();
    let b = bullets(&effects);
    // Shots 1 and 2 along the first, shot 3 on along this frame's.
    assert!(b.len() > 3);
    assert_eq!(
        (b[0].direction, b[1].direction),
        ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0])
    );
    assert_eq!((b[1].origin, b[2].origin), ([0.0; 3], [5.0, 0.0, 0.0]));
    assert_eq!(b[2].direction, [1.0, 0.0, 0.0]);
}

#[test]
fn a_round_of_buckshot_makes_its_bullets_and_spends_one_round() {
    let mut w = weapon(
        WeaponKind::DoubleBarrel,
        "WP_BM16",
        500,
        "tracers_color_ID = 9",
    );
    let mut run = Run::new(2);
    run.ammo_type = 1;
    run.frame.difficulty = Some(0);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(run.rounds, 1);
    let effects = w.take_fire_effects();
    let b = bullets(&effects);
    assert_eq!(b.len(), 3);
    // k_hit 2 × 0.40 at gd_novice; k_impulse 3 × 50; k_dist 0.5 × 1000.
    assert_eq!(
        (b[0].power, b[0].impulse, b[0].distance),
        (0.8, 150.0, 500.0)
    );
    assert_eq!(
        (b[0].k_pierce, b[0].k_ap, b[0].air_resistance),
        (0.7, 0.1, 0.2)
    );
    assert_eq!(
        (b[0].tracer, b[0].tracer_color, b[0].explosive),
        (false, 9, true)
    );
    // The first bullet is aimed; the rest come within `time_to_aim`.
    assert_eq!([b[0].aimed, b[1].aimed, b[2].aimed], [true, false, false]);
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_shoot");
    // The second barrel: one round left plays `anim_shoot_1`.
    for _ in 0..30 {
        run.frame(&mut w);
    }
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(run.rounds, 0);
    assert_eq!(w.played.as_ref().unwrap().motion, "anim_shoot_1");
}

#[test]
fn the_silencer_case_starts_the_silenced_shot() {
    let mut w = ak74();
    let mut run = Run::new(30);
    run.silencer = true;
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    assert_eq!(
        w.take_fire_effects()[0],
        FireEffect::Sound("snd_silncer_shot")
    );
}

#[test]
fn hiding_and_leaving_the_holder_stop_firing() {
    let mut w = ak74();
    let mut run = Run::new(30);
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    w.take_fire_effects();
    w.put_away();
    run.frame(&mut w);
    assert_eq!(w.state, HIDING);
    assert!(!w.trigger.held);
    assert!(w.take_fire_effects().contains(&FireEffect::FiringStopped));
    w.trigger.held = true;
    w.leave_holder();
    assert!(!w.trigger.held);
    // weapon-states.md 2: the holder is told (4.5), then firing stops.
    assert_eq!(
        w.take_fire_effects(),
        [FireEffect::Hidden, FireEffect::FiringStopped]
    );
}

/// weapon-recoil.md 3: each shot hands on its kick, *a* = *n* ×
/// `cam_dispersion_inc` + `cam_dispersion` with the counter counting the
/// shot, and whether the fire mode is 1.
#[test]
fn a_shot_hands_on_its_kick() {
    use crate::weapons::recoil::{Kick, RecoilKeys};
    let text = "[w]\nclass = WP_AK74\ncam_max_angle = 10\ncam_relax_speed = 5\n\
        cam_max_angle_horz = 20\ncam_step_angle_horz = 1.1\ncam_dispersion = 0.15\n\
        cam_dispersion_inc = 0.3\n";
    let recoil = RecoilKeys::read(&ltx::parse(text.as_bytes()).unwrap(), "w").unwrap();
    let k = recoil.kick.unwrap();
    let mut w = ak74();
    w.recoil = Some(Arc::new(recoil.clone()));
    let mut run = Run::new(30);
    run.act(&mut w, WeaponAction::FirePress);
    for _ in 0..14 {
        run.frame(&mut w);
    }
    let kicks: Vec<Kick> = (w.take_fire_effects().into_iter())
        .filter_map(|e| match e {
            FireEffect::Shot(k) => k,
            _ => None,
        })
        .collect();
    assert!(kicks.len() >= 2);
    for (i, kick) in kicks.iter().enumerate() {
        let n = i as f32 + 1.0;
        assert_eq!(kick.angle, n * k.dispersion_inc + k.dispersion);
        // Automatic: the queue −1, the last of `fire_modes`.
        assert!(!kick.single);
        assert_eq!(kick.values, recoil.values());
    }
}

#[test]
fn the_binoculars_do_not_fire_here() {
    // The knife attacks instead (knife.md 2).
    let mut run = Run::new(30);
    let mut binoc = weapon(WeaponKind::Binoculars, "WP_BINOC", 1, "");
    run.act(&mut binoc, WeaponAction::FirePress);
    assert_eq!(binoc.requested().count(), 0);
    // Without its keys loaded a weapon does not fire.
    let mut bare = Weapon::new(WeaponKind::Magazine, IDLE);
    run.act(&mut bare, WeaponAction::FirePress);
    assert_eq!(bare.requested().count(), 0);
}

/// 6.2: a holder that is not the player (a stalker) gets the first power
/// value whatever the difficulty, and no bullet of its is aimed.
#[test]
fn another_holders_bullets_take_the_first_power_and_are_not_aimed() {
    let mut w = weapon(WeaponKind::DoubleBarrel, "WP_BM16", 500, "");
    let mut run = Run::new(2);
    run.ammo_type = 1;
    run.frame.difficulty = Some(0);
    run.frame.player = false;
    run.frame.holder = 30;
    run.act(&mut w, WeaponAction::FirePress);
    run.frame(&mut w);
    let effects = w.take_fire_effects();
    let b = bullets(&effects);
    assert_eq!(b.len(), 3);
    // k_hit 2 × 0.30, `hit_power`'s first value.
    assert_eq!(b[0].power, 0.6);
    assert!(b.iter().all(|b| !b.aimed && b.holder == 30));
}

/// 5.2: a holder that is not the player sets the queue −1 as it takes a
/// weapon with fire modes, and loading its keys later keeps the queue its
/// holder set.
#[test]
fn another_holder_takes_a_weapon_with_queue_minus_one() {
    let mut w = ak74();
    w.trigger.queue = 1;
    w.taken_by_other();
    assert_eq!(w.trigger.queue, -1);
    let mut fresh = Weapon::new(WeaponKind::LauncherCapableRifle, IDLE);
    fresh.trigger.queue = 3;
    fresh.set_fire_keys(Arc::new(config("WP_AK74", 600, "fire_modes = 1, -1")));
    assert_eq!((fresh.trigger.queue, fresh.trigger.mode_index), (3, 1));
}
