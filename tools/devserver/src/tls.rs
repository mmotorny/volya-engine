// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! HTTPS for a tethered iPhone (docs/architecture/web-platform.md, Tethered
//! iPhone): Safari makes a page secure and cross-origin isolated only over
//! HTTPS away from `localhost`, and a driven session accepts a self-signed
//! certificate (`acceptInsecureCerts`). The certificate and its key are made
//! at every start and live only in memory: nothing to store, commit or
//! install on the phone.

use std::sync::Arc;

use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// A server configuration with a new self-signed certificate, and that
/// certificate (for clients that trust it rather than accept any). The
/// certificate names `localhost`; a driven session accepts it at any
/// address.
pub fn self_signed() -> Result<(Arc<ServerConfig>, CertificateDer<'static>), String> {
    let names = ["localhost", "127.0.0.1", "::1"].map(String::from).to_vec();
    let certified = rcgen::generate_simple_self_signed(names)
        .map_err(|e| format!("self-signed certificate: {e}"))?;
    let certificate = certified.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("TLS versions: {e}"))?
            .with_no_client_auth()
            .with_single_cert(vec![certificate.clone()], key)
            .map_err(|e| format!("TLS certificate: {e}"))?;
    Ok((Arc::new(config), certificate))
}
