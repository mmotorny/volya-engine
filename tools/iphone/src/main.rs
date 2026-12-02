// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/iphone -- --serve | --do COMMAND...`: the UI runner
//! on the tethered iPhone (docs/architecture/web-platform.md, Tethered
//! iPhone), which drives any app on it, such as the Home Screen web app
//! ([`steps`]); with `--trace`, a Metal System Trace of the phone while the
//! commands run, summarised per pass ([`trace`]). One run at a time holds
//! the phone ([`PhoneLock`]).

mod steps;
mod trace;
mod usbmux;

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use trace::Recording;
use volya_engine_common::machine::{self, PhoneLock};
use volya_engine_common::{Result, cmd, output, root, step};

const USAGE: &str = "\
Usage: bazel run //tools/iphone -- --serve
       bazel run //tools/iphone -- --do COMMAND... [--trace] [--process NAME]
       bazel run //tools/iphone -- --summarise XML [--process NAME]

Drives the tethered iPhone (paired, Developer Mode on, unlocked).

--serve         starts the UI runner on the phone (an XCUITest server built
                from runner/ and signed by this Mac's Xcode account) and
                holds the phone until it quits; it drives any app, such as
                the Home Screen web app (com.apple.webapp).
--do COMMAND    sends a command to the serving runner (runner/Steps/Steps.swift
                lists them: app, button, tap, drag, typeslow, shot...).
--trace         records a Metal System Trace of the phone while the commands
                run, exports its GPU intervals and prints the process's
                per-pass GPU times.
--summarise XML prints the per-pass GPU times of such an export again.
--process NAME  the process whose GPU times are summarised (default
                com.apple.WebKit.GPU).";

/// WebKit's GPU process, whose GPU intervals are the web app's.
const GPU_PROCESS: &str = "com.apple.WebKit.GPU";
/// How long to wait for the phone to be unlocked.
const UNLOCK_WAIT: Duration = Duration::from_secs(180);

fn main() -> std::process::ExitCode {
    volya_engine_common::main(USAGE, |args| Some(run(args)))
}

/// What a run does.
#[derive(Debug, PartialEq)]
enum Mode {
    /// Starts the UI runner serving on the phone ([`steps`]).
    Serve,
    /// Sends commands to the serving runner, traced when `trace`.
    Do { commands: Vec<String>, trace: bool },
    /// Summarises an exported trace's GPU intervals.
    Summarise(String),
}

#[derive(Debug, PartialEq)]
struct Options {
    mode: Mode,
    /// The process whose GPU intervals are summarised.
    process: String,
}

fn parse(args: &[&str]) -> Result<Options> {
    let mut serve = false;
    let mut commands = Vec::new();
    let mut trace = false;
    let mut summarise = None;
    let mut process = GPU_PROCESS.to_owned();
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--serve" => serve = true,
            "--do" => {
                let line = args.next().ok_or("--do: expected a command")?;
                commands.push((*line).to_owned());
            }
            "--trace" => trace = true,
            "--process" => {
                let name = args.next().ok_or("--process: expected a process name")?;
                (*name).clone_into(&mut process);
            }
            "--summarise" => {
                let xml = args
                    .next()
                    .ok_or("--summarise: expected an exported trace")?;
                summarise = Some((*xml).to_owned());
            }
            _ => return Err(format!("unexpected {arg}")),
        }
    }
    let mode = match (serve, commands.is_empty(), summarise) {
        (true, true, None) if !trace => Mode::Serve,
        (false, false, None) => Mode::Do { commands, trace },
        (false, true, Some(xml)) if !trace => Mode::Summarise(xml),
        _ => {
            return Err(
                "expected --serve, --do COMMAND... [--trace] [--process NAME] or --summarise XML [--process NAME]"
                    .into(),
            );
        }
    };
    Ok(Options { mode, process })
}

fn run(args: &[&str]) -> Result {
    let options = parse(args)?;
    match &options.mode {
        Mode::Serve => {
            machine::wait_memory()?;
            let _lock = PhoneLock::acquire()?;
            let udid = phone()?;
            wait_unlocked(&udid)?;
            steps::serve(&udid)
        }
        Mode::Do { commands, trace } => play(commands, *trace, &options.process),
        Mode::Summarise(xml) => summarise(&root().join(xml), &options.process),
    }
}

/// Sends `commands` to the serving runner (the `--serve` run holds the
/// phone's lock), recording a Metal System Trace meanwhile when `trace`.
fn play(commands: &[String], trace: bool, process: &str) -> Result {
    let udid = steps::served()?;
    let out = std::env::temp_dir().join(format!("volya-engine-iphone-{}", std::process::id()));
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let recording = if trace {
        // xctrace saw the phone offline ("Waiting for device to boot") until
        // a devicectl request about it connected its tunnel (measured,
        // Xcode 27.2).
        devicectl(&["device", "info", "details", "--device", &udid])?;
        Some(Recording::start(&udid, &out.join("commands.trace"))?)
    } else {
        None
    };
    let played = steps::play(&udid, commands, &out);
    if let Some(recording) = recording {
        let trace = recording.stop()?;
        step("The commands' GPU intervals");
        let xml = trace.with_extension("xml");
        trace::export(&trace, &xml)?;
        println!("==> The trace: {}", trace.display());
        println!("==> Its GPU intervals: {}", xml.display());
        summarise(&xml, process)?;
    }
    played
}

