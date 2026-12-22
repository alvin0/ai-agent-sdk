// The queue, pending promises and parked callbacks are GC-owned. All lease
// transitions share the same state, including reentrant member publications.
use super::{Js, JsResult, Live, Team, from_ref};

pub(in crate::js_glue::session) fn ports<J: Js>(js: J, host: J::Value, state: J::Value) -> JsResult<J> {
    let live = Live {
        team: Team { js, host },
        state,
    };
    let methods = js.record(&[
        ("interruptLeadWait", live.bind(&[], Live::interrupt_lead)?),
        ("configure", live.bind(&[], Live::configure_port)?),
        ("spawnLocal", live.bind(&[], Live::spawn_port)?),
        ("admitWorker", live.bind(&[], Live::worker_port)?),
        ("beginDispose", live.bind(&[], Live::begin_dispose_port)?),
        ("finishDispose", live.bind(&[], Live::finish_dispose_port)?),
        ("admit", live.bind(&[], Live::admit_batch)?),
        ("port", live.bind(&[], Live::port)?),
        ("remove", live.bind(&[], Live::remove_port)?),
        ("free", live.bind(&[], Live::free_ports)?),
    ])?;
    js.record(&[
        ("methods", methods),
        ("enqueue", live.bind(&[], Live::enqueue)?),
        ("claimWait", live.bind(&[], Live::claim_wait)?),
        ("resume", live.bind(&[], Live::resume_waiter)?),
        ("admitMember", live.bind(&[], Live::admit_member)?),
        ("redirect", live.bind(&[], Live::redirect)?),
    ])
}

