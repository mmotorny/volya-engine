// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use volya_engine_formats::ltx;

/// Synthetic sections with the values creature-hits.md 9's examples use.
const SYSTEM: &[u8] = b"\
[ranks_properties]\nimmunities_novice_k = 1.0\nimmunities_experienced_k = 1.0\n\
[stalker_condition]\nhealth_hit_part = 1.0\npower_hit_part = 0.0\n\
[dog_condition]\nhealth_hit_part = 1.0\npower_hit_part = 1.0\n\
[all_one]\nburn_immunity = 1\nstrike_immunity = 1\nshock_immunity = 1\nwound_immunity = 1\n\
radiation_immunity = 1\ntelepatic_immunity = 1\nchemical_burn_immunity = 1\n\
explosion_immunity = 1\nfire_wound_immunity = 1\n\
[dog_immunities]\nburn_immunity = 1\nstrike_immunity = 1\nshock_immunity = 1\n\
wound_immunity = 1\nradiation_immunity = 1\ntelepatic_immunity = 1\n\
chemical_burn_immunity = 1\nexplosion_immunity = 1\nfire_wound_immunity = 0.5\n\
[stalker_damage]\ndefault = 1.0, -1, 1.0\nbip01_head = 2.0, 0, 1.0, 5.0\n\
bip01_spine = 1.0, 2, 0.8\nbip01_spine1 = 0.5, 2, 0.8\n\
[m_dog_damage]\ndefault = 0.5, -1, 0.2\nbip01_spine = 1.0, -1, 0.5\nbip01_head = 2.0, -1, 0.5, 10\n\
[parts]\nhead = p_head\ntorso = p_torso\nhand_left = p_none\nhand_right = p_none\n\
leg_left = p_none\nleg_right = p_none\n\
[p_head]\nbip01_head\n[p_torso]\nbip01_spine\nbip01_spine1\n[p_none]\n\
[dog_bones_head]\nbip01_head\n\
[stalker]\nimmunities_sect = all_one\ndamage = stalker_damage\ncondition_sect = stalker_condition\n\
critical_wound_threshold = 0.3\ncritical_wound_decrease_quant = 0\n\
body_parts_section_id = parts\nkiller_clsids = Z_MINCER, ZS_BFUZZ\n\
[dog]\nimmunities_sect = dog_immunities\ndamage = m_dog_damage\ncondition_sect = dog_condition\n\
critical_wound_threshold = 0.4\ncritical_wound_decrease_quant = 0\n\
critical_wound_anim_head = critical_hit_head_0\ncritical_wound_bones_head = dog_bones_head\n\
killer_clsids = Z_MINCER\n\
[trader]\nimmunities_sect = all_one\nhealth_hit_part = 1.0\npower_hit_part = 0.0\n\
[kurtka_mask_damage]\nhit_fraction = 0.1\nbip01_spine = 1.0, 0.15\nbip01_spine1 = 1.0, 0.15\nbip01_head = 1.0, 0.05\n\
[model]\n";

const USER: &[u8] =
    b"[immunities]\nimmunities_sect = all_one\n[bone_protection]\nbones_protection_sect = kurtka_mask_damage\n";

const BONES: [&str; 4] = ["bip01", "bip01_spine", "bip01_spine1", "bip01_head"];
const SPINE: Option<u16> = Some(1);
const SPINE1: Option<u16> = Some(2);
const HEAD: Option<u16> = Some(3);

fn system() -> Config {
    ltx::parse(SYSTEM).unwrap()
}

fn bones() -> Vec<String> {
    BONES.map(str::to_owned).to_vec()
}

fn stalker() -> CreatureHits {
    let s = system();
    let config = CreatureHitConfig::read(&s, "stalker", CreatureKind::Stalker).unwrap();
    let model = ModelHits::read(&s, &ltx::parse(USER).unwrap()).unwrap();
    let k = RankFactors::read(&s).unwrap().factor(0);
    CreatureHits::new(config, bones(), model, k, 1.0, 1).unwrap()
}

fn dog() -> CreatureHits {
    let s = system();
    let config = CreatureHitConfig::read(&s, "dog", CreatureKind::Monster).unwrap();
    CreatureHits::new(config, bones(), ModelHits::default(), 1.0, 1.0, 1).unwrap()
}

const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn ctx() -> HitContext {
    HitContext {
        now: 1000,
        own_id: 5,
        invulnerable: false,
        wounded: false,
        in_jump: false,
        critical_allowed: false,
        can_be_harmed: true,
        dead_recorded: false,
        axes: IDENTITY,
        hitter: Some(Hitter {
            id: 7,
            living: true,
            alive: true,
            stalker: true,
            enemy: true,
        }),
    }
}

