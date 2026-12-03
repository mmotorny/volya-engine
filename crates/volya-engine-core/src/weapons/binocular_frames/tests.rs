// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/hud-binocular-frames.md on synthetic keys and creatures.

use std::collections::BTreeMap;

use super::*;
use volya_engine_formats::ltx;

const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn keys() -> FrameKeys {
    FrameKeys {
        speed: 4.0,
        color: [0.7, 0.7, 0.7, 1.0],
        found_sound: "found".into(),
    }
}

/// A box whose identity projection is UI rectangle `[l, t, r, b]`.
fn body([l, t, r, b]: [f32; 4]) -> Body {
    Body {
        transform: IDENTITY,
        min: [l / 512.0 - 1.0, 1.0 - b / 384.0, 0.5],
        max: [r / 512.0 - 1.0, 1.0 - t / 384.0, 0.5],
    }
}

#[derive(Default)]
struct World {
    seen: Vec<u16>,
    bodies: BTreeMap<u16, Body>,
    relations: BTreeMap<u16, Relation>,
}

impl Targets for World {
    fn seen(&mut self) -> Vec<u16> {
        self.seen.clone()
    }
    fn body(&mut self, id: u16) -> Option<Body> {
        self.bodies.get(&id).copied()
    }
    fn relation(&mut self, id: u16) -> Result<Option<Relation>, String> {
        Ok(self.relations.get(&id).copied())
    }
}

