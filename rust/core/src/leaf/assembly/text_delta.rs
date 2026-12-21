use super::{Assembly, Partial};
use crate::js_json_utf16;
use serde_json::Value;
use std::collections::hash_map::Entry;

impl Assembly {
    /// Read text and phase only after admitting the block. The callbacks may
    /// reenter the assembler, so they run outside the state borrow.
    pub fn push_text_delta<E>(
        &self,
        index: u32,
        mut read: impl FnMut(bool) -> Result<Option<Vec<u16>>, E>,
    ) -> Result<(), E> {
        let index = u64::from(index);
        {
            let mut state = self.state.borrow_mut();
            match state.blocks.entry(index) {
                Entry::Occupied(entry) if entry.get().block.is_some() => return Ok(()),
                Entry::Occupied(_) => {}
                Entry::Vacant(entry) => {
                    entry.insert(Partial::new("text".to_owned()));
                    state.order.push(index);
                }
            }
        }
        let Some(text) = read(false)? else {
            return Ok(());
        };
        if let Some(block) = self.state.borrow_mut().blocks.get_mut(&index) {
            block.text.extend(text);
        }
        if let Some(phase) = read(true)? {
            let phase = String::from_utf16_lossy(&phase);
            let encoded = js_json_utf16::encode(&phase);
            let value = serde_json::from_str::<Value>(&encoded)
                .ok()
                .and_then(|mut encoded| encoded.get_mut("value").map(Value::take));
            if let Some(block) = self.state.borrow_mut().blocks.get_mut(&index) {
                block.phase = value.filter(|phase| !phase.is_null());
            }
        }
        Ok(())
    }
}
