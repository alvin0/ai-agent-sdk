//! One completion port for concurrent host awaits. Tickets are local to the
//! operation. Only a live JS await roots the continuation table: keeping the
//! callback strongly here would leak an abandoned, never-settling fetch.
use super::{Job, Js, JsResult, Poll, Rc, RefCell, Reply, Weak, poll_fn};
use crate::js_glue::Type;
use std::collections::HashMap;

type Slots<J> = RefCell<HashMap<u32, (Rc<Job>, Reply<J>)>>;
type Saved<J> = (Weak<Slots<J>>, crate::js_glue::WeakCallback<J>);
type Port<J> = (Rc<Slots<J>>, <J as Js>::Value);

pub(in crate::js_glue) struct Channel<J: Js> {
    observe: J::Value,
    saved: RefCell<Option<Saved<J>>>,
    active: Rc<RefCell<Option<J::Value>>>,
    next: std::cell::Cell<u32>,
}

impl<J: Js> Channel<J> {
    pub fn new(js: J, observe: J::Value) -> JsResult<J, Option<Rc<Self>>> {
        if js.type_of(&observe) != Type::Function || js.type_of(&js.global_value("WeakRef")?) != Type::Function {
            return Ok(None);
        }
        Ok(Some(Rc::new(Self {
            observe,
            saved: RefCell::default(),
            active: Rc::default(),
            next: std::cell::Cell::new(0),
        })))
    }

    fn port(&self, js: J) -> JsResult<J, Port<J>> {
        let saved = self.saved.borrow().clone();
        if let Some((weak, handle)) = saved
            && let Some(slots) = weak.upgrade()
        {
            if let Some(receiver) = self.active.borrow().as_ref() {
                return Ok((slots, receiver.clone()));
            }
            if let Some(receiver) = handle()? {
                return Ok((slots, receiver));
            }
        }
        let slots = Rc::new(Slots::<J>::default());
        let table = Rc::clone(&slots);
        let active = self.active.clone();
        let receiver = js.function(move |[ticket, value, receiver]| {
            // Absolute tickets are one-based, so a negative ticket can
            // encode rejection without ambiguity at the first slot.
            let ticket = js
                .numeric(&ticket)
                .ok_or_else(|| js.error("TypeError", "Missing completion ticket"))?;
            let id = crate::js_glue::executor_codec::effect_id(js, &js.number(ticket.abs() - 1.0))?;
            let entry = table.borrow_mut().remove(&id);
            let Some((job, reply)) = entry else {
                return Ok(js.undefined());
            };
            let result = if ticket < 0.0 { Err(js.throw(value)) } else { Ok(value) };
            reply.replace(Some(result));
            // The host lends us the current callback register during
            // synchronous polling. Nested completions restore the outer
            // register. Between polls only the weak handle remains.
            let outer = active.replace(Some(receiver));
            job.poll();
            active.replace(outer);
            Ok(js.undefined())
        })?;
        let handle = js.weak_callback(&receiver)?;
        self.saved.replace(Some((Rc::downgrade(&slots), handle)));
        Ok((slots, receiver))
    }

    fn send(&self, js: J, job: Rc<Job>, (value, failed): (J::Value, bool)) -> JsResult<J, Reply<J>> {
        let (table, receiver) = self.port(js)?;
        let id = self.next.get();
        self.next.set(id.wrapping_add(1));
        let reply = Rc::new(RefCell::new(None));
        let mut slots = table.borrow_mut();
        let std::collections::hash_map::Entry::Vacant(slot) = slots.entry(id) else {
            return Err(js.error("RangeError", "Provider completion table exhausted"));
        };
        slot.insert((job, Rc::clone(&reply)));
        drop(slots);
        let ticket = f64::from(id) + 1.0;
        let args = [value, js.number(if failed { -ticket } else { ticket }), receiver];
        if let Err(error) = js.invoke(&self.observe, &js.undefined(), &args) {
            table.borrow_mut().remove(&id);
            return Err(error);
        }
        Ok(reply)
    }

    pub(super) async fn wait(&self, js: J, job: Rc<Job>, (value, failed): (J::Value, bool)) -> JsResult<J> {
        let reply = self.send(js, job, (value, failed))?;
        poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await
    }
}
