// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::player_torso::{self, Choice, Entry, HandItem, Inputs, Posture, ReloadStep, Tables};
use super::*;
use volya_engine_formats::ltx;

const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

fn config(text: &str) -> Config {
    ltx::parse(text.as_bytes()).unwrap()
}

fn at(p: Vec3) -> Mat4 {
    let mut m = IDENTITY;
    m[3] = [p[0], p[1], p[2], 1.0];
    m
}

#[track_caller]
fn near(got: &Mat4, want: &Mat4) {
    let close = (0..4).all(|r| (0..4).all(|c| (got[r][c] - want[r][c]).abs() < 1e-4));
    assert!(close, "{got:?} != {want:?}");
}

/// A shotgun-like section: a 30° hold, all four strap keys.
const STRAPPED: &str = "[gun]\nhand_dependence = 1\nposition = -0.026, -0.096, 0.045\n\
    orientation = 0, 30, 0\nstrap_bone0 = bip01_spine2\nstrap_bone1 = bip01_spine1\n\
    strap_position = -0.26, -0.11, 0.15\nstrap_orientation = -15, -9, 110\n\
    [pistol]\nhand_dependence = 1\nsingle_handed = 1\nposition = 0, 0\norientation = 0, 0, 1\n\
    [half]\nhand_dependence = 2\nsingle_handed = 0\nposition = 1, 2, 3\norientation = 0, 0, 0\n\
    strap_bone0 = a\nstrap_bone1 = b\nstrap_position = 1, 1, 1\n\
    [no_hand]\nposition = 0, 0, 0\norientation = 0, 0, 0\n";

/// 1.2, 2: the offsets in degrees, the can-strap flag only with all four
/// strap keys, a strap offset copying the hold offset otherwise.
#[test]
fn keys_and_offsets() {
    let system = config(STRAPPED);
    let gun = MountKeys::read(&system, "gun").unwrap();
    assert!(gun.can_strap && gun.single_handed);
    assert_eq!(gun.hand_dependence, 1);
    // 2's worked example (rounded).
    near(
        &gun.hold,
        &[
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.8660, -0.5, 0.0],
            [0.0, 0.5, 0.8660, 0.0],
            [-0.026, -0.096, 0.045, 1.0],
        ],
    );
    near(
        &gun.strap,
        &[
            [-0.3684, -0.9281, -0.0535, 0.0],
            [0.8938, -0.3378, -0.2949, 0.0],
            [0.2556, -0.1564, 0.9540, 0.0],
            [-0.26, -0.11, 0.15, 1.0],
        ],
    );
    assert_eq!(gun.strap_bones[0].as_deref(), Some("bip01_spine2"));
    // A missing component reads 0 (1.2).
    let pistol = MountKeys::read(&system, "pistol").unwrap();
    assert!(!pistol.can_strap && pistol.single_handed);
    assert_eq!(pistol.hold[3], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(pistol.strap, pistol.hold);
    // Strap bones and position but no orientation: no strapping.
    let half = MountKeys::read(&system, "half").unwrap();
    assert!(!half.can_strap && !half.single_handed);
    assert_eq!(half.strap, half.hold);
    assert_eq!(half.offset(true), &half.hold);
    // `hand_dependence` is required.
    assert!(MountKeys::read(&system, "no_hand").is_err());
    assert_eq!(
        offset([0.0, 0.0, 180.0], [0.0; 3])[0][0],
        (180.0 * DEGREE).cos()
    );
}

/// 3: the mark follows fact 2 at a stalker's bone query and at the
/// strapped test, which applies only to a weapon that can be strapped
/// outside the handler's states 3 – 6; it is cleared on leaving.
#[test]
fn the_strapped_mark() {
    let mut m = Mount::default();
    assert!(!m.strapped);
    m.bone_query(true);
    assert!(m.strapped);
    assert_eq!(m.strapped_test(false, 0, false), None);
    assert!(m.strapped);
    assert_eq!(m.strapped_test(true, 4, false), None);
    assert!(m.strapped);
    assert_eq!(m.strapped_test(true, 2, false), Some(false));
    assert_eq!(m.strapped_test(true, 7, true), Some(true));
    m.left();
    assert!(!m.strapped);
}

