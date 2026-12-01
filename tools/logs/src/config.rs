// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Configuration file (`~/.config/volya-engine/logs.toml`, `0600`) for the E2EE logs CLI.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use p256::SecretKey;

use crate::crypto::{
    encode_hex, fill_random, generate_keypair, parse_public_key_hex, parse_secret_key_hex,
    public_key_bytes,
};
use volya_engine_common::Result;

pub const DEFAULT_ENDPOINT: &str = "https://volya-engine.mmotorny.workers.dev";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub endpoint: String,
    pub admin_token: String,
    pub private_key: String,
    pub public_key: String,
}

pub fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".into())
}

pub fn default_config_path() -> Result<PathBuf> {
    Ok(home_dir()?.join(".config/volya-engine/logs.toml"))
}

pub fn default_out_dir() -> Result<PathBuf> {
    Ok(home_dir()?.join(".local/share/volya-engine/logs"))
}

fn normalize_endpoint(endpoint: &str) -> Result<String> {
    let trimmed = endpoint.trim().trim_end_matches('/');
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(format!(
            "endpoint must start with https:// or http://: {endpoint:?}"
        ));
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("endpoint contains whitespace or control characters".into());
    }
    Ok(trimmed.to_owned())
}

fn validate_token(token: &str) -> Result<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("admin_token must not be empty".into());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
    {
        return Err("admin_token contains disallowed characters".into());
    }
    Ok(trimmed.to_owned())
}

impl Config {
    pub fn generate(endpoint: &str) -> Result<Self> {
        let endpoint = normalize_endpoint(endpoint)?;
        let (priv_bytes, pub_bytes) = generate_keypair()?;
        let mut token_bytes = [0u8; 32];
        fill_random(&mut token_bytes)?;
        Ok(Self {
            endpoint,
            admin_token: encode_hex(&token_bytes),
            private_key: encode_hex(&priv_bytes),
            public_key: encode_hex(&pub_bytes),
        })
    }

    pub fn to_toml(&self) -> String {
        format!(
            "endpoint = \"{}\"\nadmin_token = \"{}\"\nprivate_key = \"{}\"\npublic_key = \"{}\"\n",
            self.endpoint, self.admin_token, self.private_key, self.public_key
        )
    }

    pub fn parse_toml(text: &str) -> Result<(Self, SecretKey)> {
        let mut map = BTreeMap::new();
        for (line_no, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, rhs)) = line.split_once('=') else {
                return Err(format!("line {}: expected key = \"value\"", line_no + 1));
            };
            let key = key.trim();
            let rhs = rhs.trim();
            let Some(inner) = rhs.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
                return Err(format!(
                    "line {}: value for {key:?} must be a quoted string",
                    line_no + 1
                ));
            };
            if map.insert(key.to_owned(), inner.to_owned()).is_some() {
                return Err(format!("line {}: duplicate key {key:?}", line_no + 1));
            }
        }

        for key in map.keys() {
            if !matches!(
                key.as_str(),
                "endpoint" | "admin_token" | "private_key" | "public_key"
            ) {
                return Err(format!("unknown key {key:?} in config"));
            }
        }

        let mut get = |k: &str| -> Result<String> {
            map.remove(k)
                .ok_or_else(|| format!("missing {k:?} in config"))
        };
        let endpoint = normalize_endpoint(&get("endpoint")?)?;
        let admin_token = validate_token(&get("admin_token")?)?;
        let private_key = get("private_key")?.trim().to_ascii_lowercase();
        let public_key = get("public_key")?.trim().to_ascii_lowercase();

        let secret = parse_secret_key_hex(&private_key)?;
        let (_, parsed_pub_bytes) = parse_public_key_hex(&public_key)?;
        let expected_pub_bytes = public_key_bytes(&secret);
        if parsed_pub_bytes != expected_pub_bytes {
            return Err("public_key does not match private_key".into());
        }

        Ok((
            Self {
                endpoint,
                admin_token,
                private_key,
                public_key,
            },
            secret,
        ))
    }

    pub fn load(path: &Path) -> Result<(Self, SecretKey)> {
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse_toml(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn save(&self, path: &Path, force: bool) -> Result {
        if path.exists() && !force {
            return Err(format!(
                "{} already exists (pass --force to overwrite)",
                path.display()
            ));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|e| format!("{}: {e}", parent.display()))?;

        let mut nonce = [0u8; 8];
        fill_random(&mut nonce)?;
        let tmp_name = format!(
            ".{}.tmp.{}",
            path.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default(),
            encode_hex(&nonce)
        );
        let tmp_path = parent.join(tmp_name);

        let write_result = (|| -> Result {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp_path)
                .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
            fs::set_permissions(&tmp_path, Permissions::from_mode(0o600))
                .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
            file.write_all(self.to_toml().as_bytes())
                .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
            file.sync_all()
                .map_err(|e| format!("{}: {e}", tmp_path.display()))?;
            drop(file);
            if !force && path.exists() {
                return Err(format!(
                    "{} already exists (pass --force to overwrite)",
                    path.display()
                ));
            }
            fs::rename(&tmp_path, path).map_err(|e| format!("{}: {e}", path.display()))
        })();

        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }
}
