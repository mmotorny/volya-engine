// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/iphone [-- --sessions N]`: a driven Safari session on
//! the tethered iPhone (docs/architecture/web-platform.md, Tethered
//! iPhone). It serves the test site, the suites and VOLYA_GOG_INSTALLER
//! over HTTPS at the Mac's link-local address on the phone's cable only,
//! for the run's duration; opens the `tethered` suite page
//! (`tests/browser/tethered.js`) in a safaridriver session on the phone,
//! which imports what a New Game reads (each session's store starts empty),
//! starts one and runs a fixed path through the level; keeps the screen's
//! wake lock taken by driven taps; prints each session's report and the
//! import times. A session may load the page several times ([`plan`]):
//! another revision's build and this tree's in turn, or with more console
//! lines, the game imported by the first load only (the store is the
//! origin's, kept across loads). One run at a time holds the phone
//! ([`PhoneLock`]). It changes nothing on the phone beyond the session's
//! own (ephemeral) store.

mod steps;
mod trace;
mod usbmux;
mod webdriver;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use trace::Recording;
use volya_engine_common::machine::{self, PhoneLock};
use volya_engine_common::{Result, cmd, output, root, step};
use volya_engine_devserver::{BASE, tls};
use webdriver::{Driver, Session};

const USAGE: &str = "\
Usage: bazel run //tools/iphone [-- [--sessions N] [--trace] [--console LINE]...
                                     [--rev REV [--rounds N]] [--extra LINE]...]
       bazel run //tools/iphone -- --serve
       bazel run //tools/iphone -- --do COMMAND... [--trace] [--process NAME]
       bazel run //tools/iphone -- --summarise XML [--process NAME]

Drives Safari on the tethered iPhone (paired, Developer Mode, Web
Inspector and Remote Automation on, unlocked) for N sessions (default 1):
each imports what a New Game reads from VOLYA_GOG_INSTALLER, served from
this Mac over HTTPS on the cable, starts a New Game and runs a fixed path
through the level, then reports the import time and the frames.

--console LINE  typed into the game's console in the level before the
                path, in order (e.g. `_preset Extreme`, `vid_restart`).
--rev REV       in each session, loads the page on the test site built at
                git revision REV, then on this tree's, N rounds (default 1),
                so two builds run the same path on the same phone.
--extra LINE    one more load of this tree's build in each session, with
                LINE and `vid_restart` typed after the --console lines.
--trace         records a Metal System Trace of the phone while the path
                runs, exports its GPU intervals and prints Safari's GPU
                process's per-pass GPU times with the frames' WebGL passes.
