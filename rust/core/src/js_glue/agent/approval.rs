use super::{Js, JsResult, overlay};
use crate::{
    js_glue::{
        callback::{call_void, callback_with},
        promise::{Deferred, Scope, promise, settle},
    },
    permission::{ApprovalPolicy, approval_policy},
    tool::{approval, definition::positive_safe_integer},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let value = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("request") => {
            let copied = overlay(js, value.clone(), &[])?;
            js.set(&copied, "approvalRequestId", &js.call(&hooks, "systemRandomId", &[])?)?;
            js.set(&copied, "providerCallId", &js.get(&value, "callId")?)?;
            let request = js.call(&hooks, "detachedFrozen", &[copied])?;
            js.call(&issued(js, &hooks)?, "add", std::slice::from_ref(&request))?;
            Ok(request)
        }
        Some("fixed") => {
            let request = callback_with(js, &value, |js, value, _| {
                js.call(&js.global_value("Promise")?, "resolve", &[value])
            })?;
            js.record(&[("request", request)])
        }
        Some("interactive") => interactive(js, &value, &hooks, BrokerKind::Approval),
        Some("persist") => persistent(js, &value, &js.get(args, "2")?),
        _ => Err(js.error("TypeError", "Unknown approval broker operation")),
    }
}

fn issued<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let issued = js.get(hooks, "issued")?;
    if !js.is_undefined(&issued) {
        return Ok(issued);
    }
    let issued = js.new_instance("WeakSet", &[])?;
    js.set(hooks, "issued", &issued)?;
    Ok(issued)
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum BrokerKind {
    Approval,
    UserInput,
}

impl BrokerKind {
    fn label(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::UserInput => "user-input",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Approval => "approvalRequestId",
            Self::UserInput => "requestId",
        }
    }
}

pub(super) fn interactive<J: Js>(js: J, options: &J::Value, hooks: &J::Value, kind: BrokerKind) -> JsResult<J> {
    let value = js.get(options, "maxPending")?;
    let value = if js.nullish(&value) { js.number(1_024.0) } else { value };
    let max = js
        .numeric(&value)
        .filter(|value| positive_safe_integer(*value))
        .ok_or_else(|| {
            js.error(
                "RangeError",
                &format!("{} maxPending must be a positive safe integer", kind.label()),
            )
        })?;
    let state = js.record(&[
        ("max", js.number(max)),
        (
            "issued",
            if kind == BrokerKind::Approval {
                issued(js, hooks)?
            } else {
                js.undefined()
            },
        ),
        ("detach", js.get(hooks, "detachedFrozen")?),
        ("waiters", js.new_instance("Map", &[])?),
        ("listeners", js.new_instance("Set", &[])?),
    ])?;
    let broker = js.object()?;
    for name in [
        "request",
        "pending",
        "onRequest",
        "resolve",
        "abortRun",
        "abortSession",
        "abortAll",
    ] {
        if kind == BrokerKind::UserInput && matches!(name, "abortRun" | "abortSession") {
            continue;
        }
        let method = js.function(move |[state, value, extra]| {
            let broker = Broker::new(js, state, kind)?;
            match name {
                "request" => broker.request(value, extra),
                "pending" => broker.pending(),
                "onRequest" => broker.subscribe(value),
                "resolve" => broker.resolve(&value, extra),
                "abortRun" => broker.abort(Some(("runId", value))),
                "abortSession" => broker.abort(Some(("conversationId", value))),
                _ => broker.abort(None),
            }
        })?;
        let bound = js.call(&method, "bind", &[js.undefined(), state.clone()])?;
        js.set(&broker, name, &bound)?;
    }
    Ok(broker)
}

struct Broker<J: Js> {
    js: J,
    state: J::Value,
    waiters: J::Value,
    kind: BrokerKind,
}

impl<J: Js> Broker<J> {
    fn new(js: J, state: J::Value, kind: BrokerKind) -> JsResult<J, Self> {
        let waiters = js.get(&state, "waiters")?;
        Ok(Self {
            js,
            state,
            waiters,
            kind,
        })
    }