/// Prints the per-pass GPU times of `process` in exported GPU intervals
/// `xml`.
fn summarise(xml: &Path, process: &str) -> Result {
    let text = fs::read_to_string(xml).map_err(|e| format!("{}: {e}", xml.display()))?;
    let intervals = trace::intervals(&text, process)?;
    println!("==> Per-pass GPU times of {process} (Vertex, Fragment, Compute)");
    for line in trace::summary(&intervals) {
        println!("    {line}");
    }
    Ok(())
}

/// The tethered iPhone's UDID: the one physical iPhone connected by cable
/// (`devicectl`'s `transportType` `wired`).
fn phone() -> Result<String> {
    let json = devicectl(&["list", "devices"])?;
    let phones = wired_iphones(&json);
    match phones.as_slice() {
        [udid] => Ok(udid.clone()),
        [] => Err("no iPhone is connected by cable (`xcrun devicectl list devices`)".into()),
        _ => Err("more than one iPhone is connected by cable".into()),
    }
}

fn wired_iphones(json: &Value) -> Vec<String> {
    json["result"]["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| {
            d["hardwareProperties"]["reality"] == "physical"
                && d["hardwareProperties"]["deviceType"] == "iPhone"
                && d["connectionProperties"]["transportType"] == "wired"
        })
        .filter_map(|d| d["hardwareProperties"]["udid"].as_str().map(str::to_owned))
        .collect()
}

/// Returns once the phone needs no passcode, waiting [`UNLOCK_WAIT`] at
/// most: a locked phone can't be driven, and only its user unlocks it.
fn wait_unlocked(udid: &str) -> Result {
    let deadline = Instant::now() + UNLOCK_WAIT;
    let mut told = false;
    loop {
        let json = devicectl(&["device", "info", "lockState", "--device", udid])?;
        if json["result"]["passcodeRequired"] == false {
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "the iPhone is locked: unlock it and run again (waited {} s)",
                UNLOCK_WAIT.as_secs()
            ));
        }
        if !told {
            println!("==> The iPhone is locked: waiting for it to be unlocked");
            told = true;
        }
        thread::sleep(Duration::from_secs(10));
    }
}

/// `xcrun devicectl ARGS` with its JSON output.
fn devicectl(args: &[&str]) -> Result<Value> {
    let file = std::env::temp_dir().join(format!(
        "volya-engine-devicectl-{}.json",
        std::process::id()
    ));
    let path = file.to_str().ok_or("a temporary path")?;
    let mut all = vec!["devicectl"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["--quiet", "--json-output", path]);
    output(&mut cmd("xcrun", &all))?;
    let text = fs::read_to_string(&file).map_err(|e| format!("{path}: {e}"));
    let _ = fs::remove_file(&file);
    serde_json::from_str(&text?).map_err(|e| format!("devicectl: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_options() {
        let options = |mode| {
            Ok(Options {
                mode,
                process: GPU_PROCESS.into(),
            })
        };
        assert_eq!(parse(&["--serve"]), options(Mode::Serve));
        assert_eq!(
            parse(&["--do", "app", "--do", "shot", "--trace"]),
            options(Mode::Do {
                commands: vec!["app".into(), "shot".into()],
                trace: true,
            })
        );
        assert_eq!(
            parse(&["--summarise", "a.xml", "--process", "p"]),
            Ok(Options {
                mode: Mode::Summarise("a.xml".into()),
                process: "p".into(),
            })
        );
        assert!(parse(&[]).is_err());
        assert!(parse(&["--trace"]).is_err());
        assert!(parse(&["--serve", "--trace"]).is_err());
        assert!(parse(&["--serve", "--do", "app"]).is_err());
        assert!(parse(&["--do"]).is_err());
        assert!(parse(&["--sessions", "3"]).is_err());
    }

    #[test]
    fn finds_the_wired_iphone() {
        let json: Value = serde_json::from_str(
            r#"{"result":{"devices":[
              {"connectionProperties":{"transportType":"sameMachine"},"hardwareProperties":{"deviceType":"iPhone","reality":"simulated","udid":"SIM"}},
              {"connectionProperties":{"transportType":"wired"},"hardwareProperties":{"deviceType":"iPhone","reality":"physical","udid":"PHONE"}},
              {"connectionProperties":{"transportType":"localNetwork"},"hardwareProperties":{"deviceType":"iPad","reality":"physical","udid":"PAD"}}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(wired_iphones(&json), ["PHONE"]);
    }
}
