// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A monster's velocity entries (monster-movement.md 2): read from its
//! section's `Velocity_*` keys, kept with their five numbers and as the
//! travel table its path is built with; and its accelerations (2.4).

use volya_engine_formats::ltx::{Config, value};

use super::tables::Kind;
use crate::stalker_movement::{TravelEntry, TravelTable};

/// The entries' codes (2.1, 2.3).
pub const CODE_ZERO: u32 = 0x02;
pub const CODE_RUN: u32 = 0x04;
pub const CODE_WALK: u32 = 0x08;
pub const CODE_STAND: u32 = 0x10;
pub const CODE_WALK_DAMAGED: u32 = 0x20;
pub const CODE_RUN_DAMAGED: u32 = 0x40;
pub const CODE_STEAL: u32 = 0x80;
pub const CODE_DRAG: u32 = 0x100;
pub const CODE_FORCED: u32 = 0x200;
pub const CODE_RUN_ATTACK: u32 = 0x400;

/// The eight keys read when the section loads, with their codes (2.1).
pub const KEYS: [(u32, &str); 8] = [
    (CODE_STAND, "Velocity_Stand"),
    (CODE_WALK, "Velocity_WalkFwdNormal"),
    (CODE_RUN, "Velocity_RunFwdNormal"),
    (CODE_WALK_DAMAGED, "Velocity_WalkFwdDamaged"),
    (CODE_RUN_DAMAGED, "Velocity_RunFwdDamaged"),
    (CODE_STEAL, "Velocity_Steal"),
    (CODE_DRAG, "Velocity_Drag"),
    (CODE_RUN_ATTACK, "Velocity_RunAttack"),
];

/// A velocity entry (2.1): metres per second, radians per second and the
/// two factors of the speed chains (5.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VelocityEntry {
    pub code: u32,
    pub speed: f32,
    pub body_turn_rate: f32,
    pub path_turn_rate: f32,
    pub min_factor: f32,
    pub max_factor: f32,
}

impl VelocityEntry {
    /// The entry of a missing key, and the zero entry's numbers: speed 0,
    /// turn rates 0, factors 1 (2.1).
    pub fn missing(code: u32) -> Self {
        VelocityEntry {
            code,
            speed: 0.0,
            body_turn_rate: 0.0,
            path_turn_rate: 0.0,
            min_factor: 1.0,
            max_factor: 1.0,
        }
    }

    /// The entry of a present value (2.1): split at commas into items 0 …
    /// 4, each read by `atof`; an item that isn't there reads 0.
    pub fn parse(code: u32, text: &str) -> Self {
        let mut items = [0.0f32; 5];
        for (slot, item) in items.iter_mut().zip(value::list(text)) {
            *slot = value::float(item);
        }
        let [
            speed,
            body_turn_rate,
            path_turn_rate,
            min_factor,
            max_factor,
        ] = items;
        VelocityEntry {
            code,
            speed,
            body_turn_rate,
            path_turn_rate,
            min_factor,
            max_factor,
        }
    }

    /// As a travel entry (2.2).
    pub fn travel(&self) -> TravelEntry {
        TravelEntry {
            code: self.code,
            speed: self.speed,
            path_turn_rate: self.path_turn_rate,
            body_turn_rate: self.body_turn_rate,
        }
    }
}

/// What a monster's section gives its movement (2): the entries of 2.1 by
/// code with the zero entry, those of single kinds kept apart (2.3), the
/// travel table and the accelerations (2.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Velocities {
    /// In increasing code.
    pub entries: Vec<VelocityEntry>,
    /// The chimera's `Velocity_Walk_Upper`.
    pub walk_upper: Option<VelocityEntry>,
    /// The controller's `Velocity_MoveFwd` and `Velocity_MoveBkwd`.
    pub move_forward: Option<VelocityEntry>,
    pub move_backward: Option<VelocityEntry>,
    pub table: TravelTable,
    /// `Accel_Calm` and `Accel_Aggressive`, m/s².
    pub calm: f32,
    pub aggressive: f32,
}

/// A key read without a presence test: a missing section or key is the
/// report's description (ltx-config).
fn required<'a>(system: &'a Config, section: &str, key: &str) -> Result<&'a str, String> {
    let Some(found) = system.section(section) else {
        return Err(format!("Can't open section '{section}'"));
    };
    match found.get(key) {
        Some(v) => Ok(v.unwrap_or("")),
        None => Err(format!("Can't find variable {key} in [{section}]")),
    }
}

impl Velocities {
    /// The velocities of a monster of kind `kind` from section `section`
    /// of `system`, as it loads (2.1, 2.3, 2.4). The entries a kind adds
    /// at its reinitialisation (2.3: jumps, invisibility) are its
    /// abilities' and behaviour's (TODO(#2047)).
    pub fn read(system: &Config, section: &str, kind: Kind) -> Result<Self, String> {
        let Some(found) = system.section(section) else {
            return Err(format!("Can't open section '{section}'"));
        };
        let mut entries: Vec<VelocityEntry> = KEYS
            .iter()
            .map(|&(code, key)| match found.get(key) {
                Some(v) => VelocityEntry::parse(code, v.unwrap_or("")),
                None => VelocityEntry::missing(code),
            })
            .collect();
        entries.push(VelocityEntry::missing(CODE_ZERO));
        entries.sort_by_key(|e| e.code);
        let apart = |key: &str| -> Result<VelocityEntry, String> {
            // Kept apart from the table: no code of its own (2.3).
            Ok(VelocityEntry::parse(0, required(system, section, key)?))
        };
        let walk_upper = match kind {
            Kind::Chimera => Some(apart("Velocity_Walk_Upper")?),
            _ => None,
        };
        let (move_forward, move_backward) = match kind {
            Kind::Controller => (
                Some(apart("Velocity_MoveFwd")?),
                Some(apart("Velocity_MoveBkwd")?),
            ),
            _ => (None, None),
        };
        let calm = value::float(required(system, section, "Accel_Calm")?);
        let aggressive = value::float(required(system, section, "Accel_Aggressive")?);
        let table = TravelTable::of(entries.iter().map(VelocityEntry::travel).collect());
        Ok(Velocities {
            entries,
            walk_upper,
            move_forward,
            move_backward,
            table,
            calm,
            aggressive,
        })
    }

    /// The entry of `code`.
    pub fn entry(&self, code: u32) -> Option<VelocityEntry> {
        self.entries.iter().find(|e| e.code == code).copied()
    }
}
