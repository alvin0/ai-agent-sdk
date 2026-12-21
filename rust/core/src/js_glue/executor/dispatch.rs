use super::effects::Reply;
use super::{Effect, EffectKind, EffectPayload, Operation, Pending, Running};
use crate::js_glue::{
    Js, JsResult,
    promise::{Scope, start},
};
use std::{collections::HashSet, rc::Rc};

impl<J: Js> Running<J> {
    pub(super) fn operation(&self, op: &J::Value) -> JsResult<J, Operation<J>> {
        let js = self.js;
        let kind = EffectKind::from_code(js.text(&js.get_static(op, "kind")?).as_deref());
        Ok(Operation {
            id: self.id(op, "id")?,
            kind,
            payload: EffectPayload::Legacy(js.get(op, "payload")?),
        })
    }

    pub(super) fn dispatch_step(self: &Rc<Self>, operations: J::Value, done: bool) -> JsResult<J, ()> {
        let js = self.js;
        let operations = js
            .elements(&operations)?
            .into_iter()
            .map(|value| self.operation(&value))
            .collect::<JsResult<J, Vec<_>>>()?;
        self.dispatch_operations(operations, done)
    }

    pub(super) fn dispatch_operations(self: &Rc<Self>, operations: Vec<Operation<J>>, done: bool) -> JsResult<J, ()> {
        let js = self.js;
        let mut cancelled = HashSet::new();
        for op in &operations {
            if op.kind == EffectKind::Abort {
                cancelled.insert(op.id);
            }
        }
        for op in operations {
            match op.kind {
                EffectKind::Abort => self.cancel(&op)?,
                EffectKind::DropBody => self.close_body(op.id, &js.undefined())?,
                _ if !done && self.can_dispatch()? && !cancelled.contains(&op.id) => self.start_effect(op)?,
                _ => (),
            }
        }
        Ok(())
    }

    fn cancel(self: &Rc<Self>, op: &Operation<J>) -> JsResult<J, ()> {
        let js = self.js;
        self.pending_emits.borrow_mut().remove(&op.id);
        let reason = self.original(op.value(js)?)?;
        // Remove the private controller before abort can synchronously reenter.
        let controller = self.pending.borrow_mut().remove(&op.id);
        match controller {
            Some(Pending::Effect(controller)) => {
                js.call(&controller, "abort", std::slice::from_ref(&reason))?;
            }
            Some(Pending::Read(body)) => self.close_body(body, &reason)?,
            Some(Pending::Lease) | None => (),
        }
        self.close_body(op.id, &reason)
    }

    fn start_effect(self: &Rc<Self>, op: Operation<J>) -> JsResult<J, ()> {
        if !J::CALLBACK_TASKS_ONLY && (self.direct_emit(&op)? || self.local_provider(&op)?) {
            return Ok(());
        }
        let js = self.js;
        let local = self.provider.is_some()
            && matches!(&op.payload, EffectPayload::Owned(Effect::Call{callback,..},_)
                if !matches!(callback.as_str(), "body" | "startAttempt"));
        let (pending, signal) = if local || (self.lease && matches!(op.kind, EffectKind::Call | EffectKind::CallBytes))
        {
            // Local callbacks never receive a signal. Embedding callbacks use the
            // captured lease. The scheduler still owns their pending IDs.
            (Pending::Lease, js.undefined())
        } else if self.http.is_some() && matches!(op.kind, EffectKind::Read | EffectKind::ReadRun) {
            // A stream reader accepts no AbortSignal. Store its cancellation
            // target directly instead of relaying through a private listener.
            (Pending::Read(op.read_limits(self)?.0), js.undefined())
        } else {
            let controller = js.new_instance("AbortController", &[])?;
            let signal = js.get(&controller, "signal")?;
            (Pending::Effect(controller), signal)
        };
        self.pending.borrow_mut().insert(op.id, pending);
        let runner = Rc::clone(self);
        let running = Rc::clone(self);
        let finish = move |result| running.dispatch_finished(result);
        // Select before constructing the future so the standalone companion
        // doesn't link provider sessions, streams and the HTTP transport.
        if J::CALLBACK_TASKS_ONLY {
            start(
                js,
                |scope| runner.dispatch(scope, (op, signal), Self::companion),
                finish,
            );
        } else {
            start(js, |scope| runner.dispatch(scope, (op, signal), Self::perform), finish);
        }
        Ok(())
    }

    async fn companion(
        self: &Rc<Self>,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J, Reply<J::Value>> {
        match op.kind {
            EffectKind::Call => self.host_callback(scope, op, signal).await.map(Reply::Value),
            EffectKind::Sleep => self.host_sleep(scope, op, signal).await,
            _ => Err(self.js.error("Error", "Unsupported companion task effect")),
        }
    }

    pub(super) async fn host_sleep(
        &self,
        scope: &Scope<J>,
        op: &Operation<J>,
        signal: &J::Value,
    ) -> JsResult<J, Reply<J::Value>> {
        let js = self.js;
        let sleeping = js.call(&self.host, "sleep", &[op.sleep_ms(js)?, signal.clone()]);
        scope.wait_result(sleeping).await?;
        Ok(Reply::Value(js.null()))
    }

    fn dispatch_finished(&self, result: JsResult<J>) {
        if let Err(error) = result {
            if self.failure.borrow().is_none() {
                self.failure.replace(Some(error));
            }
            let _ = self.wake();
        }
    }

    pub(super) fn can_dispatch(&self) -> JsResult<J, bool> {
        if self.lease || self.provider.is_some() {
            // Both drivers settle in-flight work on abort. drive() forwards
            // cancellation to the Rust scheduler before polling it.
            return Ok(true);
        }
        if let Some((_, signal)) = &self.retry {
            // The retry policy always settles on abort, but a caller's
            // signal may still expose a live aborted getter.
            self.aborted(signal)?;
            return Ok(true);
        }
        let signal = self.js.get(&self.options, "signal")?;
        Ok(!self.aborted(&signal)? || self.settle_after_abort()?)
    }
}
