//! Verifies a host's [`AttestationDoc`] against a [`VmPolicy`]: the
//! platform evidence is genuine and fresh, the host is in a known cloud,
//! and its live measurements match a trusted release.
//!
//! [`AttestationDoc`]: lexe_cloud_core::attest::AttestationDoc
//! [`VmPolicy`]: lexe_cloud_core::release::VmPolicy
