use super::{Js, JsResult, Pipeline, arguments::argument_value, overlay, race::race};
use crate::js_glue::promise::adopt;
use crate::tool::definition::positive_safe_integer;

pub(super) enum Parsed<V> {
    Value(V),
    Malformed(V),
}

pub(in crate::js_glue::agent) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let pipeline = Pipeline { js, hooks };
    let first = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("failure") => pipeline.build_failure(first, js.get(args, "2")?, &js.get(args, "3")?),
        Some("parse") => match pipeline.parse(first)? {
            Parsed::Value(value) => js.record(&[("ok", js.boolean(true)), ("value", value)]),
            Parsed::Malformed(message) => js.record(&[("ok", js.boolean(false)), ("message", message)]),
        },
        Some("message") => message(js, &first),
        Some("integer") => integer(js, first, js.get(args, "2")?),
        Some("race") => race(js, first, js.get(args, "2")?, false),
        Some("raceAsync") => race_async(js, first, js.get(args, "2")?, false),
        _ => Err(js.error("TypeError", "Unknown tool pipeline helper")),
    }
}

impl<J: Js> Pipeline<J> {
    pub(super) fn build_failure(&self, message: J::Value, code: J::Value, extra: &J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[("message", message), ("code", code)])?;
        let base = self.hook("toolPolicy", &[js.string("failure"), input])?;
        let result = overlay(js, base, &[])?;
        self.copy_if_defined(&result, extra, "meta")?;
        self.copy_if_defined(&result, extra, "additionalContext")?;
        Ok(result)
    }

    pub(super) fn parse(&self, raw: J::Value) -> JsResult<J, Parsed<J::Value>> {
        // A successful host decode is already the exact value the user parser
        // needs. Only non-JSON whitespace, empty/malformed input or modified
        // host intrinsics require the Rust UTF-16 token plan.
        let value = self.hook("materializeToolArgument", std::slice::from_ref(&raw))?;
        if self.js.is_undefined(&value) {
            self.parse_token_plan(raw)
        } else {
            Ok(Parsed::Value(value))
        }
    }

    fn parse_token_plan(&self, raw: J::Value) -> JsResult<J, Parsed<J::Value>> {
        let js = self.js;
        let runtime = self.hook("requireToolRuntime", &[])?;
        let units = self.hook("utf16Units", std::slice::from_ref(&raw))?;
        let plan = js.call(&runtime, "toolArgumentPlan", &[units])?;
        match js.numeric(&js.get(&plan, "0")?) {
            Some(0.0) => Ok(Parsed::Value(js.object()?)),
            Some(1.0) => Ok(Parsed::Value(argument_value(js, &raw, &plan)?)),
            Some(2.0) => self.malformed(js.call(&raw, "slice", &[js.get(&plan, "1")?, js.get(&plan, "2")?])?),
            _ => Err(js.error("TypeError", "Rust returned an invalid tool argument plan")),
        }
    }

    fn malformed(&self, input: J::Value) -> JsResult<J, Parsed<J::Value>> {
        let js = self.js;
        let Err(error) = js.parse(input) else {
            return Err(js.error("Error", "Rust and the host disagreed on tool argument syntax"));
        };
        let error = js.caught(error)?;
        Ok(Parsed::Malformed(self.concat(
            "arguments were not valid JSON: ",
            message(js, &error)?,
            "",
        )?))
    }
}

/// `raceWithSignal` as an `async` function: a synchronous fault becomes a rejection, and the
/// abandoned `pending` gets a no-op handler.
pub(in crate::js_glue::agent) fn race_async<J: Js>(
    js: J,
    pending: J::Value,
    signal: J::Value,
    direct: bool,
) -> JsResult<J> {
    adopt(js, || match race(js, pending.clone(), signal, direct) {
        Ok(value) => Ok(value),
        Err(error) => {
            let error = js.caught(error)?;
            js.call(&pending, "catch", &[js.function(move |[_, _, _]| Ok(js.undefined()))?])?;
            Err(js.throw(error))
        }
    })
}

pub(super) fn integer<J: Js>(js: J, value: J::Value, field: J::Value) -> JsResult<J> {
    if js.numeric(&value).is_some_and(positive_safe_integer) {
        return Ok(value);
    }
    let detail = js.call(
        &js.string(""),
        "concat",
        &[field, js.string(" must be a positive safe integer")],
    )?;
    Err(js.throw(js.new_instance("RangeError", &[detail])?))
}

pub(super) fn message<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.is_instance(value, &js.global_value("Error")?)? {
        let message = js.get(value, "message")?;
        if js.numeric(&js.get(&message, "length")?).is_some_and(|len| len > 0.0) {
            return js.get(value, "message");
        }
    }
    let rendered = js.global_call("String", std::slice::from_ref(value))?;
    Ok(if js.truthy(&rendered) {
        rendered
    } else {
        js.string("the tool failed without a message")
    })
}
