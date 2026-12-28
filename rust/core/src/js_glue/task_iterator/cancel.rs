// An SDK-private HTTP stream never exposes its own signal. Only its
// independently cancellable network operations need AbortControllers.
use super::{IteratorState, Join, Js, JsResult, Rc, RefCell, Scope, item};

pub(super) enum Cancellation<V> {
    Host(V),
    Private(Rc<RefCell<Option<V>>>),
}

impl<J: Js> IteratorState<J> {
    pub(super) async fn close(
        &self,
        scope: &Scope<J>,
        running: Rc<Join<J::Value>>,
        (name, reason, value): (&str, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        self.closed.set(true);
        self.cancel(reason)?;
        self.changed.notify();
        running.wait(js, scope).await?;
        if name == "return" {
            item(js, value, true)
        } else {
            Err(js.throw(value))
        }
    }

    // A prepared stream carries only its display label until IteratorClose.
    // Keep the one actual Error for identity checks during cancellation.
    pub(in crate::js_glue) fn consumer_stopped(&self, value: &J::Value) -> bool {
        self.stopped.get().is_some_and(|reason| self.js.equal(reason, value))
    }

    pub(super) fn return_reason(&self, label: &J::Value) -> JsResult<J> {
        if matches!(self.cancellation, Cancellation::Host(_)) {
            return Ok(label.clone());
        }
        if let Some(error) = self.stopped.get() {
            return Ok(error.clone());
        }
        let reason = super::super::provider::stopped(self.js, label)?;
        Ok(self.stopped.get_or_init(|| reason).clone())
    }

    pub(super) fn cancel(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        match &self.cancellation {
            Cancellation::Host(controller) => js.call_static(controller, "abort", &[reason]),
            Cancellation::Private(slot) => {
                if slot.borrow().is_some() {
                    return Ok(js.undefined());
                }
                let reason = if js.is_undefined(&reason) {
                    let signal = js.call_static(&js.global_value("AbortSignal")?, "abort", &[])?;
                    js.get_static(&signal, "reason")?
                } else {
                    reason
                };
                slot.replace(Some(reason.clone()));
                let driver = self.driver.borrow().upgrade();
                if let Some(driver) = driver {
                    driver.cancel_provider(&reason)?;
                }
                Ok(js.undefined())
            }
        }
    }

    pub(super) fn cancelled(&self) -> JsResult<J, bool> {
        let js = self.js;
        match &self.cancellation {
            Cancellation::Private(slot) => Ok(slot.borrow().is_some()),
            Cancellation::Host(controller) => {
                let signal = js.get_static(controller, "signal")?;
                Ok(js.truthy(&js.get_static(&signal, "aborted")?))
            }
        }
    }
}
