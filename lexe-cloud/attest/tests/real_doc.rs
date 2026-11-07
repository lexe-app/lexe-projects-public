//! Verifies a real attestation document, taken from a host, which the
//! fixtures can't provide (its TPM quote needs the live vTPM):
//!
//! ```sh
//! lexe-cloud-attest fetch-collateral doc.json -o collateral.json
//! LEXE_CLOUD_ATTEST_DOC=$PWD/doc.json \
//!   LEXE_CLOUD_ATTEST_COLLATERAL=$PWD/collateral.json \
//!   cargo test -p lexe-cloud-attest --test real_doc -- --ignored --nocapture
//! ```
//!
//! With `LEXE_CLOUD_ATTEST_MANIFEST=<releases.json>` the measurements must
//! match a release in it, debug ones included; without it any pass.

use std::{env, fs, time::SystemTime};

use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_core::{
    attest::AttestationDoc,
    release::{ReleaseManifest, VmPolicy},
};
use serde::de::DeserializeOwned;

fn read_env_json<T: DeserializeOwned>(var: &str) -> Option<T> {
    let path = env::var_os(var)?;
    let json = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("Couldn't read {}: {e}", path.display()));
    Some(serde_json::from_str(&json).unwrap())
}

#[test]
#[ignore = "needs LEXE_CLOUD_ATTEST_DOC and LEXE_CLOUD_ATTEST_COLLATERAL"]
fn real_doc_verifies() {
    let doc = read_env_json::<AttestationDoc>("LEXE_CLOUD_ATTEST_DOC")
        .expect("LEXE_CLOUD_ATTEST_DOC is unset");
    let collateral =
        read_env_json::<QuoteCollateralV3>("LEXE_CLOUD_ATTEST_COLLATERAL")
            .expect("LEXE_CLOUD_ATTEST_COLLATERAL is unset");
    // Test hosts run debug images.
    let policy =
        match read_env_json::<ReleaseManifest>("LEXE_CLOUD_ATTEST_MANIFEST") {
            Some(manifest) => VmPolicy {
                allow_debug: true,
                ..VmPolicy::from_manifest(&manifest)
            },
            None => VmPolicy {
                allow_debug: true,
                trusted_releases: None,
            },
        };

    // A recorded document answers its own challenge.
    let verified = lexe_cloud_attest::verify(
        &doc,
        &doc.nonce,
        &doc.tls_cert,
        &policy,
        &collateral,
        SystemTime::now(),
    )
    .unwrap();
    println!("{verified:#?}");
}
