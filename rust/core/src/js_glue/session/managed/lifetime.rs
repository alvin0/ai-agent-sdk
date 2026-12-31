use super::{Js, JsResult, Live};
use crate::js_glue::Type;
use crate::team::teardown::{self, Cleanup, LeadEnd, TeamClose, TeamStep};
use std::slice::from_ref;

impl<J: Js> Live<J> {
    pub(super) fn signal(&self) -> JsResult<J> {
        let js = self.team.js;
        // int32y run-managed-team.ts:206,296,321,332,421,461,484,493,508,591
        js.call_labeled(
            &self.stopped()?,
            ("throwIfAborted", "closed.signal.throwIfAborted"),
            &[],
        )
    }
    pub(super) fn steer(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        use crate::team::coordination::{self, Steer};
        self.signal()?;
        let accepted = coordination::steer(self.arg(args, 0), |step| -> JsResult<J, ()> {
            match step {
                Steer::StopProgress if js.truthy(&js.get_static(&self.get("binding")?, "progress")?) => {
                    self.method("progress", "stop", &[js.get_static(&self.get("labels")?, "steer")?])?;
                }
                Steer::StopProgress => {}
                Steer::Inject(input) => {
                    self.method("lead", "inject", &[input])?;
                }
                Steer::Interrupt => {
                    self.notify_steer(&[self.get("leadName")?])?;
                }
                Steer::Wake => {
                    self.announce("steer", js.undefined())?;
                    self.call("wakeLead", &[])?;
                }
            }
            Ok(())
        })?;
        Ok(js.boolean(accepted))
    }
    /// The observers hear about the call before the run that it starts.
    pub(super) fn announce(&self, open: &str, details: J::Value) -> JsResult<J> {
        let js = self.team.js;
        let input = js.record_static(&[
            ("open", js.string(open)),
            ("running", self.lead_run()?),
            ("stamp", self.host("runStamp", &[])?),
        ])?;
        js.spread(&input, details)?;
        let reply = js.parse(self.method("engine", "advanceLeadJoin", &[js.stringify(input)?])?)?;
        self.timeline(&js.get_static(&reply, "timeline")?)?;
        Ok(reply)
    }
    pub(super) fn run(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.signal()?;
        let invocation = self.arg(args, 1);
        let signal = js.opt_get_static(&invocation, "signal")?;
        let given = !js.is_undefined(&signal);
        // The options of the caller belong to this run, not to the runs that the team starts later.
        let options = if js.nullish(&invocation) {
            invocation
        } else {
            let options = js.object()?;
            js.spread(&options, invocation)?;
            if given {
                js.set_static(&options, "signal", &signal)?;
            }
            options
        };
        let start = self.bind(&[self.arg(args, 0), options], |s, a| {
            s.method("lead", "run", &[s.arg(a, 0), s.arg(a, 1)])
        })?;
        let pending = self.method("synthesis", "run", &[start, signal.clone()])?;
        if !given {
            return Ok(pending);
        }
        let progress = js.get_static(&self.get("binding")?, "progress")?;
        let aborted = js.get_static(&signal, "aborted")?;
        if !teardown::progress_listener(
            js.equal(&progress, &js.boolean(true)),
            js.equal(&aborted, &js.boolean(false)),
        ) {
            return Ok(pending);
        }
        let halt = self.bind(&[], |s, _| {
            s.method("progress", "stop", &[s.team.js.get_static(&s.get("labels")?, "abort")?])
        })?;
        // int32y run-managed-team.ts:427
        js.call_labeled(
            &signal,
            ("addEventListener", "signal.addEventListener"),
            &[
                js.string("abort"),
                halt.clone(),
                js.record_static(&[("once", js.boolean(true))])?,
            ],
        )?;
        let cleanup = self.bind(&[signal, halt], |s, a| {
            let js = s.team.js;
            // int32y run-managed-team.ts:428
            js.call_labeled(
                &s.arg(a, 0),
                ("removeEventListener", "signal.removeEventListener"),
                &[js.string("abort"), s.arg(a, 1)],
            )
        })?;
        js.call_static(&pending, "finally", &[cleanup])
    }
    pub(super) fn subscribe(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let observer = self.arg(args, 0);
        if js.type_of(&observer) != Type::Function {
            return Err(js.error("TypeError", "team observer must be a function"));
        }
        self.subscription(true, false)?;
        self.method("observers", "add", from_ref(&observer))?;
        self.bind(&[observer], |s, a| {
            let js = s.team.js;
            let removed = s.method("observers", "delete", &[s.arg(a, 0)])?;
            s.subscription(false, js.truthy(&removed))?;
            Ok(js.undefined())
        })
    }
    fn subscription(&self, add: bool, removed: bool) -> JsResult<J, ()> {
        let js = self.team.js;
        let empty = !js.truthy(&js.get_static(&self.get("observers")?, "size")?);
        let closed = !js.is_undefined(&self.get("terminal")?);
        let action = crate::run_engine::team_decisions::subscription([empty && add, empty && removed, closed]);
        if action != "none" {
            self.method("engine", "progressObserver", &[js.boolean(action == "enable")])?;
        }
        Ok(())
    }
    pub(super) fn dispose(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let pending = self.get("disposeTask")?;
        if !js.is_undefined(&pending) {
            return Ok(pending);
        }
        let reason = self.arg(args, 0);
        let opened = self.method("team", "beginDispose", &[js.boolean(!js.nullish(&reason))])?;
        let [plan, publish] = js.read_slots(&opened, ["plan", "publish"])?;
        let [message, stop, end_members] = js.read_slots(&plan, ["reason", "stopProgress", "endMembers"])?;
        let cause = if js.nullish(&message) {
            reason
        } else {
            js.new_instance("Error", &[message])?
        };
        if js.truthy(&stop) {
            self.method(
                "progress",
                "stop",
                &[js.get_static(&self.get("labels")?, "stopProgress")?],
            )?;
        }
        self.notify_change()?;
        self.method("closed", "abort", from_ref(&cause))?;
        let join = self.method("synthesis", "pending", &[])?;
        // An application can run the lead independently of the team.
        let close = TeamClose::plan(
            !js.is_undefined(&join),
            || self.get("waking").map(|flag| js.truthy(&flag)),
            || self.get("runningWake").map(|flag| js.truthy(&flag)),
            js.truthy(&end_members),
        )?;
        let joined = self.issue_close(close, cause, join)?;
        let ended = js.call_static(&joined, "then", &[self.bind(&[], Self::end_lead)?])?;
        let done = js.call_static(&ended, "then", &[self.bind(&[plan], Self::finish)?])?;
        js.set_static(&self.state, "disposeTask", &done)?;
        js.invoke(&publish, &js.undefined(), &[])?;
        Ok(done)
    }
    fn issue_close(&self, close: TeamClose, cause: J::Value, join: J::Value) -> JsResult<J> {
        let mut lead = None;
        let mut told = Vec::new();
        let mut tasks = Vec::new();
        for step in close.steps() {
            match step {
                TeamStep::Lead => lead = self.cancel_lead(cause.clone())?,
                TeamStep::Transport => tasks.push(self.method("linked", "dispose", from_ref(&cause))?),
                TeamStep::Workers { end_members } => {
                    told = self.cancel_all(&cause)?;
                    tasks.push(self.drain_workers(&cause, end_members)?);
                }
            }
        }
        tasks.push(join);
        tasks.extend(lead);
        tasks.extend(told);
        self.settle(tasks)
    }
    fn drain_workers(&self, cause: &J::Value, end: bool) -> JsResult<J> {
        let draining = self.method("effects", "dispose", from_ref(cause))?;
        if !end {
            return Ok(draining);
        }
        let after = self.bind(&[], |s, _| s.end_all())?;
        self.team.js.call_static(&draining, "then", &[after])
    }
    /// The lead ends after all others. Its history stays readable. The outcomes of the others stay the result.
    fn end_lead(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.put("settled", self.arg(args, 0))?;
        let lifecycle = js.get_static(&self.get("lead")?, "lifecycle")?;
        let registry = !js.is_undefined(&js.get_static(&lifecycle, "registry")?);
        match LeadEnd::plan(registry, || self.lead_runs())? {
            LeadEnd::Detached => return Ok(js.undefined()),
            LeadEnd::Close => return self.method("lead", "close", &[]),
            LeadEnd::WaitForIdle => {}
        }
        let close = self.bind(&[], |s, _| s.method("lead", "close", &[]))?;
        js.call_static(&self.method("lead", "whenIdle", &[])?, "then", &[close])
    }
    /// The managed team keeps its last members and messages for its host. The team handle clears them.
    /// A team that the host has made clears itself.
    pub(super) fn dispose_handle(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let ended = self.dispose(args)?;
        let [shared, cleared] = js.read_slots(&self.state, ["shared", "cleared"])?;
        match Cleanup::handle(!js.nullish(&shared), !js.is_undefined(&cleared)) {
            Cleanup::Host => return Ok(ended),
            Cleanup::Pending => return Ok(cleared),
            Cleanup::Clear => {}
        }
        let done = js.call_static(&ended, "then", &[self.bind(&[], |s, _| s.clear_handle())?])?;
        self.put("cleared", done.clone())?;
        Ok(done)
    }
    fn clear_handle(&self) -> JsResult<J> {
        let js = self.team.js;
        // A team handle shows no members and messages after its end.
        let terminal = self.get("terminal")?;
        js.set_static(&terminal, "views", &js.get_static(&terminal, "ended")?)?;
        if js.truthy(&self.field("observers", "size")?) {
            self.event(&js.record_static(&[("type", js.string("team-disposed")), ("teamId", self.get("teamId")?)])?)?;
            self.method("observers", "clear", &[])?;
        }
        Ok(js.undefined())
    }
    fn finish(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let packet = self.method("team", "finishDispose", &[])?;
        self.method("capabilities", "clear", &[])?;
        let terminal = self.team.host("terminalView", &[packet])?;
        js.set_static(&self.state, "terminal", &terminal)?;
        self.timeline(&js.get_static(&terminal, "closed")?)?;
        let propagate = js.get_static(&self.arg(args, 0), "propagate")?;
        teardown::outcome(
            js.equal(&propagate, &js.string(teardown::PROPAGATE)),
            || {
                let link = js.get_static(&self.get("settled")?, "0")?;
                if js.equal(&js.get_static(&link, "status")?, &js.string("rejected")) {
                    return Err(js.throw(js.get_static(&link, "reason")?));
                }
                Ok(())
            },
            Ok(()),
        )?;
        Ok(js.undefined())
    }
}
