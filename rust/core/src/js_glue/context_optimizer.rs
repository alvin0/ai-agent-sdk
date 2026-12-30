use super::{
    Js, JsResult,
    agent::overlay,
    callback::bind_callback,
    context_observations, iterable,
    promise::{Scope, promise},
    session::freeze,
    sync_policy,
};
use serde_json::Value;

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get_static(args, "1")?;
    let config = js.call_static(&hooks, "optimizerConfig", &[js.get_static(args, "0")?])?;
    let metrics = js.object()?;
    for field in [
        "packedObservations",
        "verifiedReductions",
        "rejectedReductions",
        "compactedMilestones",
        "skippedMilestones",
        "estimatedTokensSaved",
    ] {
        js.set(&metrics, field, &js.number(0.0))?;
    }
    let retrieval = js.call_static(&hooks, "readSpillTool", &[js.get_static(&config, "store")?])?;
    let state = js.record(&[
        ("config", config.clone()),
        ("metrics", metrics.clone()),
        ("hooks", hooks.clone()),
        ("ids", js.new_instance("Set", &[])?),
        ("lifetime", js.new_instance("AbortController", &[])?),
        ("disposed", js.boolean(false)),
        ("active", js.boolean(false)),
    ])?;
    let disposed = bind_callback(js, &state, move |[state, _, _]| js.get_static(&state, "disposed"))?;
    let observations = js.construct(
        &js.get_static(&hooks, "ObservationProjector")?,
        &[
            config.clone(),
            metrics.clone(),
            disposed.clone(),
            js.get_static(&retrieval, "name")?,
        ],
    )?;
    let milestones = js.construct(
        &js.get_static(&hooks, "MilestoneProjector")?,
        &[js.get_static(&config, "archive")?, metrics, disposed],
    )?;
    js.set(&state, "observations", &observations)?;
    js.set(&state, "milestones", &milestones)?;
    let before = bind_callback(js, &state, move |[state, context, _]| {
        let optimizer = Optimizer { js, state };
        promise(js, |scope| async move { optimizer.before_step(&scope, context).await })
    })?;
    let checkpoint = bind_callback(js, &state, move |[state, context, _]| {
        Optimizer { js, state }.checkpoint(&context)
    })?;
    let optimizer_hooks = freeze(js, js.record(&[("beforeStep", before), ("checkpoint", checkpoint)])?)?;
    js.set(&state, "turnHooks", &optimizer_hooks)?;
    let output = js.record(&[("hooks", optimizer_hooks), ("retrievalTool", retrieval)])?;
    for method in ["completeMilestone", "wrapHooks", "metrics", "dispose"] {
        let callback = bind_callback(js, &state, move |[state, value, _]| {
            Optimizer { js, state }.method(method, value)
        })?;
        js.define(&output, method, &callback)?;
    }
    freeze(js, output)
}

