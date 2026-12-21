use super::{Js, JsResult};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub(super) struct Timer<J: Js> {
    js: J,
    pending: RefCell<Option<J::Value>>,
    started: Cell<f64>,
    remaining: Cell<f64>,
    expire: J::Value,
    unsubscribe: RefCell<Option<J::Value>>,
}

impl<J: Js> Timer<J> {
    pub fn start(js: J, request: &J::Value, delay: f64, expire: J::Value) -> JsResult<J, Rc<Self>> {
        let timer = Rc::new(Self {
            js,
            pending: RefCell::default(),
            started: Cell::new(now(js)?),
            remaining: Cell::new(delay),
            expire,
            unsubscribe: RefCell::default(),
        });
        timer.schedule(delay)?;
        let weak = Rc::downgrade(&timer);
        let wait = js.function(move |[waiting, _, _]| {
            if let Some(timer) = weak.upgrade() {
                timer.waiting(js.truthy(&waiting))?;
            }
            Ok(js.undefined())
        })?;
        let subscription = match js.opt_call(request, "waits", &[wait]) {
            Ok(subscription) => subscription,
            Err(error) => {
                timer.clear()?;
                return Err(error);
            }
        };
        if !js.nullish(&subscription) {
            timer.unsubscribe.replace(Some(subscription));
        }
        Ok(timer)
    }

    fn schedule(&self, delay: f64) -> JsResult<J, ()> {
        self.pending.replace(Some(self.js.timer(delay, &self.expire)?));
        Ok(())
    }

    fn waiting(&self, waiting: bool) -> JsResult<J, ()> {
        let has_timer = self.pending.borrow().is_some();
        if waiting && has_timer {
            self.clear()?;
            let remaining = self.remaining.get() - (now(self.js)? - self.started.get());
            self.remaining.set(remaining);
            if remaining <= 0.0 {
                self.schedule(0.0)?;
            }
        } else if !waiting && !has_timer {
            self.started.set(now(self.js)?);
            self.schedule(self.remaining.get())?;
        }
        Ok(())
    }

    fn clear(&self) -> JsResult<J, ()> {
        if let Some(timer) = self.pending.take() {
            self.js.clear_timer(timer)?;
        }
        Ok(())
    }

    pub fn stop(&self) -> JsResult<J, ()> {
        self.clear()?;
        if let Some(cancel) = self.unsubscribe.take() {
            self.js.invoke(&cancel, &self.js.undefined(), &[])?;
        }
        Ok(())
    }
}

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    let clock = js.global_value("performance")?;
    Ok(js.numeric(&js.call(&clock, "now", &[])?).unwrap_or_default())
}
