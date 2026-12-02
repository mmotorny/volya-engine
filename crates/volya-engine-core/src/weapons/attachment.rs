// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Weapons on bodies (docs/behavior/weapon-attachment.md, WP-18, cited by
//! section): a weapon's keys (1) and offsets (2), its strapped mark (3),
//! the holder's bones and the direction bone's choice (4), the transform
//! update (5) and the player's torso motions by the item in its hands (7).
//! A stalker's torso by the item is the stalker motions' (6,
//! [`crate::stalker_motions`]); which item a holder holds and the stalker's
//! object handler are CH-20's.

use std::io;

use crate::config::{Config, value};
use crate::motion_playback::MotionId;
use crate::torch::{Mat4, Vec3, attach_offset, multiply};

/// `f32(π/180)` (2).
pub const DEGREE: f32 = 0.017_453_292;

/// The offset of three angles in degrees and a translation (2).
pub fn offset(degrees: Vec3, translation: Vec3) -> Mat4 {
    attach_offset(degrees.map(|a| a * DEGREE), translation)
}

/// A weapon section's keys (1.1, 1.2).
#[derive(Clone, Debug, PartialEq)]
pub struct MountKeys {
    /// `hand_dependence`, required (1.1).
    pub hand_dependence: i64,
    /// `single_handed`, true when absent (1.1; no reader, believed unused).
    pub single_handed: bool,
    /// The hold offset *O*h: `orientation` and `position`, required (1.2).
    pub hold: Mat4,
    /// The strap offset *O*s: from `strap_orientation` and
    /// `strap_position` when both are present, else a copy of *O*h (1.2).
    pub strap: Mat4,
    /// `strap_bone0`, `strap_bone1`, when present (1.2).
    pub strap_bones: [Option<String>; 2],
    /// The can-strap flag: all four strap keys present (1.2).
    pub can_strap: bool,
}

impl MountKeys {
    /// Weapon section `section`'s keys; a missing required key is fatal
    /// (ltx-config.md 11).
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let floats = |key: &str| system.read(section, key).map(value::floats::<3>);
        let present = |key: &str| system.get(section, key).is_some();
        let bone = |key: &str| {
            let v = system.get(section, key)?;
            Some(value::unquote(v.unwrap_or("").trim()).to_owned())
        };
        let hand_dependence = value::int(system.read(section, "hand_dependence")?);
        let single_handed =
            (system.get(section, "single_handed").flatten()).is_none_or(value::bool);
        let hold = offset(floats("orientation")?, floats("position")?);
        let strap_bones = [bone("strap_bone0"), bone("strap_bone1")];
        let mut can_strap = strap_bones.iter().all(Option::is_some);
        let strap = if present("strap_position") && present("strap_orientation") {
            offset(floats("strap_orientation")?, floats("strap_position")?)
        } else {
            can_strap = false;
            hold
        };
        Ok(Self {
            hand_dependence,
            single_handed,
            hold,
            strap,
            strap_bones,
            can_strap,
        })
    }

    /// The offset of step 8 (5.2): *O*s while `strapped`, else *O*h.
    pub fn offset(&self, strapped: bool) -> &Mat4 {
        if strapped { &self.strap } else { &self.hold }
    }
}

/// The weapon's own part of the update (3, 5.2): its strapped mark and
/// the frame of its last update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mount {
    /// The strapped mark (3); clear when the weapon is made (1.2).
    pub strapped: bool,
    /// The frame of the last update (5.2 step 1).
    pub frame: Option<u64>,
}

impl Mount {
    /// A stalker's bone query with the weapon in its active slot (3,
    /// 4.1): the mark becomes the object handler's fact 2.
    pub fn bone_query(&mut self, fact_2: bool) {
        self.strapped = fact_2;
    }

    /// `weapon_strapped()`, `weapon_unstrapped()` and the stalker's torso
    /// rule's strapped test (3; X 10.2) on the weapon in the active slot,
    /// the object handler in state `handler_state`: when the weapon can
    /// be strapped and the state is not 3 – 6, the mark becomes fact 2.
    /// `None` while the test does not apply (the members answer false),
    /// else the mark.
    pub fn strapped_test(
        &mut self,
        can_strap: bool,
        handler_state: u32,
        fact_2: bool,
    ) -> Option<bool> {
        if !can_strap || (3..=6).contains(&handler_state) {
            return None;
        }
        self.strapped = fact_2;
        Some(self.strapped)
    }

    /// The weapon leaves its holder (5.4): after its update, the mark is
    /// cleared.
    pub fn left(&mut self) {
        self.strapped = false;
    }

    /// Step 1 (5.2): whether the update runs in frame `frame` (once per
    /// frame), recording it.
    pub fn runs(&mut self, frame: u64) -> bool {
        self.frame.replace(frame) != Some(frame)
    }
}

