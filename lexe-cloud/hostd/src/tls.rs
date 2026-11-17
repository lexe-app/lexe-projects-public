//! The attested TLS endpoint's identity: an ECDSA P-256 key and a
//! self-signed certificate, made at start and kept only in memory. Clients
//! trust the certificate because the attestation document binds its hash,
//! not because a CA signed it. The key also signs desktop sessions and
//! provision keys ([`HostKey`]), for clients that reach hostd through a
//! relay rather than over its TLS.

use std::sync::Arc;

use anyhow::Context;
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    key_service::CertKey, measure::Sha256Digest, session::HostSig,
};
use lexe_sha256::sha256;
use rcgen::{CertificateParams, DnType, KeyPair, PKCS_ECDSA_P256_SHA256};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
};
use rustls::{
    ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};

/// The certificate's key, as it signs what hostd answers clients that
/// reach it through a relay.
pub struct HostKey {
    key: EcdsaKeyPair,
    rng: SystemRandom,
}

/// A fresh TLS server config, the SHA-256 of its DER certificate, and its
/// key.
pub fn generate() -> anyhow::Result<(Arc<ServerConfig>, Sha256Digest, HostKey)>
{
    let (cert, pkcs8, signer) = self_signed()?;
    let cert_hash = Sha256Digest::new(sha256::digest(&cert).to_array());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8));

    let mut config = lexe_tls_core::server_config_builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .context("Failed to build the TLS config")?;
    config
        .alpn_protocols
        .clone_from(&lexe_tls_core::LEXE_ALPN_PROTOCOLS);
    Ok((Arc::new(config), cert_hash, signer))
}

/// A fresh self-signed certificate, DER, and its key, as PKCS#8 and as the
/// [`HostKey`] that signs with it.
pub(crate) fn self_signed()
-> anyhow::Result<(CertificateDer<'static>, Vec<u8>, HostKey)> {
    // Browsers reject Ed25519 certificates, Lexe's usual TLS key type.
    let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "lexe-cloud-hostd");
    let cert = params.self_signed(&key)?.der().clone();
    let pkcs8 = key.serialize_der();
    let signer = EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        &pkcs8,
        &SystemRandom::new(),
    )
    .map_err(|e| anyhow::anyhow!("Failed to load the TLS key: {e}"))?;
    Ok((cert, pkcs8, HostKey::new(signer)))
}

impl HostKey {
    pub fn new(key: EcdsaKeyPair) -> Self {
        Self {
            key,
            rng: SystemRandom::new(),
        }
    }

    /// The key's signature over `message`.
    pub fn sign(&self, message: &[u8]) -> HostSig {
        let sig = self
            .key
            .sign(&self.rng, message)
            .expect("ECDSA signing only fails without randomness");
        HostSig::try_from_slice(sig.as_ref())
            .expect("Fixed-length P-256 signatures are 64 bytes")
    }

    /// The public key, as clients check signatures with it.
    pub fn cert_key(&self) -> CertKey {
        CertKey::try_from_slice(self.public_key())
            .expect("A P-256 key is an uncompressed point")
    }

    /// The public key, an uncompressed SEC1 point.
    pub fn public_key(&self) -> &[u8] {
        use ring::signature::KeyPair;
        self.key.public_key().as_ref()
    }
}
