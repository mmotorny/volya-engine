// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! An item's transform as it leaves its holder
//! (docs/behavior/item-physics.md, cited by section): which transform
//! update an item kind runs (5.1, 5.1.1), the bones an owner answers with
//! (5.1), the position the update of the general items gives (5.1) and the
//! whole transform the update of artefacts, grenades and the bolt gives
//! (5.1.1), with their offsets. A weapon's is its transform update
//! (weapon-attachment.md 5, which settles 5.1.1 for weapons:
//! [`crate::core::weapons::attachment`]).

use crate::core::config::{Config, value};
use crate::core::torch::attach_offset;
use volya_engine_formats::model::{Mat4, multiply, transform_point};
use volya_engine_formats::object::Kind;

type Vec3 = [f32; 3];

/// The class ids of the grenades and the bolt (item-physics.md 1).
const MISSILES: [&str; 3] = ["G_F1", "G_RGD5", "II_BOLT"];

/// Which transform update an item runs as it leaves its holder (5.1,
/// 5.1.1), and how its shell is activated (5.2, 5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The items of 5.1: the position from the owner's position bone.
    Item,
    /// The torch: as [`Held::Item`], but never takes a parent's transform
    /// (5.2).
    Torch,
    /// Every weapon (5.1.1; weapon-attachment.md 5).
    Weapon,
    /// Artefacts (5.1.1).
    Artefact,
    /// The grenades and the bolt (5.1.1, 5.4).
    Missile,
}

impl Held {
    /// The update of an item of class id `class_id` and kind `kind`.
    pub fn of(class_id: &str, kind: Kind) -> Self {
        use crate::core::physics::shell::ItemBuild;
        match kind {
            Kind::Knife
            | Kind::MagazineWeapon
            | Kind::WeaponWithGrenadeLauncher
            | Kind::Shotgun => Self::Weapon,
            Kind::Torch => Self::Torch,
            _ if MISSILES.contains(&class_id) => Self::Missile,
            _ if ItemBuild::of(class_id) == ItemBuild::Artefact => Self::Artefact,
            _ => Self::Item,
        }
    }

    /// Whether its update sets the whole transform (5.1.1).
    pub fn whole(self) -> bool {
        matches!(self, Self::Weapon | Self::Artefact | Self::Missile)
    }

    /// Whether the update changes nothing for an item in the holder's list
    /// of attached objects: all but artefacts (5.1, 5.1.1).
    pub fn tests_attached(self) -> bool {
        self != Self::Artefact
    }

    /// 5.2: whether, leaving a holder that is not a living being, it first
    /// takes the holder's whole transform: the items but weapons, the
    /// torch, the grenades and the bolt (5.4).
    pub fn takes_parent_transform(self) -> bool {
        matches!(self, Self::Item | Self::Artefact)
    }
}

/// An owner (5.1) of an item that is not a weapon: its kind and what its
/// answer depends on (a stalker's strapped row is for weapons only,
/// weapon-attachment.md 4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Player,
    /// A stalker: the hand flag of its first queued script animation
    /// (false with the queue empty).
    Stalker {
        hand: bool,
    },
    Trader,
}

/// The bones an owner answers with (5.1): its position, direction and
/// third bone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnerBones {
    pub position: String,
    pub direction: String,
    pub third: String,
}

impl OwnerBones {
    /// Owner `owner`'s answer, its section `section`: `None` when a key
    /// naming a bone is missing (its bone number is then 65535, which the
    /// update uses unchecked, undefined in the original, 5.1: our choice,
    /// nothing changes; no shipped section lacks one).
    pub fn of(owner: Owner, system: &Config, section: &str) -> Option<Self> {
        let key = |section: &str, k: &str| {
            let v = system.get(section, k).flatten()?;
            Some(value::unquote(v.trim()).to_owned())
        };
        let bones = |p: String, d: String, t: String| Self {
            position: p,
            direction: d,
            third: t,
        };
        match owner {
            Owner::Player => Some(bones(
                key(section, "weapon_bone0")?,
                key(section, "weapon_bone1")?,
                key(section, "weapon_bone2")?,
            )),
            Owner::Trader => Some(bones(
                "bip01_r_hand".into(),
                "bip01_l_finger1".into(),
                "bip01_r_finger2".into(),
            )),
            Owner::Stalker { hand } => {
                let direction = if hand { "weapon_bone2" } else { "weapon_bone1" };
                Some(bones(
                    key(section, "weapon_bone0")?,
                    key(section, direction)?,
                    key(section, "weapon_bone2")?,
                ))
            }
        }
    }
}

