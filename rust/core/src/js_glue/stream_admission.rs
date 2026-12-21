use super::{Js, JsResult, callback};
use crate::protocol::window::WindowedAdmission;
use std::cell::RefCell;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let max_events = js.numeric(&js.get_static(args, "0")?).unwrap_or(f64::NAN);
    let max_bytes = js.numeric(&js.get_static(args, "1")?).unwrap_or(f64::NAN);
    let admission = RefCell::new(WindowedAdmission::new(max_events, max_bytes));
    let indexes = js.new_instance("Map", &[])?;
    callback::bind_callback(js, &indexes, move |[indexes, action, value]| {
        let action = js.text(&action).unwrap_or_default();
        match action.as_str() {
            "check" => {
                let bytes = js.numeric(&value).unwrap_or(f64::NAN);
                Ok(js.number(admission.borrow_mut().check(bytes)))
            }
            "isClosed" => {
                let key = js.call_static(&indexes, "get", &[value])?;
                let closed = js
                    .numeric(&key)
                    .is_some_and(|key| admission.borrow_mut().is_closed(key));
                Ok(js.boolean(closed))
            }
            "close" => {
                let key = index(js, &indexes, value)?;
                admission.borrow_mut().close(key);
                Ok(js.undefined())
            }
            "finish" => {
                admission.borrow_mut().finish();
                Ok(js.undefined())
            }
            // The bound adapter releases its Rust-owned admission window with the handle.
            "dispose" => Ok(js.undefined()),
            _ => Err(js.error("TypeError", "Unknown stream admission operation")),
        }
    })
}

fn index<J: Js>(js: J, indexes: &J::Value, value: J::Value) -> JsResult<J, f64> {
    let current = js.call_static(indexes, "get", std::slice::from_ref(&value))?;
    if let Some(key) = js.numeric(&current) {
        return Ok(key);
    }
    let size = js.get_static(indexes, "size")?;
    js.call_static(indexes, "set", &[value, size.clone()])?;
    Ok(js.numeric(&size).unwrap_or_default())
}
