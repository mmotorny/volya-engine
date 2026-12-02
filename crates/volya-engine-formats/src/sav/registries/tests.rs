// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Chunk 9 against docs/formats/sav.md sections 9, 9.8 and 9.10.

use super::*;
use crate::sav::SIMULATION_VERSION;

/// Hand-built bytes, independent of [`Writer`].
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn s32(mut self, v: i32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn f(mut self, v: f32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    /// An ASCII `stringZ`.
    fn z(mut self, s: &str) -> Self {
        self.0.extend(s.as_bytes());
        self.0.push(0);
        self
    }
    fn raw(mut self, b: &[u8]) -> Self {
        self.0.extend(b);
        self
    }
}

fn objective(with_functions: bool) -> Objective {
    let f = |s: &str| {
        if with_functions {
            vec![s.to_owned()]
        } else {
            vec![]
        }
    };
    Objective {
        first: 11,
        state: 2,
        text: "text".into(),
        map_location_type: "green_location".into(),
        object_id: 7,
        map_location_hidden: 1,
        map_location_hint: "hint".into(),
        icon_texture: "ui_icons".into(),
        icon_rectangle: [1.0, 2.0, 3.0, 4.0],
        article: "art".into(),
        infoportions_complete: vec!["ic".into()],
        infoportions_fail: vec!["if1".into(), "if2".into()],
        infoportions_set_complete: vec![],
        infoportions_set_fail: vec!["isf".into()],
        functions_complete: f("fc"),
        functions_fail: vec![],
        functions_call_complete: f("fcc"),
        functions_call_fail: vec![],
    }
}

/// The objective record's bytes (section 9.8).
fn objective_bytes(b: Bytes, with_functions: bool) -> Bytes {
    let b = b
        .u32(11)
        .u32(2)
        .z("text")
        .z("green_location")
        .u16(7)
        .u32(2)
        .u8(1)
        .z("hint")
        .z("ui_icons")
        .f(1.0)
        .f(2.0)
        .f(3.0)
        .f(4.0)
        .z("art")
        .u32(1)
        .z("ic")
        .u32(2)
        .z("if1")
        .z("if2")
        .u32(0)
        .u32(1)
        .z("isf");
    if with_functions {
        b.u8(1).u32(1).z("fc").u32(0).u32(1).z("fcc").u32(0)
    } else {
        b.u8(0)
    }
}

fn task() -> Task {
    Task {
        id: "esc_task".into(),
        received: 100,
        finished: 200,
        third_time: 300,
        title: "title".into(),
        objectives: vec![objective(false), objective(true)],
    }
}

fn task_bytes(b: Bytes) -> Bytes {
    let b = b.z("esc_task").u64(100).u64(200).u64(300).z("title").u32(2);
    objective_bytes(objective_bytes(b, false), true)
}

fn statistics() -> Statistics {
    Statistics {
        details: vec![StatisticsDetail {
            key: "kills".into(),
            values: [3, 4],
            last: Some("last".into()),
        }],
        section_key: SectionKey::Key("section".into()),
    }
}

fn location(object_id: u16, flags: u32) -> MapLocation {
    MapLocation {
        object_id,
        location_type: "blue_location".into(),
        state_object_id: object_id,
        hint: "spot".into(),
        flags,
    }
}

/// Every part non-empty, two objects in the first part.
fn full() -> Registries {
    Registries {
        info_portions: [
            (
                0,
                vec![InfoPortion {
                    id: "storyline_actor_start".into(),
                    received: 63_471_533_400_000,
                }],
            ),
            (5, vec![]),
        ]
        .into(),
        relations: [(
            0,
            Relations {
                personal: vec![(5, -100)],
                community: vec![(2, 300)],
            },
        )]
        .into(),
        talk_contacts: [(
            0,
            vec![TalkContact {
                time: 9,
                object_id: NONE,
            }],
        )]
        .into(),
        articles: [(
            0,
            vec![Article {
                received: 8,
                id: "article".into(),
                read: 1,
                article_type: 2,
            }],
        )]
        .into(),
        news: [(
            0,
            vec![News {
                news_type: 1,
                text: "news".into(),
                time: 7,
                texture: "ui_iconsTotal".into(),
                texture_rectangle: [0.0, 0.5, 83.0, 47.0],
            }],
        )]
        .into(),
        named_counters: [("counter".into(), -2)].into(),
        map_locations: [(0, vec![location(3, 0x01), location(4, 0x02)])].into(),
        tasks: [(0, vec![task()])].into(),
        active_task: ActiveTask {
            id: "esc_task".into(),
            objective: 1,
        },
        statistics: vec![(0, vec![statistics()])],
    }
}

/// [`full`]'s bytes, built from section 9's table.
fn full_bytes() -> Vec<u8> {
    let b = Bytes::default()
        // 1: info portions.
        .u32(2)
        .u16(0)
        .u32(1)
        .z("storyline_actor_start")
        .u64(63_471_533_400_000)
        .u16(5)
        .u32(0)
        // 2: relations.
        .u32(1)
        .u16(0)
        .u32(1)
        .u16(5)
        .s32(-100)
        .u32(1)
        .s32(2)
        .s32(300)
        // 3: talk contacts, 16 bytes each.
        .u32(1)
        .u16(0)
        .u32(1)
        .u64(9)
        .u16(0xFFFF)
        .raw(&[0; 6])
        // 4: articles.
        .u32(1)
        .u16(0)
        .u32(1)
        .u64(8)
        .z("article")
        .u8(1)
        .u32(2)
        // 5: news.
        .u32(1)
        .u16(0)
        .u32(1)
        .u32(1)
        .z("news")
        .u64(7)
        .z("ui_iconsTotal")
        .f(0.0)
        .f(0.5)
        .f(83.0)
        .f(47.0)
        // 6: named counters.
        .u32(1)
        .z("counter")
        .s32(-2)
        // 7: map locations: only the one with bit 0x01.
        .u32(1)
        .u16(0)
        .u32(1)
        .u16(3)
        .z("blue_location")
        .u8(0)
        .u16(3)
        .z("spot")
        .u32(0x01)
        // 8: tasks.
        .u32(1)
        .u16(0)
        .u32(1);
    task_bytes(b)
        // The active task.
        .z("esc_task")
        .u16(1)
        // 9: statistics.
        .u32(1)
        .u16(0)
        .u32(1)
        .u32(1)
        .z("kills")
        .u32(3)
        .u32(4)
        .z("last")
        .z("section")
        .0
}

#[test]
fn every_part_matches_hand_built_bytes() {
    let bytes = full().write(SIMULATION_VERSION).unwrap();
    assert_eq!(bytes, full_bytes());
    // Read back, the unflagged location is not there.
    let mut expected = full();
    expected.map_locations.get_mut(&0).unwrap().pop();
    assert_eq!(
        Registries::read(&bytes, SIMULATION_VERSION).unwrap(),
        expected
    );
}

#[test]
fn empty_registries() {
    // Every count 0, the active task empty with index 0xFFFF (section 11.3).
    let bytes = Registries::default().write(SIMULATION_VERSION).unwrap();
    let expected = Bytes::default().raw(&[0; 32]).u8(0).u16(0xFFFF).u32(0).0;
    assert_eq!(bytes, expected);
    assert_eq!(
        Registries::read(&bytes, SIMULATION_VERSION).unwrap(),
        Registries::default()
    );
}

/// Each part alone round-trips.
#[test]
fn each_part_round_trips() {
    let full = full();
    let mut expected = full.clone();
    expected.map_locations.get_mut(&0).unwrap().pop();
    let parts: [fn(&mut Registries, &Registries); 10] = [
        |r, f| r.info_portions = f.info_portions.clone(),
        |r, f| r.relations = f.relations.clone(),
        |r, f| r.talk_contacts = f.talk_contacts.clone(),
        |r, f| r.articles = f.articles.clone(),
        |r, f| r.news = f.news.clone(),
        |r, f| r.named_counters = f.named_counters.clone(),
        |r, f| r.map_locations = f.map_locations.clone(),
        |r, f| r.tasks = f.tasks.clone(),
        |r, f| r.active_task = f.active_task.clone(),
        |r, f| r.statistics = f.statistics.clone(),
    ];
    for (i, set) in parts.iter().enumerate() {
        let mut part = Registries::default();
        set(&mut part, &expected);
        assert_ne!(part, Registries::default(), "part {i}");
        let bytes = part.write(SIMULATION_VERSION).unwrap();
        assert_eq!(
            Registries::read(&bytes, SIMULATION_VERSION).unwrap(),
            part,
            "part {i}"
        );
    }
}

/// Per-object entries are read into a map ordered by object id, a
/// repeated id's first entry kept and the later one read and dropped, and
/// written in increasing id (section 9, On load).
#[test]
fn objects_by_id_first_kept() {
    let portion = |id: &str| InfoPortion {
        id: id.into(),
        received: 1,
    };
    let bytes = Bytes::default()
        .u32(3)
        .u16(9)
        .u32(0)
        .u16(2)
        .u32(1)
        .z("first")
        .u64(1)
        .u16(2)
        .u32(1)
        .z("second")
        .u64(1)
        .raw(&[0; 28])
        .u8(0)
        .u16(0xFFFF)
        .u32(0)
        .0;
    let read = Registries::read(&bytes, SIMULATION_VERSION).unwrap();
    assert_eq!(
        read.info_portions,
        [(2, vec![portion("first")]), (9, vec![])].into()
    );
    let written = read.write(SIMULATION_VERSION).unwrap();
    let head = Bytes::default()
        .u32(2)
        .u16(2)
        .u32(1)
        .z("first")
        .u64(1)
        .u16(9)
        .u32(0)
        .0;
    assert_eq!(written[..head.len()], head);
}

/// Part 6 in any order is read, a repeated name's first entry kept; it is
/// written in increasing byte order of the names (section 9, Order of part
/// 6).
#[test]
fn named_counters_by_name_first_kept() {
    let bytes = Bytes::default()
        .raw(&[0; 20])
        .u32(3)
        .z("esc_wolf")
        .s32(1)
        .z("bar_barman")
        .s32(1)
        .z("esc_wolf")
        .s32(7)
        .raw(&[0; 8])
        .u8(0)
        .u16(0xFFFF)
        .u32(0)
        .0;
    let read = Registries::read(&bytes, SIMULATION_VERSION).unwrap();
    assert_eq!(
        read.named_counters,
        [("bar_barman".into(), 1), ("esc_wolf".into(), 1)].into()
    );
    let written = read.write(SIMULATION_VERSION).unwrap();
    let part = Bytes::default()
        .raw(&[0; 20])
        .u32(2)
        .z("bar_barman")
        .s32(1)
        .z("esc_wolf")
        .s32(1)
        .0;
    assert_eq!(written[..part.len()], part);
}

/// Only map locations with flag bit 0x01 are written and counted; an object
/// whose locations are all unflagged keeps its entry with count 0.
#[test]
fn map_locations_with_bit_0x01_only() {
    let r = Registries {
        map_locations: [
            (1, vec![location(1, 0x02), location(2, 0x03)]),
            (2, vec![location(3, 0x00)]),
        ]
        .into(),
        ..Default::default()
    };
    let read = Registries::read(&r.write(SIMULATION_VERSION).unwrap(), SIMULATION_VERSION)
        .unwrap()
        .map_locations;
    assert_eq!(read, [(1, vec![location(2, 0x03)]), (2, vec![])].into());
    // The byte after the location type: written 0, and another value read
    // and ignored (section 9, On load).
    let bytes = r.write(SIMULATION_VERSION).unwrap();
    let at = 4 * 6 + 4 + 2 + 4 + 2 + "blue_location".len() + 1;
    assert_eq!(bytes[at], 0);
    let mut other = bytes.clone();
    other[at] = 1;
    let read = Registries::read(&other, SIMULATION_VERSION).unwrap();
    assert_eq!(read.write(SIMULATION_VERSION).unwrap(), bytes);
}

/// The talk contact's 6 padding bytes are not read and are written as 0.
#[test]
fn talk_contact_padding() {
    let r = Registries {
        talk_contacts: full().talk_contacts,
        ..Default::default()
    };
    let mut bytes = r.write(SIMULATION_VERSION).unwrap();
    let padding = 4 * 2 + 4 + 2 + 4 + 8 + 2;
    assert_eq!(bytes[padding..padding + 6], [0; 6]);
    bytes[padding..padding + 6].copy_from_slice(b"abcdef");
    assert_eq!(Registries::read(&bytes, SIMULATION_VERSION).unwrap(), r);
}

/// Task record (section 9.8): the state written twice, the function lists
/// only with "has functions".
#[test]
fn task_record() {
    let mut w = Writer::new();
    task().write(&mut w).unwrap();
    assert_eq!(w.data, task_bytes(Bytes::default()).0);
    let mut r = Reader::new(&w.data);
    assert_eq!(Task::read(&mut r).unwrap(), task());
    assert!(r.is_empty());

    // Differing state fields: the second one's value is kept, and written
    // to both (9.8, On load).
    let mut other = w.data.clone();
    let first_state = "esc_task".len() + 1 + 24 + "title".len() + 1 + 4 + 4;
    let second_state = first_state + 4 + 5 + 15 + 2;
    assert_eq!(other[first_state..first_state + 4], 2u32.to_le_bytes());
    assert_eq!(other[second_state..second_state + 4], 2u32.to_le_bytes());
    other[first_state] = 5;
    other[second_state] = 3;
    let read = Task::read(&mut Reader::new(&other)).unwrap();
    assert_eq!(read.objectives[0].state, 3);
    let mut w = Writer::new();
    read.write(&mut w).unwrap();
    other[first_state] = 3;
    assert_eq!(w.data, other);

    // "Has functions" of any non-zero value with all four lists empty:
    // four empty lists read; the next write gives 0 and no lists (9.8).
    let plain = {
        let mut w = Writer::new();
        let mut t = task();
        t.objectives.truncate(1);
        t.write(&mut w).unwrap();
        w.data
    };
    let mut flagged = plain[..plain.len() - 1].to_vec();
    flagged.push(7);
    flagged.extend([0; 16]);
    let read = Task::read(&mut Reader::new(&flagged)).unwrap();
    assert_eq!(read.objectives, [objective(false)]);
    let mut w = Writer::new();
    read.write(&mut w).unwrap();
    assert_eq!(w.data, plain);
}

/// Statistics record (section 9.10) by simulation header version: 3 and
/// above read every field; 2 reads neither detail's last string, and a
/// `u32` legacy code in place of the section key.
#[test]
fn statistics_by_version() {
    let bytes = |v: u32, s: &Statistics| {
        let mut w = Writer::new();
        s.write(&mut w, v).map(|()| w.data)
    };
    let three = bytes(3, &statistics()).unwrap();
    assert_eq!(
        three,
        Bytes::default()
            .u32(1)
            .z("kills")
            .u32(3)
            .u32(4)
            .z("last")
            .z("section")
            .0
    );
    assert_eq!(
        Statistics::read(&mut Reader::new(&three), 4).unwrap(),
        statistics()
    );

    let two = Bytes::default()
        .u32(1)
        .z("kills")
        .u32(3)
        .u32(4)
        .u32(0x1234)
        .0;
    let read = Statistics::read(&mut Reader::new(&two), 2).unwrap();
    assert_eq!(
        read,
        Statistics {
            details: vec![StatisticsDetail {
                key: "kills".into(),
                values: [3, 4],
                last: None,
            }],
            section_key: SectionKey::LegacyCode(0x1234),
        }
    );
    assert_eq!(bytes(2, &read).unwrap(), two);
    // A record that does not fit the version is not written.
    assert!(bytes(3, &read).is_err());
    assert!(bytes(2, &statistics()).is_err());
}

#[test]
fn truncated_parts_are_errors() {
    let bytes = full_bytes();
    for len in [0, 3, 10, bytes.len() / 2, bytes.len() - 1] {
        assert!(
            Registries::read(&bytes[..len], SIMULATION_VERSION).is_err(),
            "{len}"
        );
    }
}
