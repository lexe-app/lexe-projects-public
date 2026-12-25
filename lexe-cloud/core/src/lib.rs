//! Types shared by every part of lexe.cloud: the daemon in the host image,
//! the verifier in clients, and the control plane. No I/O; serialization and
//! key derivation only.
//!
//! - [`api`]: the control plane's HTTP API models.
//! - [`ids`]: identifiers for hosts, instances, containers and data disks.
//! - [`measure`]: what a platform measures and the digests involved.
//! - [`release`]: the release manifest and the policy for trusting a host.
//! - [`log`]: the release log a client trusts releases from, and its proofs.
//! - [`kms_log`]: the KMS log, of each KMS host and handoff, with the reports
//!   that prove them.
//! - [`attest`]: the attestation document a host serves and its freshness
//!   binding.
//! - [`keys`]: the root secret `R` and the keys derived from it.
//! - [`kms`]: how a user's host secret reaches a host while nobody is present,
//!   through the KMS on the fleet's KMS host.
//! - [`hostd_api`]: the requests and responses of a host's API.
//! - [`role`]: what a host is for, a KMS host or a container host.
//! - [`session`]: the end-to-end encrypted desktop session a web client opens
//!   through the control plane's relay.
//! - [`provision`]: how a web client gives a host its host secret through the
//!   control plane's relay, sealed to a key the host signed.

pub mod admission;
pub mod api;
pub mod attest;
pub mod hostd_api;
pub mod ids;
pub mod keys;
pub mod kms;
pub mod kms_log;
pub mod log;
pub mod measure;
pub mod provision;
pub mod release;
pub mod role;
pub mod session;
