//! Drives the browser of a computer, Brave or another Chromium, over its
//! DevTools protocol.
//!
//! - [`driver`]: opens, reads and acts on the page of each session's tab, and
//!   shows a person a tab to watch and take ([`driver::live`]).
//! - [`page`]: a page's text, as a read takes it.
//! - [`machine`]: the computer the browser runs on, which the caller gives.
//! - `fake` (feature `test-utils`): a browser and a computer for tests.

mod cdp;
pub mod driver;
#[cfg(any(test, feature = "test-utils"))]
pub mod fake;
pub mod machine;
pub mod page;
