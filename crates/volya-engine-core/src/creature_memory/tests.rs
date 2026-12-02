// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::collections::HashMap;

use super::*;

const ME: u16 = 1;
const PLAYER: u16 = 0;
const DOG: u16 = 2;
const BANDIT: u16 = 3;
const FRIEND: u16 = 4;
const CORPSE: u16 = 5;

#[derive(Clone, Default)]
struct Object {
    living: bool,
    alive: bool,
    relation: i32,
    human: bool,
    stalker: bool,
    wounded: bool,
    position: [f32; 3],
    victory: f32,
    expedient: bool,
    killer: Option<u16>,
    parent: Option<u16>,
    destroying: bool,
    /// The stalker's item test takes it.
    item: bool,
    inaccessible: bool,
}

#[derive(Default)]
struct Objects {
    o: HashMap<u16, Object>,
    callback: Option<bool>,
}

impl Objects {
    fn get(&self, id: u16) -> Object {
        self.o.get(&id).cloned().unwrap_or_default()
    }
}

impl World for Objects {
    fn living(&self, id: u16) -> bool {
        self.get(id).living
    }
    fn alive(&self, id: u16) -> bool {
        self.get(id).alive
    }
    fn destroying(&self, id: u16) -> bool {
        self.get(id).destroying
    }
    fn parent(&self, id: u16) -> Option<u16> {
        self.get(id).parent
    }
    fn seen_by_creatures(&self, _: u16) -> bool {
        true
    }
    fn relation(&mut self, id: u16) -> Result<i32, String> {
        Ok(self.get(id).relation)
    }
    fn valid_vertex(&self, _: u16) -> bool {
        true
    }
    fn human(&self, id: u16) -> bool {
        self.get(id).human
    }
    fn stalker(&self, id: u16) -> bool {
        self.get(id).stalker
    }
    fn player(&self, id: u16) -> bool {
        id == PLAYER
    }
    fn wounded(&self, id: u16) -> bool {
        self.get(id).wounded
    }
    fn accessible(&self, id: u16) -> bool {
        !self.get(id).inaccessible
    }
    fn position(&self, id: u16) -> [f32; 3] {
        self.get(id).position
    }
    fn victory(&mut self, id: u16) -> Result<f32, String> {
        Ok(self.get(id).victory)
    }
    fn expedient(&mut self, id: u16) -> Result<bool, String> {
        Ok(self.get(id).expedient)
    }
    fn enemy_callback(&mut self, _: u16) -> Result<bool, String> {
        Ok(self.callback.unwrap_or(true))
    }
    fn killer(&self, id: u16) -> Option<u16> {
        self.get(id).killer
    }
    fn stalker_item(&mut self, id: u16) -> Result<bool, String> {
        Ok(self.get(id).item)
    }
}

fn stalker() -> Creature {
    Creature {
        id: ME,
        bit: 1,
        monster: false,
        human: true,
        position: [0.0; 3],
        vision: true,
        combat: false,
        ignore_threshold: 0.0,
        ignore_distance: 15.0,
    }
}

fn world() -> Objects {
    let mut w = Objects::default();
    let living = Object {
        living: true,
        alive: true,
        ..Default::default()
    };
    w.o.insert(
        PLAYER,
        Object {
            relation: 2,
            human: true,
            position: [30.0, 0.0, 0.0],
            victory: 50.0,
            ..living.clone()
        },
    );
    w.o.insert(
        DOG,
        Object {
            relation: 2,
            position: [10.0, 0.0, 0.0],
            victory: 84.9688,
            ..living.clone()
        },
    );
    w.o.insert(
        BANDIT,
        Object {
            relation: 2,
            human: true,
            stalker: true,
            position: [20.0, 0.0, 0.0],
            ..living.clone()
        },
    );
    w.o.insert(
        FRIEND,
        Object {
            relation: 0,
            human: true,
            stalker: true,
            ..living.clone()
        },
    );
    w.o.insert(
        CORPSE,
        Object {
            living: true,
            alive: false,
            killer: Some(BANDIT),
            position: [5.0, 0.0, 0.0],
            ..Default::default()
        },
    );
    w
}

