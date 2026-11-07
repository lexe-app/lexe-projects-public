//! TLS to a host. hostd's certificate is self-signed and made at start, so
//! no CA vouches for it; the host's attestation document binds its SHA-256
//! instead.
//!
//! - [`RecordingVerifier`] accepts any certificate and records it, for fetching
//!   the document.
//! - [`PinnedVerifier`] accepts only the certificate a verified document binds.
//!
//! Both check the handshake signature, so the host holds the certificate's
//! key.

use std::sync::{Arc, Mutex};

use lexe_byte_array::ByteArray;
use lexe_cloud_core::measure::Sha256Digest;
use lexe_sha256::sha256;
use rustls::{
    ClientConfig, DigitallySignedStruct, SignatureScheme,
    client::danger::{
        HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
    },
    crypto::WebPkiSupportedAlgorithms,
    pki_types::{CertificateDer, ServerName, UnixTime},
};

/// hostd's certificates are ECDSA P-256 (`hostd/src/tls.rs`).
static SIGNATURE_ALGORITHMS: WebPkiSupportedAlgorithms =
    WebPkiSupportedAlgorithms {
        all: &[webpki::ring::ECDSA_P256_SHA256],
        mapping: &[(
            SignatureScheme::ECDSA_NISTP256_SHA256,
            &[webpki::ring::ECDSA_P256_SHA256],
        )],
    };

/// Accepts the certificate the host presents and records it. A second,
/// different certificate is refused, so that what it records is the
/// certificate of every connection it verified.
#[derive(Debug, Default)]
pub struct RecordingVerifier {
    presented: Mutex<Option<CertificateDer<'static>>>,
}

/// Accepts only the certificate whose SHA-256 is `pinned`.
#[derive(Debug)]
pub struct PinnedVerifier {
    pinned: Sha256Digest,
}

/// A client config with Lexe's TLS presets and `verifier`.
pub fn client_config(verifier: Arc<dyn ServerCertVerifier>) -> ClientConfig {
    let mut config = lexe_tls_core::client_config_builder()
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    config
        .alpn_protocols
        .clone_from(&lexe_tls_core::LEXE_ALPN_PROTOCOLS);
    config
}

/// The certificate hash an attestation document binds: SHA-256 of the DER.
pub fn cert_hash(cert: &CertificateDer<'_>) -> Sha256Digest {
    Sha256Digest::new(sha256::digest(cert).to_array())
}

impl RecordingVerifier {
    /// The DER certificate the host presented, if any.
    pub fn presented(&self) -> Option<CertificateDer<'static>> {
        self.presented.lock().unwrap().clone()
    }
}

impl PinnedVerifier {
    pub fn new(pinned: Sha256Digest) -> Self {
        Self { pinned }
    }
}

impl ServerCertVerifier for RecordingVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let mut presented = self.presented.lock().unwrap();
        match &*presented {
            Some(recorded) if recorded != end_entity =>
                Err(rustls::Error::General(
                    "The host presented a second certificate".to_owned(),
                )),
            _ => {
                *presented = Some(end_entity.clone().into_owned());
                Ok(ServerCertVerified::assertion())
            }
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        tls12_unsupported()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        SIGNATURE_ALGORITHMS.supported_schemes()
    }
}

impl ServerCertVerifier for PinnedVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if cert_hash(end_entity) != self.pinned {
            return Err(rustls::Error::General(
                "The host's certificate is not the attested one".to_owned(),
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        tls12_unsupported()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        SIGNATURE_ALGORITHMS.supported_schemes()
    }
}

fn verify_tls13_signature(
    message: &[u8],
    cert: &CertificateDer<'_>,
    dss: &DigitallySignedStruct,
) -> Result<HandshakeSignatureValid, rustls::Error> {
    rustls::crypto::verify_tls13_signature(
        message,
        cert,
        dss,
        &SIGNATURE_ALGORITHMS,
    )
}

fn tls12_unsupported() -> Result<HandshakeSignatureValid, rustls::Error> {
    // Lexe's TLS presets allow TLSv1.3 only.
    let error = rustls::PeerIncompatible::ServerDoesNotSupportTls12Or13;
    Err(rustls::Error::PeerIncompatible(error))
}

#[cfg(test)]
mod test {
    use super::*;

    fn cert(name: &str) -> CertificateDer<'static> {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .unwrap();
        let params = rcgen::CertificateParams::new([name.to_owned()]).unwrap();
        params.self_signed(&key).unwrap().der().clone()
    }

    fn verify(
        verifier: &impl ServerCertVerifier,
        cert: &CertificateDer<'_>,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let name = ServerName::try_from("host.invalid").unwrap();
        verifier.verify_server_cert(cert, &[], &name, &[], UnixTime::now())
    }

    #[test]
    fn recorder_records_one_certificate() {
        let (a, b) = (cert("a"), cert("b"));
        let recorder = RecordingVerifier::default();
        assert_eq!(recorder.presented(), None);
        verify(&recorder, &a).unwrap();
        verify(&recorder, &a).unwrap();
        assert_eq!(recorder.presented(), Some(a.clone()));
        verify(&recorder, &b).unwrap_err();
        assert_eq!(recorder.presented(), Some(a));
    }

    #[test]
    fn pin_accepts_only_its_certificate() {
        let (a, b) = (cert("a"), cert("b"));
        let pinned = PinnedVerifier::new(cert_hash(&a));
        verify(&pinned, &a).unwrap();
        verify(&pinned, &b).unwrap_err();
    }
}