fn hit(kind: HitType, power: f32, bone: Option<u16>) -> HitEvent {
    HitEvent {
        target: 5,
        hitter: 7,
        weapon: 8,
        kind,
        power,
        bone,
        direction: [0.0, 0.0, -1.0],
        position: [0.0; 3],
        impulse: 0.0,
        armour_piercing: 0.0,
        aimed: false,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn reads_the_sections_and_the_model() {
    let s = system();
    let c = CreatureHitConfig::read(&s, "stalker", CreatureKind::Stalker).unwrap();
    assert_eq!(c.killers, ["Z_MINCER", "ZS_BFUZZ"]);
    let critical = c.critical.unwrap();
    assert_eq!(critical.threshold, 0.3);
    assert_eq!(critical.parts.len(), 6);
    assert_eq!(critical.parts[1].number, 5);
    assert_eq!(critical.parts[1].bones, ["bip01_spine", "bip01_spine1"]);
    let d = CreatureHitConfig::read(&s, "dog", CreatureKind::Monster).unwrap();
    let parts = d.critical.unwrap().parts;
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].number, 0);
    assert_eq!(parts[0].motion.as_deref(), Some("critical_hit_head_0"));
    // The trader: no critical keys nor killers; its own section's
    // condition keys.
    let t = CreatureHitConfig::read(&s, "trader", CreatureKind::Trader).unwrap();
    assert!(t.critical.is_none() && t.killers.is_empty());
    assert_eq!(t.health_hit_part, 1.0);
    // A fighter without `killer_clsids`, or a section without
    // `immunities_sect`: fatal.
    assert!(CreatureHitConfig::read(&s, "trader", CreatureKind::Monster).is_err());
    assert!(CreatureHitConfig::read(&s, "model", CreatureKind::Trader).is_err());
    // A bone protection table naming a bone the model lacks: fatal.
    let model = ModelHits::read(&s, &ltx::parse(USER).unwrap()).unwrap();
    let c = CreatureHitConfig::read(&s, "trader", CreatureKind::Trader).unwrap();
    assert!(CreatureHits::new(c, vec!["bip01".into()], model, 1.0, 1.0, 1).is_err());
}

#[test]
fn the_rank_factor() {
    let r = RankFactors {
        novice: 0.5,
        experienced: 1.0,
    };
    assert!(close(r.factor(50), 0.75));
    assert!(close(r.factor(330), 1.0));
    assert!(close(r.factor(-5), 0.5));
    assert_eq!(RankFactors::read(&system()).unwrap().factor(50), 1.0);
}

/// 9, E1 – E5.
#[test]
fn a_stalkers_fire_wound_hits() {
    let mut s = stalker();
    let o = s.hit(&hit(HitType::FIRE_WOUND, 0.5, SPINE), &ctx());
    assert!(close(s.conditions.health, 0.65), "E1");
    assert!(close(s.conditions.power, 1.0));
    let size = s.conditions.wounds.0[0].size();
    assert!((0.14..=0.42).contains(&size), "{size}");
    assert_eq!(o.wound, Some(HitType::FIRE_WOUND));
    assert!(close(s.conditions.amount, 0.35));

    let mut s = stalker();
    s.hit(&hit(HitType::FIRE_WOUND, 0.5, HEAD), &ctx());
    assert!(close(s.conditions.health, 0.1), "E2");
    let mut s = stalker();
    let aimed = HitEvent {
        aimed: true,
        ..hit(HitType::FIRE_WOUND, 0.5, HEAD)
    };
    let o = s.hit(&aimed, &ctx());
    assert!(close(s.conditions.health, -0.01), "E2 aimed: dies");
    assert_eq!(o.killed_by, Some(7));

    let mut s = stalker();
    s.hit(&hit(HitType::FIRE_WOUND, 0.5, SPINE1), &ctx());
    assert!(close(s.conditions.health, 0.825), "E3");
    let mut s = stalker();
    s.hit(&hit(HitType::FIRE_WOUND, 0.1, SPINE), &ctx());
    assert!(close(s.conditions.health, 0.99), "E4");
    let mut s = stalker();
    let wounded = HitContext {
        wounded: true,
        ..ctx()
    };
    s.hit(&hit(HitType::FIRE_WOUND, 0.0001, SPINE), &wounded);
    assert!(close(s.conditions.health, -0.01), "E5: power 1000");
}

