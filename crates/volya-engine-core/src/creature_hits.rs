// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Hits, wounds and death of characters and monsters
//! (docs/behavior/creature-hits.md, cited by section): what the creatures
//! read (1), their immunities (2), a hit's first steps by kind (3), the
//! critical wounds (4), the common part (5) and the rules of death (6).
//! The hit types, bone factors, bone protection tables and wounds are
//! player-hits.md's ([`crate::character::hits`]).
//!
//! What a hit's outcome reaches (memory, motions, sounds, the death's
//! bookkeeping) is the caller's: [`CreatureHits::hit`] returns it as a
//! [`HitOutcome`].

use std::io;

use crate::character::hits::{
    BoneProtection, DamageTable, HitType, PerType, Wounds, read_immunities,
};
use crate::character::inventory::Rand15;
use crate::config::{Config, Section, value};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn section<'a>(system: &'a Config, name: &str) -> io::Result<Section<'a>> {
    system
        .section(name)
        .ok_or_else(|| invalid(format!("no section [{name}]")))
}

fn named<'a>(system: &'a Config, s: Section, key: &str) -> io::Result<Section<'a>> {
    section(system, value::unquote(s.read(key)?.trim()))
}

/// The kinds of creature (conventions): a stalker and a monster are
/// fighters, the trader is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatureKind {
    Stalker,
    Monster,
    Trader,
}

/// A critical-wound part (4.2, 4.3): its number, the bone names listed
/// under it and, for a monster, the motion it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub number: u8,
    pub bones: Vec<String>,
    pub motion: Option<String>,
}

/// A fighter's critical-wound keys (4.1): the threshold `θ`, the decrease
/// `q` and, when `θ ≥ 0`, its parts.
#[derive(Clone, Debug, PartialEq)]
pub struct CriticalConfig {
    pub threshold: f32,
    pub decrease: f32,
    pub parts: Vec<Part>,
}

/// A stalker's part keys of its body parts section, part numbers 4 to 9
/// (4.2).
const STALKER_PARTS: [&str; 6] = [
    "head",
    "torso",
    "hand_left",
    "hand_right",
    "leg_left",
    "leg_right",
];

/// A monster's parts, numbers 0 to 2 (4.3).
const MONSTER_PARTS: [&str; 3] = ["head", "torso", "legs"];

/// The keys of section `s`, lowercased: a part's bones.
fn bone_names(s: Section) -> Vec<String> {
    s.entries().map(|e| e.key().to_lowercase()).collect()
}

impl CriticalConfig {
    /// Fighter section `s` (4.1): `critical_wound_threshold` and
    /// `critical_wound_decrease_quant` without default; when `θ ≥ 0` a
    /// stalker's `body_parts_section_id` (4.2) or a monster's parts whose
    /// `critical_wound_anim_<p>` exists (4.3).
    pub fn read(system: &Config, s: Section, kind: CreatureKind) -> io::Result<Self> {
        let threshold = value::float(s.read("critical_wound_threshold")?);
        let decrease = value::float(s.read("critical_wound_decrease_quant")?);
        let mut parts = Vec::new();
        if threshold >= 0.0 {
            match kind {
                CreatureKind::Stalker => {
                    let body = named(system, s, "body_parts_section_id")?;
                    for (k, key) in STALKER_PARTS.iter().enumerate() {
                        // TODO(#1850): a body parts section without one of
                        // its keys is not stated (none shipped); ours is
                        // fatal.
                        parts.push(Part {
                            number: 4 + k as u8,
                            bones: bone_names(named(system, body, key)?),
                            motion: None,
                        });
                    }
                }
                CreatureKind::Monster => {
                    for (k, p) in MONSTER_PARTS.iter().enumerate() {
                        let Some(anim) = s.get(&format!("critical_wound_anim_{p}")) else {
                            continue;
                        };
                        let bones = named(system, s, &format!("critical_wound_bones_{p}"))?;
                        parts.push(Part {
                            number: k as u8,
                            bones: bone_names(bones),
                            motion: Some(value::unquote(anim.unwrap_or("").trim()).to_owned()),
                        });
                    }
                }
                CreatureKind::Trader => {}
            }
        }
        Ok(Self {
            threshold,
            decrease,
            parts,
        })
    }
}

