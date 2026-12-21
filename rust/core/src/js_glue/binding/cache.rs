//! Shared entry cache and JavaScript value types used by the binding trait.

use super::{Entry, Js, JsResult};

pub struct EntryCache<V>(std::cell::RefCell<std::collections::HashMap<(&'static str, usize), V>>);

impl<V> Default for EntryCache<V> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<V: Clone + 'static> EntryCache<V> {
    pub fn get<J: Js<Value = V>>(&self, js: J, name: &'static str, entry: Entry<J>) -> JsResult<J> {
        let key = (name, entry as usize);
        if let Some(value) = self.0.borrow().get(&key) {
            return Ok(value.clone());
        }
        let function = js.function(move |args| entry(js, args))?;
        self.0.borrow_mut().insert(key, function.clone());
        Ok(function)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Undefined,
    Null,
    Boolean,
    Number,
    String,
    Object,
    Function,
    Other,
}
