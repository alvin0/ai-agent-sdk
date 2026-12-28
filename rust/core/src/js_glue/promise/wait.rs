use super::{Job, Js, JsResult, Poll, Rc, RefCell, Reply, Scope, poll_fn};
use crate::js_glue::{callback::CallbackScope, engine_handles};

impl<J: Js> Scope<J> {
    // JavaScript reactions resume this local future on its owning thread.
    // Drop the awaited handle before suspending so it can be collected.
    pub async fn wait_result(&self, value: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let job = self
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "No JavaScript job to resume"))?;
        let (value, rejected) = match value {
            Ok(value) => (value, false),
            Err(error) => (js.caught(error)?, true),
        };
        if let Some(channel) = &self.channel {
            return channel.wait(js, job, (value, rejected)).await;
        }
        let reply = Rc::new(RefCell::new(None));
        #[cfg(target_arch = "wasm32")]
        if !rejected {
            let result = Rc::clone(&reply);
            js.observe_once(value, move |outcome| {
                result.replace(Some(outcome));
                job.poll();
            })?;
            return poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await;
        }
        // Both reactions share a single continuation.
        let pending = Rc::new(RefCell::new(Some((job, Rc::clone(&reply)))));
        let mut callbacks = CallbackScope::new(js);
        let reactions = reaction(js, pending, Some(&mut callbacks))?;
        if rejected {
            let constructor = js.global_value("Promise")?;
            let promise = js.call_static(&constructor, "reject", &[value])?;
            js.call_static(&promise, "then", &reactions)?;
        } else {
            js.observe_promise(value, reactions)?;
        }
        poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await
    }
}

type Continuation<J> = Rc<RefCell<Option<(Rc<Job>, Reply<J>)>>>;
pub(super) fn reaction<J: Js>(
    js: J,
    pending: Continuation<J>,
    mut scope: Option<&mut CallbackScope<J>>,
) -> JsResult<J, [J::Value; 2]> {
    let manual = engine_handles::manual(js)?;
    let mut branch = |failed: bool| {
        let pending = Rc::clone(&pending);
        let receive = move |[value, _, _]: [J::Value; 3]| {
            let Some((job, reply)) = pending.take() else {
                return Ok(js.undefined());
            };
            reply.replace(Some(if failed { Err(js.throw(value)) } else { Ok(value) }));
            job.poll();
            Ok(js.undefined())
        };
        match scope.as_deref_mut() {
            Some(owner) if manual => owner.function(receive),
            _ => js.function(receive),
        }
    };
    Ok([branch(false)?, branch(true)?])
}
