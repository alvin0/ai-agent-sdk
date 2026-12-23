//! A wait that returns its frame after either outcome.
use super::{Job, Js, JsResult, Scope};
use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::Poll,
};

type Reply<J> = Rc<RefCell<Option<(<J as Js>::Value, JsResult<J>)>>>;
type Pending<J> = Rc<Cell<Option<(Rc<Job>, Reply<J>)>>>;

impl<J: Js> Scope<J> {
    /// Like `wait_bound`, but a rejection also returns the frame. Use it when
    /// the frame holds a resource to close after either outcome.
    pub async fn settle_bound(&self, value: J::Value, frame: J::Value) -> (J::Value, JsResult<J>) {
        let reply = Rc::new(RefCell::new(None));
        // Reading the promise can throw as well.
        if let Err(error) = self.bind_outcome(value, &frame, &reply) {
            return (frame, Err(error));
        }
        drop(frame);
        poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await
    }
    fn bind_outcome(&self, value: J::Value, frame: &J::Value, reply: &Reply<J>) -> JsResult<J, ()> {
        let js = self.js;
        let job = self
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "No JavaScript job to resume"))?;
        let pending = Rc::new(Cell::new(Some((job, Rc::clone(reply)))));
        let branch = |failed| {
            let method = settle(js, Rc::clone(&pending), failed)?;
            js.bind_private(&method, &[js.undefined(), frame.clone()])
        };
        js.observe_promise(value, [branch(false)?, branch(true)?])
    }
}

/// Resume the one waiting job, with the outcome of this branch.
fn settle<J: Js>(js: J, pending: Pending<J>, failed: bool) -> JsResult<J> {
    js.function(move |[owner, value, _]| {
        if let Some((job, reply)) = pending.take() {
            let outcome = if failed { Err(js.throw(value)) } else { Ok(value) };
            reply.replace(Some((owner, outcome)));
            job.poll();
        }
        Ok(js.undefined())
    })
}
