//! One reusable host callback per executor, with one FIFO entry per requested
//! turn. In particular a lease close queued between two batch completions must
//! still run between them, even if both replies are already available.
use super::{Cell, Job, Js, JsResult, Poll, Rc, RefCell, Scope, poll_fn};
use std::collections::VecDeque;

struct Turn {
    job: Rc<Job>,
    ready: Rc<Cell<bool>>,
}

pub(in crate::js_glue) struct Turns<V> {
    queue: Rc<RefCell<VecDeque<Turn>>>,
    resume: RefCell<Option<V>>,
}

impl<V: Clone> Turns<V> {
    pub(in crate::js_glue) fn new() -> Self {
        Self {
            queue: Rc::default(),
            resume: RefCell::default(),
        }
    }

    fn callback<J: Js<Value = V>>(&self, js: J) -> JsResult<J> {
        if let Some(resume) = self.resume.borrow().as_ref() {
            return Ok(resume.clone());
        }
        let weak = Rc::downgrade(&self.queue);
        let resume = js.function(move |_| {
            let next = weak.upgrade().and_then(|queue| queue.borrow_mut().pop_front());
            if let Some(turn) = next {
                turn.ready.set(true);
                turn.job.poll();
            }
            Ok(js.undefined())
        })?;
        self.resume.replace(Some(resume.clone()));
        Ok(resume)
    }

    pub(in crate::js_glue) async fn checkpoint<J: Js<Value = V>>(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = scope.js;
        let resume = self.callback(js)?;
        let job = scope
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "Missing executor continuation"))?;
        let ready = Rc::new(Cell::new(false));
        self.queue.borrow_mut().push_back(Turn {
            job,
            ready: Rc::clone(&ready),
        });
        if let Err(error) = js.microtask(&resume) {
            self.queue.borrow_mut().retain(|turn| !Rc::ptr_eq(&turn.ready, &ready));
            return Err(error);
        }
        poll_fn(|_| if ready.get() { Poll::Ready(()) } else { Poll::Pending }).await;
        Ok(())
    }
}
