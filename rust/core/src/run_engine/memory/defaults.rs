use super::Config;

impl Default for Config {
    fn default() -> Self {
        use crate::memory::config::{DEFAULT_INJECTED, DEFAULT_LIMITS};
        let [(_, max_items), (_, max_item_chars), (_, max_stored_chars)] = DEFAULT_LIMITS;
        Self {
            auto_capture_objective: true,
            max_injected_chars: DEFAULT_INJECTED,
            max_items,
            max_item_chars,
            max_stored_chars,
            seed: Vec::new(),
        }
    }
}
