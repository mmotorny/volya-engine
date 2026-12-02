// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/logs -- <subcommand>`: manages local E2EE keys and pulls
//! sealed [`EncryptedLogEnvelope`] session log bundles from the Cloudflare
//! Worker relay into standard `.zip` archives.

mod config;
mod crypto;

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde::Deserialize;

use config::{Config, DEFAULT_ENDPOINT, default_config_path, default_out_dir};
use crypto::{encode_hex, fill_random, is_zip_archive, open, parse_public_key_hex, seal};
use volya_engine_common::Result;
use volya_engine_formats::log_bundle::{decode_bundle, encode_capped_bundle};
use volya_engine_formats::zip::{self, Entry, Modified};

const USAGE: &str = "\
Usage:
  bazel run //tools/logs -- init [--endpoint <url>] [--config <path>] [--force] [--print-admin-token]
  bazel run //tools/logs -- public-key [--config <path>]
  bazel run //tools/logs -- pull [--out <dir>] [--config <path>] [--delete]
  bazel run //tools/logs -- seal --pub <130-hex> --in <file> --out <file>
  bazel run //tools/logs -- open [--config <path>] --in <file> --out <file>

Manage local E2EE keys (~/.config/volya-engine/logs.toml, mode 0600) and pull,
decrypt, verify, and unpack EncryptedLogEnvelope session log bundles into ZIP archives.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, run_cli)
}

fn run_cli(args: &[&str]) -> Option<Result> {
    match args {
        ["init", rest @ ..] => Some(cmd_init(rest)),
        ["public-key", rest @ ..] => Some(cmd_public_key(rest)),
        ["pull", rest @ ..] => Some(cmd_pull(rest)),
        ["seal", rest @ ..] => Some(cmd_seal(rest)),
        ["open", rest @ ..] => Some(cmd_open(rest)),
        _ => None,
    }
}

fn cmd_init(mut args: &[&str]) -> Result {
    let mut endpoint: Option<&str> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut force = false;
    let mut print_admin_token = false;

    while !args.is_empty() {
        match args {
            ["--endpoint", url, rest @ ..] => {
                endpoint = Some(url);
                args = rest;
            }
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            ["--force", rest @ ..] => {
                force = true;
                args = rest;
            }
            ["--print-admin-token", rest @ ..] => {
                print_admin_token = true;
                args = rest;
            }
            other => return Err(format!("init: unexpected arguments {}", other.join(" "))),
        }
    }

    let path = match config_path {
        Some(p) => p,
        None => default_config_path()?,
    };
    let cfg = Config::generate(endpoint.unwrap_or(DEFAULT_ENDPOINT))?;
    cfg.save(&path, force)?;

    println!("config = {}", path.display());
    println!("endpoint = {}", cfg.endpoint);
    println!("public_key = {}", cfg.public_key);
    if print_admin_token {
        println!("admin_token = {}", cfg.admin_token);
    }
    Ok(())
}

fn cmd_public_key(mut args: &[&str]) -> Result {
    let mut config_path: Option<PathBuf> = None;
    while !args.is_empty() {
        match args {
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            other => {
                return Err(format!(
                    "public-key: unexpected arguments {}",
                    other.join(" ")
                ));
            }
        }
    }
    let path = match config_path {
        Some(p) => p,
        None => default_config_path()?,
    };
    let (cfg, _) = Config::load(&path)?;
    println!("{}", cfg.public_key);
    Ok(())
}

#[derive(Deserialize)]
struct ListLogsResponse {
    keys: Vec<RemoteLogKey>,
}

#[derive(Deserialize)]
struct RemoteLogKey {
    name: String,
}

fn cmd_pull(mut args: &[&str]) -> Result {
    let mut out_dir: Option<PathBuf> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut delete = false;

    while !args.is_empty() {
        match args {
            ["--out", dir, rest @ ..] => {
                out_dir = Some(PathBuf::from(dir));
                args = rest;
            }
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            ["--delete", rest @ ..] => {
                delete = true;
                args = rest;
            }
            other => return Err(format!("pull: unexpected arguments {}", other.join(" "))),
        }
    }

    let cfg_path = match config_path {
        Some(p) => p,
        None => default_config_path()?,
    };
    let out = match out_dir {
        Some(d) => d,
        None => default_out_dir()?,
    };
    let (cfg, secret) = Config::load(&cfg_path)?;
    let pulled = pull_logs(&cfg, &secret, &out, delete)?;
    match pulled.skipped.len() {
        0 => Ok(()),
        n => Err(format!("skipped {n} upload(s) that couldn't be decoded")),
    }
}