/// What a creature's section gives its hits (1.1).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureHitConfig {
    pub kind: CreatureKind,
    /// `I_t` from the section `immunities_sect` names (2.2 item 1).
    pub immunities: PerType,
    /// The `damage` table, unresolved until the model is set (5.2).
    pub damage: DamageTable,
    /// `health_hit_part` `H` and `power_hit_part` `Q` of its
    /// `condition_sect`, or its own section without that key (5.3).
    pub health_hit_part: f32,
    pub power_hit_part: f32,
    /// A fighter's (4.1).
    pub critical: Option<CriticalConfig>,
    /// A fighter's `killer_clsids` (6.4).
    pub killers: Vec<String>,
}

impl CreatureHitConfig {
    /// Creature section `name` of `system` (1.1): `immunities_sect`,
    /// `damage` and the condition keys; a fighter's critical-wound keys and
    /// `killer_clsids`, without default.
    pub fn read(system: &Config, name: &str, kind: CreatureKind) -> io::Result<Self> {
        let s = section(system, name)?;
        let immunities = read_immunities(named(system, s, "immunities_sect")?)?;
        let damage = match s.get("damage").flatten() {
            Some(table) => DamageTable::read(section(system, value::unquote(table.trim()))?),
            None => DamageTable::default(),
        };
        let condition = match s.get("condition_sect").flatten() {
            Some(c) => section(system, value::unquote(c.trim()))?,
            None => s,
        };
        let fighter = kind != CreatureKind::Trader;
        let critical = if fighter {
            Some(CriticalConfig::read(system, s, kind)?)
        } else {
            None
        };
        let killers = if fighter {
            (value::list(s.read("killer_clsids")?))
                .map(|c| c.trim().to_owned())
                .filter(|c| !c.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            kind,
            immunities,
            damage,
            health_hit_part: value::float(condition.read("health_hit_part")?),
            power_hit_part: value::float(condition.read("power_hit_part")?),
            critical,
            killers,
        })
    }
}

/// What a stalker's model's user data gives its hits at its spawn (2.2
/// item 2, 3.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelHits {
    /// From `[immunities]`'s `immunities_sect`, when the model has it.
    pub immunities: Option<PerType>,
    /// From `[bone_protection]`'s `bones_protection_sect`, when present.
    pub bone_protection: Option<BoneProtection>,
}

impl ModelHits {
    /// Model user data `user` read against `system`.
    pub fn read(system: &Config, user: &Config) -> io::Result<Self> {
        let immunities = match user.section("immunities") {
            Some(s) => Some(read_immunities(named(system, s, "immunities_sect")?)?),
            None => None,
        };
        let bone_protection = match user.get("bone_protection", "bones_protection_sect") {
            Some(Some(name)) => Some(BoneProtection::read(section(
                system,
                value::unquote(name.trim()),
            )?)),
            _ => None,
        };
        Ok(Self {
            immunities,
            bone_protection,
        })
    }
}

/// `[ranks_properties]`'s immunity factors (3.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankFactors {
    pub novice: f32,
    pub experienced: f32,
}

impl RankFactors {
    /// `immunities_novice_k` and `immunities_experienced_k`, without
    /// default.
    pub fn read(system: &Config) -> io::Result<Self> {
        Ok(Self {
            novice: value::float(system.read("ranks_properties", "immunities_novice_k")?),
            experienced: value::float(system.read("ranks_properties", "immunities_experienced_k")?),
        })
    }

    /// The rank factor `k` of rank `rank` (3.3).
    pub fn factor(&self, rank: i32) -> f32 {
        let (n, e) = (self.novice, self.experienced);
        n + (e - n) * rank.clamp(0, 100) as f32 * 0.01
    }
}

