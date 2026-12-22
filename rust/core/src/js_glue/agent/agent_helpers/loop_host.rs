//! Tool-loop host helpers: program grants and nested descriptors, refusals, checkpoint failures,
//! and bounding one tool result to its token budget (spilling the excess when a store is mounted).

use super::super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
    sync_policy,
};
use super::{hook, policy, retry};
use crate::{agent_loop::output, js_glue::composition::from_host, tool::result::replacement};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "validPrograms" => valid_programs(js, hooks, at("1")?),
        "describe" => describe(js, hooks, at("1")?),
        "refuse" => freeze(
            js,
            js.record(&[("ok", js.boolean(false)), ("code", at("1")?), ("message", at("2")?)])?,
        ),
        "checkpointFailure" => checkpoint_failure(js, hooks, [at("1")?, at("2")?]),
        "retryHost" => retry::host(js, hooks, at("1")?),
        "boundOutput" => bound_output(js, hooks, [at("1")?, at("2")?, at("3")?, at("4")?]),
        _ => Err(js.error("TypeError", "Unknown tool loop helper command")),
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

/// `captureProgramGrants(Array.from(programs ?? [], ([tool, grant]) => ({ ...grant, tool })))`.
fn valid_programs<J: Js>(js: J, hooks: &J::Value, programs: J::Value) -> JsResult<J> {
    let mut grants = Vec::new();
    if !js.nullish(&programs) {
        for pair in js.elements(&js.call(&js.global_value("Array")?, "from", &[programs])?)? {
            let grant = js.object()?;
            js.spread(&grant, js.get(&pair, "1")?)?;
            js.set(&grant, "tool", &js.get(&pair, "0")?)?;
            grants.push(grant);
        }
    }
    hook(js, hooks, "captureProgramGrants", &[js.array(&grants)?])
}

/// The frozen nested descriptor of one tool; `output` says whether its output schema is usable.
fn describe<J: Js>(js: J, hooks: &J::Value, definition: J::Value) -> JsResult<J> {
    let schema = js.get(&definition, "experimentalOutputSchema")?;
    let declared = !js.is_undefined(&schema);
    let descriptor = js.record(&[
        ("name", js.get(&definition, "name")?),
        ("description", js.get(&definition, "description")?),
        ("parameters", js.get(&definition, "parameters")?),
    ])?;
    let support = callback_with(js, &js.array(&[hooks.clone(), schema.clone()])?, |js, data, _| {
        hook(
            js,
            &js.get(&data, "0")?,
            "outputSchemaSupported",
            &[js.get(&data, "1")?],
        )
    })?;
    let output = policy(js, hooks, ("loopProgramSchema", js.boolean(declared)), Some(support))?;
    js.define(&descriptor, "output", &output)?;
    if declared {
        js.define(&descriptor, "outputSchema", &schema)?;
    }
    freeze(js, descriptor)
}

/// A teardown timeout escapes as itself; any other failure becomes the checkpoint result.
fn checkpoint_failure<J: Js>(js: J, hooks: &J::Value, [error, public_only]: [J::Value; 2]) -> JsResult<J> {
    if js.is_instance(&error, &js.get(hooks, "ToolError")?)? {
        let teardown = js.get(&js.get(hooks, "TOOL_ERROR_CODES")?, "TEARDOWN_TIMEOUT")?;
        if js.equal(&js.get(&error, "code")?, &teardown) {
            return Err(js.throw(error));
        }
    }
    let exception = hook(js, hooks, "publicToolException", &[error, public_only])?;
    let message = hook(js, hooks, "messageOf", &[exception])?;
    policy(js, hooks, ("loopToolCheckpoint", message), None)
}

