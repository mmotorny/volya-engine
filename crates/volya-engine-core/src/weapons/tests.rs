// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-states.md on synthetic weapons and models.

use super::*;
use crate::character::inventory::{InventoryConfig, ItemConfig};
use volya_engine_formats::ltx;
use volya_engine_formats::skeletal_motions::{MotionDefinition, MotionParams};

/// Stored speed 1: *q* = 655 (3.2's example).
const SPEED_1: u16 = 655;

fn cycle(name: &str, stop_at_end: bool, keys: u32) -> Cycle {
    Cycle {
        name: name.to_owned(),
        stop_at_end,
        speed: SPEED_1,
        keys,
    }
}

/// A model with `cycles` (name, stop at end, keys) in one motion set.
fn model(cycles: &[(&str, bool, u32)]) -> ModelCycles {
    ModelCycles::new(vec![
        (cycles.iter()).map(|&(n, s, k)| cycle(n, s, k)).collect(),
    ])
}

/// Synthetic cycles: name, stop at end, keys.
type Cycles<'a> = &'a [(&'a str, bool, u32)];

/// One list per key, `cycles` each.
fn lists(entries: &[(ListKey, Cycles<'_>)]) -> Arc<WeaponMotions> {
    let lists = (entries.iter())
        .map(|(key, cycles)| {
            let list = cycles.iter().map(|&(n, s, k)| cycle(n, s, k)).collect();
            (*key, list)
        })
        .collect();
    Arc::new(WeaponMotions::new(lists))
}

/// The binoculars' lists (section 7): `idle` for idle, aiming, reload and
/// shoot, `draw` and `holster` 21 keys (700 ms).
fn binoculars() -> Weapon {
    let idle: &[_] = &[("idle", false, 30)];
    let mut w = Weapon::new(WeaponKind::Binoculars, IDLE);
    w.motions = Some(lists(&[
        (("anim_idle", false), idle),
        (("anim_idle_aim", false), idle),
        (("anim_reload", false), idle),
        (("anim_shoot", false), idle),
        (("anim_draw", false), &[("draw", true, 21)]),
        (("anim_holster", false), &[("holster", true, 21)]),
    ]));
    w
}

/// The PM's lists (5.2): `draw`, `draw_empty` 36 keys (1201 ms), `close`
/// 26 keys (867 ms), `holster` 10 keys (334 ms).
fn pm() -> Weapon {
    let mut w = Weapon::new(WeaponKind::Pistol, IDLE);
    w.motions = Some(lists(&[
        (("anim_idle", false), &[("idle", false, 30)]),
        (("anim_idle_sprint", false), &[("idle_sprint", false, 30)]),
        (("anim_idle", true), &[("idle_r", false, 30)]),
        (("anim_empty", false), &[("empty", false, 30)]),
        (("anim_empty", true), &[("empty_r", false, 30)]),
        (("anim_draw", false), &[("draw", true, 36)]),
        (("anim_draw", true), &[("draw_r", true, 36)]),
        (("anim_draw_empty", false), &[("draw_empty", true, 36)]),
        (("anim_holster", false), &[("holster", true, 10)]),
        (("anim_close", false), &[("close", true, 26)]),
        (("anim_reload", false), &[("reload", true, 60)]),
        (("anim_reload_empty", false), &[("reload_empty", true, 60)]),
    ]));
    w
}

/// A holder at `now` drawing `draws` in turn (then 0).
struct Run {
    now: u32,
    sprint: bool,
    in_vehicle: bool,
    rounds: u16,
    addons: u8,
    draws: Vec<u32>,
}

impl Run {
    fn at(now: u32) -> Self {
        Self {
            now,
            sprint: false,
            in_vehicle: false,
            rounds: 30,
            addons: 0,
            draws: Vec::new(),
        }
    }

    fn with(&mut self, f: impl FnOnce(&mut Holder<'_>)) {
        let mut draws = std::mem::take(&mut self.draws).into_iter();
        let mut draw = || draws.next().unwrap_or(0);
        f(&mut Holder {
            now: self.now,
            sprint: self.sprint,
            in_vehicle: self.in_vehicle,
            rounds: self.rounds,
            draw: &mut draw,
            rand: &mut || 0,
            condition: 1.0,
            frame: FireFrame::default(),
            ammo_type: 0,
            silencer: false,
            weapon: 0,
            boxes: &mut [],
            addons: self.addons,
        });
        self.draws = draws.collect();
    }

    fn update(&mut self, w: &mut Weapon) {
        self.with(|h| w.update(h));
    }
}

fn played(w: &Weapon) -> (&str, bool) {
    let p = w.played.as_ref().unwrap();
    (p.motion.as_str(), p.mixing)
}

#[test]
fn class_ids_behave_as_eight_kinds() {
    use WeaponKind::*;
    let cases = [
        ("WP_LR300", Magazine),
        ("WP_VINT", Magazine),
        ("WP_BINOC", Binoculars),
        ("WP_RPG7", Rpg7),
        ("WP_USP45", Pistol),
        ("WP_WALTH", Pistol),
        ("WP_GROZA", LauncherCapableRifle),
        ("WP_BM16", DoubleBarrel),
        ("WP_RG6", Shotgun),
        ("WP_KNIFE", Knife),
    ];
    for (class, kind) in cases {
        assert_eq!(WeaponKind::of(class), Some(kind), "{class}");
    }
    assert_eq!(WeaponKind::of("G_F1"), None);
    assert_eq!(WeaponKind::of("W_AK74"), None);
}

/// 3.2's delays: `wpn_pm_hud`'s `draw` 36 keys at stored speed 1 is 1201
/// ms, the binoculars' 21 keys 700 ms; a looping motion 0.
#[test]
fn a_motion_stopping_at_end_times_its_state() {
    assert_eq!(cycle("draw", true, 36).delay(), 1201);
    assert_eq!(cycle("draw", true, 21).delay(), 700);
    assert_eq!(cycle("close", true, 26).delay(), 867);
    assert_eq!(cycle("holster", true, 10).delay(), 334);
    assert_eq!(cycle("idle", false, 36).delay(), 0);
    // Stored speed 0.5: twice as long.
    let half = Cycle {
        speed: quantize(0.5),
        ..cycle("draw", true, 21)
    };
    assert_eq!(half.delay(), 1403, "q = 327");
}

/// 3.1: the value, then the value with 0 … 7 appended, those the model
/// has, the last motion set first; fx motions are no cycles.
#[test]
fn motion_lists_take_the_numbered_cycles() {
    let definition = |name: &str, flags: u16| MotionDefinition {
        name: name.to_owned(),
        flags,
        bone_or_partition: 0xFFFF,
        motion_index: 0,
        speed: 1.0,
        power: 1.0,
        accrue: 2.0,
        falloff: 2.0,
    };
    let set = |defs: Vec<MotionDefinition>, keys: Vec<u32>| MotionSet {
        params: MotionParams {
            version: 3,
            partitions: Vec::new(),
            definitions: defs,
        },
        key_counts: keys,
    };
    let first = set(
        vec![
            definition("reload", 2),
            definition("reload1", 0),
            definition("reload3", 0),
            definition("reload9", 0),
        ],
        vec![30, 31, 33, 39],
    );
    let second = set(
        vec![definition("reload", 0), definition("reload2", 1)],
        vec![40, 42],
    );
    let cycles = ModelCycles::of_sets(&[first, second]);
    let names: Vec<_> = cycles
        .list("reload")
        .into_iter()
        .map(|c| (c.name, c.keys))
        .collect();
    assert_eq!(
        names,
        [
            ("reload".to_owned(), 40),
            ("reload1".to_owned(), 31),
            ("reload3".to_owned(), 33)
        ],
        "the last set's reload, no fx reload2, no reload9"
    );
    assert!(cycles.cycle("reload").is_some_and(|c| !c.stop_at_end));
    assert_eq!(cycles.cycle("reload1").unwrap().speed, SPEED_1);
    assert!(cycles.list("RELOAD").is_empty(), "names compared exactly");
}

fn system(extra: &str) -> Config {
    let text = format!(
        "[wpn_ak74u]\nclass = WP_AK74\nhud = wpn_ak74u_hud\nzoom_enabled = true\n\
         [wpn_ak74u_hud]\nvisual = weapons\\ak74u\nanim_idle = idle\nanim_reload = reload\n\
         anim_draw = draw\nanim_holster = holster\nanim_shoot = shoot\nanim_idle_sprint = idle_sprint\n\
         anim_idle_aim = idle_aim\n\
         [wpn_svd]\nclass = WP_SVD\nhud = wpn_svd_hud\n\
         [wpn_svd_hud]\nvisual = weapons\\svd\nanim_idle = idle\nanim_reload = reload\n\
         anim_draw = draw\nanim_holster = holster\nanim_shoot = shoot\nanim_idle_aim = missing\n\
         [wpn_pm]\nclass = WP_PM\nhud = wpn_pm_hud\nzoom_enabled = true\n\
         [wpn_pm_hud]\nvisual = weapons\\pm\nanim_idle = idle\nanim_reload = reload\n\
         anim_draw = draw\nanim_holster = holster\nanim_shoot = shoot\nanim_idle_aim = idle\n\
         anim_empty = idle\nanim_shot_last = shoot\nanim_close = close\nanim_draw_empty = draw\n\
         anim_reload_empty = reload\n\
         [wpn_knife]\nclass = WP_KNIFE\nhud = wpn_knife_hud\n\
         [wpn_knife_hud]\nvisual = weapons\\knife\nanim_idle = idle\nanim_hide = hide\nanim_draw = draw\n\
         anim_shoot1_start = s1\nanim_shoot2_start = s2\nanim_shoot1_end = e1\nanim_shoot2_end = e2\n\
         anim_idle_sprint = missing\n{extra}"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

/// 3.1's lists by kind, from the hud section and the model.
#[test]
fn kinds_build_their_lists() {
    let common = [
        ("idle", false, 30),
        ("reload", true, 60),
        ("draw", true, 40),
        ("holster", true, 11),
        ("shoot", true, 5),
    ];
    let mut rifle = common.to_vec();
    rifle.extend([("idle_sprint", false, 30), ("idle_aim", false, 30)]);
    let ak = WeaponMotions::read(
        &system(""),
        "wpn_ak74u",
        WeaponKind::LauncherCapableRifle,
        &model(&rifle),
    )
    .unwrap();
    assert_eq!(
        ak.list(("anim_idle_sprint", false)).unwrap()[0].name,
        "idle_sprint"
    );
    assert_eq!(
        ak.list(("anim_idle_aim", false)).unwrap()[0].name,
        "idle_aim"
    );
    // No zoom_enabled: no aiming list; no anim_idle_sprint: no sprint list.
    let svd = WeaponMotions::read(
        &system(""),
        "wpn_svd",
        WeaponKind::Magazine,
        &model(&common),
    )
    .unwrap();
    assert!(svd.list(("anim_idle_aim", false)).is_none());
    assert!(svd.list(("anim_idle_sprint", false)).is_none());
    // A pistol's own and vehicle lists.
    let mut pistol = common.to_vec();
    for (n, s, k) in [
        ("close", true, 26),
        ("idle_r", false, 30),
        ("reload_r", true, 60),
        ("draw_r", true, 40),
        ("holster_r", true, 11),
        ("shoot_r", true, 5),
        ("close_r", true, 26),
    ] {
        pistol.push((n, s, k));
    }
    let pm =
        WeaponMotions::read(&system(""), "wpn_pm", WeaponKind::Pistol, &model(&pistol)).unwrap();
    assert_eq!(pm.list(("anim_close", true)).unwrap()[0].name, "close_r");
    assert_eq!(pm.list(("anim_idle_aim", true)).unwrap()[0].name, "idle_r");
    assert_eq!(pm.list(("anim_draw_empty", false)).unwrap()[0].name, "draw");
    // An empty list is an assertion failure: no `close_r`.
    pistol.retain(|c| c.0 != "close_r");
    let e = WeaponMotions::read(&system(""), "wpn_pm", WeaponKind::Pistol, &model(&pistol));
    assert!(e.unwrap_err().to_string().contains("anim_close"));
    // The knife: idle, hide, draw and the attacks' (knife.md 1.1); its
    // anim_idle_sprint is not read.
    let knife = [
        ("idle", false, 30),
        ("hide", true, 30),
        ("draw", true, 30),
        ("s1", true, 19),
        ("s2", true, 30),
        ("e1", true, 40),
        ("e2", true, 29),
    ];
    let k =
        WeaponMotions::read(&system(""), "wpn_knife", WeaponKind::Knife, &model(&knife)).unwrap();
    assert!(k.list(("anim_hide", false)).is_some());
    assert!(k.list(("anim_idle_sprint", false)).is_none());
    // A missing key is an error of reading the configuration.
    let e = WeaponMotions::read(&system(""), "wpn_knife", WeaponKind::Pistol, &model(&knife));
    assert!(
        e.unwrap_err()
            .to_string()
            .contains("has no key anim_reload")
    );
    assert_eq!(hud_visual(&system(""), "wpn_pm").unwrap(), "weapons\\pm");
    assert!(hud_visual(&system("[wpn_x]\nclass = WP_PM\n"), "wpn_x").is_err());
}

/// Section 9's example: the binoculars put away and taken out.
#[test]
fn the_binoculars_are_put_away_and_taken_out() {
    let mut w = binoculars();
    let mut run = Run::at(1000);
    // Put away: hiding requested, hidden (free) at once.
    w.put_away();
    assert_eq!((w.state, w.next), (HIDDEN, HIDDEN));
    assert_eq!(w.requested().collect::<Vec<_>>(), [HIDING]);
    assert!(w.hud.hidden);
    // The event comes back: the hiding entry plays `holster`, 700 ms.
    run.update(&mut w);
    assert_eq!(w.state, HIDING);
    assert_eq!(played(&w), ("holster", true));
    assert!(w.busy);
    assert_eq!(w.report_due(), Some(1700));
    // Not before the first update more than 700 ms later.
    run.now = 1700;
    run.update(&mut w);
    assert_eq!(w.requested().count(), 0);
    run.now = 1701;
    run.update(&mut w);
    assert_eq!(w.requested().collect::<Vec<_>>(), [HIDDEN]);
    run.update(&mut w);
    assert_eq!(w.state, HIDDEN);
    assert!(!w.busy && w.hud.hidden && w.report_due().is_none());
    // Taken out: showing requested, idle at once.
    w.take_out();
    assert_eq!((w.state, w.next), (IDLE, IDLE));
    assert!(!w.hud.hidden);
    run.now = 5000;
    run.update(&mut w);
    assert_eq!(w.state, SHOWING);
    assert_eq!(played(&w), ("draw", false), "no mixing");
    assert!(w.busy && w.refuses(WeaponAction::ZoomPress));
    assert!(!w.refuses(WeaponAction::ZoomRelease) && !w.refuses(WeaponAction::FireRelease));
    run.now = 5701;
    run.update(&mut w);
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
    run.update(&mut w);
    assert_eq!(w.state, IDLE);
    assert_eq!(played(&w), ("idle", true));
    assert!(!w.busy && !w.refuses(WeaponAction::ZoomPress));
    assert_eq!(w.report_due(), None, "a looping idle never reports");
    // Zoomed: `anim_idle_aim` (the binoculars' `idle`).
    w.zoomed = true;
    run.with(|h| w.idle(h));
    assert_eq!(played(&w), ("idle", true));
}

/// 3.2: a motion played again replaces the armed report; a take out
/// cancels it; one chosen at random by a draw.
#[test]
fn reports_are_replaced_and_cancelled() {
    let mut w = binoculars();
    w.motions = Some(lists(&[
        (("anim_idle", false), &[("idle", false, 30)]),
        (
            ("anim_draw", false),
            &[("draw", true, 21), ("draw1", true, 30), ("draw2", true, 3)],
        ),
        (("anim_holster", false), &[("holster", true, 21)]),
    ]));
    let mut run = Run::at(0);
    w.take_out();
    run.draws = vec![32_767];
    run.update(&mut w);
    assert_eq!(played(&w).0, "draw1", "32,767 mod 3");
    assert_eq!(w.report_due(), Some(1001));
    // Put away before it ends, then taken out at once: the hiding report
    // is cancelled by the take out, and the new showing arms its own.
    w.put_away();
    run.update(&mut w);
    assert_eq!(w.report_due(), Some(700));
    w.take_out();
    assert_eq!(w.report_due(), None);
    run.draws = vec![2];
    run.now = 100;
    run.update(&mut w);
    assert_eq!((w.state, played(&w).0), (SHOWING, "draw2"));
    assert_eq!(w.report_due(), Some(200));
    // An idle with no receiver replaces the report and tells nothing.
    let mut stops = binoculars();
    stops.motions = Some(lists(&[(("anim_idle", false), &[("idle", true, 30)])]));
    stops.request(IDLE);
    run.update(&mut stops);
    assert_eq!(stops.report_due(), Some(1101));
    run.now = 2000;
    run.update(&mut stops);
    assert_eq!((stops.report_due(), stops.requested().count()), (None, 0));
    assert_eq!(stops.played.as_ref().unwrap().motion, "idle");
}

/// Section 9: an empty PM shows with `draw_empty`, idles in `empty` and
/// hides with `close` (867 ms), its slide closed when that ends.
#[test]
fn an_empty_pistol_opens_its_slide() {
    let mut w = pm();
    let mut run = Run::at(0);
    run.rounds = 0;
    w.take_out();
    run.update(&mut w);
    assert!(w.slide_open);
    assert_eq!(played(&w), ("draw_empty", false));
    assert_eq!(w.report_due(), Some(1201));
    run.now = 1202;
    run.update(&mut w);
    run.sprint = true;
    run.update(&mut w);
    assert_eq!(played(&w).0, "empty", "never the sprint list");
    w.put_away();
    run.update(&mut w);
    assert_eq!(played(&w), ("close", true));
    assert_eq!(w.report_due(), Some(1202 + 867));
    run.now = 3000;
    run.update(&mut w);
    assert!(!w.slide_open);
    run.update(&mut w);
    assert_eq!(w.state, HIDDEN);
    // Loaded: `draw`; in a vehicle, the vehicle lists.
    run.rounds = 1;
    run.in_vehicle = true;
    w.take_out();
    run.update(&mut w);
    assert!(!w.slide_open);
    assert_eq!(played(&w).0, "draw_r");
    run.now = 5000;
    run.update(&mut w);
    run.update(&mut w);
    assert_eq!(played(&w).0, "idle_r");
    // Reload: `reload`, mixing, busy, then idle requested.
    run.in_vehicle = false;
    w.request(RELOAD);
    run.update(&mut w);
    assert_eq!(played(&w), ("reload", true));
    assert!(w.busy);
    run.now = 8000;
    run.update(&mut w);
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
}

/// 5.1: starting a sprint switches an idle weapon to `idle_sprint` at
/// once, stopping it back to `idle`; other states, and the knife, are
/// left alone.
#[test]
fn the_sprint_flag_switches_the_idle() {
    let mut w = pm();
    let mut run = Run::at(0);
    run.request_idle(&mut w);
    assert_eq!(played(&w).0, "idle");
    run.sprint = true;
    run.with(|h| w.sprint_changed(h));
    assert_eq!(played(&w).0, "idle_sprint");
    run.sprint = false;
    run.with(|h| w.sprint_changed(h));
    assert_eq!(played(&w).0, "idle");
    // Zoomed: aiming wins (the PM aims with `idle` here: none built).
    w.request(SHOWING);
    run.update(&mut w);
    run.sprint = true;
    run.with(|h| w.sprint_changed(h));
    assert_eq!(played(&w).0, "draw", "showing: unchanged");
    // The knife's idle has no sprint variant.
    let mut knife = Weapon::new(WeaponKind::Knife, IDLE);
    knife.motions = Some(lists(&[(("anim_idle", false), &[("idle", false, 30)])]));
    run.with(|h| knife.sprint_changed(h));
    assert!(knife.played.is_none());
}

impl Run {
    /// Idle requested and come back.
    fn request_idle(&mut self, w: &mut Weapon) {
        w.request(IDLE);
        self.update(w);
    }
}

/// 5.3: the double-barrel idles by the rounds in its magazine.
#[test]
fn the_double_barrel_idles_by_its_rounds() {
    let mut w = Weapon::new(WeaponKind::DoubleBarrel, IDLE);
    w.motions = Some(lists(&[
        (("anim_idle", false), &[("idle", true, 30)]),
        (("anim_idle_1", false), &[("idle_1", false, 30)]),
        (("anim_idle_2", false), &[("idle_2", false, 30)]),
        (("anim_idle_aim", false), &[("idle_aim", true, 30)]),
        (
            ("anim_zoomed_idle_1", false),
            &[("zoomed_idle_1", false, 30)],
        ),
        (
            ("anim_zoomedidle_2", false),
            &[("zoomed_idle_2", false, 30)],
        ),
        (("anim_idle_sprint", false), &[("idle_sprint", false, 30)]),
    ]));
    let mut run = Run::at(0);
    for (rounds, zoomed, name) in [
        (0, false, "idle"),
        (1, false, "idle_1"),
        (2, false, "idle_2"),
        (0, true, "idle_aim"),
        (1, true, "zoomed_idle_1"),
        (2, true, "zoomed_idle_2"),
    ] {
        run.rounds = rounds;
        w.zoomed = zoomed;
        run.request_idle(&mut w);
        assert_eq!(played(&w).0, name);
    }
    // More rounds: nothing played, but no longer busy.
    w.played = None;
    w.busy = true;
    run.rounds = 3;
    w.zoomed = false;
    run.request_idle(&mut w);
    assert!(w.played.is_none() && !w.busy);
    // Sprinting, not zoomed: the sprint list first.
    run.sprint = true;
    run.request_idle(&mut w);
    assert_eq!(played(&w).0, "idle_sprint");
}

/// Section 6: the knife's showing and hiding do not set the busy flag; its
/// idle reports to the knife.
#[test]
fn the_knife_has_its_own_entries() {
    let mut w = Weapon::new(WeaponKind::Knife, IDLE);
    w.motions = Some(lists(&[
        (("anim_idle", false), &[("idle", true, 30)]),
        (("anim_draw", false), &[("draw", true, 30)]),
        (("anim_hide", false), &[("hide", true, 30)]),
    ]));
    let mut run = Run::at(0);
    w.take_out();
    run.update(&mut w);
    assert_eq!(played(&w), ("draw", false));
    assert!(!w.busy);
    run.now = 2000;
    run.update(&mut w);
    run.update(&mut w);
    assert_eq!(played(&w), ("idle", true));
    // A stopping idle reports to the knife: idle requested again.
    run.now = 4000;
    run.update(&mut w);
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
    w.put_away();
    run.update(&mut w);
    run.update(&mut w);
    assert_eq!((w.state, played(&w)), (HIDING, ("hide", true)));
    assert!(!w.busy);
    run.now = 6000;
    run.update(&mut w);
    run.update(&mut w);
    assert_eq!(w.state, HIDDEN);
    assert!(w.hud.hidden);
}

/// Section 7: the RPG-7's rocket bone after each state switch.
#[test]
fn the_rpg7_shows_its_rocket_while_loaded() {
    let mut w = Weapon::new(WeaponKind::Rpg7, IDLE);
    let mut run = Run::at(0);
    run.rounds = 1;
    run.request_idle(&mut w);
    assert_eq!(w.rocket_shown, (true, true));
    run.rounds = 0;
    run.request_idle(&mut w);
    assert_eq!(w.rocket_shown, (false, false));
    w.request(RELOAD);
    run.update(&mut w);
    assert_eq!(
        w.rocket_shown,
        (true, false),
        "reload: in the first-person model"
    );
}

/// Section 2: leaving the holder, and what a weapon starts as.
#[test]
fn a_dropped_weapon_requests_idle() {
    let mut w = binoculars();
    let mut run = Run::at(0);
    w.take_out();
    run.update(&mut w);
    assert!(w.busy);
    w.zoomed = true;
    w.leave_holder();
    assert!(!w.busy && !w.zoomed && w.hud.hidden);
    assert_eq!(w.next, IDLE);
    let w = Weapon::new(WeaponKind::Pistol, 6);
    assert_eq!((w.state, w.next, w.busy), (HIDDEN, HIDDEN, false));
}

/// 4.6: the launcher-capable rifles request idle after the grenade-mode
/// switch's motion, every kind after reload's (weapon-reloading.md 4.1);
/// other recorded states do nothing.
#[test]
fn the_end_handler_by_recorded_state() {
    let mut rifle = Weapon::new(WeaponKind::LauncherCapableRifle, IDLE);
    let mut run = Run::at(0);
    run.with(|h| rifle.end(GRENADE_MODE_SWITCH, h));
    assert_eq!(rifle.requested().collect::<Vec<_>>(), [IDLE]);
    let mut magazine = Weapon::new(WeaponKind::Magazine, IDLE);
    for state in [FIRE, SECOND_FIRE, MISFIRE, EMPTY, GRENADE_MODE_SWITCH] {
        run.with(|h| magazine.end(state, h));
    }
    assert_eq!(magazine.requested().count(), 0);
    let mut shotgun = Weapon::new(WeaponKind::Shotgun, IDLE);
    run.with(|h| shotgun.end(RELOAD, h));
    assert_eq!(shotgun.requested().collect::<Vec<_>>(), [IDLE]);
}

fn items() -> Config {
    let weapon = "visual = v\nscope_status = 0\nsilencer_status = 0\ngrenade_launcher_status = 0\n";
    let text = format!(
        "[wpn_svd]\nclass = WP_SVD\nslot = 2\ninv_weight = 4\nsprint_allowed = false\n\
         control_inertion_factor = 2.2\nammo_mag_size = 10\n{weapon}\
         [wpn_pm]\nclass = WP_PM\nslot = 1\ninv_weight = 1\nammo_mag_size = 8\n{weapon}\
         [exo_outfit]\nclass = E_STLK\nvisual = v\nslot = 6\ninv_weight = 20\nsprint_allowed = false\n\
         [inventory]\nmax_weight = 50\nmax_belt = 5\n"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

/// Section 8's keys, and the player's weapons updated in the inventory.
#[test]
fn the_inventory_updates_its_weapons() {
    let system = items();
    let svd = ItemConfig::read(&system, "wpn_svd").unwrap();
    assert!(!svd.sprint_allowed);
    assert_eq!(svd.control_inertion_factor, 2.2);
    let pm = ItemConfig::read(&system, "wpn_pm").unwrap();
    assert!(pm.sprint_allowed);
    assert_eq!(pm.control_inertion_factor, 1.0);
    let mut inv = Inventory::new(InventoryConfig::read(&system).unwrap());
    inv.take(InventoryItem::create(pm, 1, None, 0, ""));
    inv.take(InventoryItem::create(svd, 2, None, 0, ""));
    inv.update();
    assert_eq!(inv.in_hands(), Some(1));
    let w = inv.weapon_in_hands().unwrap();
    assert_eq!((w.kind, w.state), (WeaponKind::Pistol, IDLE));
    assert_eq!(w.requested().collect::<Vec<_>>(), [SHOWING]);
    // Every weapon's events come back in the client updates.
    let mut draw = || 0;
    inv.update_weapons(0, false, FireFrame::default(), &mut draw, &mut || 0);
    assert_eq!(inv.weapon_in_hands().unwrap().state, SHOWING);
    // The sprint flag tells only the item in the active slot.
    inv.item_mut_for_tests(1).weapon.as_mut().unwrap().state = IDLE;
    inv.item_mut_for_tests(2).weapon.as_mut().unwrap().state = IDLE;
    let both =
        |inv: &Inventory| [1, 2].map(|id| inv.item(id).unwrap().weapon.as_ref().unwrap().busy);
    inv.item_mut_for_tests(1).weapon.as_mut().unwrap().busy = true;
    inv.item_mut_for_tests(2).weapon.as_mut().unwrap().busy = true;
    inv.sprint_changed(0, true, &mut draw, &mut || 0);
    assert_eq!(both(&inv), [false, true]);
    // A save writes the hand state.
    let owner = crate::character::inventory::Owner {
        id: 0,
        game_graph_vertex: 0,
        level_graph_node: 0,
        position: [0.0; 3],
    };
    let record = inv.item(1).unwrap().record(&owner).unwrap();
    let back = InventoryItem::of_record(&record, &system).unwrap();
    assert_eq!(back.weapon.unwrap().state, IDLE);
    inv.item_mut_for_tests(1).weapon.as_mut().unwrap().state = HIDDEN;
    let record = inv.item(1).unwrap().record(&owner).unwrap();
    let back = InventoryItem::of_record(&record, &system).unwrap();
    assert_eq!(
        (
            back.weapon.as_ref().unwrap().state,
            back.weapon.unwrap().next
        ),
        (HIDDEN, HIDDEN)
    );
    // Dropped: it leaves its holder.
    let dropped = inv.remove(2).unwrap();
    assert_eq!(dropped.weapon.unwrap().next, IDLE);
}

impl Inventory {
    fn item_mut_for_tests(&mut self, id: u16) -> &mut InventoryItem {
        self.items.iter_mut().find(|i| i.id == id).unwrap()
    }
}

#[test]
fn motions_start_on_the_first_person_model_only_while_active() {
    // hud-first-person-model.md 2, 3: a motion played clears the hidden
    // mark first, whether or not active; it is started only while active.
    let mut run = Run::at(1000);
    let mut w = binoculars();
    assert!(w.hud.hidden);
    w.request(SHOWING);
    run.update(&mut w);
    assert_eq!(played(&w), ("draw", false));
    assert!(!w.hud.hidden && w.hud.started().is_empty(), "not active");
    w.hud.taken(true);
    w.put_away();
    assert!(w.hud.hidden);
    run.update(&mut w);
    assert!(!w.hud.hidden, "the hiding motion played");
    let started: Vec<_> = (w.hud.take_started().into_iter())
        .map(|p| (p.motion, p.mixing))
        .collect();
    assert_eq!(started, [("holster".to_owned(), true)]);
}

#[test]
fn the_draw_flag_is_clear_only_fully_zoomed_with_a_scope_picture() {
    // hud-first-person-model.md 5.2; weapon-zoom.md 5.
    let mut w = Weapon::new(WeaponKind::Magazine, IDLE);
    assert!(w.hud.hidden, "created hidden (1.3)");
    assert!(w.draw_flag(true));
    w.zoomed = true;
    w.zoom_progress = 0.5;
    assert!(w.draw_flag(true));
    w.zoom_progress = 1.0;
    assert!(!w.draw_flag(true));
    assert!(w.draw_flag(false));
}
