// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::collections::BTreeMap;

use super::*;

fn config(text: &str) -> Config {
    volya_engine_formats::ltx::parse(text.as_bytes()).unwrap()
}

/// A synthetic object.
#[derive(Clone, Copy)]
struct Obj {
    position: [f32; 3],
    /// The bounding-sphere radius.
    radius: f32,
    /// `None`: not a living object.
    health: Option<f32>,
    /// Whether it passes the contact test.
    passes: bool,
}

#[derive(Default)]
struct World {
    controlled: Option<u16>,
    objects: BTreeMap<u16, Obj>,
}

impl World {
    fn add(&mut self, id: u16, x: f32, health: f32) {
        self.objects.insert(
            id,
            Obj {
                position: [x, 0.0, 0.0],
                radius: 0.0,
                health: Some(health),
                passes: true,
            },
        );
    }
}

impl ContactWorld for World {
    fn controlled(&self) -> Option<u16> {
        self.controlled
    }

    fn position(&self, id: u16) -> Option<[f32; 3]> {
        self.objects.get(&id).map(|o| o.position)
    }

    fn health(&self, id: u16) -> Option<f32> {
        self.objects.get(&id).and_then(|o| o.health)
    }

    fn found(&self, q: [f32; 3], rho: f32) -> Vec<u16> {
        (self.objects.iter())
            .filter(|(_, o)| crate::detector::in_range(q, o.position, o.radius, rho))
            .map(|(&id, _)| id)
            .collect()
    }

    fn passes(&self, id: u16, _: u16) -> bool {
        self.objects.get(&id).is_some_and(|o| o.passes)
    }
}

const PLAYER: u16 = 0;
const PDA: u16 = 100;

/// The player at the origin, controlled, alive, carrying its own PDA (on).
fn carried() -> (World, Pda) {
    let mut world = World {
        controlled: Some(PLAYER),
        ..World::default()
    };
    world.add(PLAYER, 0.0, 1.0);
    // The player fails the contact test of its own PDA (3.4 test 2).
    world.objects.get_mut(&PLAYER).unwrap().passes = false;
    let mut pda = Pda::new(PDA, 50.0);
    pda.came_into_level(PLAYER);
    pda.set_parent(PLAYER);
    (world, pda)
}

fn new(contact: u16) -> Report {
    Report::New {
        contact,
        alive: true,
    }
}

fn update(pda: &mut Pda, world: &World, clock: u32) -> Vec<Report> {
    let mut out = Vec::new();
    pda.scheduled(clock, pda.position, world, &mut out);
    out
}

#[test]
fn the_radius_is_a_required_float() {
    let system = config("[device_pda]\nclass = D_PDA\nradius = 50\nslot = 7\n[bad]\nslot = 7\n");
    assert_eq!(contact_radius(&system, "device_pda").unwrap(), 50.0);
    assert!(contact_radius(&system, "bad").is_err());
    assert!(is_pda("D_PDA") && !is_pda("D_SIMDET"));
}

#[test]
fn the_new_contact_list_ends_at_the_first_missing_key() {
    let system = config(
        "[maingame_ui]\nsnd_new_contact = detectors\\contact_1\n\
         snd_new_contact1 = detectors\\contact_8\nsnd_new_contact3 = x\n",
    );
    let list = new_contact_list(&system).unwrap();
    let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["detectors\\contact_1", "detectors\\contact_8"]);
    assert!(list.iter().all(|s| s.volume == 1.0 && s.delay == 0.0));
    // 2.2: a missing first key is an empty list, an assertion failure.
    assert!(new_contact_list(&config("[maingame_ui]\nsnd_new_contact1 = x\n")).is_err());
    assert!(new_contact_list(&config("[other]\n")).is_err());
}

#[test]
fn it_is_on_only_with_its_original_owner_as_parent() {
    let mut pda = Pda::new(PDA, 50.0);
    assert!(!pda.on);
    assert_eq!(pda.original_owner, NO_OWNER);
    pda.came_into_level(7);
    pda.set_parent(PLAYER);
    assert!(!pda.on, "another parent leaves it off");
    pda.lose_parent();
    pda.set_parent(7);
    assert!(pda.on);
    pda.set_parent(PLAYER);
    assert!(pda.on, "another parent leaves it as it is");
    pda.lose_parent();
    assert!(!pda.on && pda.parent.is_none());
}

#[test]
fn new_contacts_are_reported_in_range_and_gone_out_of_it() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    world.add(2, 49.0, 1.0);
    world.add(3, 51.0, 1.0);
    assert_eq!(update(&mut pda, &world, 0), [new(1), new(2)]);
    assert_eq!(pda.contacts, [1, 2]);
    // Not due yet: nothing changes.
    world.objects.get_mut(&3).unwrap().position = [5.0, 0.0, 0.0];
    assert!(update(&mut pda, &world, 1).is_empty());
    world.objects.get_mut(&1).unwrap().position = [60.0, 0.0, 0.0];
    assert_eq!(update(&mut pda, &world, 1000), [new(3), Report::Gone(1)]);
    assert_eq!(pda.contacts, [2, 3]);
}

