// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::collections::HashMap;

use volya_engine_formats::evaluation_function::EvaluationFunctionFile;

use super::*;

/// Objects of a test: their answers by set and id.
#[derive(Default)]
struct Fake {
    positions: HashMap<(Set, u16), [f32; 3]>,
    answers: HashMap<(Set, u16, TypeKind), u32>,
    owners: Vec<(Set, u16)>,
    health: HashMap<(Set, u16), (f32, f32)>,
    personal: HashMap<(Set, u16, Personal), f32>,
    slot_weapons: HashMap<u16, Vec<u16>>,
    referred: HashMap<u16, u16>,
    preferences: HashMap<(u16, Preferences), Vec<u8>>,
    max_health_value: HashMap<u16, f32>,
    eye_range: HashMap<u16, f32>,
    distance: HashMap<u16, f32>,
    /// Each answer asked: the object, the kind and the role.
    asked: Vec<(u16, TypeKind, Role)>,
}

fn missing(what: &str, id: u16) -> String {
    format!("{what} of {id} not in the test")
}

impl Objects for Fake {
    fn position(&mut self, set: Set, id: u16) -> Result<[f32; 3], String> {
        self.positions
            .get(&(set, id))
            .copied()
            .ok_or_else(|| missing("position", id))
    }
    fn answer(&mut self, set: Set, id: u16, kind: TypeKind, role: Role) -> Result<u32, String> {
        self.asked.push((id, kind, role));
        (self.answers.get(&(set, id, kind)).copied()).ok_or_else(|| missing("answer", id))
    }
    fn is_inventory_owner(&mut self, set: Set, id: u16) -> Result<bool, String> {
        Ok(self.owners.contains(&(set, id)))
    }
    fn vertex_type_t0(&mut self, id: u16) -> Result<u8, String> {
        Err(missing("vertex", id))
    }
    fn item_deterioration(&mut self, _: Set, _: u16) -> Result<Option<f64>, String> {
        Ok(None)
    }
    fn item_value(&mut self, _: u16) -> Result<Option<u32>, String> {
        Ok(None)
    }
    fn preferences(&mut self, id: u16, kind: Preferences) -> Result<Option<Vec<u8>>, String> {
        Ok(self.preferences.get(&(id, kind)).cloned())
    }
    fn first_ammunition_box_size(&mut self, _: u16) -> Result<Option<u32>, String> {
        Ok(None)
    }
    fn health(&mut self, set: Set, id: u16) -> Result<(f32, f32), String> {
        self.health
            .get(&(set, id))
            .copied()
            .ok_or_else(|| missing("health", id))
    }
    fn personal(&mut self, set: Set, id: u16, which: Personal) -> Result<f32, String> {
        (self.personal.get(&(set, id, which)).copied()).ok_or_else(|| missing("personal", id))
    }
    fn slot_weapons_with_enough_rounds(&mut self, id: u16) -> Result<Vec<u16>, String> {
        Ok(self.slot_weapons.get(&id).cloned().unwrap_or_default())
    }
    fn referred_item(&mut self, id: u16) -> Result<Option<u16>, String> {
        Ok(self.referred.get(&id).copied())
    }
    fn eye_range(&mut self, id: u16) -> Result<f32, String> {
        self.eye_range
            .get(&id)
            .copied()
            .ok_or_else(|| missing("eye range", id))
    }
    fn max_health_value(&mut self, id: u16) -> Result<f32, String> {
        (self.max_health_value.get(&id).copied()).ok_or_else(|| missing("max health", id))
    }
    fn carried_weight(&mut self, id: u16) -> Result<f32, String> {
        Err(missing("weight", id))
    }
    fn distance(&mut self, id: u16) -> Result<Option<f32>, String> {
        Ok(self.distance.get(&id).copied())
    }
}

/// A file function of one pattern (2) with `values` zero but `at`.
fn file(inputs: &[(u32, u32)], own: u32, range: (f32, f32), at: &[(usize, f32)]) -> Vec<u8> {
    let count = inputs.iter().map(|&(c, _)| c as usize).product();
    let mut values = vec![0.0; count];
    for &(k, v) in at {
        values[k] = v;
    }
    EvaluationFunctionFile::of_one_pattern(inputs, own, range, values).to_bytes()
}

