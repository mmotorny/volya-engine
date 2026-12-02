// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The knife in use (docs/behavior/knife.md, WP-20, cited by section):
//! reading its section (1), its actions (2), an attack's entries and end
//! handler (3) and the strike with its bullet (4, 5).
//!
//! The knife's current hit type, power and impulse are kept in its
//! [`Strike`]; the knife reads no addon state (its `silencer_status`,
//! `scope_status` and `grenade_launcher_status` are 0), so the shot
//! parameters are read only when it is loaded and the attack's impulse is
//! never reset by a later reading (TODO(#1735): the review's gap on the
//! impulse kept in the shot parameter `hit_impulse`).
//!
//! TODO(#1924): the routine playing the idle list directly on the
//! first-person model, whose caller is unestablished (7).

use std::io;

use crate::config::{Config, value};

use super::firing::{Bullet, FireEffect, normalized, power_for};
use super::hand::*;
use super::{Holder, Weapon, WeaponAction, invalid};

/// The material of the knife's strikes' bullets (1.1 step 4).
pub const KNIFE_MATERIAL: &str = "objects\\knife";

/// The knife's attack lists of its hud section (1.1 step 2), after its
/// idle, hide and draw lists.
pub const ATTACK_LISTS: [&str; 4] = [
    "anim_shoot1_start",
    "anim_shoot2_start",
    "anim_shoot1_end",
    "anim_shoot2_end",
];

/// One attack's values (1.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attack {
    /// The powers by `g_game_difficulty` 0 … 3 (weapon-firing.md 6.2).
    pub powers: [f32; 4],
    pub impulse: f32,
    /// The hit type's number (player-hits.md 2).
    pub hit_type: u8,
}

/// What the knife reads of its section when loaded (1.1, 1.2).
#[derive(Clone, Debug, PartialEq)]
pub struct KnifeConfig {
    /// `wm_size`: the mark size of its strikes (1.1 step 1).
    pub wm_size: f32,
    /// The strike sound's names: `snd_shoot`, then `snd_shoot1`,
    /// `snd_shoot2`, … while such a key exists (1.1 step 3).
    pub strike_sounds: Vec<String>,
    /// The shot parameters `fire_distance` and `bullet_speed`
    /// (weapon-firing.md 6.3).
    pub fire_distance: f32,
    pub bullet_speed: f32,
    /// The first attack's (`wpn_fire`) and the second's (`wpn_zoom`).
    pub attacks: [Attack; 2],
}

impl KnifeConfig {
    /// Knife section `section` of `system` (1.1, 1.2): a missing key is an
    /// error of reading the configuration, no strike sound an assertion
    /// failure and a hit type name other than those of types 0 … 9 the
    /// fatal "Unsupported hit type!".
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let float = |key: &str| s.read(key).map(value::float);
        // weapon-firing.md 6.3: the shot parameters every weapon reads,
        // with the empty prefix.
        let hit_power = super::firing::hit_power(s.read("hit_power")?);
        let hit_impulse = float("hit_impulse")?;
        let fire_distance = float("fire_distance")?;
        let bullet_speed = float("bullet_speed")?;
        if value::bool(s.read("use_aim_bullet")?) {
            float("time_to_aim")?;
        }
        let wm_size = float("wm_size")?;
        let mut strike_sounds = Vec::new();
        if let Some(v) = s.get("snd_shoot").flatten() {
            strike_sounds.push(v.to_owned());
        }
        for n in 1.. {
            match s.get(&format!("snd_shoot{n}")) {
                Some(v) => strike_sounds.push(v.unwrap_or_default().to_owned()),
                None => break,
            }
        }
        if strike_sounds.is_empty() {
            return Err(invalid(format!(
                "[{section}]: no strike sound (an assertion failure)"
            )));
        }
        let hit_type = |key: &str| -> io::Result<u8> {
            let t = crate::zones::zone_hit_type(s.read(key)?)?;
            Ok(t.index() as u8)
        };
        Ok(Self {
            wm_size,
            strike_sounds,
            fire_distance,
            bullet_speed,
            attacks: [
                Attack {
                    powers: hit_power,
                    impulse: hit_impulse,
                    hit_type: hit_type("hit_type")?,
                },
                Attack {
                    powers: super::firing::hit_power(s.read("hit_power_2")?),
                    impulse: float("hit_impulse_2")?,
                    hit_type: hit_type("hit_type_2")?,
                },
            ],
        })
    }
}

/// The knife's state in the hands (2, 3).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strike {
    /// The swing mark (3.1), set as an attack's start motion plays.
    pub swing: bool,
    /// The second-attack flag (2): nothing reads it.
    pub second_attack: bool,
    /// The current hit type, power and impulse (3.1 step 1).
    pub hit_type: u8,
    pub power: f32,
    pub impulse: f32,
}

