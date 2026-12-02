// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The weather's `level` functions and the two environment classes
//! (script API U 7): the names checked as 7.1 and 7.2 state, the switch
//! queued for the engine ([`super::WeatherChange`]) with the current name
//! and whether an effect plays changed at once as the switch changes them;
//! the rain density and the environment's blended values as the level last
//! blended them ([`super::Environment`]).

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_formats::cp1251;

use super::{
    Context, EffectsAndWeather, Results, WEATHER_GAPS_ISSUE, WeatherChange, boolean, forms,
    not_implemented, text,
};
use crate::classes::{EngineClass, EnginePart};
use crate::loader::Scripts;
use crate::{Error, Value};

/// The environment class's registered name (7.6): the spec does not give
/// it, so ours.
pub const ENVIRONMENT_CLASS: &str = "environment";
/// The descriptor class's registered name (7.6): ours, as for
/// [`ENVIRONMENT_CLASS`].
pub const DESCRIPTOR_CLASS: &str = "environment_descriptor";

/// The environment object's engine part: the environment, and its
/// descriptor object.
struct EnvironmentPart {
    descriptor: EnginePart,
}

/// The descriptor object's engine part: it refers to the environment's own
/// values (believed, 7.6).
struct Descriptor(Rc<RefCell<EffectsAndWeather>>);

/// The weather functions of the hidden Rust function (7.1 – 7.5).
pub(super) fn raw(ctx: &Context, op: &str, args: &[Value]) -> Results {
    let what = format!("level.{op}");
    let what = what.as_str();
    let system = Rc::clone(&ctx.files.borrow().system);
    match op {
        // 7.1.
        "set_weather" => {
            forms(args, &[2], what)?;
            let name = text(args, 0, what)?;
            let now = boolean(args, 1, what)?;
            if name.is_empty() {
                return Err(ctx.fatal(
                    what,
                    line!(),
                    "fatal error",
                    "<no expression>",
                    &["! Empty weather name"],
                ));
            }
            let decoded = cp1251::decode(&name);
            if system.get("weathers", &decoded).is_none() {
                let line = format!("! Invalid weather name: {decoded}");
                ctx.services.borrow_mut().console.log_mut().write(&line);
                return Ok(Vec::new());
            }
            // Steps 3 – 5: `now` stops a playing effect; with none playing
            // the current name becomes the cycle's.
            let mut state = ctx.state.borrow_mut();
            let e = &mut state.environment;
            if now {
                e.effect_playing = false;
            }
            if !e.effect_playing {
                e.name = Some(name);
            }
            let name = decoded;
            state
                .weather_changes
                .push(WeatherChange::Weather { name, now });
            Ok(Vec::new())
        }
        // 7.2.
        "set_weather_fx" => {
            forms(args, &[1], what)?;
            let name = text(args, 0, what)?;
            if ctx.state.borrow().environment.effect_playing {
                return Ok(vec![Value::Boolean(false)]);
            }
            if name.is_empty() {
                return Err(ctx.fatal(
                    what,
                    line!(),
                    "fatal error",
                    "<no expression>",
                    &["! Empty weather effect name"],
                ));
            }
            let decoded = cp1251::decode(&name);
            let Some(list) = system.get("weather_effects", &decoded) else {
                return Err(ctx.fatal(
                    what,
                    line!(),
                    "assertion failed",
                    "Invalid weather effect name.",
                    &[],
                ));
            };
            let sections =
                (list.and_then(|l| system.section(l.trim()))).map_or(0, |l| l.entries().len());
            if sections < 2 {
                // TODO(#1152): 7.2 does not state the outcome (its review
                // gap 3); the shipped effects have 3 and 5 sections.
                return Err(not_implemented(
                    what,
                    "weather effects of fewer than two sections",
                    WEATHER_GAPS_ISSUE,
                ));
            }
            // Steps 2, 3: the effect's name is the current name, and it
            // plays.
            let mut state = ctx.state.borrow_mut();
            state.environment.name = Some(name);
            state.environment.effect_playing = true;
            state.weather_changes.push(WeatherChange::Effect(decoded));
            Ok(vec![Value::Boolean(true)])
        }
        // 7.4.
        "get_weather" => {
            let name = ctx.state.borrow().environment.name.clone();
            Ok(vec![name.map_or(Value::Nil, Value::String)])
        }
        "is_wfx_playing" => Ok(vec![Value::Boolean(
            ctx.state.borrow().environment.effect_playing,
        )]),
        // 7.5.
        "rain_factor" => Ok(vec![Value::Number(f64::from(
            ctx.state.borrow().environment.rain_density,
        ))]),
        _ => Err(format!("unknown operation {op:?}")),
    }
}

/// The two environment classes, the environment object and
/// `__volya_environment` for `level.environment` (7.6): it works whenever
/// the program runs, returning the one environment object.
pub(super) fn register(scripts: &mut Scripts, ctx: &Context) -> Result<(), Error> {
    let property = |name: &str, get: fn(&super::Environment) -> f32| {
        let name = name.to_owned();
        move |class: EngineClass| {
            class.property(&name, move |d: &Descriptor| {
                Value::Number(f64::from(get(&d.0.borrow().environment)))
            })
        }
    };
    let descriptor = EngineClass::new(DESCRIPTOR_CLASS);
    let descriptor = property("far_plane", |e| e.far_plane)(descriptor);
    let descriptor = property("fog_density", |e| e.fog_density)(descriptor);
    scripts.register_class(descriptor)?;
    scripts.register_class(
        EngineClass::new(ENVIRONMENT_CLASS)
            .object_method("current", |e: &mut EnvironmentPart, _| {
                Ok(Some(e.descriptor))
            }),
    )?;
    let state = Rc::clone(&ctx.state);
    let lua = scripts.lua_mut();
    let descriptor = lua.new_engine_object(DESCRIPTOR_CLASS, |_| Descriptor(state))?;
    let environment =
        lua.new_engine_object(ENVIRONMENT_CLASS, |_| EnvironmentPart { descriptor })?;
    lua.register_object_function("__volya_environment", move |_| Ok(Some(environment)))
}