#[test]
fn the_store_holds_the_primary_functions() {
    let store = Store::new();
    let filled: Vec<usize> = (0..SLOTS).filter(|&n| store.filled(n)).collect();
    let expected: Vec<usize> = (0..=9).chain(21..=31).chain(41..=50).collect();
    assert_eq!(filled, expected);
    assert_eq!(store.lookup(b"Distance"), Some(0));
    assert_eq!(store.lookup(b"EnemyDistanceToGraphPoint"), Some(50));
    // The enemy functions' names find their bases first (3.3).
    assert_eq!(store.lookup(b"PersonalHealth"), Some(21));
    assert_eq!(store.lookup(b"PersonalMaxHealth"), Some(31));
    assert_eq!(store.lookup(b"distance"), None);
    assert_eq!(store.lookup(b"WeaponEffectiveness"), None);
}

#[test]
fn a_file_takes_the_slot_of_its_own_number_and_its_name() {
    let mut store = Store::new();
    let bytes = file(&[(3, 0)], 61, (0.0, 10.0), &[]);
    store
        .load(
            FILES[0],
            "<game folder>\\ai\\common\\weaponeffectiveness.efd",
            Some(&bytes),
        )
        .unwrap();
    assert_eq!(store.lookup(b"WeaponEffectiveness"), Some(61));
    // A later file of the same number replaces it (3.1).
    store.load(FILES[1], "x", Some(&bytes)).unwrap();
    assert_eq!(store.lookup(b"WeaponEffectiveness"), None);
    assert_eq!(store.lookup(b"CreatureEffectiveness"), Some(61));
}

#[test]
fn a_missing_file_and_another_version_log_a_line() {
    let mut store = Store::new();
    let path = "<game folder>\\ai\\common\\a.efd";
    let e = store.load(FILES[0], path, None).unwrap_err();
    assert_eq!(
        e,
        LoadError::Failed(LoadFailure {
            log: "! Evaluation function : File not found \"<game folder>\\ai\\common\\a.efd\""
                .into()
        })
    );
    let mut bytes = file(&[(3, 0)], 61, (0.0, 10.0), &[]);
    bytes[0] = 2;
    let e = store.load(FILES[0], path, Some(&bytes)).unwrap_err();
    assert_eq!(
        e,
        LoadError::Failed(LoadFailure {
            log: "! Evaluation function (<game folder>\\ai\\common\\a.efd) : Not supported \
                  version of the Evaluation Function Contructor"
                .into()
        })
    );
    assert!(!store.filled(61));
}

/// A store with file `k` of [`FILES`] of own number `own`, one input
/// (function 27, 2 classes) and both values `value`.
fn load_constant(store: &mut Store, k: usize, own: u32, value: f32) -> Result<(), LoadError> {
    let bytes = file(&[(2, 27)], own, (0.0, 100.0), &[(0, value), (1, value)]);
    store.load(FILES[k], "p", Some(&bytes))
}

#[test]
fn own_numbers_wrap_at_2_to_the_30() {
    let mut store = Store::new();
    load_constant(&mut store, 0, (1 << 30) + 61, 7.0).unwrap();
    assert_eq!(store.lookup(b"WeaponEffectiveness"), Some(61));
    assert_eq!(store.value(61, &mut Fake::default()), Ok(7.0));
}