/// 9, E6: an explosion's hit takes no `h`.
#[test]
fn an_explosion_on_a_stalker() {
    let mut s = stalker();
    s.hit(&hit(HitType::EXPLOSION, 0.5, Some(0)), &ctx());
    assert!(close(s.conditions.health, 0.5));
    let size = s.conditions.wounds.0[0].size();
    assert!((0.25..=0.75).contains(&size));
}

/// 9, E7.
#[test]
fn a_dogs_fire_wound_hits() {
    let mut d = dog();
    d.hit(&hit(HitType::FIRE_WOUND, 0.5, SPINE), &ctx());
    assert!(close(d.conditions.health, 0.75));
    assert!(close(d.conditions.power, 0.75));
    let size = d.conditions.wounds.0[0].size();
    assert!((0.0625..=0.1875).contains(&size));
    let mut d = dog();
    let aimed = HitEvent {
        aimed: true,
        ..hit(HitType::FIRE_WOUND, 0.5, HEAD)
    };
    let o = d.hit(&aimed, &ctx());
    assert_eq!(o.killed_by, Some(7));
    assert!(close(d.conditions.health, -0.01));
}

#[test]
fn ignored_hits() {
    let mut s = stalker();
    let o = s.hit(
        &hit(HitType::FIRE_WOUND, 0.5, SPINE),
        &HitContext {
            invulnerable: true,
            ..ctx()
        },
    );
    assert!(o.ignored);
    assert_eq!(s.conditions.health, 1.0);
    let mut d = dog();
    let jumping = HitContext {
        in_jump: true,
        ..ctx()
    };
    assert!(d.hit(&hit(HitType::STRIKE, 0.5, SPINE), &jumping).ignored);
    assert!(!d.hit(&hit(HitType::WOUND, 0.1, SPINE), &jumping).ignored);
}

#[test]
fn the_amount_of_types_that_compute_none() {
    let mut s = stalker();
    s.hit(&hit(HitType::STRIKE, 0.2, SPINE), &ctx());
    let o = s.hit(&hit(HitType::RADIATION, 0.3, SPINE), &ctx());
    assert!(close(o.signal.unwrap().amount, 0.2));
    assert!(close(s.conditions.radiation, 0.3));
    // No bone: no signal.
    assert!(
        s.hit(&hit(HitType::STRIKE, 0.1, None), &ctx())
            .signal
            .is_none()
    );
}

#[test]
fn health_changes_only_while_harmed_and_alive() {
    let mut s = stalker();
    let safe = HitContext {
        can_be_harmed: false,
        ..ctx()
    };
    s.hit(&hit(HitType::STRIKE, 0.5, SPINE), &safe);
    assert_eq!(s.conditions.health, 1.0);
    s.conditions.health = 0.0;
    let o = s.hit(&hit(HitType::RADIATION, 0.5, SPINE), &ctx());
    assert_eq!(
        s.conditions.radiation, 0.0,
        "a dead creature's conditions stay"
    );
    assert_eq!(o.killed_by, Some(7));
    let recorded = HitContext {
        dead_recorded: true,
        ..ctx()
    };
    assert_eq!(
        s.hit(&hit(HitType::STRIKE, 0.5, SPINE), &recorded)
            .killed_by,
        None
    );
    assert!(!o.relations);
}

#[test]
fn the_hit_sound_and_relations() {
    let mut s = stalker();
    let o = s.hit(&hit(HitType::STRIKE, 0.01, SPINE), &ctx());
    assert!(o.hit_sound && o.relations);
    let friend = HitContext {
        hitter: Some(Hitter {
            enemy: false,
            ..ctx().hitter.unwrap()
        }),
        ..ctx()
    };
    assert!(!s.hit(&hit(HitType::STRIKE, 0.01, SPINE), &friend).hit_sound);
    let none = HitContext {
        hitter: None,
        ..ctx()
    };
    let o = s.hit(&hit(HitType::STRIKE, 0.01, SPINE), &none);
    assert!(!o.hit_sound && !o.relations);
    assert_eq!(s.conditions.last_hitter, None);
}

