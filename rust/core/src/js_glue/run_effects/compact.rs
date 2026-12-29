//! Session compaction owns routing, lifecycle ordering and the model lifetime.
//! Await only at the original host boundaries. Nested async callbacks have
//! their own promises so a synchronous throw still crosses the same job turn.
use super::{Js, JsResult};
use crate::js_glue::promise::{Scope, promise};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
mod manual;
mod model;
mod observed;
mod receive;

#[derive(Clone)]
struct Host<J: Js> {
    j: J,
    api: J::Value,
    owner: J::Value,
    engine: J::Value,
    invocation: J::Value,
    memo: J::Value,
}
impl<J: Js> Host<J> {
    fn call(&self, k: &'static str, a: &[J::Value]) -> JsResult<J> {
        let j = self.j;
        j.invoke(&j.get_static(&self.api, k)?, &j.undefined(), a)
    }
    fn stamp(&self) -> JsResult<J> {
        self.call("runStamp", &[])
    }
    fn options(&self) -> JsResult<J> {
        self.j.get_static(&self.owner, "options")
    }
    fn send(&self, op: &'static str, key: J::Value, value: J::Value) -> JsResult<J> {
        let j = self.j;
        let packet = j.stringify(j.record_static(&[("key", key), ("value", value)])?)?;
        j.parse(j.call_static(&self.engine, op, &[packet])?)
    }
    /// Own the fields of one caller record before the first await.
    fn copy(&self, input: J::Value) -> JsResult<J> {
        let copy = self.j.object()?;
        self.j.spread(&copy, input)?;
        Ok(copy)
    }
    fn error(&self, k: &'static str, args: &[J::Value]) -> JsResult<J> {
        let j = self.j;
        let class = if k == "Error" {
            j.get_static(&j.global()?, k)?
        } else {
            j.get_static(&self.api, k)?
        };
        Err(j.throw(j.construct(&class, args)?))
    }
}

/// One session's compaction, called by the session flow with its own host table.
pub(in crate::js_glue) struct Compaction<J: Js> {
    pub api: J::Value,
    pub owner: J::Value,
    pub engine: J::Value,
    pub invocation: J::Value,
    pub policy: J::Value,
    /// An object of the session. It keeps what the session learned about its models.
    pub memo: J::Value,
}
impl<J: Js> Compaction<J> {
    fn host(self, j: J) -> (Host<J>, J::Value) {
        let host = Host {
            j,
            api: self.api,
            owner: self.owner,
            engine: self.engine,
            invocation: self.invocation,
            memo: self.memo,
        };
        (host, self.policy)
    }
    /// Compact inside a run, under its signal and lifecycle.
    pub fn maintain(self, j: J, parent: J::Value, delivery: J::Value) -> JsResult<J> {
        let (host, policy) = self.host(j);
        host.run(policy, parent, delivery)
    }
    /// Compact on request and return the terminal report with the outcome.
    pub fn manual(self, j: J, tools: J::Value, context: J::Value) -> JsResult<J> {
        let (host, policy) = self.host(j);
        promise(
            j,
            move |s| async move { host.manual(&s, [policy, tools, context]).await },
        )
    }
}

#[derive(Clone)]
struct Run<J: Js> {
    h: Host<J>,
    policy: J::Value,
    registry: J::Value,
    lifetime: J::Value,
    parent: J::Value,
    signal: J::Value,
    delivery: J::Value,
    teardown: J::Value,
    id: J::Value,
    effects: J::Value,
    key: J::Value,
    selected: Rc<Cell<bool>>,
    report: Rc<RefCell<J::Value>>,
}
impl<J: Js> Host<J> {
    fn run(self, policy: J::Value, parent: J::Value, delivery: J::Value) -> JsResult<J> {
        let packet = self.j.record_static(&[
            ("owner", self.owner.clone()),
            ("engine", self.engine.clone()),
            ("memo", self.memo.clone()),
            ("invocation", self.invocation.clone()),
            ("policy", policy),
            ("parent", parent),
            ("delivery", delivery),
        ])?;
        self.call("runCompaction", &[packet])
    }
}

