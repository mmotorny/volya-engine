// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/weapon-reloading.md on synthetic weapons, boxes and
//! configurations.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::character::inventory::{InventoryConfig, InventoryItem, ItemConfig};
use crate::weapons::{Cycle, FireFrame, WeaponAction, WeaponMotions};
use volya_engine_formats::ltx;

/// Lists of one cycle each, `keys` keys at stored speed 1 (5 keys: 167
/// ms), idle looping.
fn motions(lists: &[(&'static str, u32)]) -> Arc<WeaponMotions> {
    let lists = (lists.iter())
        .map(|&(key, keys)| {
            let cycle = Cycle {
                name: key.trim_start_matches("anim_").to_owned(),
                stop_at_end: keys > 0,
                speed: 655,
                keys,
            };
            ((key, false), vec![cycle])
        })
        .collect::<BTreeMap<_, _>>();
    Arc::new(WeaponMotions::new(lists))
}

const AMMO: &str = "[bullet_manager]\nair_resistance_k = 0.4\n\
    [fmj]\nk_dist = 1\nk_disp = 1\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 1\nimpair = 1\nwm_size = 0.05\ntracer = off\nbox_size = 30\n\
    [ap]\nk_dist = 1\nk_disp = 1\nk_hit = 2\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 1\nimpair = 1\nwm_size = 0.05\ntracer = off\nbox_size = 30\n\
    [buck]\nk_dist = 1\nk_disp = 1\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\n\
    buck_shot = 8\nimpair = 1\nwm_size = 0.05\ntracer = off\nbox_size = 10\n";

/// A weapon section of class `class` with `extra` lines.
fn system(class: &str, extra: &str) -> crate::config::Config {
    let text = format!(
        "[w]\nclass = {class}\nrpm = 600\nhit_power = 0.5\nhit_impulse = 50\n\
         fire_distance = 1000\nbullet_speed = 400\nuse_aim_bullet = false\n\
         fire_dispersion_base = 0.5\n{extra}\n{AMMO}"
    );
    ltx::parse(text.as_bytes()).unwrap()
}

fn config(class: &str, extra: &str) -> FireConfig {
    FireConfig::read(&system(class, extra), "w")
        .unwrap()
        .unwrap()
}

const LISTS: [(&str, u32); 8] = [
    ("anim_idle", 0),
    ("anim_reload", 5),
    ("anim_reload_1", 5),
    ("anim_shoot", 5),
    ("anim_draw", 5),
    ("anim_open_weapon", 5),
    ("anim_add_cartridge", 5),
    ("anim_close_weapon", 5),
];

/// An idle weapon of `kind` and class `class` with `extra` lines.
fn weapon(kind: WeaponKind, class: &str, extra: &str) -> Weapon {
    let mut w = Weapon::new(kind, IDLE);
    w.motions = Some(motions(&LISTS));
    w.set_fire(Arc::new(config(class, extra)));
    w
}

/// An AK-74u-like magazine weapon of 30 rounds, FMJ and AP.
fn rifle() -> Weapon {
    weapon(
        WeaponKind::Magazine,
        "WP_LR300",
        "ammo_class = fmj, ap\nammo_mag_size = 30",
    )
}

/// A SPAS-12-like cartridge-by-cartridge shotgun of 8 rounds.
fn spas() -> Weapon {
    weapon(
        WeaponKind::Shotgun,
        "WP_SHOTG",
        "ammo_class = buck, fmj\nammo_mag_size = 8\ntri_state_reload = on",
    )
}

fn ammo(id: u16, section: &str, rounds: u16, capacity: u16) -> AmmoBox {
    AmmoBox {
        id,
        section: section.to_owned(),
        rounds,
        capacity,
        marked: false,
    }
}

/// The holder: the clock, the weapon's magazine count and type, and the
/// boxes.
struct Run {
    now: u32,
    rounds: u16,
    ammo_type: u8,
    boxes: Vec<AmmoBox>,
}

impl Run {
    fn new(rounds: u16, boxes: Vec<AmmoBox>) -> Self {
        Self {
            now: 10_000,
            rounds,
            ammo_type: 0,
            boxes,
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
            frame: FireFrame {
                dt: 0.016,
                ..FireFrame::default()
            },
            ammo_type: self.ammo_type,
            silencer: false,
            weapon: 1,
            boxes: &mut self.boxes,
            addons: 0,
        };
        f(&mut h);
        (self.rounds, self.ammo_type) = (h.rounds, h.ammo_type);
    }

    fn act(&mut self, w: &mut Weapon, action: WeaponAction) {
        self.with(|h| {
            w.action(action, h);
        });
    }

    /// `n` frames of 16 ms.
    fn frames(&mut self, w: &mut Weapon, n: usize) {
        for _ in 0..n {
            self.now += 16;
            self.with(|h| w.update(h));
        }
    }

    fn rounds_of(&self, id: u16) -> u16 {
        self.boxes.iter().find(|b| b.id == id).unwrap().rounds
    }
}

fn sounds(w: &mut Weapon) -> Vec<&'static str> {
    (w.take_fire_effects().into_iter())
        .filter_map(|e| match e {
            FireEffect::Sound(s) => Some(s),
            _ => None,
        })
        .collect()
}

#[test]
fn the_configuration_reads_the_reload_keys() {
    let c = config(
        "WP_SHOTG",
        "ammo_class = buck\nammo_mag_size = 8\ntri_state_reload = on",
    );
    assert_eq!((c.magazine_size, c.tri_state_reload), (8, true));
    assert_eq!(c.rounds[0].box_size, 10);
    // Only the double-barrel and shotgun kinds read it; false when absent.
    let c = config("WP_LR300", "ammo_class = fmj\ntri_state_reload = on");
    assert_eq!((c.magazine_size, c.tri_state_reload), (0, false));
    assert!(!config("WP_BM16", "ammo_class = fmj").tri_state_reload);
    // A listed section without `box_size` is fatal.
    let s = system(
        "WP_PM",
        "ammo_class = nobox\n[nobox]\nk_dist = 1\nk_disp = 1\nk_hit = 1\nk_impulse = 1\n\
         k_pierce = 1\nbuck_shot = 1\nimpair = 1\nwm_size = 0.05\ntracer = off",
    );
    assert!(FireConfig::read(&s, "w").is_err());
    // The shown name as the weapon reads its section: the first type's,
    // untranslated.
    assert_eq!(
        rifle().shown_ammo,
        Some(ShownAmmo::Untranslated("fmj".into()))
    );
}

/// Section 9's first example: `wpn_reload` with 12 FMJ rounds of 30 tops
/// the magazine up from the FMJ box.
#[test]
fn a_reload_tops_the_magazine_up() {
    let mut w = rifle();
    w.zoomed = true;
    let mut run = Run::new(12, vec![ammo(1, "fmj", 30, 30), ammo(2, "ap", 30, 30)]);
    run.act(&mut w, WeaponAction::Reload);
    assert!(w.busy && !w.zoomed);
    assert_eq!(w.requested().collect::<Vec<_>>(), [RELOAD]);
    run.frames(&mut w, 1);
    assert_eq!(w.state, RELOAD);
    assert_eq!(w.played.as_ref().unwrap().motion, "reload");
    assert!(sounds(&mut w).contains(&"snd_reload"));
    // Not filled before the motion's end (167 ms).
    run.frames(&mut w, 9);
    assert_eq!(run.rounds, 12);
    run.frames(&mut w, 2);
    assert_eq!(run.rounds, 30);
    assert_eq!(w.magazine, [0; 30]);
    assert_eq!(run.rounds_of(1), 12);
    assert_eq!(w.shown_ammo, Some(ShownAmmo::Translated("fmj".into())));
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
    run.frames(&mut w, 1);
    assert!(!w.busy);
    // Full and not jammed: nothing.
    run.act(&mut w, WeaponAction::Reload);
    assert_eq!(w.requested().count(), 0);
    // Refused while busy; the knife does not handle it.
    w.busy = true;
    run.rounds = 5;
    run.act(&mut w, WeaponAction::Reload);
    assert_eq!(w.requested().count(), 0);
    let mut knife = Weapon::new(WeaponKind::Knife, IDLE);
    run.act(&mut knife, WeaponAction::Reload);
    assert_eq!(knife.requested().count(), 0);
}

/// Section 9's example goes on: `wpn_next` loads AP, returning the FMJ
/// rounds to their box and a new box; the AP box emptied is marked.
#[test]
fn the_next_type_returns_the_old_rounds() {
    let mut w = rifle();
    let mut run = Run::new(30, vec![ammo(1, "fmj", 12, 30), ammo(2, "ap", 30, 30)]);
    run.act(&mut w, WeaponAction::NextPress);
    assert_eq!(w.pending_type, Some(1));
    assert_eq!(w.requested().collect::<Vec<_>>(), [RELOAD]);
    run.frames(&mut w, 12);
    assert_eq!((run.ammo_type, w.pending_type), (1, None));
    assert_eq!(w.magazine, [1; 30]);
    assert_eq!(run.rounds_of(1), 30);
    assert_eq!(w.boxes_made, [("fmj".to_owned(), 12)]);
    let ap = &run.boxes[1];
    assert_eq!((ap.rounds, ap.marked), (0, true));
    // No other type has a box: nothing.
    let mut run = Run::new(30, vec![ammo(1, "fmj", 12, 30)]);
    let mut w = rifle();
    run.act(&mut w, WeaponAction::NextPress);
    assert_eq!((w.pending_type, w.requested().count()), (None, 0));
}

/// 4.2 step 4: without a box of the current type the first type with one
/// becomes current, the old rounds returned; step 9: further boxes of the
/// type are used until the magazine is full.
#[test]
fn filling_switches_the_type_and_takes_further_boxes() {
    let mut w = rifle();
    let mut run = Run::new(
        3,
        vec![
            ammo(1, "ap", 10, 30),
            ammo(2, "fmj", 0, 30),
            ammo(3, "ap", 30, 30),
        ],
    );
    run.act(&mut w, WeaponAction::Reload);
    // The attempt already switched to AP (3.2 step 5).
    assert_eq!(run.ammo_type, 1);
    run.frames(&mut w, 12);
    assert_eq!(w.magazine, [1; 30]);
    assert_eq!((run.rounds_of(1), run.rounds_of(3)), (0, 10));
    assert!(run.boxes[0].marked && !run.boxes[2].marked);
    // The 3 FMJ rounds: the emptied FMJ box is not refilled, a new one is
    // made.
    assert_eq!(run.rounds_of(2), 0);
    assert_eq!(w.boxes_made, [("fmj".to_owned(), 3)]);
    // No box of any type: idle requested, nothing else.
    let mut w = rifle();
    let mut run = Run::new(3, Vec::new());
    run.act(&mut w, WeaponAction::Reload);
    assert_eq!(
        (w.busy, w.requested().collect::<Vec<_>>()),
        (false, vec![IDLE])
    );
}

/// 4.3: returned rounds fill the first usable box of their section, the
/// rest as full boxes and one with the remainder.
#[test]
fn returned_rounds_make_full_boxes_and_a_remainder() {
    let mut w = weapon(
        WeaponKind::Magazine,
        "WP_LR300",
        "ammo_class = buck, fmj\nammo_mag_size = 25",
    );
    let mut run = Run::new(25, vec![ammo(1, "buck", 7, 10), ammo(2, "fmj", 30, 30)]);
    run.act(&mut w, WeaponAction::NextPress);
    run.frames(&mut w, 12);
    assert_eq!(run.rounds_of(1), 10);
    assert_eq!(
        w.boxes_made,
        [
            ("buck".to_owned(), 10),
            ("buck".to_owned(), 10),
            ("buck".to_owned(), 2)
        ]
    );
    assert_eq!(w.magazine, [1; 25]);
}

/// 3.1, 4.2: a jammed weapon reloads even when full; with no box it only
/// clears the jam.
#[test]
fn a_jammed_weapon_reloads() {
    let mut w = rifle();
    w.jammed = true;
    let mut run = Run::new(30, Vec::new());
    run.act(&mut w, WeaponAction::Reload);
    assert_eq!(w.requested().collect::<Vec<_>>(), [RELOAD]);
    run.frames(&mut w, 12);
    assert!(!w.jammed);
    assert_eq!((run.rounds, w.shown_ammo.clone()), (30, None));
}

/// 3.3 (weapon-firing.md 3.4): the empty state reloads by itself when a
/// box of any type exists, firing stopping; otherwise the empty click.
#[test]
fn the_empty_state_reloads_by_itself() {
    let mut w = rifle();
    let mut run = Run::new(0, vec![ammo(1, "ap", 30, 30)]);
    w.request(EMPTY);
    run.frames(&mut w, 1);
    assert!(w.busy);
    assert_eq!(run.ammo_type, 1);
    assert_eq!(w.requested().collect::<Vec<_>>(), [RELOAD]);
    assert!(w.take_fire_effects().contains(&FireEffect::FiringStopped));
    run.frames(&mut w, 12);
    assert_eq!(run.rounds, 30);
    let mut w = rifle();
    let mut run = Run::new(0, Vec::new());
    w.request(EMPTY);
    run.frames(&mut w, 1);
    assert_eq!(sounds(&mut w), ["snd_empty"]);
    assert_eq!(w.requested().collect::<Vec<_>>(), [IDLE]);
}

/// weapon-firing.md 2.4 step 3: releasing the trigger with an empty
/// magazine runs `wpn_reload`'s step.
#[test]
fn a_release_with_an_empty_magazine_reloads() {
    let mut w = weapon(
        WeaponKind::Pistol,
        "WP_PM",
        "ammo_class = fmj\nammo_mag_size = 8",
    );
    let mut run = Run::new(0, vec![ammo(1, "fmj", 30, 30)]);
    run.act(&mut w, WeaponAction::FireRelease);
    assert_eq!(w.requested().collect::<Vec<_>>(), [RELOAD]);
}

/// 5: event 19 carries the step and the pending type as they were when
/// the request was made.
#[test]
fn event_19_carries_the_step_and_the_pending_type() {
    let mut w = rifle();
    let mut run = Run::new(30, Vec::new());
    w.pending_type = Some(1);
    w.step = Step::Add;
    w.request(IDLE);
    w.pending_type = None;
    w.step = Step::Close;
    run.frames(&mut w, 1);
    assert_eq!((w.pending_type, w.step), (Some(1), Step::Add));
}

/// 4.1: the double-barrel's reload list.
#[test]
fn the_double_barrel_reloads_one_or_both_barrels() {
    let barrels = || {
        weapon(
            WeaponKind::DoubleBarrel,
            "WP_BM16",
            "ammo_class = buck, fmj\nammo_mag_size = 2",
        )
    };
    let cases = [
        // One round in: one barrel.
        (1, vec![ammo(1, "buck", 10, 10)], "reload_1"),
        (0, vec![ammo(1, "buck", 10, 10)], "reload"),
        // Fewer than two rounds available.
        (
            0,
            vec![ammo(1, "buck", 1, 10), ammo(2, "fmj", 30, 30)],
            "reload_1",
        ),
        // No box of the current type: the first type with one.
        (0, vec![ammo(2, "fmj", 30, 30)], "reload"),
    ];
    for (rounds, boxes, motion) in cases {
        let mut w = barrels();
        let mut run = Run::new(rounds, boxes);
        run.act(&mut w, WeaponAction::Reload);
        run.frames(&mut w, 1);
        assert_eq!(w.played.as_ref().unwrap().motion, motion, "{rounds}");
    }
}

/// Section 9's last example: a SPAS-12 with 6 of 8 rounds and a box of
/// 10: open, add twice, then close (not busy), then idle.
#[test]
fn a_shotgun_reloads_cartridge_by_cartridge() {
    let mut w = spas();
    w.zoomed = true;
    let mut run = Run::new(6, vec![ammo(1, "buck", 10, 10)]);
    run.act(&mut w, WeaponAction::Reload);
    // No zoom out and no busy flag here.
    assert!(w.zoomed && !w.busy);
    assert_eq!(
        (w.step, w.requested().collect::<Vec<_>>()),
        (Step::Open, vec![RELOAD])
    );
    w.zoomed = false;
    // Each motion played (a new end report, or none for idle), with the
    // rounds then.
    let mut seen: Vec<(String, Option<u32>, u16)> = Vec::new();
    for _ in 0..80 {
        run.frames(&mut w, 1);
        let due = w.report_due();
        if let Some(p) = &w.played
            && (seen.last()).is_none_or(|(m, d, _)| *m != p.motion || (due.is_some() && *d != due))
        {
            seen.push((p.motion.clone(), due, run.rounds));
        }
        if w.state == RELOAD && w.step == Step::Close {
            assert!(!w.busy, "not busy while closing");
        }
        assert!(!sounds(&mut w).contains(&"snd_reload"));
        if w.state == IDLE && w.requested().count() == 0 {
            break;
        }
    }
    let seen: Vec<_> = seen.iter().map(|(m, _, r)| (m.as_str(), *r)).collect();
    assert_eq!(
        seen,
        [
            ("open_weapon", 6),
            ("add_cartridge", 6),
            ("add_cartridge", 7),
            ("close_weapon", 8),
            ("idle", 8),
        ]
    );
    assert_eq!((run.rounds_of(1), w.step, w.busy), (8, Step::Open, false));
}

/// 6: a `wpn_fire` press refused during the add step adds a round at once
/// and ends the reload with no close motion; the magazine keeps its mixed
/// types.
#[test]
fn a_fire_press_during_the_add_step_ends_the_reload() {
    let mut w = spas();
    let mut run = Run::new(2, vec![ammo(1, "fmj", 30, 30), ammo(2, "buck", 10, 10)]);
    w.magazine = vec![0, 0];
    // FMJ, type 1, is the current type.
    run.ammo_type = 1;
    run.act(&mut w, WeaponAction::Reload);
    // Open, then into the add step.
    run.frames(&mut w, 1);
    assert_eq!(w.step, Step::Open);
    while w.step != Step::Add || w.state != RELOAD || w.next != RELOAD || !w.busy {
        run.frames(&mut w, 1);
    }
    run.frames(&mut w, 1);
    assert_eq!(w.played.as_ref().unwrap().motion, "add_cartridge");
    run.act(&mut w, WeaponAction::FirePress);
    assert_eq!((run.rounds, w.step), (3, Step::Close));
    assert_eq!(w.magazine, [0, 0, 1]);
    assert!(!w.trigger.held);
    for _ in 0..20 {
        run.frames(&mut w, 1);
    }
    assert_eq!(w.state, IDLE);
    assert_eq!(run.rounds, 3);
    assert_ne!(w.played.as_ref().unwrap().motion, "close_weapon");
}

/// 6: a full magazine only plays close; no round available, no reload.
#[test]
fn a_full_or_unsupplied_shotgun_does_not_add() {
    let mut w = spas();
    w.jammed = true;
    let mut run = Run::new(8, vec![ammo(1, "buck", 10, 10)]);
    run.act(&mut w, WeaponAction::Reload);
    run.frames(&mut w, 1);
    assert_eq!(
        (w.step, w.played.as_ref().unwrap().motion.as_str()),
        (Step::Close, "close_weapon")
    );
    assert!(!w.busy && w.jammed);
    run.frames(&mut w, 12);
    assert_eq!((w.state, run.rounds_of(1)), (IDLE, 10));
    let mut w = spas();
    let mut run = Run::new(2, Vec::new());
    run.act(&mut w, WeaponAction::Reload);
    assert_eq!(w.requested().count(), 0);
}

/// weapon-firing.md 4.2 step 1: the round fired is the magazine's last.
#[test]
fn the_shot_fires_the_last_round_loaded() {
    let mut w = spas();
    let mut run = Run::new(2, Vec::new());
    w.magazine = vec![1, 0];
    run.act(&mut w, WeaponAction::FirePress);
    run.frames(&mut w, 2);
    let bullets = (w.take_fire_effects().into_iter())
        .filter(|e| matches!(e, FireEffect::Bullet(_)))
        .count();
    // The buckshot round's 8 bullets.
    assert_eq!((bullets, w.magazine.clone(), run.rounds), (8, vec![1], 1));
}

/// 2: the boxes are the belt's, then the backpack's; an emptied box is
/// dropped at the next inventory update; the boxes returned rounds make
/// are taken.
#[test]
fn the_inventory_gives_its_boxes_and_drops_the_emptied_ones() {
    let round = "k_dist = 1\nk_disp = 1\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\nbuck_shot = 1\n\
        impair = 1\nwm_size = 0.05\ntracer = off\nbox_size = 30\n";
    let text = format!(
        "[wpn_lr300]\nclass = WP_LR300\nslot = 2\ninv_weight = 3\nammo_mag_size = 30\n\
         visual = v\nscope_status = 0\nsilencer_status = 0\ngrenade_launcher_status = 0\n\
         ammo_class = fmj, ap\nrpm = 600\nhit_power = 0.5\nhit_impulse = 50\n\
         fire_distance = 1000\nbullet_speed = 400\nuse_aim_bullet = false\n\
         fire_dispersion_base = 0.5\n\
         [fmj]\nclass = AMMO\ninv_weight = 0.3\nbelt = true\ndefault_to_ruck = false\n{round}\
         [ap]\nclass = AMMO\ninv_weight = 0.3\n{round}\
         [bullet_manager]\nair_resistance_k = 0.4\n\
         [inventory]\nmax_weight = 50\nmax_belt = 1\n"
    );
    let system = ltx::parse(text.as_bytes()).unwrap();
    let item =
        |s: &str, id| InventoryItem::create(ItemConfig::read(&system, s).unwrap(), id, None, 0, "");
    let mut inv = Inventory::new(InventoryConfig::read(&system).unwrap());
    inv.take(item("ap", 1));
    inv.take(item("fmj", 2));
    inv.take(item("fmj", 3));
    let boxes = inv.ammo_boxes();
    let ids: Vec<_> = boxes.iter().map(|b| (b.id, b.rounds, b.capacity)).collect();
    assert_eq!(ids, [(2, 30, 30), (1, 30, 30), (3, 30, 30)]);
    let mut rifle = item("wpn_lr300", 4);
    let ItemState::Weapon(state) = &mut rifle.state else {
        panic!()
    };
    state.ammo_in_magazine = 0;
    let w = rifle.weapon.as_mut().unwrap();
    w.motions = Some(motions(&LISTS));
    w.set_fire(Arc::new(
        FireConfig::read(&system, "wpn_lr300").unwrap().unwrap(),
    ));
    inv.take(rifle);
    inv.update();
    let mut now = 0;
    let mut frames = |inv: &mut Inventory, n| {
        for _ in 0..n {
            now += 16;
            inv.update_weapons(now, false, FireFrame::default(), &mut || 0, &mut || 0);
        }
        now
    };
    // Shown, then idle.
    let now = frames(&mut inv, 15);
    inv.weapon_action(
        WeaponAction::Reload,
        now,
        false,
        FireFrame::default(),
        &mut || 0,
        &mut || 0,
    );
    frames(&mut inv, 15);
    let magazine = |inv: &Inventory| match inv.item(4).unwrap().state {
        ItemState::Weapon(w) => w.ammo_in_magazine,
        _ => 0,
    };
    assert_eq!(magazine(&inv), 30);
    // The belt's box first: emptied and marked, dropped at the update.
    assert!(inv.item(2).unwrap().drop_marked);
    assert_eq!(
        inv.item(3).unwrap().state,
        ItemState::Ammunition { rounds_left: 30 }
    );
    inv.update();
    assert!(inv.item(2).is_none() && inv.belt.is_empty());
    assert!(inv.take_boxes_made().is_empty());
}
