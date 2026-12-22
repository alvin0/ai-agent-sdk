//! One setup owns the factory calls, their abort scope and the eventual
//! publication or release of the constructed session.
use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::sync_policy::{decode, default_fault, encode};
use serde_json::{Value, json};
mod session;

struct Setup<J: Js> {
    live: Live<J>,
    port: J::Value,
    input: J::Value,
    member: J::Value,
    parent: J::Value,
    timeout: J::Value,
    prepared: Option<Prepared<J::Value>>,
}

impl<J: Js> Live<J> {
    fn inherited_tools(&self, agent: &J::Value) -> JsResult<J> {
        let state = self.team.map("states", "get", from_ref(agent))?;
        super::super::flow::inherited_tools(self.team.js, &self.team.host, &state)
    }
    pub(super) fn setup_worker(&self, member: J::Value, parent: J::Value, timeout: J::Value) -> JsResult<J> {
        let setup = Setup {
            live: self.clone(),
            prepared: None,
            port: self.get("setupPort")?,
            input: self.get("setup")?,
            member,
            parent,
            timeout,
        };
        super::promise(self.team.js, move |job| setup.run(job))
    }
}

struct Prepared<V> {
    agent: V,
    catalog: V,
}

impl<J: Js> Setup<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.live.team.js.get(&self.input, key)
    }
    async fn run(mut self, job: Scope<J>) -> JsResult<J> {
        let js = self.live.team.js;
        let start = js.call_static(&self.port, "begin", from_ref(&self.member))?;
        let cmd = job.wait_result(Ok(start)).await?;
        let scope = self
            .live
            .host("workerSetupScope", &[self.parent.clone(), js.get(&cmd, "timeoutMs")?])?;
        let signal = js.get(&scope, "signal")?;
        let timer = js.get(&scope, "deadline")?;
        // Preparation precedes outcome construction. A throwing getter can
        // leave both a session to release and an exception to propagate.
        let (outcome, failure) = match self.prepare(&job, &cmd, &signal).await {
            Ok(outcome) => (Ok(outcome), None),
            Err(e) => {
                let cause = js.caught(e)?;
                (self.failure(&cause), Some(cause))
            }
        };
        js.call(&scope, "dispose", &[])?;
        let outcome = outcome?;
        let completion = async {
            let pending = self.finish(&cmd, self.prepared.as_ref(), outcome)?;
            let result = job.wait_result(Ok(pending)).await?;
            let plan = if js.has(&result, "settlement")? {
                js.get(&result, "settlement")?
            } else {
                self.failure_plan(&result, failure.is_some(), &timer)?
            };
            Ok((result, plan))
        }
        .await;
        let (result, plan) = match completion {
            Err(e) => {
                self.release(self.prepared.as_ref())?;
                return Err(e);
            }
            Ok(pair) => pair,
        };
        self.settle(failure, (result, plan), timer)
    }
    fn failure_plan(&self, result: &J::Value, thrown: bool, deadline: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let aborted = js.get(&self.parent, "aborted")?;
        let timer = !js.nullish(&js.opt_get(deadline, "reason")?);
        let optional = |key| {
            if js.has(result, key)? {
                js.get(result, key)
            } else {
                Ok(js.undefined())
            }
        };
        let kind = js.get(result, "kind")?;
        let expired = optional("expired")?;
        let message = optional("message")?;
        worker_policy(
            js,
            "teamPortWorkerResult",
            &json!({
                "kind": encode(js, kind)?,
                "expired": encode(js, expired)?,
                "message": encode(js, message)?,
                "prepared": self.prepared.is_some(),
                "thrown": thrown,
                "aborted": encode(js, aborted)?,
                "timer": timer,
            }),
        )
    }

    fn settle(&self, failure: Option<J::Value>, completion: (J::Value, J::Value), timer: J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let (result, plan) = completion;
        if js.truthy(&js.get(&plan, "release")?) {
            self.release(self.prepared.as_ref())?;
        }
        let key = js.get(&js.get(&plan, "action")?, "key")?;
        if js.equal(&key, &js.string("ready")) {
            let p = self
                .prepared
                .as_ref()
                .ok_or_else(|| js.throw(failure.clone().unwrap_or_else(|| js.undefined())))?;
            return self
                .live
                .host("preparedWorker", &[p.agent.clone(), p.catalog.clone(), result]);
        }
        settlement_error(
            js,
            &plan,
            (timer, self.parent.clone(), failure.unwrap_or_else(|| js.undefined())),
        )
    }
    fn failure(&self, cause: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let args = js.array(&[
            js.string("workerSetup"),
            cause.clone(),
            js.get(&self.parent, "aborted")?,
        ])?;
        crate::js_glue::diagnostic_error::dispatch(js, &args)
    }
    fn release(&self, prepared: Option<&Prepared<J::Value>>) -> JsResult<J, ()> {
        let js = self.live.team.js;
        if let Some(p) = prepared
            && !js.equal(&p.agent, &self.get("host")?)
        {
            self.live.ignore(&js.call(&p.agent, "close", &[])?)?;
        }
        Ok(())
    }
    fn finish(&self, cmd: &J::Value, prepared: Option<&Prepared<J::Value>>, outcome: J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let drive = match prepared {
            Some(p) => js.call_static(&self.port, "facts", &[p.agent.clone(), self.timeout.clone()])?,
            None => js.undefined(),
        };
        js.call_static(
            &self.port,
            "finish",
            &[self.member.clone(), js.get_static(cmd, "id")?, outcome, drive],
        )
    }
    async fn factory(&self, job: &Scope<J>, kind: &str, inputs: (&J::Value, &J::Value)) -> JsResult<J> {
        let js = self.live.team.js;
        let launched = self.live.host(
            "startFactory",
            &[
                self.get(kind)?,
                self.get("receiver")?,
                inputs.0.clone(),
                inputs.1.clone(),
            ],
        )?;
        if js.equal(&js.get(&launched, "kind")?, &js.string("pending")) {
            return job.wait_result(Ok(js.get(&launched, "promise")?)).await;
        }
        let value = js.get(&launched, "value")?;
        if kind == "workerFactory" {
            Ok(value)
        } else {
            job.wait_result(Ok(value)).await
        }
    }
    async fn prepare(&mut self, job: &Scope<J>, cmd: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let req = js.get(cmd, "request")?;
        let source = js.get(&js.get(cmd, "select")?, "key")?;
        let (agent, projection) = match js.text(&source).as_deref() {
            Some("factory") => (
                self.factory(job, "workerFactory", (&req, signal)).await?,
                js.undefined(),
            ),
            Some("template") => (self.get("lead")?, self.get("projection")?),
            other => {
                let base = self.get(if other == Some("worker") {
                    "workerTemplate"
                } else {
                    "lead"
                })?;
                (
                    self.live.host("cloneAgent", &[base, js.get(cmd, "definition")?])?,
                    js.undefined(),
                )
            }
        };
        let overlay = if js.equal(&js.get(&self.get("overlay")?, "op")?, &js.string("finish")) {
            js.undefined()
        } else {
            self.factory(job, "workerSessionOptionsFactory", (&req, signal)).await?
        };
        // int32y run-worker-setup.ts:170
        js.call_labeled(signal, ("throwIfAborted", "signal.throwIfAborted"), &[])?;
        let entries = if js.nullish(&overlay) {
            js.undefined()
        } else {
            js.call(&js.global_value("Object")?, "entries", from_ref(&overlay))?
        };
        let choice = if js.nullish(&projection) {
            let facts = self.live.host(
                "overlayFacts",
                &[
                    source,
                    self.get("inheritLeadTools")?,
                    agent.clone(),
                    self.get("base")?,
                    self.get("host")?,
                    entries.clone(),
                    self.live.host("overlayType", &[overlay])?,
                ],
            )?;
            worker_policy(js, "teamPortWorkerOverlay", &encode(js, facts)?)?
        } else {
            projection
        };
        self.project(cmd, choice, (agent, entries))
    }
    fn project(&mut self, cmd: &J::Value, choice: J::Value, inputs: (J::Value, J::Value)) -> JsResult<J> {
        let js = self.live.team.js;
        let template = js.get(&choice, "template")?;
        if js.truthy(&template) {
            let agent = self.get("host")?;
            let tools = self.live.inherited_tools(&agent)?;
            let catalog = js.record(&[("tools", tools), ("lifecycle", js.undefined())])?;
            self.prepared = Some(Prepared { agent, catalog });
            return self.live.host(
                "templateOutcome",
                &[template, js.get(&js.get(cmd, "request")?, "name")?],
            );
        }
        self.configure(cmd, &choice, inputs)
    }
}