fn seen(g: &mut GroupMemory, id: u16, now: u32) {
    g.record_seen(id, 1, 32, now, Place::NONE, Place::NONE);
}

/// 11: the scores of a dog and of the player.
#[test]
fn scores() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), Some(32), Some(32));
    assert_eq!(
        m.score(&c, &g, &mut w, DOG).unwrap(),
        10_001.85,
        "f32 10001.849609"
    );
    seen(&mut g, DOG, 10);
    assert_eq!(
        m.score(&c, &g, &mut w, DOG).unwrap(),
        9_001.85,
        "f32 9001.849609"
    );
    seen(&mut g, PLAYER, 10);
    m.last_hitter = Some(PLAYER);
    assert_eq!(m.score(&c, &g, &mut w, PLAYER).unwrap(), 7509.5);
    w.o.get_mut(&BANDIT).unwrap().wounded = true;
    assert_eq!(m.score(&c, &g, &mut w, BANDIT).unwrap(), 400.0);
}

/// 5.1, 5.3: a seen enemy becomes the enemy; a monster not dangerous and
/// at the ignore distance is ignored; a friend never.
#[test]
fn the_enemy_choice() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), None, None);
    seen(&mut g, FRIEND, 100);
    m.update(&c, &mut g, &mut w, 100).unwrap();
    assert_eq!(m.enemy.enemy, None);
    seen(&mut g, DOG, 200);
    w.o.get_mut(&DOG).unwrap().position = [20.0, 0.0, 0.0];
    m.update(&c, &mut g, &mut w, 200).unwrap();
    assert_eq!(m.enemy.enemy, None, "a monster ignored at 20 m");
    w.o.get_mut(&DOG).unwrap().position = [10.0, 0.0, 0.0];
    m.update(&c, &mut g, &mut w, 300).unwrap();
    assert_eq!(m.enemy.enemy, Some(DOG));
    assert_eq!((m.enemy.last_change, m.enemy.last_enemy_time), (300, 300));
    // The bandit scores better (seen now, 10,000 − 1,000 + 4), but the dog
    // is kept for 3,000 ms after the last change.
    seen(&mut g, BANDIT, 400);
    seen(&mut g, DOG, 400);
    m.update(&c, &mut g, &mut w, 400).unwrap();
    assert_eq!(m.enemy.enemy, Some(DOG), "not re-chosen while seen");
    // Not seen now: re-chosen, and the bandit taken only after 3 s.
    g.seen.iter_mut().for_each(|r| {
        if r.record.object == Some(DOG) {
            r.visible = 0;
        }
    });
    m.update(&c, &mut g, &mut w, 3300).unwrap();
    assert_eq!(m.enemy.enemy, Some(DOG));
    m.update(&c, &mut g, &mut w, 3301).unwrap();
    assert_eq!(m.enemy.enemy, Some(BANDIT));
    assert_eq!(m.enemy.last_change, 3301);
    // The callback decides last.
    w.callback = Some(false);
    m.update(&c, &mut g, &mut w, 3400).unwrap();
    assert!(m.enemy.candidates.is_empty());
}

/// 5.3 step 1: wounded stalkers are dropped while another candidate exists.
#[test]
fn wounded_candidates_are_dropped() {
    let c = stalker();
    let mut w = world();
    w.o.get_mut(&BANDIT).unwrap().wounded = true;
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), None, None);
    seen(&mut g, BANDIT, 100);
    seen(&mut g, PLAYER, 100);
    m.update(&c, &mut g, &mut w, 100).unwrap();
    assert_eq!(m.enemy.candidates, vec![PLAYER]);
    assert_eq!(m.enemy.enemy, Some(PLAYER));
}

