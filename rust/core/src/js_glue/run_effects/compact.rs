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
mod receive;

#[derive(Clone)]
struct Host<J: Js> {
    j: J,
    api: J::Value,
    owner: J::Value,
    engine: J::Value,
    invocation: J::Value,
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
    /// A summary request offers what the next request offers: the native tools
    /// of the agent follow its own.
    fn tools(&self, own: J::Value) -> JsResult<J> {
        let j = self.j;
        let native = j.get_static(&j.get_static(&self.owner, "definition")?, "nativeTools")?;
        let native = j.elements(&native)?;
        if native.is_empty() {
            return Ok(own);
        }
        let mut all = j.elements(&own)?;
        all.extend(native);
        j.array(&all)
    }
    /// Own the fields of one caller record before the first await.
    fn copy(&self, input: J::Value) -> JsResult<J> {
        let copy = self.j.object()?;
        self.j.spread(&copy, input)?;
        Ok(copy)
    }
    fn expire(&self, lifetime: J::Value, ms: &J::Value) -> JsResult<J> {
        let j = self.j;
        let ms = j.numeric(ms).unwrap_or(f64::NAN);
        let abort = j.function(move |_| {
            let reason = j.new_instance("Error", &[j.string(&format!("Compaction summary exceeded {ms}ms"))])?;
            j.call_static(&lifetime, "abort", &[reason])
        })?;
        j.timer(ms, &abort)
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
}
impl<J: Js> Compaction<J> {
    fn host(self, j: J) -> (Host<J>, J::Value) {
        let host = Host {
            j,
            api: self.api,
            owner: self.owner,
            engine: self.engine,
            invocation: self.invocation,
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
    fn run(self, input: J::Value, parent: J::Value, delivery: J::Value) -> JsResult<J> {
        let j = self.j;
        promise(j, move |s| async move {
            if !j.truthy(&j.call_static(&self.engine, "canCompact", &[])?) {
                return Ok(j.null());
            }
            let policy = self.copy(input)?;
            let registry = j.get_static(&self.options()?, "registry")?;
            let lifetime = j.construct(&j.get_static(&j.global()?, "AbortController")?, &[])?;
            let scope = self.call("runAbortScope", &[lifetime.clone(), parent])?;
            let signal = j.get_static(&scope, "signal")?;
            let [ms, teardown] = j.read_slots(&policy, ["summaryTimeoutMs", "teardownTimeoutMs"])?;
            let timeout = if j.is_undefined(&ms) {
                ms
            } else {
                self.expire(lifetime.clone(), &ms)?
            };
            let id = self.call("runTraceId", &[])?;
            let effects = j.get_static(&delivery, "effects")?;
            let key = j.record_static(&[
                (
                    "observer",
                    j.boolean(j.truthy(&j.opt_get_static(&effects, "observer")?)),
                ),
                ("scope", j.boolean(j.truthy(&effects))),
                (
                    "hooks",
                    j.boolean(!j.is_undefined(&j.get_static(&delivery, "lifecycle")?)),
                ),
            ])?;
            let run = Run {
                h: self,
                policy,
                registry,
                lifetime,
                signal,
                delivery,
                teardown,
                id,
                effects,
                key,
                selected: Rc::default(),
                report: Rc::new(RefCell::new(j.undefined())),
            };
            let result = run.attempt(&s).await;
            j.clear_timer(timeout)?;
            j.call_static(&scope, "dispose", &[])?;
            result
        })
    }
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
    async fn attempt(&self, s: &Scope<J>) -> JsResult<J> {
        let j = self.h.j;
        let error = match self.select(s).await {
            Ok(v) => return Ok(v),
            Err(e) => e,
        };
        if self.selected.get() {
            let reason = j.caught(error)?;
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
    fn route(&self, config: &J::Value) -> JsResult<J> {
        let j = self.h.j;
        let [provider, model] = j.read_slots(config, ["provider", "model"])?;
        let trigger = j.get_static(&self.delivery, "trigger")?;
        let [p, m, e] = j.read_slots(
            &self.policy,
            ["summarizationProvider", "summarizationModel", "summarizationEffort"],
        )?;
        let routing = j.record_static(&[
            ("provider", provider),
            ("model", model),
            ("trigger", trigger),
            ("summarizationProvider", p),
            ("summarizationModel", m),
            ("summarizationEffort", e),
            (
                "teardown",
                j.invoke(
                    &j.get_static(&j.global()?, "String")?,
                    &j.undefined(),
                    std::slice::from_ref(&self.teardown),
                )?,
            ),
            (
                "report",
                j.boolean(!j.is_undefined(&j.get_static(&self.delivery, "summaryReport")?)),
            ),
            (
                "observed",
                j.boolean(!j.is_undefined(&j.opt_get_static(&self.effects, "observer")?)),
            ),
        ])?;
        j.get_static(&self.commit(&[("routing", routing)])?, "value")
    }
    async fn select(&self, s: &Scope<J>) -> JsResult<J> {
        let h = &self.h;
        let j = h.j;
        let config = j.call_static(&h.owner, "callConfig", std::slice::from_ref(&h.invocation))?;
        let resolve = j.get_static(&self.registry, "resolveModelInfo")?;
        let [p, m] = j.read_slots(&config, ["provider", "model"])?;
        let base = s
            .wait_result(Ok(j.invoke(&resolve, &self.registry, &[p, m, self.signal.clone()])?))
            .await?;
        let budget = h.call("modelCompactionBudget", &[config.clone(), base.clone()])?;
        let route = self.route(&config)?;
        let [provider, model] = j.read_slots(&route, ["provider", "model"])?;
        let info = if j.truthy(&j.get_static(&route, "resolve")?) {
            s.wait_result(Ok(j.call_static(
                &self.registry,
                "resolveModelInfo",
                &[provider.clone(), model.clone(), self.signal.clone()],
            )?))
            .await?
        } else {
            base
        };
        let output = j.get_static(&info, "maxOutputTokens")?;
        let window = if j.is_undefined(&j.get_static(&info, "context")?) {
            j.undefined()
        } else {
            j.get_static(&j.get_static(&info, "context")?, "contextWindow")?
        };
        let instructions = j.get_static(&h.owner, "systemInstructions")?;
        let system = j.invoke(
            &instructions,
            &h.owner,
            &[j.get_static(&self.delivery, "additionalInstructions")?],
        )?;
        let tools = h.tools(j.get_static(&self.delivery, "tools")?)?;
        j.call_static(&self.signal, "throwIfAborted", &[])?;
        let head = j.record_static(&[
            ("id", self.id.clone()),
            ("provider", provider),
            ("model", model),
            ("system", system),
            ("tools", tools.clone()),
            ("trigger", j.get_static(&self.delivery, "trigger")?),
            ("stamp", h.stamp()?),
        ])?;
        let limits = j.record_static(&[("budget", budget), ("output", output), ("contextWindow", window)])?;
        let selection = h.send(
            "selectCompaction",
            self.key.clone(),
            j.array(&[head, self.policy.clone(), limits])?,
        )?;
        self.request(s, [selection, route, tools]).await
    }
    async fn request(&self, s: &Scope<J>, [selection, route, tools]: [J::Value; 3]) -> JsResult<J> {
        let h = &self.h;
        let j = h.j;
        if self.is(&selection, "op", "finish")? {
            return Ok(j.null());
        }
        let mut request = self.receive(s, selection, None).await?;
        if self.is(&request, "next", "before")? {
            let packet = self.hook(s, request, j.undefined()).await?;
            if self.is(&packet, "op", "finish")? {
                return Ok(j.null());
            }
            request = self.receive(s, packet, None).await?;
        }
        if self.is(&request, "next", "stop")? {
            return h.error("LifecycleHookStop", &[j.get_static(&request, "stop")?]);
        }
        self.selected.set(true);
        self.notify(&request)?;
        if self.is(&request, "next", "return")? {
            return Ok(j.null());
        }
        self.prepare(s, [route, request, tools]).await
    }
    fn is(&self, v: &J::Value, k: &'static str, name: &str) -> JsResult<J, bool> {
        let j = self.h.j;
        Ok(j.text(&j.get_static(v, k)?).as_deref() == Some(name))
    }
}
