use super::{Js, JsResult, Type, resolver};

/// What a resolver answered.
pub(super) enum Section<V> {
    Retract,
    Unchanged,
    /// The answer has no text or no revision.
    Invalid,
    /// The text has more bytes than a section can hold.
    TooLarge(f64),
    Set([(&'static str, V); 2]),
}

pub(super) fn section<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let request = js.get_static(args, "1")?;
    if js.is_undefined(&request) {
        return Err(js.error("Error", "Missing context section capability"));
    }
    if js.truthy(&js.get_static(args, "3")?) {
        return section_reply(js, Section::Unchanged);
    }
    section_reply(js, assess_section(js, &request, &js.get_static(args, "2")?)?)
}

pub(super) fn section_reply<J: Js>(js: J, section: Section<J::Value>) -> JsResult<J> {
    let kind = |name: &str| js.record_static(&[("kind", js.string(name))]);
    match section {
        Section::Retract => kind("retract"),
        Section::Unchanged | Section::Invalid | Section::TooLarge(_) => kind("unchanged"),
        Section::Set(fields) => js.record_static(&[("kind", js.string("set")), ("state", js.record_static(&fields)?)]),
    }
}

pub(super) fn assess_section<J: Js>(js: J, request: &J::Value, state: &J::Value) -> JsResult<J, Section<J::Value>> {
    if js.is_undefined(state) {
        return Ok(Section::Retract);
    }
    if js.type_of(state) == Type::Null {
        // Every other value without these fields is an invalid state.
        return Err(js.error("TypeError", "Cannot read properties of null (reading 'revision')"));
    }
    // Resolver output can be live. Validation, comparison, measurement and
    // publication each have their own read. Only capture errors are recoverable.
    // A thrown resolver getter preserves the previous section. A failure
    // reading an engine request must still propagate to the caller.
    macro_rules! read {
        ($key:literal) => {
            match js.get_static(state, $key) {
                Ok(value) => value,
                Err(e) => {
                    js.caught(e)?;
                    return Ok(Section::Unchanged);
                }
            }
        };
    }
    if js.type_of(&read!("revision")) != Type::String || js.type_of(&read!("text")) != Type::String {
        return Ok(Section::Invalid);
    }
    let current = js.get_static(request, "current")?;
    let prior = js.opt_get_static(&current, "text")?;
    let prior = if js.nullish(&prior) {
        js.get_static(request, "adoptionText")?
    } else {
        prior
    };
    if !js.is_undefined(&prior) {
        let compared = read!("revision");
        if js.equal(&js.opt_get_static(&current, "revision")?, &compared) {
            return Ok(Section::Unchanged);
        }
        let text = read!("text");
        if js.equal(&text, &prior) {
            return Ok(Section::Set([("revision", read!("revision")), ("text", text)]));
        }
    }
    let measured = read!("text");
    let limit = js.numeric(&js.get_static(request, "maxTextBytes")?).unwrap_or(f64::NAN);
    let units = match js.string_units(&measured) {
        Some(units) => units,
        None => js.numeric(&js.get_static(&measured, "length")?).unwrap_or(f64::NAN),
    };
    // A short text cannot be over the limit in any encoding.
    if units > limit / 3.0 {
        let bytes = js.utf8_bytes(&measured).unwrap_or(units);
        if bytes > limit {
            return Ok(Section::TooLarge(bytes));
        }
    }
    Ok(Section::Set([("text", read!("text")), ("revision", read!("revision"))]))
}

fn counters<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let invalid = || js.error("TypeError", "Invalid usage counters");
    if js.type_of(value) != Type::Object {
        return Err(invalid());
    }
    let mut fields = Vec::new();
    for key in [
        "inputTokens",
        "outputTokens",
        "totalTokens",
        "cacheReadTokens",
        "cacheWriteTokens",
        "reasoningTokens",
    ] {
        let v = js.get_static(value, key)?;
        if !js.is_undefined(&v) {
            if !js.numeric(&v).is_some_and(f64::is_finite) {
                return Err(invalid());
            }
            fields.push((key, v));
        }
    }
    js.record_static(&fields)
}

pub(super) fn usage<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "1")?;
    let get = |k| js.get_static(&host, k);
    let outcome = js.text(&js.get_static(args, "2")?);
    let failed = || js.record_static(&[("kind", js.string("failed"))]);
    let estimate = if js.truthy(&js.get_static(&get("signal")?, "aborted")?) {
        let parent = get("parent")?;
        let source = if js.truthy(&js.get_static(&parent, "aborted")?) {
            parent
        } else {
            get("requestSignal")?
        };
        if js.truthy(&js.opt_get_static(&source, "aborted")?) {
            let error = js.get_static(&source, "reason")?;
            let code = js.invoke(&get("errorCodeOf")?, &js.undefined(), std::slice::from_ref(&error))?;
            let message = js.invoke(&get("messageOf")?, &js.undefined(), &[error])?;
            let data = js.record_static(&[("kind", js.string("cancelled")), ("message", message)])?;
            if !js.is_undefined(&code) {
                js.extend(&data, &[("code", code.clone())])?;
            }
            data
        } else {
            failed()?
        }
    } else if outcome.as_deref() == Some("value") {
        match counters(js, &js.get_static(args, "3")?) {
            Ok(values) => js.record_static(&[("kind", js.string("counters")), ("counters", values)])?,
            Err(e) => {
                js.caught(e)?;
                failed()?
            }
        }
    } else if matches!(outcome.as_deref(), Some("threw-sync" | "rejected" | "aborted")) {
        // The ledger exposes no estimator cause. Never inspect a user exception.
        failed()?
    } else {
        return Err(js.error("TypeError", "Unknown usage estimation outcome"));
    };
    js.record_static(&[
        ("modelCallId", js.get_static(&get("report")?, "modelCallId")?),
        ("estimate", estimate),
    ])
}