/// 6.2 – 6.4: a corpse seen with a killer, a hit and their choice.
#[test]
fn dangers() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), Some(32), Some(32));
    seen(&mut g, CORPSE, 1000);
    m.update(&c, &mut g, &mut w, 1000).unwrap();
    let d = m.danger.chosen.expect("a corpse");
    assert_eq!(
        (d.object, d.danger_type, d.perceive_type, d.time, d.position),
        (Some(CORPSE), 4, 0, 1000, [5.0, 0.0, 0.0])
    );
    w.o.get_mut(&PLAYER).unwrap().relation = 1;
    assert!(
        m.hit(
            &c,
            &mut g,
            &mut w,
            Some(PLAYER),
            0.5,
            2000,
            Place::NONE,
            Place::NONE
        )
        .unwrap()
    );
    assert_eq!(m.last_hitter, Some(PLAYER));
    assert_eq!(g.hits.len(), 1);
    m.update(&c, &mut g, &mut w, 2000).unwrap();
    let d = m.danger.chosen.expect("attacked");
    assert_eq!(
        (d.object, d.danger_type, d.perceive_type),
        (Some(PLAYER), 5, 2)
    );
    // The time line drops dangers older than it.
    m.danger.time_line = 1500;
    m.update(&c, &mut g, &mut w, 2100).unwrap();
    assert_eq!(m.danger.dangers.len(), 1);
    // A removed corpse danger ignores its corpse.
    assert!(m.danger.ignored.contains(&CORPSE));
    // A hit by oneself does nothing.
    assert!(
        !m.hit(
            &c,
            &mut g,
            &mut w,
            Some(ME),
            1.0,
            2200,
            Place::NONE,
            Place::NONE
        )
        .unwrap()
    );
}

/// 6.4 and 11: the scores of dangers.
#[test]
fn danger_scores() {
    let at = |t, time| Danger {
        object: None,
        dependent: None,
        position: [0.0; 3],
        time,
        danger_type: t,
        perceive_type: 1,
    };
    let mut d = DangerChoice::default();
    d.add(at(danger_type::ENEMY_SOUND, 40_000), false);
    d.add(at(danger_type::ATTACK_SOUND, 59_000), false);
    d.update(60_000);
    assert_eq!(at(7, 40_000).score(60_000), 30_000);
    assert_eq!(at(1, 59_000).score(60_000), 26_000);
    assert_eq!(d.chosen.map(|x| x.danger_type), Some(1));
    assert_eq!(at(6, 59_500).score(60_000), 10_500);
    assert_eq!(at(5, 60_000).score(60_000), 20_000);
    // The same danger is replaced.
    d.add(at(danger_type::ATTACK_SOUND, 59_900), false);
    assert_eq!(d.dangers.len(), 2);
}

/// 6.3: while there is an enemy a danger from an object is dropped and its
/// object ignored, unless it has a dependent object.
#[test]
fn dangers_while_fighting() {
    let mut d = DangerChoice::default();
    let from = Danger {
        object: Some(DOG),
        dependent: None,
        position: [0.0; 3],
        time: 10,
        danger_type: 5,
        perceive_type: 2,
    };
    d.add(from, true);
    assert!(d.dangers.is_empty());
    assert_eq!(d.ignored, vec![DOG]);
    d.add(from, false);
    assert!(d.dangers.is_empty(), "ignored for good");
    d.add(
        Danger {
            dependent: Some(BANDIT),
            ..from
        },
        true,
    );
    assert_eq!(d.dangers.len(), 1);
}

