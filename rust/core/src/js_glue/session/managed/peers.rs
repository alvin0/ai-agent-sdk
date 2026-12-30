//! Linked peers own separate promises for the caller result and for the
//! transport lifetime. Cancellation can settle the former before the latter.
use super::{Js, JsResult, Live, Scope, Team, from_ref};
use crate::js_glue::iterable::for_each;
mod delivery;
mod wake;

pub(in crate::js_glue::session) fn open<J: Js>(js: J, [host, engine, publish, settings]: [J::Value; 4]) -> JsResult<J> {
    let [limit, invocation, end] = js.read_slots(&settings, ["wakeLimit", "wakeInvocation", "endWake"])?;
    let live = Live {
        team: Team {
            js,
            host,
            completions: None,
        },
        state: js.record_static(&[
            ("engine", engine.clone()),
            ("publish", publish.clone()),
            ("settings", settings),
            ("pending", js.new_instance("Map", &[])?),
            ("closing", js.boolean(false)),
            ("wakeLimit", limit),
            ("wakeInvocation", invocation),
            ("endWake", end),
        ])?,
    };
    let bound = live.callbacks(
        "linkedPeers",
        &[
            ("retire", Live::retire_peer),
            ("closing", |s, _| s.get("closing")),
            ("send", Live::send_peer),
            ("dispose", Live::dispose_peers),
            ("whenIdle", Live::peer_idle),
            ("has", |s, a| s.method("names", "has", &[s.arg(a, 0)])),
            ("activity", Live::peer_activity),
            ("cancel", Live::cancel_peer),
        ],
    )?;
    let peers = live.host(
        "peerBindings",
        &[
            engine,
            publish,
            js.get_static(&bound, "retire")?,
            js.get_static(&bound, "closing")?,
        ],
    )?;
    let [links, names, link, attach, detach] =
        js.read_slots(&peers, ["links", "capabilities", "linkAgent", "attach", "detach"])?;
    live.put("links", links)?;
    live.put("names", names)?;
    js.record_static(&[
        ("linkAgent", link),
        ("attach", attach),
        ("detach", detach),
        ("send", js.get_static(&bound, "send")?),
        ("dispose", js.get_static(&bound, "dispose")?),
        ("whenIdle", js.get_static(&bound, "whenIdle")?),
        ("has", js.get_static(&bound, "has")?),
        ("activity", js.get_static(&bound, "activity")?),
        ("cancel", js.get_static(&bound, "cancel")?),
    ])
}