    fn request(&self, request: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let fresh = if self.kind == BrokerKind::Approval {
            js.truthy(&js.call(
                &js.get(&self.state, "issued")?,
                "delete",
                std::slice::from_ref(&request),
            )?)
        } else {
            true
        };
        let max = count(js, js.get(&self.state, "max")?);
        let admission = approval::admit::<J::Error>(
            (fresh, max),
            || Ok(js.equal(&js.opt_get(&signal, "aborted")?, &js.boolean(true))),
            || {
                let id = js.get(&request, self.kind.id())?;
                let exists = js.call(&self.waiters, "has", std::slice::from_ref(&id))?;
                Ok(js.truthy(&exists).then(|| js.text(&id).unwrap_or_default()))
            },
            || Ok(count(js, js.get(&self.waiters, "size")?)),
        )?;
        match admission {
            Ok(true) => self.park(request, signal),
            Ok(false) => js.call(&js.global_value("Promise")?, "resolve", &[js.string("abort")]),
            Err(error) => {
                let error = js.new_instance("Error", &[js.string(&error.message(self.kind.label()))])?;
                js.call(&js.global_value("Promise")?, "reject", &[error])
            }
        }
    }

    fn park(&self, request: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let published = js.invoke(
            &js.get(&self.state, "detach")?,
            &js.undefined(),
            std::slice::from_ref(&request),
        )?;
        let deferred = Deferred::new(js)?;
        let setup = (|| {
            let id = js.get(&request, self.kind.id())?;
            let waiter = js.record(&[
                ("request", published.clone()),
                ("resolve", deferred.resolve.clone()),
                ("signal", signal.clone()),
            ])?;
            let on_abort = js.function(move |[waiters, id, waiter]| {
                finish(js, &waiters, (&id, &waiter), js.string("abort"))?;
                Ok(js.undefined())
            })?;
            let on_abort = js.call(
                &on_abort,
                "bind",
                &[js.undefined(), self.waiters.clone(), id.clone(), waiter.clone()],
            )?;
            js.set(&waiter, "onAbort", &on_abort)?;
            js.call(&self.waiters, "set", &[id.clone(), waiter.clone()])?;
            if let Err(error) = js.listen(&signal, &on_abort) {
                remove(js, &self.waiters, &id, &waiter)?;
                return Err(error);
            }
            self.publish(&published)
        })();
        if let Err(error) = setup {
            settle(js, &deferred.resolve, &deferred.reject, Err(error));
        }
        Ok(deferred.promise)
    }

    fn publish(&self, request: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let listeners = js.get(&self.state, "listeners")?;
        for listener in array_from(js, listeners)? {
            if let Err(error) = js.invoke(&listener, &js.undefined(), std::slice::from_ref(request)) {
                js.caught(error)?;
            }
        }
        Ok(())
    }

    fn pending(&self) -> JsResult<J> {
        let js = self.js;
        let waiters = array_from(js, js.call(&self.waiters, "values", &[])?)?;
        let requests = waiters
            .iter()
            .map(|waiter| js.get(waiter, "request"))
            .collect::<Result<Vec<_>, _>>()?;
        js.array(&requests)
    }

    fn subscribe(&self, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let listeners = js.get(&self.state, "listeners")?;
        js.call(&listeners, "add", std::slice::from_ref(&listener))?;
        let dispose = js.function(move |[listeners, listener, _]| {
            js.call(&listeners, "delete", &[listener])?;
            Ok(js.undefined())
        })?;
        js.call(&dispose, "bind", &[js.undefined(), listeners, listener])
    }

    fn resolve(&self, id: &J::Value, decision: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.kind == BrokerKind::UserInput {
            let waiter = js.call(&self.waiters, "get", std::slice::from_ref(id))?;
            if js.is_undefined(&waiter) {
                return Ok(js.boolean(false));
            }
            let questions = js.get(&js.get(&waiter, "request")?, "questions")?;
            let problem = super::user_input::response_problem(js, &questions, &decision)?;
            if !js.is_undefined(&problem) {
                return Ok(js.boolean(false));
            }
            let decision = js.invoke(&js.get(&self.state, "detach")?, &js.undefined(), &[decision])?;
            finish(js, &self.waiters, (id, &waiter), decision)?;
            return Ok(js.boolean(true));
        }
        let label = js.text(&decision).unwrap_or_default();
        if approval_policy(&label) == ApprovalPolicy::Invalid {
            return Ok(js.boolean(false));
        }
        let waiter = js.call(&self.waiters, "get", std::slice::from_ref(id))?;
        Ok(js.boolean(finish(js, &self.waiters, (id, &waiter), decision)?))
    }

