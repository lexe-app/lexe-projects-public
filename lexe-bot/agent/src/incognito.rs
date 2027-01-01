//! Diagnostic scopes for private work on the runtime and blocking threads.

use std::future::Future;

use tracing::{
    instrument::WithSubscriber,
    subscriber::{self, NoSubscriber},
};

tokio::task_local! {
    static PRIVATE: ();
}

/// Whether the calling task or thread is doing private work. The home's
/// panic hook uses this to suppress details before unwinding.
pub fn running() -> bool {
    PRIVATE.try_with(|_| ()).is_ok()
}

/// Polls a private future with tracing suppressed.
pub async fn scope<T>(work: impl Future<Output = T>) -> T {
    PRIVATE
        .scope((), work.with_subscriber(NoSubscriber::default()))
        .await
}

/// `work` for a blocking thread, private there if the calling task is.
pub fn carry<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let private = running();
    move || match private {
        true => sync(work),
        false => work(),
    }
}

fn sync<T>(work: impl FnOnce() -> T) -> T {
    PRIVATE.sync_scope((), || {
        subscriber::with_default(NoSubscriber::default(), work)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn private_diagnostics_are_scoped_on_the_blocking_thread() {
        assert!(!running());
        scope(async {
            assert!(running());
            let private = carry(|| {
                assert!(running());
                tracing::dispatcher::get_default(|dispatch| {
                    assert!(dispatch.is::<NoSubscriber>());
                });
            });
            tokio::task::spawn_blocking(|| {
                assert!(!running());
                private();
                assert!(!running());
            })
            .await
            .unwrap();
        })
        .await;
        assert!(!running());
        carry(|| assert!(!running()))();
    }
}
