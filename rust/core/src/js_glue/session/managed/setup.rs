//! One setup owns the factory calls, their abort scope and the eventual
//! publication or release of the constructed session.
use super::{Js, JsResult, Live, Scope, from_ref};
mod session;

struct Setup<J: Js> {
    live: Live<J>,
    engine: J::Value,
    input: J::Value,
    member: J::Value,
    parent: J::Value,
    timeout: J::Value,
    visitor: J::Value,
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
            engine: self.field("team", "workerSetup")?,
            input: self.get("setup")?,
            member,
            parent,
            timeout,
            visitor: self.get("reportWorker")?,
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
        let start = js.call(
            &self.engine,
            "beginWorkerSetup",
            &[
                self.member.clone(),
                self.live.host("runStamp", &[])?,
                self.get("source")?,
                self.get("leadInstructions")?,
                self.get("workerInstructions")?,
            ],
        )?;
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
                self.live.host(
                    "setupSettlement",
                    &[
                        result.clone(),
                        js.boolean(self.prepared.is_some()),
                        js.boolean(failure.is_some()),
                        js.get(&self.parent, "aborted")?,
                        js.boolean(!js.nullish(&js.opt_get(&timer, "reason")?)),
                    ],
                )?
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
            let target = js.record(&[("agent", p.agent.clone()), ("catalog", p.catalog.clone())])?;
            return js.call(&js.global_value("Object")?, "assign", &[target, result]);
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
            Some(p) => self.live.host(
                "workerDriveFacts",
                &[p.agent.clone(), self.timeout.clone(), self.visitor.clone()],
            )?,
            None => js.undefined(),
        };
        let receipt = js.record(&[
            ("member", self.member.clone()),
            ("id", js.get(cmd, "id")?),
            ("stamp", self.live.host("runStamp", &[])?),
            ("outcome", outcome),
            ("drive", drive),
        ])?;
        js.call(&self.engine, "finishWorkerSetup", &[receipt])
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
        js.call(signal, "throwIfAborted", &[])?;
        let entries = if js.nullish(&overlay) {
            js.undefined()
        } else {
            js.call(&js.global_value("Object")?, "entries", from_ref(&overlay))?
        };
        let choice = if js.nullish(&projection) {
            self.live.host(
                "workerOverlay",
                &[
                    source,
                    self.get("inheritLeadTools")?,
                    agent.clone(),
                    self.get("base")?,
                    self.get("host")?,
                    entries.clone(),
                    self.live.host("overlayType", &[overlay])?,
                ],
            )?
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
                "copyLayers",
                &[
                    template,
                    js.record(&[("agentId", js.get(&js.get(cmd, "request")?, "name")?)])?,
                ],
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
