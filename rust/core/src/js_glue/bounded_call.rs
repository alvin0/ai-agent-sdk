//! Capability calls bounded by an absolute monotonic deadline, a caller signal
//! and the runtime's own cancellation scope. The deadline policy is Rust's; the
//! host supplies the clock, the scope and the work.

use super::{Js, JsResult, promise::promise};

const MESSAGE: &str = "Capability operation did not complete";
const NAME: &str = "BoundaryFailure";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.elements(&js.get_static(args, "1")?)?;
    let at = |index: usize| input.get(index).cloned().unwrap_or_else(|| js.undefined());
    match operation.as_str() {
        "errorArgs" => error_args(js, &at(0)),
        "init" => {
            let error = at(0);
            js.set_static(&error, "reason", &at(1))?;
            js.set_static(&error, "name", &js.string(NAME))?;
            Ok(js.undefined())
        }
        "run" => run(js, js.get_static(args, "2")?, [at(0), at(1), at(2), at(3)]),
        _ => Err(js.error("TypeError", "Unknown bounded call operation")),
    }
}

/// The `Error` constructor arguments: the fixed message and, only when one
/// was given, the sanitized cause.
fn error_args<J: Js>(js: J, cause: &J::Value) -> JsResult<J> {
    if js.is_undefined(cause) {
        return js.array(&[js.string(MESSAGE)]);
    }
    js.array(&[js.string(MESSAGE), js.record(&[("cause", cause.clone())])?])
}

#[derive(Clone)]
struct Bounded<J: Js> {
    js: J,
    hooks: J::Value,
    resources: J::Value,
    caller: J::Value,
    options: J::Value,
    deadline: J::Value,
    /// Holds the cancellation scope once it is admitted.
    state: J::Value,
}

impl<J: Js> Bounded<J> {
    fn scope(&self) -> JsResult<J> {
        self.js.get_static(&self.state, "scope")
    }

    /// One step of the deadline policy, answering its clock and signal questions.
    fn step(&self, action: &str) -> JsResult<J> {
        let js = self.js;
        let this = self.clone();
        let effect = js.function(move |[kind, _, _]| this.effect(&kind))?;
        let hooks = self.hooks.clone();
        let rehydrate = js.function(move |[fault, _, _]| {
            let reason = js.get_static(&fault, "message")?;
            js.construct(&js.get_static(&hooks, NAME)?, &[reason])
        })?;
        let input = js.array(&[js.string(action), self.deadline.clone()])?;
        js.call(
            &self.hooks,
            "compositionPolicy",
            &[js.string("boundedDeadline"), input, effect, rehydrate],
        )
    }

    fn effect(&self, kind: &J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(kind).as_deref() {
            Some("clock") => {
                let now = js.call(&js.get_static(&self.resources, "platform")?, "monotonicNow", &[])?;
                js.call(&js.global_value("String")?, "call", &[js.undefined(), now])
            }
            Some("callerAborted") => {
                let aborted =
                    !js.nullish(&self.caller) && js.equal(&js.get_static(&self.caller, "aborted")?, &js.boolean(true));
                Ok(js.boolean(aborted))
            }
            Some("scopeAborted") => js.get_static(&js.get_static(&self.scope()?, "signal")?, "aborted"),
            _ => js.call(&self.scope()?, "cancel", &[]),
        }
    }

    fn failure(&self, reason: J::Value, cause: J::Value) -> JsResult<J> {
        let js = self.js;
        js.construct(&js.get_static(&self.hooks, NAME)?, &[reason, cause])
    }

    /// Reject with the policy's reason; only a plain failure keeps a sanitized cause.
    fn rejected(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = self.step("reason")?;
        let mut cause = js.undefined();
        if js.text(&reason).as_deref() == Some("failed") && !js.nullish(&self.options) {
            let sanitize = js.get_static(&self.options, "sanitizeFailure")?;
            if !js.nullish(&sanitize) {
                cause = js.call(&self.options, "sanitizeFailure", &[error])?;
            }
        }
        Err(js.throw(self.failure(reason, cause)?))
    }

    /// Rejects once the scope aborts; keeps the listener's release for cleanup.
    fn interrupted(&self) -> JsResult<J> {
        let js = self.js;
        let this = self.clone();
        let executor = js.function(move |[_, reject, _]| {
            let on_abort = this.on_abort(reject)?;
            let signal = js.get_static(&this.scope()?, "signal")?;
            let release = js.call(&this.resources, "onAbort", &[signal, on_abort])?;
            js.set_static(&this.state, "release", &release)?;
            Ok(js.undefined())
        })?;
        js.new_instance("Promise", &[executor])
    }

    fn on_abort(&self, reject: J::Value) -> JsResult<J> {
        let js = self.js;
        // The listener's release is reachable from state even after it runs.
        let data = js.array(&[
            self.hooks.clone(),
            self.resources.clone(),
            self.caller.clone(),
            self.options.clone(),
            self.deadline.clone(),
            self.state.clone(),
            reject,
        ])?;
        super::callback::callback_with(js, &data, |js, data, _| {
            let [hooks, resources, caller, options, deadline, state, reject] =
                js.read_slots(&data, ["0", "1", "2", "3", "4", "5", "6"])?;
            let this = Self {
                js,
                hooks,
                resources,
                caller,
                options,
                deadline,
                state,
            };
            let failure = this.failure(this.step("reason")?, js.undefined())?;
            js.invoke(&reject, &js.undefined(), &[failure])
        })
    }
}

fn run<J: Js>(js: J, hooks: J::Value, [resources, deadline_at, work, options]: [J::Value; 4]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let caller = if js.nullish(&options) {
            js.undefined()
        } else {
            js.get_static(&options, "caller")?
        };
        let deadline = js.call(&js.global_value("String")?, "call", &[js.undefined(), deadline_at])?;
        let state = js.object()?;
        let bounded = Bounded {
            js,
            hooks,
            resources,
            caller,
            options,
            deadline,
            state,
        };
        let admitted = bounded.step("admit")?;
        let signals = if js.is_undefined(&bounded.caller) {
            js.array(&[])?
        } else {
            js.array(std::slice::from_ref(&bounded.caller))?
        };
        let cancellation = js.call(&bounded.resources, "cancellation", &[signals, admitted])?;
        js.set_static(&bounded.state, "scope", &cancellation)?;
        js.set_static(&bounded.state, "release", &js.function(move |_| Ok(js.undefined()))?)?;
        let outcome = scope.wait_result(race(&bounded, work)).await;
        js.call(&bounded.state, "release", &[])?;
        js.call(&bounded.scope()?, "dispose", &[])?;
        outcome
    })
}

/// The work, checked against the deadline before and after it runs, raced
/// against the scope's abort.
fn race<J: Js>(bounded: &Bounded<J>, work: J::Value) -> JsResult<J> {
    let js = bounded.js;
    let interrupted = bounded.interrupted()?;
    let start = {
        let this = bounded.clone();
        js.function(move |_| {
            this.step("check")?;
            js.invoke(&work, &js.undefined(), &[js.get_static(&this.scope()?, "signal")?])
        })?
    };
    let finished = {
        let this = bounded.clone();
        js.function(move |[value, _, _]| {
            this.step("check")?;
            Ok(value)
        })?
    };
    let failed = {
        let this = bounded.clone();
        js.function(move |[error, _, _]| this.rejected(error))?
    };
    let promises = js.global_value("Promise")?;
    let task = js.call(&js.call(&promises, "resolve", &[])?, "then", &[start])?;
    let task = js.call(&task, "then", &[finished, failed])?;
    js.call(&promises, "race", &[js.array(&[task, interrupted])?])
}
