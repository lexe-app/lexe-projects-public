//! The browser: Brave, or another Chromium, on a cloud home's display, which
//! the agent drives over its DevTools protocol ([`cdp`]).

mod cdp;
mod driver;
#[cfg(test)]
mod fake;
mod page;