/// `boundOutput(options, call, result, allowSpill = true)`.
fn bound_output<J: Js>(js: J, hooks: &J::Value, [options, call, result, allow]: [J::Value; 4]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let fact = |value| hook(js, &hooks, "numberFact", &[value]);
        let turn = fact(js.get(&options, "maxResultTokens")?)?;
        let entry = js.call(&js.get(&options, "catalog")?, "get", &[js.get(&call, "toolName")?])?;
        let tool = fact(js.opt_get(&entry, "maxOutputTokens")?)?;
        let store = if js.is_undefined(&allow) || js.truthy(&allow) {
            js.get(&options, "spillStore")?
        } else {
            js.undefined()
        };
        let input = json!({
            "turn": sync_policy::encode(js, turn)?,
            "tool": sync_policy::encode(js, tool)?,
            "store": !js.is_undefined(&store),
            "policy": js.text(&js.get(&options, "resultOverflow")?),
        });
        let port = OutputPort {
            js,
            scope: &scope,
            hooks: &hooks,
            call: &call,
            result: &result,
            store: &store,
        };
        let bounded = output::bound_with(&port, &input).await?;
        if bounded.is_null() {
            return Ok(result);
        }
        replace(js, &result, &sync_policy::decode(js, bounded)?)
    })
}

struct OutputPort<'a, J: Js> {
    js: J,
    scope: &'a Scope<J>,
    hooks: &'a J::Value,
    call: &'a J::Value,
    result: &'a J::Value,
    store: &'a J::Value,
}

impl<J: Js> output::Port for OutputPort<'_, J> {
    type Error = J::Error;

    async fn measure(&self) -> JsResult<J, Value> {
        let js = self.js;
        let content = js.get_static(self.result, "content")?;
        let tokens = hook(js, self.hooks, "estimateTextBlockTokens", &[content])?;
        Ok(json!({ "tokens": js.numeric(&tokens) }))
    }

    async fn inputs(&self) -> JsResult<J, Value> {
        let js = self.js;
        let mut texts = Vec::new();
        for block in js.elements(&js.get_static(self.result, "content")?)? {
            if is_text(js, &block)? {
                let text = js.get_static(&block, "text")?;
                texts.push(sync_policy::text(js, text)?);
            }
        }
        Ok(Value::Array(texts))
    }

    async fn spill(&self, text: &str) -> JsResult<J, Value> {
        let js = self.js;
        let text = sync_policy::decode(js, Value::String(text.to_owned()))?;
        let call_id = js.global_call("String", &[js.get_static(self.call, "callId")?])?;
        let meta = js.record_static(&[("toolName", js.get_static(self.call, "toolName")?), ("callId", call_id)])?;
        let record = self
            .scope
            .wait_result(js.call_static(self.store, "save", &[text, meta]))
            .await?;
        let bytes = js.get_static(&record, "bytes")?;
        Ok(json!({
            "label": sync_policy::text(js, js.global_call("String", std::slice::from_ref(&bytes))?)?,
            "retrieval": from_host(js, js.get_static(&record, "retrieval")?)?,
            "locator": from_host(js, js.get_static(&record, "locator")?)?,
            "bytes": from_host(js, bytes)?,
        }))
    }
}

fn is_text<J: Js>(js: J, block: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(block, "type")?, &js.string("text")))
}

/// The bounded result: text blocks folded into the one replacement block, metadata merged.
fn replace<J: Js>(js: J, result: &J::Value, output: &J::Value) -> JsResult<J> {
    let content = js.get(result, "content")?;
    let mut flags = Vec::new();
    for block in js.elements(&content)? {
        flags.push(Value::Bool(is_text(js, &block)?));
    }
    let indices = replacement(&Value::Array(flags));
    let mut blocks = Vec::new();
    for index in indices.as_array().into_iter().flatten() {
        blocks.push(if index.is_null() {
            js.record_static(&[("type", js.string("text")), ("text", js.get_static(output, "text")?)])?
        } else {
            js.get(&content, &index.to_string())?
        });
    }
    let meta = js.get(output, "meta")?;
    let overflow = js.get(&meta, "outputTruncated")?;
    if js.truthy(&overflow) {
        js.set(
            &overflow,
            "budget",
            &js.global_call("Number", &[js.get(&overflow, "budget")?])?,
        )?;
    }
    let merged = js.object()?;
    js.spread(&merged, js.get(result, "meta")?)?;
    js.spread(&merged, meta)?;
    let bounded = js.object()?;
    js.spread(&bounded, result.clone())?;
    js.set(&bounded, "content", &js.array(&blocks)?)?;
    js.set(&bounded, "meta", &merged)?;
    Ok(bounded)
}
