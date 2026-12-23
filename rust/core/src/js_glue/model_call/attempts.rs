mod audit;
mod ledger;
mod report;
use ledger::{Entry, Shared};

use super::{freeze, timestamp};
use crate::js_glue::{Js, JsResult, promise};
use std::rc::Rc;
type AttemptCallback<J> = fn(&Attempts<J>, <J as Js>::Value, <J as Js>::Value) -> JsResult<J>;

pub(in crate::js_glue) fn create<J: Js>(js: J, host: J::Value, hooks: J::Value) -> JsResult<J> {
    let lifecycle = Shared::default();
    let state = js.record_static(&[("declared", js.boolean(false))])?;
    let start = start_callback(js, Rc::clone(&lifecycle))?;
    let callbacks = |ledger: Shared, method: AttemptCallback<J>| {
        js.function5(move |[state, host, hooks, a, b]| {
            method(
                &Attempts {
                    js,
                    state,
                    host,
                    hooks,
                    ledger: Rc::clone(&ledger),
                },
                a,
                b,
            )
        })
    };
    let end = callbacks(Rc::clone(&lifecycle), |a, row, input| a.end(&row, &input))?;
    let record_usage = callbacks(Rc::clone(&lifecycle), |a, usage, _| a.record_usage(usage))?;
    let output = Rc::clone(&lifecycle);
    let mark_output = js.function5(move |[_, _, _, time, _]| {
        output.borrow_mut().output(js.numeric(&time).unwrap_or(f64::NAN));
        Ok(js.undefined())
    })?;
    let retry = callbacks(Rc::clone(&lifecycle), |a, input, _| a.retry(&input))?;
    let reported = callbacks(Rc::clone(&lifecycle), |a, _, _| a.reported())?;
    let unsettled = callbacks(Rc::clone(&lifecycle), |a, ended, now| a.unsettled(&ended, &now))?;
    let active = callbacks(Rc::clone(&lifecycle), |a, _, _| a.open_ends())?;
    let args = [js.undefined(), state.clone(), host, hooks];
    for (key, function) in [
        ("finishAttempt", end),
        ("openEnds", active),
        ("startProviderAttempt", start),
        ("recordUsage", record_usage),
        ("markFirstOutput", mark_output),
        ("recordProviderRetry", retry),
        ("reportedAttempts", reported),
        ("unsettledAttempts", unsettled),
    ] {
        // Store the state as a bound JavaScript argument so the collector can
        // see that these methods and their owning object reference each other.
        let bound = js.bind_private(&function, &args)?;
        js.set(&state, key, &bound)?;
    }
    let getter = js.function(move |_| Ok(js.boolean(lifecycle.borrow().awaiting())))?;
    js.call_static(
        &js.global_value("Object")?,
        "defineProperty",
        &[
            state.clone(),
            js.string("awaitingFirstOutput"),
            js.record_static(&[("get", getter)])?,
        ],
    )?;
    Ok(state)
}

fn start_callback<J: Js>(js: J, starts: Shared) -> JsResult<J> {
    js.function5(move |[state, host, hooks, input, signal]| {
        let number = starts.borrow_mut().sequence.reserve();
        let ledger = Rc::clone(&starts);
        promise::promise(js, move |scope| async move {
            Attempts {
                js,
                state,
                host,
                hooks,
                ledger,
            }
            .start(Start { input, signal, number }, &scope)
            .await
        })
    })
}

struct Start<J: Js> {
    input: J::Value,
    signal: J::Value,
    number: f64,
}

struct Attempts<J: Js> {
    js: J,
    ledger: Shared,
    state: J::Value,
    host: J::Value,
    hooks: J::Value,
}

