use super::{Js, JsResult, Scope, reaction};
use std::{cell::RefCell, future::poll_fn, rc::Rc, task::Poll};

impl<J: Js> Scope<J> {
    /// Await one real operation and its deadline using a single Rust
    /// continuation. A late rejection still has an observer, but neither
    /// reaction retains the job after cancellation.
    pub async fn wait_or_abort(&self, value: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reply = Rc::new(RefCell::new(None));
        let job = self
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "No JavaScript job to resume"))?;
        let resume = Rc::new(RefCell::new(Some((job, Rc::clone(&reply)))));
        let abort = Rc::clone(&resume);
        let source = signal.clone();
        let listener = js.function(move |_| {
            let continuation = abort.take();
            if let Some((job, reply)) = continuation {
                let error = js
                    .get_static(&source, "reason")
                    .and_then(|reason| Err(js.throw(reason)));
                reply.replace(Some(error));
                job.poll();
            }
            Ok(js.undefined())
        })?;
        js.observe_promise(value, reaction(js, Rc::clone(&resume), None)?)?;
        if js.truthy(&js.get_static(signal, "aborted")?) {
            resume.take();
            return Err(js.throw(js.get_static(signal, "reason")?));
        }
        if let Err(error) = js.listen(signal, &listener) {
            resume.take();
            return Err(error);
        }
        drop(resume);
        let result = poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await;
        js.unlisten(signal, &listener)?;
        result
    }
}
