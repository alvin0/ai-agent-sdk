use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex, Weak},
};
use tokio::sync::Mutex as Queue;

type Tails = HashMap<String, Weak<Queue<()>>>;

pub(super) fn queue(identity: &str) -> Arc<Queue<()>> {
    static TAILS: LazyLock<Mutex<Tails>> = LazyLock::new(Mutex::default);
    let mut tails = TAILS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    tails.retain(|_, tail| tail.strong_count() > 0);
    if let Some(existing) = tails.get(identity).and_then(Weak::upgrade) {
        return existing;
    }
    let next = Arc::new(Queue::new(()));
    tails.insert(identity.to_owned(), Arc::downgrade(&next));
    next
}