/// What one `pull` did: the archives it saved, and the uploads it couldn't
/// decode, left unsaved and on the relay.
#[derive(Debug, Default)]
struct Pulled {
    saved: Vec<PathBuf>,
    skipped: Vec<String>,
}

fn pull_logs(
    cfg: &Config,
    secret: &p256::SecretKey,
    out_dir: &Path,
    delete: bool,
) -> Result<Pulled> {
    fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

    let list_url = format!("{}/v1/logs", cfg.endpoint);
    let list_bytes = curl_authed("GET", &list_url, &cfg.admin_token)?;
    let listed: ListLogsResponse = serde_json::from_slice(&list_bytes)
        .map_err(|e| format!("invalid JSON from {list_url}: {e}"))?;

    let mut pulled = Pulled::default();
    for entry in &listed.keys {
        let filename = archive_filename_for_key(&entry.name)?;
        let dest = out_dir.join(&filename);
        if dest.exists() {
            continue;
        }

        let item_url = format!("{}/v1/logs/{}", cfg.endpoint, percent_encode(&entry.name));
        let envelope = curl_authed("GET", &item_url, &cfg.admin_token)?;
        let zip_bytes = match open_to_zip(secret, &envelope) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!("skipped {}: {e}", entry.name);
                pulled.skipped.push(entry.name.clone());
                continue;
            }
        };

        write_atomic(&dest, &zip_bytes)?;
        if delete {
            curl_authed("DELETE", &item_url, &cfg.admin_token)?;
        }
        println!("{}", dest.display());
        pulled.saved.push(dest);
    }

    println!("Pulled {} new log(s).", pulled.saved.len());
    Ok(pulled)
}

