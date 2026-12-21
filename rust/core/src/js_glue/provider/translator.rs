use crate::js_glue::{Js, JsResult, promise::Completion};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    slice::from_ref,
};

struct Translator<J: Js> {
    js: J,
    translate: J::Value,
    events: J::Value,
    iterator: RefCell<Option<J::Value>>,
    reply: Cell<Option<Completion<J::Value>>>,
    waiters: RefCell<VecDeque<Completion<J::Value>>>,
    eof: Cell<bool>,
}

pub(super) fn new<J: Js>(js: J, translate: J::Value) -> JsResult<J> {
    let state = Rc::new(Translator {
        js,
        translate,
        events: js.object()?,
        iterator: RefCell::default(),
        reply: Cell::new(None),
        waiters: RefCell::default(),
        eof: Cell::default(),
    });
    let weak = Rc::downgrade(&state);
    let iterate = js.function(move |_| {
        let next_state = weak.clone();
        let next = js.function(move |_| {
            if let Some(state) = next_state.upgrade() {
                return state.next();
            }
            resolved(js, frame(js, true, js.undefined())?)
        })?;
        let close_state = weak.clone();
        let close = js.function(move |_| {
            if let Some(state) = close_state.upgrade() {
                state.eof.set(true);
            }
            resolved(js, frame(js, true, js.undefined())?)
        })?;
        js.record(&[("next", next), ("return", close)])
    })?;
    js.call(
        &js.global_value("Reflect")?,
        "set",
        &[state.events.clone(), async_iterator(js)?, iterate],
    )?;
    let pulling = Rc::clone(&state);
    let pull = js.function(move |[payload, receiver, _]| pulling.pull(payload, &receiver))?;
    let close = js.function(move |_| state.close())?;
    js.record(&[("pull", pull), ("close", close)])
}

impl<J: Js> Translator<J> {
    fn next(&self) -> JsResult<J> {
        let js = self.js;
        if self.eof.get() {
            return resolved(js, frame(js, true, js.undefined())?);
        }
        let (result, waiting) = Completion::open(js)?;
        self.waiters.borrow_mut().push_back(waiting);
        self.read()?;
        Ok(result)
    }

    fn read(&self) -> JsResult<J, ()> {
        self.settle(Ok(self.js.record(&[("read", self.js.boolean(true))])?));
        Ok(())
    }

    fn settle(&self, result: JsResult<J>) {
        if let Some(reply) = self.reply.take() {
            reply.finish(self.js, result);
        }
    }

    fn pull(self: &Rc<Self>, payload: J::Value, receiver: &J::Value) -> JsResult<J> {
        let js = self.js;
        let (result, reply) = Completion::open(js)?;
        self.reply.set(Some(reply));
        let step = if js.type_of(&payload) == crate::js_glue::Type::Null {
            self.advance(receiver)
        } else {
            self.supply(payload)
        };
        if let Err(error) = step {
            self.settle(Err(error));
        }
        Ok(result)
    }

    fn advance(self: &Rc<Self>, receiver: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let iterator = self.iterator.borrow().clone();
        let iterator = if let Some(iterator) = iterator {
            iterator
        } else {
            let events = js.invoke(&self.translate, receiver, from_ref(&self.events))?;
            let method = js.call(
                &js.global_value("Reflect")?,
                "get",
                &[events.clone(), async_iterator(js)?],
            )?;
            let iterator = js.invoke(&method, &events, &[])?;
            self.iterator.replace(Some(iterator.clone()));
            iterator
        };
        let next = resolved(js, js.call(&iterator, "next", &[])?)?;
        let yes = Rc::downgrade(self);
        let no = yes.clone();
        let fulfill = js.function(move |[result, _, _]| {
            if let Some(state) = yes.upgrade() {
                state.settle(Ok(output(js, &result)?));
            }
            Ok(js.undefined())
        })?;
        let reject = js.function(move |[error, _, _]| {
            if let Some(state) = no.upgrade() {
                state.settle(Err(js.throw(error)));
            }
            Ok(js.undefined())
        })?;
        js.call(&next, "then", &[fulfill, reject])?;
        Ok(())
    }

    fn supply(&self, payload: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let event = js.get(&payload, "event")?;
        let waiting = self.waiters.borrow_mut().pop_front();
        let eof = js.type_of(&event) == crate::js_glue::Type::Null;
        if eof {
            self.eof.set(true);
        }
        if let Some(waiting) = waiting {
            let frame = input(js, event, eof)?;
            waiting.finish(js, Ok(frame));
        }
        if !self.eof.get() && !self.waiters.borrow().is_empty() {
            self.read()?;
        }
        if self.eof.get() {
            self.end_input()?;
        }
        Ok(())
    }

    fn end_input(&self) -> JsResult<J, ()> {
        let js = self.js;
        let waiters = self.waiters.take();
        for waiting in waiters {
            waiting.finish(js, Ok(frame(js, true, js.undefined())?));
        }
        Ok(())
    }

    fn close(self: &Rc<Self>) -> JsResult<J> {
        let js = self.js;
        self.eof.set(true);
        self.end_input()?;
        let state = Rc::clone(self);
        let close = js.function(move |_| {
            let iterator = state.iterator.take();
            match iterator {
                Some(iterator) => js.opt_call(&iterator, "return", &[]),
                None => Ok(js.undefined()),
            }
        })?;
        let closing = js.call(&resolved(js, js.undefined())?, "then", &[close])?;
        js.call(&closing, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        Ok(js.undefined())
    }
}

fn input<J: Js>(js: J, event: J::Value, eof: bool) -> JsResult<J> {
    if eof {
        return frame(js, true, js.undefined());
    }
    let value = js.object()?;
    js.spread(&value, event.clone())?;
    let name = js.get(&event, "event")?;
    js.set(&value, "event", &if js.nullish(&name) { js.undefined() } else { name })?;
    frame(js, false, value)
}

fn output<J: Js>(js: J, result: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get(result, "done")?) {
        js.record(&[("done", js.boolean(true))])
    } else {
        js.record(&[("chunk", js.get(result, "value")?)])
    }
}

fn async_iterator<J: Js>(js: J) -> JsResult<J> {
    js.iterator_key(true)
}

fn frame<J: Js>(js: J, done: bool, value: J::Value) -> JsResult<J> {
    js.record(&[("done", js.boolean(done)), ("value", value)])
}

fn resolved<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Promise")?, "resolve", &[value])
}