#[test]
fn a_large_own_number_replaces_a_second_reference() {
    let mut f = Fake::default();
    let mut store = Store::new();
    // 128 + 2: the second reference of primary function 2 (position 2),
    // set before any file: it stays replaced.
    load_constant(&mut store, 0, 130, 5.0).unwrap();
    // The file takes no slot; its own second reference is set.
    assert_eq!(store.lookup(b"WeaponEffectiveness"), None);
    assert!(!store.filled(61));
    assert_eq!(store.user_value(2, &mut f), Ok(5.0));
    assert_eq!(store.user_value(61, &mut f), Ok(5.0));
    store.parameters.simulation.member_item = Some(9);
    f.answers
        .insert((Set::Simulation, 9, TypeKind::Equipment), 3);
    assert_eq!(store.value(2, &mut f), Ok(3.0));
    // 159 + 1: file 62's reference, whose file loads later and sets it
    // again.
    load_constant(&mut store, 2, 160, 6.0).unwrap();
    load_constant(&mut store, 1, 62, 8.0).unwrap();
    assert_eq!(store.user_value(62, &mut f), Ok(8.0));
    assert_eq!(store.user_value(63, &mut f), Ok(6.0));
    // 159 + 1 again from a later file: 62's reference stays replaced.
    load_constant(&mut store, 3, 160, 9.0).unwrap();
    assert_eq!(store.user_value(62, &mut f), Ok(9.0));
    assert_eq!(store.value(62, &mut f), Ok(8.0));
    assert_eq!(
        store.user_class_index(62, 10, &mut f),
        Ok(1),
        "9 of 0 … 100 with 10 classes: 9 · 0.09 + 0.5"
    );
    // A file not loaded has no reference.
    assert_eq!(store.user_value(84, &mut f), Err(Error::EmptySlot(84)));
}

#[test]
fn own_numbers_outside_the_store_and_word_0_are_unestablished() {
    let mut store = Store::new();
    for own in [183, (1 << 30) - 10, (1 << 30) - 9] {
        let e = load_constant(&mut store, 0, own, 1.0).unwrap_err();
        assert!(
            matches!(&e, LoadError::Other(t) if t.contains("#1836")),
            "{own}: {e:?}"
        );
    }
    assert!(!store.filled(61));
    assert_eq!(
        store.user_value(61, &mut Fake::default()),
        Err(Error::EmptySlot(61))
    );
}

fn unestablished(r: Result<f64, Error>) -> bool {
    matches!(r, Err(Error::Unestablished(t)) if t.contains("#1836"))
}

#[test]
fn a_parameter_holds_a_file_function_until_a_user_sets_it() {
    let mut f = stalker_and_dog();
    let mut store = Store::new();
    // 2³⁰ − 5: word 4, the online enemy's item (3.2). The function takes
    // no slot; its own second reference is set.
    load_constant(&mut store, 0, (1 << 30) - 5, 3.0).unwrap();
    assert!(!store.filled(61));
    assert_eq!(store.user_value(61, &mut f), Ok(3.0));
    // The best weapon sets the online member, enemy and member's item, not
    // the enemy's item: function 43 reads it as the item of an enemy that
    // is an inventory owner, not of one that isn't (3.2's example).
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    assert_eq!(store.value(43, &mut f), Ok(2.0));
    f.owners.push((Set::Online, DOG));
    assert!(unestablished(store.value(43, &mut f)));
    // The swap put it back where it was.
    assert!(unestablished(store.value(43, &mut f)));
    assert_eq!(store.value(24, &mut f), Ok(6.0));
    // A user setting the four online parameters replaces it.
    store.set_online(ParameterSet {
        member: Some(STALKER),
        enemy: Some(DOG),
        member_item: None,
        enemy_item: None,
    });
    assert_eq!(store.value(43, &mut f), Ok(0.0));
}

#[test]
fn a_held_online_member_counts_as_set() {
    let mut f = stalker_and_dog();
    let mut store = Store::new();
    // 2³⁰ − 8: word 1, the online member.
    load_constant(&mut store, 0, (1 << 30) - 8, 3.0).unwrap();
    // Tested for being set, it is: the online set, and 4's 0.
    assert_eq!(store.value(4, &mut f), Ok(0.0));
    assert!(unestablished(store.value(45, &mut f)));
    // Read as an object.
    assert!(unestablished(store.value(0, &mut f)));
    store.set_online_member_and_enemy(STALKER, DOG);
    assert_eq!(store.value(0, &mut f), Ok(10.0));
    // The script forms set all eight.
    load_constant(&mut store, 1, (1 << 30) - 1, 3.0).unwrap();
    assert!(store.held[7]);
    store.set_parameters(Parameters::default());
    assert_eq!(store.held, [false; 8]);
}

