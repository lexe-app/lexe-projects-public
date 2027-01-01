//! The agent: the interfaces `lexebot` drives it through, the [`harness`] that
//! runs a turn of its loop and its implementation in [`agent`], the
//! [`tools`] it calls, the [`computer`] they act on, where the user's
//! attachments go on it ([`uploads`]), and the model [`provider`] it
//! calls. [`json`] words the errors of JSON that others wrote.
//! Behind the `test-utils` feature, `test_utils` has a scripted harness,
//! an in-memory computer, a tool whose results expose its chat and a
//! scripted endpoint for other crates' tests.

pub mod agent;
pub mod computer;
pub mod harness;
pub mod incognito;
pub mod json;
pub mod provider;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
pub mod tools;
pub mod uploads;