/// 3.3: sounds share records by source; one without a source takes the
/// sound's position; a full list overwrites the oldest.
#[test]
fn sound_records() {
    let mut g = GroupMemory::default();
    g.hear(
        Some(DOG),
        0x2000_8000,
        [1.0; 3],
        0.3,
        1,
        2,
        10,
        Place::NONE,
        Place::NONE,
    );
    g.hear(
        None,
        0x8020_0000,
        [2.0; 3],
        1.2,
        1,
        2,
        20,
        Place::NONE,
        Place::NONE,
    );
    assert_eq!(g.sounds[1].record.object_place, Place::NONE);
    g.hear(
        None,
        0x8020_0000,
        [3.0; 3],
        1.0,
        2,
        2,
        30,
        Place::NONE,
        Place::NONE,
    );
    assert_eq!(g.sounds.len(), 2);
    assert_eq!(g.sounds[1].record.object_place.position, [3.0; 3]);
    assert_eq!(g.sounds[1].record.squad, 3);
    assert_eq!(
        (
            g.sounds[1].record.level_time,
            g.sounds[1].record.last_level_time
        ),
        (30, 20)
    );
    g.hear(
        Some(BANDIT),
        0x2000_8000,
        [0.0; 3],
        0.1,
        1,
        2,
        40,
        Place::NONE,
        Place::NONE,
    );
    assert_eq!(
        g.sounds[0].record.object,
        Some(BANDIT),
        "the dog's was oldest"
    );
}

/// 6.2: the sound rows in order.
#[test]
fn sound_dangers() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), Some(32), Some(32));
    g.hear(
        Some(DOG),
        0x2000_8000,
        [1.0; 3],
        0.3,
        1,
        32,
        10,
        Place::NONE,
        Place::NONE,
    );
    m.update(&c, &mut g, &mut w, 10).unwrap();
    assert_eq!(
        m.danger.chosen.map(|d| d.danger_type),
        Some(7),
        "an enemy's sound"
    );
    let mut m = Memory::new(Some(32), Some(32), Some(32));
    let mut g = GroupMemory::default();
    g.hear(
        Some(FRIEND),
        0x8020_0000,
        [1.0; 3],
        0.3,
        1,
        32,
        10,
        Place::NONE,
        Place::NONE,
    );
    m.update(&c, &mut g, &mut w, 10).unwrap();
    let d = m.danger.chosen.expect("a shot");
    assert_eq!((d.danger_type, d.object), (1, Some(FRIEND)));
}

/// X 7.3: the latest record's time and place; the enabled flag.
#[test]
fn remembered_objects() {
    let mut g = GroupMemory::default();
    let a = Place {
        vertex: 1,
        position: [1.0; 3],
    };
    let b = Place {
        vertex: 2,
        position: [2.0; 3],
    };
    g.record_seen(DOG, 1, 32, 100, a, Place::NONE);
    g.hear(
        Some(DOG),
        0x2000_8000,
        [0.0; 3],
        0.3,
        1,
        32,
        200,
        b,
        Place::NONE,
    );
    assert_eq!(g.latest(DOG), Some((200, b)));
    assert_eq!(g.latest(BANDIT), None);
    g.enable(DOG, false);
    assert!(!g.seen[0].record.enabled && !g.sounds[0].record.enabled);
    g.make_visible_somewhen(BANDIT, 2, 32, 300, a, Place::NONE);
    assert_eq!((g.seen[1].record.squad, g.seen[1].visible), (2, 0));
    g.forget(DOG);
    assert_eq!(g.latest(DOG), None);
}

/// 5.5: a stalker without an enemy takes a seen ally's enemy.
#[test]
fn seen_allies_share() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::default();
    seen(&mut g, FRIEND, 10);
    assert_eq!(
        seen_allies(&mut m, &c, &g, &mut w, |_| Some((Some(DOG), None))),
        Ok(Some(DOG))
    );
    let danger = Danger {
        object: None,
        dependent: None,
        position: [0.0; 3],
        time: 10,
        danger_type: 1,
        perceive_type: 1,
    };
    assert_eq!(
        seen_allies(&mut m, &c, &g, &mut w, |_| Some((None, Some(danger)))),
        Ok(None)
    );
    assert_eq!(m.danger.dangers, vec![danger]);
}

const RIFLE: u16 = 6;
const PISTOL: u16 = 7;

