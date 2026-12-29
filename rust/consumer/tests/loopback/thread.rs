//! Scope an exit check to the thread running a particular SDK callback.
use std::sync::{Arc, Weak};
use tokio::time::{Duration, sleep, timeout};

thread_local! {
    // The marker survives the callback and any work drained during shutdown.
    static MARKERS: std::cell::RefCell<Vec<Arc<()>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Record the SDK thread on first use. An unused callback must also be released.
pub fn marker() -> (impl Fn() + Send + Sync + 'static, Weak<()>) {
    let guard = Arc::new(());
    let alive = Arc::downgrade(&guard);
    let register = move || {
        MARKERS.with_borrow_mut(|markers| {
            if !markers.iter().any(|item| Arc::ptr_eq(item, &guard)) {
                markers.push(guard.clone());
            }
        })
    };
    (register, alive)
}

/// The current test thread is independent of the model and observer threads.
pub async fn stopped(alive: Weak<()>) -> Result<(), tokio::time::error::Elapsed> {
    timeout(Duration::from_secs(5), async {
        while alive.upgrade().is_some() {
            sleep(Duration::from_millis(5)).await;
        }
    })
    .await
}
