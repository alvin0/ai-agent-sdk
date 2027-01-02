use super::{capture_effects_with, from_host, scalar, session_config::hook, to_host};
use crate::composition::tool_source::SnapshotFailure;
use crate::js_glue::{Js, JsResult, session::freeze};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let sources = js.get(args, "0")?;
    let signal = js.get(args, "1")?;
    let logger = js.get(args, "2")?;
    let names = js.get(args, "3")?;
    let hooks = js.get(args, "4")?;
    let input = json!({"count": from_host(js, js.get(&sources, "length")?)?, "names": from_host(js, names)?});
    let mut capture = Capture {
        js,
        hooks,
        sources,
        signal,
        logger,
        operation: None,
        source: js.undefined(),
        raw: js.undefined(),
        tools: js.undefined(),
        retained: Vec::new(),
        references: Vec::new(),
    };
    let exception = js.get(&capture.hooks, "toolSourceError")?;
    let result = capture_effects_with::<J>(
        |host| crate::composition::dispatch("toolSourceSnapshots", &input, host),
        |kind, payload| capture.effect(kind, payload),
        |value| match to_host(js, value).and_then(|value| js.invoke(&exception, &js.undefined(), &[value])) {
            Ok(error) => js.throw(error),
            Err(error) => error,
        },
    );
    if let Err(error) = result {
        return capture.failure(error);
    }
    js.record(&[
        ("tools", freeze(js, js.array(&capture.retained)?)?),
        ("references", freeze(js, js.array(&capture.references)?)?),
    ])
    .and_then(|value| freeze(js, value))
}

struct Capture<J: Js> {
    js: J,
    hooks: J::Value,
    sources: J::Value,
    signal: J::Value,
    logger: J::Value,
    operation: Option<J::Value>,
    source: J::Value,
    raw: J::Value,
    tools: J::Value,
    retained: Vec<J::Value>,
    references: Vec<J::Value>,
}

impl<J: Js> Capture<J> {
    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        hook(self.js, &self.hooks, name, args)
    }

    fn effect(&mut self, kind: &str, input: Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "accept" => self.accept(to_host(js, &input)?),
            "catalogBytes" => self.bytes(),
            "catalog" => {
                let tools = self.hook("ownData", &[self.raw.clone(), js.string("tools")])?;
                self.tools = self.hook("captureToolDefinitions", &[tools])?;
                let read = js.function(move |[tool, _, _]| js.get(&tool, "name"))?;
                from_host(js, js.call(&self.tools, "map", &[read])?)
            }
            _ => self.read(&input),
        }
    }

    fn read(&mut self, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        self.source = js.get(&self.sources, &input.to_string())?;
        let fields = js.record(&[("toolSourceId", js.get(&self.source, "id")?)])?;
        let logger = js.call(&self.logger, "child", &[fields])?;
        let operation = self.hook(
            "beginCoreCapabilityOperation",
            &[logger.clone(), js.string("core-tool-source"), js.string("snapshot")],
        )?;
        let raw = self.acquire(&operation, logger)?;
        self.operation = Some(operation);
        self.raw = self.hook("objectValue", &[raw])?;
        let value = self.hook("ownData", &[self.raw.clone(), js.string("revision")])?;
        Ok(json!({"revision": scalar(js, value)?}))
    }

    fn acquire(&self, operation: &J::Value, logger: J::Value) -> JsResult<J> {
        let js = self.js;
        if let Err(failure) = SnapshotFailure::before(self.aborted()?) {
            js.call(operation, "abort", &[])?;
            return Err(js.throw(self.exception(failure.message(), js.string(failure.code()), js.undefined())?));
        }
        let args = js.record(&[("signal", self.signal.clone()), ("logger", logger)])?;
        let raw = js
            .call(&self.source, "snapshot", &[args])
            .or_else(|error| self.source_failure(operation, error))?;
        if !js.is_instance(&raw, &js.global_value("Promise")?)? {
            return Ok(raw);
        }
        js.call(&raw, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        let error = || {
            self.error(
                "Tool source snapshot must be synchronous",
                "SNAPSHOT_INVALID",
                js.undefined(),
            )
        };
        js.call(operation, "fail", &[error()?])?;
        Err(js.throw(error()?))
    }

    fn source_failure(&self, operation: &J::Value, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        if self.aborted()? {
            js.call(operation, "abort", &[])?;
        } else {
            js.call(operation, "fail", from_ref(&error))?;
        }
        let failure = SnapshotFailure::callback(self.aborted()?);
        Err(js.throw(self.exception(failure.message(), js.string(failure.code()), error)?))
    }

    fn accept(&mut self, revision: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let source_map = js.get(&self.hooks, "sourceOfTool")?;
        for tool in js.elements(&self.tools)? {
            js.call(&source_map, "set", &[tool.clone(), js.get(&self.source, "id")?])?;
            self.retained.push(tool);
        }
        self.references.push(freeze(
            js,
            js.record(&[("sourceId", js.get(&self.source, "id")?), ("revision", revision)])?,
        )?);
        if let Some(operation) = self.operation.as_ref() {
            js.call(operation, "success", &[])?;
        }
        self.operation = None;
        Ok(Value::Null)
    }

    fn bytes(&self) -> JsResult<J, Value> {
        let js = self.js;
        let project = js.function(move |[tool, _, _]| {
            let public = js.record(&[
                ("name", js.get(&tool, "name")?),
                ("description", js.get(&tool, "description")?),
                ("parameters", js.get(&tool, "parameters")?),
            ])?;
            js.copy_defined(&public, &tool, &["timeoutMs"])?;
            Ok(public)
        })?;
        let tools = js.call(&self.tools, "map", &[project])?;
        from_host(js, js.number(js.utf8_bytes(&js.stringify(tools)?).unwrap_or_default()))
    }

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.signal, "aborted")?))
    }

    fn failure(&self, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        if let Some(operation) = self.operation.as_ref() {
            js.call(operation, "fail", from_ref(&error))?;
        }
        let identity = self.hook("isCapabilityIdentityError", from_ref(&error))?;
        if js.truthy(&identity) || self.operation.is_none() {
            return Err(js.throw(error));
        }
        Err(js.throw(self.error("Tool source snapshot is invalid", "SNAPSHOT_INVALID", js.undefined())?))
    }

    fn error(&self, message: &str, code: &str, cause: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = js.get(&js.get(&self.hooks, "TOOL_SOURCE_ERROR_CODES")?, code)?;
        self.exception(message, value, cause)
    }
    fn exception(&self, message: &str, value: J::Value, cause: J::Value) -> JsResult<J> {
        let js = self.js;
        let ctor = js.get(&self.hooks, "AgentSdkError")?;
        let mut args = vec![js.string(message), value];
        if !js.is_undefined(&cause) {
            args.push(js.record(&[("cause", cause)])?);
        }
        js.construct(&ctor, &args)
    }
}
