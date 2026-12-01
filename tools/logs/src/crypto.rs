// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `VLOG\x01` sealed-envelope cryptography (ECDH P-256 + HKDF-SHA256 + AES-256-GCM),
//! byte-for-byte compatible with browser Web Crypto `crypto.subtle`.

use aes_gcm::Aes256Gcm;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use hkdf::Hkdf;
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

use volya_engine_common::Result;

pub const MAGIC: &[u8; 5] = b"VLOG\x01";
pub const PRIVKEY_LEN: usize = 32;
pub const PUBKEY_LEN: usize = 65;
pub const AAD_LEN: usize = 5 + PUBKEY_LEN;
pub const IV_LEN: usize = 12;
pub const TAG_LEN: usize = 16;
pub const MIN_ENVELOPE_LEN: usize = AAD_LEN + IV_LEN + TAG_LEN;

const HKDF_INFO: &[u8] = b"volya-engine-log-v1";

pub fn fill_random(buf: &mut [u8]) -> Result {
    getrandom::fill(buf).map_err(|e| format!("OS random generator failed: {e}"))
}

pub fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn decode_hex(hex: &str) -> Result<Vec<u8>> {
    let hex = hex.trim();
    if !hex.len().is_multiple_of(2) {
        return Err("hex string has odd length".into());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for &[hi_byte, lo_byte] in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(hi_byte)?;
        let lo = hex_nibble(lo_byte)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

pub fn decode_hex_array<const N: usize>(hex: &str, label: &str) -> Result<[u8; N]> {
    let raw = decode_hex(hex).map_err(|e| format!("{label}: {e}"))?;
    raw.try_into()
        .map_err(|v: Vec<u8>| format!("{label}: expected {N} bytes, got {}", v.len()))
}

fn hex_nibble(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(format!("invalid hex character {:?}", byte as char)),
    }
}

pub fn generate_keypair() -> Result<([u8; PRIVKEY_LEN], [u8; PUBKEY_LEN])> {
    loop {
        let mut scalar_bytes = [0u8; PRIVKEY_LEN];
        fill_random(&mut scalar_bytes)?;
        if let Ok(secret) = SecretKey::from_slice(&scalar_bytes) {
            let pub_bytes = public_key_bytes(&secret);
            return Ok((scalar_bytes, pub_bytes));
        }
    }
}

pub fn public_key_bytes(secret: &SecretKey) -> [u8; PUBKEY_LEN] {
    let encoded = secret.public_key().to_sec1_point(false);
    let slice = encoded.as_bytes();
    let mut out = [0u8; PUBKEY_LEN];
    out.copy_from_slice(slice);
    out
}

pub fn parse_secret_key_hex(hex: &str) -> Result<SecretKey> {
    let raw = decode_hex_array::<PRIVKEY_LEN>(hex, "private_key")?;
    SecretKey::from_slice(&raw).map_err(|_| "private_key: invalid P-256 scalar".into())
}

pub fn parse_public_key_sec1(bytes: &[u8]) -> Result<(PublicKey, [u8; PUBKEY_LEN])> {
    if bytes.len() != PUBKEY_LEN || bytes[0] != 0x04 {
        return Err("expected 65-byte uncompressed SEC1 P-256 public key (0x04 || X || Y)".into());
    }
    let pubkey =
        PublicKey::from_sec1_bytes(bytes).map_err(|_| "invalid P-256 curve point".to_owned())?;
    let mut raw = [0u8; PUBKEY_LEN];
    raw.copy_from_slice(bytes);
    Ok((pubkey, raw))
}

pub fn parse_public_key_hex(hex: &str) -> Result<(PublicKey, [u8; PUBKEY_LEN])> {
    let raw = decode_hex_array::<PUBKEY_LEN>(hex, "public_key")?;
    parse_public_key_sec1(&raw)
}

fn derive_aes_key(
    shared_secret_x: &[u8],
    ephemeral_pub: &[u8; PUBKEY_LEN],
    recipient_pub: &[u8; PUBKEY_LEN],
) -> Result<[u8; 32]> {
    let mut salt = [0u8; PUBKEY_LEN * 2];
    salt[..PUBKEY_LEN].copy_from_slice(ephemeral_pub);
    salt[PUBKEY_LEN..].copy_from_slice(recipient_pub);
    let hkdf = Hkdf::<Sha256>::new(Some(&salt), shared_secret_x);
    let mut okm = [0u8; 32];
    hkdf.expand(HKDF_INFO, &mut okm)
        .map_err(|_| "HKDF-SHA256 expand failed".to_owned())?;
    Ok(okm)
}

pub fn seal(recipient_pub_bytes: &[u8; PUBKEY_LEN], plaintext: &[u8]) -> Result<Vec<u8>> {
    let (recipient_pub, recipient_sec1) = parse_public_key_sec1(recipient_pub_bytes)?;
    let (ephemeral_priv_bytes, ephemeral_pub_bytes) = generate_keypair()?;
    let ephemeral_secret = SecretKey::from_slice(&ephemeral_priv_bytes)
        .map_err(|_| "invalid ephemeral scalar".to_owned())?;

    let shared = p256::ecdh::diffie_hellman(
        ephemeral_secret.to_nonzero_scalar(),
        recipient_pub.as_affine(),
    );
    let okm = derive_aes_key(
        shared.raw_secret_bytes().as_ref(),
        &ephemeral_pub_bytes,
        &recipient_sec1,
    )?;

    let mut iv = [0u8; IV_LEN];
    fill_random(&mut iv)?;

    let mut aad = [0u8; AAD_LEN];
    aad[..5].copy_from_slice(MAGIC);
    aad[5..].copy_from_slice(&ephemeral_pub_bytes);

    let cipher = Aes256Gcm::new_from_slice(&okm).map_err(|_| "invalid AES-256 key".to_owned())?;
    let ciphertext_and_tag = cipher
        .encrypt(
            (&iv).into(),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| "AES-256-GCM encryption failed".to_owned())?;

    let mut out = Vec::with_capacity(AAD_LEN + IV_LEN + ciphertext_and_tag.len());
    out.extend_from_slice(&aad);
    out.extend_from_slice(&iv);
    out.extend_from_slice(&ciphertext_and_tag);
    Ok(out)
}

pub fn open(recipient_secret: &SecretKey, envelope: &[u8]) -> Result<Vec<u8>> {
    if envelope.len() < MIN_ENVELOPE_LEN {
        return Err(format!(
            "envelope too short: {} bytes (minimum {MIN_ENVELOPE_LEN})",
            envelope.len()
        ));
    }
    if &envelope[..5] != MAGIC {
        return Err("invalid envelope magic (expected VLOG\\x01)".into());
    }
    let (ephemeral_pub, ephemeral_pub_bytes) = parse_public_key_sec1(&envelope[5..AAD_LEN])?;
    let recipient_pub_bytes = public_key_bytes(recipient_secret);

    let shared = p256::ecdh::diffie_hellman(
        recipient_secret.to_nonzero_scalar(),
        ephemeral_pub.as_affine(),
    );
    let okm = derive_aes_key(
        shared.raw_secret_bytes().as_ref(),
        &ephemeral_pub_bytes,
        &recipient_pub_bytes,
    )?;

    let aad = &envelope[..AAD_LEN];
    let iv: &[u8; IV_LEN] = envelope[AAD_LEN..AAD_LEN + IV_LEN]
        .try_into()
        .expect("IV slice length checked");
    let ciphertext_and_tag = &envelope[AAD_LEN + IV_LEN..];

    let cipher = Aes256Gcm::new_from_slice(&okm).map_err(|_| "invalid AES-256 key".to_owned())?;
    cipher
        .decrypt(
            iv.into(),
            Payload {
                msg: ciphertext_and_tag,
                aad,
            },
        )
        .map_err(|_| "envelope authentication failed".into())
}

pub fn is_zip_archive(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")
}
