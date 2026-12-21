//! Run setup policies: turn options from run options, the deep-mode finalize prompt, user-input
//! responses and requests, and the mode fact readers the Rust gates call back into.

use super::super::super::{Js, JsResult, Type, callback::bind_callback};
use super::{hook, indexes, is_bigint, policy};

const EXACTLY_ONE_SUBMISSION: &str = "17";
const VALID_SIBLINGS: &str = "18";

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "turnOptions" => turn_options(js, hooks, at("1")?),
        "validateResponse" => validate_response(js, hooks, at("1")?, at("2")?),
        "parseInput" => parse_input(js, hooks, at("1")?),
        "inputSchema" => policy(js, hooks, ("modeUserInputSchema", js.null()), None),
        "observe" => observe(js, at("1")?, at("2")?, &at("3")?),
        "submission" => submission(js, hooks, at("1")?, at("2")?),
        _ => Err(js.error("TypeError", "Unknown mode setup command")),
    }
}

/// Turn options assembled through `modeTurnSetup` from the run options and the setup.
fn turn_options<J: Js>(js: J, hooks: &J::Value, setup: J::Value) -> JsResult<J> {
    let mut fields = Vec::new();
    for key in ["options", "mode", "deep", "broker", "state", "maxTurns"] {
        fields.push((key, js.get(&setup, key)?));
    }
    let output = js.object()?;
    let field = |name: &str| {
        fields
            .iter()
            .find(|(key, _)| *key == name)
            .map_or_else(|| js.undefined(), |(_, value)| value.clone())
    };
    let facts = js.record(&[
        ("mode", field("mode")),
        ("deep", field("deep")),
        ("canAsk", js.boolean(!js.is_undefined(&field("broker")))),
    ])?;
    let context = js.record(&[
        ("hooks", hooks.clone()),
        ("setup", setup),
        ("options", field("options")),
        ("state", field("state")),
        ("maxTurns", field("maxTurns")),
        ("output", output.clone()),
    ])?;
    let effect = bind_callback(js, &context, move |[context, kind, payload]| {
        let kind = js.text(&kind).unwrap_or_default();
        setup_effect(js, &context, &kind, payload)
    })?;
    policy(js, hooks, ("modeTurnSetup", facts), Some(effect))?;
    Ok(output)
}

/// `hooks`, `tools` and `signal` come from the setup; everything else from the run options.
fn supplied<J: Js>(js: J, context: &J::Value, key: &str) -> JsResult<J> {
    let source = if matches!(key, "hooks" | "tools" | "signal") {
        "setup"
    } else {
        "options"
    };
    js.get(&js.get(context, source)?, key)
}

fn setup_effect<J: Js>(js: J, context: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
    let options = js.get(context, "options")?;
    let output = js.get(context, "output")?;
    let key = || js.text(&payload).unwrap_or_default();
    match kind {
        "system" => return js.get(&options, "system"),
        "assignSystem" => js.set(&output, "system", &payload)?,
        "required" => js.set(&output, &key(), &supplied(js, context, &key())?)?,
        "optional" => {
            let value = supplied(js, context, &key())?;
            if !js.is_undefined(&value) {
                js.set(&output, &key(), &value)?;
            }
        }
        "default" => {
            let name = js.text(&js.get(&payload, "0")?).unwrap_or_default();
            let fallback = js.get(&payload, "1")?;
            let value = supplied(js, context, &name)?;
            js.set(&output, &name, &if js.nullish(&value) { fallback } else { value })?;
        }
        "interceptors" => {
            if !js.is_undefined(&js.get(&options, "interceptors")?) {
                let shielded = hook(
                    js,
                    &js.get(context, "hooks")?,
                    "shieldControlTools",
                    &[js.get(&options, "interceptors")?],
                )?;
                js.set(&output, "interceptors", &shielded)?;
            }
        }
        "bounds" => {
            let bounds = js.object()?;
            js.spread(&bounds, js.get(&options, "bounds")?)?;
            js.set(&bounds, "maxSteps", &js.get(context, "maxTurns")?)?;
            let steps = js.opt_get(&js.get(&options, "bounds")?, "finalizeSteps")?;
            js.set(
                &bounds,
                "finalizeSteps",
                &if js.nullish(&steps) { payload } else { steps },
            )?;
            js.set(&output, "bounds", &bounds)?;
        }
        "finalize" => {
            let prompt = bind_callback(js, context, move |[context, forced, _]| {
                finalize_prompt(js, &context, forced)
            })?;
            let confirmed = bind_callback(js, &js.get(context, "state")?, move |[state, _, _]| {
                Ok(js.boolean(!js.is_undefined(&js.get(&state, "completion")?)))
            })?;
            let finalize = js.record(&[("tools", payload), ("prompt", prompt), ("confirmed", confirmed)])?;
            js.set(&output, "finalize", &finalize)?;
        }
        _ => {}
    }
    Ok(js.undefined())
}

