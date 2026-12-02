// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/creature-hits.md over the engine objects
//! ([`crate::game_object::creature_hits`]) on every target: a hit's
//! changes reaching the stalker's object and its memory's callback, then
//! killing and dying, over the game object basics' test state.

use volya_engine_core::character::hits::HitType;
use volya_engine_core::creature_hits::{
    CreatureHitConfig, CreatureHits, CreatureKind, HitEvent, ModelHits,
};
use volya_engine_formats::ltx;

use super::ensure;
use super::game_object::{STALKER, State, state};
use super::services::run;

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("3, 5 a hit on a stalker", hit),
    ("3.1 an invulnerable stalker", invulnerable),
    ("6 killing and dying", death),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("creature hits {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

const NO_HITTER: u16 = 0xFFFF;

const SYSTEM: &[u8] = b"[ones]\nburn_immunity = 1\nstrike_immunity = 1\nshock_immunity = 1\n\
wound_immunity = 1\nradiation_immunity = 1\ntelepatic_immunity = 1\n\
chemical_burn_immunity = 1\nexplosion_immunity = 1\nfire_wound_immunity = 1\n\
[stalker]\nimmunities_sect = ones\nhealth_hit_part = 1\npower_hit_part = 0.5\n\
critical_wound_threshold = -1\ncritical_wound_decrease_quant = 0\nkiller_clsids = Z_MINCER\n";

/// The test state with the stalker given a hit state (its health 0.5 as
/// spawned) and its senses (in a group, CM 2.2).
fn hit_state() -> Result<State, String> {
    let mut t = state()?;
    let system = ltx::parse(SYSTEM).map_err(|e| e.to_string())?;
    let config = CreatureHitConfig::read(&system, "stalker", CreatureKind::Stalker)
        .map_err(|e| e.to_string())?;
    let bones = vec!["bip01".to_owned(), "bip01_spine".to_owned()];
    let hits = CreatureHits::new(config, bones, ModelHits::default(), 1.0, 0.5, 1)
        .map_err(|e| e.to_string())?;
    if let Some(o) = t.objects.borrow_mut().get_mut(STALKER) {
        o.hits = Some(hits);
        o.relations.team = Some(crate::relations::Team {
            team: 1,
            squad: 2,
            group: 3,
        });
    }
    t.s.senses_come_online(STALKER).map_err(|e| e.message)?;
    Ok(t)
}

fn strike(power: f32) -> HitEvent {
    HitEvent {
        target: STALKER,
        hitter: NO_HITTER,
        weapon: NO_HITTER,
        kind: HitType::STRIKE,
        power,
        bone: Some(1),
        direction: [0.0, 0.0, 1.0],
        position: [0.0; 3],
        impulse: 0.0,
        armour_piercing: 0.0,
        aimed: false,
    }
}

/// The callbacks recorded into `calls`.
const RECORD: &str = r#"
calls = {}
local s = obj(STALKER)
s:set_callback(callback.hit, function(victim, amount, dir, who, bone)
  calls[#calls + 1] = {"hit", amount, who, bone}
end)
s:set_callback(callback.death, function(victim, killer)
  calls[#calls + 1] = {"death", killer}
end)
"#;

fn record(t: &mut State) -> Result<(), String> {
    run(
        &mut t.s,
        "record",
        &RECORD.replace("STALKER", &STALKER.to_string()),
    )
}

/// 3.5, 5: the health and power change at once, a wound opens, and the
/// signal reaches the memory, raising callback 16 with the amount.
pub fn hit() -> Result<(), String> {
    let mut t = hit_state()?;
    record(&mut t)?;
    let killed = t.s.creature_hit(&strike(0.2)).map_err(|e| e.message)?;
    ensure(killed.is_none(), || "not killed".into())?;
    {
        let o = t.objects.borrow();
        let s = o.get(STALKER).ok_or("no stalker")?;
        let health = s.entity.as_ref().map_or(0.0, |e| e.health);
        ensure((health - 0.3).abs() < 1e-6, || format!("health {health}"))?;
        let c = s.conditions.as_ref().ok_or("no conditions")?;
        ensure((c.power - 0.9).abs() < 1e-6, || {
            format!("power {}", c.power)
        })?;
        ensure(c.wounds.len() == 1, || format!("wounds {:?}", c.wounds))?;
    }
    run(
        &mut t.s,
        "5.5 the hit signal",
        r#"
eq(#calls, 1, "one callback")
eq(calls[1][1], "hit", "callback 16")
eq(math.abs(calls[1][2] - 0.2) < 1e-6, true, "the amount")
eq(calls[1][3], nil, "no hitter")
eq(calls[1][4], 1, "the bone")
"#,
    )?;
    // No bone: no signal.
    let no_bone = HitEvent {
        bone: None,
        ..strike(0.1)
    };
    t.s.creature_hit(&no_bone).map_err(|e| e.message)?;
    run(
        &mut t.s,
        "no bone",
        r#"eq(#calls, 1, "no further callback")"#,
    )
}

/// 3.1: an invulnerable fighter ignores the hit.
pub fn invulnerable() -> Result<(), String> {
    let mut t = hit_state()?;
    if let Some(f) = (t.objects.borrow_mut().get_mut(STALKER)).and_then(|o| o.fighter.as_mut()) {
        f.invulnerable = true;
    }
    t.s.creature_hit(&strike(1.0)).map_err(|e| e.message)?;
    let o = t.objects.borrow();
    let health = (o.get(STALKER))
        .and_then(|s| s.entity.as_ref())
        .map_or(0.0, |e| e.health);
    ensure(health == 0.5, || format!("health {health}"))
}

/// 5.1 step 8, 6.1, 6.3: a hit bringing the health to 0 kills the stalker
/// with the hitter id; the die event gives it health −1 and raises
/// callback 8, without a killer object here; it is not killed again.
pub fn death() -> Result<(), String> {
    let mut t = hit_state()?;
    record(&mut t)?;
    t.objects.borrow_mut().game_time = 777;
    let killed = t.s.creature_hit(&strike(1.0)).map_err(|e| e.message)?;
    ensure(killed == Some(NO_HITTER), || {
        format!("killed by {killed:?}")
    })?;
    let sends =
        t.s.creature_kill(STALKER, NO_HITTER)
            .map_err(|e| e.message)?;
    ensure(sends, || "the die event is sent".into())?;
    t.s.creature_dies(STALKER, NO_HITTER)
        .map_err(|e| e.message)?;
    {
        let o = t.objects.borrow();
        let e = (o.get(STALKER))
            .and_then(|s| s.entity.clone())
            .ok_or("no entity")?;
        ensure(e.health == -1.0, || format!("health {}", e.health))?;
        ensure(e.killer == Some(NO_HITTER), || {
            format!("killer {:?}", e.killer)
        })?;
        ensure(e.death_game_time == 777, || {
            format!("{}", e.death_game_time)
        })?;
    }
    let again = t.s.creature_hit(&strike(1.0)).map_err(|e| e.message)?;
    ensure(again.is_none(), || {
        "a dead creature is not killed again".into()
    })?;
    run(
        &mut t.s,
        "6.3 callback 8",
        r#"
eq(calls[#calls][1], "death", "callback 8 last")
eq(calls[#calls][2], nil, "no killer object")
eq(obj(10):alive(), false, "dead")
"#,
    )
}
