mod configuration;
use crate::team::{
    Roster,
    membership::{self, Clear, Departure},
    teardown,
};
mod delivery;
mod observation;
mod receiver;

use super::{Js, JsResult, overlay};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let team = Team {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    if let Some(result) = team.forward(&method, &args)? {
        return Ok(result);
    }
    let arg = |key| js.get(&args, key);
    let result = match method.as_str() {
        "init" => team.init(arg("2")?, arg("3")?),
        "observeInvocation" => team.progress_activity(arg("2")?, arg("3")?),
        "attach" => team.attach(arg("2")?, arg("3")?),
        "linkAgent" => {
            team.active()?;
            team.link(arg("2")?)
        }
        "detach" => team.detach(arg("2")?),
        "snapshot" => team.part("observation", "snapshot", &[team.member_list()?]),
        "members" => team.members(),
        "subscribe" => team.subscribe_to("listeners", arg("2")?),
        "messages" => team.part("mailbox", "messages", &[]),
        "sendMessage" => team.send(arg("2")?),
        "followup" => team.followup([arg("2")?, arg("3")?, arg("4")?, arg("5")?]),
        "whenIdle" => team.part("work", "whenIdle", &[team.address(arg("2")?)?, arg("3")?]),
        "notifySteer" => team.notify_steer(arg("2")?),
        "wake" => team.wake(arg("2")?, arg("3")?),
        "cancel" => team.cancel(arg("2")?, arg("3")?),
        "dispose" => team.dispose(arg("2")?),
        "toolsFor" => team.tools(arg("2")?, arg("3")?, arg("4")?),
        "instructionsFor" => team.helper("teamInstructions", &[team.get("id")?, team.get("roster")?, arg("2")?]),
        "messageByteLimit" => team.get("maxMessageBytes"),
        "beginWait" => team.begin_wait(arg("2")?, arg("3")?),
        "recordOutcome" => team.record_outcome([arg("2")?, arg("3")?, arg("4")?]),
        "markPending" => team.helper("markPending", &[team.local(arg("2")?)?, arg("3")?]),
        _ => Err(js.error("TypeError", "Unknown agent team command")),
    }?;
    team.retain_receiver(&method, &args)?;
    Ok(result)
}

type Callback<J> = fn(Team<J>, [<J as Js>::Value; 4]) -> JsResult<J>;

