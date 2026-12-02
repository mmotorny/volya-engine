// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;

const VOLUME: CollideVolume = CollideVolume {
    min: 0.1,
    max: 200.0,
};

const LISTS: PairLists = PairLists {
    marks: 2,
    sounds: 3,
    particles: 4,
};

fn strike(routine: Routine, s: f32, pass_through: bool) -> Strike {
    Strike {
        routine,
        strength: s,
        position: [1.0, 2.0, 3.0],
        direction: [0.0, 1.0, 0.0],
        triangle: 7,
        triangle_material: 1,
        geometry_material: 2,
        pass_through,
    }
}

fn counter() -> impl FnMut() -> u32 {
    let mut k = 0;
    move || {
        k += 1;
        k
    }
}

fn close(a: f32, b: f32, eps: f32) {
    assert!((a - b).abs() < eps, "{a} vs {b}");
}

#[test]
fn strength_of_a_ten_kilogram_element() {
    // Section 3: 10 kg straight on at 5 m/s: s = 15.81, volume 0.311.
    let s = strength(10.0, [0.0, -1.0, 0.0], [0.0, -5.0, 0.0]);
    close(s, 15.81, 0.01);
    close(
        VOLUME.volume(s, Routine::Shell.thresholds().sound),
        0.311,
        0.001,
    );
    // A sound above 3.162 m/s, particles above 4.743, a mark above 9.487.
    let t = Routine::Shell.thresholds();
    close(t.sound / 10f32.sqrt(), 3.162, 0.001);
    close(t.particles / 10f32.sqrt(), 4.743, 0.001);
    close(t.mark / 10f32.sqrt(), 9.487, 0.001);
}

#[test]
fn the_player_landing() {
    // Section 3: 80 kg at 5 m/s: volume 0.697; a sound above 2.236 m/s,
    // particles above 6.708, a mark above 11.18.
    let t = Routine::Creature.thresholds();
    let s = strength(80.0, [0.0, 1.0, 0.0], [0.0, -5.0, 0.0]);
    close(VOLUME.volume(s, t.sound), 0.697, 0.001);
    close(t.sound / 80f32.sqrt(), 2.236, 0.001);
    close(t.particles / 80f32.sqrt(), 6.708, 0.001);
    close(t.mark / 80f32.sqrt(), 11.18, 0.01);
}

#[test]
fn velocity_at_a_point_adds_the_turn() {
    // 2.1, item 2: linear and angular together.
    let v = velocity_at(
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 2.0],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    );
    assert_eq!(v, [1.0, 2.0, 0.0]);
}

#[test]
fn the_volume_reaches_max_at_fifteen_thousand_less_the_threshold() {
    // 2.3: the formula's own value (the derived 15,000 is disputed).
    close(VOLUME.volume(14_990.0, 10.0), 200.0, 0.01);
    close(VOLUME.volume(14_980.0, 20.0), 200.0, 0.01);
    // No upper limit.
    assert!(VOLUME.volume(30_000.0, 10.0) > 200.0);
}

#[test]
fn without_a_pair_nothing_happens() {
    // 2.1, item 4.
    let e = effects(
        &strike(Routine::Shell, 1000.0, false),
        0.0,
        None,
        &VOLUME,
        &mut counter(),
    );
    assert_eq!(e, Effects::default());
}

#[test]
fn every_effect_above_its_threshold_draws_in_order() {
    // 2.2, 2.3, 2.5: the mark, the sound, the particles, each a random
    // item r mod n.
    let s = strike(Routine::Shell, 31.0, false);
    let e = effects(&s, 100.0, Some((5, LISTS)), &VOLUME, &mut counter());
    assert_eq!(
        e.mark,
        Some(Queued::Mark {
            pair: 5,
            item: 1,
            triangle: 7,
            position: [1.0, 2.0, 3.0]
        })
    );
    let sound = e.sound.unwrap();
    assert_eq!((sound.pair, sound.item), (5, 2));
    close(sound.volume, VOLUME.volume(31.0, 10.0), 1e-6);
    assert_eq!(
        e.particles,
        Some(Queued::Particles {
            pair: 5,
            item: 3,
            position: [1.0, 2.0, 3.0],
            direction: [0.0, 1.0, 0.0]
        })
    );
    assert!(!e.ask_holder);
}