#[test]
fn a_simulation_humans_weapon_sets_a_held_item() {
    let mut f = Fake::default();
    let sim = Set::Simulation;
    f.owners.push((sim, 10));
    f.referred.insert(10, 11);
    f.answers.insert((sim, 11, TypeKind::Weapon), 7);
    f.answers.insert((sim, 11, TypeKind::Equipment), 4);
    let mut store = Store::new();
    // 2³⁰ − 2: word 7, the simulation member's item.
    load_constant(&mut store, 0, (1 << 30) - 2, 3.0).unwrap();
    store.parameters.simulation.member = Some(10);
    assert!(unestablished(store.value(2, &mut f)));
    assert_eq!(store.value(24, &mut f), Ok(7.0));
    assert_eq!(store.value(2, &mut f), Ok(4.0));
}

#[test]
fn class_indices_round_each_step_to_single_precision() {
    // 1/3 one unit below: 3 · (v / 2) is 0.49999999 in double precision,
    // 0.5 in single, so the class is 1, not 0.
    let v = f64::from(f32::from_bits(0x3EAA_AAAA));
    assert_eq!(range_class(v, 0.0, 2.0, 4), 1);
    // v − lo just below the midpoint 2²⁵ + 6 of two single-precision
    // values rounds down to 2²⁵ + 4 (rounded through double precision it
    // would tie to 2²⁵ + 8, giving 2²¹ + 1):
    // 2²² · (2²⁵ + 4) / 2²⁶ + 0.5 = 2²¹ + 0.75.
    let tiny = f32::from_bits(27 << 23);
    let v = f64::from((1u32 << 25) + 6);
    assert_eq!(range_class(v, tiny, 67_108_864.0, (1 << 22) + 1), 1 << 21);
}

#[test]
fn class_indices_of_wide_factors() {
    // 4.2's examples: c = 0 takes the factor 2³², c − 1 at the maximum.
    assert_eq!(range_class(50.0, 0.0, 100.0, 0), 2_147_483_648);
    assert_eq!(range_class(100.0, 0.0, 100.0, 0), u32::MAX);
    assert_eq!(range_class(50.0, 0.0, 100.0, (1 << 31) + 1), 1 << 30);
    // v − lo rounds to 200: the quotient 1, the sum 2³² converts to 1.
    assert_eq!(range_class(99.999995, -100.0, 100.0, 0), 1);
    assert_eq!(range_class(99.999995, -100.0, 100.0, 21), 20);
    // Above 2³¹ the factor is rounded to single precision: 2³² − 2
    // rounds to 2³², half of it 2³¹.
    assert_eq!(range_class(1.0, 0.0, 2.0, u32::MAX), 1 << 31);
    // At either end the factor is not used.
    assert_eq!(range_class(2.0, 0.0, 2.0, 0), u32::MAX);
    assert_eq!(range_class(0.0, 0.0, 2.0, 0), 0);
    assert_eq!(range_class(1.0, 0.0, 2.0, 1 << 31), 1 << 30);
}

#[test]
fn class_indices_follow_the_range() {
    // Section 9's steps.
    assert_eq!(range_class(17.0, 1.0, 21.0, 21), 16);
    assert_eq!(range_class(6.0, 1.0, 21.0, 21), 5);
    assert_eq!(range_class(f64::from(69.9715f32), 1.0, 100.0, 20), 13);
    assert_eq!(range_class(25.0, 0.0, 100.0, 5), 1);
    assert_eq!(range_class(6.0, 1.0, 12.0, 12), 5);
    assert_eq!(range_class(2.0, 1.0, 12.0, 12), 1);
    // At or below the minimum, at or above the maximum.
    assert_eq!(range_class(1.0, 1.0, 12.0, 12), 0);
    assert_eq!(range_class(-5.0, 1.0, 12.0, 12), 0);
    assert_eq!(range_class(12.0, 1.0, 12.0, 12), 11);
    assert_eq!(range_class(f64::from(u32::MAX), 1.0, 12.0, 12), 11);
}