fn row(m: &Mat4, r: usize) -> Vec3 {
    [m[r][0], m[r][1], m[r][2]]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn squared(a: Vec3) -> f32 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}

/// `a` normalised, left as it is when its squared length is not above
/// 1.1754944e-38 (5.1.1, step 2).
fn normalise(a: Vec3) -> Vec3 {
    let s = squared(a);
    if s > f32::MIN_POSITIVE {
        let l = s.sqrt();
        a.map(|c| c / l)
    } else {
        a
    }
}

/// 5.1: the position of an item leaving an owner whose position bone is
/// `p` and direction bone `d` (model-space bone matrices), the owner's
/// transform `owner`: the position bone's carried into the world, or the
/// model-space position itself when the direction between the two,
/// normalised, is shorter than 1e-7.
pub fn item_position(p: &Mat4, d: &Mat4, owner: &Mat4) -> Vec3 {
    let at = row(p, 3);
    let v = sub(row(d, 3), at);
    let n = squared(v).sqrt();
    let v = if n > 0.0 { v.map(|c| c / n) } else { v };
    if squared(v).sqrt() < 1e-7 {
        at
    } else {
        transform_point(owner, at)
    }
}

/// 5.1.1: the whole transform of an artefact, a grenade or the bolt
/// leaving a holder whose position bone is `p` and direction bone `d`,
/// the holder's transform `holder`, with `offset` (step 4).
pub fn held_transform(p: &Mat4, d: &Mat4, holder: &Mat4, offset: &Mat4) -> Mat4 {
    let c = row(p, 3);
    let v = sub(row(d, 3), c);
    let j = row(p, 1);
    let frame = |a: Vec3, b: Vec3, dir: Vec3| -> Mat4 {
        [
            [a[0], a[1], a[2], 0.0],
            [b[0], b[1], b[2], 0.0],
            [dir[0], dir[1], dir[2], 0.0],
            [c[0], c[1], c[2], 1.0],
        ]
    };
    let dir = normalise(v);
    let a = normalise(cross(j, dir));
    let b = normalise(cross(dir, a));
    let world = multiply(&frame(a, b, dir), holder);
    multiply(offset, &world)
}

