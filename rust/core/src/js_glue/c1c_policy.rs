use super::{Js, JsResult, Type, leaf_effect, primitives, sync_policy};
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let at = |key| js.get_static(args, key);
    match action.as_str() {
        "historyLimits" => history_limits(js, &at("1")?),
        "jsonWrite" => json_write(js, [at("1")?, at("2")?, at("3")?], &at("4")?),
        "teamWait" => team_wait(js, &at("1")?, [at("2")?, at("3")?, at("4")?], &at("5")?),
        _ => Err(js.error("TypeError", "Unknown Core policy operation")),
    }
}

fn history_limits<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let limits = sync_policy::agent(js, "historyLimits", &Value::Null, |key, _| {
        let value = js.get(input, key)?;
        if js.nullish(&value) {
            return Ok(Value::Null);
        }
        let safe = js
            .numeric(&value)
            .filter(|number| number.fract() == 0.0 && number.abs() <= 9_007_199_254_740_991.0);
        Ok(safe.map_or(Value::Bool(false), leaf_effect::json_number))
    })?;
    js.call(
        &js.global_value("Object")?,
        "freeze",
        &[sync_policy::decode(js, limits)?],
    )
}

fn json_write<J: Js>(js: J, [path, content, options]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let disabled = js.equal(&js.opt_get(&options, "validateJsonWrites")?, &js.boolean(false));
    let facts = js.record(&[("path", path), ("disabled", js.boolean(disabled))])?;
    let (effect, _callback) = js.scoped_function(move |[kind, has_bom, _]| {
        if js.equal(&kind, &js.string("content")) {
            return Ok(content.clone());
        }
        json_syntax(js, &content, js.truthy(&has_bom))
    })?;
    let message = js.call(hooks, "agentPolicy", &[js.string("toolJsonWrite"), facts, effect])?;
    if js.type_of(&message) == Type::Null {
        return Ok(js.undefined());
    }
    let code = js.get(&js.get(hooks, "TOOL_ERROR_CODES")?, "INVALID_ARGUMENTS")?;
    let error = js.call(&js.get(hooks, "ToolError")?, "respondToModel", &[message, code])?;
    Err(js.throw(error))
}

fn json_syntax<J: Js>(js: J, content: &J::Value, has_bom: bool) -> JsResult<J> {
    let parsed = (|| {
        let json = js.global_value("JSON")?;
        let parse = js.get_static(&json, "parse")?;
        let text = if has_bom {
            js.call(content, "slice", &[js.number(1.0)])?
        } else {
            content.clone()
        };
        js.invoke(&parse, &json, &[text])
    })();
    match parsed {
        Ok(_) => Ok(js.null()),
        Err(thrown) => {
            let error = js.caught(thrown)?;
            if js.is_instance(&error, &js.global_value("Error")?)? {
                js.get(&error, "message")
            } else {
                js.global_call("String", &[error])
            }
        }
    }
}

fn team_wait<J: Js>(
    js: J,
    graph: &J::Value,
    [require_address, sender, targets]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    let binding = js.call(&js.get(graph, "apply")?, "bind", std::slice::from_ref(graph))?;
    let input = js.record(&[("sender", sender), ("targets", targets)])?;
    let (effect, _effect_callback) = js.scoped_function(move |[_, target, _]| {
        js.invoke(&require_address, &js.undefined(), &[target])?;
        Ok(js.undefined())
    })?;
    let ctor = js.get(hooks, "AgentSdkError")?;
    let (fault, _fault_callback) = js.scoped_function(move |[fault, _, _]| {
        js.construct(&ctor, &[js.get(&fault, "message")?, js.get(&fault, "code")?])
    })?;
    let policy = js.get(hooks, "runRustPolicy")?;
    js.invoke(
        &policy,
        &js.undefined(),
        &[binding.clone(), js.string("begin"), input.clone(), effect, fault],
    )?;
    let state = js.record(&[("policy", policy), ("binding", binding), ("input", input)])?;
    let release = super::callback::bind_callback(js, &state, move |[state, _, _]| {
        js.call(
            &state,
            "policy",
            &[js.get(&state, "binding")?, js.string("end"), js.get(&state, "input")?],
        )
    })?;
    primitives::release_once(js, release)
}

pub(super) fn conformance_inputs<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let length = js.global_call("Number", &[js.get(args, "0")?])?;
    let label = js.global_call("String", &[js.get(args, "1")?])?;
    let length = js.numeric(&length).unwrap_or(f64::NAN);
    let input = serde_json::json!({
        "count": leaf_effect::json_number(length),
        "label": leaf_effect::encode(js, label)?,
        "overflow": length.is_infinite() && length.is_sign_positive(),
    });
    let texts = crate::testkit::embedding_inputs(&input).map_err(|fault| js.error(fault.kind(), &fault.message))?;
    js.call(
        &js.global_value("Object")?,
        "freeze",
        &[sync_policy::decode(js, texts)?],
    )
}