/// 9: the critical accumulator.
#[test]
fn the_critical_accumulator() {
    let config = CriticalConfig {
        threshold: 0.3,
        decrease: 0.0,
        parts: Vec::new(),
    };
    let mut c = CriticalWound::default();
    assert!(!c.test(&config, 0.2, Some(5), 0, true));
    assert!(c.test(&config, 0.2, Some(5), 10, true));
    assert_eq!((c.accumulator, c.wound), (0.0, Some(5)));
    let mut c = CriticalWound::default();
    assert!(c.test(&config, 0.35, Some(5), 0, true));
    // A trigger not allowed still empties it.
    let mut c = CriticalWound::default();
    assert!(!c.test(&config, 0.35, Some(5), 0, false));
    assert_eq!((c.accumulator, c.wound), (0.0, None));
    let zombied = CriticalConfig {
        threshold: 1.1,
        ..config.clone()
    };
    let mut c = CriticalWound::default();
    for t in 0..3 {
        assert!(!c.test(&zombied, 0.35, Some(5), t, true));
    }
    let decaying = CriticalConfig {
        decrease: 0.05,
        ..config.clone()
    };
    let mut c = CriticalWound::default();
    c.test(&decaying, 0.2, None, 0, true);
    c.test(&decaying, 0.2, None, 2001, true);
    assert!(close(c.accumulator, 0.29995));
    let mut c = CriticalWound::default();
    c.test(&decaying, 0.2, None, u32::MAX - 999, true);
    c.test(&decaying, 0.15, None, 2000, true);
    assert!(close(c.accumulator, 0.2), "the clock's difference wraps");
    let off = CriticalConfig {
        threshold: -1.0,
        ..config
    };
    assert!(!CriticalWound::default().test(&off, 5.0, Some(0), 0, true));
}

/// 9: E1's 0.35 makes the stalker critically wounded in the torso when
/// allowed; asking with property 29 clear clears it.
#[test]
fn a_stalkers_critical_wound() {
    let mut s = stalker();
    let allowed = HitContext {
        critical_allowed: true,
        ..ctx()
    };
    let o = s.hit(&hit(HitType::FIRE_WOUND, 0.5, SPINE), &allowed);
    assert_eq!(o.critical, Some(5));
    assert!(s.critically_wounded());
    // Critically wounded: no further test.
    let o = s.hit(&hit(HitType::FIRE_WOUND, 0.5, HEAD), &allowed);
    assert_eq!(o.critical, None);
    assert_eq!(s.critical.accumulator, 0.0);
    s.critical.property = false;
    assert!(!s.critically_wounded());
    assert_eq!(s.critical.wound, None);
    // A bone in no part.
    let mut s = stalker();
    assert_eq!(
        s.hit(&hit(HitType::FIRE_WOUND, 0.5, Some(0)), &allowed)
            .critical,
        None
    );
    let mut d = dog();
    assert_eq!(
        d.hit(&hit(HitType::STRIKE, 0.5, HEAD), &allowed).critical,
        Some(0)
    );
    assert!(d.critically_wounded());
}

/// 9: the monster sides.
#[test]
fn monster_sides() {
    for (d, side) in [
        ([0.0, 0.0, 1.0], 0),
        ([0.0, 0.0, -1.0], 1),
        ([-1.0, 0.0, 0.0], 2),
        ([1.0, 0.0, 0.0], 3),
        ([0.3, 0.0, 1.0], 0),
        ([1.0, 0.0, -1.0], 1),
        ([-1.0, 0.0, 0.5], 2),
        ([0.0, 0.0, 0.0], 0),
    ] {
        assert_eq!(monster_side(d), side, "{d:?}");
    }
}

#[test]
fn the_local_direction_points_back_to_the_hit() {
    let o = stalker().hit(&hit(HitType::STRIKE, 0.01, SPINE), &ctx());
    assert_eq!(o.signal.unwrap().local_direction, [0.0, 0.0, 1.0]);
    // Turned by π/2 about y: world +x is its −z... its z axis is world x.
    let axes = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
    assert_eq!(local_direction(&axes, [-1.0, 0.0, 0.0]), [0.0, -0.0, 1.0]);
}

#[test]
fn killers() {
    let k = ["Z_MINCER".to_owned()];
    assert!(killer_counts(&k, Some("Z_MINCER")));
    assert!(!killer_counts(&k, Some("Z_MBALD")));
    assert!(!killer_counts(&k, None));
    assert_eq!(death_sound(CreatureKind::Stalker, true), Some(1));
    assert_eq!(death_sound(CreatureKind::Stalker, false), Some(0));
    assert_eq!(death_sound(CreatureKind::Monster, true), Some(8));
    assert_eq!(death_sound(CreatureKind::Monster, false), Some(7));
    assert_eq!(death_sound(CreatureKind::Trader, true), None);
}
