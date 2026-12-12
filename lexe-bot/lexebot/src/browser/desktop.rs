//! A person's control of a cloud home's desktop, which a device's view takes
//! and gives back. A device holds it from its take until it gives it back or
//! goes, or until [`Controls::LAPSE`] passes with no take again, which its
//! view repeats while the person's input goes on. While any device holds
//! it, the driver holds the screen ([`Driver::hold_screen`]): the agent's
//! browser calls wait, and after the hold every tab's references are stale.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use lexe_cloud_browser::driver::Driver;
use tokio::time::Instant;

use super::view::Controls;
use crate::hub::ClientId;

#[cfg(test)]
mod test;

/// When each device that holds control of the desktop last took it.
#[derive(Clone, Default)]
pub(super) struct DesktopControl(Arc<Mutex<HashMap<ClientId, Instant>>>);

impl DesktopControl {
    /// Has `client` take control, or take it again, or give it back, as
    /// `take` says, and tells `driver` until when the screen is held.
    pub(super) fn take(&self, driver: &Driver, client: ClientId, take: bool) {
        let now = Instant::now();
        let mut taken = self.0.lock().unwrap();
        match take {
            true => taken.insert(client, now),
            false => taken.remove(&client),
        };
        taken.retain(|_, at| *at + Controls::LAPSE > now);

        // Told under the lock, so that two changes reach the driver in the
        // order they were made.
        let until = taken.values().max().map(|at| *at + Controls::LAPSE);
        driver.hold_screen(until);
    }

    /// Whether a panic poisoned it.
    pub(super) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }
}