/// A fighter's critical-wound state (4.1): the accumulator `c`, the time
/// `τ` of its last test and its critical wound.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CriticalWound {
    pub accumulator: f32,
    pub last: Option<u32>,
    /// The part number, or none.
    pub wound: Option<u8>,
    /// A stalker's planner property 29 (`property_critically_wounded`,
    /// 4.2): set as a critical wound starts.
    pub property: bool,
}

impl CriticalWound {
    /// The test (4.1) with power `p` at frame clock `now`: `part` is the
    /// part listing the hit's bone, `allowed` whether the fighter's kind
    /// allows a critical wound now. Whether it reports "yes"; a "yes"
    /// starts the wound (the part is its critical wound, a stalker's
    /// property 29 set).
    pub fn test(
        &mut self,
        config: &CriticalConfig,
        p: f32,
        part: Option<u8>,
        now: u32,
        allowed: bool,
    ) -> bool {
        let theta = config.threshold;
        if theta < 0.0 {
            return false;
        }
        let dt = self
            .last
            .map_or(0.0, |t| now.wrapping_sub(t) as f32 * 0.001);
        self.accumulator = (self.accumulator + p - config.decrease * dt).clamp(0.0, theta);
        self.last = Some(now);
        if self.accumulator < theta {
            return false;
        }
        self.accumulator = 0.0;
        self.last = None;
        match part {
            Some(k) if allowed => {
                self.wound = Some(k);
                self.property = true;
                true
            }
            _ => false,
        }
    }

    /// A stalker asked whether it is critically wounded (4.2): while its
    /// wound is not none and property 29 is set; asked with property 29
    /// clear, its wound is cleared.
    pub fn stalker_asked(&mut self) -> bool {
        if !self.property {
            self.wound = None;
        }
        self.wound.is_some()
    }
}

/// A creature's conditions as hits change them (5.3, 5.4).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureConditions {
    pub health: f32,
    pub max_health: f32,
    pub power: f32,
    pub radiation: f32,
    pub psy_health: f32,
    pub wounds: Wounds,
    /// The amount the latest hit that computed one left (5.4).
    pub amount: f32,
    /// The hitter of the last condition hit that had one, or none when
    /// the last had none (6.1).
    pub last_hitter: Option<u16>,
}

impl CreatureConditions {
    /// The conditions of a creature with health `health`.
    // TODO(#982): the other conditions' starting values and bounds are
    // CH-5's; ours are the script interface's (power and psy health 1,
    // radiation 0, maximum health 1).
    pub fn new(health: f32) -> Self {
        Self {
            health,
            max_health: 1.0,
            power: 1.0,
            radiation: 0.0,
            psy_health: 1.0,
            wounds: Wounds::default(),
            amount: 0.0,
            last_hitter: None,
        }
    }
}

/// The hit event (`env` 2, event 5) arriving at a creature, as the
/// senders hand it over: the script's `hit` (GO 5.6), a bullet's (BI 5.2),
/// an explosion's (ED 4.2) or the creature's own collision hit (CD 5.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitEvent {
    pub target: u16,
    /// The hitter id the event carries; the hitter is the object it names,
    /// if any.
    pub hitter: u16,
    pub weapon: u16,
    pub kind: HitType,
    pub power: f32,
    /// A bone number of the target's model, or none.
    pub bone: Option<u16>,
    /// The hit direction, world axes.
    pub direction: [f32; 3],
    /// The position the sender gives (only the physics part takes it,
    /// 5.1 step 9).
    pub position: [f32; 3],
    pub impulse: f32,
    pub armour_piercing: f32,
    /// The aimed flag (BI 5).
    pub aimed: bool,
}

/// The hitter as the target sees it at the hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitter {
    pub id: u16,
    /// A living object (health kept), and whether it is alive.
    pub living: bool,
    pub alive: bool,
    /// A stalker (for the critical-wound sound, 3.5 item 5).
    pub stalker: bool,
    /// The target's relation to it is `enemy` (2 or 3, Q 4).
    pub enemy: bool,
}