/// Only a selected summary needs the legacy model and lifecycle effect ports.
pub(in crate::js_glue) fn resume<J: Js>(j: J, api: J::Value, packet: J::Value) -> JsResult<J> {
    promise(j, move |scope| async move {
        let get = |k| j.get_static(&packet, k);
        let h = Host {
            j,
            api,
            owner: get("owner")?,
            engine: get("engine")?,
            memo: get("memo")?,
            invocation: get("invocation")?,
        };
        let run = Run {
            h,
            policy: get("policy")?,
            registry: get("registry")?,
            lifetime: get("lifetime")?,
            parent: get("parent")?,
            signal: get("signal")?,
            delivery: get("delivery")?,
            teardown: get("teardown")?,
            id: get("id")?,
            effects: get("effects")?,
            key: get("key")?,
            selected: Rc::default(),
            report: Rc::new(RefCell::new(j.undefined())),
        };
        let missing = get("missing")?;
        let cause = if j.is_undefined(&missing) {
            None
        } else {
            Some(j.throw(j.get_static(&missing, "reason")?))
        };
        let input = j.read_slots(&packet, ["selection", "route", "tools"])?;
        run.attempt(&scope, input, cause).await
    })
}

impl<J: Js> Run<J> {
    fn commit(&self, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let j = self.h.j;
        let mut packet = vec![("id", self.id.clone()), ("stamp", self.h.stamp()?)];
        packet.extend_from_slice(fields);
        let value = j.record_static(&packet)?;
        self.h.send("commitCompaction", self.key.clone(), value)
    }
    fn finish(&self) -> JsResult<J> {
        let j = self.h.j;
        if j.nullish(&self.effects) {
            Ok(j.undefined())
        } else {
            j.call_static(&self.effects, "finishScope", &[])
        }
    }
    /// Names the deadline of the summary when it cut the work off, and not the caller.
    fn late(&self, reason: J::Value) -> JsResult<J> {
        let j = self.h.j;
        let aborted = |signal: &J::Value| Ok(j.truthy(&j.opt_get_static(signal, "aborted")?));
        let expired = j.opt_get_static(&j.get_static(&self.lifetime, "signal")?, "reason")?;
        let expired = j.opt_get_static(&expired, "name")?;
        let stuck = j.opt_get_static(&reason, "code")?;
        if j.text(&expired).as_deref() != Some("TimeoutError")
            || aborted(&self.parent)?
            || j.text(&stuck).as_deref() == Some("MODEL_TEARDOWN_TIMEOUT")
        {
            return Ok(reason);
        }
        let limit = j.get_static(&self.policy, "summaryTimeoutMs")?;
        crate::js_glue::compaction_errors::model_timeout_error(j, limit, reason)
    }
    async fn attempt(&self, s: &Scope<J>, input: [J::Value; 3], missing: Option<J::Error>) -> JsResult<J> {
        let j = self.h.j;
        let error = match self.request(s, input, missing).await {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        if self.selected.get() {
            let reason = self.late(j.caught(error)?)?;
            let sequence = self.finish()?;
            let aborted = j.get_static(&self.signal, "aborted")?;
            let global = j.global()?;
            let failure = if j.is_instance(&reason, &j.get_static(&global, "Error")?)? {
                j.get_static(&reason, "message")?
            } else {
                j.invoke(
                    &j.get_static(&global, "String")?,
                    &j.undefined(),
                    std::slice::from_ref(&reason),
                )?
            };
            let action = self.commit(&[
                ("modelReport", self.report.borrow().clone()),
                ("providerSequence", sequence),
                ("aborted", aborted),
                ("failure", failure),
            ])?;
            let update = self.receive(s, action, None).await?;
            self.notify(&update)?;
            return Err(j.throw(reason));
        }
        Err(error)
    }
    async fn request(
        &self,
        s: &Scope<J>,
        [selection, route, tools]: [J::Value; 3],
        missing: Option<J::Error>,
    ) -> JsResult<J> {
        let h = &self.h;
        let j = h.j;
        let mut request = self.receive(s, selection, None).await?;
        if self.is(&request, "next", "before")? {
            let packet = self.hook(s, request, j.undefined()).await?;
            if self.is(&packet, "op", "finish")? {
                self.hear(s).await?;
                j.call_static(&self.signal, "throwIfAborted", &[])?;
                return Ok(j.null());
            }
            request = self.receive(s, packet, None).await?;
            self.hear(s).await?;
        }
        if self.is(&request, "next", "stop")? {
            return h.error("LifecycleHookStop", &[j.get_static(&request, "stop")?]);
        }
        self.selected.set(true);
        self.notify(&request)?;
        if self.is(&request, "next", "return")? {
            return Ok(j.null());
        }
        if let Some(error) = missing {
            return Err(error);
        }
        self.prepare(s, [route, request, tools]).await
    }
    fn is(&self, v: &J::Value, k: &'static str, name: &str) -> JsResult<J, bool> {
        let j = self.h.j;
        Ok(j.text(&j.get_static(v, k)?).as_deref() == Some(name))
    }
}
