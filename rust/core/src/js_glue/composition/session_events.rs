mod projection;

use crate::js_glue::{
    Js, JsResult, Type,
    callback::bind_callback,
    delegate::{self, Action, FutureResult, Opened, Producer},
    promise::Scope,
    session::freeze,
};
use std::{cell::Cell, rc::Rc};

pub(super) fn handle<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let source = js.get(args, "0")?;
    let report = js.get(args, "1")?;
    let result = js.get(args, "2")?;
    let options = js.get(args, "3")?;
    let hooks = js.get(args, "4")?;
    let abort = bind_callback(js, &source, move |[source, _, _]| js.call(&source, "abort", &[]))?;
    let handle = js.record(&[
        ("runId", js.get(&source, "runId")?),
        ("report", report.clone()),
        ("result", result),
        ("abort", abort),
    ])?;
    let iterated = Cell::new(false);
    let iterate = js.function(move |_| {
        let repeated = iterated.replace(true);
        let context = Context {
            js,
            source: source.clone(),
            report: report.clone(),
            options: options.clone(),
            hooks: hooks.clone(),
            sequence: Cell::new(0),
        };
        let prototype = js.get(&hooks, "asyncGeneratorPrototype")?;
        delegate::lazy_producer(js, prototype, move |_| Box::pin(async move { context.begin(repeated) }))
    })?;
    let symbol = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
    js.call(&js.global_value("Reflect")?, "set", &[handle.clone(), symbol, iterate])?;
    freeze(js, handle)
}

struct Context<J: Js> {
    js: J,
    source: J::Value,
    report: J::Value,
    options: J::Value,
    hooks: J::Value,
    sequence: Cell<u32>,
}

struct IteratorSource<V> {
    receiver: V,
    next: V,
}

impl<J: Js> Context<J> {
    fn begin(self, repeated: bool) -> JsResult<J, Opened<J>> {
        if repeated {
            return Err(self.js.error("Error", "A runtime run handle can only be iterated once"));
        }
        let iterator = match self.open() {
            Ok(iterator) => Some(iterator),
            Err(error) => {
                self.js.caught(error)?;
                None
            }
        };
        Ok(Opened::Producer(Rc::new(Cursor {
            context: self,
            iterator,
            phase: Cell::new(Phase::Source),
        })))
    }

    fn open(&self) -> JsResult<J, IteratorSource<J::Value>> {
        let js = self.js;
        let symbol = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call(&js.global_value("Reflect")?, "get", &[self.source.clone(), symbol])?;
        let receiver = js.invoke(&method, &self.source, &[])?;
        let next = js.get(&receiver, "next")?;
        Ok(IteratorSource { receiver, next })
    }

    fn envelope(&self, content: J::Value) -> JsResult<J> {
        let js = self.js;
        let run = js.get(&self.source, "runId")?;
        let trace = js.get(&self.source, "traceId")?;
        let sequence = self.sequence.get().saturating_add(1);
        self.sequence.set(sequence);
        let event = js.record(&[
            ("runId", run),
            ("traceId", trace),
            ("sequence", js.number(f64::from(sequence))),
            ("schemaVersion", js.number(1.0)),
        ])?;
        js.spread(&event, content)?;
        freeze(js, event)
    }

