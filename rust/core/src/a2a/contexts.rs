//! Per-link context reservations. Keys and ids are JSON strings so that
//! individual UTF-16 surrogates can round trip across the adapter.
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Contexts {
    active: HashMap<String, (String, f64)>,
    pending: HashSet<String>,
}

impl Contexts {
    pub(crate) fn reserve(&mut self, key: &str, time: f64, limits: (f64, f64)) -> Result<Option<String>, ()> {
        let (ttl, capacity) = limits;
        self.active.retain(|_, (_, touched)| time - *touched < ttl);
        if let Some((id, touched)) = self.active.get_mut(key) {
            *touched = time;
            return Ok(Some(id.clone()));
        }
        let count = self.active.len().saturating_add(self.pending.len());
        if !self.pending.contains(key) && u32::try_from(count).map_or(f64::INFINITY, f64::from) >= capacity {
            return Err(());
        }
        self.pending.insert(key.to_owned());
        Ok(None)
    }

    pub(crate) fn release(&mut self, key: &str) {
        self.pending.remove(key);
    }

    pub(crate) fn record(&mut self, key: String, id: String, time: f64) {
        self.active.insert(key, (id, time));
    }
}

#[cfg(test)]
mod tests {
    use super::Contexts;
    #[test]
    fn pending_and_active_share_capacity_until_release_or_expiry() {
        let mut contexts = Contexts::default();
        let limits = (10.0, 1.0);
        assert_eq!(contexts.reserve("a", 0.0, limits), Ok(None));
        assert_eq!(contexts.reserve("b", 1.0, limits), Err(()));
        contexts.record("a".into(), "id".into(), 1.0);
        contexts.release("a");
        assert_eq!(contexts.reserve("a", 10.0, limits), Ok(Some("id".into())));
        assert_eq!(contexts.reserve("b", 19.0, limits), Err(()));
        assert_eq!(contexts.reserve("b", 20.0, limits), Ok(None));
        contexts.release("b");
        assert_eq!(contexts.reserve("c", 21.0, limits), Ok(None));
    }
}