struct Team<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Team<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.instance, key)
    }

    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.instance, key, &value)
    }

    fn part(&self, field: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(field)?, method, args)
    }

    fn helper(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, method, args)
    }

    fn public(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.instance, method, args)
    }

    fn construct(&self, class: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.js.get(&self.hooks, class)?, args)
    }

    fn bound(&self, call: fn(Self, [J::Value; 4]) -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let callback = js.function5(move |[instance, a, b, c, d]| {
            call(
                Self {
                    js,
                    instance,
                    hooks: hooks.clone(),
                },
                [a, b, c, d],
            )
        })?;
        js.bind_private(&callback, &[js.undefined(), self.instance.clone()])
    }

    fn callbacks(&self, group: &str, methods: &[(&'static str, Callback<J>)]) -> JsResult<J> {
        let js = self.js;
        let mut groups = js.get_static(&self.hooks, "callbackGroups")?;
        if js.is_undefined(&groups) {
            groups = js.call_static(&js.global_value("Object")?, "create", &[js.null()])?;
            js.set(&self.hooks, "callbackGroups", &groups)?;
        }
        let mut entry = js.get(&groups, group)?;
        if js.is_undefined(&entry) {
            entry = js.object()?;
            for &(name, call) in methods {
                js.set(&entry, name, &Self::callback_factory(js, call)?)?;
            }
            js.set(&groups, group, &entry)?;
        }
        let data = js.array(&[self.instance.clone(), self.hooks.clone()])?;
        let result = js.object()?;
        for &(name, _) in methods {
            let invoke = js.get_static(&entry, name)?;
            let callback = js.bind_private(&invoke, &[js.undefined(), data.clone()])?;
            js.set(&result, name, &callback)?;
        }
        Ok(result)
    }

    fn callback_factory(js: J, call: Callback<J>) -> JsResult<J> {
        js.function5(move |[data, a, b, c, d]| {
            let instance = js.get_static(&data, "0")?;
            let hooks = js.get_static(&data, "1")?;
            call(Self { js, instance, hooks }, [a, b, c, d])
        })
    }

    fn local(&self, name: J::Value) -> JsResult<J> {
        self.part("roster", "requireLocalMember", &[name])
    }

    fn address(&self, name: J::Value) -> JsResult<J> {
        self.part("roster", "requireAddress", &[name])
    }

    fn members(&self) -> JsResult<J> {
        self.part("roster", "members", &[])
    }

    fn member_list(&self) -> JsResult<J> {
        let js = self.js;
        let members = self.get("members")?;
        if js.equal(&members, &js.get(&self.hooks, "originalMembers")?) {
            self.members()
        } else {
            js.invoke(&members, &self.instance, &[])
        }
    }

    fn active(&self) -> JsResult<J> {
        self.part("work", "assertActive", &[])
    }

    fn member_by_name(&self, name: &J::Value) -> JsResult<J> {
        let js = self.js;
        for member in js.elements(&self.member_list()?)? {
            if js.equal(&js.get(&member, "name")?, name) {
                return Ok(member);
            }
        }
        Ok(js.undefined())
    }

    fn for_set(&self, key: &str, mut visit: impl FnMut(J::Value) -> JsResult<J, ()>) -> JsResult<J, ()> {
        let js = self.js;
        let set = self.get(key)?;
        if js.numeric(&js.get(&set, "size")?) == Some(0.0) {
            return Ok(());
        }
        let iter = js.call(&set, "values", &[])?;
        loop {
            let item = js.call(&iter, "next", &[])?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(());
            }
            visit(js.get(&item, "value")?)?;
        }
    }

    fn subscribe_to(&self, field: &str, listener: J::Value) -> JsResult<J> {
        let js = self.js;
        let set = self.get(field)?;
        js.call(&set, "add", std::slice::from_ref(&listener))?;
        let callback = js.function(move |[set, listener, _]| {
            js.call(&set, "delete", &[listener])?;
            Ok(js.undefined())
        })?;
        let callback = js.bind_private(&callback, &[js.undefined(), set, listener])?;
        self.helper("releaseOnce", &[callback])
    }

    fn attach(&self, session: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        self.active()?;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        self.part("roster", "attach", &[session.clone(), options.clone()])?;
        let name = js.get(&options, "name")?;
        let name = Roster::member_name((!js.nullish(&name)).then_some(name), || {
            js.get(&js.get(&session, "definition")?, "id")
        })?;
        self.part("results", "forget", &[name])
    }

    fn detach(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        self.active()?;
        let member = self.member_by_name(&name)?;
        for step in membership::detach((!js.is_undefined(&member)).then_some(member)) {
            match step {
                Departure::Remove => self.part("roster", "detach", std::slice::from_ref(&name))?,
                Departure::Archive(previous) => self.part("results", "archive", &[previous])?,
                Departure::Closed => {
                    return self.part(
                        "observation",
                        "record",
                        &[js.record(&[("kind", js.string("member-closed")), ("member", name)])?],
                    );
                }
            };
        }
        Ok(js.undefined())
    }

    fn tools(&self, sender: J::Value, access: J::Value, idle: J::Value) -> JsResult<J> {
        let js = self.js;
        let access = if js.is_undefined(&access) {
            super::team_support::access_value(js, membership::DEFAULT_ACCESS)
        } else {
            access
        };
        let idle = if js.is_undefined(&idle) {
            self.bound(|team, [name, signal, _, _]| team.public("whenIdle", &[name, signal]))?
        } else {
            idle
        };
        let mut tools = self.get("teamTools")?;
        if js.is_undefined(&tools) {
            let host = self.tools_host(js.undefined(), false)?;
            tools = self.construct("Tools", &[host])?;
            self.set("teamTools", tools.clone())?;
        }
        js.call(&tools, "toolsFor", &[sender, access, idle])
    }

    fn default_reason(&self, reason: J::Value, fallback: &str) -> JsResult<J> {
        if self.js.is_undefined(&reason) {
            self.js.new_instance("Error", &[self.js.string(fallback)])
        } else {
            Ok(reason)
        }
    }

    fn cancel(&self, name: J::Value, reason: J::Value) -> JsResult<J> {
        let reason = self.default_reason(reason, teardown::CANCEL)?;
        self.part("work", "cancel", &[self.address(name)?, reason])
    }

    fn dispose(&self, reason: J::Value) -> JsResult<J> {
        self.part("work", "dispose", &[self.default_reason(reason, teardown::DISPOSE)?])
    }

    fn release_handles(&self) -> JsResult<J, ()> {
        for field in ["results", "listeners", "wakeGuards", "waitGuards", "observation"] {
            self.part(field, "clear", &[])?;
        }
        Ok(())
    }

    fn clear(&self) -> JsResult<J> {
        let js = self.js;
        for step in membership::clear() {
            let field = match step {
                Clear::Roster => "roster",
                Clear::Disposed => {
                    self.emit(js.record(&[("type", js.string("team-disposed")), ("teamId", self.get("id")?)])?)?;
                    continue;
                }
                Clear::Mailbox => "mailbox",
                Clear::Coordination => "coordination",
                Clear::Release => {
                    self.release_handles()?;
                    continue;
                }
            };
            self.part(field, "clear", &[])?;
        }
        self.set("onEvent", js.undefined())?;
        self.set("onAgentEvent", js.undefined())?;
        Ok(js.undefined())
    }
}
