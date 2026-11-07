//! The attested TLS endpoint's identity: an ECDSA P-256 key and a
//! self-signed certificate, made at start and kept only in memory. Clients
//! trust the certificate because the attestation document binds its hash,
//! not because a CA signed it.

use std::sync::Arc;

use anyhow::Context;
use lexe_cloud_core::measure::Sha256Digest;
use rcgen::{CertificateParams, DnType, KeyPair, PKCS_ECDSA_P256_SHA256};
use ring::digest;
use rustls::{
    ServerConfig,
    crypto::ring::default_provider,
    pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
    version::TLS13,
};

/// A fresh TLS server config, and the SHA-256 of its DER certificate.
pub fn generate() -> anyhow::Result<(Arc<ServerConfig>, Sha256Digest)> {
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "lexe-cloud-hostd");
    let cert = params.self_signed(&key)?.der().clone();
    let cert_hash = digest::digest(&digest::SHA256, &cert);
    let cert_hash =
        Sha256Digest(cert_hash.as_ref().try_into().expect("32 bytes"));
    let key =
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));

    let mut config =
        ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_protocol_versions(&[&TLS13])?
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .context("Failed to build the TLS config")?;
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok((Arc::new(config), cert_hash))
}
