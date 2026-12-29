//! Keep each attempt in a single closure. The host owns fetch, promises and byte buffers.

use super::{Js, JsResult, errors, open};
use crate::provider_http::call::{Completion, Exchange, GenerationPlan};
use std::cell::RefCell;

pub(super) fn bind<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let facts = js.text(&input).unwrap_or_default();
    let plan = GenerationPlan::capture(&facts).map_err(|error| js.error("Error", &error.to_string()))?;
    let reusable = js.boolean(plan.reusable());
    let selected = js.parse(js.string(&serde_json::json!(open::host::SELECTED).to_string()))?;
    let start = js.function(move |_| attempt(js, plan.start(open::operation::sync(js, Default::default()))))?;
    js.record_static(&[("reusable", reusable), ("selected", selected), ("start", start)])
}

fn attempt<J: Js>(js: J, exchange: Exchange) -> JsResult<J> {
    let exchange = RefCell::new(exchange);
    js.function(move |[receipt, data, _]| {
        let input = js.text(&receipt).unwrap_or_default();
        let receipt = crate::js_json_utf16::from_host::<Completion>(&input)
            .map_err(|error| js.error("Error", &error.to_string()))?;
        let length = matches!(receipt, Completion::Body { .. })
            .then(|| js.utf8_bytes(&data))
            .flatten();
        let bytes = matches!(receipt, Completion::Read { .. })
            .then(|| js.copy_effect_bytes(&data))
            .transpose()?;
        let mut exchange = exchange
            .try_borrow_mut()
            .map_err(|_| js.error("Error", "Concurrent HTTP completion"))?;
        let result = exchange
            .advance(receipt, length, bytes)
            .map_err(|error| js.error("Error", &error.to_string()))?;
        Ok(js.string(&result))
    })
}

pub(super) fn response<J: Js>(js: J, [response, url, signal]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    use crate::js_glue::host_effects;
    if js.truthy(&js.get_static(&signal, "aborted")?) || host_effects::redirect(js, &response, &url)? {
        return host_effects::rejected_response(js, &response, &js.get_static(hooks, "RedirectError")?, &signal);
    }
    Ok(js.undefined())
}

pub(super) fn error<J: Js>(js: J, hooks: &J::Value, [input, resolved, _]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&resolved) {
        return errors::failure(js, hooks, input);
    }
    errors::resolved_fault(js, hooks, &input, js.get_static(&resolved, "cause")?)
}