/// What the target's state outside these rules gives a hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitContext {
    /// The frame clock, ms.
    pub now: u32,
    pub own_id: u16,
    /// A fighter's invulnerability flag (3.1).
    pub invulnerable: bool,
    /// A stalker's wounded flag (3.4).
    pub wounded: bool,
    /// A monster in a jump (3.2).
    pub in_jump: bool,
    /// Whether its kind allows a critical wound now (4.2, 4.3).
    pub critical_allowed: bool,
    /// Whether it can be harmed (PH 6).
    pub can_be_harmed: bool,
    /// It has a death time or a killer (5.1 step 8).
    pub dead_recorded: bool,
    /// The creature's frame: its x, y and z axes in world space.
    pub axes: [[f32; 3]; 3],
    pub hitter: Option<Hitter>,
}

/// What a hit's hit signal carries (5.1 step 7, 5.5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitSignal {
    pub amount: f32,
    pub local_direction: [f32; 3],
    pub hitter: Option<u16>,
    pub bone: u16,
}

/// What a hit did, for the caller to carry out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitOutcome {
    /// Ignored entirely (3.1, 3.2).
    pub ignored: bool,
    /// A stalker plays its sound kind 2, `sound_hit` (3.5 item 3).
    pub hit_sound: bool,
    /// The critical wound it started, a part number (4.1).
    pub critical: Option<u8>,
    /// A wound opened or grew, of the applied type (5.1 step 4).
    pub wound: Option<HitType>,
    /// The hit signal (5.5).
    pub signal: Option<HitSignal>,
    /// Killed, by this killer id (5.1 step 8).
    pub killed_by: Option<u16>,
    /// The relations registry records the hit (5.1 step 10).
    pub relations: bool,
}

/// A creature's hit state, made as it spawns (2.2, 3.3, 4.1).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureHits {
    pub config: CreatureHitConfig,
    /// Its immunities: the model's for a stalker whose model names some,
    /// else its section's (2.2).
    pub immunities: PerType,
    /// Its model's bone names, by number.
    pub bones: Vec<String>,
    pub bone_protection: Option<BoneProtection>,
    /// A stalker's rank factor `k` (3.3); 1 for others.
    pub rank_factor: f32,
    pub critical: CriticalWound,
    pub conditions: CreatureConditions,
    /// The 15-bit generator a wound draws from (PH 4.6): any uniform
    /// generator serves; ours starts at its id (our choice).
    pub random: Rand15,
}

/// The local direction (5.1): `d` in the frame of `axes`, reversed.
pub fn local_direction(axes: &[[f32; 3]; 3], d: [f32; 3]) -> [f32; 3] {
    let dot = |a: [f32; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    [-dot(axes[0]), -dot(axes[1]), -dot(axes[2])]
}

/// The side of a monster hit (5.6) from local direction `(x, y, z)`: 0
/// in front, 1 behind, 2 toward −x, 3 toward +x.
pub fn monster_side([x, _, z]: [f32; 3]) -> u8 {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
    const TINY: f32 = 1e-7;
    let mut yaw = if x.abs() < TINY && z.abs() < TINY {
        0.0
    } else if z.abs() < TINY {
        if x > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 }
    } else if z >= 0.0 {
        -(x / z).atan()
    } else {
        -((x / z).atan() - PI)
    };
    if !(0.0..=TAU).contains(&yaw) {
        yaw = yaw.rem_euclid(TAU);
    }
    if (FRAC_PI_4..=3.0 * FRAC_PI_4).contains(&yaw) {
        2
    } else if (3.0 * FRAC_PI_4..=5.0 * FRAC_PI_4).contains(&yaw) {
        1
    } else if (5.0 * FRAC_PI_4..=7.0 * FRAC_PI_4).contains(&yaw) {
        3
    } else {
        0
    }
}

/// Whether `killer_class`, the killer's class id, is among `killers`
/// (6.4); none without a killer.
pub fn killer_counts(killers: &[String], killer_class: Option<&str>) -> bool {
    killer_class.is_some_and(|c| killers.iter().any(|k| k == c))
}