impl Weapon {
    /// Its knife keys, once loaded.
    pub fn set_knife(&mut self, config: std::sync::Arc<KnifeConfig>) {
        self.knife = Some(config);
    }

    /// The knife's actions (2), after the zoom actions' common handling,
    /// which takes none of them (`zoom_enabled` false): whether taken.
    pub(super) fn knife_action(&mut self, action: WeaponAction, holder: &mut Holder<'_>) -> bool {
        match action {
            WeaponAction::FirePress => {
                if self.busy {
                    return false;
                }
                self.trigger.held = true;
                self.request(FIRE);
            }
            WeaponAction::FireRelease => self.stop_firing(),
            // Busy or not. The knife never starts a looped second flame
            // (shot-effects.md 5.5), so its release removes none.
            WeaponAction::ZoomPress => {
                self.strike.second_attack = true;
                self.request(SECOND_FIRE);
            }
            WeaponAction::ZoomRelease => self.strike.second_attack = false,
            // weapon-reloading.md 5: the knife lists one ammunition type,
            // so nothing changes.
            WeaponAction::NextPress => {
                if !self.refuses(action) {
                    self.next_press(holder);
                }
            }
            WeaponAction::ZoomInc
            | WeaponAction::ZoomDec
            | WeaponAction::Reload
            | WeaponAction::FiremodePrev
            | WeaponAction::FiremodeNext => return false,
        }
        true
    }

    /// The attack entries (3.1) of hand state `state`, 1 or 2: the current
    /// values from the attack's, then, not busy, its start list played
    /// without mixing, the swing mark and busy set.
    pub(super) fn attack_entry(&mut self, state: u8, holder: &mut Holder<'_>) {
        let second = state == SECOND_FIRE;
        if let Some(config) = &self.knife {
            let attack = config.attacks[usize::from(second)];
            self.strike.hit_type = attack.hit_type;
            self.strike.power = power_for(&attack.powers, holder.frame.difficulty);
            self.strike.impulse = attack.impulse;
        }
        if self.busy {
            return;
        }
        let key = if second {
            "anim_shoot2_start"
        } else {
            "anim_shoot1_start"
        };
        self.play((key, false), false, true, holder);
        self.strike.swing = true;
        self.busy = true;
    }

    /// The end handler for a recorded attack state (3.2): with the swing
    /// mark set, the mark cleared, the end list played with mixing (the
    /// first attack's while the hand state is 1, else the second's) and
    /// the strike made; with it clear, idle requested.
    // TODO(#1735): put away during the end motion, idle is requested
    // after hiding; what follows is not stated.
    pub(super) fn attack_end(&mut self, holder: &mut Holder<'_>) {
        if !std::mem::take(&mut self.strike.swing) {
            self.request(IDLE);
            return;
        }
        let key = if self.state == FIRE {
            "anim_shoot1_end"
        } else {
            "anim_shoot2_end"
        };
        self.play((key, false), true, true, holder);
        self.strike(holder);
    }

    /// **The strike** (4.2), from the holder's origin and direction now
    /// (4.1): the magazine kept at two rounds, the strike sound started at
    /// the origin, one bullet made. Without its keys loaded, nothing.
    fn strike(&mut self, holder: &mut Holder<'_>) {
        let Some(config) = self.knife.clone() else {
            return;
        };
        // Step 1: copies of the strike's round (4.3); our magazine keeps
        // the rounds' ammunition type numbers.
        while self.magazine.len() < 2 {
            self.magazine.push(holder.ammo_type);
        }
        self.set_count(holder);
        // Step 3: one of its sounds, chosen by a draw (S19).
        let draw = (holder.draw)();
        let origin = holder.frame.origin;
        self.effects.push(FireEffect::StrikeSound { draw, origin });
        // Step 4 with the strike's round (4.3): every factor 1, no armour
        // piercing, no air resistance, no tracer, no ricochet, not
        // explosive.
        let s = self.strike;
        self.effects.push(FireEffect::Bullet(Bullet {
            origin,
            direction: normalized(holder.frame.direction),
            speed: config.bullet_speed,
            power: s.power,
            impulse: s.impulse,
            distance: config.fire_distance,
            hit_type: s.hit_type,
            k_pierce: 1.0,
            k_ap: 0.0,
            air_resistance: 0.0,
            wm_size: config.wm_size,
            tracer: false,
            tracer_color: 0,
            explosive: false,
            ricochets: false,
            // Step 2 (bullet-impacts.md 5.1): set in single play.
            hit: true,
            holder: holder.frame.holder,
            weapon: holder.weapon,
            aimed: false,
            material: KNIFE_MATERIAL,
        }));
    }
}

#[cfg(test)]
mod tests;