/// The deep-mode self-check message, or `undefined` when the policy has nothing to ask.
fn finalize_prompt<J: Js>(js: J, context: &J::Value, forced: J::Value) -> JsResult<J> {
    let setup = js.get(context, "setup")?;
    let hooks = js.get(context, "hooks")?;
    let state = js.get(&setup, "state")?;
    let options = js.get(&setup, "options")?;
    let facts = js.record(&[("state", state), ("options", options), ("forced", forced)])?;
    let effect = bind_callback(js, &facts, move |[facts, kind, _]| {
        let state = js.get(&facts, "state")?;
        match js.text(&kind).as_deref() {
            Some("completed") => Ok(js.boolean(!js.is_undefined(&js.get(&state, "completion")?))),
            Some("aborted") => js.get(&state, "userAborted"),
            Some("text") => js.get(&js.get(&facts, "forced")?, "text"),
            Some("keepDraft") => {
                js.set(&state, "draftAnswer", &js.get(&js.get(&facts, "forced")?, "text")?)?;
                let entries = js.call(&js.get(&js.get(&facts, "options")?, "history")?, "entries", &[])?;
                js.set(&state, "draftSeq", &js.get(&entries, "length")?)?;
                Ok(js.undefined())
            }
            _ => Err(js.error("TypeError", "facts[kind] is not a function")),
        }
    })?;
    let text = policy(js, &hooks, ("modeFinalizePrompt", js.null()), Some(effect))?;
    if js.type_of(&text) == Type::Null {
        return Ok(js.undefined());
    }
    let source = js.record(&[
        ("kind", js.string("app")),
        ("producer", js.string("deep-mode-self-check")),
    ])?;
    let block = js.record(&[("type", js.string("text")), ("text", text)])?;
    let input = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
    hook(js, &hooks, "createUserMessage", &[input])
}

fn validate_response<J: Js>(js: J, hooks: &J::Value, response: J::Value, questions: J::Value) -> JsResult<J> {
    let problem = hook(js, hooks, "userInputResponseProblem", &[questions, response.clone()])?;
    if !js.is_undefined(&problem) {
        let problem = js.text(&js.global_call("String", &[problem])?).unwrap_or_default();
        return Err(js.error("Error", &format!("the user-input broker returned {problem}")));
    }
    Ok(response)
}

/// `typeof value`, telling the two remaining primitive kinds apart by their wrapper.
fn type_name<J: Js>(js: J, value: &J::Value) -> JsResult<J, &'static str> {
    Ok(match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::Null => "object",
        Type::Boolean => "boolean",
        Type::Number => "number",
        Type::String => "string",
        Type::Object => "object",
        Type::Function => "function",
        Type::Other => {
            if is_bigint(js, value)? {
                "bigint"
            } else {
                "symbol"
            }
        }
    })
}

/// `[kind, handle, detail]` for a value the policy walks; the value is kept for later reads.
fn describe<J: Js>(js: J, values: &J::Value, value: J::Value) -> JsResult<J> {
    let handle = js
        .numeric(&js.call(values, "push", std::slice::from_ref(&value))?)
        .unwrap_or_default()
        - 1.0;
    if js.is_array(&value)? {
        return js.array(&[js.string("array"), js.number(handle), js.get(&value, "length")?]);
    }
    let kind = if js.type_of(&value) == Type::Null {
        "null"
    } else {
        type_name(js, &value)?
    };
    let detail = if js.type_of(&value) == Type::String {
        value
    } else {
        js.null()
    };
    js.array(&[js.string(kind), js.number(handle), detail])
}