impl<J: Js> Attempts<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        super::continue_call(self.js, &self.hooks, key, args)
    }

    fn host(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.host, key)
    }

    fn state(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn scope(&self, method: &str) -> JsResult<J> {
        self.js.call(&self.host("scope")?, method, &[])
    }

    fn number_at(&self, object: &J::Value, key: &str) -> JsResult<J, f64> {
        let js = self.js;
        Ok(js.numeric(&js.get(object, key)?).unwrap_or(f64::NAN))
    }

    fn duration(&self, entry: Entry, now: &J::Value) -> f64 {
        let elapsed = self.js.numeric(now).unwrap_or(f64::NAN) - entry.started;
        if elapsed <= 0.0 { 0.0 } else { elapsed }
    }

    fn active(&self) -> Vec<Entry> {
        self.ledger.borrow().open.clone()
    }

    fn open_ends(&self) -> JsResult<J> {
        let js = self.js;
        let mut ends = Vec::new();
        for entry in self.active() {
            ends.push(self.bind_end(js.number(entry.number))?);
        }
        js.array(&ends)
    }

    fn bind_end(&self, number: J::Value) -> JsResult<J> {
        let js = self.js;
        js.bind_private(&self.state("finishAttempt")?, &[js.undefined(), number])
    }

    fn record_usage(&self, usage: J::Value) -> JsResult<J> {
        let js = self.js;
        let target = self.ledger.borrow().usage_target();
        if target != 0.0 {
            let row = self.hook("validateUsageCounters", &[usage, js.boolean(true)])?;
            js.set(&self.state, &format!("usage{target}"), &row)?;
            self.ledger.borrow_mut().usage.insert(target.to_bits());
        }
        Ok(js.undefined())
    }

    fn retry(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let span = self.host("span")?;
        let event = self.hook(
            "retryEvent",
            &[
                input.clone(),
                self.host.clone(),
                self.hook("createOperationId", &[])?,
                js.get_static(&span, "correlation")?,
            ],
        )?;
        js.call_static(&self.host, "capture", &[event])
    }

    async fn start(&self, start: Start<J>, scope: &promise::Scope<J>) -> JsResult<J> {
        let Start { input, signal, number } = start;
        let js = self.js;
        let id = self.hook("createOperationId", &[])?;
        let started = timestamp(js)?;
        let clock = self.hook("nowMonotonic", &[])?;
        let span = self.open_span(&id, &started)?;
        let ordinal = number;
        let number = js.number(number);
        let event = self.hook(
            "attemptStart",
            &[
                input.clone(),
                self.host.clone(),
                self.hook("createOperationId", &[])?,
                js.get_static(&span, "correlation")?,
                started.clone(),
                number.clone(),
                js.string("not-sent"),
            ],
        )?;
        if js.equal(&self.host("mode")?, &js.string("audit")) {
            self.checkpoint(scope, (event, signal), &span).await?;
        } else {
            js.call_static(&self.host, "capture", &[event])?;
        }
        let row = js.record_static(&[
            ("attemptInput", input),
            ("attemptNumber", number.clone()),
            ("attemptId", id.clone()),
            ("attemptStartedAt", started),
            ("attemptSpan", span.clone()),
        ])?;
        let end = self.bind_end(number.clone())?;
        js.set(&self.state, &format!("row{ordinal}"), &row)?;
        let started = js.numeric(&clock).unwrap_or(f64::NAN);
        self.ledger.borrow_mut().admit(ordinal, started);
        freeze(
            js,
            js.record_static(&[
                ("attemptId", id),
                ("attemptNumber", number),
                ("traceparent", js.get_static(&span, "traceparent")?),
                ("end", end),
            ])?,
        )
    }

    fn open_span(&self, id: &J::Value, started: &J::Value) -> JsResult<J> {
        let js = self.js;
        let port = self.host("port")?;
        let input = js.record_static(&[
            ("name", js.string("sdk.provider.attempt")),
            ("runId", self.host("runId")?),
            ("parent", js.get_static(&self.host("span")?, "correlation")?),
            (
                "correlation",
                js.record_static(&[("modelCallId", self.host("modelCallId")?), ("attemptId", id.clone())])?,
            ),
            ("startedAt", started.clone()),
            ("monotonicMs", self.scope("monotonicMs")?),
        ])?;
        self.hook("openContainedSpan", &[port, input, self.host("tracker")?])
    }
}
