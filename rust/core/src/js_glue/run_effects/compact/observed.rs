//! The host side of a compaction that is a run of its own: it carries what the engine says
//! to the observer and the log of the run.
use super::{Host, Js, JsResult, Rc, RefCell, Scope};
use crate::js_glue::{iterable, promise::promise, run_effects::observation};

type Lease<V> = Rc<RefCell<Option<(V, V)>>>;

#[derive(Clone)]
pub(super) struct Observed<J: Js> {
    pub(super) h: Host<J>,
    pub(super) id: J::Value,
    pub(super) observer: J::Value,
    pub(super) logger: Rc<RefCell<J::Value>>,
}

impl<J: Js> Observed<J> {
    /// Tell the engine what happened, and the observer what the engine says until it is done.
    pub(super) async fn tell(&self, s: &Scope<J>, mut fields: Vec<(&'static str, J::Value)>) -> JsResult<J> {
        let j = self.h.j;
        loop {
            let mut packet = vec![("id", self.id.clone()), ("stamp", self.h.stamp()?)];
            packet.append(&mut fields);
            let packet = self
                .h
                .send("commitCompaction", j.object()?, j.record_static(&packet)?)?;
            let reply = j.get_static(&packet, "value")?;
            let actions = j.get_static(&reply, "observe")?;
            if j.is_undefined(&actions) {
                self.warn(&reply)?;
                return Ok(reply);
            }
            iterable::for_each(j, &j.get_static(&reply, "forget")?, |span| {
                j.call_static(&self.observer, "forgetSpan", &[span]).map(drop)
            })?;
            let replies = s
                .wait_result(j.call_static(&self.observer, "dispatch", &[actions]))
                .await?;
            let receipts = observation::receipts(j, &j.array(&[j.undefined(), replies])?)?;
            fields = vec![("manual", j.record_static(&[("hear", receipts)])?)];
        }
    }

    fn warn(&self, reply: &J::Value) -> JsResult<J, ()> {
        let j = self.h.j;
        let [warnings, logger] = [j.get_static(reply, "warnings")?, self.logger.borrow().clone()];
        if j.nullish(&warnings) || j.nullish(&logger) {
            return Ok(());
        }
        iterable::for_each(j, &warnings, |failure| {
            let text = j.string("Lifecycle hook failed");
            j.call_static(&logger, "warn", &[text, failure]).map(drop)
        })
    }

    /// Hear of the hooks that ran since.
    pub(super) fn hearing(&self) -> JsResult<J> {
        let owner = self.clone();
        self.h.j.function(move |_| {
            let owner = owner.clone();
            promise(owner.h.j, move |s| async move {
                let hear = owner.h.j.record_static(&[("hear", owner.h.j.null())])?;
                owner.tell(&s, vec![("manual", hear)]).await
            })
        })
    }

    /// What a summary call needs from the run around it.
    pub(super) fn effects(&self, context: J::Value) -> JsResult<J> {
        let j = self.h.j;
        let lease: Lease<J::Value> = Rc::default();
        let [opened, closed, h] = [lease.clone(), lease.clone(), lease];
        let api = self.h.clone();
        let open = j.function(move |[scope, _, _]| {
            let next = j.get_static(&j.get_static(&scope, "lease")?, "nextSequence")?;
            let origin = j.get_static(&scope, "monotonicOrigin")?;
            let held = api.call("observationScope", &[next, origin])?;
            opened.replace(Some((scope, held)));
            Ok(j.undefined())
        })?;
        let finish = j.function(move |_| {
            let Some((scope, held)) = closed.take() else {
                return Ok(j.undefined());
            };
            j.record_static(&[
                ("id", j.get_static(&j.get_static(&scope, "lease")?, "id")?),
                ("nextSequence", j.call_static(&held, "close", &[])?),
            ])
        })?;
        let context = j.function(move |_| {
            let Some((scope, held)) = h.borrow().clone() else {
                return Ok(context.clone());
            };
            let inner = j.object()?;
            j.spread(&inner, context.clone())?;
            j.set_static(&inner, "correlation", &j.get_static(&scope, "correlation")?)?;
            j.set_static(&inner, "scope", &j.get_static(&held, "scope")?)?;
            Ok(inner)
        })?;
        j.record_static(&[
            ("observer", self.observer.clone()),
            ("openScope", open),
            ("finishScope", finish),
            ("context", context),
        ])
    }
}
