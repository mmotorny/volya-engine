// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::thread;

use volya_engine_devserver::{BASE, Server, tls};

const USAGE: &str = "\
Usage: volya-engine-devserver [--root DIR] [--tests DIR] [--installer DIR] [--port PORT]
       [--https-port PORT]

Serves --root (default: dist; under `bazel run //tools/devserver`, the dev
site) under /volya-engine/ like GitHub Pages, and the
browser test suites (default: tests/browser, if present) under
/volya-engine/__test/; open /volya-engine/__test/<suite>.html to run a suite
and print its report here. --installer serves a GOG installer directory to
tests (default: $VOLYA_GOG_INSTALLER, if set). Frames suites dump are written
under $VOLYA_DUMP_DIR, if set, and an earlier run's dumps in
$VOLYA_COMPARE_DIR, if set, are served for suites to compare with.
--https-port also serves the same over HTTPS on PORT at every address of
this computer, for a tethered iPhone, with a self-signed certificate made at
start (a driven session accepts it with acceptInsecureCerts).";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("volya-engine-devserver: {error}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    // `bazel run //tools/devserver`: the dev site from its runfiles and the
    // workspace's suites (the server serves nothing reached through a link
    // out of its mount, and runfiles are links).
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY").map(PathBuf::from);
    let mut root =
        std::env::var_os("VOLYA_SITE").map_or_else(|| PathBuf::from("dist"), PathBuf::from);
    let mut tests = Some(workspace.map_or_else(
        || PathBuf::from("tests/browser"),
        |w| w.join("tests/browser"),
    ))
    .filter(|d| d.is_dir());
    let mut port = 8080u16;
    let mut https_port = None;
    let mut installer = std::env::var_os("VOLYA_GOG_INSTALLER").map(PathBuf::from);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--root" => root = value()?.into(),
            "--tests" => tests = Some(value()?.into()),
            "--installer" => installer = Some(value()?.into()),
            "--port" => port = value()?.parse().map_err(|e| format!("--port: {e}"))?,
            "--https-port" => {
                https_port = Some(
                    value()?
                        .parse::<u16>()
                        .map_err(|e| format!("--https-port: {e}"))?,
                );
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => return Err(format!("unknown argument {arg}")),
        }
    }

    let server = Server::new(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let server = match tests {
        Some(dir) => server
            .with_tests(&dir, Arc::new(|report| println!("{report}\n")))
            .map_err(|e| format!("{}: {e}", dir.display()))?,
        None => server,
    };
    let server = match installer {
        Some(dir) => server
            .with_installer(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?,
        None => server,
    };
    let server = match std::env::var_os("VOLYA_DUMP_DIR") {
        Some(dir) => server
            .with_dumps(std::path::Path::new(&dir))
            .map_err(|e| format!("VOLYA_DUMP_DIR: {e}"))?,
        None => server,
    };
    let server = match std::env::var_os("VOLYA_COMPARE_DIR") {
        Some(dir) => server
            .with_references(std::path::Path::new(&dir))
            .map_err(|e| format!("VOLYA_COMPARE_DIR: {e}"))?,
        None => server,
    };
    let listener = TcpListener::bind(("localhost", port))
        .map_err(|e| format!("bind localhost:{port}: {e}"))?;
    let server = Arc::new(server);
    if let Some(https_port) = https_port {
        let (config, _) = tls::self_signed()?;
        // The unspecified IPv6 address takes IPv4 too (dual-stack), so the
        // phone reaches it at the Mac's LAN or cable link-local address.
        let tls_listener = TcpListener::bind(("::", https_port))
            .map_err(|e| format!("bind port {https_port}: {e}"))?;
        let server = Arc::clone(&server);
        thread::spawn(move || {
            if let Err(error) = server.run_tls(tls_listener, config) {
                eprintln!("volya-engine-devserver: HTTPS: {error}");
            }
        });
        println!("Serving HTTPS at https://<this computer's address>:{https_port}{BASE}");
    }
    println!(
        "Serving {} at http://localhost:{port}{BASE}",
        root.display()
    );
    server.run_shared(listener).map_err(|e| e.to_string())
}
