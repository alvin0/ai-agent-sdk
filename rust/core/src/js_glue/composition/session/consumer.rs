use super::{Js, JsResult, Session};
use crate::js_glue::promise::Scope;

pub(super) struct Consumer<'a, J: Js> {
    pub(super) session: &'a Session<J>,
    pub(super) handle: &'a J::Value,
    pub(super) options: &'a J::Value,
    pub(super) mode: Mode,
}

impl<J: Js> Consumer<'_, J> {
    pub(super) async fn pending(&self, scope: &Scope<J>, result: J::Value) -> JsResult<J> {
        let js = self.session.js;
        if let Err(error) = self.consume(scope).await {
            js.call(self.handle, "abort", &[])?;
            let _ = scope.wait_result(Ok(result)).await;
            return Err(error);
        }
        scope.wait_result(Ok(result)).await
    }

    pub(super) async fn consume(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.session.js;
        let key = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call(&js.global_value("Reflect")?, "get", &[self.handle.clone(), key])?;
        let iterator = js.invoke(&method, self.handle, &[])?;
        let next = js.get(&iterator, "next")?;
        loop {
            let item = scope.wait_result(js.invoke(&next, &iterator, &[])).await?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(());
            }
            let event = js.get(&item, "value")?;
            if let Err(error) = self.deliver(scope, event).await {
                let _ = scope.wait_result(js.opt_call(&iterator, "return", &[])).await;
                return Err(error);
            }
        }
    }

    async fn deliver(&self, scope: &Scope<J>, event: J::Value) -> JsResult<J, ()> {
        let js = self.session.js;
        if matches!(self.mode, Mode::Team) {
            scope
                .wait_result(js.opt_call(self.options, "onEvent", &[event]))
                .await?;
            return Ok(());
        }
        let observer = js.get(self.options, "onEvent")?;
        if js.is_undefined(&observer) {
            return Ok(());
        }
        match self.observe(scope, observer, event).await {
            Ok(()) => Ok(()),
            Err(error) if matches!(self.mode, Mode::Run) => {
                js.call(self.handle, "abort", &[])?;
                let report = scope.wait_result(js.get(self.handle, "report")).await?;
                let failure = self.session.hook(
                    "runtimeFailure",
                    &[js.caught(error)?, report, js.string("RUN_EVENT_OBSERVER_FAILED")],
                )?;
                Err(js.throw(failure))
            }
            Err(error) => Err(error),
        }
    }

    async fn observe(&self, scope: &Scope<J>, observer: J::Value, event: J::Value) -> JsResult<J, ()> {
        let js = self.session.js;
        let resources = js.get(&self.session.host, "resources")?;
        let now = js.call(&js.get(&resources, "platform")?, "monotonicNow", &[])?;
        let deadline = js.numeric(&now).unwrap_or(f64::NAN) + self.session.observer_timeout;
        let captured = js.record(&[("observer", observer), ("event", event)])?;
        let work = crate::js_glue::callback::bind_callback(js, &captured, move |[captured, _, _]| {
            js.invoke(
                &js.get(&captured, "observer")?,
                &js.undefined(),
                &[js.get(&captured, "event")?],
            )
        })?;
        let failure = js.record(&[("sanitizeFailure", js.get(&self.session.hooks, "diagnosticCause")?)])?;
        let pending = self
            .session
            .hook("atDeadline", &[resources, js.number(deadline), work, failure]);
        if let Err(error) = scope.wait_result(pending).await {
            js.call(self.handle, "abort", &[])?;
            let error = js.caught(error)?;
            let is_boundary = js.is_instance(&error, &js.get(&self.session.hooks, "BoundaryFailure")?)?;
            let cause = if is_boundary {
                js.get(&error, "cause")?
            } else {
                js.undefined()
            };
            return Err(self.session.fault(
                "Runtime event observer did not complete",
                "RUN_EVENT_OBSERVER_FAILED",
                &cause,
            )?);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Run,
    Pending,
    Team,
}