impl<J: Js> Live<J> {
    fn peer_lookup(&self, peer: &J::Value, wake: bool) -> JsResult<J> {
        let js = self.team.js;
        self.policy(
            "teamPortPeerLookup",
            js.array(&[js.boolean(wake), js.opt_get_static(peer, "kind")?])?,
        )
    }
    fn named_peer(&self, name: J::Value) -> JsResult<J> {
        let member = self.method("names", "get", &[name])?;
        self.peer_lookup(&member, false)?;
        Ok(member)
    }
    fn drop_work(&self, id: &J::Value, work: &J::Value) -> JsResult<J, ()> {
        self.method("pending", "delete", from_ref(id))?;
        self.dispose_work(work)
    }
    fn dispose_work(&self, work: &J::Value) -> JsResult<J, ()> {
        let js = self.team.js;
        js.call_static(
            &js.get_static(work, "signal")?,
            "removeEventListener",
            &[js.string("abort"), js.get_static(work, "cancel")?],
        )?;
        js.call_static(&js.get_static(work, "controller")?, "dispose", &[])?;
        Ok(())
    }
    fn retire_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let reason = self.host("detachedPeer", &[])?;
        for_each(js, &self.arg(a, 1), |id| {
            let work = self.method("pending", "get", from_ref(&id))?;
            if !js.is_undefined(&work) {
                self.drop_work(&id, &work)?;
                js.call_static(&js.get_static(&work, "result")?, "reject", from_ref(&reason))?;
            }
            Ok(())
        })?;
        js.call_static(&js.get_static(&self.arg(a, 0), "signal")?, "abort", &[reason])
    }
    fn send_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let start = self.arg(a, 0);
        let member = self.method("links", "get", &[js.get_static(&start, "peer")?])?;
        self.peer_lookup(&member, false)?;
        let controller = self.host(
            "peerScope",
            &[
                js.get_static(&js.get_static(&member, "signal")?, "signal")?,
                self.arg(a, 1),
                js.get_static(&start, "timeoutMs")?,
            ],
        )?;
        let result = self.host("deferred", &[])?;
        let cancel = self.bind(&[start.clone(), controller.clone()], |s, args| {
            let js = s.team.js;
            let id = js.get_static(&s.arg(args, 0), "sendId")?;
            let peer = js.get_static(&s.arg(args, 0), "peer")?;
            let cause = js.get_static(&js.get_static(&s.arg(args, 1), "signal")?, "reason")?;
            s.peer_error([id, peer], "cancelled", cause)
        })?;
        let signal = js.get_static(&controller, "signal")?;
        let work = js.record_static(&[
            ("controller", controller),
            ("signal", signal.clone()),
            ("cancel", cancel.clone()),
            ("result", result.clone()),
            ("started", js.boolean(false)),
        ])?;
        self.method("pending", "set", &[js.get_static(&start, "sendId")?, work])?;
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            js.invoke(&cancel, &js.undefined(), &[])?;
        } else {
            js.call_static(
                &signal,
                "addEventListener",
                &[
                    js.string("abort"),
                    cancel,
                    js.record_static(&[("once", js.boolean(true))])?,
                ],
            )?;
            if !js.equal(&js.get_static(&start, "ready")?, &js.null()) {
                self.deliver_peer(js.get_static(&start, "ready")?)?;
            }
        }
        js.get_static(&result, "promise")
    }
    fn track_peer(&self, member: &J::Value, ordered: bool, run: impl FnOnce() -> JsResult<J>) -> JsResult<J, ()> {
        let js = self.team.js;
        let lifetime = self.host("deferred", &[])?;
        let promise = js.get_static(&lifetime, "promise")?;
        js.call_static(&js.get_static(member, "active")?, "add", from_ref(&promise))?;
        if ordered {
            js.set_static(member, "tail", &promise)?;
        }
        let done = self.bind(&[member.clone(), lifetime], |s, args| {
            let js = s.team.js;
            let promise = js.get_static(&s.arg(args, 1), "promise")?;
            js.call_static(&js.get_static(&s.arg(args, 0), "active")?, "delete", from_ref(&promise))?;
            if js.equal(&js.get_static(&s.arg(args, 0), "tail")?, &promise) {
                s.host("dropTail", from_ref(&s.arg(args, 0)))?;
            }
            // Opening the successor precedes the predecessor's mailbox continuation.
            // Even a synchronous transport failure must release the completed lifetime.
            let ready = s.arg(args, 2);
            let error = if js.truthy(&ready) {
                s.deliver_peer(ready).err().map(|e| js.caught(e)).transpose()?
            } else {
                None
            };
            let result = js.call_static(&s.arg(args, 1), "resolve", &[])?;
            error.map_or(Ok(result), |cause| Err(js.throw(cause)))
        })?;
        let release = self.bind(std::slice::from_ref(&done), |s, args| {
            s.team.js.invoke(&s.arg(args, 0), &s.team.js.undefined(), &[])
        })?;
        js.call_static(&run()?, "then", &[done, release])?;
        Ok(())
    }
    fn peer_activity(&self, _: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let mut members = Vec::new();
        for_each(js, &self.method("names", "values", &[])?, |p| {
            members.push(p);
            Ok(())
        })?;
        let mut rows = Vec::new();
        for member in members {
            let id = js.get_static(&member, "id")?;
            let session = if js.has(&member, "session")? {
                js.get_static(&member, "session")?
            } else {
                js.undefined()
            };
            rows.push(js.record_static(&[("id", id), ("running", js.opt_get_static(&session, "isRunning")?)])?);
        }
        js.stringify(js.array(&rows)?)
    }
    fn cancel_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.named_peer(self.arg(a, 0))?;
        let old = js.get_static(&member, "signal")?;
        js.set_static(&member, "signal", &js.new_instance("AbortController", &[])?)?;
        js.call_static(&old, "abort", &[self.arg(a, 1)])?;
        self.drain_peer(js.get_static(&member, "active")?, js.get_static(&member, "name")?, true)
    }
    fn dispose_peers(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.put("closing", js.boolean(true))?;
        let active = js.new_instance("Set", &[])?;
        for_each(js, &self.method("links", "values", &[])?, |member| {
            for_each(js, &js.get_static(&member, "active")?, |work| {
                js.call_static(&active, "add", &[work]).map(drop)
            })?;
            js.call_static(&js.get_static(&member, "signal")?, "abort", &[self.arg(a, 0)])?;
            Ok(())
        })?;
        for_each(js, &self.method("pending", "values", &[])?, |work| {
            self.dispose_work(&work)
        })?;
        for map in ["pending", "links", "names"] {
            self.method(map, "clear", &[])?;
        }
        self.drain_peer(active, self.field("settings", "teamId")?, false)
    }
    fn drain_peer(&self, active: J::Value, name: J::Value, member: bool) -> JsResult<J> {
        self.task(move |s, job| async move {
            let js = s.team.js;
            if js.truthy(&js.get_static(&active, "size")?) {
                let plan = s.policy(
                    "teamPortPeerDrain",
                    js.record_static(&[
                        ("name", name),
                        ("member", js.boolean(member)),
                        ("timeoutMs", s.field("settings", "disposeTimeoutMs")?),
                    ])?,
                )?;
                let [timeout, error] = js.read_slots(&plan, ["timeout", "error"])?;
                let all = js.call_static(&js.global_value("Promise")?, "all", &[active])?;
                let wait = s.host(
                    "waitForHost",
                    &[all, js.undefined(), timeout, s.host("teamError", &[error])?],
                )?;
                job.wait_result(Ok(wait)).await?;
            }
            Ok(js.undefined())
        })
    }
}