/// Questions parsed by `modeParseUserInput`; rejected entries leave holes, and every level is frozen.
fn parse_input<J: Js>(js: J, hooks: &J::Value, raw: J::Value) -> JsResult<J> {
    let state = js.record(&[("values", js.array(&[])?), ("raw", raw)])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        let values = js.get(&state, "values")?;
        if js.text(&kind).as_deref() == Some("root") {
            return describe(js, &values, js.get(&state, "raw")?);
        }
        let handle = js
            .text(&js.global_call("String", &[js.get(&payload, "0")?])?)
            .unwrap_or_default();
        let key = js
            .text(&js.global_call("String", &[js.get(&payload, "1")?])?)
            .unwrap_or_default();
        let source = js.get(&values, &handle)?;
        if js.text(&kind).as_deref() == Some("item") && !js.has(&source, &key)? {
            return js.array(&[js.string("hole")]);
        }
        describe(js, &values, js.get(&source, &key)?)
    })?;
    let parsed = policy(js, hooks, ("modeParseUserInput", js.null()), Some(effect))?;
    let questions = js.get(&parsed, "questions")?;
    let (object, reflect) = (js.global_value("Object")?, js.global_value("Reflect")?);
    for index in indexes(js, &questions)? {
        let question = js.get(&questions, &index)?;
        if js.type_of(&question) == Type::Null {
            js.call(&reflect, "deleteProperty", &[questions.clone(), js.string(&index)])?;
            continue;
        }
        let options = js.get(&question, "options")?;
        for option in indexes(js, &options)? {
            if js.type_of(&js.get(&options, &option)?) == Type::Null {
                js.call(&reflect, "deleteProperty", &[options.clone(), js.string(&option)])?;
            }
        }
        js.call(&object, "freeze", &[options])?;
        js.call(&object, "freeze", &[question])?;
    }
    js.record(&[("questions", js.call(&object, "freeze", &[questions])?)])
}

/// Reads one mode fact; booleans become `1` or `0`.
fn observe<J: Js>(js: J, facts: J::Value, input: J::Value, fact: &J::Value) -> JsResult<J> {
    let key = js
        .text(&js.global_call("String", std::slice::from_ref(fact))?)
        .unwrap_or_default();
    let read = js.get(&facts, &key)?;
    if js.is_undefined(&read) {
        return Err(js.error("RangeError", &format!("unknown agent mode fact {key}")));
    }
    let observed = js.invoke(&read, &js.undefined(), &[input])?;
    if js.type_of(&observed) == Type::Number {
        return Ok(observed);
    }
    Ok(js.number(if js.truthy(&observed) { 1.0 } else { 0.0 }))
}

/// The submission gate reads two facts: exactly one submission, and valid sibling calls.
fn submission<J: Js>(js: J, hooks: &J::Value, exactly_one: J::Value, valid_siblings: J::Value) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireRustRuntime", &[])?;
    let reads = js.array(&[exactly_one, valid_siblings])?;
    let read = bind_callback(js, &reads, move |[reads, fact, _]| {
        let key = js.text(&js.global_call("String", &[fact])?).unwrap_or_default();
        let index = match key.as_str() {
            EXACTLY_ONE_SUBMISSION => "0",
            VALID_SIBLINGS => "1",
            _ => return Err(js.error("RangeError", &format!("unknown agent mode fact {key}"))),
        };
        let observed = js.invoke(&js.get(&reads, index)?, &reads, &[])?;
        if js.type_of(&observed) == Type::Number {
            return Ok(observed);
        }
        Ok(js.number(if js.truthy(&observed) { 1.0 } else { 0.0 }))
    })?;
    js.call(&runtime, "agentModeSubmissionGate", &[read])
}
