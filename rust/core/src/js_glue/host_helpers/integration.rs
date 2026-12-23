//! Integration operation evidence for companion packages: Rust owns the evidence policy; the host
//! supplies ids, clocks and logger calls. Logger failures never escape.

use super::super::{Js, JsResult, Type, callback::callback_with};

// Keep the standalone MCP module independent of unrelated Core leaf
// policies (including the full error-classifier regex tables).
fn policy<J: Js>(
    js: J,
    operation: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    leaf_effect::run(
        js,
        input,
        |input, host| crate::leaf::integration::dispatch(operation, input, host),
        effect,
    )
}

fn leaf<J: Js>(js: J, hooks: &J::Value, args: &[J::Value]) -> JsResult<J> {
    // Original Core peers have no leafPolicy bridge. Run the same policy
    // locally, with its single optional own-data error-field reader.
    if js.is_undefined(hooks) {
        let [name, value, ..] = args else {
            return Err(js.error("TypeError", "Missing integration arguments"));
        };
        let operation = js.text(name).unwrap_or_default();
        let input = leaf_effect::encode(js, value.clone())?;
        let reply = policy(js, &operation, &input, |kind, payload| {
            let read = args
                .get(2)
                .ok_or_else(|| js.error("Error", "Missing integration reader"))?;
            let value = js.invoke(
                read,
                &js.undefined(),
                &[js.string(kind), leaf_effect::decode(js, &payload)?],
            )?;
            leaf_effect::encode(js, value)
        })?;
        return leaf_effect::decode(js, &reply);
    }
    js.invoke(&js.get_static(hooks, "leafPolicy")?, &js.undefined(), args)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}

use super::super::leaf_effect;
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};

/// The evidence and terminal latch stay in Rust. Only the logger is bound
/// on the host, where cycles between callbacks and their receiver can be collected.
struct Evidence {
    profile: Value,
    state: Value,
    ended: Cell<bool>,
}

fn evidence<J: Js>(
    js: J,
    logger: &J::Value,
    request: (&str, &Value),
    terminal: Option<&Cell<bool>>,
) -> JsResult<J, Value> {
    policy(js, request.0, request.1, |kind, payload| match kind {
        "randomId" => leaf_effect::encode(js, js.call_static(&js.global_value("crypto")?, "randomUUID", &[])?),
        "clock" => {
            let now = js.opt_call(&js.global_value("performance")?, "now", &[])?;
            let now = if js.nullish(&now) {
                js.call_static(&js.global_value("Date")?, "now", &[])?
            } else {
                now
            };
            leaf_effect::encode(js, now)
        }
        "markTerminal" => {
            if let Some(ended) = terminal {
                ended.set(true);
            }
            Ok(Value::Null)
        }
        _ => {
            if !js.nullish(logger) {
                let fields = leaf_effect::decode(js, payload.get("fields").unwrap_or(&Value::Null))?;
                let text = js.string(payload.get("message").and_then(Value::as_str).unwrap_or_default());
                if let Err(error) = js.call(
                    logger,
                    payload.get("level").and_then(Value::as_str).unwrap_or_default(),
                    &[text, fields],
                ) {
                    js.caught(error)?;
                }
            }
            Ok(Value::Null)
        }
    })
}

impl Evidence {
    fn finish<J: Js>(&self, js: J, logger: &J::Value, (status, code): (&str, J::Value)) -> JsResult<J> {
        let mut input =
            json!({"profile": self.profile, "state": self.state, "terminal": self.ended.get(), "status": status});
        if status == "error"
            && !js.is_undefined(&code)
            && let Some(fields) = input.as_object_mut()
        {
            if js.type_of(&code) == Type::String {
                fields.insert("code".into(), leaf_effect::encode(js, code)?);
            } else {
                let packet = leaf_effect::encode(js, js.record_static(&[("code", code)])?)?;
                fields.extend(packet.get("code").map(|v| ("code".to_owned(), v.clone())));
            }
        }
        evidence(js, logger, ("integrationFinish", &input), Some(&self.ended))?;
        Ok(js.null())
    }
}

fn terminal<J: Js>(js: J, logger: &J::Value, profile: Value, state: Value) -> JsResult<J> {
    let shared = Rc::new(Evidence {
        profile,
        state,
        ended: Cell::new(false),
    });
    let finish = |status: &'static str| {
        let shared = shared.clone();
        let handler = js.function(move |[logger, code, _]| shared.finish(js, &logger, (status, code)))?;
        js.bind_private(&handler, &[js.undefined(), logger.clone()])
    };
    js.record_static(&[
        ("success", finish("success")?),
        ("fail", finish("error")?),
        ("abort", finish("aborted")?),
    ])
}

