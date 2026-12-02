// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/logs -- <subcommand>`: manages local E2EE keys and lists,
//! gets and deletes sealed [`EncryptedLogEnvelope`] session log bundles on the
//! Cloudflare Worker relay, getting them as standard `.zip` archives.

mod config;
mod crypto;

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Deserialize;

use config::{Config, DEFAULT_ENDPOINT, default_config_path};
use crypto::{encode_hex, fill_random, is_zip_archive, open, parse_public_key_hex, seal};
use volya_engine_common::Result;
use volya_engine_formats::log_bundle::{decode_bundle, encode_capped_bundle};
use volya_engine_formats::zip::{self, Entry, Modified};

const USAGE: &str = "\
Usage:
  bazel run //tools/logs -- init [--endpoint <url>] [--config <path>] [--force] [--print-admin-token]
  bazel run //tools/logs -- public-key [--config <path>]
  bazel run //tools/logs -- list [--config <path>]
  bazel run //tools/logs -- get <key>... --out <dir> [--config <path>]
  bazel run //tools/logs -- delete <key>... [--config <path>]
  bazel run //tools/logs -- seal --pub <130-hex> --in <file> --out <file>
  bazel run //tools/logs -- open [--config <path>] --in <file> --out <file>

Manage local E2EE keys (~/.config/volya-engine/logs.toml, mode 0600) and the
relay's uploads: list them (local upload time, size, expiry, key), get the named
ones decrypted and unpacked into ZIP archives (volya-log-<ms>-<id>.zip), and
delete the named ones. Keys are as list prints them: logs:<ms>:<hex>.";

fn main() -> ExitCode {
    volya_engine_common::main(USAGE, run_cli)
}

fn run_cli(args: &[&str]) -> Option<Result> {
    match args {
        ["init", rest @ ..] => Some(cmd_init(rest)),
        ["public-key", rest @ ..] => Some(cmd_public_key(rest)),
        ["list", rest @ ..] => Some(cmd_list(rest)),
        ["get", rest @ ..] => Some(cmd_get(rest)),
        ["delete", rest @ ..] => Some(cmd_delete(rest)),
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

/// One stored upload as the relay lists it: its key, the envelope's size
/// (`null` for uploads stored without it) and its expiry in Unix seconds.
#[derive(Debug, Deserialize, PartialEq)]
struct RemoteLogKey {
    name: String,
    #[serde(default)]
    bytes: Option<u64>,
    #[serde(default)]
    expiration: Option<i64>,
}

/// A relay key (`logs:<ms>:<hex>`), checked before it reaches a URL or a file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LogKey<'a> {
    key: &'a str,
    millis: i64,
    id: &'a str,
}

impl<'a> LogKey<'a> {
    fn parse(key: &'a str) -> Result<Self> {
        let bad = || format!("unexpected key {key:?} (expected logs:<ms>:<hex>)");
        let (ms, id) = key
            .strip_prefix("logs:")
            .and_then(|rest| rest.split_once(':'))
            .ok_or_else(bad)?;
        let digits = !ms.is_empty() && ms.bytes().all(|b| b.is_ascii_digit());
        let hex = !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit());
        if !digits || !hex {
            return Err(bad());
        }
        let millis = ms.parse().map_err(|_| bad())?;
        Ok(Self { key, millis, id })
    }

    fn archive_filename(&self) -> String {
        format!("volya-log-{}-{}.zip", self.millis, self.id)
    }

    fn url(&self, cfg: &Config) -> String {
        format!("{}/v1/logs/{}", cfg.endpoint, percent_encode(self.key))
    }
}

fn parse_keys<'a>(command: &str, keys: &[&'a str]) -> Result<Vec<LogKey<'a>>> {
    if keys.is_empty() {
        return Err(format!("{command}: missing <key>..."));
    }
    keys.iter().map(|key| LogKey::parse(key)).collect()
}

