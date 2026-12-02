// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The phone's UI runner (`runner/`, #1400; docs/architecture/web-platform.md,
//! Tethered iPhone): an XCUITest bundle built with `xcodebuild`, signed by
//! the Mac's Xcode account, that serves commands on the phone's screen (as
//! WebDriverAgent does), such as the Home Screen web app's, reached through
//! usbmuxd.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use volya_engine_common::{Result, cmd, output, root, run, step};

use crate::usbmux;

/// The runner's project, in the workspace.
const PROJECT: &str = "tools/iphone/runner/VolyaRunner.xcodeproj";

/// The team of the Mac's Apple Development certificate: its subject's
/// organizational unit. Kept out of the repository.
fn team() -> Result<String> {
    if let Ok(team) = std::env::var("VOLYA_DEVELOPMENT_TEAM") {
        return Ok(team);
    }
    let pem = output(&mut cmd(
        "security",
        &["find-certificate", "-c", "Apple Development", "-p"],
    ))?;
    let pem_file =
        std::env::temp_dir().join(format!("volya-engine-cert-{}.pem", std::process::id()));
    fs::write(&pem_file, pem).map_err(|e| format!("{}: {e}", pem_file.display()))?;
    let subject = output(&mut cmd(
        "openssl",
        &[
            "x509",
            "-noout",
            "-subject",
            "-in",
            pem_file.to_str().ok_or("path")?,
        ],
    ));
    let _ = fs::remove_file(&pem_file);
    organizational_unit(&subject?)
        .ok_or_else(|| "no Apple Development certificate with a team: sign in to Xcode".into())
}

/// The `OU` of a certificate subject (`subject=UID=…, CN=…, OU=TEAM, O=…`).
fn organizational_unit(subject: &str) -> Option<String> {
    subject
        .split([',', '/'])
        .find_map(|part| part.trim().strip_prefix("OU="))
        .map(|ou| ou.trim().to_owned())
}

/// Builds the runner for device `udid` into `derived`, letting Xcode make
/// or renew its provisioning profile (registering the device);
/// returns its `.xctestrun`.
fn build(derived: &Path, udid: &str) -> Result<PathBuf> {
    step("The UI runner, built and signed");
    let team = format!("DEVELOPMENT_TEAM={}", team()?);
    let project = root().join(PROJECT);
    run(&mut cmd(
        "xcodebuild",
        &[
            "build-for-testing",
            "-quiet",
            "-project",
            project.to_str().ok_or("path")?,
            "-scheme",
            "Steps",
            "-destination",
            &format!("platform=iOS,arch=arm64,id={udid}"),
            "-derivedDataPath",
            derived.to_str().ok_or("path")?,
            "-allowProvisioningUpdates",
            "-allowProvisioningDeviceRegistration",
            &team,
        ],
    ))?;
    let products = derived.join("Build/Products");
    fs::read_dir(&products)
        .map_err(|e| format!("{}: {e}", products.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|x| x == "xctestrun"))
        .ok_or_else(|| format!("no .xctestrun in {}", products.display()))
}

/// The phone's TCP port the runner listens on (WebDriverAgent's).
pub const PORT: u16 = 8100;
/// How long the runner may take to install and start listening.
const START_TIMEOUT: Duration = Duration::from_secs(180);

/// Where a running server's device is noted for the clients.
fn note() -> PathBuf {
    std::env::temp_dir().join("volya-engine-iphone-runner")
}