#[test]
fn the_keys_are_read_with_vision_present() {
    let config = ltx::parse(
        b"[on]\nvision_present = true\nvis_frame_speed = 4\nvis_frame_color = 0.7, 0.7, 0.7, 1.0\n\
          found_snd = detectors\\beep\n[off]\nvision_present = false\n[none]\n\
          [short]\nvision_present = true\nvis_frame_speed = 4\n",
    )
    .unwrap();
    let on = FrameKeys::read(config.section("on").unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(on.speed, 4.0);
    assert_eq!(on.found_sound, "detectors\\beep");
    assert_eq!(
        FrameKeys::read(config.section("off").unwrap()).unwrap(),
        None
    );
    for missing in ["none", "short"] {
        assert!(FrameKeys::read(config.section(missing).unwrap()).is_err());
    }
}

/// 3: 0.7 × 255 = 178.49998 → 178; alpha 0x80; components kept within
/// 0 … 255.
#[test]
fn the_made_colour() {
    assert_eq!(keys().made_color(), 0x80B2_B2B2);
    let k = FrameKeys {
        color: [2.0, -1.0, 1.0, 0.0],
        ..keys()
    };
    assert_eq!(k.made_color(), 0x80FF_00FF);
}

/// 6: the worked example at 60 frames per second.
#[test]
fn a_frame_homes_and_locks() {
    let mut world = World {
        seen: vec![7],
        ..World::default()
    };
    world.bodies.insert(7, body([480.0, 300.0, 544.0, 460.0]));
    world.relations.insert(7, Relation::Friend);
    let mut set = FrameSet::new(keys());
    let dt = 1.0 / 60.0;
    assert!(set.update(&mut world, &IDENTITY, dt).unwrap());
    let f = &set.frames[0];
    assert_eq!(f.color, 0x80B2_B2B2);
    let expected = [32.0, 20.0, 992.0, 747.467];
    for (v, e) in f.rect.iter().zip(expected) {
        assert!((v - e).abs() < 1e-3, "{:?}", f.rect);
    }
    let mut locked_at = None;
    for n in 2..=100 {
        assert!(!set.update(&mut world, &IDENTITY, dt).unwrap());
        if locked_at.is_none() && set.frames[0].locked {
            locked_at = Some(n);
        }
    }
    assert_eq!(locked_at, Some(80));
    let f = &set.frames[0];
    assert_eq!(f.color, FRIEND);
    let at: Vec<_> = f.corners().iter().map(|c| c.position).collect();
    let expected = [
        (482.0, 302.0),
        (482.0, 446.0),
        (530.0, 302.0),
        (530.0, 446.0),
    ];
    for (a, e) in at.iter().zip(expected) {
        assert!(
            (a.0 - e.0).abs() < 1e-3 && (a.1 - e.1).abs() < 1e-3,
            "{at:?}"
        );
    }
    let rects: Vec<_> = f.corners().iter().map(|c| c.texture_rect).collect();
    assert_eq!(rects, [(0.0, 0.0), (0.0, 16.0), (16.0, 0.0), (16.0, 16.0)]);
}

/// 4.4: a monster's frame locks opaque in the made colour; the
/// relations' colours.
#[test]
fn the_lock_colours() {
    let mut world = World {
        seen: vec![1],
        ..World::default()
    };
    world.bodies.insert(1, body([100.0, 100.0, 200.0, 200.0]));
    let mut set = FrameSet::new(keys());
    // dt_f · s = 1: the rectangle jumps to its target at once.
    set.update(&mut world, &IDENTITY, 0.25).unwrap();
    assert!(set.frames[0].locked);
    assert_eq!(set.frames[0].color, 0xFFB2_B2B2);
    assert_eq!(
        [Relation::Friend, Relation::Neutral, Relation::Enemy].map(Relation::color),
        [0xFF00_FF00, 0xFFFF_FF80, 0xFFFF_0000]
    );
}

/// 4.3 step 3: a box off the screen or covering all of it leaves the frame
/// not drawn and unmoved; a locked frame takes its target at once.
#[test]
fn off_screen_and_covering_boxes_are_not_drawn() {
    let mut world = World {
        seen: vec![1],
        ..World::default()
    };
    world.bodies.insert(1, body([1100.0, 100.0, 1200.0, 200.0]));
    let mut set = FrameSet::new(keys());
    set.update(&mut world, &IDENTITY, 0.1).unwrap();
    assert!(!set.frames[0].drawn());
    assert_eq!(set.frames[0].rect, [0.0, 0.0, 1024.0, 768.0]);
    assert_eq!(set.corners().count(), 0);
    world.bodies.insert(1, body([-10.0, -10.0, 1100.0, 800.0]));
    set.update(&mut world, &IDENTITY, 0.1).unwrap();
    assert!(!set.frames[0].drawn());
    // Kept while seen; no body: not drawn either.
    world.bodies.clear();
    set.update(&mut world, &IDENTITY, 0.1).unwrap();
    assert_eq!(set.frames.len(), 1);
    assert!(!set.frames[0].drawn());
    world.bodies.insert(1, body([100.0, 100.0, 200.0, 200.0]));
    set.update(&mut world, &IDENTITY, 0.25).unwrap();
    assert!(set.frames[0].locked && set.frames[0].drawn());
    world.bodies.insert(1, body([300.0, 96.0, 400.0, 192.0]));
    set.update(&mut world, &IDENTITY, 0.0).unwrap();
    assert_eq!(set.frames[0].rect, [300.0, 96.0, 400.0, 192.0]);
    assert_eq!(set.corners().count(), 4);
}

/// 4.2: a frame lost is deleted only while every frame after it is lost
/// too; a lost frame left in place follows its creature; a creature seen
/// again keeps its frame without a new find.
#[test]
fn lost_frames_go_from_the_end() {
    let mut world = World {
        seen: vec![1, 2],
        ..World::default()
    };
    for id in [1, 2] {
        world.bodies.insert(id, body([100.0, 100.0, 200.0, 200.0]));
    }
    let mut set = FrameSet::new(keys());
    assert!(set.update(&mut world, &IDENTITY, 0.1).unwrap());
    assert_eq!(set.frames.len(), 2);
    // Creature 1 unseen: its frame stays (frame 2 after it is not lost),
    // and its update marks it drawn again.
    world.seen = vec![2];
    assert!(!set.update(&mut world, &IDENTITY, 0.1).unwrap());
    let ids: Vec<_> = set.frames.iter().map(|f| f.creature).collect();
    assert_eq!(ids, [1, 2]);
    assert!(set.frames[0].drawn());
    // Creature 2 unseen: the last frame goes, then frame 1 (lost too).
    world.seen = vec![];
    set.update(&mut world, &IDENTITY, 0.1).unwrap();
    assert!(set.frames.is_empty());
    world.seen = vec![1];
    assert!(set.update(&mut world, &IDENTITY, 0.1).unwrap());
}

#[test]
fn projected_boxes_use_the_transform_and_divide_by_w() {
    let mut b = body([0.0; 4]);
    b.min = [-1.0, -2.0, 0.0];
    b.max = [1.0, 2.0, 0.0];
    // Moved by 1 along x, and w = 2 everywhere.
    b.transform[3] = [1.0, 0.0, 0.0, 1.0];
    let mut vp = IDENTITY;
    vp[3][3] = 2.0;
    assert_eq!(projected_box(&b, &vp), [0.0, 1.0, -1.0, 1.0]);
}
