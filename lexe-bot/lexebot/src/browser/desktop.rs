//! A person's control of a cloud home's desktop, which a device's view takes
//! and gives back. While any device holds it, the agent's browser calls
//! wait, as calls on a tab whose control a device holds do
//! ([`view`](super::view)). A device holds it from its take until it gives
//! it back or goes, or until [`Controls::LAPSE`] passes with no take again,
//! which its view repeats while the person's input goes on.
//!
//! A call waits before it reaches the driver, so a take doesn't hold back
//! one already past its wait, such as one that waits for another call to
//! end.

use std::{
    collections::HashMap,
    mem,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard},
};

use lexe_bot_core::browser::WAITING;
use tokio::{
    sync::Notify,
    time::{self, Instant},
};

use super::view::Controls;
use crate::hub::ClientId;

#[cfg(test)]
mod test;

/// The devices that hold control of the desktop.
#[derive(Clone, Default)]
pub(super) struct DesktopControl(Arc<Holds>);

#[derive(Default)]
struct Holds {
    /// When each device that holds control last took it.
    taken: Mutex<HashMap<ClientId, Instant>>,
    /// Wakes the calls that wait, as a device takes control or gives it
    /// back.
    changed: Notify,
}

impl DesktopControl {
    /// Has `client` take control, or take it again, or give it back, as
    /// `take` says.
    pub(super) fn take(&self, client: ClientId, take: bool) {
        let mut taken = self.lock();
        match take {
            true => taken.insert(client, Instant::now()),
            false => taken.remove(&client),
        };
        drop(taken);
        self.0.changed.notify_waiters();
    }

    /// Waits while a device holds control, telling `say` so once, with the
    /// line of a call on a held tab.
    pub(super) async fn until_free(&self, say: &mut (dyn FnMut(&str) + Send)) {
        let mut said = false;
        loop {
            // Listens before it looks, so a change in between wakes it.
            let mut changed = pin!(self.0.changed.notified());
            changed.as_mut().enable();
            let Some(lapses_at) = self.lapses_at() else {
                return;
            };
            if !mem::replace(&mut said, true) {
                say(&format!("{WAITING}\n"));
            }
            tokio::select! {
                () = changed => (),
                () = time::sleep_until(lapses_at) => (),
            }
        }
    }

    /// Whether a panic poisoned it.
    pub(super) fn is_poisoned(&self) -> bool {
        self.0.taken.is_poisoned()
    }

    /// Forgets the holds that lapsed, and answers when the last of the rest
    /// lapses, if any is left.
    fn lapses_at(&self) -> Option<Instant> {
        let now = Instant::now();
        let mut taken = self.lock();
        taken.retain(|_, at| *at + Controls::LAPSE > now);
        taken.values().max().map(|at| *at + Controls::LAPSE)
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<ClientId, Instant>> {
        self.0.taken.lock().unwrap()
    }
}