/// A holder (4.1, 5.2 steps 2 – 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder<'a> {
    Player,
    /// A stalker: its object handler's fact 2 (TODO(#1132): CH-20's), the
    /// flag *a* of the front entry of its queue of script animations
    /// (false with the queue empty) and its corpse-model flag (CI 8.3).
    Stalker {
        fact_2: bool,
        front_a: bool,
        corpse_model: bool,
        strap_bones: [&'a Option<String>; 2],
    },
    Trader,
    /// Monsters answer no bones (4.1): what the update then does is
    /// unestablished.
    Monster,
    /// A holder that is not a living being (an inventory box, a vehicle).
    Other,
}

/// The holder's three bones (4.1): origin, direction and alternative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HolderBones {
    pub origin: String,
    pub direction: String,
    pub alternative: String,
}

/// The holder section's `weapon_bone0` … `weapon_bone2` (4.1), as its
/// section has them (`None` for a missing key).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeaponBones(pub [Option<String>; 3]);

impl WeaponBones {
    /// Section `section`'s.
    pub fn read(system: &Config, section: &str) -> Self {
        let key = |k: &str| {
            let v = system.get(section, k).flatten()?;
            Some(value::unquote(v.trim()).to_owned())
        };
        Self([
            key("weapon_bone0"),
            key("weapon_bone1"),
            key("weapon_bone2"),
        ])
    }
}

/// The trader's fixed bones (4.1).
pub const TRADER_BONES: [&str; 3] = ["bip01_r_hand", "bip01_l_finger1", "bip01_r_finger2"];

impl HolderBones {
    /// `holder`'s answer (4.1), its section's weapon bones `own`, with the
    /// weapon `mount` in its active slot: a stalker's query sets the mark
    /// to fact 2 (3). `None` for a monster or another holder (no bones),
    /// or when a name is missing (no shipped section or weapon lacks one;
    /// what the original then looks up is unestablished).
    pub fn of(holder: Holder<'_>, own: &WeaponBones, mount: &mut Mount) -> Option<Self> {
        let name = |n: &Option<String>| n.clone();
        let bones = |o: Option<String>, d: Option<String>, a: Option<String>| {
            Some(Self {
                origin: o?,
                direction: d?,
                alternative: a?,
            })
        };
        let [b0, b1, b2] = &own.0;
        match holder {
            Holder::Player => bones(name(b0), name(b1), name(b2)),
            Holder::Trader => {
                let [o, d, a] = TRADER_BONES.map(|b| Some(b.to_owned()));
                bones(o, d, a)
            }
            Holder::Stalker {
                fact_2,
                front_a,
                strap_bones: [s0, s1],
                ..
            } => {
                mount.bone_query(fact_2);
                if mount.strapped {
                    return bones(name(s0), name(s1), name(s1));
                }
                let direction = if front_a { b2 } else { b1 };
                bones(name(b0), name(direction), name(b2))
            }
            Holder::Monster | Holder::Other => None,
        }
    }
}

/// 4.2: whether the alternative bone gives the direction: the weapon's
/// `hand_dependence` 1, its hand state reload (3) or the holder's health
/// (believed) not above 0.
pub fn uses_alternative(hand_dependence: i64, reloading: bool, holder_health: f32) -> bool {
    hand_dependence == 1 || reloading || holder_health <= 0.0
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn row(m: &Mat4, r: usize) -> Vec3 {
    [m[r][0], m[r][1], m[r][2]]
}

/// The hand matrix *M* (5.2 step 7) of the origin bone's model matrix
/// `origin`, the direction bone's `direction` and the holder's transform
/// `holder`.
pub fn hand_matrix(origin: &Mat4, direction: &Mat4, holder: &Mat4) -> Mat4 {
    let po = row(origin, 3);
    let j = row(origin, 1);
    let d = sub(row(direction, 3), po);
    if dot(d, d).sqrt() < 1e-7 {
        let mut m = *holder;
        m[3] = [po[0], po[1], po[2], 1.0];
        return m;
    }
    let scale = |v: Vec3| {
        let k = (1.0 / dot(v, v)).sqrt();
        v.map(|c| c * k)
    };
    let d = scale(d);
    let n = cross(j, d);
    let u = scale(cross(d, n));
    let m = [
        [n[0], n[1], n[2], 0.0],
        [u[0], u[1], u[2], 0.0],
        [d[0], d[1], d[2], 0.0],
        [po[0], po[1], po[2], 1.0],
    ];
    multiply(&m, holder)
}

/// Step 8 (5.2): the weapon's transform *O* · *M*.
pub fn weapon_transform(offset: &Mat4, hand: &Mat4) -> Mat4 {
    multiply(offset, hand)
}

/// What the update reads of a weapon and its holder (5.2).
#[derive(Clone, Copy, Debug)]
pub struct UpdateInputs<'a> {
    pub frame: u64,
    /// The holder; `None` without one.
    pub holder: Option<Holder<'a>>,
    /// The game type (step 3): 1 single play.
    pub game_type: u32,
    /// The holder's transform.
    pub holder_transform: Mat4,
    /// The weapon is in its holder's list of attached items (step 5).
    pub attached: bool,
    /// The weapon's hand state is reload (4.2).
    pub reloading: bool,
    /// The holder's health (4.2).
    pub holder_health: f32,
}