struct Optimizer<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Optimizer<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn set(&self, key: &'static str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn disposed(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.get("disposed")?))
    }

    fn method(&self, method: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match method {
            "completeMilestone" => self.complete(value),
            "wrapHooks" => self.wrap(value),
            "metrics" => freeze(js, overlay(js, self.get("metrics")?, &[])?),
            "dispose" => self.dispose(),
            _ => Err(js.error("TypeError", "Unknown context optimizer operation")),
        }
    }

    async fn before_step(&self, scope: &Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record(&[
            ("disposed", self.get("disposed")?),
            ("active", self.get("active")?),
            ("scope", self.get("scope")?),
        ])?;
        let admission = sync_policy::agent(js, "optimizerBegin", &sync_policy::encode(js, state)?, |_, _| {
            let rows = js.get_static(&js.get_static(&context, "snapshot")?, "entries")?;
            let has_message =
                js.function(move |[row, _, _]| Ok(js.boolean(js.has(&js.get_static(&row, "event")?, "message")?)))?;
            let row = js.call_static(&rows, "find", &[has_message])?;
            if js.is_undefined(&row) {
                return Ok(Value::Null);
            }
            let event = js.get_static(&row, "event")?;
            if !js.has(&event, "message")? {
                return Ok(Value::Null);
            }
            let id = js.get_static(&js.get_static(&js.get_static(&row, "event")?, "message")?, "id")?;
            sync_policy::encode(js, js.global_call("String", &[id])?)
        })?;
        match admission.get("kind").and_then(Value::as_str) {
            Some("disposed") => return proceed(js, js.get_static(&context, "messages")?),
            Some("reject") => return sync_policy::decode(js, admission),
            _ => {}
        }
        let scope_id = admission.get("scope").filter(|value| !value.is_null());
        self.set(
            "scope",
            match scope_id {
                Some(value) => sync_policy::decode(js, value.clone())?,
                None => js.undefined(),
            },
        )?;
        self.set("active", js.boolean(true))?;
        let result = self.prepare(scope, context).await;
        if let Err(error) = result {
            let error = js.caught(error)?;
            self.set("active", js.boolean(false))?;
            return Err(js.throw(error));
        }
        self.set("active", js.boolean(false))?;
        result
    }

    async fn prepare(&self, scope: &Scope<J>, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let copied = overlay(js, context.clone(), &[])?;
        let signal = js.combine_abort_signals(&[
            js.get_static(&context, "signal")?,
            js.get_static(&self.get("lifetime")?, "signal")?,
        ])?;
        js.set(&copied, "signal", &signal)?;
        let context = copied;
        let observations = self.get("observations")?;
        let source = &context;
        let observed = scope.wait_result(js.call_static(&observations, "project", std::slice::from_ref(source)));
        let Some(messages) = crate::memory::optimizer_policy::prepare(
            observed,
            |messages| async move {
                let milestones = self.get("milestones")?;
                let next = overlay(js, source.clone(), &[("messages", messages)])?;
                scope
                    .wait_result(js.call_static(&milestones, "project", &[next, js.get_static(source, "messages")?]))
                    .await
            },
            || self.disposed(),
            || js.call_static(&signal, "throwIfAborted", &[]).map(drop),
        )
        .await?
        else {
            return proceed(js, js.get_static(&context, "messages")?);
        };
        let before = self.cost(&js.get_static(&context, "messages")?)?;
        let after = self.cost(&messages)?;
        let metrics = self.get("metrics")?;
        let prior = number(js, &js.get_static(&metrics, "estimatedTokensSaved")?);
        js.set(
            &metrics,
            "estimatedTokensSaved",
            &js.number(prior + (before - after).max(0.0)),
        )?;
        proceed(js, freeze(js, messages)?)
    }

    fn cost(&self, messages: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let mut sum = 0.0;
        iterable::for_each(js, messages, |message| {
            sum += number(js, &js.call_static(&hooks, "estimateMessageTokens", &[message])?);
            Ok(())
        })?;
        Ok(sum)
    }

    fn checkpoint(&self, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.disposed()? || !js.equal(&js.get_static(context, "kind")?, &js.string("before-model-request")) {
            return Ok(js.undefined());
        }
        let messages = js.get_static(&js.get_static(context, "request")?, "messages")?;
        if js.nullish(&messages) {
            return Ok(js.undefined());
        }
        let records = js.get_static(&self.get("observations")?, "observations")?;
        iterable::for_each(js, &messages, |message| {
            let content = js.get_static(&message, "content")?;
            iterable::for_each(js, &content, |block| exposure(js, &records, &message, &block))
        })?;
        Ok(js.undefined())
    }

    fn complete(&self, milestone: J::Value) -> JsResult<J> {
        let js = self.js;
        let ids = self.get("ids")?;
        let duplicate = js.call_static(&ids, "has", &[js.get_static(&milestone, "id")?])?;
        let copy = overlay(js, milestone.clone(), &[])?;
        let cost = js.get_static(&milestone, "historyTokenCost")?;
        let cost = if js.nullish(&cost) {
            js.undefined()
        } else {
            let cost = js.get_static(&milestone, "historyTokenCost")?;
            if js.numeric(&cost).is_some_and(f64::is_finite) {
                js.get_static(&milestone, "historyTokenCost")?
            } else {
                js.boolean(false)
            }
        };
        js.set(&copy, "historyTokenCost", &cost)?;
        let input = js.record(&[
            ("disposed", self.get("disposed")?),
            ("size", js.get_static(&ids, "size")?),
            ("max", js.get_static(&self.get("config")?, "maxMilestones")?),
            ("duplicate", duplicate),
            ("milestone", copy),
        ])?;
        sync_policy::agent(js, "optimizerMilestone", &sync_policy::encode(js, input)?, |_, _| {
            Ok(Value::Null)
        })?;
        js.call_static(&ids, "add", &[js.get_static(&milestone, "id")?])?;
        let pending = js.get_static(&self.get("milestones")?, "pending")?;
        js.call_static(&pending, "push", &[freeze(js, overlay(js, milestone, &[])?)?])?;
        Ok(js.undefined())
    }

    fn wrap(&self, application: J::Value) -> JsResult<J> {
        let js = self.js;
        let application = if js.is_undefined(&application) {
            js.object()?
        } else {
            application
        };
        let hooks = self.get("turnHooks")?;
        let data = js.record(&[("application", application.clone()), ("hooks", hooks)])?;
        let result = overlay(js, application, &[])?;
        for key in ["beforeStep", "checkpoint"] {
            js.set(&result, key, &wrap_hook(js, &data, key)?)?;
        }
        Ok(result)
    }

    fn dispose(&self) -> JsResult<J> {
        let js = self.js;
        self.set("disposed", js.boolean(true))?;
        let error = js.new_instance("Error", &[js.string("Context optimizer disposed")])?;
        js.call_static(&self.get("lifetime")?, "abort", &[error])?;
        js.call_static(
            &js.get_static(&self.get("observations")?, "observations")?,
            "clear",
            &[],
        )?;
        let milestones = self.get("milestones")?;
        for name in ["pending", "completed"] {
            js.set(&js.get_static(&milestones, name)?, "length", &js.number(0.0))?;
        }
        js.call_static(&self.get("ids")?, "clear", &[])
    }
}

