use super::{Js, JsResult, overlay};
use crate::{
    agent_loop::schedule_policy,
    io::bridge::policy::Fault,
    js_glue::{
        Type,
        callback::bind_callback,
        promise::{Scope, promise},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    if js.equal(&js.get(args, "2")?, &js.boolean(true)) {
        return immutable(js, &hooks, options);
    }
    let internal = js.get(args, "1")?;
    promise(js, |scope| async move {
        let schedule = Schedule::open(js, options, internal, hooks)?;
        schedule.run(&scope).await
    })
}

fn immutable<J: Js>(js: J, hooks: &J::Value, call: J::Value) -> JsResult<J> {
    let valid = schedule_policy::valid_call_identity(|field| -> JsResult<J, bool> {
        if js.type_of(&js.get(&call, field)?) != Type::String {
            return Ok(false);
        }
        Ok(field == "rawArguments" || js.truthy(&js.get(&call, field)?))
    })?;
    if !valid {
        return Err(js.error("TypeError", schedule_policy::INVALID_CALL_IDENTITY));
    }
    js.call(hooks, "detachedFrozen", &[call])
}

fn settings<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let mut error = None;
    let result = schedule_policy::settings(&mut |key, fallback| {
        let read = || {
            let value = js.get(options, if key == "hasDuration" { "maxDurationMs" } else { key })?;
            Ok(if key == "hasDuration" {
                json!(!js.is_undefined(&value))
            } else if js.nullish(&value) {
                fallback
            } else {
                let encoded = js.stringify(value)?;
                serde_json::from_str(&js.text(&encoded).unwrap_or_default()).unwrap_or(Value::Null)
            })
        };
        read().map_err(|thrown| {
            error = Some(thrown);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Tool schedule setting read failed")
            }
        })
    });
    let data = result.map_err(|fault| error.unwrap_or_else(|| js.error(fault.name, &fault.message)))?;
    js.parse(js.string(&data.to_string()))
}

#[derive(Clone, Copy)]
enum ScheduleEffect {
    Prepare,
    Exclusive,
    BeginSegment,
    Start,
    CommitSegment,
    BeginDraining,
}

const SCHEDULE_EFFECTS: [(&str, ScheduleEffect); 6] = [
    ("prepare", ScheduleEffect::Prepare),
    ("exclusive", ScheduleEffect::Exclusive),
    ("beginSegment", ScheduleEffect::BeginSegment),
    ("start", ScheduleEffect::Start),
    ("commitSegment", ScheduleEffect::CommitSegment),
    ("beginDraining", ScheduleEffect::BeginDraining),
];

struct Schedule<J: Js> {
    js: J,
    state: J::Value,
    segment: RefCell<Vec<J::Value>>,
}