/// The death sound kind (6.3): a stalker's 1 (`sound_anomaly_death`) or 0
/// (`sound_death`), a monster's 8 (`sound_die_in_anomaly`) or 7
/// (`sound_die`) as the killer counts; the trader has none.
pub fn death_sound(kind: CreatureKind, counts: bool) -> Option<u32> {
    match (kind, counts) {
        (CreatureKind::Stalker, true) => Some(1),
        (CreatureKind::Stalker, false) => Some(0),
        (CreatureKind::Monster, true) => Some(8),
        (CreatureKind::Monster, false) => Some(7),
        (CreatureKind::Trader, _) => None,
    }
}

/// The amount PH 4.5 computes for applied type `t` (5.4); none for types
/// 4, 5 and 6.
fn computes_amount(t: HitType) -> bool {
    !matches!(
        t,
        HitType::RADIATION | HitType::TELEPATIC | HitType::CHEMICAL_BURN
    )
}

impl CreatureHits {
    /// The hit state of a creature of `config` with model bone names
    /// `bones` and health `health`, as it spawns: a stalker's model hits
    /// `model` and rank factor `rank_factor` (2.2, 3.3). A bone a table
    /// names that the model lacks is an error (5.2; 3.4, PH 4.4).
    pub fn new(
        config: CreatureHitConfig,
        bones: Vec<String>,
        model: ModelHits,
        rank_factor: f32,
        health: f32,
        seed: u32,
    ) -> io::Result<Self> {
        let mut config = config;
        config.damage.set_model(&bones)?;
        if let Some(b) = &model.bone_protection {
            b.entry(&bones, None)?;
        }
        let immunities = model.immunities.unwrap_or(config.immunities);
        Ok(Self {
            config,
            immunities,
            bones,
            bone_protection: model.bone_protection,
            rank_factor,
            critical: CriticalWound::default(),
            conditions: CreatureConditions::new(health),
            random: Rand15(seed),
        })
    }

    pub fn alive(&self) -> bool {
        self.conditions.health > 0.0
    }

    /// Whether it is critically wounded (4.1 `critically_wounded()`; a
    /// stalker's asking, 4.2).
    pub fn critically_wounded(&mut self) -> bool {
        match self.config.kind {
            CreatureKind::Stalker => self.critical.stalker_asked(),
            _ => self.critical.wound.is_some(),
        }
    }

    /// The part listing bone `bone` (4.2, 4.3).
    // TODO(#1850): a part's bone the model lacks, and a hit with no bone:
    // ours is in no part.
    pub fn part_of(&self, bone: Option<u16>) -> Option<u8> {
        let name = self.bones.get(usize::from(bone?))?;
        let parts = &self.config.critical.as_ref()?.parts;
        parts
            .iter()
            .find(|p| p.bones.iter().any(|b| b == name))
            .map(|p| p.number)
    }

    /// The critical-wound test (4.1) with power `p` and the hit's bone.
    fn critical_test(&mut self, p: f32, bone: Option<u16>, ctx: &HitContext) -> Option<u8> {
        let part = self.part_of(bone);
        let config = self.config.critical.as_ref()?;
        let started = self
            .critical
            .test(config, p, part, ctx.now, ctx.critical_allowed);
        started.then_some(part).flatten()
    }

