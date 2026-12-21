use super::{Js, JsResult};
use crate::{
    agent_mode::{self, Fact},
    io::bridge::policy::Fault,
    js_glue::{Type, callback::bind_callback},
    mode,
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("parse") => parse(js, input),
        Some("fromResult") => {
            if js.type_of(&input) != Type::Object || js.is_array(&input)? {
                return Err(js.error("Error", "submit_result result must be an object"));
            }
            parse(js, fields(js, &input)?)
        }
        Some("instruction") => instruction(js, &input),
        Some("tool") => tool(js, input, (js.get(args, "2")?, js.get(args, "3")?), hooks),
        Some("eligible") => eligible(
            js,
            &input,
            (&js.get(args, "2")?, &js.get(args, "3")?),
            (&js.get(args, "4")?, &hooks),
        ),
        _ => Err(js.error("TypeError", "Unknown agent completion operation")),
    }
}

fn instruction<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let tag = if js.is_undefined(&js.get(state, "draftAnswer")?) {
        "accept"
    } else {
        "acceptWithDraft"
    };
    let text = mode::policy("modeControlText", &json!(tag)).map_err(|error| js.error(error.name, &error.message))?;
    Ok(js.string(text.as_str().unwrap_or_default()))
}

fn fields<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    js.record(&[
        ("summary", js.get(input, "summary")?),
        ("evidence", js.get(input, "evidence")?),
    ])
}

fn parse<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let object = js.type_of(&input) == Type::Object && !js.is_array(&input)?;
    let mut evidence = js.undefined();
    let mut thrown = None;
    mode::dispatch("modeSubmission", &json!(object), &mut |key, index| {
        submission_fact(js, &input, &mut evidence, (key, index)).map_err(|error| {
            thrown = Some(error);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Submission read failed")
            }
        })
    })
    .map_err(|error| thrown.unwrap_or_else(|| js.error(error.name, &error.message)))?;
    fields(js, &input)
}

fn submission_fact<J: Js>(
    js: J,
    input: &J::Value,
    evidence: &mut J::Value,
    (key, index): (&str, Value),
) -> JsResult<J, Value> {
    match key {
        "summaryIsString" => Ok(json!(js.type_of(&js.get(input, "summary")?) == Type::String)),
        "summary" => Ok(json!(js.text(&js.get(input, "summary")?))),
        "evidenceIsArray" => Ok(json!(js.is_array(&js.get(input, "evidence")?)?)),
        "evidenceLength" => {
            *evidence = js.get(input, "evidence")?;
            let length = js.numeric(&js.get(evidence, "length")?).unwrap_or_default();
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "JavaScript array length is an unsigned 32-bit integer"
            )]
            let length = length as u32;
            Ok(json!(length))
        }
        _ => {
            let key = index.to_string();
            if !js.has(evidence, &key)? {
                return Ok(Value::Bool(true));
            }
            Ok(json!(js.text(&js.get(evidence, &key)?)))
        }
    }
}

fn tool<J: Js>(js: J, state: J::Value, (history, tools): (J::Value, J::Value), hooks: J::Value) -> JsResult<J> {
    let name = js.get(&hooks, "name")?;
    let data = js.record(&[
        ("state", state),
        ("history", history),
        ("tools", tools),
        ("name", name.clone()),
        ("hooks", hooks.clone()),
    ])?;
    let execute = bind_callback(js, &data, move |[data, input, _]| submit(js, &data, &input))?;
    let parse = js.function(move |[value, _, _]| parse(js, value))?;
    let definition = js.record(&[
        ("name", name),
        ("description", js.string(mode::completion_schema::DESCRIPTION)),
        ("budgetExempt", js.boolean(true)),
        ("parameters", js.parse(js.string(mode::completion_schema::PARAMETERS))?),
        ("parse", parse),
        ("execute", execute),
    ])?;
    js.call(&hooks, "defineTool", &[definition])
}

