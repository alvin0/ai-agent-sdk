use crate::{
    history::HistoryIndex,
    js_glue::{Js, JsResult},
};
use std::{cell::RefCell, rc::Rc};

const METHODS: &[&str] = &[
    "fork",
    "compactionGuard",
    "recordCompaction",
    "finishCompaction",
    "firstInvisible",
    "hasVisibleInRange",
    "removeRange",
    "removeTargets",
    "recordMessage",
    "recordMessages",
    "recordWindow",
    "free",
];

pub(super) fn fresh<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let index = RefCell::new(HistoryIndex::default());
    super::super::callback::bind_methods(
        js,
        (hooks, &js.undefined()),
        METHODS,
        move |_, _, name, [first, second]| invoke(js, &index, name, (first, second)),
    )
}

pub(super) fn create<J: Js>(js: J, index: HistoryIndex) -> JsResult<J> {
    let index = Rc::new(RefCell::new(index));
    let facade = js.object()?;
    for &method in METHODS {
        let index = index.clone();
        let function = js.function(move |[first, second, _]| invoke(js, &index, method, (first, second)))?;
        js.set(&facade, method, &function)?;
    }
    Ok(facade)
}

fn invoke<J: Js>(
    js: J,
    index: &RefCell<HistoryIndex>,
    method: &str,
    (first, second): (J::Value, J::Value),
) -> JsResult<J> {
    match method {
        "fork" => {
            let snapshot = index.borrow().clone();
            return create(js, snapshot);
        }
        "compactionGuard" | "recordCompaction" | "finishCompaction" => {
            let id = units(js, &first)?;
            let step = word(js, &second);
            return match method {
                "compactionGuard" => Ok(js.number(f64::from(index.borrow().compaction_guard(&id, step)))),
                "finishCompaction" => {
                    let mut index = index.borrow_mut();
                    let outcome = index.compaction_outcome(&id, step);
                    if outcome == 0 {
                        index.record_compaction(&id, 3);
                    }
                    Ok(js.number(f64::from(outcome)))
                }
                _ => {
                    index.borrow_mut().record_compaction(&id, step);
                    Ok(js.undefined())
                }
            };
        }
        "firstInvisible" | "removeTargets" => {
            let targets = js.call_static(&js.global_value("Uint32Array")?, "from", &[first])?;
            let length = word(js, &js.get_static(&targets, "length")?);
            let targets = (0..length)
                .map(|index| js.get(&targets, &index.to_string()).map(|value| word(js, &value)))
                .collect::<JsResult<J, Vec<_>>>()?;
            if method == "firstInvisible" {
                return Ok(js.number(index.borrow().first_invisible(&targets, js.truthy(&second))));
            }
            index.borrow_mut().remove_targets(&targets);
        }
        "hasVisibleInRange" => {
            return Ok(js.boolean(index.borrow().has_visible_in_range(word(js, &first), word(js, &second))));
        }
        "removeRange" => index.borrow_mut().remove_range(word(js, &first), word(js, &second)),
        "recordWindow" => {
            let bytes = js.copy_bytes(&first)?;
            index.borrow_mut().record_messages(&sequences(&bytes));
        }
        "recordMessages" => {
            let seqs: Vec<_> = js.elements(&first)?.iter().map(|value| word(js, value)).collect();
            index.borrow_mut().record_messages(&seqs);
        }
        "recordMessage" => index.borrow_mut().record_message(word(js, &first)),
        "free" => {
            index.replace(HistoryIndex::default());
        }
        _ => return Err(js.error("TypeError", "Unknown history admission index operation")),
    }
    Ok(js.undefined())
}

fn units<J: Js>(js: J, id: &J::Value) -> JsResult<J, Vec<u16>> {
    let length = word(js, &js.get_static(id, "length")?);
    (0..length)
        .map(|index| {
            let unit = js.call_static(id, "charCodeAt", &[js.number(f64::from(index))])?;
            u16::try_from(word(js, &unit)).map_err(|_| js.error("RangeError", "Invalid UTF-16 history key"))
        })
        .collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "JavaScript unsigned 32-bit conversion"
)]
fn word<J: Js>(js: J, number: &J::Value) -> u32 {
    js.numeric(number)
        .unwrap_or_default()
        .trunc()
        .rem_euclid(4_294_967_296.0) as u32
}

fn sequences(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_ne_bytes)
        .collect()
}