fn archive_filename_for_key(key: &str) -> Result<String> {
    let Some(rest) = key.strip_prefix("logs:") else {
        return Err(format!(
            "unexpected remote key {key:?} (expected logs:<ts>:<id>)"
        ));
    };
    let Some((ts, id)) = rest.split_once(':') else {
        return Err(format!(
            "unexpected remote key {key:?} (expected logs:<ts>:<id>)"
        ));
    };
    let is_safe = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if !is_safe(ts) || !is_safe(id) {
        return Err(format!("unsafe characters in remote key {key:?}"));
    }
    Ok(format!("volya-log-{ts}-{id}.zip"))
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// Runs `curl --config -` so `Authorization: Bearer <token>` is passed via stdin
/// rather than appearing in process arguments (`ps`).
fn curl_authed(method: &str, url: &str, admin_token: &str) -> Result<Vec<u8>> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sfS", "--config", "-"]);
    if method != "GET" {
        cmd.args(["-X", method]);
    }
    cmd.arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("header = \"Authorization: Bearer {admin_token}\"\n").as_bytes())
            .map_err(|e| format!("curl stdin: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("curl wait: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "curl {method} {url} failed with {}: {}",
            out.status,
            stderr.trim()
        ));
    }
    Ok(out.stdout)
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;

    let mut nonce = [0u8; 8];
    fill_random(&mut nonce)?;
    let tmp_name = format!(
        ".{}.tmp.{}",
        dest.file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default(),
        encode_hex(&nonce)
    );
    let tmp_path = parent.join(tmp_name);

    let result = (|| -> Result {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
        file.sync_all()
            .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
        drop(file);
        fs::rename(&tmp_path, dest).map_err(|e| format!("{}: {e}", dest.display()))
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    result
}

/// Normalizes `--in` (`LogBundle` bytes or a `.zip` archive holding
/// `xray_player.log` and/or `performance-log.json`) into a verified `LogBundle`.
fn bundle_from_input(input: &[u8]) -> Result<Vec<u8>> {
    if is_zip_archive(input) {
        let entries = zip::read_entries(input)?;
        let mut xray_log: Option<Vec<u8>> = None;
        let mut perf_json: Option<String> = None;
        for (name, data) in entries {
            match name.as_str() {
                "xray_player.log" => xray_log = Some(data),
                "performance-log.json" => {
                    let s = String::from_utf8(data)
                        .map_err(|e| format!("performance-log.json is not valid UTF-8: {e}"))?;
                    perf_json = Some(s);
                }
                other => {
                    return Err(format!(
                        "unexpected ZIP entry {other:?} (expected xray_player.log and/or performance-log.json)"
                    ));
                }
            }
        }
        if xray_log.is_none() && perf_json.is_none() {
            return Err("ZIP archive contains no session logs".into());
        }
        return encode_capped_bundle(xray_log.as_deref(), perf_json.as_deref());
    }

    let unpacked = decode_bundle(input)?;
    if unpacked.xray_player_log.is_none() && unpacked.performance_log_json.is_none() {
        return Err("log bundle contains no session logs".into());
    }
    Ok(input.to_vec())
}

fn cmd_seal(mut args: &[&str]) -> Result {
    let mut pub_hex: Option<&str> = None;
    let mut in_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;

    while !args.is_empty() {
        match args {
            ["--pub", hex, rest @ ..] => {
                pub_hex = Some(hex);
                args = rest;
            }
            ["--in", path, rest @ ..] => {
                in_path = Some(PathBuf::from(path));
                args = rest;
            }
            ["--out", path, rest @ ..] => {
                out_path = Some(PathBuf::from(path));
                args = rest;
            }
            other => return Err(format!("seal: unexpected arguments {}", other.join(" "))),
        }
    }

    let pub_hex = pub_hex.ok_or("seal: missing --pub <130-hex>")?;
    let in_path = in_path.ok_or("seal: missing --in <file>")?;
    let out_path = out_path.ok_or("seal: missing --out <file>")?;

    let (_, recipient_pub) = parse_public_key_hex(pub_hex)?;
    let raw_in = fs::read(&in_path).map_err(|e| format!("{}: {e}", in_path.display()))?;
    let bundle_bytes = bundle_from_input(&raw_in)?;
    let envelope = seal(&recipient_pub, &bundle_bytes)?;
    write_atomic(&out_path, &envelope)
}

fn cmd_open(mut args: &[&str]) -> Result {
    let mut config_path: Option<PathBuf> = None;
    let mut in_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;

    while !args.is_empty() {
        match args {
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            ["--in", path, rest @ ..] => {
                in_path = Some(PathBuf::from(path));
                args = rest;
            }
            ["--out", path, rest @ ..] => {
                out_path = Some(PathBuf::from(path));
                args = rest;
            }
            other => return Err(format!("open: unexpected arguments {}", other.join(" "))),
        }
    }

    let cfg_path = match config_path {
        Some(p) => p,
        None => default_config_path()?,
    };
    let in_path = in_path.ok_or("open: missing --in <file>")?;
    let out_path = out_path.ok_or("open: missing --out <file>")?;

    let (_, secret) = Config::load(&cfg_path)?;
    let envelope = fs::read(&in_path).map_err(|e| format!("{}: {e}", in_path.display()))?;
    let zip_bytes = open_to_zip(&secret, &envelope)?;
    write_atomic(&out_path, &zip_bytes)
}

/// Decrypts an [`EncryptedLogEnvelope`], decodes its `LogBundle` payload, and
/// returns standard `.zip` archive bytes.
fn open_to_zip(secret: &p256::SecretKey, envelope: &[u8]) -> Result<Vec<u8>> {
    let plaintext = open(secret, envelope)?;
    let unpacked = decode_bundle(&plaintext)?;
    let mut entries = Vec::new();
    if let Some(bytes) = &unpacked.xray_player_log {
        entries.push(Entry {
            name: "xray_player.log",
            bytes,
        });
    }
    if let Some(json_text) = &unpacked.performance_log_json {
        entries.push(Entry {
            name: "performance-log.json",
            bytes: json_text.as_bytes(),
        });
    }
    if entries.is_empty() {
        return Err("decrypted log bundle contains no logs".into());
    }
    Ok(zip::deflate(&entries, Modified::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader, Read};
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::{Arc, Mutex};
    use std::thread;

    use crate::crypto::{
        IV_LEN, PUBKEY_LEN, TAG_LEN, decode_hex, generate_keypair, parse_secret_key_hex,
        public_key_bytes,
    };
    use p256::SecretKey;
    use volya_engine_formats::log_bundle::{
        EncryptedLogEnvelope, decode_envelope, encode_bundle, encode_envelope,
    };

    fn temp_test_dir(label: &str) -> PathBuf {
        let mut suffix = [0u8; 8];
        fill_random(&mut suffix).unwrap();
        let dir =
            std::env::temp_dir().join(format!("volya-logs-test-{label}-{}", encode_hex(&suffix)));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_log_bundle(tag: &str) -> (Vec<u8>, Vec<u8>, String) {
        let game = format!("* phase time: 42 ms ({tag})\r\n").into_bytes();
        let trace = format!(
            r#"{{"traceEvents":[{{"ph":"i","name":"session","cat":"volya,v:1","ts":1000,"pid":7,"tid":1,"s":"t","args":{{"version":"{tag}"}}}}],"displayTimeUnit":"ms","otherData":{{"stored":true}}}}"#
        );
        let bundle = encode_bundle(Some(&game), Some(&trace)).unwrap();
        (bundle, game, trace)
    }

    #[test]
    fn seal_and_open_round_trip_protobuf_envelope_without_magic_bytes() {
        let (priv_bytes, pub_bytes) = generate_keypair().unwrap();
        let secret = SecretKey::from_slice(&priv_bytes).unwrap();
        let (bundle, _, _) = sample_log_bundle("roundtrip");

        let wire = seal(&pub_bytes, &bundle).unwrap();
        assert!(
            !wire.starts_with(&[0x56, 0x4c, 0x4f, 0x47]),
            "envelope must not carry VLOG magic bytes"
        );
        let decoded = decode_envelope(&wire).unwrap();
        assert_eq!(decoded.p256_ephemeral_public_key.len(), PUBKEY_LEN);
        assert_eq!(decoded.p256_ephemeral_public_key[0], 0x04);
        assert_eq!(decoded.aes256_gcm_iv.len(), IV_LEN);
        assert_eq!(decoded.ciphertext_and_tag.len(), bundle.len() + TAG_LEN);

        let opened = open(&secret, &wire).unwrap();
        assert_eq!(opened, bundle);

        // Empty cryptographic payload also seals and opens cleanly.
        let empty_env = seal(&pub_bytes, b"").unwrap();
        assert!(open(&secret, &empty_env).unwrap().is_empty());
    }

    #[test]
    fn opens_webcrypto_subtle_sealed_vector() {
        let secret = parse_secret_key_hex(
            "e8c4b6e74084789bb283337ecb45d826aef8eaf784976e78fd9e01fb9f6a9f3c",
        )
        .unwrap();
        assert_eq!(
            encode_hex(&public_key_bytes(&secret)),
            "043352aff74a3fe4f485bfc5bd9d04a9ab01bc525a64e83aa264dd20264189f1\
             4eb7562b54bd6d788e59180c9c16b25467cfee439ed25b4f0df0973ea0aa28beff"
        );
        let envelope = decode_hex(
            "0a4104e4d19aa4db9045d81e1aac30af283e605cb07f512412d27697a4a835e9c93b\
             4b02b61150443c7c32777ba24b817b7464e759df1c9fad9a2c3b87f206b4ca712512\
             0c887ed130902831e6dfdd48891a2bb0a3d42c5e3019c6554e8e075e6e315e187cfd\
             2b206c5119e2dced9c15902fb13c17fe70bfc70ce4288131",
        )
        .unwrap();
        let expected_bundle =
            decode_hex("011600e9ff0a142a2077656263727970746f20766563746f720d0a").unwrap();
        assert_eq!(open(&secret, &envelope).unwrap(), expected_bundle);

        let zip_bytes = open_to_zip(&secret, &envelope).unwrap();
        let entries: BTreeMap<String, Vec<u8>> =
            zip::read_entries(&zip_bytes).unwrap().into_iter().collect();
        assert_eq!(
            entries.get("xray_player.log").map(Vec::as_slice),
            Some(b"* webcrypto vector\r\n".as_slice())
        );
    }

    #[test]
    fn tampered_envelopes_and_wrong_keys_fail_authentication() {
        let (priv_bytes, pub_bytes) = generate_keypair().unwrap();
        let secret = SecretKey::from_slice(&priv_bytes).unwrap();
        let (other_priv_bytes, other_pub_bytes) = generate_keypair().unwrap();
        let other_secret = SecretKey::from_slice(&other_priv_bytes).unwrap();

        let (bundle, _, _) = sample_log_bundle("tamper");
        let wire = seal(&pub_bytes, &bundle).unwrap();
        let decoded = decode_envelope(&wire).unwrap();

        // Wrong recipient key
        assert!(open(&other_secret, &wire).is_err());

        // Tampered ephemeral_pub to off-curve bytes
        let mut off_curve = decoded.clone();
        off_curve.p256_ephemeral_public_key[1..33].fill(0x11);
        assert!(open(&secret, &encode_envelope(&off_curve)).is_err());

        // Tampered ephemeral_pub replaced with another valid P-256 curve point (authenticated via AAD + HKDF salt)
        let mut swapped_ephemeral = decoded.clone();
        swapped_ephemeral.p256_ephemeral_public_key = other_pub_bytes.to_vec();
        assert!(open(&secret, &encode_envelope(&swapped_ephemeral)).is_err());

        // Wrong IV length
        let mut short_iv = decoded.clone();
        short_iv.aes256_gcm_iv.pop();
        assert!(open(&secret, &encode_envelope(&short_iv)).is_err());

        // Tampered IV byte
        let mut bad_iv = decoded.clone();
        bad_iv.aes256_gcm_iv[IV_LEN - 1] ^= 0x80;
        assert!(open(&secret, &encode_envelope(&bad_iv)).is_err());

        // Tampered ciphertext byte
        let mut bad_ct = decoded.clone();
        bad_ct.ciphertext_and_tag[0] ^= 0x01;
        assert!(open(&secret, &encode_envelope(&bad_ct)).is_err());

        // Tampered GCM authentication tag byte
        let mut bad_tag = decoded.clone();
        let last = bad_tag.ciphertext_and_tag.len() - 1;
        bad_tag.ciphertext_and_tag[last] ^= 0x01;
        assert!(open(&secret, &encode_envelope(&bad_tag)).is_err());

        // Empty / truncated / malformed wire bytes
        assert!(open(&secret, &[]).is_err());
        assert!(open(&secret, &[0x00]).is_err());
        assert!(open(&secret, &wire[..wire.len() - 1]).is_err());
        assert!(
            open(
                &secret,
                &encode_envelope(&EncryptedLogEnvelope {
                    p256_ephemeral_public_key: decoded.p256_ephemeral_public_key,
                    aes256_gcm_iv: decoded.aes256_gcm_iv,
                    ciphertext_and_tag: vec![0u8; TAG_LEN - 1],
                })
            )
            .is_err()
        );
    }

    #[test]
    fn config_init_sets_0600_mode_and_cli_seal_open_round_trip() {
        let dir = temp_test_dir("config");
        let cfg_dir = dir.join("nested/volya-engine");
        let cfg_path = cfg_dir.join("logs.toml");
        let cfg_str = cfg_path.to_str().unwrap();

        cmd_init(&[
            "--endpoint",
            "https://example.workers.dev/",
            "--config",
            cfg_str,
        ])
        .unwrap();

        let dir_mode = fs::metadata(&cfg_dir).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);

        // Refuses overwrite without --force
        assert!(cmd_init(&["--config", cfg_str]).is_err());

        // Overwrites cleanly with --force and keeps 0600 permissions
        fs::set_permissions(&cfg_path, fs::Permissions::from_mode(0o644)).unwrap();
        cmd_init(&["--config", cfg_str, "--force"]).unwrap();
        let file_mode_after = fs::metadata(&cfg_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode_after, 0o600);

        let (cfg, _) = Config::load(&cfg_path).unwrap();
        assert_eq!(cfg.endpoint, DEFAULT_ENDPOINT);
        assert_eq!(cfg.admin_token.len(), 64);
        assert_eq!(cfg.private_key.len(), 64);
        assert_eq!(cfg.public_key.len(), 130);

        // 1. CLI `seal` (from LogBundle) -> `open` (to .zip) round-trip
        let (bundle, expected_game, expected_trace) = sample_log_bundle("cli");
        let bundle_path = dir.join("input.bundle");
        let sealed_path = dir.join("sealed.vlog");
        let opened_path = dir.join("opened.zip");
        fs::write(&bundle_path, &bundle).unwrap();

        cmd_seal(&[
            "--pub",
            &cfg.public_key,
            "--in",
            bundle_path.to_str().unwrap(),
            "--out",
            sealed_path.to_str().unwrap(),
        ])
        .unwrap();
        cmd_open(&[
            "--config",
            cfg_str,
            "--in",
            sealed_path.to_str().unwrap(),
            "--out",
            opened_path.to_str().unwrap(),
        ])
        .unwrap();

        let zip_bytes = fs::read(&opened_path).unwrap();
        assert!(is_zip_archive(&zip_bytes));
        let unzipped: BTreeMap<String, Vec<u8>> =
            zip::read_entries(&zip_bytes).unwrap().into_iter().collect();
        assert_eq!(
            unzipped.get("xray_player.log").map(Vec::as_slice),
            Some(expected_game.as_slice())
        );
        let orig_trace_val: serde_json::Value = serde_json::from_str(&expected_trace).unwrap();
        let got_trace_val: serde_json::Value =
            serde_json::from_slice(unzipped.get("performance-log.json").unwrap()).unwrap();
        assert_eq!(got_trace_val, orig_trace_val);

        // 2. CLI `seal` (from .zip) -> `open` (to .zip) round-trip
        let resealed_path = dir.join("resealed.vlog");
        let reopened_path = dir.join("reopened.zip");
        cmd_seal(&[
            "--pub",
            &cfg.public_key,
            "--in",
            opened_path.to_str().unwrap(),
            "--out",
            resealed_path.to_str().unwrap(),
        ])
        .unwrap();
        cmd_open(&[
            "--config",
            cfg_str,
            "--in",
            resealed_path.to_str().unwrap(),
            "--out",
            reopened_path.to_str().unwrap(),
        ])
        .unwrap();
        let reopened_entries: BTreeMap<String, Vec<u8>> =
            zip::read_entries(&fs::read(&reopened_path).unwrap())
                .unwrap()
                .into_iter()
                .collect();
        assert_eq!(
            reopened_entries.get("xray_player.log").map(Vec::as_slice),
            Some(expected_game.as_slice())
        );
        let reopened_trace_val: serde_json::Value =
            serde_json::from_slice(reopened_entries.get("performance-log.json").unwrap()).unwrap();
        assert_eq!(reopened_trace_val, orig_trace_val);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pull_downloads_decrypts_unpacks_bundles_to_zip_and_deletes_when_requested() {
        let dir = temp_test_dir("pull");
        let cfg_path = dir.join("logs.toml");
        let out_dir = dir.join("pulled");

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let endpoint = format!("http://{addr}");

        let mut cfg = Config::generate(&endpoint).unwrap();
        cfg.endpoint = endpoint.clone();
        cfg.save(&cfg_path, true).unwrap();
        let (_, secret) = Config::load(&cfg_path).unwrap();
        let (_, recipient_pub) = parse_public_key_hex(&cfg.public_key).unwrap();

        let (bundle_one, game_one, trace_one) = sample_log_bundle("one");
        let (bundle_two, game_two, trace_two) = sample_log_bundle("two");
        let store: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::from([
            (
                "logs:1764460000001:a1b2c3d4".to_owned(),
                seal(&recipient_pub, &bundle_one).unwrap(),
            ),
            (
                "logs:1764460000002:e5f60718".to_owned(),
                seal(&recipient_pub, &bundle_two).unwrap(),
            ),
        ])));

        let server_store = Arc::clone(&store);
        let expected_auth = format!("Bearer {}", cfg.admin_token);
        let server = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
                    continue;
                }
                let parts: Vec<&str> = req_line.split_whitespace().collect();
                if parts.len() < 2 {
                    continue;
                }
                let (method, path) = (parts[0], parts[1]);
                if method == "SHUTDOWN" {
                    break;
                }
                let mut auth_ok = false;
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((name, val)) = trimmed.split_once(':') {
                        if name.eq_ignore_ascii_case("authorization") && val.trim() == expected_auth
                        {
                            auth_ok = true;
                        }
                        if name.eq_ignore_ascii_case("content-length") {
                            content_len = val.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if content_len > 0 {
                    let mut discard = vec![0u8; content_len];
                    let _ = reader.read_exact(&mut discard);
                }

                if !auth_ok {
                    let _ = stream.write_all(
                        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }

                if method == "GET" && path == "/v1/logs" {
                    let guard = server_store.lock().unwrap();
                    let entries: Vec<String> = guard
                        .keys()
                        .map(|k| format!(r#"{{"name":"{k}"}}"#))
                        .collect();
                    let body = format!(r#"{{"keys":[{}]}}"#, entries.join(","));
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body.as_bytes());
                } else if let Some(encoded) = path.strip_prefix("/v1/logs/") {
                    let key = encoded.replace("%3A", ":").replace("%3a", ":");
                    let mut guard = server_store.lock().unwrap();
                    if method == "GET" {
                        if let Some(blob) = guard.get(&key) {
                            let header = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                                blob.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(blob);
                        } else {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    } else if method == "DELETE" {
                        guard.remove(&key);
                        let body = br#"{"deleted":true}"#;
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(body);
                    }
                }
            }
        });

        let check_saved_zip = |zip_path: PathBuf, expected_game: &[u8], expected_trace: &str| {
            let zip_bytes = fs::read(zip_path).unwrap();
            assert!(is_zip_archive(&zip_bytes));
            let unzipped: BTreeMap<String, Vec<u8>> =
                zip::read_entries(&zip_bytes).unwrap().into_iter().collect();
            assert_eq!(
                unzipped.get("xray_player.log").map(Vec::as_slice),
                Some(expected_game)
            );
            let orig_val: serde_json::Value = serde_json::from_str(expected_trace).unwrap();
            let got_val: serde_json::Value =
                serde_json::from_slice(unzipped.get("performance-log.json").unwrap()).unwrap();
            assert_eq!(got_val, orig_val);
        };

        // First pull without --delete pulls both and leaves remote keys intact.
        let pulled = pull_logs(&cfg, &secret, &out_dir, false).unwrap();
        assert_eq!(pulled.saved.len(), 2);
        assert!(pulled.skipped.is_empty());
        check_saved_zip(
            out_dir.join("volya-log-1764460000001-a1b2c3d4.zip"),
            &game_one,
            &trace_one,
        );
        check_saved_zip(
            out_dir.join("volya-log-1764460000002-e5f60718.zip"),
            &game_two,
            &trace_two,
        );
        assert_eq!(store.lock().unwrap().len(), 2);

        // Second pull skips already-downloaded files.
        let pulled_again = pull_logs(&cfg, &secret, &out_dir, false).unwrap();
        assert!(pulled_again.saved.is_empty());

        // Add a third key and pull with --delete: pulls only the third and deletes it remotely.
        store.lock().unwrap().insert(
            "logs:1764460000003:99887766".to_owned(),
            seal(&recipient_pub, &bundle_one).unwrap(),
        );
        let pulled_third = pull_logs(&cfg, &secret, &out_dir, true).unwrap();
        assert_eq!(pulled_third.saved.len(), 1);
        assert!(
            !store
                .lock()
                .unwrap()
                .contains_key("logs:1764460000003:99887766")
        );

        // Add a fourth key with invalid LogBundle plaintext, then a good fifth: pull with
        // --delete skips the fourth (neither saved nor deleted) and pulls and deletes the fifth.
        store.lock().unwrap().insert(
            "logs:1764460000004:bad00001".to_owned(),
            seal(&recipient_pub, b"not a valid log bundle").unwrap(),
        );
        store.lock().unwrap().insert(
            "logs:1764460000005:600d0001".to_owned(),
            seal(&recipient_pub, &bundle_two).unwrap(),
        );
        let pulled_past_bad = pull_logs(&cfg, &secret, &out_dir, true).unwrap();
        assert_eq!(pulled_past_bad.skipped, ["logs:1764460000004:bad00001"]);
        assert_eq!(
            pulled_past_bad.saved,
            [out_dir.join("volya-log-1764460000005-600d0001.zip")]
        );
        check_saved_zip(
            out_dir.join("volya-log-1764460000005-600d0001.zip"),
            &game_two,
            &trace_two,
        );
        assert!(
            !out_dir
                .join("volya-log-1764460000004-bad00001.zip")
                .exists()
        );
        {
            let guard = store.lock().unwrap();
            assert!(guard.contains_key("logs:1764460000004:bad00001"));
            assert!(!guard.contains_key("logs:1764460000005:600d0001"));
        }

        // An envelope that isn't a Protobuf at all is skipped the same way, every pull.
        store.lock().unwrap().insert(
            "logs:1764460000006:bad00002".to_owned(),
            b"\x0e not an envelope".to_vec(),
        );
        let pulled_bad_only = pull_logs(&cfg, &secret, &out_dir, true).unwrap();
        assert!(pulled_bad_only.saved.is_empty());
        assert_eq!(
            pulled_bad_only.skipped,
            ["logs:1764460000004:bad00001", "logs:1764460000006:bad00002"]
        );
        assert_eq!(store.lock().unwrap().len(), 4);

        // Shut down mock server cleanly.
        if let Ok(mut conn) = std::net::TcpStream::connect(addr) {
            let _ = conn.write_all(b"SHUTDOWN / HTTP/1.1\r\n\r\n");
        }
        server.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