#[test]
fn a_contact_that_no_longer_passes_is_gone() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    update(&mut pda, &world, 0);
    world.objects.get_mut(&1).unwrap().passes = false;
    assert_eq!(update(&mut pda, &world, 1000), [Report::Gone(1)]);
    assert!(pda.contacts.is_empty());
}

#[test]
fn the_bounding_radius_counts() {
    let (mut world, mut pda) = carried();
    world.add(1, 51.0, 1.0);
    world.objects.get_mut(&1).unwrap().radius = 1.5;
    assert_eq!(update(&mut pda, &world, 0), [new(1)]);
}

#[test]
fn dead_contacts_stay_contacts_but_leave_the_living_list() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    world.add(2, 20.0, 0.0);
    // A dead character in range is a contact (3.4), reported not alive
    // (4.1 step 1).
    assert_eq!(
        update(&mut pda, &world, 0),
        [
            new(1),
            Report::New {
                contact: 2,
                alive: false
            }
        ]
    );
    assert_eq!(pda.living, [1]);
    // A contact that dies makes no report; the living list drops it.
    world.objects.get_mut(&1).unwrap().health = Some(0.0);
    assert!(update(&mut pda, &world, 1000).is_empty());
    assert_eq!(pda.contacts, [1, 2]);
    assert!(pda.living.is_empty());
}

#[test]
fn no_range_test_unless_carried_by_the_controlled_object() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    world.controlled = Some(9);
    assert!(update(&mut pda, &world, 0).is_empty());
    assert!(pda.on && pda.contacts.is_empty());
    world.controlled = None;
    assert!(update(&mut pda, &world, 1000).is_empty());
    // Off: no range test.
    world.controlled = Some(PLAYER);
    pda.on = false;
    assert!(update(&mut pda, &world, 2000).is_empty());
}

#[test]
fn a_dead_parent_switches_it_off() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    world.objects.get_mut(&PLAYER).unwrap().health = Some(0.0);
    assert!(update(&mut pda, &world, 0).is_empty());
    assert!(!pda.on);
    // Alive again, it stays off.
    world.objects.get_mut(&PLAYER).unwrap().health = Some(1.0);
    assert!(update(&mut pda, &world, 1000).is_empty());
}

#[test]
fn it_follows_its_parent_and_keeps_its_list_without_one() {
    let (mut world, mut pda) = carried();
    world.add(1, 10.0, 1.0);
    world.objects.get_mut(&PLAYER).unwrap().position = [3.0, 4.0, 5.0];
    update(&mut pda, &world, 0);
    assert_eq!(pda.position, [3.0, 4.0, 5.0]);
    pda.lose_parent();
    world.objects.get_mut(&1).unwrap().position = [90.0, 0.0, 0.0];
    assert!(update(&mut pda, &world, 1000).is_empty());
    assert_eq!(pda.contacts, [1]);
    // Leaving the level empties both lists.
    pda.leave_level(&world);
    assert!(!pda.on && pda.contacts.is_empty() && pda.living.is_empty());
}

#[test]
fn the_schedule_is_the_general_one() {
    let (mut world, mut pda) = carried();
    update(&mut pda, &world, 0);
    world.add(1, 10.0, 1.0);
    // At the camera: the shortest interval, 30 ms.
    assert!(update(&mut pda, &world, 29).is_empty());
    assert_eq!(update(&mut pda, &world, 30), [new(1)]);
}

/// A sound of 115 ms at 44,100 Hz.
fn sound(name: &str) -> crate::sound::Sound {
    crate::sound::Sound {
        name: name.into(),
        path: format!("gamedata\\sounds\\{name}.ogg"),
        params: volya_engine_formats::sound_params::SoundParams {
            min_distance: 1.0,
            max_distance: 300.0,
            base_volume: 1.0,
            ai_sound_type: 0,
            max_ai_distance: 25.0,
        },
        samples: 5_097,
    }
}

#[test]
fn each_new_contact_sound_cuts_off_the_one_before() {
    use crate::detector::{create_list, play_list};
    use crate::sound::system::{Phase, SoundSystem};
    let system_config = config(
        "[maingame_ui]\nsnd_new_contact = detectors\\contact_1\n\
         snd_new_contact1 = detectors\\contact_8\n",
    );
    let names = ["detectors\\contact_1", "detectors\\contact_8"];
    let mut s = SoundSystem::new(16);
    for name in names {
        s.preload(sound(name));
    }
    let tree = crate::vfs::db::DbVfs::<std::io::Empty>::new();
    let list = new_contact_list(&system_config).unwrap();
    let list = create_list(&mut s, &tree, &Default::default(), &list).unwrap();
    // 4.1: index k mod 2 of the shared generator's draws.
    let mut random = s.random().clone();
    let first = names[random.draw() as usize % 2];
    let second = names[random.draw() as usize % 2];
    play_list(&mut s, &list);
    play_list(&mut s, &list);
    let emitters = s.emitters();
    let live: Vec<_> = (emitters.iter())
        .filter(|e| e.phase != Phase::Ended && !e.stopping)
        .collect();
    assert_eq!(live.len(), 1, "the second cuts off the first");
    let e = live[0];
    assert_eq!(e.name, second);
    assert!(e.two_d && !e.looped);
    assert_eq!(e.position, [0.0; 3]);
    assert_eq!(e.volume, 1.0);
    assert!(emitters.iter().any(|e| e.name == first));
}
