//! Reuse short property names on the dynamic JS bridge. A hit avoids
//! decoding a key from linear memory for each Reflect.set or property read.
//! Only primitive strings are retained, never a receiver or its values.
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::JsValue;

thread_local! {
    static NAMES: RefCell<HashMap<Box<str>, Rc<JsValue>>> = RefCell::new(HashMap::new());
}

pub(super) fn field(key: &str) -> Rc<JsValue> {
    if key.len() > 48 {
        return Rc::new(JsValue::from_str(key));
    }
    if let Some(name) = NAMES.with_borrow(|names| names.get(key).cloned()) {
        return name;
    }
    let name = Rc::new(JsValue::from_str(key));
    NAMES.with_borrow_mut(|names| {
        // Keep warmed keys stable even under arbitrary user-key churn. Static
        // slots have their own intern pool and never compete for this budget.
        if names.len() < 2048 {
            names.insert(key.into(), Rc::clone(&name));
        }
    });
    name
}