/// The weapon's transform update (5.2) on `mount` with `keys`, its
/// holder's section's weapon bones `own`; `bone` gives a bone's model
/// matrix in the holder's model by name (computed for the frame, step 6),
/// `None` when the model lacks it. The weapon's new transform, or `None`
/// when it is left as it is.
pub fn update(
    mount: &mut Mount,
    keys: &MountKeys,
    own: &WeaponBones,
    inputs: &UpdateInputs<'_>,
    bone: &dyn Fn(&str) -> Option<Mat4>,
) -> Option<Mat4> {
    if !mount.runs(inputs.frame) {
        return None;
    }
    let holder = inputs.holder?;
    match holder {
        Holder::Other if inputs.game_type <= 1 => return None,
        Holder::Other => {
            let o = keys.offset(mount.strapped);
            return Some(multiply(o, &inputs.holder_transform));
        }
        Holder::Stalker {
            corpse_model: true, ..
        } => return None,
        _ if inputs.attached => return None,
        _ => {}
    }
    let bones = HolderBones::of(holder, own, mount)?;
    let alternative =
        uses_alternative(keys.hand_dependence, inputs.reloading, inputs.holder_health);
    let direction = if alternative {
        &bones.alternative
    } else {
        &bones.direction
    };
    let m = hand_matrix(
        &bone(&bones.origin)?,
        &bone(direction)?,
        &inputs.holder_transform,
    );
    Some(weapon_transform(keys.offset(mount.strapped), &m))
}

/// The player's torso motions by the item in its hands (7).
// TODO(#1893): the player's model plays no motions, so nothing calls this.
pub mod player_torso {
    use super::MotionId;

    /// The posture prefixes, in table-set order (7.1).
    pub const POSTURES: [&str; 3] = ["norm", "cr", "cl"];
    /// Slots 1 … 13 (7.1).
    pub const SLOTS: usize = 13;
    /// The entries of a slot table (7.1).
    pub const ENTRIES: usize = 18;