--summarise XML prints the per-pass GPU times of such an export again.
--serve         starts the UI runner on the phone (an XCUITest server built
                from runner/ and signed by this Mac's Xcode account) and
                holds the phone until it quits; it drives any app, such as
                the Home Screen web app (com.apple.webapp).
--do COMMAND    sends a command to the serving runner (runner/Steps/Steps.swift
                lists them: app, button, tap, drag, typeslow, shot...).
--process NAME  the process whose GPU times are summarised.";

/// The suite page each session runs.
const SUITE: &str = "tethered";
/// How long a session's page may take to report: the import, a level's
/// textures transcoded, the path.
const REPORT_TIMEOUT: Duration = Duration::from_secs(1500);
/// How long to wait for the phone to be unlocked.
const UNLOCK_WAIT: Duration = Duration::from_secs(180);
/// How often the page's wake lock is checked.
const POLL: Duration = Duration::from_secs(2);
/// Safari's GPU process, whose GPU intervals are the page's.
const GPU_PROCESS: &str = "com.apple.WebKit.GPU";
/// The report's line of the import, its note the import's size and time.
const IMPORT_TEST: &str = "ok imports what a New Game reads from the Mac's installer";
/// The report's line of the frames' WebGL passes, its note their JSON.
const PASSES_TEST: &str = "ok each frame's WebGL passes in order";

fn main() -> std::process::ExitCode {
    volya_engine_common::main(USAGE, |args| Some(run(args)))
}

/// What a run does.
#[derive(Debug, PartialEq)]
struct Options {
    sessions: u32,
    /// Whether each session's path is traced ([`trace`]).
    trace: bool,
    /// The console lines typed in the level before the path.
    console: Vec<String>,
    /// An exported trace's GPU intervals to summarise, instead of a run.
    summarise: Option<String>,
    /// Another revision whose build each session runs too.
    rev: Option<String>,
    /// How many times each session runs REV's build and this tree's.
    rounds: u32,
    /// Lines each of which makes one more run of this tree's build.
    extras: Vec<String>,
    /// Whether to start the UI runner serving on the phone ([`steps`]),
    /// instead of a Safari session.
    serve: bool,
    /// Commands sent to the serving runner.
    commands: Vec<String>,
    /// The process whose GPU intervals are summarised.
    process: String,
}

/// One load of the page in a session.
#[derive(Debug, PartialEq)]
struct Run {
    /// What the report calls it.
    label: String,
    /// Whether REV's build is served (the server's next build).
    rev: bool,
    /// The console lines typed before the path.
    console: Vec<String>,
}

/// A session's runs: REV's build and this tree's in turn for each round
/// (this tree's alone without REV), then one of this tree's per extra line.
fn plan(options: &Options) -> Vec<Run> {
    let mut runs = Vec::new();
    for round in 1..=options.rounds {
        if let Some(rev) = &options.rev {
            runs.push(Run {
                label: format!("{rev}, round {round}"),
                rev: true,
                console: options.console.clone(),
            });
        }
        let label = match options.rev {
            Some(_) => format!("this tree, round {round}"),
            None => "this tree".into(),
        };
        runs.push(Run {
            label,
            rev: false,
            console: options.console.clone(),
        });
    }
    for extra in &options.extras {
        let mut console = options.console.clone();
        console.extend([extra.clone(), "vid_restart".into()]);
        runs.push(Run {
            label: format!("this tree with {extra}"),
            rev: false,
            console,
        });
    }
    runs
}

fn parse(args: &[&str]) -> Result<Options> {
    let mut options = Options {
        sessions: 1,
        trace: false,
        console: Vec::new(),
        summarise: None,
        rev: None,
        rounds: 1,
        extras: Vec::new(),
        serve: false,
        commands: Vec::new(),
        process: GPU_PROCESS.to_owned(),
    };
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--sessions" => {
                let n = args.next().ok_or("--sessions: expected a number")?;
                options.sessions =
                    n.parse().ok().filter(|&n| n > 0).ok_or_else(|| {
                        format!("--sessions: expected a positive number, got {n}")
                    })?;
            }
            "--trace" => options.trace = true,
            "--rev" => {
                let rev = args.next().ok_or("--rev: expected a revision")?;
                options.rev = Some((*rev).to_owned());
            }
            "--rounds" => {
                let n = args.next().ok_or("--rounds: expected a number")?;
                options.rounds = n
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("--rounds: expected a positive number, got {n}"))?;
            }
            "--extra" => {
                let line = args.next().ok_or("--extra: expected a line")?;
                options.extras.push((*line).to_owned());
            }
            "--console" => {
                let line = args.next().ok_or("--console: expected a line")?;
                options.console.push((*line).to_owned());
            }
            "--serve" => options.serve = true,
            "--do" => {
                let line = args.next().ok_or("--do: expected a command")?;
                options.commands.push((*line).to_owned());
            }
            "--process" => {
                let name = args.next().ok_or("--process: expected a process name")?;
                (*name).clone_into(&mut options.process);
            }
            "--summarise" => {
                let xml = args
                    .next()
                    .ok_or("--summarise: expected an exported trace")?;
                options.summarise = Some((*xml).to_owned());
            }
            _ => {
                return Err(format!(
                    "unexpected {arg}: expected [--sessions N] [--trace] [--console LINE]... [--rev REV [--rounds N]] [--extra LINE]..., --serve, --do COMMAND... [--trace] [--process NAME] or --summarise XML [--process NAME]"
                ));
            }
        }
    }
    if options.rounds > 1 && options.rev.is_none() {
        return Err("--rounds needs --rev".into());
    }
    Ok(options)
}

