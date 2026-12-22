//! The names of the agent's built-in skills. `lexebot` serves each skill's
//! text, and the clients show a skill's name in the title of a call that
//! reads it.

/// Every built-in skill's name, in the order the prompt lists them.
pub const NAMES: [&str; 4] = ["shopping", "booking", "travel", "documents"];