#[test]
fn special_class_indices() {
    assert_eq!(distance_class(3.0, 3), 0);
    assert_eq!(distance_class(10.0, 3), 1);
    assert_eq!(distance_class(20.0, 3), 2);
    assert_eq!(max_health_class(0.0, 10), 0);
    assert_eq!(max_health_class(30.0, 10), 1);
    assert_eq!(max_health_class(50.0, 10), 2);
    assert_eq!(max_health_class(100.0, 10), 4);
    assert_eq!(max_health_class(150.0, 10), 5);
    assert_eq!(max_health_class(250.0, 10), 6);
    assert_eq!(max_health_class(999.0, 10), 9);
    assert_eq!(max_health_class(1000.0, 10), 9);
    // 0.7 · 5 + 0.5 = 4.
    assert_eq!(max_health_class(400.0, 5), 4);
}

const STALKER: u16 = 1;
const DOG: u16 = 2;
const RIFLE: u16 = 3;

/// Section 9's stalker and dog, online, 10 m apart.
fn stalker_and_dog() -> Fake {
    let mut f = Fake::default();
    let on = Set::Online;
    f.positions.insert((on, STALKER), [0.0, 0.0, 0.0]);
    f.positions.insert((on, DOG), [6.0, 0.0, 8.0]);
    f.answers.insert((on, STALKER, TypeKind::Creature), 17);
    f.answers.insert((on, DOG, TypeKind::Creature), 6);
    f.answers.insert((on, DOG, TypeKind::Weapon), 2);
    f.answers.insert((on, RIFLE, TypeKind::Weapon), 6);
    f.owners.push((on, STALKER));
    f.slot_weapons.insert(STALKER, vec![RIFLE]);
    f.health.insert((on, STALKER), (1.0, 1.0));
    f.health.insert((on, DOG), (1.0, 1.0));
    f.personal.insert((on, STALKER, Personal::Morale), 100.0);
    f.personal.insert((on, STALKER, Personal::Accuracy), 25.0);
    f.personal
        .insert((on, STALKER, Personal::Intelligence), 25.0);
    f
}

/// Files 61 … 66 of section 9's inputs and ranges, each zero but at the
/// index section 9 takes.
fn victory_files(store: &mut Store) {
    let files = [
        file(
            &[(12, 24), (12, 43), (3, 0)],
            61,
            (1.0, 100.0),
            &[(184, 89.9645)],
        ),
        file(&[(21, 23), (21, 42)], 62, (1.0, 100.0), &[(341, 69.9715)]),
        file(&[(20, 62), (5, 26)], 63, (10.0, 100.0), &[(66, 69.9753)]),
        file(&[(20, 61), (5, 25)], 64, (10.0, 100.0), &[(86, 89.9683)]),
        file(
            &[(20, 63), (3, 22), (3, 21), (3, 41)],
            65,
            (5.0, 100.0),
            &[(377, 84.9712)],
        ),
        file(&[(20, 65), (20, 64)], 66, (5.0, 100.0), &[(337, 84.9688)]),
    ];
    for (k, bytes) in files.iter().enumerate() {
        store.load(FILES[k], "p", Some(bytes)).unwrap();
    }
}

#[test]
fn section_9_victory_probability() {
    let mut store = Store::new();
    victory_files(&mut store);
    let mut f = stalker_and_dog();
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    let v = store.value(66, &mut f).unwrap();
    assert_eq!(v, f64::from(84.9688f32));
    assert_eq!(store.value(61, &mut f).unwrap(), f64::from(89.9645f32));
    // The parameters stay set, the enemy functions put them back.
    assert_eq!(store.parameters.online.member, Some(STALKER));
    assert_eq!(store.parameters.online.enemy, Some(DOG));
    assert_eq!(store.parameters.online.member_item, None);
}