pub(in crate::js_glue) fn begin<J: Js>(
    js: J,
    paired: bool,
    [profile, logger, family, operation]: [J::Value; 4],
) -> JsResult<J> {
    let frozen = js.equal(&profile, &js.string("mcp-server"));
    let input = if [&profile, &family, &operation]
        .iter()
        .all(|v| js.type_of(v) == Type::String)
    {
        json!({
            "profile": leaf_effect::encode(js, profile)?,
            "family": leaf_effect::encode(js, family)?,
            "operation": leaf_effect::encode(js, operation)?
        })
    } else {
        // Untrusted non-string values may observe the containing property key.
        leaf_effect::encode(
            js,
            js.record_static(&[("profile", profile), ("family", family), ("operation", operation)])?,
        )?
    };
    let state = evidence(js, &logger, ("integrationStart", &input), None)?;
    let profile = input.get("profile").cloned().unwrap_or_default();
    if paired {
        return pair(js, logger, profile, state);
    }
    let integration = terminal(js, &logger, profile.clone(), state.clone())?;
    let attempt = js.function(move |[logger, number, _]| {
        let input = json!({"base": state.get("base"), "number": js.numeric(&number)});
        let row = evidence(js, &logger, ("integrationAttempt", &input), None)?;
        let attempt = terminal(js, &logger, profile.clone(), row)?;
        if frozen { freeze(js, attempt) } else { Ok(attempt) }
    })?;
    let bound = js.bind_private(&attempt, &[js.undefined(), logger])?;
    js.set_static(&integration, "attempt", &bound)?;
    if frozen {
        freeze(js, integration)
    } else {
        Ok(integration)
    }
}

/// `errorCode(profile, error)`: own string data properties only.
pub(in crate::js_glue) fn error_code<J: Js>(
    js: J,
    hooks: &J::Value,
    profile: J::Value,
    error: J::Value,
) -> JsResult<J> {
    let read = callback_with(js, &error, |js, error, args| {
        if js.type_of(&error) != Type::Object {
            return Ok(js.undefined());
        }
        let key = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        let item = js.call_static(&js.global_value("Object")?, "getOwnPropertyDescriptor", &[error, key])?;
        if js.truthy(&item) && js.has(&item, "value")? {
            let value = js.get_static(&item, "value")?;
            if js.type_of(&value) == Type::String {
                return Ok(value);
            }
        }
        Ok(js.undefined())
    })?;
    leaf(
        js,
        hooks,
        &[
            js.string("integrationCode"),
            js.record_static(&[("profile", profile)])?,
            read,
        ],
    )
}

/// `child(logger, scope)`: a scoped child logger, or `undefined` when the logger cannot make one.
pub(in crate::js_glue) fn child<J: Js>(js: J, hooks: &J::Value, logger: J::Value, scope: J::Value) -> JsResult<J> {
    leaf(js, hooks, &[js.string("integrationScope"), scope.clone()])?;
    if js.nullish(&logger) {
        return Ok(js.undefined());
    }
    match js.call_static(&logger, "child", &[js.record_static(&[("integrationScope", scope)])?]) {
        Ok(child) => Ok(child),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}

// A single-attempt operation never exposes its individual handles to the
// application. Keep both terminal latches in Rust, binding only the logger.
fn pair<J: Js>(js: J, logger: J::Value, profile: Value, state: Value) -> JsResult<J> {
    let input = json!({"base":state.get("base"),"number":1.0});
    let row = evidence(js, &logger, ("integrationAttempt", &input), None)?;
    let attempt = Evidence {
        profile: profile.clone(),
        state: row,
        ended: Cell::new(false),
    };
    let operation = Evidence {
        profile,
        state,
        ended: Cell::new(false),
    };
    let finish = js.function(move |[logger, method, code]| {
        let action = js.text(&method).unwrap_or_default();
        let status = match action.as_str() {
            "success" => "success",
            "abort" => "aborted",
            "fail" | "failAttempt" | "failOperation" => "error",
            _ => return Err(js.error("TypeError", "Unknown integration completion")),
        };
        if action != "failOperation" {
            attempt.finish(js, &logger, (status, code.clone()))?;
        }
        if action != "failAttempt" {
            operation.finish(js, &logger, (status, code))?;
        }
        Ok(js.undefined())
    })?;
    js.bind_private(&finish, &[js.undefined(), logger])
}
