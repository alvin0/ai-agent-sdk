//! One setup owns the factory calls, their abort scope and the eventual
//! publication or release of the constructed session.
use super::{Js, JsResult, Live, Scope, from_ref};
use crate::js_glue::sync_policy::{decode, default_fault, encode};
use serde_json::{Value, json};
pub(in crate::js_glue::session) mod capture;
pub(super) mod hooks;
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
    async fn run(mut self, mut job: Scope<J>) -> JsResult<J> {
        let js = self.live.team.js;
        let start = self.begin()?;
        // The batch ports return internal promises. Keep user factory results
        // on the ordinary reaction path, including custom thenables.
        job.channel = self.live.team.completions.clone();
        let cmd = job.wait_result(Ok(start)).await?;
        job.channel = None;
        let scope = self.live.host(
            "workerSetupScope",
            &[self.parent.clone(), js.get_static(&cmd, "timeoutMs")?],
        )?;
        let signal = js.get_static(&scope, "signal")?;
        let timer = js.get_static(&scope, "deadline")?;
        // Preparation precedes outcome construction. A throwing getter can
        // leave both a session to release and an exception to propagate.
        let (outcome, failure) = match self.prepare(&job, &cmd, &signal).await {
            Ok(outcome) => (Ok(outcome), None),
            Err(e) => {
                let cause = js.caught(e)?;
                (self.failure(&cause), Some(cause))
            }
        };
        let completion = async {
            let pending = self.finish(&cmd, self.prepared.as_ref(), outcome?)?;
            drop(cmd);
            job.channel = self.live.team.completions.clone();
            let result = job.wait_result(Ok(pending)).await?;
            job.channel = None;
            let [mail, settlement] = js.read_slots(&result, ["mail", "settlement"])?;
            if !js.is_undefined(&mail) {
                self.hand_over(&job, (&result, mail), signal).await?;
            }
            let plan = if js.is_undefined(&settlement) {
                self.failure_plan(&result, failure.is_some(), &timer)?
            } else {
                settlement
            };
            Ok((result, plan))
        }
        .await;
        js.call_static(&scope, "dispose", &[])?;
        drop(scope);
        let (result, plan) = match completion {
            Err(e) => {
                self.release(self.prepared.as_ref())?;
                return Err(e);
            }
            Ok(pair) => pair,
        };
        self.settle(failure, (result, plan), timer)
    }
    /// The host sends the task by itself, and the results that the worker depends on. The setup ends after that.
    async fn hand_over(
        &self,
        job: &Scope<J>,
        (result, mail): (&J::Value, J::Value),
        signal: J::Value,
    ) -> JsResult<J, ()> {
        let js = self.live.team.js;
        let live = &self.live;
        let (reply, cause) = live.deliver_row(job, &mail, signal.clone()).await?;
        let failed = if live.terminal()? {
            js.undefined()
        } else {
            live.finish_row(reply)?
        };
        if let Some(cause) = cause {
            return Err(js.throw(cause));
        }
        if !js.is_undefined(&failed) {
            return Err(js.throw(js.new_instance("Error", &[js.get_static(&failed, "fault")?])?));
        }
        let rows = live.host("stageStart", &[live.get("engine")?, self.member.clone()])?;
        if js.nullish(&rows) {
            return Ok(());
        }
        for row in js.elements(&rows)? {
            let (reply, _) = live.deliver_row(job, &row, signal.clone()).await?;
            if live.terminal()? {
                return Ok(());
            }
            let failed = live.finish_row(reply)?;
            if !js.is_undefined(&failed) {
                js.set_static(result, "worker", &failed)?;
            }
        }
        Ok(())
    }
    fn failure_plan(&self, result: &J::Value, thrown: bool, deadline: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let aborted = js.get_static(&self.parent, "aborted")?;
        let timer = !js.nullish(&js.opt_get_static(deadline, "reason")?);
        let optional = |key| {
            if js.has(result, key)? {
                js.get(result, key)
            } else {
                Ok(js.undefined())
            }
        };
        let kind = js.get_static(result, "kind")?;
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
        if js.truthy(&js.get_static(&plan, "release")?) {
            self.release(self.prepared.as_ref())?;
        }
        let key = js.get_static(&js.get_static(&plan, "action")?, "key")?;
        if js.equal(&key, &js.string("ready")) {
            let launch = js.get_static(&result, "launch")?;
            if !js.is_undefined(&launch) && !js.equal(&js.get_static(&launch, "slot")?, &self.member) {
                self.release(self.prepared.as_ref())?;
                return Err(js.error("Error", "Invalid Rust worker setup receipt batch"));
            }
            let p = self
                .prepared
                .as_ref()
                .ok_or_else(|| js.throw(failure.clone().unwrap_or_else(|| js.undefined())))?;
            let worker = js.record_static(&[("agent", p.agent.clone()), ("catalog", p.catalog.clone())])?;
            return self.live.host("copyLayers", &[worker, result]);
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
            js.get_static(&self.parent, "aborted")?,
        ])?;
        crate::js_glue::diagnostic_error::dispatch(js, &args)
    }
    fn release(&self, prepared: Option<&Prepared<J::Value>>) -> JsResult<J, ()> {
        let js = self.live.team.js;
        if let Some(p) = prepared
            && !js.equal(&p.agent, &self.get("host")?)
        {
            self.live.ignore(&js.call_static(&p.agent, "close", &[])?)?;
        }
        Ok(())
    }
    async fn factory(&self, job: &Scope<J>, kind: &str, inputs: (&J::Value, &J::Value)) -> JsResult<J> {
        let js = self.live.team.js;
        let launched = self.live.host(
            "startFactory",
            &[
                self.get(kind)?,
                self.get("receiver")?,
                self.live.frozen(inputs.0.clone())?,
                inputs.1.clone(),
            ],
        )?;
        if js.equal(&js.get_static(&launched, "kind")?, &js.string("pending")) {
            return job.wait_result(Ok(js.get_static(&launched, "promise")?)).await;
        }
        let value = js.get_static(&launched, "value")?;
        if kind == "workerFactory" {
            Ok(value)
        } else {
            job.wait_result(Ok(value)).await
        }
    }
    async fn prepare(&mut self, job: &Scope<J>, cmd: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.live.team.js;
        let req = js.get_static(cmd, "request")?;
        let source = js.get_static(&js.get_static(cmd, "select")?, "key")?;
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
                    self.live
                        .host("cloneAgent", &[base, js.get_static(cmd, "definition")?])?,
                    js.undefined(),
                )
            }
        };
        let overlay = if js.equal(&js.get_static(&self.get("overlay")?, "op")?, &js.string("finish")) {
            js.undefined()
        } else {
            self.factory(job, "workerSessionOptionsFactory", (&req, signal)).await?
        };
        // int32y run-worker-setup.ts:170
        js.call_labeled(signal, ("throwIfAborted", "signal.throwIfAborted"), &[])?;
        let entries = if js.nullish(&overlay) {
            js.undefined()
        } else {
            js.call_static(&js.global_value("Object")?, "entries", from_ref(&overlay))?
        };
        let choice = if js.nullish(&projection) {
            let facts = capture::overlay_facts(
                js,
                [
                    source,
                    self.get("inheritLeadTools")?,
                    agent.clone(),
                    self.get("base")?,
                    self.get("host")?,
                    entries.clone(),
                    js.string(hooks::tag(js, &overlay)?),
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
        let template = js.get_static(&choice, "template")?;
        if js.truthy(&template) {
            let agent = self.get("host")?;
            let tools = self.live.inherited_tools(&agent)?;
            let catalog = js.record_static(&[("tools", tools), ("lifecycle", js.undefined())])?;
            self.prepared = Some(Prepared { agent, catalog });
            let name = js.get_static(&js.get_static(cmd, "request")?, "name")?;
            let identity = js.record_static(&[("agentId", name)])?;
            return self.live.host("copyLayers", &[template, identity]);
        }
        self.configure(cmd, &choice, inputs)
    }
}

fn settlement_error<J: Js>(
    js: J,
    plan: &J::Value,
    (timer, parent, failure): (J::Value, J::Value, J::Value),
) -> JsResult<J> {
    let key = js.get_static(&js.get_static(plan, "action")?, "key")?;
    match js.text(&key).as_deref() {
        Some("timer") => Err(js.throw(js.get_static(&timer, "reason")?)),
        Some("timeout") => Err(js.throw(js.new_instance(
            "DOMException",
            &[js.get_static(plan, "message")?, js.get_static(plan, "errorName")?],
        )?)),
        Some("abort") => Err(js.throw(js.get_static(&parent, "reason")?)),
        Some("rethrow") => Err(js.throw(failure)),
        _ => Err(js.throw(js.new_instance("Error", &[js.get_static(plan, "message")?])?)),
    }
}

fn worker_policy<J: Js>(js: J, operation: &str, facts: &Value) -> JsResult<J> {
    let plan = crate::team::host_ports::dispatch(operation, facts).map_err(|fault| default_fault(js, fault))?;
    decode(js, plan)
}