    fn terminal(&self, value: &J::Value, failed: bool) -> JsResult<J> {
        let js = self.js;
        let content = if !failed && js.equal(&js.get(value, "status")?, &js.string("success")) {
            js.record(&[
                ("type", js.string("usage")),
                ("usage", js.get(value, "usage")?),
                ("report", value.clone()),
            ])?
        } else {
            let errors = js.get(value, "errors")?;
            let mut error = js.call(&errors, "at", &[js.number(-1.0)])?;
            if js.nullish(&error) {
                let coverage = js.get(&js.get(value, "usage")?, "coverage")?;
                error = freeze(
                    js,
                    js.record(&[
                        ("code", js.string("AGENT_RUN_FAILED")),
                        ("stage", js.string("agent-run")),
                        ("message", js.string("Agent operation failed")),
                        ("usageCoverage", coverage.clone()),
                        (
                            "possiblyBilledAttemptsWithoutUsage",
                            js.get(&coverage, "possiblyBilledAttemptsWithoutUsage")?,
                        ),
                    ])?,
                )?;
            }
            js.record(&[
                ("type", js.string("error")),
                ("error", error),
                ("report", value.clone()),
            ])?
        };
        self.envelope(content)
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Source,
    Terminal,
    Error,
    Done,
}

struct Cursor<J: Js> {
    context: Context<J>,
    iterator: Option<IteratorSource<J::Value>>,
    phase: Cell<Phase>,
}

impl<J: Js> Producer<J> for Cursor<J> {
    fn step<'a>(&'a self, scope: &'a Scope<J>, action: Action, input: J::Value) -> FutureResult<'a, J> {
        Box::pin(async move {
            let js = self.context.js;
            let previous = self.phase.get();
            match action {
                Action::Next => {}
                Action::Return => return self.return_value(scope, previous, input).await,
                Action::Throw => return self.throw_value(scope, previous, input).await,
            }
            if !matches!(previous, Phase::Source) {
                self.phase.set(Phase::Done);
                return item(js, js.undefined(), true);
            }
            match self.read(scope).await {
                Ok(Some(event)) => item(js, event, false),
                Ok(None) => match self.finish(scope, false).await {
                    Ok(item) => Ok(item),
                    Err(_) => self.finish(scope, true).await,
                },
                Err(_) => self.finish(scope, true).await,
            }
        })
    }
}

impl<J: Js> Cursor<J> {
    async fn return_value(&self, scope: &Scope<J>, phase: Phase, input: J::Value) -> JsResult<J> {
        let js = self.context.js;
        if matches!(phase, Phase::Source) && self.close(scope).await.is_err() {
            return self.finish(scope, true).await;
        }
        self.phase.set(Phase::Done);
        let value = scope.wait_result(Ok(input)).await;
        js.call(&self.context.source, "abort", &[])?;
        item(js, value?, true)
    }

    async fn throw_value(&self, scope: &Scope<J>, phase: Phase, input: J::Value) -> JsResult<J> {
        let js = self.context.js;
        if matches!(phase, Phase::Source) {
            let _ = self.close(scope).await;
        }
        if matches!(phase, Phase::Source | Phase::Terminal) {
            return self.finish(scope, true).await;
        }
        self.phase.set(Phase::Done);
        js.call(&self.context.source, "abort", &[])?;
        Err(js.throw(input))
    }

    async fn read(&self, scope: &Scope<J>) -> JsResult<J, Option<J::Value>> {
        let js = self.context.js;
        let Some(source) = self.iterator.as_ref() else {
            return Err(js.error("TypeError", "Invalid runtime event iterator"));
        };
        loop {
            let result = scope
                .wait_result(Ok(js.invoke(&source.next, &source.receiver, &[])?))
                .await?;
            if !matches!(js.type_of(&result), Type::Object | Type::Function) {
                return Err(js.error("TypeError", "Iterator result is not an object"));
            }
            if js.truthy(&js.get(&result, "done")?) {
                return Ok(None);
            }
            let event = js.get(&result, "value")?;
            match self
                .context
                .project(&event)
                .and_then(|value| value.map(|value| self.context.envelope(value)).transpose())
            {
                Ok(None) => {}
                Ok(Some(event)) => return Ok(Some(event)),
                Err(error) => {
                    let _ = self.close(scope).await;
                    return Err(error);
                }
            }
        }
    }

    async fn close(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.context.js;
        let Some(source) = self.iterator.as_ref() else {
            return Ok(());
        };
        let method = js.get(&source.receiver, "return")?;
        if js.nullish(&method) {
            return Ok(());
        }
        let value = scope
            .wait_result(Ok(js.invoke(&method, &source.receiver, &[])?))
            .await?;
        if !matches!(js.type_of(&value), Type::Object | Type::Function) {
            return Err(js.error("TypeError", "Iterator result is not an object"));
        }
        Ok(())
    }

    async fn finish(&self, scope: &Scope<J>, failed: bool) -> JsResult<J> {
        let js = self.context.js;
        let context = &self.context;
        let result = scope
            .wait_result(Ok(context.report.clone()))
            .await
            .and_then(|value| context.terminal(&value, failed));
        match result {
            Ok(result) => {
                self.phase.set(if failed { Phase::Error } else { Phase::Terminal });
                item(js, result, false)
            }
            Err(error) => {
                if failed {
                    self.phase.set(Phase::Done);
                    js.call(&context.source, "abort", &[])?;
                }
                Err(error)
            }
        }
    }
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record(&[("value", value), ("done", js.boolean(done))])
}
