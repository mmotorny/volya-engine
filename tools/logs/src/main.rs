// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `bazel run //tools/logs -- <subcommand>`: manages local E2EE keys and pulls
//! sealed `VLOG\x01` session log archives from the Cloudflare Worker relay.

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

const USAGE: &str = "\
Usage:
  bazel run //tools/logs -- init [--endpoint <url>] [--config <path>] [--force] [--print-admin-token]
  bazel run //tools/logs -- public-key [--config <path>]
  bazel run //tools/logs -- pull [--out <dir>] [--config <path>] [--delete]
  bazel run //tools/logs -- seal --pub <130-hex> --in <file> --out <file>
  bazel run //tools/logs -- open [--config <path>] --in <file> --out <file>

Manage local E2EE keys (~/.config/volya-engine/logs.toml, mode 0600) and pull,
decrypt, verify, and save VLOG\\x01 session log ZIP archives.";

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
    pull_logs(&cfg, &secret, &out, delete).map(|_| ())
}

fn pull_logs(
    cfg: &Config,
    secret: &p256::SecretKey,
    out_dir: &Path,
    delete: bool,
) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

    let list_url = format!("{}/v1/logs", cfg.endpoint);
    let list_bytes = curl_authed("GET", &list_url, &cfg.admin_token)?;
    let listed: ListLogsResponse = serde_json::from_slice(&list_bytes)
        .map_err(|e| format!("invalid JSON from {list_url}: {e}"))?;

    let mut saved = Vec::new();
    for entry in &listed.keys {
        let filename = archive_filename_for_key(&entry.name)?;
        let dest = out_dir.join(&filename);
        if dest.exists() {
            continue;
        }

        let item_url = format!("{}/v1/logs/{}", cfg.endpoint, percent_encode(&entry.name));
        let envelope = curl_authed("GET", &item_url, &cfg.admin_token)?;
        let plaintext = open(secret, &envelope).map_err(|e| format!("{}: {e}", entry.name))?;
        if !is_zip_archive(&plaintext) {
            return Err(format!(
                "{}: decrypted payload does not start with ZIP magic",
                entry.name
            ));
        }

        write_atomic(&dest, &plaintext)?;
        if delete {
            curl_authed("DELETE", &item_url, &cfg.admin_token)?;
        }
        println!("{}", dest.display());
        saved.push(dest);
    }

    println!("Pulled {} new log(s).", saved.len());
    Ok(saved)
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
    let plaintext = fs::read(&in_path).map_err(|e| format!("{}: {e}", in_path.display()))?;
    let envelope = seal(&recipient_pub, &plaintext)?;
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
    let plaintext = open(&secret, &envelope)?;
    write_atomic(&out_path, &plaintext)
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
        AAD_LEN, IV_LEN, MIN_ENVELOPE_LEN, decode_hex, generate_keypair, parse_secret_key_hex,
        public_key_bytes,
    };
    use p256::SecretKey;

    fn temp_test_dir(label: &str) -> PathBuf {
        let mut suffix = [0u8; 8];
        fill_random(&mut suffix).unwrap();
        let dir =
            std::env::temp_dir().join(format!("volya-logs-test-{label}-{}", encode_hex(&suffix)));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Builds a valid multi-entry stored (method 0) ZIP archive in memory.
    fn sample_multi_entry_zip() -> Vec<u8> {
        let entries: &[(&[u8], &[u8])] = &[
            (b"session.json", br#"{"version":1,"frames":120}"#),
            (
                b"diagnostics.log",
                b"INFO engine started\nINFO level loaded\n",
            ),
        ];
        let mut out = Vec::new();
        let mut central = Vec::new();

        for &(name, data) in entries {
            let local_offset = out.len() as u32;
            let crc = crc32_ieee(data);
            let size = data.len() as u32;
            let name_len = name.len() as u16;

            // Local file header (PK\x03\x04)
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name);
            out.extend_from_slice(data);

            // Central directory header (PK\x01\x02)
            central.extend_from_slice(b"PK\x01\x02");
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name);
        }

        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);

        // End of central directory (PK\x05\x06)
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn seal_and_open_round_trip_multi_entry_zip() {
        let (priv_bytes, pub_bytes) = generate_keypair().unwrap();
        let secret = SecretKey::from_slice(&priv_bytes).unwrap();
        let zip = sample_multi_entry_zip();
        assert!(is_zip_archive(&zip));

        let envelope = seal(&pub_bytes, &zip).unwrap();
        assert_eq!(envelope.len(), MIN_ENVELOPE_LEN + zip.len());
        assert_eq!(&envelope[..5], b"VLOG\x01");
        assert_eq!(envelope[5], 0x04);

        let opened = open(&secret, &envelope).unwrap();
        assert_eq!(opened, zip);

        // Empty payload also seals to exactly 94 bytes and opens cleanly.
        let empty_env = seal(&pub_bytes, b"").unwrap();
        assert_eq!(empty_env.len(), MIN_ENVELOPE_LEN);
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
            "564c4f470104d114a9d9f4aaaf771e607bb2e4d47a2034a773042bb644247abd\
             8815a1935a079f7d95c4b89b5da484fa69e19f03721718f23aa06d74efec8b8f\
             bf591ee59b830a7f7552954a25b5a7403377ce12ff886138628ef9fe6c4995bc\
             6b7563728155424f76aa612b633712d1d3c004b759",
        )
        .unwrap();
        let expected_plain = decode_hex("504b0304766f6c79612d77656263727970746f").unwrap();
        assert_eq!(open(&secret, &envelope).unwrap(), expected_plain);
    }

    #[test]
    fn tampered_envelopes_and_wrong_keys_fail_authentication() {
        let (priv_bytes, pub_bytes) = generate_keypair().unwrap();
        let secret = SecretKey::from_slice(&priv_bytes).unwrap();
        let (other_priv_bytes, other_pub_bytes) = generate_keypair().unwrap();
        let other_secret = SecretKey::from_slice(&other_priv_bytes).unwrap();

        let zip = sample_multi_entry_zip();
        let envelope = seal(&pub_bytes, &zip).unwrap();

        // Wrong recipient key
        assert!(open(&other_secret, &envelope).is_err());

        // Tampered header magic (part of AAD)
        let mut bad_magic = envelope.clone();
        bad_magic[4] ^= 0x01;
        assert!(open(&secret, &bad_magic).is_err());

        // Tampered ephemeral_pub to off-curve bytes
        let mut off_curve = envelope.clone();
        off_curve[6..38].fill(0x11);
        assert!(open(&secret, &off_curve).is_err());

        // Tampered ephemeral_pub replaced with another valid P-256 curve point
        let mut swapped_ephemeral = envelope.clone();
        swapped_ephemeral[5..AAD_LEN].copy_from_slice(&other_pub_bytes);
        assert!(open(&secret, &swapped_ephemeral).is_err());

        // Tampered IV
        let mut bad_iv = envelope.clone();
        bad_iv[AAD_LEN + IV_LEN - 1] ^= 0x80;
        assert!(open(&secret, &bad_iv).is_err());

        // Tampered ciphertext byte
        let mut bad_ct = envelope.clone();
        bad_ct[AAD_LEN + IV_LEN] ^= 0x01;
        assert!(open(&secret, &bad_ct).is_err());

        // Tampered GCM authentication tag byte
        let mut bad_tag = envelope.clone();
        let last = bad_tag.len() - 1;
        bad_tag[last] ^= 0x01;
        assert!(open(&secret, &bad_tag).is_err());

        // Truncated envelopes
        for len in [0, 5, AAD_LEN, AAD_LEN + IV_LEN, MIN_ENVELOPE_LEN - 1] {
            assert!(open(&secret, &envelope[..len]).is_err());
        }
        assert!(open(&secret, &envelope[..envelope.len() - 1]).is_err());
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

        // CLI seal -> open round-trip on files
        let plain_path = dir.join("input.zip");
        let sealed_path = dir.join("sealed.vlog");
        let opened_path = dir.join("opened.zip");
        let zip = sample_multi_entry_zip();
        fs::write(&plain_path, &zip).unwrap();

        cmd_seal(&[
            "--pub",
            &cfg.public_key,
            "--in",
            plain_path.to_str().unwrap(),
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
        assert_eq!(fs::read(&opened_path).unwrap(), zip);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pull_downloads_decrypts_verifies_zip_and_deletes_when_requested() {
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

        let zip_one = sample_multi_entry_zip();
        let zip_two =
            b"PK\x05\x06\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00"
                .to_vec();
        let store: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::from([
            (
                "logs:1764460000001:a1b2c3d4".to_owned(),
                seal(&recipient_pub, &zip_one).unwrap(),
            ),
            (
                "logs:1764460000002:e5f60718".to_owned(),
                seal(&recipient_pub, &zip_two).unwrap(),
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

        // First pull without --delete pulls both and leaves remote keys intact.
        let pulled = pull_logs(&cfg, &secret, &out_dir, false).unwrap();
        assert_eq!(pulled.len(), 2);
        assert_eq!(
            fs::read(out_dir.join("volya-log-1764460000001-a1b2c3d4.zip")).unwrap(),
            zip_one
        );
        assert_eq!(
            fs::read(out_dir.join("volya-log-1764460000002-e5f60718.zip")).unwrap(),
            zip_two
        );
        assert_eq!(store.lock().unwrap().len(), 2);

        // Second pull skips already-downloaded files.
        let pulled_again = pull_logs(&cfg, &secret, &out_dir, false).unwrap();
        assert!(pulled_again.is_empty());

        // Add a third key and pull with --delete: pulls only the third and deletes it remotely.
        store.lock().unwrap().insert(
            "logs:1764460000003:99887766".to_owned(),
            seal(&recipient_pub, &zip_one).unwrap(),
        );
        let pulled_third = pull_logs(&cfg, &secret, &out_dir, true).unwrap();
        assert_eq!(pulled_third.len(), 1);
        assert!(
            !store
                .lock()
                .unwrap()
                .contains_key("logs:1764460000003:99887766")
        );

        // Add a fourth key with non-ZIP plaintext: pull fails and does not save or delete it.
        store.lock().unwrap().insert(
            "logs:1764460000004:bad00001".to_owned(),
            seal(&recipient_pub, b"not a zip archive").unwrap(),
        );
        assert!(pull_logs(&cfg, &secret, &out_dir, true).is_err());
        assert!(
            !out_dir
                .join("volya-log-1764460000004-bad00001.zip")
                .exists()
        );
        assert!(
            store
                .lock()
                .unwrap()
                .contains_key("logs:1764460000004:bad00001")
        );

        // Shut down mock server cleanly.
        if let Ok(mut conn) = std::net::TcpStream::connect(addr) {
            let _ = conn.write_all(b"SHUTDOWN / HTTP/1.1\r\n\r\n");
        }
        server.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}
