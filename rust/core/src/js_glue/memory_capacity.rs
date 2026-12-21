use super::{Js, JsResult, Type};
use crate::memory::{MemoryCapacity, MemoryId};
use std::cell::RefCell;

#[derive(Clone, Copy)]
pub(super) enum Operation {
    NextId,
    Check,
    Commit,
    Restore,
    Forget,
}

pub(super) fn create<J: Js>(js: J, limits: &J::Value) -> JsResult<J, MemoryCapacity> {
    let number = |key| {
        js.get_static(limits, key)
            .map(|value| js.numeric(&value).unwrap_or(f64::NAN))
    };
    MemoryCapacity::new(number("maxItems")?, number("maxItemChars")?, number("maxStoredChars")?)
        .map_err(|error| js.error("Error", &error.to_string()))
}

pub(super) fn apply<J: Js>(
    js: J,
    state: &RefCell<MemoryCapacity>,
    operation: Operation,
    args: &[J::Value],
) -> JsResult<J> {
    let [first, second, third] =
        std::array::from_fn(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()));
    let number = |value| js.numeric(value).unwrap_or(f64::NAN);
    let error = |error: crate::memory::InvalidMemoryCapacity| js.error("Error", &error.to_string());
    match operation {
        Operation::NextId => Ok(js.number(state.borrow().next_id())),
        Operation::Check => Ok(js.number(
            state
                .borrow()
                .check(number(&first), number(&second), false)
                .unwrap_or_else(crate::memory::MemoryCapacityError::code),
        )),
        Operation::Commit => {
            let id = js.text(&third).unwrap_or_default();
            let id = if js.type_of(&third) == Type::String {
                MemoryId::Explicit(&id)
            } else {
                MemoryId::Generated(number(&third))
            };
            state
                .borrow_mut()
                .commit(js.truthy(&first), number(&second), id)
                .map_err(error)?;
            Ok(js.undefined())
        }
        Operation::Restore => {
            let id = js.text(&third).unwrap_or_default();
            let next = state
                .borrow_mut()
                .restore(number(&first), number(&second), &id)
                .unwrap_or_else(crate::memory::MemoryCapacityError::code);
            Ok(js.number(next))
        }
        Operation::Forget => {
            state.borrow_mut().forget(number(&first)).map_err(error)?;
            Ok(js.undefined())
        }
    }
}
