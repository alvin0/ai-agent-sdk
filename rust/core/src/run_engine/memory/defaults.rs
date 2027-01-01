use super::Config;

impl Default for Config {
    fn default() -> Self {
        use crate::memory::config::{DEFAULT_INJECTED, DEFAULT_LIMITS};
        let [(_, max_items), (_, max_item_chars), (_, max_stored_chars)] = DEFAULT_LIMITS;
        Self {
            auto_capture_objective: true,
            max_injected_chars: DEFAULT_INJECTED.into(),
            max_items: max_items.into(),
            max_item_chars: max_item_chars.into(),
            max_stored_chars: max_stored_chars.into(),
            seed: Vec::new(),
        }
    }
}