fn stalker_bones() -> WeaponBones {
    WeaponBones(["b0", "b1", "b2"].map(|b| Some(b.to_owned())))
}

/// 4.1: each holder's bones; a stalker's strapped row with fact 2, its
/// direction bone by flag *a*.
#[test]
fn holder_bones() {
    let own = stalker_bones();
    let straps = [Some("s0".to_owned()), Some("s1".to_owned())];
    let mut m = Mount::default();
    let names = |b: Option<HolderBones>| {
        let b = b.unwrap();
        [b.origin, b.direction, b.alternative]
    };
    assert_eq!(
        names(HolderBones::of(Holder::Player, &own, &mut m)),
        ["b0", "b1", "b2"]
    );
    assert_eq!(
        names(HolderBones::of(
            Holder::Trader,
            &WeaponBones::default(),
            &mut m
        )),
        TRADER_BONES
    );
    let stalker = |fact_2, front_a| Holder::Stalker {
        fact_2,
        front_a,
        corpse_model: false,
        strap_bones: [&straps[0], &straps[1]],
    };
    assert_eq!(
        names(HolderBones::of(stalker(false, true), &own, &mut m)),
        ["b0", "b2", "b2"]
    );
    assert!(!m.strapped);
    assert_eq!(
        names(HolderBones::of(stalker(true, true), &own, &mut m)),
        ["s0", "s1", "s1"]
    );
    assert!(m.strapped);
    // The player's query never touches the mark.
    HolderBones::of(Holder::Player, &own, &mut m);
    assert!(m.strapped);
    assert_eq!(HolderBones::of(Holder::Monster, &own, &mut m), None);
    let missing = WeaponBones([Some("b0".into()), None, Some("b2".into())]);
    assert_eq!(HolderBones::of(Holder::Player, &missing, &mut m), None);
    assert!(uses_alternative(1, false, 1.0));
    assert!(uses_alternative(0, true, 1.0));
    assert!(uses_alternative(0, false, 0.0));
    assert!(!uses_alternative(0, false, 0.5));
}

/// 5.2 step 7: the hand matrix's z axis runs from the origin toward the
/// direction bone; with the two together, the holder's rotation and the
/// model-space position.
#[test]
fn the_hand_matrix() {
    let holder = at([10.0, 0.0, 0.0]);
    let m = hand_matrix(&at([0.0, 1.0, 0.0]), &at([0.0, 1.0, 2.0]), &holder);
    near(
        &m,
        &[
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [10.0, 1.0, 0.0, 1.0],
        ],
    );
    // n = j × d is not normalised: a j of length 2 doubles row 0.
    let mut origin = at([0.0; 3]);
    origin[1] = [0.0, 2.0, 0.0, 0.0];
    let m = hand_matrix(&origin, &at([0.0, 0.0, 1.0]), &IDENTITY);
    assert_eq!(m[0][..3], [2.0, 0.0, 0.0]);
    assert_eq!(m[1][..3], [0.0, 1.0, 0.0]);
    let m = hand_matrix(&at([1.0, 2.0, 3.0]), &at([1.0, 2.0, 3.0]), &holder);
    assert_eq!(m[3], [1.0, 2.0, 3.0, 1.0]);
    assert_eq!(m[0], holder[0]);
}

