use super::{Js, JsResult, Type};
use crate::tool::waits::{ProgramWaits, activity_transition};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.get(args, "0")?;
    if js.equal(&mode, &js.string("activity")) {
        return activity(
            js,
            js.get(args, "1")?,
            js.truthy(&js.get(args, "2")?),
            js.get(args, "3")?,
        );
    }
    let waits = Rc::new(Waits {
        js,
        policy: RefCell::default(),
        listeners: RefCell::default(),
        identities: js.new_instance("Map", &[])?,
    });
    let state = Rc::clone(&waits);
    let subscribe = js.function(move |[listener, _, _]| state.subscribe(listener))?;
    let state = Rc::clone(&waits);
    let start = js.function(move |_| {
        let ticket = state.policy.borrow_mut().start();
        if ticket > 0.0 {
            state.publish(true)?;
        }
        let state = Rc::clone(&state);
        js.function(move |_| {
            let released = state.policy.borrow_mut().release(id(ticket));
            if released {
                state.publish(false)?;
            }
            Ok(js.undefined())
        })
    })?;
    let timer = js.function(move |[remaining, expire, _]| waits.timer(remaining, expire))?;
    js.record(&[("subscribe", subscribe), ("start", start), ("timer", timer)])
}

struct Waits<J: Js> {
    js: J,
    policy: RefCell<ProgramWaits>,
    listeners: RefCell<HashMap<u32, J::Value>>,
    identities: J::Value,
}

impl<J: Js> Waits<J> {
    fn publish(&self, waiting: bool) -> JsResult<J, ()> {
        let mut next = 0;
        loop {
            next = self.policy.borrow().next_subscriber(next);
            if next == 0 {
                return Ok(());
            }
            let listener = self.listeners.borrow().get(&next).cloned();
            if let Some(listener) = listener {
                self.notify(&listener, waiting)?;
            }
        }
    }

    fn notify(&self, listener: &J::Value, waiting: bool) -> JsResult<J, ()> {
        let js = self.js;
        if let Err(error) = js.invoke(listener, &js.undefined(), &[js.boolean(waiting)]) {
            js.caught(error)?;
        }
        Ok(())
    }

    fn subscribe(self: &Rc<Self>, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let prior = js.call(&self.identities, "get", std::slice::from_ref(&listener))?;
        let ticket = self
            .policy
            .borrow_mut()
            .subscribe(id(js.numeric(&prior).unwrap_or_default()));
        js.call(&self.identities, "set", &[listener.clone(), js.number(ticket.abs())])?;
        self.listeners.borrow_mut().insert(id(ticket), listener.clone());
        if ticket > 0.0 {
            self.notify(&listener, true)?;
        }
        let state = Rc::clone(self);
        js.function(move |_| {
            let prior = js.call(&state.identities, "get", std::slice::from_ref(&listener))?;
            if let Some(prior) = js.numeric(&prior) {
                state.policy.borrow_mut().unsubscribe(id(prior));
                state.listeners.borrow_mut().remove(&id(prior));
                js.call(&state.identities, "delete", std::slice::from_ref(&listener))?;
            }
            Ok(js.undefined())
        })
    }

    fn timer(self: &Rc<Self>, remaining: J::Value, expire: J::Value) -> JsResult<J> {
        let js = self.js;
        let time = now(js)?;
        let ticket = self
            .policy
            .borrow_mut()
            .timer(js.numeric(&remaining).unwrap_or(f64::NAN), time);
        let initial = js.global_call("setTimeout", &[expire.clone(), remaining])?;
        let timer = Rc::new(RefCell::new(initial));
        let active = Rc::clone(&timer);
        let waits = Rc::downgrade(self);
        let listener = js.function(move |[waiting, _, _]| {
            if let Some(waits) = waits.upgrade() {
                waits.update_timer(ticket, js.truthy(&waiting), (&active, &expire))?;
            }
            Ok(js.undefined())
        })?;
        let unsubscribe = self.subscribe(listener)?;
        let waits = Rc::clone(self);
        js.function(move |_| {
            let current = timer.borrow().clone();
            js.clear_timer(current)?;
            js.invoke(&unsubscribe, &js.undefined(), &[])?;
            waits.policy.borrow_mut().drop_timer(ticket);
            Ok(js.undefined())
        })
    }
    fn update_timer(
        &self,
        ticket: u32,
        waiting: bool,
        (active, expire): (&RefCell<J::Value>, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        if waiting {
            let current = active.borrow().clone();
            js.clear_timer(current)?;
        }
        let time = now(js)?;
        let delay = self.policy.borrow_mut().timer_event(ticket, waiting, time);
        if delay == -2.0 {
            js.invoke(expire, &js.undefined(), &[])?;
        } else if delay >= 0.0 {
            active.replace(js.timer(delay, expire)?);
        }
        Ok(())
    }
}

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.call(&js.global_value("performance")?, "now", &[])?)
        .unwrap_or(f64::NAN))
}

fn id(ticket: f64) -> u32 {
    let value = ticket.abs();
    if value.fract() != 0.0 || value > f64::from(u32::MAX) {
        return 0;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Validated integral u32 range"
    )]
    let value = value as u32;
    value
}

fn activity<J: Js>(js: J, listener: J::Value, direct: bool, subscribe: J::Value) -> JsResult<J> {
    let publish = move |person, active| {
        if !js.nullish(&listener) {
            js.invoke(&listener, &js.undefined(), &[js.boolean(person), js.boolean(active)])?;
        }
        Ok(())
    };
    let current = Rc::new(Cell::new(direct));
    publish(direct, true)?;
    let unsubscribe = if js.nullish(&subscribe) {
        js.undefined()
    } else {
        let state = Rc::clone(&current);
        let notify = publish.clone();
        let callback = js.function(move |[waiting, _, _]| {
            if let Some(next) = activity_transition(direct, state.get(), js.truthy(&waiting)) {
                notify(state.get(), false)?;
                state.set(next);
                notify(next, true)?;
            }
            Ok(js.undefined())
        })?;
        js.invoke(&subscribe, &js.undefined(), &[callback])?
    };
    js.function(move |_| {
        if !matches!(js.type_of(&unsubscribe), Type::Null | Type::Undefined) {
            js.invoke(&unsubscribe, &js.undefined(), &[])?;
        }
        publish(current.get(), false)?;
        Ok(js.undefined())
    })
}
