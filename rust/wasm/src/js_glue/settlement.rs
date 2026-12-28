use super::{JsResult, JsValue, Value, Web, builtin, wasm_bindgen};

#[wasm_bindgen(module = "/src/js_glue/literals.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = observeSettlement)]
    fn observe_settlement(promise: &JsValue, continuation: PromiseContinuation) -> Result<(), JsValue>;
}

// The intrinsic then runs exactly one branch. Its promise owns the continuation
// until settlement, including when the whole pending chain becomes unreachable.
#[wasm_bindgen]
pub struct PromiseContinuation(Box<dyn FnOnce(JsResult<Web>)>);

#[wasm_bindgen]
impl PromiseContinuation {
    pub fn settle(self, rejected: bool, value: JsValue) {
        (self.0)(if rejected { Err(value) } else { Ok(value.into()) });
    }
}

pub(super) fn observe(value: Value, resume: impl FnOnce(JsResult<Web>) + 'static) -> JsResult<Web, ()> {
    let promise = builtin("Promise", "resolve", &[&value])?;
    observe_settlement(&promise, PromiseContinuation(Box::new(resume)))
}