#[test]
fn the_values_of_patterns_add_up() {
    let mut f = EvaluationFunctionFile::of_one_pattern(&[(3, 0), (2, 27)], 70, (0.0, 1.0), vec![]);
    f.patterns = vec![vec![1], vec![1, 0]];
    // Pattern 0: 2 values; pattern 1: 6, starting at 2.
    f.values = vec![1.0, 2.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0];
    let mut store = Store::new();
    store.load(FILES[9], "p", Some(&f.to_bytes())).unwrap();
    let mut objects = stalker_and_dog();
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    // Inputs: distance 10 → 1, function 27 → 0: pattern 0 at 0, pattern 1
    // at 2 + 0 · 3 + 1.
    assert_eq!(store.value(70, &mut objects).unwrap(), 1.0 + 20.0);
}

#[test]
fn health_takes_the_members_maximum() {
    let mut store = Store::new();
    let mut f = stalker_and_dog();
    f.health.insert((Set::Online, STALKER), (40.0, 80.0));
    f.health.insert((Set::Online, DOG), (5.0, 10.0));
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    assert_eq!(store.value(21, &mut f).unwrap(), 40.0);
    // 40 of 80 with 3 classes: 2 · 0.5 + 0.5.
    assert_eq!(store.class_index(21, 3, &mut f).unwrap(), 1);
    // The enemy's: 5 of 10, with the enemy's maximum.
    assert_eq!(store.value(41, &mut f).unwrap(), 5.0);
    assert_eq!(store.class_index(41, 5, &mut f).unwrap(), 2);
}

#[test]
fn enemy_eye_range_reads_the_simulation_member() {
    let mut store = Store::new();
    let mut f = stalker_and_dog();
    f.eye_range.insert(10, 30.0);
    f.eye_range.insert(20, 50.0);
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    // With the online member set the swap is made online, and 30 reads
    // the simulation member (5.4).
    assert_eq!(store.value(47, &mut f), Err(Error::NotSet("member")));
    store.parameters.simulation.member = Some(10);
    store.parameters.simulation.enemy = Some(20);
    assert_eq!(store.value(47, &mut f).unwrap(), 30.0);
    store.parameters.online = ParameterSet::default();
    assert_eq!(store.value(47, &mut f).unwrap(), 50.0);
    assert_eq!(store.value(30, &mut f).unwrap(), 30.0);
}

#[test]
fn a_simulation_humans_weapon_type_sets_its_item() {
    let mut store = Store::new();
    let mut f = Fake::default();
    let sim = Set::Simulation;
    f.owners.push((sim, 10));
    f.referred.insert(10, 11);
    f.answers.insert((sim, 11, TypeKind::Weapon), 7);
    f.answers.insert((sim, 20, TypeKind::Weapon), 3);
    store.parameters.simulation.member = Some(10);
    store.parameters.simulation.enemy = Some(20);
    assert_eq!(store.value(24, &mut f).unwrap(), 7.0);
    assert_eq!(store.parameters.simulation.member_item, Some(11));
    // The enemy, a monster, answers for itself; the item is put back.
    assert_eq!(store.value(43, &mut f).unwrap(), 3.0);
    assert_eq!(store.parameters.simulation.member_item, Some(11));
    // A human referring to no item: 0.
    f.referred.clear();
    assert_eq!(store.value(24, &mut f).unwrap(), 0.0);
}

#[test]
fn online_weapon_type_is_the_best_slot_weapons() {
    let mut store = Store::new();
    let mut f = stalker_and_dog();
    f.answers.insert((Set::Online, 4, TypeKind::Weapon), 9);
    f.slot_weapons.insert(STALKER, vec![RIFLE, 4]);
    store.parameters.online.member = Some(STALKER);
    assert_eq!(store.value(24, &mut f).unwrap(), 9.0);
    store.parameters.online.member_item = Some(RIFLE);
    assert_eq!(store.value(24, &mut f).unwrap(), 6.0);
    store.parameters.online.member_item = None;
    f.slot_weapons.clear();
    assert_eq!(store.value(24, &mut f).unwrap(), 0.0);
}

