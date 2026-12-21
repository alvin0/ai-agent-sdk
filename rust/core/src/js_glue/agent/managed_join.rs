use super::{Js, JsResult};
use crate::js_glue::{callback::bind_callback, promise::promise, team_signals::abortable};

pub(super) fn run<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let host = js.get(&args, "0")?;
    let signal = js.get(&args, "1")?;
    let settlements = js.get(&host, "settlements")?;
    let team = js.get(&host, "team")?;
    let lead = js.get(&host, "leadName")?;
    let runtime = js.call(&hooks, "requireTeamRuntime", &[])?;
    let guard = js.construct(
        &js.get(&hooks, "ManagedSynthesisGuard")?,
        &[js.get(&settlements, "deliveredRevision")?],
    )?;
    let state = js.record(&[
        ("host", host),
        ("signal", signal),
        ("settlements", settlements),
        ("team", team),
        ("lead", lead),
        ("guard", guard),
        ("hooks", hooks),
        ("runtime", runtime),
    ])?;
    let join = Join { js, state };
    promise(js, |scope| async move {
        let outcome = scope.wait_result(join.task()).await;
        join.call("guard", "dispose", &[])?;
        outcome?;
        Ok(js.undefined())
    })
}

struct Join<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Join<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn task(&self) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        for name in [
            "outstanding",
            "synthesis",
            "joinCollaboration",
            "joinMembers",
            "joinClosing",
            "awaitLead",
            "reports",
            "deferReports",
            "flushReports",
            "observeSynthesis",
            "preparing",
            "inputs",
            "workers",
            "exhausted",
            "synthesisExhausted",
            "wakeLead",
        ] {
            let callback = bind_callback(js, &self.state, move |[state, value, _]| {
                Join { js, state }.effect(name, value)
            })?;
            js.call(&callbacks, "set", &[js.string(name), callback])?;
        }
        let task = self.call("runtime", "teamManagedJoinTask", &[])?;
        let host = self.call("hooks", "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let options = js.record(&[
            ("signal", self.get("signal")?),
            ("settleAfterAbort", js.boolean(true)),
            ("opaqueErrors", js.boolean(true)),
        ])?;
        self.call("hooks", "runRustTask", &[task, host, options])
    }

    fn effect(self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "outstanding" | "workers" => self.workers(name == "outstanding"),
            "synthesis" => self.call("host", "needsSynthesis", &[]),
            "joinCollaboration" | "joinMembers" => self.call("host", name, &[self.get("signal")?]),
            "joinClosing" => self.closing(),
            "awaitLead" => promise(js, |scope| async move {
                scope
                    .wait_result(self.call("team", "whenIdle", &[self.get("lead")?, self.get("signal")?]))
                    .await?;
                self.call("settlements", "throwLeadFailure", &[])
            }),
            "reports" => js.get(&self.get("settlements")?, "hasPending"),
            "deferReports" => self.call("settlements", "deferReports", &[]),
            "flushReports" => {
                let signal = self.get("signal")?;
                abortable(
                    js,
                    self.call("settlements", "whenFlushed", std::slice::from_ref(&signal))?,
                    &signal,
                )
            }
            "observeSynthesis" => self.call(
                "guard",
                "observe",
                &[js.get(&self.get("settlements")?, "deliveredRevision")?, value],
            ),
            "preparing" => Ok(js.boolean(self.preparing()? > 0.0)),
            "inputs" => self.call("host", "hasInputs", &[]),
            "exhausted" => js.get(&self.get("guard")?, "exhausted"),
            "synthesisExhausted" => self.exhausted(),
            "wakeLead" => self.wake(value),
            _ => Err(js.error("Error", "Unknown managed join effect")),
        }
    }

    fn preparing(&self) -> JsResult<J, f64> {
        let js = self.js;
        Ok(js
            .numeric(&js.get(&self.call("host", "preparing", &[])?, "length")?)
            .unwrap_or_default())
    }

    fn workers(&self, count: bool) -> JsResult<J> {
        let js = self.js;
        let mut busy = 0.0;
        let items = self.call("host", "workers", &[])?;
        for worker in js.elements(&js.call(&js.global_value("Array")?, "from", &[items])?)? {
            if !js.truthy(&self.call("host", "workerBusy", &[worker])?) {
                continue;
            }
            if !count {
                return Ok(js.boolean(true));
            }
            busy += 1.0;
        }
        if count {
            Ok(js.number(busy + self.preparing()?))
        } else {
            Ok(js.boolean(false))
        }
    }

    fn closing(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let items = self.call("host", "closing", &[])?;
            let items = js.call(&js.global_value("Array")?, "from", &[items])?;
            let all = js.call(&js.global_value("Promise")?, "all", &[items])?;
            scope.wait_result(abortable(js, all, &self.get("signal")?)).await?;
            Ok(js.undefined())
        })
    }

    fn exhausted(&self) -> JsResult<J> {
        let js = self.js;
        let guard = self.get("guard")?;
        let event = js.record(&[
            ("kind", js.string("budget")),
            ("member", self.get("lead")?),
            ("budget", js.string("synthesis")),
            ("action", js.string("exhausted")),
            ("used", js.get(&guard, "used")?),
            ("limit", js.get(&guard, "limit")?),
        ])?;
        self.call("hooks", "recordTeamTimeline", &[self.get("team")?, event])
    }

    fn wake(&self, prompt: J::Value) -> JsResult<J> {
        let js = self.js;
        self.call("guard", "wake", &[])?;
        let lead = self.call("host", "lead", &[])?;
        let source = js.record(&[("kind", js.string("app")), ("producer", js.string("managed-team"))])?;
        let content = js.array(&[js.record(&[("type", js.string("text")), ("text", prompt)])?])?;
        let message = self.call(
            "hooks",
            "createUserMessage",
            &[js.record(&[("source", source), ("content", content)])?],
        )?;
        js.call(&lead, "inject", &[message])?;
        self.call("team", "wake", &[self.get("lead")?, js.string("synthesis")])
    }
}