impl<J: Js> Schedule<J> {
    fn open(js: J, options: J::Value, internal: J::Value, hooks: J::Value) -> JsResult<J, Self> {
        let settings = settings(js, &options)?;
        let admission_limit = js.get(&internal, "admissionLimit")?;
        let admission_limit = if js.nullish(&admission_limit) {
            js.get(&options, "dispatchLimit")?
        } else {
            admission_limit
        };
        let admission_limit = if js.nullish(&admission_limit) {
            js.get(&js.get(&options, "calls")?, "length")?
        } else {
            admission_limit
        };
        let programs = js.call(&hooks, "validPrograms", &[js.get(&internal, "programs")?])?;
        let admission = js.call(&hooks, "createToolAdmission", &[admission_limit])?;
        let duration = js.get(&settings, "maxDurationMs")?;
        let catalog = js.get(&internal, "programCatalog")?;
        let step = overlay(
            js,
            settings,
            &[
                (
                    "maxDurationMs",
                    if js.nullish(&duration) {
                        js.undefined()
                    } else {
                        duration
                    },
                ),
                ("admission", admission),
                (
                    "programCatalog",
                    if js.nullish(&catalog) {
                        js.get(&options, "catalog")?
                    } else {
                        catalog
                    },
                ),
                ("programs", programs),
                ("programResults", js.get(&internal, "programResults")?),
            ],
        )?;
        let state = js.record(&[
            ("options", options),
            ("internal", internal),
            ("hooks", hooks),
            ("step", step),
        ])?;
        Ok(Self {
            js,
            state,
            segment: RefCell::default(),
        })
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("hooks")?, key, args)
    }

    /// `runRustTask(toolParallel(JSON.stringify(input)), createRustHost({ callbacks }), options)`.
    fn schedule_task(&self, [input, callbacks, options]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        let runtime = self.hook("requireToolRuntime", &[])?;
        let json = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
        let task = js.call(&runtime, "toolParallel", &[json])?;
        let host = self.hook("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        self.hook("runRustTask", &[task, host, options])
    }

    async fn run(self, scope: &Scope<J>) -> JsResult<J> {
        let this = Rc::new(self);
        let js = this.js;
        let result = this.schedule(scope).await.map_err(|error| js.caught(error));
        js.call(&js.get(&this.get("step")?, "admission")?, "close", &[])?;
        result.map_err(|error| match error {
            Ok(error) => js.throw(error),
            Err(error) => error,
        })
    }

    async fn schedule(self: &Rc<Self>, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let freeze_call = js.function(move |[call, _, _]| immutable(js, &hooks, call))?;
        let object = js.global_value("Object")?;
        let options = self.get("options")?;
        let calls = js.call(&js.get(&options, "calls")?, "map", &[freeze_call])?;
        let calls = js.call(&object, "freeze", &[calls])?;
        self.set("calls", &calls)?;
        for key in ["results", "conclusions"] {
            self.set(key, &js.array(&[])?)?;
        }
        self.set("controller", &js.new_instance("AbortController", &[])?)?;
        let callbacks = js.new_instance("Map", &[])?;
        for (name, effect) in SCHEDULE_EFFECTS {
            let weak = Rc::downgrade(self);
            let handler = js.function(move |[value, _, _]| {
                let schedule = weak
                    .upgrade()
                    .ok_or_else(|| js.error("Error", "Tool schedule has closed"))?;
                schedule.effect(effect, value)
            })?;
            js.call(&callbacks, "set", &[js.string(name), handler])?;
        }
        let capture = bind_callback(js, &self.state, move |[state, name, error]| {
            if !js.equal(&name, &js.string("commitSegment")) {
                js.set(&state, "failure", &error)?;
            }
            Ok(js.boolean(false))
        })?;
        let bridge = js.record(&[("opaqueErrors", js.boolean(true)), ("captureCallbackError", capture)])?;
        let input = js.record(&[
            ("phase", js.string("schedule")),
            ("total", js.get(&calls, "length")?),
            ("limit", js.get(&self.get("step")?, "maxParallel")?),
            ("drainInRust", js.boolean(true)),
            ("batchCommit", js.boolean(true)),
        ])?;
        let result = scope
            .wait_result(self.schedule_task([input, callbacks, bridge]))
            .await?;
        self.outcome(&result)
    }

    fn outcome(&self, result: &J::Value) -> JsResult<J> {
        let js = self.js;
        let conclusion = js.get(result, "conclusion")?;
        let tool = if js.type_of(&conclusion) == Type::Null {
            js.undefined()
        } else {
            js.call(
                &js.global_value("Reflect")?,
                "get",
                &[self.get("conclusions")?, conclusion],
            )?
        };
        let frozen = js.call(&js.global_value("Object")?, "freeze", &[self.get("results")?])?;
        let output = js.record(&[("results", frozen), ("concluded", js.boolean(!js.is_undefined(&tool)))])?;
        if !js.is_undefined(&tool) {
            js.define(&output, "concludedBy", &tool)?;
        }
        js.define(&output, "dispatched", &js.get(result, "dispatched")?)?;
        js.define(&output, "declined", &js.get(result, "declined")?)?;
        js.define(
            &output,
            "budgeted",
            &js.get(&js.get(&self.get("step")?, "admission")?, "budgeted")?,
        )?;
        Ok(output)
    }

    fn effect(self: Rc<Self>, action: ScheduleEffect, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match action {
            ScheduleEffect::Prepare => self.prepare(value),
            ScheduleEffect::BeginSegment => {
                self.segment.borrow_mut().clear();
                let controller = js.new_instance("AbortController", &[])?;
                self.set("controller", &controller)?;
                let options = self.get("options")?;
                let signal =
                    js.combine_abort_signals(&[js.get(&options, "signal")?, js.get(&controller, "signal")?])?;
                self.set("segmentOptions", &overlay(js, options, &[("signal", signal)])?)?;
                Ok(js.undefined())
            }
            ScheduleEffect::BeginDraining => {
                js.call(&self.get("controller")?, "abort", &[self.get("failure")?])?;
                let count = u32::try_from(self.segment.borrow().len())
                    .map_err(|_| js.error("RangeError", "Too many scheduled tool slots"))?;
                Ok(js.number(f64::from(count)))
            }
            ScheduleEffect::CommitSegment => {
                promise(js, |scope| async move { self.commit_segment(&scope, &value).await })
            }
            ScheduleEffect::Exclusive | ScheduleEffect::Start => {
                let exclusive = matches!(action, ScheduleEffect::Exclusive);
                promise(js, |scope| async move { self.slot_effect(&scope, exclusive).await })
            }
        }
    }

    fn prepare(&self, index: J::Value) -> JsResult<J> {
        let js = self.js;
        let call = js.call(&js.global_value("Reflect")?, "get", &[self.get("calls")?, index])?;
        if js.is_undefined(&call) {
            return Ok(js.null());
        }
        let options = self.get("segmentOptions")?;
        let options = if js.nullish(&options) {
            self.get("options")?
        } else {
            options
        };
        let input = js.record(&[
            ("publicErrorsOnly", js.get(&options, "publicErrorsOnly")?),
            ("catalog", js.get(&options, "catalog")?),
            ("call", call),
            ("position", js.get(&options, "position")?),
            ("signal", js.get(&options, "signal")?),
        ])?;
        for key in ["logger", "interceptors", "approvals"] {
            if !js.is_undefined(&js.get(&options, key)?) {
                js.define(&input, key, &js.get(&options, key)?)?;
            }
        }
        let prepared = self.hook("prepareToolCall", &[input])?;
        self.set("prepared", &prepared)?;
        self.hook("scheduleMode", &[js.get(&prepared, "mode")?])
    }

    async fn commit_segment(&self, scope: &Scope<J>, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let slots = self.segment.take();
        let count = u32::try_from(slots.len()).map_err(|_| js.error("RangeError", "Too many scheduled tool slots"))?;
        if js.numeric(value) != Some(f64::from(count)) {
            return Err(js.error("TypeError", "Invalid scheduled tool commit count"));
        }
        self.set("segmentOptions", &js.undefined())?;
        let mut summaries = Vec::with_capacity(slots.len());
        let mut first_error = None;
        for slot in slots {
            match self.record_slot(scope, &slot, "commit").await {
                Ok(summary) => summaries.push(summary),
                Err(error) => {
                    let original = js.caught(error)?;
                    let result = js
                        .call(&self.get("controller")?, "abort", std::slice::from_ref(&original))
                        .map_or_else(|error| error, |_| js.throw(original));
                    first_error.get_or_insert(result);
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => js.array(&summaries),
        }
    }

    async fn slot_effect(&self, scope: &Scope<J>, exclusive: bool) -> JsResult<J> {
        let js = self.js;
        let options = self.get(if exclusive { "options" } else { "segmentOptions" })?;
        let slot = js.construct(
            &js.get(&self.get("hooks")?, "ScheduledToolHost")?,
            &[
                options,
                self.get("prepared")?,
                self.get("step")?,
                self.get("internal")?,
                js.boolean(exclusive),
            ],
        )?;
        if exclusive {
            let result = self
                .record_slot(scope, &slot, "exclusive")
                .await
                .map_err(|error| js.caught(error));
            js.call(&slot, "close", &[])?;
            return match result {
                Ok(value) => Ok(value),
                Err(error) => Err(js.throw(error?)),
            };
        }
        scope
            .wait_result(js.call(&slot, "drive", &[js.string("start")]))
            .await?;
        self.segment.borrow_mut().push(slot);
        Ok(js.undefined())
    }

    async fn record_slot(&self, scope: &Scope<J>, slot: &J::Value, phase: &str) -> JsResult<J> {
        let js = self.js;
        let event = scope.wait_result(js.call(slot, "drive", &[js.string(phase)])).await?;
        let result = js.get(&event, "result")?;
        let summary = js.get(&event, "summary")?;
        let conclusion = js.get(&event, "concludedBy")?;
        js.call(&self.get("results")?, "push", &[result])?;
        js.call(&self.get("conclusions")?, "push", &[conclusion])?;
        Ok(summary)
    }
}
