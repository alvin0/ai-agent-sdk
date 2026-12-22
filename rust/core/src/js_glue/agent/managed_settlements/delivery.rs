use super::{Js, JsResult, PRODUCER, Settlements};

impl<J: Js> Settlements<J> {
    pub(super) fn batch_coverage(&self, coverage: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(&self.host("signal")?, "aborted")?) {
            return Ok(js.undefined());
        }
        let body = js.stringify(js.record(&[("coverage", coverage)])?)?;
        let message = concat(js, "Managed batch settlement: ", body)?;
        self.inject(message)?;
        self.publish(js.string("injection"), js.array(&[])?)?;
        for worker in self.workers()? {
            if js.truthy(&js.get(&worker, "leadDriven")?) {
                self.wake(worker)?;
                break;
            }
        }
        Ok(js.undefined())
    }

    pub(super) fn notify(&self, worker: J::Value) -> JsResult<J> {
        let js = self.js;
        let queue = self.bind(|state, [worker, _]| state.queue_outcome(worker))?;
        let wake = self.bind(|state, [worker, _]| state.wake(worker))?;
        let bind = |function| js.bind_private(&function, &[js.undefined(), worker.clone()]);
        let callbacks = js.record(&[
            ("queue", bind(queue)?),
            ("wake", bind(wake)?),
            ("defer", self.bind(|state, _| state.defer_reports())?),
            ("flush", self.bind(|state, _| state.flush())?),
        ])?;
        self.helper("managedTask", &[js.string("settlementNotify"), callbacks])
    }

    fn queue_outcome(&self, worker: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(&self.host("signal")?, "aborted")?) {
            return Ok(js.null());
        }
        let name = self.worker_name(&worker)?;
        let current = js.call(&self.host("workers")?, "get", std::slice::from_ref(&name))?;
        if !js.equal(&current, &worker) {
            return Ok(js.null());
        }
        js.call(&self.internal()?, "releaseSlot", &[name])?;
        let member = self.find_member(&self.worker_name(&worker)?)?;
        let outcome = if js.is_undefined(&member) || self.active_status(&js.get(&member, "status")?) {
            js.undefined()
        } else {
            js.get(&member, "outcome")?
        };
        self.queue(worker, outcome)?;
        js.get(&self.host_call("lead", &[])?, "isRunning")
    }

    pub(super) fn wake(&self, worker: J::Value) -> JsResult<J> {
        let js = self.js;
        let effect = self.bind(|state, [worker, kind]| state.wake_fact(&worker, kind))?;
        let effect = js.bind_private(&effect, &[js.undefined(), worker])?;
        let wake = self.helper("agentPolicy", &[js.string("teamSettlementWake"), js.null(), effect])?;
        if js.truthy(&wake) {
            // A disposed team may reject a wake after delivery has already succeeded.
            if let Err(error) = self
                .host("leadName")
                .and_then(|lead| self.team_call("wake", &[lead, js.string("settlement")]))
            {
                js.caught(error)?;
            }
        }
        Ok(js.undefined())
    }

    fn wake_fact(&self, worker: &J::Value, kind: J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(&kind).as_deref() {
            Some("aborted") => {
                let aborted = js.opt_get(&self.host_call("invocationSignal", &[])?, "aborted")?;
                Ok(js.boolean(js.equal(&aborted, &js.boolean(true))))
            }
            Some("running") => js.get(&self.host_call("lead", &[])?, "isRunning"),
            Some("disabled") => {
                let disabled = js.get(&self.host("options")?, "autoLeadCoordination")?;
                Ok(js.boolean(js.equal(&disabled, &js.boolean(false))))
            }
            Some("leadDriven") => js.get(worker, "leadDriven"),
            Some("joining") => self.host_call("joining", &[]),
            _ => Ok(js.undefined()),
        }
    }

    pub(super) fn flush(&self) -> JsResult<J> {
        let js = self.js;
        if !self.has_pending()? {
            return js.call(&js.global_value("Promise")?, "resolve", &[js.boolean(false)]);
        }
        let notice = js.record(&[
            ("team", self.host("team")?),
            ("leadName", self.host("leadName")?),
            ("signal", self.host("signal")?),
        ])?;
        let callback = |invoke| js.bind_private(&self.bind(invoke)?, &[js.undefined(), notice.clone()]);
        let callbacks = js.record(&[
            (
                "collect",
                callback(|state, [notice, limit]| state.collect(&notice, limit))?,
            ),
            ("send", callback(|state, [notice, _]| state.send(&notice))?),
            (
                "inject",
                callback(|state, [notice, _]| state.inject(state.js.get(&notice, "message")?))?,
            ),
            (
                "publish",
                callback(|state, [notice, delivery]| state.publish(delivery, state.js.get(&notice, "workers")?))?,
            ),
            (
                "defer",
                self.bind(|state, _| {
                    if state.has_pending()? {
                        state.defer_reports()?;
                    }
                    Ok(state.js.undefined())
                })?,
            ),
        ])?;
        self.helper("managedTask", &[js.string("settlementFlush"), callbacks])
    }

    fn drain(&self, limit: J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let iter = self.pending("keys", &[])?;
        let mut workers = Vec::new();
        let limit = js.numeric(&limit).unwrap_or_default();
        for slot in 0_u32.. {
            if f64::from(slot) >= limit {
                break;
            }
            let item = js.call(&iter, "next", &[])?;
            if js.truthy(&js.get(&item, "done")?) {
                break;
            }
            workers.push(js.get(&item, "value")?);
        }
        Ok(workers)
    }

    fn collect(&self, notice: &J::Value, limit: J::Value) -> JsResult<J> {
        let js = self.js;
        let workers = self.drain(limit)?;
        let mut entries = Vec::with_capacity(workers.len());
        for worker in workers {
            let outcome = self.pending("get", std::slice::from_ref(&worker))?;
            self.pending("delete", std::slice::from_ref(&worker))?;
            entries.push((worker, outcome));
        }
        let Some((first, _)) = entries.first() else {
            return Ok(js.null());
        };
        if js.truthy(&js.get(&js.get(notice, "signal")?, "aborted")?) {
            return Ok(js.null());
        }
        let outcomes = js.new_instance("Map", &[])?;
        let known = js.new_instance("Set", &[])?;
        let mut names = Vec::with_capacity(entries.len());
        for (worker, outcome) in &entries {
            if !js.is_undefined(outcome) {
                js.call(&outcomes, "set", &[self.worker_name(worker)?, outcome.clone()])?;
            }
            names.push(self.worker_name(worker)?);
            js.call(&known, "add", std::slice::from_ref(worker))?;
        }
        let team = js.get(notice, "team")?;
        let count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
        let limit = js.get(&team, "messageByteLimit")?;
        let budget =
            crate::interop::managed_settlement_budget(js.numeric(&limit).unwrap_or(f64::NAN), f64::from(count));
        let internal = self.helper("teamInternals", &[team])?;
        let results = js.call(
            &internal,
            "takeResults",
            &[
                js.get(notice, "leadName")?,
                js.array(&names)?,
                js.number(budget),
                outcomes,
            ],
        )?;
        let items = js.elements(&results)?;
        if items.is_empty() {
            return Ok(js.boolean(false));
        }
        let reported = items
            .iter()
            .map(|item| js.get(item, "worker"))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.set(notice, "workers", &js.array(&reported)?)?;
        js.set(notice, "from", &self.worker_name(first)?)?;
        let remaining = self.remaining(&known)?;
        let input = js.record(&[
            ("results", js.stringify(results)?),
            ("remaining", remaining),
            ("following", self.pending_size()?),
        ])?;
        let message = self.helper("agentPolicy", &[js.string("teamManagedSettlementReport"), input])?;
        js.set(notice, "message", &message)?;
        Ok(js.boolean(true))
    }

    fn remaining(&self, known: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut remaining = Vec::new();
        for worker in self.workers()? {
            if !js.truthy(&js.get(&worker, "closing")?)
                && !js.truthy(&js.call(known, "has", std::slice::from_ref(&worker))?)
                && self.active_status(&js.get(&worker, "status")?)
            {
                remaining.push(self.worker_name(&worker)?);
            }
        }
        js.array(&remaining)
    }

    fn send(&self, notice: &J::Value) -> JsResult<J> {
        let js = self.js;
        let request = self.helper(
            "managedTeamNoticeRequest",
            &[
                js.record(&[
                    ("from", js.get(notice, "from")?),
                    ("target", js.get(notice, "leadName")?),
                    ("message", js.get(notice, "message")?),
                    ("delivery", js.string("quiet")),
                    ("signal", js.get(notice, "signal")?),
                ])?,
                js.string(PRODUCER),
            ],
        )?;
        let send = js.call(&js.get(notice, "team")?, "sendMessage", &[request])?;
        js.call(&send, "then", &[js.function(move |_| Ok(js.undefined()))?])
    }

    fn inject(&self, text: J::Value) -> JsResult<J> {
        let js = self.js;
        let lead = self.host_call("lead", &[])?;
        let inject = js.get(&lead, "inject")?;
        let message = self.helper(
            "createUserMessage",
            &[js.record(&[
                (
                    "source",
                    js.record(&[("kind", js.string("app")), ("producer", js.string(PRODUCER))])?,
                ),
                (
                    "content",
                    js.array(&[js.record(&[("type", js.string("text")), ("text", text)])?])?,
                ),
            ])?],
        )?;
        js.invoke(&inject, &lead, &[message])
    }

    fn publish(&self, delivery: J::Value, workers: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = js.record(&[
            ("kind", js.string("notice-delivered")),
            ("member", self.host("leadName")?),
            ("workers", workers),
            ("delivery", delivery),
        ])?;
        self.helper("recordTeamTimeline", &[self.host("team")?, event])?;
        self.revision("managedDeliver")?;
        Ok(js.undefined())
    }
}

pub(super) fn concat<J: Js>(js: J, first: &str, second: J::Value) -> JsResult<J> {
    let prefix = js.string(first);
    let method = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
    js.invoke(&method, &prefix, &[second])
}
