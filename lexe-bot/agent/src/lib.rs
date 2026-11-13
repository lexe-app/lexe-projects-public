//! The interfaces `botd` drives an agent through: the [`harness`] that
//! runs a turn of the agent's loop, and the [`computer`] its tools act on.
//! Behind the `test-utils` feature, `test_utils` has a scripted harness
//! and an in-memory computer for other crates' tests.

pub mod computer;
pub mod harness;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
