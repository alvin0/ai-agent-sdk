use super::{Js, JsResult, Live};

impl<J: Js> Live<J> {
    pub(super) fn park_drive(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let frame = self.arg(args, 0);
        let [member, waiting, effects, submit, fail, receive] =
            js.read_slots(&frame, ["member", "waiting", "effects", "submit", "fail", "receive"])?;
        if js.equal(&js.get_static(&waiting, "route")?, &js.string("persist")) {
            let store = self.get("persistence")?;
            let resume = js.get_static(&store, "resume")?;
            js.invoke(
                &resume,
                &store,
                &[
                    js.get_static(&waiting, "memory")?,
                    js.get_static(&waiting, "effect")?,
                    js.get_static(&effects, "signal")?,
                    submit,
                    fail,
                ],
            )?;
            return self.empty();
        }
        if js.equal(&js.get_static(&waiting, "route")?, &js.string("cancel")) {
            let cancel = self.require_port(self.get("cancelMember")?, "cancel")?;
            let [id, target] = js.read_slots(&js.get_static(&waiting, "cancellation")?, ["cancellation", "target"])?;
            let pending = js.invoke(&cancel, &js.undefined(), &[target])?;
            let then = js.get_static(&pending, "then")?;
            let done = self.bind(&[id, submit], |live, a| {
                let js = live.team.js;
                let input =
                    js.record_static(&[("cancellation", live.arg(a, 0)), ("stamp", live.host("runStamp", &[])?)])?;
                js.invoke(
                    &live.arg(a, 1),
                    &js.undefined(),
                    &[js.record_static(&[("kind", js.string("closeReceipt")), ("input", input)])?],
                )?;
                live.empty()
            })?;
            js.invoke(&then, &pending, &[done, fail])?;
            return self.empty();
        }
        self.park_clock(frame, [member, waiting, effects, fail, receive])
    }
    fn park_clock(&self, frame: J::Value, [member, waiting, effects, fail, receive]: [J::Value; 5]) -> JsResult<J> {
        let js = self.team.js;
        let signal = js.get_static(&effects, "signal")?;
        let clock = js.record_static(&[
            ("timer", js.undefined()),
            ("signal", signal.clone()),
            ("frame", frame.clone()),
        ])?;
        let callback = |source| self.bind(&[clock.clone(), js.string(source)], Self::resume_clock);
        let abort = callback("abort")?;
        let interrupt = callback("interrupt")?;
        let entry = js.record_static(&[("resolve", receive), ("reject", fail), ("interrupt", interrupt)])?;
        js.call_static(&self.field("drives", "parked")?, "set", &[member, entry])?;
        js.call_static(
            &frame,
            "install",
            &[self.bind(&[clock.clone(), abort.clone()], Self::clear_clock)?],
        )?;
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            js.invoke(&abort, &js.undefined(), &[])?;
        } else {
            js.call_static(
                &signal,
                "addEventListener",
                &[
                    js.string("abort"),
                    abort,
                    js.record_static(&[("once", js.boolean(true))])?,
                ],
            )?;
            self.schedule_clock(&[clock, js.get_static(&waiting, "delayMs")?])?;
        }
        self.empty()
    }
    fn stop_clock(&self, clock: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let timer = js.get_static(clock, "timer")?;
        if !js.is_undefined(&timer) {
            self.host("stopTimer", &[timer])?;
        }
        Ok(())
    }
    fn clear_clock(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let clock = self.arg(args, 0);
        let member = js.get_static(&js.get_static(&clock, "frame")?, "member")?;
        js.call_static(&self.field("drives", "parked")?, "delete", &[member])?;
        self.stop_clock(&clock)?;
        js.call_static(
            &js.get_static(&clock, "signal")?,
            "removeEventListener",
            &[js.string("abort"), self.arg(args, 1)],
        )?;
        self.empty()
    }
    fn schedule_clock(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let clock = self.arg(args, 0);
        let remaining = self.arg(args, 1);
        if !js.equal(&remaining, &js.null()) {
            let tick = self.bind(&[clock.clone(), js.string("timer")], Self::resume_clock)?;
            js.set_static(&clock, "timer", &self.host("timer", &[tick, remaining])?)?;
        }
        self.empty()
    }
    fn resume_clock(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let clock = self.arg(args, 0);
        let frame = js.get_static(&clock, "frame")?;
        let action = self.claim_wait(&[
            js.get_static(&frame, "member")?,
            self.arg(args, 1),
            js.get_static(&clock, "signal")?,
        ])?;
        if js.equal(&action, &js.string("keep")) {
            return self.empty();
        }
        let submit = js.get_static(&frame, "submit")?;
        let interrupt = js.equal(&action, &js.string("interrupt"));
        if interrupt || js.equal(&action, &js.string("timer")) {
            if interrupt {
                self.stop_clock(&clock)?;
            }
            let mut fields = vec![
                ("effect", js.get_static(&js.get_static(&frame, "waiting")?, "effect")?),
                ("stamp", self.host("runStamp", &[])?),
            ];
            if interrupt {
                fields.push(("interrupted", js.boolean(true)));
            }
            let cmd = js.record_static(&[("kind", js.string("waitTimer")), ("input", js.record(&fields)?)])?;
            js.invoke(
                &submit,
                &js.undefined(),
                &[cmd, self.bind(&[clock], Self::schedule_clock)?],
            )?;
        } else {
            let next = self.host(
                "nextSessionCommand",
                &[js.get_static(&frame, "value")?, js.get_static(&frame, "effects")?],
            )?;
            if js.is_instance(&next, &js.global_value("Promise")?)? {
                js.call_static(&next, "then", &[submit, js.get_static(&frame, "fail")?])?;
            } else {
                js.invoke(&submit, &js.undefined(), &[next])?;
            }
        }
        self.empty()
    }
}
