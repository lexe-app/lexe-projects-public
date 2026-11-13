//! The interfaces `botd` drives an agent through: the [`harness`] that
//! runs a turn of the agent's loop, the [`tools`] it calls, the
//! [`computer`] they act on, and the model [`provider`] it calls.
//! Behind the `test-utils` feature, `test_utils` has a scripted harness,
//! an in-memory computer and a scripted endpoint for other crates' tests.

pub mod computer;
pub mod harness;
pub mod provider;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
pub mod tools;