    /// A hit arriving (sections 3, 5).
    pub fn hit(&mut self, hit: &HitEvent, ctx: &HitContext) -> HitOutcome {
        let mut out = HitOutcome::default();
        let kind = self.config.kind;
        // 3.1.
        if kind != CreatureKind::Trader && ctx.invulnerable {
            out.ignored = true;
            return out;
        }
        let mut p = hit.power;
        match kind {
            CreatureKind::Monster => {
                // 3.2.
                if ctx.in_jump && hit.kind == HitType::STRIKE {
                    out.ignored = true;
                    return out;
                }
                if self.alive() && !self.critically_wounded() {
                    out.critical = self.critical_test(p, hit.bone, ctx);
                }
            }
            CreatureKind::Stalker => {
                // 3.3.
                p *= self.rank_factor;
                // 3.4.
                if hit.kind == HitType::FIRE_WOUND
                    && let Some(table) = &self.bone_protection
                {
                    let a = table
                        .entry(&self.bones, hit.bone)
                        .map_or(table.default.armour, |e| e.armour);
                    let f = table.hit_fraction;
                    p = if f * p > p - a { f * p } else { p - a };
                    if ctx.wounded {
                        p = 1000.0;
                    }
                }
                // 3.5.
                if self.alive() {
                    let critically = self.critically_wounded();
                    // Item 2, the danger mark: TODO(#1850).
                    out.hit_sound = ctx
                        .hitter
                        .is_some_and(|h| h.living && h.enemy && !ctx.wounded);
                    // Item 4, the item handler: TODO(#1850).
                    if !ctx.wounded && !critically {
                        out.critical = self.critical_test(p, hit.bone, ctx);
                    }
                }
            }
            CreatureKind::Trader => {}
        }
        self.common(hit, p, ctx, &mut out);
        out
    }

    /// The common part (5.1) with the power as modified, `p`.
    fn common(&mut self, hit: &HitEvent, p: f32, ctx: &HitContext, out: &mut HitOutcome) {
        // Step 1.
        let t = hit.kind.as_applied();
        // Step 2.
        let scales = self.config.damage.scales_aimed(hit.bone, hit.aimed);
        // Step 3: PH 4.5 with the creature's values (5.3; no outfit).
        let c = &mut self.conditions;
        let x = self.immunities[t.index()] * p;
        let (big_h, q) = (self.config.health_hit_part, self.config.power_hit_part);
        let (amount, power, wound) = match t {
            HitType::BURN => (scales.hit * big_h * x, -q * x, None),
            HitType::SHOCK => (big_h * x, -q * x, None),
            HitType::STRIKE | HitType::EXPLOSION | HitType::PHYSIC_STRIKE => {
                (big_h * x, -q * x, Some(scales.wound * x))
            }
            HitType::WOUND | HitType::FIRE_WOUND => {
                (scales.hit * big_h * x, -q * x, Some(scales.wound * x))
            }
            HitType::CHEMICAL_BURN => (0.0, 0.0, Some(scales.wound * x)),
            _ => (0.0, 0.0, None),
        };
        if computes_amount(t) {
            c.amount = amount;
        }
        let health = if ctx.can_be_harmed { -amount } else { 0.0 };
        let radiation = if t == HitType::RADIATION { p } else { 0.0 };
        let psy = if t == HitType::TELEPATIC {
            let i5 = self.immunities[HitType::TELEPATIC.index()];
            -i5 * i5 * p
        } else {
            0.0
        };
        if let Some(z) = wound
            && c.health > 0.0
        {
            let r = self.random.rand15();
            c.wounds.grow(hit.bone, t, z, r);
            // Steps 4, 5: TODO(#1851).
            out.wound = Some(t);
        }
        c.last_hitter = ctx.hitter.map(|h| h.id);
        // Step 6 (5.4).
        if c.health > 0.0 {
            c.health = (c.health + health).clamp(-0.01, c.max_health);
            c.power += power;
            c.radiation += radiation;
            c.psy_health += psy;
        }
        // Step 7.
        if let Some(bone) = hit.bone {
            out.signal = Some(HitSignal {
                amount: c.amount,
                local_direction: local_direction(&ctx.axes, hit.direction),
                hitter: ctx.hitter.map(|h| h.id),
                bone,
            });
        }
        // Step 8: local, believed always in single play.
        if c.health <= 0.0 && !ctx.dead_recorded {
            out.killed_by = Some(hit.hitter);
        }
        // Step 9: TODO(#1852). Step 10.
        out.relations = c.health > 0.0
            && ctx
                .hitter
                .is_some_and(|h| h.id != ctx.own_id && h.living && h.alive);
    }
}

#[cfg(test)]
mod tests;
