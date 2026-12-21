// Completion belongs to the iterator, even when no consumer calls return().
// Joiners share the outcome, but each must resume in a separate microtask.
use super::{Js, JsResult, Notification, Rc, RefCell, Scope};

pub(super) struct Join<V> {
    done: RefCell<Option<Option<V>>>,
    waiting: RefCell<Vec<Rc<Notification>>>,
}

impl<V: Clone> Join<V> {
    pub fn new() -> Self {
        Self {
            done: RefCell::default(),
            waiting: RefCell::default(),
        }
    }

    pub fn finish<J: Js<Value = V>>(&self, js: J, outcome: JsResult<J>) {
        let failure = outcome.err().and_then(|error| js.caught(error).ok());
        self.done.replace(Some(failure));
        for waiter in self.waiting.take() {
            waiter.notify();
        }
    }

    pub async fn wait<J: Js<Value = V>>(&self, js: J, scope: &Scope<J>) -> JsResult<J, ()> {
        if self.done.borrow().is_none() {
            let waiter = Rc::new(Notification::default());
            self.waiting.borrow_mut().push(Rc::clone(&waiter));
            waiter.wait(scope).await;
        }
        scope.checkpoint().await?;
        let failure = self.done.borrow().clone().flatten();
        match failure {
            Some(value) => Err(js.throw(value)),
            None => Ok(()),
        }
    }
}