fn load_config(config_path: Option<PathBuf>) -> Result<(Config, p256::SecretKey)> {
    let path = match config_path {
        Some(p) => p,
        None => default_config_path()?,
    };
    Config::load(&path)
}

fn cmd_list(mut args: &[&str]) -> Result {
    let mut config_path: Option<PathBuf> = None;
    while !args.is_empty() {
        match args {
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            other => return Err(format!("list: unexpected arguments {}", other.join(" "))),
        }
    }
    let (cfg, _) = load_config(config_path)?;
    let tz = TimeZone::system();
    for line in list_lines(&list_logs(&cfg)?, &tz) {
        println!("{line}");
    }
    Ok(())
}

fn list_logs(cfg: &Config) -> Result<Vec<RemoteLogKey>> {
    let url = format!("{}/v1/logs", cfg.endpoint);
    let bytes = curl_authed("GET", &url, &cfg.admin_token)?;
    let listed: ListLogsResponse =
        serde_json::from_slice(&bytes).map_err(|e| format!("invalid JSON from {url}: {e}"))?;
    Ok(listed.keys)
}

/// `list`'s output: a header, then one row per upload, oldest first: its
/// local upload time (from the key), size, local expiry and key.
fn list_lines(keys: &[RemoteLogKey], tz: &TimeZone) -> Vec<String> {
    let local = |ts: Option<Timestamp>| {
        ts.map_or_else(
            || "?".to_owned(),
            |ts| {
                ts.to_zoned(tz.clone())
                    .strftime("%Y-%m-%d %H:%M:%S")
                    .to_string()
            },
        )
    };
    let mut rows: Vec<(Option<i64>, [String; 4])> = keys
        .iter()
        .map(|entry| {
            let millis = LogKey::parse(&entry.name).ok().map(|key| key.millis);
            let uploaded = local(millis.and_then(|ms| Timestamp::from_millisecond(ms).ok()));
            let size = entry.bytes.map_or_else(
                || "?".to_owned(),
                |b| format!("{:.1} KiB", b as f64 / 1024.0),
            );
            let expires = local(
                entry
                    .expiration
                    .and_then(|s| Timestamp::from_second(s).ok()),
            );
            (millis, [uploaded, size, expires, entry.name.clone()])
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1[3].cmp(&b.1[3])));

    let header = ["UPLOADED", "SIZE", "EXPIRES", "KEY"].map(str::to_owned);
    let mut widths = header.clone().map(|h| h.len());
    for (_, cells) in &rows {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.len());
        }
    }
    std::iter::once(&header)
        .chain(rows.iter().map(|(_, cells)| cells))
        .map(|cells| {
            format!(
                "{:<w0$}  {:>w1$}  {:<w2$}  {}",
                cells[0],
                cells[1],
                cells[2],
                cells[3],
                w0 = widths[0],
                w1 = widths[1],
                w2 = widths[2],
            )
        })
        .collect()
}

fn cmd_get(mut args: &[&str]) -> Result {
    let mut out_dir: Option<PathBuf> = None;
    let mut config_path: Option<PathBuf> = None;
    let mut keys = Vec::new();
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
            [key, rest @ ..] if !key.starts_with('-') => {
                keys.push(*key);
                args = rest;
            }
            other => return Err(format!("get: unexpected arguments {}", other.join(" "))),
        }
    }
    let keys = parse_keys("get", &keys)?;
    let out_dir = out_dir.ok_or("get: missing --out <dir>")?;
    let (cfg, secret) = load_config(config_path)?;
    let got = get_logs(&cfg, &secret, &keys, &out_dir)?;
    match got.failed.len() {
        0 => Ok(()),
        n => Err(format!("couldn't get {n} upload(s)")),
    }
}

/// What one `get` did: the archives it saved, and the uploads it couldn't
/// download or decode, left unsaved.
#[derive(Debug, Default)]
struct Got {
    saved: Vec<PathBuf>,
    failed: Vec<String>,
}

