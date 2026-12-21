//! Invoke once with the original receiver. A failed callback is recoverable,
//! but an exception while committing its accepted result must escape.
use super::{Js, JsResult, Type, receipts};
use crate::js_glue::callback::bind_callback;

fn commit<J: Js>(js: J, args: J::Value, value: J::Value, failed: bool) -> JsResult<J> {
    let request = js.get_static(&args, "1")?;
    let reply = receipts::section(js, &js.array(&[js.undefined(), request, value, js.boolean(failed)])?)?;
    let id = js.get_static(&args, "7")?;
    if js.is_undefined(&id) {
        return Ok(reply);
    }
    js.record_static(&[("kind", js.string("contextResolved")), ("id", id), ("reply", reply)])
}

pub(super) fn resolve<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let section = at("5")?;
    if js.is_undefined(&section) {
        return Err(js.error("Error", "Missing context section capability"));
    }
    let input = receipts::section_context(js, args)?;
    let invoked = (|| {
        let value = super::live::invoke(js, (&at("6")?, &section), "resolve", &[input])?;
        let pending = js.type_of(&js.opt_get_static(&value, "then")?) == Type::Function;
        Ok((value, pending))
    })();
    match invoked {
        Err(error) => {
            js.caught(error)?;
            commit(js, args.clone(), js.undefined(), true)
        }
        Ok((value, false)) => commit(js, args.clone(), value, false),
        Ok((value, true)) => {
            let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[value])?;
            let accept = bind_callback(js, args, move |[args, value, _]| commit(js, args, value, false))?;
            let reject = bind_callback(js, args, move |[args, _, _]| commit(js, args, js.undefined(), true))?;
            js.call_static(&pending, "then", &[accept, reject])
        }
    }
}