fn wrap_hook<J: Js>(js: J, data: &J::Value, key: &'static str) -> JsResult<J> {
    bind_callback(js, data, move |[data, context, _]| {
        promise(
            js,
            |scope| async move { wrapped(js, &scope, &data, (key, context)).await },
        )
    })
}

async fn wrapped<J: Js>(
    js: J,
    scope: &Scope<J>,
    data: &J::Value,
    (key, context): (&'static str, J::Value),
) -> JsResult<J> {
    let application = js.get_static(data, "application")?;
    let decision = scope
        .wait_result(js.opt_call(&application, key, std::slice::from_ref(&context)))
        .await?;
    let hooks = js.get_static(data, "hooks")?;
    crate::memory::optimizer_policy::after_application(
        Ok(decision),
        |answer| Ok(key != "checkpoint" && js.equal(&js.opt_get_static(answer, "kind")?, &js.string("reject"))),
        |decision| async move {
            if key == "checkpoint" {
                scope.wait_result(js.call_static(&hooks, key, &[context])).await?;
                return Ok(js.undefined());
            }

            let next = overlay(js, context.clone(), &[])?;
            let messages = js.opt_get_static(&decision, "messages")?;
            let messages = if js.nullish(&messages) {
                js.get_static(&context, "messages")?
            } else {
                messages
            };
            js.set(&next, "messages", &messages)?;
            let optimized = scope.wait_result(js.call_static(&hooks, key, &[next])).await?;
            let result = overlay(js, optimized, &[])?;
            if !js.is_undefined(&js.opt_get_static(&decision, "prepend")?) {
                js.set(&result, "prepend", &js.get_static(&decision, "prepend")?)?;
            }
            Ok(result)
        },
    )
    .await
}

fn exposure<J: Js>(js: J, records: &J::Value, message: &J::Value, block: &J::Value) -> JsResult<J, ()> {
    if !js.equal(&js.get_static(block, "type")?, &js.string("tool-result")) {
        return Ok(());
    }
    let content = js.get_static(block, "content")?;
    let mut index = 0_u32;
    while f64::from(index) < number(js, &js.get_static(&content, "length")?) {
        if js.indexed(&content, index)?.is_some() {
            let id = js.get_static(block, "toolCallId")?;
            let key = context_observations::key(js, message, &id, &index.to_string())?;
            let record = js.call_static(records, "get", &[key])?;
            if !js.is_undefined(&record) {
                let previous = js.get_static(&record, "exposures")?;
                js.set(&record, "exposures", &js.number(number(js, &previous) + 1.0))?;
            }
        }
        index += 1;
    }
    Ok(())
}

fn proceed<J: Js>(js: J, messages: J::Value) -> JsResult<J> {
    js.record(&[("kind", js.string("proceed")), ("messages", messages)])
}

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}