fn submit<J: Js>(js: J, data: &J::Value, input: &J::Value) -> JsResult<J> {
    let name = js.get(data, "name")?;
    let state = js.get(data, "state")?;
    let history = js.get(data, "history")?;
    js.call(
        &js.get(data, "hooks")?,
        "invalidateDraftAfterSteering",
        &[state.clone(), history.clone()],
    )?;
    let calls = latest_calls(js, &history)?;
    if !agent_mode::submission_allowed(|fact| submission_gate(js, data, &calls, (&name, fact)))? {
        return js.record(&[
            ("accepted", js.boolean(false)),
            (
                "instruction",
                js.string(concat!(
                    "Review the tool results, then call submit_result exactly once without substantive ",
                    "sibling tools. This batch has no accepted self-check."
                )),
            ),
        ]);
    }
    let summary = js.get(input, "summary")?;
    let evidence = js.call(&js.global_value("Array")?, "from", &[js.get(input, "evidence")?])?;
    js.record(&[
        ("accepted", js.boolean(true)),
        ("summary", summary),
        ("evidence", evidence),
        ("instruction", instruction(js, &state)?),
    ])
}

fn latest_calls<J: Js>(js: J, history: &J::Value) -> JsResult<J> {
    let messages = js.call(history, "messages", &[])?;
    let assistant = js.function(move |[message, _, _]| {
        Ok(js.boolean(js.equal(&js.get(&message, "role")?, &js.string("assistant"))))
    })?;
    let latest = js.call(&messages, "findLast", &[assistant])?;
    if js.nullish(&latest) {
        return js.array(&[]);
    }
    let tool =
        js.function(move |[block, _, _]| Ok(js.boolean(js.equal(&js.get(&block, "type")?, &js.string("tool-call")))))?;
    let calls = js.call(&js.get(&latest, "content")?, "filter", &[tool])?;
    if js.nullish(&calls) { js.array(&[]) } else { Ok(calls) }
}

fn submission_gate<J: Js>(
    js: J,
    data: &J::Value,
    calls: &J::Value,
    (name, fact): (&J::Value, Fact),
) -> JsResult<J, f64> {
    if fact == Fact::ExactlyOneSubmission {
        let exact = bind_callback(js, name, move |[name, call, _]| {
            Ok(js.boolean(js.equal(&name, &js.get(&call, "name")?)))
        })?;
        let selected = js.call(calls, "filter", &[exact])?;
        return Ok(flag(js.equal(&js.get(&selected, "length")?, &js.number(1.0))));
    }
    let test = bind_callback(js, data, move |[data, call, _]| {
        if js.equal(&js.get(&call, "name")?, &js.get(&data, "name")?) {
            return Ok(js.boolean(false));
        }
        let tools = js.get(&data, "tools")?;
        let tool = if js.nullish(&tools) {
            js.undefined()
        } else {
            js.call(&tools, "get", &[js.get(&call, "name")?])?
        };
        Ok(js.boolean(!js.equal(&js.opt_get(&tool, "completionExempt")?, &js.boolean(true))))
    })?;
    Ok(flag(!js.truthy(&js.call(calls, "some", &[test])?)))
}

fn eligible<J: Js>(
    js: J,
    mode: &J::Value,
    (terminal, state): (&J::Value, &J::Value),
    (history, hooks): (&J::Value, &J::Value),
) -> JsResult<J> {
    let basic = js.equal(mode, &js.string("basic"));
    let allowed = agent_mode::completion_eligible(basic, |fact| {
        let kind = |value| Ok(js.equal(&js.get(&js.get(terminal, "reason")?, "kind")?, &js.string(value)));
        Ok(flag(match fact {
            Fact::Yielded => js.equal(&js.get(terminal, "yielded")?, &js.boolean(true)),
            Fact::Concluded => kind("concluded-by-tool")?,
            Fact::Completed => kind("completed")?,
            Fact::BudgetExhausted => kind("budget-exhausted")?,
            Fact::ForcedFinal => js.truthy(&js.get(&js.get(terminal, "reason")?, "forcedFinalAnswer")?),
            Fact::HasText => js.truthy(&js.call(&js.get(terminal, "text")?, "trim", &[])?),
            Fact::HasImage => {
                !js.is_undefined(history)
                    && js.truthy(&js.call(hooks, "answeredWithImage", std::slice::from_ref(history))?)
            }
            Fact::HasCompletion => !js.is_undefined(&js.get(state, "completion")?),
            Fact::UserAborted => js.truthy(&js.get(state, "userAborted")?),
            _ => false,
        }))
    })?;
    Ok(js.boolean(allowed))
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}
