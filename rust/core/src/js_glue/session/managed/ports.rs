mod wait;
// The queue, pending promises and parked callbacks are GC-owned. All lease
// transitions share the same state, including reentrant member publications.
use super::{Js, JsResult, Live, Team, from_ref};
use crate::js_glue::session::type_error;

pub(in crate::js_glue::session) fn ports<J: Js>(js: J, host: J::Value, state: J::Value) -> JsResult<J> {
    let live = Live {
        team: Team {
            js,
            host,
            completions: None,
        },
        state,
    };
    let methods = live.callbacks(
        "methods",
        &[
            ("interruptWait", Live::interrupt_member),
            ("configure", Live::configure_port),
            ("spawnLocal", Live::spawn_port),
            ("admitWorker", Live::worker_port),
            ("beginDispose", Live::begin_dispose_port),
            ("finishDispose", Live::finish_dispose_port),
            ("admit", Live::admit_batch),
            ("port", Live::port),
            ("remove", Live::remove_port),
            ("free", Live::free_ports),
        ],
    )?;
    live.install_lease(live.field("ports", "active")?)?;
    live.put("methods", methods)?;
    live.callbacks(
        "actions",
        &[
            ("park", Live::park_drive),
            ("resume", Live::resume_waiter),
            ("admitMember", Live::admit_member),
            ("redirect", Live::redirect),
        ],
    )
}

