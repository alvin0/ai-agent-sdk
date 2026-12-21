mod delivery;
mod pending;
mod worker;

use super::{Js, JsResult};
use crate::js_glue::promise::{Scope, promise};

const PRODUCER: &str = "managed-team-settlement";

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let state = Settlements {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    let arg = js.get(&args, "2")?;
    match method.as_str() {
        "init" => state.init(arg),
        "resumeCaptured" => state.resume_captured(arg),
        "trackBatch" => state.track_batch(arg),
        "batchCoverage" => state.batch_coverage(arg),
        "pending" => {
            if !state.is_pending(&arg)? {
                state.queue(arg, js.undefined())?;
            }
            Ok(js.undefined())
        }
        "hasPending" => Ok(js.boolean(state.has_pending()?)),
        "isPending" => Ok(js.boolean(state.is_pending(&arg)?)),
        "dispose" => {
            js.invoke(&state.get("unsubscribe")?, &state.instance, &[])?;
            state.pending("clear", &[])?;
            Ok(js.undefined())
        }
        "deliveredRevision" => state.revision("managedDelivered"),
        "throwLeadFailure" => state.throw_lead_failure(),
        "resumeReports" => state.resume_reports(),
        "deferReports" => state.defer_reports(),
        "whenFlushed" => promise(js, |scope| state.when_flushed(scope, arg)),
        "notify" => promise(js, |scope| async move { scope.wait_result(state.notify(arg)).await }),
        "wakeForReport" => state.wake(arg),
        "flushReports" => state.flush(),
        _ => Err(js.error("TypeError", "Unknown managed settlement command")),
    }
}

#[derive(Clone)]
struct Settlements<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Settlements<J> {
    fn init(&self, host: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("host", &host)?;
        self.set("latestResponse", &js.undefined())?;
        self.set("leadFailure", &js.undefined())?;
        self.set("batchNotices", &js.new_instance("Set", &[])?)?;
        self.set("pendingReports", &js.new_instance("Map", &[])?)?;
        // Binding the instance in JavaScript keeps the subscription cycle visible to GC.
        let listener = self.bind(|state, [event, _]| state.on_event(event))?;
        self.set("unsubscribe", &self.team_call("subscribe", &[listener])?)?;
        Ok(js.undefined())
    }

    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.instance, name)
    }

    fn set(&self, name: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.instance, name, value)
    }

    fn host(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("host")?, name)
    }

    fn host_call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, name, args)
    }

    fn team_call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host("team")?, name, args)
    }

    fn helper(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn internal(&self) -> JsResult<J> {
        self.helper("teamInternals", &[self.host("team")?])
    }

    fn bind(&self, invoke: fn(Self, [J::Value; 2]) -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let callback = js.function(move |[instance, a, b]| {
            invoke(
                Self {
                    js,
                    instance,
                    hooks: hooks.clone(),
                },
                [a, b],
            )
        })?;
        js.call(&callback, "bind", &[js.undefined(), self.instance.clone()])
    }

    fn list(&self, iterable: J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        js.elements(&js.call(&js.global_value("Array")?, "from", &[iterable])?)
    }

    fn workers(&self) -> JsResult<J, Vec<J::Value>> {
        self.list(self.js.call(&self.host("workers")?, "values", &[])?)
    }

    fn revision(&self, op: &str) -> JsResult<J> {
        let js = self.js;
        self.helper(
            "applyManagedState",
            &[self.instance.clone(), js.record(&[("op", js.string(op))])?],
        )
    }

    fn worker_name(&self, worker: &J::Value) -> JsResult<J> {
        self.js.get(&self.js.get(worker, "request")?, "name")
    }

    fn active_status(&self, status: &J::Value) -> bool {
        let js = self.js;
        js.equal(status, &js.string("pending")) || js.equal(status, &js.string("running"))
    }

    fn throw_lead_failure(&self) -> JsResult<J> {
        let js = self.js;
        let failure = self.get("leadFailure")?;
        if js.is_undefined(&failure) {
            return Ok(js.undefined());
        }
        let message = delivery::concat(js, "Lead synthesis failed: ", failure)?;
        Err(js.throw(js.new_instance("Error", &[message])?))
    }
}