fn inputs(holder: Option<Holder<'_>>, frame: u64) -> UpdateInputs<'_> {
    UpdateInputs {
        frame,
        holder,
        game_type: 1,
        holder_transform: at([0.0, 0.0, 5.0]),
        attached: false,
        reloading: false,
        holder_health: 1.0,
    }
}

/// 5.2: once per frame; nothing without a holder, for another holder in
/// single play, an attached weapon or a corpse model; otherwise *O* · *M*
/// with the alternative bone (`hand_dependence` 1), *O*s while strapped.
#[test]
fn the_update() {
    let system = config(STRAPPED);
    let keys = MountKeys::read(&system, "gun").unwrap();
    let own = stalker_bones();
    let bone = |name: &str| match name {
        "b0" => Some(at([0.0, 1.0, 0.0])),
        "b1" => Some(at([1.0, 1.0, 0.0])),
        "b2" => Some(at([0.0, 1.0, 1.0])),
        "bip01_spine2" => Some(at([0.0, 1.5, 0.0])),
        "bip01_spine1" => Some(at([0.0, 1.0, 0.2])),
        _ => None,
    };
    let mut m = Mount::default();
    let player = inputs(Some(Holder::Player), 1);
    let x = update(&mut m, &keys, &own, &player, &bone).unwrap();
    let hand = hand_matrix(
        &at([0.0, 1.0, 0.0]),
        &at([0.0, 1.0, 1.0]),
        &player.holder_transform,
    );
    near(&x, &multiply(&keys.hold, &hand));
    assert_eq!(update(&mut m, &keys, &own, &player, &bone), None);
    let mut m = Mount::default();
    assert_eq!(update(&mut m, &keys, &own, &inputs(None, 1), &bone), None);
    assert_eq!(
        update(&mut m, &keys, &own, &inputs(Some(Holder::Other), 2), &bone),
        None
    );
    let mut other = inputs(Some(Holder::Other), 3);
    other.game_type = 2;
    let x = update(&mut m, &keys, &own, &other, &bone).unwrap();
    near(&x, &multiply(&keys.hold, &other.holder_transform));
    let mut attached = inputs(Some(Holder::Player), 4);
    attached.attached = true;
    assert_eq!(update(&mut m, &keys, &own, &attached, &bone), None);
    let straps = &keys.strap_bones;
    let stalker = |fact_2, corpse_model| Holder::Stalker {
        fact_2,
        front_a: false,
        corpse_model,
        strap_bones: [&straps[0], &straps[1]],
    };
    let corpse = inputs(Some(stalker(true, true)), 5);
    assert_eq!(update(&mut m, &keys, &own, &corpse, &bone), None);
    assert!(!m.strapped);
    let strapped = inputs(Some(stalker(true, false)), 6);
    let x = update(&mut m, &keys, &own, &strapped, &bone).unwrap();
    assert!(m.strapped);
    let back = hand_matrix(
        &at([0.0, 1.5, 0.0]),
        &at([0.0, 1.0, 0.2]),
        &strapped.holder_transform,
    );
    near(&x, &multiply(&keys.strap, &back));
    // A bone the model lacks: left as it is.
    let mut m = Mount::default();
    let none = |_: &str| None;
    assert_eq!(update(&mut m, &keys, &own, &player, &none), None);
}

fn id(definition: u16) -> MotionId {
    MotionId { set: 1, definition }
}

/// 7.1: the names of a slot table.
#[test]
fn table_names() {
    let names = player_torso::entry_names("norm", 5);
    assert_eq!(names[0], "norm_torso_5_aim_1");
    assert_eq!(names[3], "norm_torso_5_escape_0");
    assert_eq!(names[11], names[13]);
    assert_eq!(names[12], "norm_torso_5_attack_0");
    assert_eq!(names[17], "norm_all_5_attack_2");
}

/// A model with every entry of slots 2 and 7 standing, `id(e)` for
/// entry e, slot 7's whole-body entries `id(100 + e)`, and the standing
/// default torso `id(99)`.
fn tables() -> Tables {
    Tables::new(&|name: &str| {
        if name == "norm_torso_0_aim_0" {
            return Some(id(99));
        }
        for s in [2, 7] {
            let names = player_torso::entry_names("norm", s);
            if let Some(e) = names.iter().position(|n| n == name) {
                return Some(if e >= 15 {
                    id(100 + e as u16)
                } else {
                    id(e as u16)
                });
            }
        }
        None
    })
}

/// 7.2: the entries by item and hand state.
#[test]
fn torso_entries() {
    use Entry::{Movement, Torso, WholeBody};
    let knife = |state| HandItem::WeaponInSlot0 { state };
    assert_eq!(player_torso::entry(knife(1), true), WholeBody(15));
    assert_eq!(player_torso::entry(knife(1), false), Torso(12));
    assert_eq!(player_torso::entry(knife(2), false), Torso(13));
    assert_eq!(player_torso::entry(knife(0), true), Movement);
    let weapon = |state, zoomed, tri_state| HandItem::Weapon {
        state,
        zoomed,
        tri_state,
    };
    assert_eq!(player_torso::entry(weapon(0, true, None), true), Torso(4));
    assert_eq!(player_torso::entry(weapon(0, false, None), true), Movement);
    assert_eq!(player_torso::entry(weapon(2, false, None), true), Torso(11));
    assert_eq!(player_torso::entry(weapon(1, true, None), true), Torso(12));
    let add = Some(ReloadStep::Add);
    assert_eq!(player_torso::entry(weapon(3, false, add), true), Torso(9));
    assert_eq!(player_torso::entry(weapon(3, false, None), true), Torso(8));
    assert_eq!(player_torso::entry(weapon(6, false, None), true), Movement);
    let missile = |state| HandItem::Missile { state };
    assert_eq!(player_torso::entry(missile(5), true), WholeBody(17));
    assert_eq!(player_torso::entry(missile(5), false), Torso(14));
    assert_eq!(player_torso::entry(missile(7), true), Torso(4));
    assert_eq!(player_torso::entry(missile(7), false), Movement);
    assert_eq!(player_torso::entry(missile(9), false), Torso(6));
    let artefact = |state| HandItem::Artefact { state };
    assert_eq!(player_torso::entry(artefact(2), true), Torso(5));
    assert_eq!(player_torso::entry(artefact(3), true), Movement);
}

/// 7.2: the choice from the tables, the default torso without an item or
/// for an entry the model lacks; nothing chosen while climbing with a
/// direction (#1739).
#[test]
fn torso_choice() {
    let t = tables();
    let mut i = Inputs {
        posture: Posture::Standing,
        direction: true,
        movement: 2,
        still: false,
        item: None,
    };
    let torso = |m| Choice {
        torso: Some(m),
        whole_body: None,
    };
    assert_eq!(player_torso::choose(&t, &i), Some(torso(id(99))));
    let rifle = HandItem::Weapon {
        state: 0,
        zoomed: false,
        tri_state: None,
    };
    i.item = Some((rifle, 2));
    assert_eq!(player_torso::choose(&t, &i), Some(torso(id(2))));
    i.item = Some((HandItem::Missile { state: 4 }, 7));
    i.still = true;
    let whole = Some(id(116));
    assert_eq!(
        player_torso::choose(&t, &i),
        Some(Choice {
            torso: whole,
            whole_body: whole
        })
    );
    // A slot without motions, crouched without tables: the default.
    i.item = Some((HandItem::Missile { state: 4 }, 3));
    assert_eq!(player_torso::choose(&t, &i), Some(torso(id(99))));
    i.posture = Posture::Crouched;
    i.item = Some((rifle, 2));
    assert_eq!(
        player_torso::choose(&t, &i),
        Some(Choice {
            torso: None,
            whole_body: None
        })
    );
    i.posture = Posture::Climbing;
    assert_eq!(player_torso::choose(&t, &i), None);
    i.direction = false;
    assert!(player_torso::choose(&t, &i).is_some());
}