#[test]
fn preferences_take_the_class_index_of_the_type() {
    let mut store = Store::new();
    let mut f = Fake::default();
    let sim = Set::Simulation;
    f.preferences
        .insert((10, Preferences::Equipment), vec![1, 2, 3, 1, 2]);
    f.preferences
        .insert((10, Preferences::MainWeapon), vec![3, 2, 1, 3]);
    f.answers.insert((sim, 11, TypeKind::Equipment), 5);
    f.answers.insert((sim, 11, TypeKind::MainWeapon), 3);
    store.parameters.simulation.member = Some(10);
    store.parameters.simulation.member_item = Some(11);
    // Equipment type 5 with 2 classes: 1.
    assert_eq!(store.value(4, &mut f).unwrap(), 2.0);
    // Main-weapon type 3 of 1 … 4 with 4 classes: 3 · 2/3 + 0.5 → 2.
    assert_eq!(store.value(6, &mut f).unwrap(), 1.0);
    store.parameters.simulation.member = Some(12);
    assert_eq!(
        store.value(4, &mut f),
        Err(Error::FailedCheck(NON_HUMAN_PREFERENCE))
    );
    assert_eq!(
        store.value(8, &mut f),
        Err(Error::FailedCheck(NON_HUMAN_AMMO))
    );
    // With the online member set both are 0.
    store.parameters.online.member = Some(1);
    assert_eq!(store.value(4, &mut f).unwrap(), 0.0);
    assert_eq!(store.value(8, &mut f).unwrap(), 0.0);
    assert_eq!(store.class_index(8, 3, &mut f).unwrap(), 0);
}

#[test]
fn the_rest_of_the_primary_functions() {
    let mut store = Store::new();
    let mut f = stalker_and_dog();
    f.answers.insert((Set::Online, DOG, TypeKind::Anomaly), 4);
    f.answers.insert((Set::Online, DOG, TypeKind::Detector), 1);
    f.answers
        .insert((Set::Online, RIFLE, TypeKind::Detector), 2);
    f.distance.insert(20, 12.0);
    f.max_health_value.insert(10, 300.0);
    for n in [27, 28, 29, 44, 46] {
        assert_eq!(store.value(n, &mut f).unwrap(), 0.0);
    }
    // Function 50 reads the simulation enemy.
    store.parameters.simulation.enemy = Some(20);
    assert_eq!(store.value(50, &mut f).unwrap(), 2.0);
    store.parameters.simulation.enemy = Some(21);
    assert_eq!(
        store.value(50, &mut f),
        Err(Error::FailedCheck(INVALID_OBJECT))
    );
    store.parameters.simulation.member = Some(10);
    assert_eq!(store.value(31, &mut f).unwrap(), 300.0);
    assert_eq!(store.class_index(31, 10, &mut f).unwrap(), 7);
    store.parameters.online.member = Some(STALKER);
    store.parameters.online.enemy = Some(DOG);
    assert_eq!(store.value(0, &mut f).unwrap(), 10.0);
    assert_eq!(store.value(23, &mut f).unwrap(), 17.0);
    assert_eq!(store.value(42, &mut f).unwrap(), 6.0);
    assert_eq!(store.value(49, &mut f).unwrap(), 4.0);
    // Function 9: no item, 0; an owner answers through the item.
    assert_eq!(store.value(9, &mut f).unwrap(), 0.0);
    store.parameters.online.member_item = Some(RIFLE);
    assert_eq!(store.value(9, &mut f).unwrap(), 2.0);
    assert_eq!(
        f.asked.last(),
        Some(&(RIFLE, TypeKind::Detector, Role::Item))
    );
    store.parameters.online.member = Some(DOG);
    assert_eq!(store.value(9, &mut f).unwrap(), 1.0);
    assert_eq!(
        f.asked.last(),
        Some(&(DOG, TypeKind::Detector, Role::Party))
    );
    // Function 45 of a member that is not an inventory owner: 0.
    assert_eq!(store.value(45, &mut f).unwrap(), 0.0);
    // An input of an empty slot.
    assert_eq!(store.value(61, &mut f), Err(Error::EmptySlot(61)));
}