pub(super) fn answer<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |key| js.get_static(args, key);
    let id = at("1")?;
    let outcome = js.text(&at("4")?);
    let value = at("5")?;
    let reply = |kind: &str| js.record_static(&[("kind", js.string(kind)), ("requestId", id.clone())]);
    if outcome.as_deref() != Some("throw") && js.truthy(&js.get_static(&at("3")?, "aborted")?) {
        return reply(if js.truthy(&js.get_static(&at("2")?, "aborted")?) {
            "aborted"
        } else {
            "unanswered"
        });
    }
    if outcome.as_deref() != Some("value") {
        let row = reply("failed")?;
        js.set_static(&row, "cause", &value)?;
        return Ok(row);
    }
    if js.equal(&value, &js.string("abort")) {
        return reply("aborted");
    }
    let row = reply("answered")?;
    js.set_static(&row, "response", &value)?;
    Ok(row)
}

pub(super) fn program<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let requests = js.get_static(args, "1")?;
    // As in the turn catalog, later entries replace earlier ones for the same name.
    let renderers = js.new_instance("Map", &[js.get_static(args, "2")?])?;
    let freeze = js.get_static(args, "3")?;
    let reporter = js.get_static(args, "4")?;
    let limit = js.number(crate::agent_definition::context_constants::MAX_CONTEXT_SECTION_TEXT_BYTES);
    let rules = js.record_static(&[("current", js.undefined()), ("maxTextBytes", limit)])?;
    let mut replies = Vec::new();
    for request in js.elements(&requests)? {
        let outcome = match render(js, &request, &renderers, &freeze) {
            Ok(text) if js.is_undefined(&text) => Ok(text),
            Ok(text) => Ok(js.record_static(&[("text", text.clone()), ("revision", text)])?),
            Err(error) => Err(js.caught(error)?),
        };
        let report = if js.is_undefined(&reporter) {
            None
        } else {
            let name = js.text(&js.get_static(&request, "name")?).unwrap_or_default();
            let id = crate::tool::grant::section_id(name.chars().map(u32::from));
            let [host, logger, message_of] = js.read_slots(&reporter, ["0", "1", "2"])?;
            Some(resolver::Report {
                section: js.record_static(&[("id", js.string(&id))])?,
                host,
                logger,
                message_of,
            })
        };
        replies.push(resolver::answer(js, report.as_ref(), &rules, outcome)?);
    }
    js.array(&replies)
}

pub(super) fn before_step<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get_static(args, "1")?;
    let callback = js.opt_get_static(&hooks, "beforeStep")?;
    if !js.nullish(&callback) {
        let result = js.invoke(&callback, &hooks, &[js.get_static(args, "2")?])?;
        if !js.nullish(&result) {
            return Ok(result);
        }
    }
    js.record_static(&[("kind", js.string("proceed"))])
}

pub(super) fn section_context<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let request = js.get_static(args, "1")?;
    let scope = js.get_static(args, "2")?;
    let scope = if js.nullish(&scope) {
        js.record_static(&[("agentId", js.undefined()), ("conversationId", js.undefined())])?
    } else {
        scope
    };
    let current = js.get_static(&request, "current")?;
    js.record_static(&[
        ("signal", js.get_static(args, "3")?),
        ("step", js.get_static(&request, "step")?),
        ("touches", js.get_static(&request, "touches")?),
        (
            "current",
            if js.nullish(&current) {
                js.undefined()
            } else {
                js.record_static(&[
                    ("revision", js.get_static(&current, "revision")?),
                    ("text", js.get_static(&current, "text")?),
                ])?
            },
        ),
        ("scope", js.freeze_object(scope)?),
    ])
}

fn render<J: Js>(js: J, request: &J::Value, renderers: &J::Value, freeze: &J::Value) -> JsResult<J> {
    match js.text(&js.get_static(request, "kind")?).as_deref() {
        Some("absent") => Ok(js.undefined()),
        Some("tooLarge") => {
            let size = js.numeric(&js.get_static(request, "size")?).unwrap_or_default();
            Ok(js.string(&format!(
                "PROGRAM_GRANT_TOO_LARGE: Program grant resolved to {size} tools (maximum 256)"
            )))
        }
        _ => {
            let callback = js.call_static(renderers, "get", &[js.get_static(request, "name")?])?;
            if js.nullish(&callback) {
                return Ok(js.undefined());
            }
            let tools = js.invoke(freeze, &js.undefined(), &[js.get_static(request, "tools")?])?;
            js.invoke(&callback, &js.undefined(), &[tools])
        }
    }
}