/// Downloads, decrypts and unpacks exactly `keys` into `out_dir`, one `.zip`
/// each; reports an upload it can't download or decode on stderr and goes on.
fn get_logs(
    cfg: &Config,
    secret: &p256::SecretKey,
    keys: &[LogKey],
    out_dir: &Path,
) -> Result<Got> {
    fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut got = Got::default();
    for key in keys {
        let zip_bytes = curl_authed("GET", &key.url(cfg), &cfg.admin_token)
            .and_then(|envelope| open_to_zip(secret, &envelope));
        match zip_bytes {
            Ok(bytes) => {
                let dest = out_dir.join(key.archive_filename());
                write_atomic(&dest, &bytes)?;
                println!("{}", dest.display());
                got.saved.push(dest);
            }
            Err(e) => {
                eprintln!("couldn't get {}: {e}", key.key);
                got.failed.push(key.key.to_owned());
            }
        }
    }
    Ok(got)
}

fn cmd_delete(mut args: &[&str]) -> Result {
    let mut config_path: Option<PathBuf> = None;
    let mut keys = Vec::new();
    while !args.is_empty() {
        match args {
            ["--config", path, rest @ ..] => {
                config_path = Some(PathBuf::from(path));
                args = rest;
            }
            [key, rest @ ..] if !key.starts_with('-') => {
                keys.push(*key);
                args = rest;
            }
            other => return Err(format!("delete: unexpected arguments {}", other.join(" "))),
        }
    }
    let keys = parse_keys("delete", &keys)?;
    let (cfg, _) = load_config(config_path)?;
    delete_logs(&cfg, &keys)
}

