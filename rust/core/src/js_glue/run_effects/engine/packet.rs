//! The host supplies a presence mask once. Only an adapter with limits can need
//! a later check, once the host has opened the logger.
use super::{Js, JsResult, Run};
use crate::run_engine::host_plan::{binding::check_model, effect_entry};

impl<J: Js> Run<J> {
    pub(super) fn bind_effects(&self, mask: J::Value) -> JsResult<J> {
        let js = self.js;
        let plan = effect_entry(crate::js_glue::descriptor_graph::word(js.numeric(&mask)));
        if !plan.signal {
            return Err(js.error("Error", "Run effects require a cancellation signal"));
        }
        self.bind_methods()?;
        let issue = js.entry("run.issue", |js, [state, _, _]| Run::new(js, state).issue_capability())?;
        let checked = if plan.model.as_ref().is_some_and(|model| model.limited) {
            check(js)?
        } else {
            js.undefined()
        };
        let packet =
            serde_json::to_string(&plan.binding()).map_err(|_| js.error("Error", "Invalid run effect profile"))?;
        let choose = js.entry("run.choose", super::routing::decide)?;
        let cursor = js.entry("run.cursor", |js, _| super::cursor::open(js, true))?;
        js.array(&[
            js.string(&packet),
            issue,
            super::publication::classifier(js)?,
            checked,
            choose,
            cursor,
        ])
    }
}

fn check<J: Js>(js: J) -> JsResult<J> {
    js.function5(move |[tokens, window, image, document, _]| {
        let number = (!js.nullish(&tokens)).then(|| js.numeric(&tokens));
        let policy = |value: &J::Value| (!js.is_undefined(value)).then(|| js.text(value).unwrap_or_default());
        Ok(js.boolean(check_model(
            number,
            js.numeric(&window),
            policy(&image).as_deref(),
            policy(&document).as_deref(),
        )))
    })
}
