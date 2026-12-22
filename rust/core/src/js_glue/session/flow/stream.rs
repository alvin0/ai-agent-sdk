use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    pub(super) fn stream(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = js.get(d, "owner")?;
        let config = js.get(d, "configuration")?;
        let controller = js.new_instance("AbortController", &[])?;
        let profile = self.profile(&owner)?;
        let limits = [js.get(&profile, "maxEvents")?, js.get(&profile, "maxBytes")?];
        let grant = js.get(d, "grant")?;
        let events = if self.flag(&grant, "independent")? {
            js.construct(&js.get(&self.runtime, "RunEventsHandle")?, &limits)?
        } else {
            self.h(
                "queue",
                &[
                    js.record(&[
                        ("maxEvents", limits[0].clone()),
                        ("maxBytes", limits[1].clone()),
                        ("drained", js.boolean(true)),
                    ])?,
                    js.string(""),
                ],
            )?
        };
        let sealing = if js.is_undefined(&config) {
            js.undefined()
        } else {
            js.new_instance("AbortController", &[])?
        };
        let track = js.get(&grant, "track")?;
        let delivery = self.h(
            "streamDelivery",
            &[
                events.clone(),
                controller.clone(),
                sealing.clone(),
                js.boolean(!js.is_undefined(&js.opt_get(&config, "prepareTools")?)),
                track.clone(),
            ],
        )?;
        let tracker = js.opt_get(&config, "lifecycleTracker")?;
        let ids = self.stream_identity(&profile, &owner)?;
        let id = js.get(&ids, "runId")?;
        self.scope(d, &controller)?;
        if js.truthy(&track) {
            self.lifecycle_stream(d, tracker, (&id, &delivery))?;
        }
        let stream = js.record(&[
            ("events", events.clone()),
            ("traceId", js.get(&ids, "traceId")?),
            ("reportTraceId", js.get(&ids, "reportTraceId")?),
            ("parentSpanId", js.get(&ids, "parentSpanId")?),
            ("firstModel", js.get(&ids, "firstModel")?),
            ("notify", js.get(&delivery, "notify")?),
            ("sourceSnapshots", js.get(&delivery, "sourceSnapshots")?),
            ("sealing", js.opt_get(&sealing, "signal")?),
        ])?;
        js.set(d, "stream", &stream)?;
        js.set(d, "runId", &id)?;
        js.set(d, "openingProfile", &profile)?;
        self.open_stream(d, controller, delivery)
    }
    fn stream_identity(&self, profile: &J::Value, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.is(&js.get(profile, "bindings")?, "streamIdentity", "fresh")? {
            self.h("memberIdentity", &[])
        } else {
            js.record(&[
                ("firstModel", js.undefined()),
                ("runId", self.h("runTraceId", &[])?),
                (
                    "traceId",
                    js.get(&self.h("sessionInputs", &[js.get(owner, "options")?])?, "traceId")?,
                ),
                ("reportTraceId", self.h("runTraceId", &[])?),
                ("parentSpanId", self.h("runSpanId", &[])?),
            ])
        }
    }
    fn lifecycle_stream(
        &self,
        d: &J::Value,
        tracker: J::Value,
        (id, delivery): (&J::Value, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.js;
        let grant = js.get(d, "grant")?;
        let state = js.get(d, "state")?;
        let owner = js.get(d, "owner")?;
        let config = js.get(d, "configuration")?;
        if self.is(&js.get(&grant, "run")?, "tracker", "register")? {
            let weak = js.new_instance("WeakRef", std::slice::from_ref(&owner))?;
            js.call(&tracker, "add", &[owner, weak.clone()])?;
            js.set(
                &state,
                "tracking",
                &js.record(&[("tracker", tracker), ("reference", weak)])?,
            )?;
        }
        js.set(
            &state,
            "lifecycleRun",
            &js.record(&[
                ("runId", id.clone()),
                (
                    "oneShot",
                    js.boolean(js.equal(&js.opt_get(&config, "oneShot")?, &js.boolean(true))),
                ),
                ("publish", js.get(delivery, "closingEvent")?),
            ])?,
        )?;
        Ok(())
    }
    fn open_stream(&self, d: &J::Value, controller: J::Value, delivery: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.get(d, "state")?;
        let id = js.get(d, "runId")?;
        let ids = js.get(d, "stream")?;
        let events = js.get(&ids, "events")?;
        let profile = js.get(d, "openingProfile")?;
        let (trace, running) = if self.flag(&state, "openObserved")? && self.is(&profile, "opening", "synchronous")? {
            self.prepare(d)?;
            let opened = js.call(
                &state,
                "openObserved",
                &[
                    js.get(d, "command")?,
                    js.get(d, "effects")?,
                    self.bind(d, Self::publish)?,
                    events,
                ],
            )?;
            let trace = js.get(&opened, "traceId")?;
            js.set(d, "opened", &opened)?;
            (
                trace,
                self.later(self.bind(d, |f, d, _| f.finish(d, f.js.get(&f.js.get(d, "opened")?, "run")?))?)?,
            )
        } else {
            (
                js.get(&ids, "reportTraceId")?,
                self.later(self.bind(d, Self::deferred_drive)?)?,
            )
        };
        let done = self.track(d, controller, running)?;
        js.call(&delivery, "expose", &[id, trace, done])
    }
    pub(super) fn deferred_drive(&self, d: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&js.get(d, "runId")?) {
            js.set(d, "runId", &self.h("runTraceId", &[])?)?;
        }
        self.h(
            "adopt",
            &[self.bind(d, |f, d, _| {
                if let Err(error) = f.prepare(d) {
                    f.h("expireReleaseActive", &[f.js.get(d, "state")?])?;
                    return Err(error);
                }
                f.finish(
                    d,
                    f.bind(d, |f, d, _| {
                        let js = f.js;
                        let state = js.get(d, "state")?;
                        let drive = js.get(&state, "drive")?;
                        let args = [
                            js.get(d, "command")?,
                            js.get(d, "effects")?,
                            f.bind(d, Self::publish)?,
                            js.opt_get(&js.get(d, "stream")?, "events")?,
                        ];
                        js.invoke(&drive, &state, &args)
                            .or_else(|e| js.member_failure(&drive, "d.state.drive", e))
                    })?,
                )
            })?],
        )
    }
    fn finish(&self, d: &J::Value, run: J::Value) -> JsResult<J> {
        let js = self.js;
        let success = js.get(&js.get(&js.get(d, "grant")?, "run")?, "success")?;
        self.h(
            "finishDrive",
            &[
                js.get(d, "owner")?,
                js.get(d, "state")?,
                js.get(d, "effects")?,
                js.get(&js.get(d, "scope")?, "signal")?,
                success,
                run,
            ],
        )
    }
}
