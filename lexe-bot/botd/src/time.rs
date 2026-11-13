//! The wall clock, as the log and the API count it.

use std::time::{SystemTime, UNIX_EPOCH};

/// Unix milliseconds, as records count time.
pub fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

/// Unix seconds, as the API counts time.
pub fn now_secs() -> u64 {
    now_ms() / 1000
}
