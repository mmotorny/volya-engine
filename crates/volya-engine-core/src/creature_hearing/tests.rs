// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use volya_engine_formats::ltx;

fn stalker() -> StalkerHearing {
    let text = "[stalker]\nsound_threshold = 0.08\nself_sound_factor = 0.1\n\
self_decrease_quant = 250\nself_decrease_factor = 0.95\n\
sound_perceive_section = stalker_sound_perceive\n\
[stalker_sound_perceive]\nweapon = 2\nitem = 0.5\nnpc = 1\nanomaly = 0\nworld = 0.2\n";
    let system = ltx::parse(text.as_bytes()).expect("parses");
    StalkerHearing::read(&system, "stalker")
}

/// 7: the loudness at 20 m and 60 m of a sound of max AI distance 50.
#[test]
fn loudness_at_a_hearer() {
    assert!((loudness(20.0, 50.0, 1.0).unwrap() - 0.6).abs() < 1e-6);
    assert_eq!(loudness(60.0, 50.0, 1.0), None);
    assert_eq!(loudness(50.0, 50.0, 1.0), None);
}

/// 7: a stalker's threshold rises with a loud sound and falls back at the
/// next.
#[test]
fn a_stalkers_threshold() {
    let mut h = stalker();
    assert_eq!(h.current, 0.08);
    assert_eq!(h.hear(10_000, 0x8020_0000, 0.6, true), Some(1.2));
    assert_eq!(h.current, 1.2);
    let p = h.hear(10_100, 0x2000_8000, 0.3, true);
    assert_eq!(p, Some(0.3));
    assert_eq!(h.current, 0.3);
    assert_eq!(h.hear(10_200, 0x0800_0080, 0.3, true), None);
    assert_eq!(h.current, 0.08);
    assert_eq!(h.hear(20_000, 0x1000_0800, 0.9, true), None, "anomaly 0");
    // A dead hearer: only the decay.
    h.current = 1.0;
    assert_eq!(h.hear(30_000, 0x8020_0000, 0.6, false), None);
    assert_eq!(h.current, 0.08);
    assert_eq!(h.last_time, 20_000);
}

/// 3.1: the defaults of a section without the keys.
#[test]
fn defaults() {
    let system = ltx::parse(b"[m_izgoy]\nsound_threshold = 0.05\n").expect("parses");
    let h = StalkerHearing::read(&system, "m_izgoy");
    assert_eq!(h.factors, [10.0, 1.0, 1.0, 1.0, 1.0]);
    assert_eq!((h.quant, h.decay, h.drop), (250, 0.95, 0.0));
}

/// 4.1: a monster's tests.
#[test]
fn a_monster_hears() {
    let m = MonsterHearing {
        threshold: 0.05,
        max_distance: 60.0,
    };
    let other = Source::Other;
    assert_eq!(m.hear(0x8020_0000, 0.01, 70.0, other), None, "too far");
    assert_eq!(m.hear(0xFFFF_FFFF, 0.5, 1.0, other), None);
    assert_eq!(m.hear(0x4100_0000, 0.5, 1.0, other), None, "item_hide");
    assert_eq!(
        m.hear(0x2000_8000, 0.5, 1.0, Source::Living { counts: false }),
        None
    );
    let shot = m.hear(0x8020_0000, 0.01, 10.0, other).expect("heard");
    assert_eq!((shot.power, shot.kind), (1.0, Some(0)));
    let hit = m.hear(0x8008_0000, 0.01, 1.0, other).expect("heard");
    assert!(hit.near_bullet_hit);
    assert_eq!(hit.kind, None, "below the threshold");
}

/// 7: kind numbers.
#[test]
fn kind_numbers() {
    let kinds: Vec<u32> = [
        0x8020_0000,
        0x2000_2000,
        0x2000_4000,
        0x0800_0080,
        0x2800_0000,
        0x4080_0000,
        0x8008_0000,
    ]
    .into_iter()
    .map(kind_number)
    .collect();
    assert_eq!(kinds, vec![0, 1, 13, 18, 18, 18, 2]);
}