/// Builds the runner, starts it on device `udid` and keeps it serving until
/// it quits or this process is stopped; `xcodebuild` installs it (as an app:
/// the host app makes it, #1400) and keeps the test running.
pub fn serve(udid: &str) -> Result {
    let derived = root().join("target/iphone-runner");
    let xctestrun = build(&derived, udid)?;
    let result = std::env::temp_dir().join(format!(
        "volya-engine-runner-{}.xcresult",
        std::process::id()
    ));
    step("The UI runner, serving on the iPhone");
    let mut child = cmd(
        "xcodebuild",
        &[
            "test-without-building",
            "-xctestrun",
            xctestrun.to_str().ok_or("path")?,
            "-destination",
            &format!("platform=iOS,arch=arm64,id={udid}"),
            "-resultBundlePath",
            result.to_str().ok_or("path")?,
            // A failure's diagnostics (a sysdiagnose through `devicectl
            // diagnose`) are believed to be what asked for an administrator's
            // password on the Mac (#1400).
            "-collect-test-diagnostics",
            "never",
        ],
    )
    .env("TEST_RUNNER_VOLYA_PORT", PORT.to_string())
    .spawn()
    .map_err(|e| format!("xcodebuild: {e}"))?;
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        if let Ok(reply) = command(udid, "wait 0") {
            println!("==> The runner answers ({reply})");
            break;
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() || Instant::now() > deadline {
            let _ = child.kill();
            return Err("the runner didn't start serving".into());
        }
        thread::sleep(Duration::from_secs(2));
    }
    fs::write(note(), udid).map_err(|e| format!("{}: {e}", note().display()))?;
    println!("==> Send commands: bazel run //tools/iphone -- --do COMMAND...");
    let status = child.wait().map_err(|e| e.to_string());
    let _ = fs::remove_file(note());
    let _ = fs::remove_dir_all(&result);
    status.map(|s| println!("==> The runner stopped ({s})"))
}

/// The device a running server is on.
pub fn served() -> Result<String> {
    fs::read_to_string(note())
        .map_err(|_| "no runner is serving: start one with --serve".to_string())
}

/// Sends one command line to the runner on device `udid`; its answer after
/// `ok`, or its error.
pub fn command(udid: &str, line: &str) -> Result<String> {
    let mut stream = usbmux::connect(udid, PORT)?;
    stream
        .write_all(format!("{line}\n").as_bytes())
        .map_err(|e| format!("the runner: {e}"))?;
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .map_err(|e| format!("the runner: {e}"))?;
    let reply = reply.trim_end();
    match reply.strip_prefix("ok") {
        Some(rest) => Ok(rest.trim_start().to_owned()),
        None if reply.is_empty() => Err("the runner closed the connection".into()),
        None => Err(reply.strip_prefix("error ").unwrap_or(reply).to_owned()),
    }
}

/// Plays `lines` on the serving runner, saving screenshots (`shot`) as PNGs
/// in `out` and printing other answers.
pub fn play(udid: &str, lines: &[String], out: &Path) -> Result {
    let mut shots = 0;
    for line in lines {
        let reply = command(udid, line).map_err(|e| format!("{line}: {e}"))?;
        match line.split(' ').next() {
            Some("shot") => {
                shots += 1;
                let name = line
                    .split(' ')
                    .nth(1)
                    .map_or(format!("shot-{shots}"), str::to_owned);
                let path = out.join(format!("{name}.png"));
                fs::write(&path, base64(&reply)?)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                println!("{line}: {}", path.display());
            }
            Some("tree") => println!("{}", String::from_utf8_lossy(&base64(&reply)?)),
            _ => println!("{line}: ok {reply}"),
        }
    }
    Ok(())
}

/// Standard base64 decoded.
fn base64(text: &str) -> Result<Vec<u8>> {
    let value = |c: u8| -> Result<u32> {
        Ok(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("not base64: {}", c as char)),
        } as u32)
    };
    let text = text.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.chunks(4) {
        let mut bits = 0;
        for (i, &c) in chunk.iter().enumerate() {
            bits |= value(c)? << (18 - 6 * i);
        }
        let bytes = bits.to_be_bytes();
        out.extend(&bytes[1..chunk.len()]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_team() {
        assert_eq!(
            organizational_unit("subject=UID=U, CN=Apple Development: A (B), OU=TEAM1, O=A, C=US"),
            Some("TEAM1".into())
        );
        assert_eq!(organizational_unit("subject=CN=x"), None);
    }

    #[test]
    fn decodes_base64() {
        assert_eq!(base64("aGk=").unwrap(), b"hi");
        assert_eq!(base64("aGVsbG8h").unwrap(), b"hello!");
        assert!(base64("a$").is_err());
    }
}