/// 7, S 8.3: a stalker's item choice takes the nearest object its item
/// test takes, never a stalker; the list is made anew at each update.
#[test]
fn a_stalker_chooses_the_nearest_item() {
    let c = stalker();
    let mut w = world();
    let item = |x: f32| Object {
        item: true,
        position: [x, 0.0, 0.0],
        ..Default::default()
    };
    w.o.insert(RIFLE, item(8.0));
    w.o.insert(PISTOL, item(3.0));
    w.o.get_mut(&FRIEND).unwrap().item = true;
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), None, None);
    for id in [FRIEND, CORPSE, RIFLE, PISTOL] {
        seen(&mut g, id, 10);
    }
    m.update(&c, &mut g, &mut w, 10).unwrap();
    assert_eq!(
        m.items.candidates,
        vec![RIFLE, PISTOL],
        "no stalker, no corpse"
    );
    assert_eq!(m.items.chosen, Some(PISTOL), "the nearest");
    w.o.get_mut(&PISTOL).unwrap().item = false;
    m.update(&c, &mut g, &mut w, 20).unwrap();
    assert_eq!(
        (m.items.candidates.clone(), m.items.chosen),
        (vec![RIFLE], Some(RIFLE))
    );
    w.o.get_mut(&RIFLE).unwrap().inaccessible = true;
    m.choose_item(&c, &mut w);
    assert_eq!(m.items.chosen, None, "dropped when not accessible");
    w.o.get_mut(&RIFLE).unwrap().inaccessible = false;
    m.update(&c, &mut g, &mut w, 30).unwrap();
    m.forget(RIFLE);
    assert_eq!(
        (m.items.candidates.len(), m.items.chosen),
        (0, None),
        "destroyed"
    );
    // Squared distances below 10⁻⁷ are 0.001: equal, so the first.
    w.o.get_mut(&PISTOL).unwrap().item = true;
    w.o.get_mut(&PISTOL).unwrap().position = [0.0001, 0.0, 0.0];
    w.o.get_mut(&RIFLE).unwrap().position = [0.0002, 0.0, 0.0];
    g.forget(RIFLE);
    seen(&mut g, RIFLE, 40);
    m.update(&c, &mut g, &mut w, 40).unwrap();
    assert_eq!(m.items.chosen, Some(PISTOL));
    m.reinit();
    assert_eq!(m.items, ItemChoice::default());
}

/// 7: a monster's item choice takes the first accessible body.
#[test]
fn a_monster_chooses_the_first_body() {
    let c = Creature {
        monster: true,
        human: false,
        bit: ALL_BITS,
        ..stalker()
    };
    let mut w = world();
    let body = Object {
        living: true,
        position: [9.0, 0.0, 0.0],
        ..Default::default()
    };
    w.o.insert(RIFLE, body.clone());
    w.o.insert(
        PISTOL,
        Object {
            item: true,
            ..Default::default()
        },
    );
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), None, None);
    for id in [PISTOL, RIFLE, CORPSE] {
        seen(&mut g, id, 10);
    }
    m.update(&c, &mut g, &mut w, 10).unwrap();
    assert_eq!(m.items.candidates, vec![RIFLE, CORPSE], "bodies only");
    assert_eq!(m.items.chosen, Some(RIFLE), "the first, not the nearest");
}

/// 5.3 step 5: a re-choice that changes the enemy tells the creature.
#[test]
fn a_change_of_enemy_is_told() {
    let c = stalker();
    let mut w = world();
    let mut g = GroupMemory::default();
    let mut m = Memory::new(Some(32), None, None);
    m.update(&c, &mut g, &mut w, 10).unwrap();
    assert!(!m.enemy.changed, "none to none");
    seen(&mut g, BANDIT, 20);
    m.update(&c, &mut g, &mut w, 20).unwrap();
    assert!(m.enemy.changed && m.enemy.enemy == Some(BANDIT));
    m.enemy.changed = false;
    m.update(&c, &mut g, &mut w, 30).unwrap();
    assert!(!m.enemy.changed, "kept");
    w.o.get_mut(&BANDIT).unwrap().alive = false;
    m.update(&c, &mut g, &mut w, 40).unwrap();
    assert!(m.enemy.changed && m.enemy.enemy.is_none(), "none included");
}