fn settlement_error<J: Js>(
    js: J,
    plan: &J::Value,
    (timer, parent, failure): (J::Value, J::Value, J::Value),
) -> JsResult<J> {
    let key = js.get(&js.get(plan, "action")?, "key")?;
    match js.text(&key).as_deref() {
        Some("timer") => Err(js.throw(js.get(&timer, "reason")?)),
        Some("timeout") => {
            Err(js.throw(js.new_instance("DOMException", &[js.get(plan, "message")?, js.get(plan, "errorName")?])?))
        }
        Some("abort") => Err(js.throw(js.get(&parent, "reason")?)),
        Some("rethrow") => Err(js.throw(failure)),
        _ => Err(js.throw(js.new_instance("Error", &[js.get(plan, "message")?])?)),
    }
}

fn worker_policy<J: Js>(js: J, operation: &str, facts: &Value) -> JsResult<J> {
    let plan = crate::team::host_ports::dispatch(operation, facts).map_err(|fault| default_fault(js, fault))?;
    decode(js, plan)
}

pub(in crate::js_glue::session) fn guards<J: Js>(js: J, [lead, common, worker, capture]: [J::Value; 4]) -> JsResult<J> {
    // User hook iterators run before either guard lookup. Delay the final map
    // until both comparisons, including when Array.prototype.map is overridden.
    let hooks = js.invoke(&capture, &js.undefined(), &[common, worker.clone(), lead.clone()])?;
    let interceptors = js.get(&lead, "interceptors")?;
    let approvals = js.get(&lead, "approvals")?;
    let facts = js.record(&[
        ("interceptors", js.opt_get(&interceptors, "length")?),
        (
            "sameInterceptors",
            js.boolean(js.equal(&interceptors, &js.opt_get(&worker, "interceptors")?)),
        ),
        ("approvals", js.boolean(!js.is_undefined(&approvals))),
        (
            "sameApprovals",
            js.boolean(js.equal(&approvals, &js.opt_get(&worker, "approvals")?)),
        ),
        ("hooks", js.invoke(&hooks, &js.undefined(), &[])?),
    ])?;
    worker_policy(js, "teamPortWorkerGuards", &encode(js, facts)?)
}