impl<J: Js> Live<J> {
    fn drive_callback(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        js.invoke(&self.field("drives", key)?, &js.undefined(), args)
    }
    fn parked_waiter(&self, member: J::Value) -> JsResult<J> {
        self.team.js.call(&self.field("drives", "parked")?, "get", &[member])
    }
    fn access_port(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        if js.equal(&self.field("lease", "access")?, &js.string("reject")) {
            return Err(js.throw(js.new_instance("Error", &[self.field("lease", "message")?])?));
        }
        Ok(())
    }
    fn require_port(&self, v: J::Value, key: &str) -> JsResult<J> {
        let js = self.team.js;
        if js.is_undefined(&v) {
            let label = js.get(&self.field("ports", "missing")?, key)?;
            return Err(js.throw(js.new_instance("Error", &[label])?));
        }
        Ok(v)
    }
    fn attached_port(&self, operation: &str, member: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        let lookup = self.field("lease", "lookup")?;
        let attached = if js.truthy(&lookup) {
            self.method("engine", "hasMember", from_ref(member))?
        } else {
            lookup
        };
        self.policy(
            "teamPortLease",
            js.record(&[("operation", js.string(operation)), ("attached", attached)])?,
        )
    }
    fn enqueue(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let waiter = self.arg(args, 0);
        let member = js.get(&js.get(&waiter, "command")?, "member")?;
        let gate = self.field("lease", "enqueue")?;
        if js.equal(&js.get(&gate, "action")?, &js.string("reject")) {
            let reject = js.get(&waiter, "reject")?;
            return js.invoke(
                &reject,
                &waiter,
                &[js.new_instance("Error", &[js.get(&gate, "message")?])?],
            );
        }
        self.method("queue", "add", &[member, waiter])?;
        self.empty()
    }
    fn claim_wait(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(args, 0);
        let aborted = js.get(&self.arg(args, 2), "aborted")?;
        let pending = self.field("queue", "pending")?;
        let waiter = js.call(&pending, "get", from_ref(&member))?;
        let kind = if js.nullish(&waiter) {
            js.undefined()
        } else {
            js.get(&js.get(&waiter, "command")?, "kind")?
        };
        let action = self.policy(
            "teamParked",
            js.record(&[("source", self.arg(args, 1)), ("aborted", aborted), ("pending", kind)])?,
        )?;
        if !js.equal(&action, &js.string("keep")) {
            js.call(&pending, "delete", &[member])?;
        }
        Ok(action)
    }
    fn resume_waiter(&self, args: &[J::Value]) -> JsResult<J> {
        let waiter = self.require_port(self.parked_waiter(self.arg(args, 0))?, "resume")?;
        self.drive_callback("deliver", &[waiter, self.arg(args, 1)])?;
        self.empty()
    }
    fn admitted_transport(&self, admission: &J::Value) -> JsResult<J> {
        let js = self.team.js;
        self.drive_callback(
            "memberTransport",
            &[
                js.get(admission, "member")?,
                js.get(admission, "instructions")?,
                js.get(admission, "toolScope")?,
            ],
        )
    }
    fn admit_member(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let admit = self.require_port(self.get("admit")?, "admit")?;
        let admission = self.arg(args, 0);
        js.invoke(
            &admit,
            &js.undefined(),
            &[admission.clone(), self.admitted_transport(&admission)?],
        )?;
        self.empty()
    }
    fn redirect(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let cancel = self.require_port(self.get("cancelMember")?, "redirect")?;
        let redirect = self.arg(args, 0);
        let member = js.get(&redirect, "member")?;
        let generation = js.get(&redirect, "retiring")?;
        let reason = js.new_instance("Error", &[self.field("ports", "redirect")?])?;
        let result = js.invoke(&cancel, &js.undefined(), &[member.clone(), reason])?;
        let then = js.get(&result, "then")?;
        let reject = self.bind(from_ref(&member), Self::reject_redirect)?;
        let done = self.bind(&[redirect, member, generation], Self::redirect_done)?;
        js.invoke(&then, &result, &[done, reject])?;
        self.empty()
    }
    fn reject_redirect(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let waiter = self.parked_waiter(self.arg(args, 0))?;
        if !js.nullish(&waiter) {
            js.call(&waiter, "reject", &[self.arg(args, 1)])?;
        }
        self.empty()
    }
    fn redirect_done(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(args, 1);
        if !js.truthy(&self.attached_port("redirect", &member)?) {
            return self.empty();
        }
        let input = js.record(&[("receipt", self.arg(args, 0)), ("stamp", self.host("runStamp", &[])?)])?;
        let command = js.record(&[
            ("kind", js.string("redirectReceipt")),
            ("member", member.clone()),
            ("generation", self.arg(args, 2)),
            ("input", input),
        ])?;
        self.enqueue(&[js.record(&[
            ("command", command),
            ("resolve", js.get(&self.team.host, "ignore")?),
            ("reject", self.bind(&[member], Self::reject_redirect)?),
        ])?])?;
        self.empty()
    }
    fn port(&self, args: &[J::Value]) -> JsResult<J> {
        let member = self.arg(args, 0);
        self.attached_port("port", &member)?;
        self.host(
            "channel",
            &[
                self.get("engine")?,
                member,
                self.bind(&[], Self::send_port)?,
                self.arg(args, 1),
            ],
        )
    }
    fn send_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let command = self.arg(args, 0);
        self.attached_port("send", &js.get(&command, "member")?)?;
        self.enqueue(&[js.record(&[
            ("command", command),
            ("resolve", self.arg(args, 1)),
            ("reject", self.arg(args, 2)),
        ])?])
    }
    fn interrupt_lead(&self, _: &[J::Value]) -> JsResult<J> {
        let parked = self.parked_waiter(self.field("ports", "lead")?)?;
        self.team.js.opt_call(&parked, "interrupt", &[])?;
        self.empty()
    }
    fn configure_port(&self, args: &[J::Value]) -> JsResult<J> {
        self.access_port()?;
        let setup = self.host("configureManaged", &[self.get("engine")?, self.arg(args, 0)])?;
        let transport = self.drive_callback("transport", &[self.field("ports", "lead")?])?;
        self.host("withSlots", &[transport, setup])
    }
    fn spawn_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.access_port()?;
        let signal = self.arg(args, 2);
        let admission = self.host(
            "admitLocal",
            &[
                self.get("engine")?,
                self.arg(args, 0),
                self.arg(args, 1),
                signal.clone(),
                self.arg(args, 3),
            ],
        )?;
        let notify = self.get("notify")?;
        if js.has(&admission, "fault")? {
            if !js.nullish(&js.get(&admission, "timeline")?) && !js.nullish(&notify) {
                let timeline = js.get(&notify, "timeline")?;
                js.invoke(&timeline, &notify, &[js.get(&admission, "timeline")?])?;
            }
            let fault = self.policy("teamPortSpawn", js.get(&admission, "fault")?)?;
            if js.truthy(&js.get(&fault, "abort")?) && !js.nullish(&signal) {
                js.call_labeled(&signal, ("throwIfAborted", "signal?.throwIfAborted"), &[])?;
            }
            return Err(js.throw(self.host("hostError", &[fault])?));
        }
        if !js.nullish(&notify) {
            js.call(&notify, "wake", from_ref(&admission))?;
        }
        let out = js.object()?;
        js.spread(&out, admission.clone())?;
        js.spread(&out, self.admitted_transport(&admission)?)?;
        Ok(out)
    }
    fn worker_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.access_port()?;
        let admission = self.host("admitSession", &[self.get("engine")?, self.arg(args, 0)])?;
        let transport = self.drive_callback("transport", &[js.get(&admission, "member")?])?;
        self.host("merge", &[admission, transport])
    }
    fn begin_dispose_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let packet = self.host(
            "beginDispose",
            &[self.get("engine")?, js.record(&[("supplied", self.arg(args, 0))])?],
        )?;
        js.record(&[
            ("plan", js.get(&packet, "value")?),
            (
                "publish",
                self.bind(&[packet], |live, a| live.call("publishUpdate", &[live.arg(a, 0)]))?,
            ),
        ])
    }
    fn finish_dispose_port(&self, _: &[J::Value]) -> JsResult<J> {
        let packet = self.host("finishDispose", &[self.get("engine")?])?;
        let pair = self.host("split", &[packet])?;
        self.put("lease", self.team.js.get(&pair, "0")?)?;
        self.team.js.get(&pair, "1")
    }
    fn admit_batch(&self, args: &[J::Value]) -> JsResult<J> {
        self.access_port()?;
        self.host("admit", &[self.get("engine")?, self.arg(args, 0)])?;
        self.empty()
    }
    fn remove_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(args, 0);
        let busy = self.method("engine", "driveBusy", from_ref(&member))?;
        let pending = js.call(&self.field("queue", "pending")?, "has", from_ref(&member))?;
        self.policy(
            "teamPortLease",
            js.record(&[("operation", js.string("remove")), ("busy", busy), ("pending", pending)])?,
        )?;
        self.method("engine", "remove", &[member])?;
        self.empty()
    }
    fn free_ports(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        if js.equal(&self.field("lease", "free")?, &js.string("ignore")) {
            return self.empty();
        }
        let busy = self.method("engine", "driveBusy", &[])?;
        let pending = js.get(&self.field("queue", "pending")?, "size")?;
        let released = self.policy(
            "teamPortLease",
            js.record(&[("operation", js.string("free")), ("busy", busy), ("pending", pending)])?,
        )?;
        self.method("engine", "clear", &[])?;
        self.put("lease", released)?;
        js.opt_call(&self.get("engine")?, "free", &[])?;
        self.empty()
    }
}