/// 5.1.1, step 4: the attach offset of an artefact, grenade or the bolt
/// of section `section`: from `attach_angle_offset` (radians) and
/// `attach_position_offset` (zeros when missing, our choice), the
/// identity without `attach_angle_offset`.
pub fn attach_item_offset(system: &Config, section: &str) -> Mat4 {
    let get = |k: &str| system.get(section, k).flatten().map(value::floats::<3>);
    match get("attach_angle_offset") {
        Some(angles) => attach_offset(angles, get("attach_position_offset").unwrap_or_default()),
        None => volya_engine_formats::model::transform([0.0; 3], [0.0; 3]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::ltx;

    const IDENTITY: Mat4 = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];

    fn at(p: Vec3) -> Mat4 {
        let mut m = IDENTITY;
        m[3] = [p[0], p[1], p[2], 1.0];
        m
    }

    fn close(a: &Mat4, b: &Mat4) -> bool {
        (0..4).all(|r| (0..4).all(|c| (a[r][c] - b[r][c]).abs() < 1e-5))
    }

    fn config(text: &str) -> Config {
        ltx::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn kinds() {
        assert_eq!(Held::of("WP_AK74", Kind::MagazineWeapon), Held::Weapon);
        assert_eq!(Held::of("WP_KNIFE", Kind::Knife), Held::Weapon);
        assert_eq!(Held::of("G_F1", Kind::Item), Held::Missile);
        assert_eq!(Held::of("II_BOLT", Kind::Item), Held::Missile);
        assert_eq!(Held::of("AF_BAST", Kind::Item), Held::Artefact);
        assert_eq!(Held::of("SCRPTART", Kind::Item), Held::Artefact);
        assert_eq!(Held::of("TORCH_S", Kind::Torch), Held::Torch);
        assert_eq!(Held::of("II_MEDKI", Kind::Item), Held::Item);
        assert!(!Held::Artefact.tests_attached());
        assert!(Held::Missile.tests_attached());
        assert!(Held::Artefact.takes_parent_transform());
        assert!(!Held::Missile.takes_parent_transform());
        assert!(!Held::Weapon.takes_parent_transform());
        assert!(!Held::Torch.takes_parent_transform());
    }

    #[test]
    fn owners_answer_with_their_bones() {
        let system = config(
            "[actor]\nweapon_bone0 = bip01_r_finger1\nweapon_bone1 = bip01_l_finger1\n\
             weapon_bone2 = bip01_r_finger11\n\
             [stalker]\nweapon_bone0 = a\nweapon_bone1 = b\nweapon_bone2 = c\n[plain]\n",
        );
        let b = OwnerBones::of(Owner::Player, &system, "actor").unwrap();
        assert_eq!(
            (b.position.as_str(), b.direction.as_str(), b.third.as_str()),
            ("bip01_r_finger1", "bip01_l_finger1", "bip01_r_finger11")
        );
        let b = OwnerBones::of(Owner::Trader, &system, "").unwrap();
        assert_eq!(
            (b.position.as_str(), b.direction.as_str(), b.third.as_str()),
            ("bip01_r_hand", "bip01_l_finger1", "bip01_r_finger2")
        );
        let stalker = |hand| {
            let b = OwnerBones::of(Owner::Stalker { hand }, &system, "stalker").unwrap();
            (b.position, b.direction, b.third)
        };
        let s = |a: &str, b: &str, c: &str| (a.to_owned(), b.to_owned(), c.to_owned());
        assert_eq!(stalker(false), s("a", "b", "c"));
        assert_eq!(stalker(true), s("a", "c", "c"));
        assert_eq!(OwnerBones::of(Owner::Player, &system, "plain"), None);
    }

    #[test]
    fn an_item_takes_the_position_bone_in_the_world() {
        let owner = at([10.0, 0.0, 0.0]);
        let p = at([0.1, 1.2, 0.3]);
        assert_eq!(
            item_position(&p, &at([0.0, 1.0, 0.0]), &owner),
            [10.1, 1.2, 0.3]
        );
        // Both bones at one place: the model-space position itself.
        assert_eq!(item_position(&p, &p, &owner), [0.1, 1.2, 0.3]);
    }

    #[test]
    fn a_held_item_faces_from_its_position_bone_to_its_direction_bone() {
        // The direction along x, the position bone's second axis y: the
        // frame's rows a = y × x = −z, b = x × −z = y, x.
        let p = at([0.0, 1.0, 0.0]);
        let d = at([2.0, 1.0, 0.0]);
        let holder = at([5.0, 0.0, 0.0]);
        let expected: Mat4 = [
            [0.0, 0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [5.0, 1.0, 0.0, 1.0],
        ];
        let x = held_transform(&p, &d, &holder, &IDENTITY);
        assert!(close(&x, &expected), "{x:?}");
        // The offset first: a shift along the frame's third axis.
        let x = held_transform(&p, &d, &holder, &at([0.0, 0.0, 0.5]));
        assert!(
            (0..3).all(|c| (x[3][c] - [5.5, 1.0, 0.0][c]).abs() < 1e-5),
            "{x:?}"
        );
        // Two bones at one place: zero rows.
        let x = held_transform(&p, &p, &holder, &IDENTITY);
        assert_eq!(x[0][..3], [0.0; 3]);
        assert_eq!(x[2][..3], [0.0; 3]);
        assert_eq!(x[3][..3], [5.0, 1.0, 0.0]);
    }

    #[test]
    fn offsets() {
        let system = config(
            "[a]\nattach_angle_offset = 0, 1.5707964, 0\nattach_position_offset = 1, 0, 0\n[n]\n",
        );
        let a = attach_item_offset(&system, "a");
        let r = attach_offset([0.0, 1.570_796_4, 0.0], [1.0, 0.0, 0.0]);
        assert!(close(&a, &r));
        assert!(close(&attach_item_offset(&system, "n"), &IDENTITY));
    }
}
