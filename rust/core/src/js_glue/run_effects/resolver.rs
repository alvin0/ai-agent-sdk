//! Invoke once with the original receiver. A failed callback is recoverable,
//! but an exception while committing its accepted result must escape.
use super::{
    Js, JsResult, Type,
    receipts::{self, Section},
};
use crate::js_glue::callback::bind_callback;

/// An engine passes a list with its effect. The slots after the capability are the id of
/// the effect, the host that reports errors, the logger, the time limit of a hook with the
/// function that applies it, and the function that reads the message of an error.
fn commit<J: Js>(js: J, args: J::Value, outcome: Result<J::Value, J::Value>) -> JsResult<J> {
    let request = js.get_static(&args, "1")?;
    let id = js.get_static(&args, "7")?;
    if js.is_undefined(&id) {
        return answer(js, None, &request, outcome);
    }
    let [section, host, logger, message_of] = js.read_slots(&args, ["5", "8", "9", "12"])?;
    let report = Report {
        section,
        host,
        logger,
        message_of,
    };
    let reply = answer(js, Some(&report), &request, outcome)?;
    js.record_static(&[("kind", js.string("contextResolved")), ("id", id), ("reply", reply)])
}

/// How a run hears about a section that failed.
pub(super) struct Report<V> {
    pub(super) section: V,
    pub(super) host: V,
    pub(super) logger: V,
    pub(super) message_of: V,
}

pub(super) fn answer<J: Js>(
    js: J,
    report: Option<&Report<J::Value>>,
    request: &J::Value,
    outcome: Result<J::Value, J::Value>,
) -> JsResult<J> {
    let cause = match outcome {
        Ok(state) => {
            let section = receipts::assess_section(js, request, &state)?;
            if let Some(report) = report {
                report.assessed(js, request, &section)?;
            }
            return receipts::section_reply(js, section);
        }
        Err(cause) => cause,
    };
    let reply = receipts::section_reply(js, Section::Unchanged)?;
    if let Some(report) = report {
        let failure = crate::js_glue::tool_flow::diagnostic(js, &cause, &report.host)?;
        js.set_static(&reply, "failure", &failure)?;
        let message = js.invoke(&report.message_of, &js.undefined(), &[cause])?;
        report.warn(js, "context section resolve failed", &[("error", message)])?;
    }
    Ok(reply)
}

impl<V> Report<V> {
    fn assessed<J: Js<Value = V>>(&self, js: J, request: &V, section: &Section<V>) -> JsResult<J, ()> {
        match section {
            Section::Invalid => self.warn(js, "context section returned an invalid state", &[]),
            Section::TooLarge(bytes) => {
                let limit = js.get_static(request, "maxTextBytes")?;
                let sizes = [("bytes", js.number(*bytes)), ("maxTextBytes", limit)];
                self.warn(js, "context section exceeded its byte ceiling", &sizes)
            }
            Section::Retract | Section::Unchanged | Section::Set(_) => Ok(()),
        }
    }

    fn warn<J: Js<Value = V>>(&self, js: J, text: &str, detail: &[(&'static str, V)]) -> JsResult<J, ()> {
        if js.nullish(&self.logger) {
            return Ok(());
        }
        let record = js.record_static(&[("section", js.get_static(&self.section, "id")?)])?;
        js.extend(&record, detail)?;
        js.call_static(&self.logger, "warn", &[js.string(text), record])
            .map(drop)
    }
}

pub(super) fn resolve<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let section = at("5")?;
    if js.is_undefined(&section) {
        return Err(js.error("Error", "Missing context section capability"));
    }
    let input = receipts::section_context(js, args)?;
    let timing = at("10")?;
    if !js.is_undefined(&timing) {
        let data = js.array(&[section, at("6")?, input])?;
        let start = bind_callback(js, &data, move |[data, _, _]| {
            let [section, ports, input] = js.read_slots(&data, ["0", "1", "2"])?;
            super::live::invoke(js, (&ports, &section), "resolve", &[input])
        })?;
        let pending = js.invoke(&at("11")?, &js.undefined(), &[at("3")?, timing, start])?;
        return settle(js, args, &pending);
    }
    let invoked = (|| {
        let value = super::live::invoke(js, (&at("6")?, &section), "resolve", &[input])?;
        let pending = js.type_of(&js.opt_get_static(&value, "then")?) == Type::Function;
        Ok((value, pending))
    })();
    match invoked {
        Err(error) => commit(js, args.clone(), Err(js.caught(error)?)),
        Ok((value, false)) => commit(js, args.clone(), Ok(value)),
        Ok((value, true)) => {
            let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[value])?;
            settle(js, args, &pending)
        }
    }
}

fn settle<J: Js>(js: J, args: &J::Value, pending: &J::Value) -> JsResult<J> {
    let accept = bind_callback(js, args, move |[args, value, _]| commit(js, args, Ok(value)))?;
    let reject = bind_callback(js, args, move |[args, cause, _]| commit(js, args, Err(cause)))?;
    js.call_static(pending, "then", &[accept, reject])
}
