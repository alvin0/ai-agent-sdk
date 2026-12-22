//! Linked peers own separate promises for the caller result and for the
//! transport lifetime. Cancellation can settle the former before the latter.
use super::{Js, JsResult, Live, Scope, Team, from_ref};
use crate::js_glue::iterable::for_each;
mod delivery;
mod wake;

pub(in crate::js_glue::session) fn open<J: Js>(js: J, [host, engine, publish, settings]: [J::Value; 4]) -> JsResult<J> {
    let live = Live {
        team: Team {
            js,
            host,
            completions: None,
        },
        state: js.record(&[
            ("engine", engine.clone()),
            ("publish", publish.clone()),
            ("settings", settings),
            ("pending", js.new_instance("Map", &[])?),
            ("closing", js.boolean(false)),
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
    js.record(&[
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
            js.array(&[js.boolean(wake), js.opt_get(peer, "kind")?])?,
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
        js.call(
            &js.get(work, "signal")?,
            "removeEventListener",
            &[js.string("abort"), js.get(work, "cancel")?],
        )?;
        js.call(&js.get(work, "controller")?, "dispose", &[])?;
        Ok(())
    }
    fn retire_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let reason = self.host("detachedPeer", &[])?;
        for_each(js, &self.arg(a, 1), |id| {
            let work = self.method("pending", "get", from_ref(&id))?;
            if !js.is_undefined(&work) {
                self.drop_work(&id, &work)?;
                js.call(&js.get(&work, "result")?, "reject", from_ref(&reason))?;
            }
            Ok(())
        })?;
        js.call(&js.get(&self.arg(a, 0), "signal")?, "abort", &[reason])
    }
    fn send_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let start = self.arg(a, 0);
        let member = self.method("links", "get", &[js.get(&start, "peer")?])?;
        self.peer_lookup(&member, false)?;
        let controller = self.host(
            "peerScope",
            &[
                js.get(&js.get(&member, "signal")?, "signal")?,
                self.arg(a, 1),
                js.get(&start, "timeoutMs")?,
            ],
        )?;
        let result = self.host("deferred", &[])?;
        let cancel = self.bind(&[start.clone(), controller.clone()], |s, args| {
            let js = s.team.js;
            let id = js.get(&s.arg(args, 0), "sendId")?;
            let peer = js.get(&s.arg(args, 0), "peer")?;
            let cause = js.get(&js.get(&s.arg(args, 1), "signal")?, "reason")?;
            s.peer_error([id, peer], "cancelled", cause)
        })?;
        let signal = js.get(&controller, "signal")?;
        let work = js.record(&[
            ("controller", controller),
            ("signal", signal.clone()),
            ("cancel", cancel.clone()),
            ("result", result.clone()),
            ("started", js.boolean(false)),
        ])?;
        self.method("pending", "set", &[js.get(&start, "sendId")?, work])?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            js.invoke(&cancel, &js.undefined(), &[])?;
        } else {
            js.call(
                &signal,
                "addEventListener",
                &[js.string("abort"), cancel, js.record(&[("once", js.boolean(true))])?],
            )?;
            if !js.equal(&js.get(&start, "ready")?, &js.null()) {
                self.deliver_peer(js.get(&start, "ready")?)?;
            }
        }
        js.get(&result, "promise")
    }
    fn track_peer(&self, member: &J::Value, ordered: bool, run: impl FnOnce() -> JsResult<J>) -> JsResult<J, ()> {
        let js = self.team.js;
        let lifetime = self.host("deferred", &[])?;
        let promise = js.get(&lifetime, "promise")?;
        js.call(&js.get(member, "active")?, "add", from_ref(&promise))?;
        if ordered {
            js.set(member, "tail", &promise)?;
        }
        let done = self.bind(&[member.clone(), lifetime], |s, args| {
            let js = s.team.js;
            let promise = js.get(&s.arg(args, 1), "promise")?;
            js.call(&js.get(&s.arg(args, 0), "active")?, "delete", from_ref(&promise))?;
            if js.equal(&js.get(&s.arg(args, 0), "tail")?, &promise) {
                s.host("dropTail", from_ref(&s.arg(args, 0)))?;
            }
            js.call(&s.arg(args, 1), "resolve", &[])
        })?;
        js.call(&run()?, "then", &[done.clone(), done])?;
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
            let id = js.get(&member, "id")?;
            let session = if js.has(&member, "session")? {
                js.get(&member, "session")?
            } else {
                js.undefined()
            };
            rows.push(js.record(&[("id", id), ("running", js.opt_get(&session, "isRunning")?)])?);
        }
        js.stringify(js.array(&rows)?)
    }
    fn cancel_peer(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        let member = self.named_peer(self.arg(a, 0))?;
        let old = js.get(&member, "signal")?;
        js.set(&member, "signal", &js.new_instance("AbortController", &[])?)?;
        js.call(&old, "abort", &[self.arg(a, 1)])?;
        self.drain_peer(js.get(&member, "active")?, js.get(&member, "name")?, true)
    }
    fn dispose_peers(&self, a: &[J::Value]) -> JsResult<J> {
        let js = self.team.js;
        self.put("closing", js.boolean(true))?;
        let active = js.new_instance("Set", &[])?;
        for_each(js, &self.method("links", "values", &[])?, |member| {
            for_each(js, &js.get(&member, "active")?, |work| {
                js.call(&active, "add", &[work]).map(drop)
            })?;
            js.call(&js.get(&member, "signal")?, "abort", &[self.arg(a, 0)])?;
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
            if js.truthy(&js.get(&active, "size")?) {
                let plan = s.policy(
                    "teamPortPeerDrain",
                    js.record(&[
                        ("name", name),
                        ("member", js.boolean(member)),
                        ("timeoutMs", s.field("settings", "disposeTimeoutMs")?),
                    ])?,
                )?;
                let [timeout, error] = js.read_slots(&plan, ["timeout", "error"])?;
                let all = js.call(&js.global_value("Promise")?, "all", &[active])?;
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
