mod job;

use super::{embedding_input, session_config::hook};
use crate::js_glue::{Js, JsResult, promise::adopt, session::freeze};
use job::Job;
pub(in crate::js_glue) use job::Job as RetryJob;
use serde_json::{Value, json};
use std::{cell::Cell, slice::from_ref};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let dispatcher = js.get_static(args, "0")?;
    let options = js.get_static(args, "1")?;
    let track = js.truthy(&js.get_static(args, "2")?);
    let hooks = js.get_static(args, "3")?;
    let policy = js.get_static(&options, "policy")?;
    let policy = if js.nullish(&policy) {
        hook(
            js,
            &hooks,
            "resolveRetryPolicy",
            &[js.undefined(), js.string("embedding.retryPolicy")],
        )?
    } else {
        policy
    };
    let mode = js.get_static(&policy, "mode")?;
    let signal = js.get_static(&options, "signal")?;
    embedding_input::policy(
        (js, &js.get_static(&hooks, "embeddingFault")?),
        "embeddingRetryOptions",
        &json!({"mode": super::scalar(js, mode)?, "signal": !js.is_undefined(&signal)}),
        |_, _| Ok(Value::Null),
    )?;
    let state = if track {
        hook(js, &hooks, "embeddingState", &[])?
    } else {
        js.undefined()
    };
    let objects = if track {
        js.new_instance("Map", &[])?
    } else {
        js.undefined()
    };
    let retry = Retry {
        js,
        dispatcher,
        options,
        policy,
        hooks,
        state,
        objects,
    };
    let dispatch = retry.bind(move |retry, [batch, request, context]| {
        if track {
            return adopt(js, || retry.dispatch(batch, request, context));
        }
        retry.dispatch(batch, request, context)
    })?;
    if !track {
        return Ok(dispatch);
    }
    ledger(js, &retry, dispatch)
}

fn ledger<J: Js>(js: J, retry: &Retry<J>, dispatch: J::Value) -> JsResult<J> {
    let state_of = retry.bind(move |retry, [batch, _, _]| {
        let key = js.global_call("String", &[batch])?;
        let id = retry.state("batchSlot", key)?;
        let value = js.call(&retry.objects, "get", &[id])?;
        if js.nullish(&value) {
            retry.constant("pending")
        } else {
            Ok(value)
        }
    })?;
    let states = retry.bind(move |retry, _| {
        let slots = retry.state("batchSlots", js.undefined())?;
        let objects = retry.objects;
        let mut rows = Vec::new();
        for row in js.elements(&slots)? {
            let index = js.global_call("Number", &[js.get_static(&row, "0")?])?;
            let value = js.call_static(&objects, "get", &[js.get_static(&row, "1")?])?;
            rows.push(js.array(&[index, value])?);
        }
        js.new_instance("Map", &[js.array(&rows)?])
    })?;
    js.record_static(&[("dispatch", dispatch), ("stateOf", state_of), ("states", states)])
}

#[derive(Clone)]
struct Retry<J: Js> {
    js: J,
    dispatcher: J::Value,
    options: J::Value,
    policy: J::Value,
    hooks: J::Value,
    state: J::Value,
    objects: J::Value,
}

impl<J: Js> Retry<J> {
    fn bind(&self, invoke: impl Fn(Self, [J::Value; 3]) -> JsResult<J> + 'static) -> JsResult<J> {
        let js = self.js;
        let slots = [
            self.dispatcher.clone(),
            self.options.clone(),
            self.policy.clone(),
            self.state.clone(),
            self.objects.clone(),
        ];
        js.bind_slots(&self.hooks, &slots, move |js, hooks, args| {
            let [dispatcher, options, policy, state, objects, input @ ..] = args else {
                return Err(js.error("TypeError", "Missing retry capabilities"));
            };
            let retry = Self {
                js,
                hooks,
                dispatcher: dispatcher.clone(),
                options: options.clone(),
                policy: policy.clone(),
                state: state.clone(),
                objects: objects.clone(),
            };
            invoke(
                retry,
                std::array::from_fn(|i| input.get(i).cloned().unwrap_or_else(|| js.undefined())),
            )
        })
    }

    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        hook(self.js, &self.hooks, key, args)
    }

    fn constant(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.hooks, key)
    }

    fn state(&self, operation: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        if js.is_undefined(&state) {
            return Ok(js.undefined());
        }
        js.invoke(&state, &js.undefined(), &[js.string(operation), value])
    }

    fn save(&self, operation: &str, id: &J::Value, state: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(id) {
            js.call(&self.objects, "set", &[id.clone(), state.clone()])?;
            self.state(operation, id.clone())?;
        }
        Ok(())
    }

    fn dispatch(&self, batch: J::Value, request: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = self.options.clone();
        let context = if js.is_undefined(&context) {
            js.get_static(&options, "context")?
        } else {
            context
        };
        let (id, succeeded) = if js.is_undefined(&self.state) {
            (js.undefined(), false)
        } else {
            let key = js.global_call("String", from_ref(&batch))?;
            let id = self.state("batchReserve", key)?;
            let succeeded = js.truthy(&self.state("batchSucceeded", id.clone())?);
            (id, succeeded)
        };
        let item_indexes = freeze(
            js,
            if succeeded {
                js.array(&[])?
            } else {
                self.hook("captureRequestIndexes", from_ref(&request))?
            },
        )?;
        let supplied = js.get_static(&options, "signal")?;
        let signal = if js.nullish(&supplied) {
            js.get_static(&request, "signal")?
        } else {
            supplied
        };
        let composed = js.is_undefined(&id);
        let job = Job {
            js,
            retry: self.clone(),
            id,
            request,
            batch,
            context,
            signal,
            indexes: item_indexes,
            first_failure: None,
            track: Default::default(),
            dispatch: Default::default(),
            reply: Default::default(),
        };
        if composed
            && !succeeded
            && !aborted(js, &job.signal)?
            && js.equal(&job.signal, &js.get_static(&job.request, "signal")?)
        {
            return job.first();
        }
        self.run(job, succeeded)
    }

    fn run(&self, job: Job<J>, succeeded: bool) -> JsResult<J> {
        let js = self.js;
        let host = self.hook("createRustHost", &[js.object()?])?;
        let task = job.task(succeeded)?;
        let pending = crate::js_glue::executor::run_retry(js, task, (host, job.signal.clone()), job.clone())?;
        let slot = Cell::new(Some(job));
        let complete = js.function(move |[result, _, _]| {
            let Some(job) = slot.take() else {
                return Ok(js.undefined());
            };
            job.complete(result)
        })?;
        js.call_static(&pending, "then", &[complete])
    }
}

fn aborted<J: Js>(js: J, signal: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&js.opt_get_static(signal, "aborted")?, &js.boolean(true)))
}

fn wire_number<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.numeric(&value).is_some_and(f64::is_finite) {
        Ok(value)
    } else {
        js.global_call("String", &[value])
    }
}
