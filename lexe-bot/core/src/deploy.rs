//! The origins of lexe.bot's deployments, and of the lexe.cloud each uses.
//!
//! Installed software pins them: an app connects to the origins it was built
//! with, and writes its backend's into each cloud home's config. So once an
//! app ships with prod's, changing one would break every copy installed.

/// A deployment's origins, without a trailing slash.
#[derive(Copy, Clone, Debug)]
pub struct Origins {
    /// lexe.bot's backend, which serves the web client too.
    pub backend: &'static str,
    /// lexe.cloud's, which hosts the deployment's cloud homes.
    pub cloud: &'static str,
}

impl Origins {
    pub const STAGING: Self = Self {
        backend: "https://staging.lexe.bot",
        cloud: "https://staging.lexe.cloud",
    };
    /// `lexe.bot` and `lexe.cloud` themselves serve landing pages, so each
    /// backend has a name of its own.
    pub const PROD: Self = Self {
        backend: "https://app.lexe.bot",
        cloud: "https://app.lexe.cloud",
    };
}