    fn abort(&self, scope: Option<(&str, J::Value)>) -> JsResult<J> {
        let js = self.js;
        for pair in array_from(js, js.call(&self.waiters, "entries", &[])?)? {
            let waiter = js.get(&pair, "1")?;
            let request = js.get(&waiter, "request")?;
            if let Some((key, value)) = &scope
                && !js.equal(&js.get(&request, key)?, value)
            {
                continue;
            }
            finish(js, &self.waiters, (&js.get(&pair, "0")?, &waiter), js.string("abort"))?;
        }
        Ok(js.undefined())
    }
}

fn count<J: Js>(js: J, value: J::Value) -> u64 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Count is a nonnegative safe integer"
    )]
    let count = js.numeric(&value).unwrap_or_default() as u64;
    count
}

fn array_from<J: Js>(js: J, value: J::Value) -> JsResult<J, Vec<J::Value>> {
    js.elements(&js.call(&js.global_value("Array")?, "from", &[value])?)
}

fn remove<J: Js>(js: J, waiters: &J::Value, id: &J::Value, waiter: &J::Value) -> JsResult<J, bool> {
    if js.is_undefined(waiter) || !js.equal(&js.call(waiters, "get", std::slice::from_ref(id))?, waiter) {
        return Ok(false);
    }
    js.call(waiters, "delete", std::slice::from_ref(id))?;
    Ok(true)
}

fn finish<J: Js>(
    js: J,
    waiters: &J::Value,
    (id, waiter): (&J::Value, &J::Value),
    decision: J::Value,
) -> JsResult<J, bool> {
    if !remove(js, waiters, id, waiter)? {
        return Ok(false);
    }
    js.unlisten(&js.get(waiter, "signal")?, &js.get(waiter, "onAbort")?)?;
    js.invoke(&js.get(waiter, "resolve")?, &js.undefined(), &[decision])?;
    Ok(true)
}

fn persistent<J: Js>(js: J, broker: &J::Value, store: &J::Value) -> JsResult<J> {
    let bind = |source: &J::Value, key| js.call(&js.get(source, key)?, "bind", std::slice::from_ref(source));
    let data = js.array(&[
        bind(broker, "request")?,
        bind(store, "savePending")?,
        bind(store, "saveDecision")?,
    ])?;
    let request = js.function(move |[data, value, signal]| {
        promise(js, move |scope| async move {
            persist_request(js, &scope, &data, [value, signal]).await
        })
    })?;
    let request = js.call(&request, "bind", &[js.undefined(), data])?;
    js.call(
        &js.global_value("Object")?,
        "freeze",
        &[js.record(&[("request", request)])?],
    )
}

async fn persist_request<J: Js>(
    js: J,
    scope: &Scope<J>,
    data: &J::Value,
    [value, signal]: [J::Value; 2],
) -> JsResult<J> {
    let controller = js.new_instance("AbortController", &[])?;
    let owned = js.get(&controller, "signal")?;
    let combined = if js.is_undefined(&signal) {
        owned
    } else {
        js.combine_abort_signals(&[signal, owned])?
    };
    let pending = js.invoke(&js.get(data, "0")?, &js.undefined(), &[value.clone(), combined.clone()])?;
    js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    let decision_value = value.clone();
    let decision_signal = combined.clone();
    let save_decision = js.get(data, "2")?;
    let result = approval::persist(
        call_void(js, scope, "savePending", || {
            js.invoke(&js.get(data, "1")?, &js.undefined(), &[value, combined])
        }),
        scope.wait_result(Ok(pending)),
        |decision| {
            call_void(js, scope, "saveDecision", move || {
                js.invoke(
                    &save_decision,
                    &js.undefined(),
                    &[decision_value, decision, decision_signal],
                )
            })
        },
    )
    .await;
    match result {
        Ok(decision) => Ok(decision),
        Err(error) => {
            let error = js.caught(error)?;
            js.call(&controller, "abort", std::slice::from_ref(&error))?;
            Err(js.throw(error))
        }
    }
}
