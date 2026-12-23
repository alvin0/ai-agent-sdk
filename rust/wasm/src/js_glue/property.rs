//! Reuse property names on the dynamic JS bridge. A hit avoids decoding a key
//! from linear memory. Only primitive strings are kept, never a receiver or
//! its values.
use ai_agent_sdk_core::js_glue::{KeyMap, NameTable, name_code};
use std::cell::RefCell;
#[cfg(feature = "sdk-runtime")]
use std::rc::Rc;
use wasm_bindgen::JsValue;

thread_local! {
    static STATIC: NameTable<Option<&'static JsValue>> = NameTable::default();
    static OTHERS: RefCell<KeyMap<(usize, usize), &'static JsValue>> = RefCell::default();
    #[cfg(feature = "sdk-runtime")]
    static NAMES: RefCell<KeyMap<Box<str>, Rc<JsValue>>> = RefCell::default();
}

/// A name from the source. Its address identifies it, so a hit doesn't read
/// the text. The binary limits their number, and they live as long as it does.
pub(super) fn static_field(key: &'static str) -> &'static JsValue {
    let code = name_code(key, 0);
    if let Some(name) = code.and_then(|code| STATIC.with(|names| names.get(code)).flatten()) {
        return name;
    }
    let name = OTHERS.with_borrow_mut(|names| {
        *names
            .entry((key.as_ptr() as usize, key.len()))
            .or_insert_with(|| Box::leak(Box::new(JsValue::from_str(key))))
    });
    if let Some(code) = code {
        STATIC.with(|names| names.insert(code, Some(name)));
    }
    name
}

#[cfg(not(feature = "sdk-runtime"))]
pub(super) fn field(key: &str) -> JsValue {
    JsValue::from_str(key)
}

#[cfg(feature = "sdk-runtime")]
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
        // names have their own pool and never compete for this budget.
        if names.len() < 2048 {
            names.insert(key.into(), Rc::clone(&name));
        }
    });
    name
}