impl<J: Js> Live<J> {
    fn drive_callback(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        js.invoke(&self.field("drives", key)?, &js.undefined(), args)
    }
    fn parked_waiter(&self, member: J::Value) -> JsResult<J> {
        self.team
            .js
            .call_static(&self.field("drives", "parked")?, "get", &[member])
    }
    fn access_port(&self) -> JsResult<J, ()> {
        let js = self.team.js;
        if js.equal(&self.field("lease", "access")?, &js.string("reject")) {
            return Err(js.throw(js.new_instance("Error", &[self.field("lease", "message")?])?));
        }
        Ok(())
    }
    fn require_port(&self, v: J::Value, key: &'static str) -> JsResult<J> {
        let js = self.team.js;
        if js.is_undefined(&v) {
            let label = js.get_static(&self.field("ports", "missing")?, key)?;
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
            js.record_static(&[("operation", js.string(operation)), ("attached", attached)])?,
        )
    }
    fn install_lease(&self, lease: J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        let gate = js.get_static(&lease, "enqueue")?;
        let submit = if js.equal(&js.get_static(&gate, "action")?, &js.string("reject")) {
            self.bind(&[js.get_static(&gate, "message")?], |live, a| {
                let js = live.team.js;
                let waiter = live.arg(a, 1);
                let reject = js.get_static(&waiter, "reject")?;
                js.invoke(&reject, &waiter, &[js.new_instance("Error", &[live.arg(a, 0)])?])
            })?
        } else {
            self.get("add")?
        };
        self.put("lease", lease)?;
        self.put("enqueue", submit)
    }
    fn enqueue(&self, args: &[J::Value]) -> JsResult<J> {
        self.call("enqueue", args)
    }
    fn claim_wait(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(args, 0);
        let aborted = js.get_static(&self.arg(args, 2), "aborted")?;
        let pending = self.field("queue", "pending")?;
        let waiter = js.call_static(&pending, "get", from_ref(&member))?;
        let kind = if js.nullish(&waiter) {
            js.undefined()
        } else {
            js.get_static(&js.get_static(&waiter, "command")?, "kind")?
        };
        let action = self.policy(
            "teamParked",
            js.record_static(&[("source", self.arg(args, 1)), ("aborted", aborted), ("pending", kind)])?,
        )?;
        if !js.equal(&action, &js.string("keep")) {
            js.call_static(&pending, "delete", &[member])?;
        }
        Ok(action)
    }
    fn resume_waiter(&self, args: &[J::Value]) -> JsResult<J> {
        let waiter = self.require_port(self.parked_waiter(self.arg(args, 0))?, "resume")?;
        self.drive_callback("deliver", &[waiter, self.arg(args, 1)])?;
        self.empty()
    }
    fn admitted_transport(&self, admission: &J::Value) -> JsResult<J> {
        let slots = self
            .team
            .js
            .read_slots(admission, ["member", "instructions", "toolScope"])?;
        self.drive_callback("memberTransport", &slots)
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
        let member = js.get_static(&redirect, "member")?;
        let generation = js.get_static(&redirect, "retiring")?;
        let reason = js.new_instance("Error", &[self.field("ports", "redirect")?])?;
        let result = js.invoke(&cancel, &js.undefined(), &[member.clone(), reason])?;
        let then = js.get_static(&result, "then")?;
        let reject = self.bind(from_ref(&member), Self::reject_redirect)?;
        let done = self.bind(&[redirect, member, generation], Self::redirect_done)?;
        js.invoke(&then, &result, &[done, reject])?;
        self.empty()
    }
    fn reject_redirect(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let waiter = self.parked_waiter(self.arg(args, 0))?;
        if !js.nullish(&waiter) {
            js.call_static(&waiter, "reject", &[self.arg(args, 1)])?;
        }
        self.empty()
    }
    fn redirect_done(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.arg(args, 1);
        if !js.truthy(&self.attached_port("redirect", &member)?) {
            return self.empty();
        }
        let input = js.record_static(&[("receipt", self.arg(args, 0)), ("stamp", self.host("runStamp", &[])?)])?;
        let command = js.record_static(&[
            ("kind", js.string("redirectReceipt")),
            ("member", member.clone()),
            ("generation", self.arg(args, 2)),
            ("input", input),
        ])?;
        self.enqueue(&[js.record_static(&[
            ("command", command),
            ("resolve", js.get_static(&self.team.host, "ignore")?),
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
        self.attached_port("send", &js.get_static(&command, "member")?)?;
        self.enqueue(&[js.record_static(&[
            ("command", command),
            ("resolve", self.arg(args, 1)),
            ("reject", self.arg(args, 2)),
        ])?])
    }
    /// Without a member this is the wait of the lead.
    fn interrupt_member(&self, args: &[J::Value]) -> JsResult<J> {
        let mut member = self.arg(args, 0);
        if self.team.js.is_undefined(&member) {
            member = self.field("ports", "lead")?;
        }
        let parked = self.parked_waiter(member)?;
        self.team.js.opt_call(&parked, "interrupt", &[])?;
        self.empty()
    }
    fn configure_port(&self, args: &[J::Value]) -> JsResult<J> {
        self.access_port()?;
        let setup = self
            .host("configureManaged", &[self.get("engine")?, self.arg(args, 0)])
            .map_err(|error| type_error(self.team.js, error))?;
        let transport = self.drive_callback("transport", &[self.field("ports", "lead")?])?;
        crate::js_glue::engine_handles::attach(self.team.js, &self.state, &transport)?;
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
                self.arg(args, 4),
            ],
        )?;
        let notify = self.get("notify")?;
        if js.has(&admission, "fault")? {
            if !js.nullish(&js.get_static(&admission, "timeline")?) && !js.nullish(&notify) {
                let timeline = js.get_static(&notify, "timeline")?;
                js.invoke(&timeline, &notify, &[js.get_static(&admission, "timeline")?])?;
            }
            let fault = self.policy("teamPortSpawn", js.get_static(&admission, "fault")?)?;
            if js.truthy(&js.get_static(&fault, "abort")?) && !js.nullish(&signal) {
                js.call_labeled(&signal, ("throwIfAborted", "signal?.throwIfAborted"), &[])?;
            }
            return Err(js.throw(self.host("hostError", &[fault])?));
        }
        let transport = self.admitted_transport(&admission)?;
        self.host("merge", &[admission, transport])
    }
    fn worker_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.access_port()?;
        let admission = self.host("admitSession", &[self.get("engine")?, self.arg(args, 0)])?;
        let transport = self.drive_callback("transport", &[js.get_static(&admission, "member")?])?;
        self.host("merge", &[admission, transport])
    }
    fn begin_dispose_port(&self, args: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let packet = self.host(
            "beginDispose",
            &[
                self.get("engine")?,
                js.record_static(&[("supplied", self.arg(args, 0))])?,
            ],
        )?;
        js.record_static(&[
            ("plan", js.get_static(&packet, "value")?),
            (
                "publish",
                self.bind(&[packet], |live, a| live.call("publishUpdate", &[live.arg(a, 0)]))?,
            ),
        ])
    }
    fn finish_dispose_port(&self, _: &[J::Value]) -> JsResult<J> {
        let packet = self.host("finishDispose", &[self.get("engine")?])?;
        let pair = self.host("split", &[packet])?;
        self.install_lease(self.team.js.get_static(&pair, "0")?)?;
        crate::js_glue::engine_handles::dispose(self.team.js, &self.state)?;
        self.team.js.get_static(&pair, "1")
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
        let pending = js.call_static(&self.field("queue", "pending")?, "has", from_ref(&member))?;
        self.policy(
            "teamPortLease",
            js.record_static(&[("operation", js.string("remove")), ("busy", busy), ("pending", pending)])?,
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
        let pending = js.get_static(&self.field("queue", "pending")?, "size")?;
        let released = self.policy(
            "teamPortLease",
            js.record_static(&[("operation", js.string("free")), ("busy", busy), ("pending", pending)])?,
        )?;
        self.method("engine", "clear", &[])?;
        self.install_lease(released)?;
        // A retained drive still acquires and releases its slot on the rejected queue.
        if crate::js_glue::engine_handles::manual(js)? {
            crate::js_glue::engine_handles::release(js, &self.get("engine")?)?;
        }
        self.empty()
    }
}