fn delete_logs(cfg: &Config, keys: &[LogKey]) -> Result {
    for key in keys {
        curl_authed("DELETE", &key.url(cfg), &cfg.admin_token)?;
        println!("deleted {}", key.key);
    }
    Ok(())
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

    type Store = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

    /// A local stand-in for the relay's admin API (`GET /v1/logs`,
    /// `GET`/`DELETE /v1/logs/<key>`), checking the bearer token. Each stored
    /// upload expires at its key's time plus 7 days, like the relay's KV TTL.
    struct MockRelay {
        dir: PathBuf,
        cfg: Config,
        secret: SecretKey,
        recipient_pub: [u8; PUBKEY_LEN],
        store: Store,
        addr: std::net::SocketAddr,
        server: Option<thread::JoinHandle<()>>,
    }

    impl MockRelay {
        fn start(label: &str) -> Self {
            let dir = temp_test_dir(label);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let cfg = Config::generate(&format!("http://{addr}")).unwrap();
            let cfg_path = dir.join("logs.toml");
            cfg.save(&cfg_path, true).unwrap();
            let (_, secret) = Config::load(&cfg_path).unwrap();
            let (_, recipient_pub) = parse_public_key_hex(&cfg.public_key).unwrap();
            let store: Store = Arc::default();
            let server_store = Arc::clone(&store);
            let expected_auth = format!("Bearer {}", cfg.admin_token);
            let server = thread::spawn(move || serve(listener, server_store, expected_auth));
            Self {
                dir,
                cfg,
                secret,
                recipient_pub,
                store,
                addr,
                server: Some(server),
            }
        }

        fn put(&self, key: &str, envelope: Vec<u8>) {
            self.store.lock().unwrap().insert(key.to_owned(), envelope);
        }

        fn put_sealed(&self, key: &str, bundle: &[u8]) {
            self.put(key, seal(&self.recipient_pub, bundle).unwrap());
        }

        fn keys(&self) -> Vec<String> {
            self.store.lock().unwrap().keys().cloned().collect()
        }
    }

    impl Drop for MockRelay {
        fn drop(&mut self) {
            if let Ok(mut conn) = std::net::TcpStream::connect(self.addr) {
                let _ = conn.write_all(b"SHUTDOWN / HTTP/1.1\r\n\r\n");
            }
            if let Some(server) = self.server.take() {
                let _ = server.join();
            }
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn respond(stream: &mut std::net::TcpStream, status: &str, body: &[u8]) {
        let header = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(header.as_bytes());
        let _ = stream.write_all(body);
    }

    fn serve(listener: TcpListener, store: Store, expected_auth: String) {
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
                    if name.eq_ignore_ascii_case("authorization") && val.trim() == expected_auth {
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
                respond(&mut stream, "401 Unauthorized", b"");
                continue;
            }

            let mut guard = store.lock().unwrap();
            if method == "GET" && path == "/v1/logs" {
                let entries: Vec<String> = guard
                    .iter()
                    .map(|(k, v)| {
                        let ms: i64 = k.split(':').nth(1).unwrap().parse().unwrap();
                        let expiration = ms / 1000 + 7 * 24 * 3600;
                        format!(
                            r#"{{"name":"{k}","bytes":{},"expiration":{expiration}}}"#,
                            v.len()
                        )
                    })
                    .collect();
                let body = format!(r#"{{"keys":[{}]}}"#, entries.join(","));
                respond(&mut stream, "200 OK", body.as_bytes());
            } else if let Some(encoded) = path.strip_prefix("/v1/logs/") {
                let key = encoded.replace("%3A", ":").replace("%3a", ":");
                match method {
                    "GET" => match guard.get(&key) {
                        Some(blob) => respond(&mut stream, "200 OK", blob),
                        None => respond(&mut stream, "404 Not Found", b""),
                    },
                    "DELETE" => {
                        guard.remove(&key);
                        respond(&mut stream, "200 OK", br#"{"deleted":true}"#);
                    }
                    _ => respond(&mut stream, "404 Not Found", b""),
                }
            } else {
                respond(&mut stream, "404 Not Found", b"");
            }
        }
    }

    fn check_saved_zip(zip_path: &Path, expected_game: &[u8], expected_trace: &str) {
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
    }

    #[test]
    fn keys_are_taken_as_list_prints_them() {
        let key = LogKey::parse("logs:1764460000001:a1b2c3d4").unwrap();
        assert_eq!(key.millis, 1764460000001);
        assert_eq!(
            key.archive_filename(),
            "volya-log-1764460000001-a1b2c3d4.zip"
        );
        for bad in [
            "",
            "logs:",
            "logs:1764460000001",
            "logs::a1b2c3d4",
            "logs:1764460000001:",
            "logs:17644x0000001:a1b2c3d4",
            "logs:1764460000001:a1b2/../x",
            "1764460000001:a1b2c3d4",
        ] {
            assert!(LogKey::parse(bad).is_err(), "{bad:?}");
        }
        assert!(cmd_get(&["--out", "x"]).is_err());
        assert!(cmd_get(&["logs:1:a"]).is_err());
        assert!(cmd_delete(&[]).is_err());
        assert!(cmd_get(&["--delete", "logs:1:a", "--out", "x"]).is_err());
    }

    #[test]
    fn list_shows_each_upload_oldest_first_and_downloads_nothing() {
        let relay = MockRelay::start("list");
        relay.put("logs:1764460000002:e5f60718", vec![0u8; 2048]);
        relay.put("logs:1764460000001:a1b2c3d4", vec![0u8; 512]);

        let listed = list_logs(&relay.cfg).unwrap();
        assert_eq!(
            listed[0],
            RemoteLogKey {
                name: "logs:1764460000001:a1b2c3d4".into(),
                bytes: Some(512),
                expiration: Some(1764460000 + 7 * 24 * 3600),
            }
        );
        let lines = list_lines(&listed, &TimeZone::UTC);
        assert_eq!(
            lines,
            [
                "UPLOADED                SIZE  EXPIRES              KEY",
                "2025-11-29 23:46:40  0.5 KiB  2025-12-06 23:46:40  logs:1764460000001:a1b2c3d4",
                "2025-11-29 23:46:40  2.0 KiB  2025-12-06 23:46:40  logs:1764460000002:e5f60718",
            ]
        );
        assert_eq!(relay.keys().len(), 2);

        // Uploads stored without a size or an expiry still list.
        let bare = [RemoteLogKey {
            name: "logs:1764460000003:99887766".into(),
            bytes: None,
            expiration: None,
        }];
        assert_eq!(
            list_lines(&bare, &TimeZone::UTC)[1],
            "2025-11-29 23:46:40     ?  ?        logs:1764460000003:99887766"
        );
    }

    #[test]
    fn get_saves_exactly_the_named_uploads_and_goes_on_past_undecodable_ones() {
        let relay = MockRelay::start("get");
        let out_dir = relay.dir.join("out");
        let (bundle_one, game_one, trace_one) = sample_log_bundle("one");
        let (bundle_two, game_two, trace_two) = sample_log_bundle("two");
        relay.put_sealed("logs:1764460000001:a1b2c3d4", &bundle_one);
        relay.put_sealed("logs:1764460000002:e5f60718", &bundle_two);
        relay.put_sealed("logs:1764460000003:99887766", &bundle_one);
        relay.put_sealed("logs:1764460000004:bad00001", b"not a valid log bundle");
        relay.put(
            "logs:1764460000005:bad00002",
            b"\x0e not an envelope".to_vec(),
        );

        let keys = [
            "logs:1764460000004:bad00001",
            "logs:1764460000001:a1b2c3d4",
            "logs:1764460000005:bad00002",
            "logs:1764460000009:0000beef",
            "logs:1764460000002:e5f60718",
        ];
        let keys = parse_keys("get", &keys).unwrap();
        let got = get_logs(&relay.cfg, &relay.secret, &keys, &out_dir).unwrap();
        assert_eq!(
            got.failed,
            [
                "logs:1764460000004:bad00001",
                "logs:1764460000005:bad00002",
                "logs:1764460000009:0000beef",
            ]
        );
        assert_eq!(
            got.saved,
            [
                out_dir.join("volya-log-1764460000001-a1b2c3d4.zip"),
                out_dir.join("volya-log-1764460000002-e5f60718.zip"),
            ]
        );
        check_saved_zip(&got.saved[0], &game_one, &trace_one);
        check_saved_zip(&got.saved[1], &game_two, &trace_two);
        let mut written: Vec<_> = fs::read_dir(&out_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        written.sort();
        assert_eq!(
            written,
            [
                "volya-log-1764460000001-a1b2c3d4.zip",
                "volya-log-1764460000002-e5f60718.zip",
            ]
        );
        // Nothing is deleted, and getting again overwrites rather than skips.
        assert_eq!(relay.keys().len(), 5);
        let again = get_logs(&relay.cfg, &relay.secret, &keys[1..2], &out_dir).unwrap();
        assert_eq!(again.saved.len(), 1);

        // The command exits non-zero when any named upload failed.
        let cfg_path = relay.dir.join("logs.toml");
        let out = out_dir.to_str().unwrap();
        let cfg_str = cfg_path.to_str().unwrap();
        assert!(
            cmd_get(&[
                "logs:1764460000001:a1b2c3d4",
                "--out",
                out,
                "--config",
                cfg_str
            ])
            .is_ok()
        );
        assert!(
            cmd_get(&[
                "logs:1764460000004:bad00001",
                "--out",
                out,
                "--config",
                cfg_str
            ])
            .is_err()
        );
    }

    #[test]
    fn delete_removes_exactly_the_named_uploads() {
        let relay = MockRelay::start("delete");
        relay.put("logs:1764460000001:a1b2c3d4", vec![1]);
        relay.put("logs:1764460000002:e5f60718", vec![2]);
        relay.put("logs:1764460000003:99887766", vec![3]);
        let cfg_path = relay.dir.join("logs.toml");
        cmd_delete(&[
            "logs:1764460000001:a1b2c3d4",
            "--config",
            cfg_path.to_str().unwrap(),
            "logs:1764460000003:99887766",
        ])
        .unwrap();
        assert_eq!(relay.keys(), ["logs:1764460000002:e5f60718"]);
    }
}