    /// The posture (7.2, `PM` 3).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Posture {
        Standing,
        Crouched,
        Climbing,
    }

    /// The entry names of a slot table (7.1), `p` the prefix, `s` the slot.
    pub fn entry_names(p: &str, s: usize) -> [String; ENTRIES] {
        let torso = |n: &str| format!("{p}_torso_{s}_{n}");
        let all = |n: &str| format!("{p}_all_{s}_{n}");
        [
            torso("aim_1"),
            torso("aim_2"),
            torso("aim_3"),
            torso("escape_0"),
            torso("aim_0"),
            torso("holster_0"),
            torso("draw_0"),
            torso("drop_0"),
            torso("reload_0"),
            torso("reload_1"),
            torso("reload_2"),
            torso("attack_1"),
            torso("attack_0"),
            torso("attack_1"),
            torso("attack_2"),
            all("attack_0"),
            all("attack_1"),
            all("attack_2"),
        ]
    }

    /// The tables of the player's model (7.1).
    #[derive(Clone, Debug, PartialEq)]
    pub struct Tables {
        /// By posture, slot − 1, entry.
        slots: Vec<[[Option<MotionId>; ENTRIES]; SLOTS]>,
        /// The default torso by posture.
        defaults: [Option<MotionId>; 3],
    }

    impl Tables {
        /// The tables, `cycle` finding a cycle of the model by name (S10 2).
        pub fn new(cycle: &dyn Fn(&str) -> Option<MotionId>) -> Self {
            let slots = POSTURES
                .iter()
                .map(|p| std::array::from_fn(|s| entry_names(p, s + 1).map(|n| cycle(&n))))
                .collect();
            let defaults = POSTURES.map(|p| cycle(&format!("{p}_torso_0_aim_0")));
            Self { slots, defaults }
        }

        /// Entry `e` of slot `s`'s table in posture `p`'s set.
        pub fn entry(&self, p: Posture, s: usize, e: usize) -> Option<MotionId> {
            let table = (1..=SLOTS)
                .contains(&s)
                .then(|| &self.slots[p as usize][s - 1])?;
            table[e]
        }

        /// Posture `p`'s default torso.
        pub fn default_torso(&self, p: Posture) -> Option<MotionId> {
            self.defaults[p as usize]
        }
    }

    /// The step of a `tri_state_reload` weapon's reload (`WR` 6).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ReloadStep {
        Open,
        Add,
        Close,
    }

    /// The item in the player's hands with a first-person part (7.2),
    /// with its hand state.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum HandItem {
        /// A weapon while the active slot is slot 0 (the knife's, `AS`).
        WeaponInSlot0 { state: u8 },
        /// Any other weapon: zoomed (`WZ`), and the reload step of one
        /// with `tri_state_reload`.
        Weapon {
            state: u8,
            zoomed: bool,
            tri_state: Option<ReloadStep>,
        },
        /// A grenade or the bolt (`TH` 2).
        Missile { state: u8 },
        /// An artefact (the meanings of its states are unestablished).
        Artefact { state: u8 },
    }

    /// What the choice reads (7.2).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Inputs {
        pub posture: Posture,
        /// The movement state has a direction flag (forward, back, left,
        /// right).
        pub direction: bool,
        /// The movement index *m* (0 … 3; its walk and run split
        /// believed).
        pub movement: usize,
        /// The legs keep the posture's idle (believed).
        pub still: bool,
        /// The item with a first-person part in the hands and its
        /// `animation_slot`.
        pub item: Option<(HandItem, usize)>,
    }

    /// The torso entry chosen (7.2).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Entry {
        /// The movement row's entry *m*.
        Movement,
        Torso(usize),
        /// A whole-body entry, also given to the legs and the third motion.
        WholeBody(usize),
    }

    /// The entry for `item` (7.2's table).
    pub fn entry(item: HandItem, still: bool) -> Entry {
        use Entry::{Movement, Torso, WholeBody};
        match item {
            HandItem::WeaponInSlot0 { state } => match state {
                1 if still => WholeBody(15),
                1 => Torso(12),
                2 if still => WholeBody(16),
                2 => Torso(13),
                3 => Torso(8),
                4 => Torso(6),
                5 => Torso(5),
                _ => Movement,
            },
            HandItem::Weapon {
                state,
                zoomed,
                tri_state,
            } => match state {
                0 if zoomed => Torso(4),
                1 | 2 if zoomed => Torso(12),
                1 | 2 => Torso(11),
                3 => Torso(match tri_state {
                    Some(ReloadStep::Add) => 9,
                    Some(ReloadStep::Close) => 10,
                    Some(ReloadStep::Open) | None => 8,
                }),
                4 => Torso(6),
                5 => Torso(5),
                _ => Movement,
            },
            HandItem::Missile { state } => match (state, still) {
                (1, _) | (0 | 9, _) => Torso(6),
                (3, true) => WholeBody(15),
                (4, true) => WholeBody(16),
                (5 | 6, true) => WholeBody(17),
                (3, false) => Torso(12),
                (4, false) => Torso(13),
                (5 | 6, false) => Torso(14),
                (7, true) => Torso(4),
                (8, _) => Torso(5),
                _ => Movement,
            },
            HandItem::Artefact { state } => match state {
                1 => Torso(6),
                2 => Torso(5),
                4 => Torso(4),
                _ => Movement,
            },
        }
    }

    /// The motions chosen (7.2): the torso's and, for a whole-body entry,
    /// the one also given to the legs and the third motion.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Choice {
        pub torso: Option<MotionId>,
        pub whole_body: Option<MotionId>,
    }

    /// The choice (7.2). `None` while climbing with a direction flag: the
    /// torso then takes the legs' motion for that direction first
    /// (TODO(#1739): which motion that is is unestablished). The drop rule
    /// (entry 7) is believed never to hold and is left out.
    pub fn choose(tables: &Tables, inputs: &Inputs) -> Option<Choice> {
        let p = inputs.posture;
        if p == Posture::Climbing && inputs.direction {
            return None;
        }
        let default = Choice {
            torso: tables.default_torso(p),
            whole_body: None,
        };
        let Some((item, slot)) = inputs.item else {
            return Some(default);
        };
        let pick = |e: usize| tables.entry(p, slot, e);
        let chosen = match entry(item, inputs.still) {
            Entry::Movement => pick(inputs.movement.min(3)).map(|m| (m, false)),
            Entry::Torso(e) => pick(e).map(|m| (m, false)),
            Entry::WholeBody(e) => pick(e).map(|m| (m, true)),
        };
        Some(match chosen {
            Some((m, whole)) => Choice {
                torso: Some(m),
                whole_body: whole.then_some(m),
            },
            None => default,
        })
    }
}

#[cfg(test)]
mod tests;