#[test]
fn thresholds_are_strict() {
    // K2: s equal to a threshold makes nothing.
    let e = effects(
        &strike(Routine::Shell, 10.0, false),
        0.0,
        Some((0, LISTS)),
        &VOLUME,
        &mut counter(),
    );
    assert_eq!(e, Effects::default());
    let e = effects(
        &strike(Routine::Creature, 20.0, false),
        0.0,
        Some((0, LISTS)),
        &VOLUME,
        &mut counter(),
    );
    assert_eq!(e.sound, None);
    let e = effects(
        &strike(Routine::Creature, 20.5, false),
        0.0,
        Some((0, LISTS)),
        &VOLUME,
        &mut counter(),
    );
    assert!(e.sound.is_some() && e.particles.is_none() && e.mark.is_none());
}

#[test]
fn far_contacts_make_only_marks() {
    // 2.1: sound and particles below 4,900 (70 m); the mark at any
    // distance.
    let s = strike(Routine::Shell, 1000.0, false);
    let e = effects(&s, 4_900.0, Some((0, LISTS)), &VOLUME, &mut counter());
    assert!(e.mark.is_some() && e.sound.is_none() && e.particles.is_none());
}

#[test]
fn empty_lists_draw_nothing() {
    let mut draws = 0;
    let mut r = || {
        draws += 1;
        0
    };
    let s = strike(Routine::Shell, 1000.0, false);
    let e = effects(&s, 0.0, Some((0, PairLists::default())), &VOLUME, &mut r);
    assert_eq!(e, Effects::default());
    assert_eq!(draws, 0);
}

#[test]
fn a_pass_through_triangle_asks_the_holder_at_any_strength() {
    // 2.4: no collide sound; the holder is asked, with any s, while the
    // pair's sound list is not empty and the contact near.
    let s = strike(Routine::Shell, 0.0, true);
    let e = effects(&s, 0.0, Some((0, LISTS)), &VOLUME, &mut counter());
    assert!(e.ask_holder && e.sound.is_none());
    let e = effects(&s, 5_000.0, Some((0, LISTS)), &VOLUME, &mut counter());
    assert!(!e.ask_holder);
    // The mark and particles still follow their thresholds.
    let s = strike(Routine::Shell, 100.0, true);
    let e = effects(&s, 0.0, Some((0, LISTS)), &VOLUME, &mut counter());
    assert!(e.ask_holder && e.mark.is_some() && e.particles.is_some());
}

#[test]
fn the_holder_plays_when_idle_and_moving() {
    let moving = Holder {
        idle: true,
        speed_squared: 0.02,
    };
    assert_eq!(holder_sound(moving, 3, &mut counter()), Some(1));
    let slow = Holder {
        speed_squared: 0.01,
        ..moving
    };
    assert_eq!(holder_sound(slow, 3, &mut counter()), None);
    let busy = Holder {
        idle: false,
        ..moving
    };
    assert_eq!(holder_sound(busy, 3, &mut counter()), None);
}

#[test]
fn the_queue_runs_once() {
    // 2.6.
    let mut q = Queue::default();
    let m = Queued::Mark {
        pair: 0,
        item: 0,
        triangle: 0,
        position: [0.0; 3],
    };
    q.push(m);
    assert_eq!(q.run().collect::<Vec<_>>(), vec![m]);
    assert!(q.is_empty());
}

#[test]
fn the_wooden_box_lands() {
    // Section 7: 50 kg at 10 m/s: s = 70.7, volume 1.04.
    let s = strength(50.0, [0.0, 1.0, 0.0], [0.0, -10.0, 0.0]);
    close(s, 70.71, 0.01);
    close(
        VOLUME.volume(s, Routine::Shell.thresholds().sound),
        1.04,
        0.01,
    );
}
