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
//! import times. One run at a time holds the phone ([`PhoneLock`]). It
//! changes nothing on the phone beyond the session's own (ephemeral) store.

mod webdriver;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;
use volya_engine_common::machine::{self, PhoneLock};
use volya_engine_common::{Result, cmd, output, root, step};
use volya_engine_devserver::{BASE, tls};
use webdriver::{Driver, Session};

const USAGE: &str = "\
Usage: bazel run //tools/iphone [-- --sessions N]

Drives Safari on the tethered iPhone (paired, Developer Mode, Web
Inspector and Remote Automation on, unlocked) for N sessions (default 1):
each imports what a New Game reads from VOLYA_GOG_INSTALLER, served from
this Mac over HTTPS on the cable, starts a New Game and runs a fixed path
through the level, then reports the import time and the frames.";

/// The suite page each session runs.
const SUITE: &str = "tethered";
/// How long a session's page may take to report: the import, a level's
/// textures transcoded, the path.
const REPORT_TIMEOUT: Duration = Duration::from_secs(1500);
/// How long to wait for the phone to be unlocked.
const UNLOCK_WAIT: Duration = Duration::from_secs(180);
/// How often the page's wake lock is checked.
const POLL: Duration = Duration::from_secs(2);
/// The report's line of the import, its note the import's size and time.
const IMPORT_TEST: &str = "ok imports what a New Game reads from the Mac's installer";

fn main() -> std::process::ExitCode {
    volya_engine_common::main(USAGE, |args| Some(run(args)))
}

fn parse(args: &[&str]) -> Result<u32> {
    match args {
        [] => Ok(1),
        ["--sessions", n] => n
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("--sessions: expected a positive number, got {n}")),
        _ => Err("expected [--sessions N]".into()),
    }
}

fn run(args: &[&str]) -> Result {
    let sessions = parse(args)?;
    machine::wait_memory()?;
    let _lock = PhoneLock::acquire()?;
    let udid = phone()?;
    let address = cable_address()?;
    step("The test site, over HTTPS on the phone's cable");
    let site = volya_engine_common::data("VOLYA_SITE")?;
    let next = volya_engine_common::data("VOLYA_SITE_NEXT")?;
    // The suites' own directory: the server serves nothing reached through
    // a link out of its mount.
    let tests = root().join("tests/browser");
    let tests = fs::canonicalize(&tests).map_err(|e| format!("{}: {e}", tests.display()))?;
    let (server, reports) = volya_engine_suite::server(&site, &next, &tests)?;
    let listener =
        TcpListener::bind((IpAddr::V4(address), 0)).map_err(|e| format!("bind {address}: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (config, _) = tls::self_signed()?;
    let server = Arc::new(server);
    thread::spawn(move || server.run_tls(listener, config));
    let driver = Driver::start()?;
    let mut imports = Vec::new();
    for n in 1..=sessions {
        wait_unlocked(&udid)?;
        step(&format!("Session {n} of {sessions} on the iPhone"));
        let id = volya_engine_suite::run_id("tethered", "iphone");
        let url = format!("https://{address}:{port}{BASE}__test/run/{id}/{SUITE}.html");
        let session = driver.session(&udid)?;
        let report = run_session(&session, &url, &id, &reports);
        // Released before the session goes (its window closing drops it too).
        let _ = session.execute(
            "globalThis.volyaTethered?.release(); return null;",
            Duration::from_secs(30),
        );
        drop(session);
        let report = report?;
        println!("{report}");
        if let Some(import) = import_note(&report) {
            imports.push(import.to_owned());
        }
        if !volya_engine_suite::passed(&report) {
            return Err(format!("session {n}: the {SUITE} suite failed"));
        }
    }
    for (n, import) in imports.iter().enumerate() {
        println!("==> Session {}: imported {import}", n + 1);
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
/// screen's wake lock taken until its report arrives; the report.
fn run_session(
    session: &Session,
    url: &str,
    id: &str,
    reports: &Receiver<String>,
) -> Result<String> {
    let started = Instant::now();
    session.open(url)?;
    let header = format!("run {id}");
    let deadline = started + REPORT_TIMEOUT;
    let mut seen = String::new();
    let mut failing = None;
    let mut taps = 0u32;
    loop {
        match reports.recv_timeout(POLL) {
            Ok(report) if report.lines().next() == Some(header.as_str()) => return Ok(report),
            Ok(_) => continue,
            Err(_) if Instant::now() > deadline => {
                return Err(format!("no report within {} s", REPORT_TIMEOUT.as_secs()));
            }
            Err(_) => {}
        }
        // The page may be loading or busy; a failed check is tried again.
        match keep_awake(session, &mut taps) {
            Ok(now) => {
                if now != seen {
                    println!(
                        "==> {} s: the screen's wake lock {now} ({taps} taps so far)",
                        started.elapsed().as_secs(),
                    );
                    seen = now;
                }
                failing = None;
            }
            Err(e) => {
                if failing.as_ref() != Some(&e) {
                    println!("==> Checking the wake lock: {e}");
                    failing = Some(e);
                }
            }
        }
    }
}

/// Taps the page's wake lock target unless the lock is held, counting the
/// taps in `taps` (the page's first tap may lack a user activation, so
/// taps repeat until it is held); the lock's state before the tap, in words.
fn keep_awake(session: &Session, taps: &mut u32) -> Result<String> {
    let state = session.execute(
        "return globalThis.volyaTethered?.wakeLock() ?? null;",
        Duration::from_secs(60),
    )?;
    if state.is_null() {
        return Ok("not offered yet".into());
    }
    if state["held"] == true {
        return Ok("held".into());
    }
    let (Some(x), Some(y)) = (state["x"].as_f64(), state["y"].as_f64()) else {
        return Err(format!("no tap target in {state}"));
    };
    session.tap(x, y)?;
    *taps += 1;
    Ok(match state["error"].as_str() {
        Some(error) => format!("not held: {error}"),
        None => "not held".into(),
    })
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
    fn parses_sessions() {
        assert_eq!(parse(&[]), Ok(1));
        assert_eq!(parse(&["--sessions", "3"]), Ok(3));
        assert!(parse(&["--sessions", "0"]).is_err());
        assert!(parse(&["--sessions"]).is_err());
        assert!(parse(&["3"]).is_err());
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