fn run(args: &[&str]) -> Result {
    let options = parse(args)?;
    if let Some(xml) = &options.summarise {
        return summarise(&root().join(xml), None, &options.process).map(drop);
    }
    if !options.commands.is_empty() {
        return play(&options);
    }
    let sessions = options.sessions;
    // Another revision's build, served as the server's next build.
    let rev_site = match &options.rev {
        Some(rev) => Some(volya_engine_suite::sites_at(rev)?.0),
        None => None,
    };
    machine::wait_memory()?;
    let _lock = PhoneLock::acquire()?;
    let udid = phone()?;
    if options.serve {
        wait_unlocked(&udid)?;
        return steps::serve(&udid);
    }
    let address = cable_address()?;
    step("The test site, over HTTPS on the phone's cable");
    let site = volya_engine_common::data("VOLYA_SITE")?;
    let next = volya_engine_common::data("VOLYA_SITE_NEXT")?;
    // The suites' own directory: the server serves nothing reached through
    // a link out of its mount.
    let tests = root().join("tests/browser");
    let tests = fs::canonicalize(&tests).map_err(|e| format!("{}: {e}", tests.display()))?;
    // With two builds, the app's files are `no-store`: a load gets the
    // build served then, not one cached from the other's.
    let (server, reports) = match &rev_site {
        Some(rev_site) => volya_engine_suite::server(&site, rev_site, &tests, false)?,
        None => volya_engine_suite::server(&site, &next, &tests, true)?,
    };
    let listener =
        TcpListener::bind((IpAddr::V4(address), 0)).map_err(|e| format!("bind {address}: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (config, _) = tls::self_signed()?;
    let server = Arc::new(server);
    let serving = Arc::clone(&server);
    thread::spawn(move || serving.run_tls(listener, config));
    let driver = Driver::start()?;
    let mut imports = Vec::new();
    let traces = std::env::temp_dir().join(format!("volya-engine-iphone-{}", std::process::id()));
    if options.trace {
        fs::create_dir_all(&traces).map_err(|e| format!("{}: {e}", traces.display()))?;
    }
    let runs = plan(&options);
    let mut summaries = Vec::new();
    for n in 1..=sessions {
        let mut session: Option<Session> = None;
        for (k, r) in runs.iter().enumerate() {
            wait_unlocked(&udid)?;
            step(&format!(
                "Session {n} of {sessions} on the iPhone, run {} of {}: {}",
                k + 1,
                runs.len(),
                r.label
            ));
            server.set_next(r.rev);
            let id = volya_engine_suite::run_id("tethered", "iphone");
            let url = format!("https://{address}:{port}{BASE}__test/run/{id}/{SUITE}.html");
            let current = match &mut session {
                Some(s) => s,
                None => session.insert(driver.session(&udid)?),
            };
            let trace = options.trace.then(|| {
                (
                    udid.as_str(),
                    traces.join(format!("session-{n}-run-{}.trace", k + 1)),
                )
            });
            let report = run_session(current, &url, &id, &reports, &r.console, trace);
            // Released before the next load (a load drops it too).
            let _ = current.execute(
                "globalThis.volyaTethered?.release(); return null;",
                Duration::from_secs(30),
            );
            let (report, trace) = report?;
            println!("{report}");
            if let Some(trace) = trace {
                step(&format!("Session {n}, run {}'s GPU intervals", k + 1));
                let xml = trace.with_extension("xml");
                trace::export(&trace, &xml)?;
                println!("==> The trace: {}", trace.display());
                println!("==> Its GPU intervals: {}", xml.display());
                let lines = summarise(&xml, Some(&report), &options.process)?;
                summaries.push((format!("session {n}, {}", r.label), lines));
            }
            if let Some(import) = import_note(&report) {
                imports.push(format!("session {n}, {}: {import}", r.label));
            }
            if !volya_engine_suite::passed(&report) {
                return Err(format!(
                    "session {n}, {}: the {SUITE} suite failed",
                    r.label
                ));
            }
        }
        // Its window closing drops the wake lock too.
        drop(session);
    }
    for (label, lines) in &summaries {
        println!("==> {label}: per-pass GPU times of {GPU_PROCESS}");
        for line in lines {
            println!("    {line}");
        }
    }
    for import in &imports {
        println!("==> {import}");
    }
    Ok(())
}

/// Sends the commands to the serving runner (the `--serve` run holds the
/// phone's lock), recording a Metal System Trace meanwhile when asked.
fn play(options: &Options) -> Result {
    let udid = steps::served()?;
    let out = std::env::temp_dir().join(format!("volya-engine-iphone-{}", std::process::id()));
    fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let recording = if options.trace {
        // As in a session: devicectl first, or xctrace may not find it.
        devicectl(&["device", "info", "details", "--device", &udid])?;
        Some(Recording::start(&udid, &out.join("commands.trace"))?)
    } else {
        None
    };
    let played = steps::play(&udid, &options.commands, &out);
    if let Some(recording) = recording {
        let trace = recording.stop()?;
        step("The commands' GPU intervals");
        let xml = trace.with_extension("xml");
        trace::export(&trace, &xml)?;
        println!("==> The trace: {}", trace.display());
        println!("==> Its GPU intervals: {}", xml.display());
        summarise(&xml, None, &options.process)?;
    }
    played
}
/// Prints the per-pass GPU times of Safari's GPU process in exported GPU
/// intervals `xml`, and the WebGL passes of the session's commonest frames
/// from its `report` where given, which its render commands follow; the
/// per-pass lines.
fn summarise(xml: &Path, report: Option<&str>, process: &str) -> Result<Vec<String>> {
    let text = fs::read_to_string(xml).map_err(|e| format!("{}: {e}", xml.display()))?;
    let intervals = trace::intervals(&text, process)?;
    println!("==> Per-pass GPU times of {process} (Vertex, Fragment, Compute)");
    let lines = trace::summary(&intervals);
    for line in &lines {
        println!("    {line}");
    }
    if let Some(report) = report {
        println!("==> The page's WebGL passes in a frame, in order");
        for line in webgl_passes(report) {
            println!("    {line}");
        }
    }
    Ok(lines)
}

/// The report's frames' WebGL passes, the commonest sequences first: each
/// pass's target and viewport, clears and draws, and other calls.
fn webgl_passes(report: &str) -> Vec<String> {
    let json = report
        .lines()
        .find_map(|l| l.strip_prefix(PASSES_TEST)?.strip_prefix('\t'))
        .and_then(|j| serde_json::from_str::<Value>(j).ok());
    let Some(Value::Array(shapes)) = json else {
        return vec!["none reported".into()];
    };
    let mut lines = Vec::new();
    for shape in &shapes {
        lines.push(format!("{} frames:", shape["frames"]));
        for (n, pass) in shape["passes"].as_array().into_iter().flatten().enumerate() {
            lines.push(format!(
                "  {}. {} {}: {} clears, {} draws; calls {}",
                n + 1,
                pass["target"].as_str().unwrap_or("?"),
                pass["viewport"].as_str().unwrap_or("?"),
                pass["clears"],
                pass["draws"],
                pass["order"].as_str().unwrap_or("?"),
            ));
        }
    }
    lines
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

/// This Mac's link-local IPv4 address on the phone's cable: the one
/// USB Ethernet interface with an address in 169.254.0.0/16 (the phone's
/// network over its cable; measured with iOS 27.2). The server listens
/// there only, not on the LAN.
fn cable_address() -> Result<Ipv4Addr> {
    let text = output(&mut cmd("ifconfig", &["-v"]))?;
    let found = usb_link_local(&text);
    match found.as_slice() {
        [(_, address)] => Ok(*address),
        [] => Err("no USB Ethernet interface with a link-local address: is the iPhone connected by cable?".into()),
        _ => Err(format!(
            "several USB Ethernet interfaces with link-local addresses ({}): can't tell the iPhone's",
            found.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The USB Ethernet interfaces in `ifconfig -v`'s output with a
/// link-local IPv4 address, and the address.
fn usb_link_local(text: &str) -> Vec<(String, Ipv4Addr)> {
    let mut found = Vec::new();
    let mut name = String::new();
    let (mut usb, mut address) = (false, None);
    let mut flush = |name: &str, usb: bool, address: Option<Ipv4Addr>| {
        if let (true, Some(address)) = (usb, address) {
            found.push((name.to_owned(), address));
        }
    };
    for line in text.lines() {
        if !line.starts_with(char::is_whitespace) {
            flush(&name, usb, address);
            name = line.split(':').next().unwrap_or("").to_owned();
            (usb, address) = (false, None);
            continue;
        }
        let line = line.trim();
        if line == "type: USB Ethernet" {
            usb = true;
        } else if let Some(rest) = line.strip_prefix("inet ") {
            let ip = rest
                .split_whitespace()
                .next()
                .and_then(|a| a.parse::<Ipv4Addr>().ok());
            if let Some(ip) = ip.filter(Ipv4Addr::is_link_local) {
                address = Some(ip);
            }
        }
    }
    flush(&name, usb, address);
    found
}

/// Opens the suite page `url` of run `id` in `session` and keeps the
/// screen's wake lock taken until its report arrives. In the level it
/// answers the page's stages: the `console` lines to type, then the path's
/// start, recording `trace` (the device and the trace's path) meanwhile
/// when given. The report, and the trace recorded.
fn run_session(
    session: &Session,
    url: &str,
    id: &str,
    reports: &Receiver<String>,
    console: &[String],
    trace: Option<(&str, PathBuf)>,
) -> Result<(String, Option<PathBuf>)> {
    let started = Instant::now();
    session.open(url)?;
    let header = format!("run {id}");
    let deadline = started + REPORT_TIMEOUT;
    let mut seen = String::new();
    let mut failing = None;
    let mut taps = 0u32;
    let mut recording = None;
    let mut recorded = None;
    loop {
        match reports.recv_timeout(POLL) {
            Ok(report) if report.lines().next() == Some(header.as_str()) => {
                if let Some(r) = recording.take() {
                    recorded = Some(Recording::stop(r)?);
                }
                return Ok((report, recorded));
            }
            Ok(_) => continue,
            Err(_) if Instant::now() > deadline => {
                return Err(format!("no report within {} s", REPORT_TIMEOUT.as_secs()));
            }
            Err(_) => {}
        }
        // The page may be loading or busy; a failed check is tried again.
        let state = match keep_awake(session, &mut taps) {
            Ok((now, stage)) => {
                if now != seen {
                    println!(
                        "==> {} s: the screen's wake lock {now} ({taps} taps so far)",
                        started.elapsed().as_secs(),
                    );
                    seen = now;
                }
                failing = None;
                stage
            }
            Err(e) => {
                if failing.as_ref() != Some(&e) {
                    println!("==> Checking the wake lock: {e}");
                    failing = Some(e);
                }
                None
            }
        };
        match state.as_deref() {
            Some("level") => {
                let options = serde_json::json!({ "console": console });
                let answered = session.execute(
                    &format!("return globalThis.volyaTethered.go({options});"),
                    Duration::from_secs(60),
                )?;
                if answered == true && !console.is_empty() {
                    println!("==> In the level: typed {}", console.join(", "));
                }
            }
            Some("path") => {
                if let (Some((udid, path)), None, None) = (&trace, &recording, &recorded) {
                    step("Recording the GPU's trace");
                    // xctrace saw the phone offline ("Waiting for device to
                    // boot") until a devicectl request about it connected
                    // its tunnel (measured, Xcode 27.2).
                    devicectl(&["device", "info", "details", "--device", udid])?;
                    recording = Some(Recording::start(udid, path)?);
                }
                let answered = session.execute(
                    "return globalThis.volyaTethered.start();",
                    Duration::from_secs(60),
                )?;
                if answered == true {
                    println!("==> {} s: the path started", started.elapsed().as_secs());
                }
            }
            Some("path done") => {
                if let Some(r) = recording.take() {
                    println!("==> {} s: the path ended", started.elapsed().as_secs());
                    recorded = Some(r.stop()?);
                }
            }
            _ => {}
        }
    }
}

/// Taps the page's wake lock target unless the lock is held, counting the
/// taps in `taps` (the page's first tap may lack a user activation, so
/// taps repeat until it is held); the lock's state before the tap, in
/// words, and the page's stage.
fn keep_awake(session: &Session, taps: &mut u32) -> Result<(String, Option<String>)> {
    let state = session.execute(
        "return globalThis.volyaTethered?.wakeLock() ?? null;",
        Duration::from_secs(60),
    )?;
    if state.is_null() {
        return Ok(("not offered yet".into(), None));
    }
    let stage = state["stage"].as_str().map(str::to_owned);
    if state["held"] == true {
        return Ok(("held".into(), stage));
    }
    let (Some(x), Some(y)) = (state["x"].as_f64(), state["y"].as_f64()) else {
        return Err(format!("no tap target in {state}"));
    };
    session.tap(x, y)?;
    *taps += 1;
    let words = match state["error"].as_str() {
        Some(error) => format!("not held: {error}"),
        None => "not held".into(),
    };
    Ok((words, stage))
}

/// The import's note in a session's `report`: its size and time.
fn import_note(report: &str) -> Option<&str> {
    report
        .lines()
        .find_map(|l| l.strip_prefix(IMPORT_TEST)?.strip_prefix('\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_options() {
        let sessions = |n| Options {
            sessions: n,
            trace: false,
            console: Vec::new(),
            summarise: None,
            rev: None,
            rounds: 1,
            extras: Vec::new(),
            serve: false,
            commands: Vec::new(),
            process: GPU_PROCESS.into(),
        };
        assert_eq!(parse(&[]), Ok(sessions(1)));
        assert_eq!(parse(&["--sessions", "3"]), Ok(sessions(3)));
        assert_eq!(
            parse(&[
                "--trace",
                "--console",
                "_preset Extreme",
                "--console",
                "vid_restart"
            ]),
            Ok(Options {
                sessions: 1,
                trace: true,
                console: vec!["_preset Extreme".into(), "vid_restart".into()],
                summarise: None,
                rev: None,
                rounds: 1,
                extras: Vec::new(),
                serve: false,
                commands: Vec::new(),
                process: GPU_PROCESS.into(),
            })
        );
        assert!(parse(&["--rounds", "2"]).is_err());
        assert!(parse(&["--rev"]).is_err());
        assert!(parse(&["--console"]).is_err());
        assert!(parse(&["--sessions", "0"]).is_err());
        assert!(parse(&["--sessions"]).is_err());
        assert!(parse(&["3"]).is_err());
    }

    #[test]
    fn plans_the_runs() {
        let options = parse(&[
            "--console",
            "_preset Extreme",
            "--rev",
            "main",
            "--rounds",
            "2",
            "--extra",
            "r__tf_aniso 1",
        ])
        .unwrap();
        let extreme = || vec!["_preset Extreme".to_owned()];
        let run = |label: &str, rev, console| Run {
            label: label.into(),
            rev,
            console,
        };
        assert_eq!(
            plan(&options),
            [
                run("main, round 1", true, extreme()),
                run("this tree, round 1", false, extreme()),
                run("main, round 2", true, extreme()),
                run("this tree, round 2", false, extreme()),
                run(
                    "this tree with r__tf_aniso 1",
                    false,
                    vec![
                        "_preset Extreme".into(),
                        "r__tf_aniso 1".into(),
                        "vid_restart".into()
                    ]
                ),
            ]
        );
        assert_eq!(
            plan(&parse(&[]).unwrap()),
            [run("this tree", false, Vec::new())]
        );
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

    #[test]
    fn finds_the_usb_link_local_address() {
        let text = "\
en0: flags=8863<UP> mtu 1500
\tinet 10.0.0.2 netmask 0xffffff00 broadcast 10.0.0.255
\ttype: Wi-Fi
en9: flags=8863<UP> mtu 1500
\tinet6 fe80::1%en9 prefixlen 64 scopeid 0x20
\ttype: USB Ethernet
en10: flags=8863<UP> mtu 1500
\tinet6 fe80::2%en10 prefixlen 64 secured scopeid 0x1f
\tinet 169.254.1.2 netmask 0xffff0000 broadcast 169.254.255.255
\ttype: USB Ethernet
";
        assert_eq!(
            usb_link_local(text),
            [("en10".to_owned(), Ipv4Addr::new(169, 254, 1, 2))]
        );
    }

    #[test]
    fn reads_the_import_note() {
        let report = "run x\nsuite tethered\nok imports what a New Game reads from the Mac's installer\t3.10 GiB in 95.2 s\nok other";
        assert_eq!(import_note(report), Some("3.10 GiB in 95.2 s"));
    }
}
