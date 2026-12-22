mod lifecycle;
mod tools;

use super::{Js, JsResult, overlay};
use crate::js_glue::promise::promise;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let collaboration = Collaboration {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    let [a, b, c, d] = [
        js.get(&args, "2")?,
        js.get(&args, "3")?,
        js.get(&args, "4")?,
        js.get(&args, "5")?,
    ];
    match method.as_str() {
        "init" => collaboration.init(a, b),
        "observeInvocation" => collaboration.base_observation(a, b),
        "attach" => collaboration.attach(a, b),
        "instructionsFor" => collaboration.instructions(a),
        "toolsFor" => collaboration.tools(a, b),
        "closeMember" => collaboration.close_member(a),
        "send" => collaboration.send([a, b, c], d),
        "sendInput" => collaboration.send_input([a, b, c], d),
        "whenMembersIdle" => collaboration.join(false, a),
        "whenQuiet" => collaboration.join(true, a),
        "onLeadEnd" => promise(js, |scope| collaboration.lead_end(scope, a, b)),
        "runLead" => promise(js, |scope| collaboration.run_lead(scope, a, b)),
        _ => Err(js.error("TypeError", "Unknown managed collaboration command")),
    }
}

#[derive(Clone)]
struct Collaboration<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Collaboration<J> {
    fn init(&self, options: J::Value, host: J::Value) -> JsResult<J> {
        let js = self.js;
        js.set(&self.instance, "host", &host)?;
        for field in ["sessions", "instructions", "controllers"] {
            js.set(&self.instance, field, &js.new_instance("Map", &[])?)?;
        }
        let limit = js.get(&options, "maxPeerTurnsPerPair")?;
        let limit = if js.nullish(&limit) { js.number(8.0) } else { limit };
        let limit = self.helper(
            "positiveInteger",
            &[limit, js.string("collaboration.maxPeerTurnsPerPair")],
        )?;
        js.set(&self.instance, "maxPeerTurnsPerPair", &limit)?;
        self.state(
            "managedCollaborationInit",
            &[("lead", self.host("lead")?), ("limit", limit)],
        )?;
        let requested = js.get(&options, "joinTimeoutMs")?;
        let requested = if js.nullish(&requested) {
            self.host("workerTimeoutMs")?
        } else {
            requested
        };
        let deadline = self.policy(
            "teamManagedCollaborationDeadline",
            &[("requested", requested), ("hook", self.host("leadHookTimeoutMs")?)],
        )?;
        let deadline = if js.nullish(&deadline) {
            js.undefined()
        } else {
            deadline
        };
        js.set(&self.instance, "joinTimeoutMs", &deadline)?;
        let activity = self.bind(|state, _| state.state("managedCollaborationActivity", &[]))?;
        let notifications = self.construct(
            "CollaborationNotifications",
            &[self.host("team")?, self.host("lead")?, self.get("sessions")?, activity],
        )?;
        js.set(&self.instance, "notifications", &notifications)?;
        let board = self.construct("CollaborationTaskBoard", &[options, self.board_host()?])?;
        js.set(&self.instance, "board", &board)?;
        Ok(js.undefined())
    }

    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.instance, name)
    }

    fn host(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("host")?, name)
    }

    fn host_call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("host")?, name, args)
    }

    fn team_call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.host("team")?, name, args)
    }

    fn part(&self, field: &str, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(field)?, name, args)
    }

    fn helper(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, name, args)
    }

    fn user_call(&self, name: &str, [receiver, function]: [J::Value; 2], args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let data = js.record(&[
            ("receiver", receiver),
            ("function", function),
            ("args", js.array(args)?),
        ])?;
        let callback = crate::js_glue::callback::callback_with(js, &data, |js, data, _| {
            let args = js.elements(&js.get(&data, "args")?)?;
            js.invoke(&js.get(&data, "function")?, &js.get(&data, "receiver")?, &args)
        })?;
        // The caller's signal is already on the tool context. Allow the callback
        // to settle so its result or original thrown value reaches the caller.
        self.helper("callRustHost", &[js.string(name), callback])
    }

    fn construct(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.js.get(&self.hooks, name)?, args)
    }

    fn state(&self, operation: &str, fields: &[(&str, J::Value)]) -> JsResult<J> {
        let js = self.js;
        let command = js.record(fields)?;
        js.define(&command, "op", &js.string(operation))?;
        self.helper("applyManagedState", &[self.instance.clone(), command])
    }

    fn policy(&self, operation: &str, fields: &[(&str, J::Value)]) -> JsResult<J> {
        self.helper("agentPolicy", &[self.js.string(operation), self.js.record(fields)?])
    }

    fn bind(&self, invoke: fn(Self, [J::Value; 4]) -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let function = js.function5(move |[instance, a, b, c, d]| {
            invoke(
                Self {
                    js,
                    instance,
                    hooks: hooks.clone(),
                },
                [a, b, c, d],
            )
        })?;
        js.bind_private(&function, &[js.undefined(), self.instance.clone()])
    }

    fn base_observation(&self, sender: J::Value, signal: J::Value) -> JsResult<J> {
        self.js
            .opt_call(&self.host("basePort")?, "observeInvocation", &[sender, signal])?;
        Ok(self.js.undefined())
    }

    fn attach(&self, session: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        js.call(&self.host("basePort")?, "attach", &[session.clone(), options.clone()])?;
        self.part("sessions", "set", &[self.name(&session, &options)?, session.clone()])?;
        let name = self.name(&session, &options)?;
        let instructions = js.get(&options, "instructions")?;
        let instructions = if js.nullish(&instructions) {
            js.string("")
        } else {
            instructions
        };
        self.part("instructions", "set", &[name, instructions])?;
        self.state(
            "managedCollaborationAttach",
            &[("name", self.name(&session, &options)?)],
        )?;
        Ok(js.undefined())
    }

    fn name(&self, session: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let name = js.get(options, "name")?;
        if js.nullish(&name) {
            js.get(&js.get(session, "definition")?, "id")
        } else {
            Ok(name)
        }
    }

    fn instructions(&self, name: J::Value) -> JsResult<J> {
        self.policy(
            "teamManagedCollaborationInstructions",
            &[
                ("name", name.clone()),
                ("team", self.js.get(&self.host("team")?, "id")?),
                ("instructions", self.part("instructions", "get", &[name])?),
            ],
        )
    }

    fn has_member(&self, name: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        for member in js.elements(&self.team_call("members", &[])?)? {
            if js.equal(&js.get(&member, "name")?, name) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn assert_member(&self, name: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call(&self.host("signal")?, "throwIfAborted", &[])?;
        if !js.truthy(&self.state("managedCollaborationHas", &[("name", name.clone())])?) || !self.has_member(name)? {
            return Err(js.throw(self.member_error("unknown collaboration member '", name, "'")?));
        }
        Ok(())
    }

    fn member_error(&self, prefix: &str, name: &J::Value, suffix: &str) -> JsResult<J> {
        let js = self.js;
        let concat = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
        let message = js.invoke(&concat, &js.string(prefix), &[name.clone(), js.string(suffix)])?;
        js.new_instance("Error", &[message])
    }

    fn close_member(&self, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let key = std::slice::from_ref(&name);
        let controller = self.part("controllers", "get", key)?;
        if !js.nullish(&controller) {
            let reason = self.member_error("collaboration member '", &name, "' closed")?;
            js.call(&controller, "abort", &[reason])?;
        }
        self.part("controllers", "delete", key)?;
        self.state("managedCollaborationClose", &[("name", name.clone())])?;
        self.part("sessions", "delete", key)?;
        self.part("instructions", "delete", key)?;
        if !js.truthy(&js.get(&self.host("signal")?, "aborted")?) {
            self.part(
                "notifications",
                "memberClosed",
                &[name, self.part("board", "snapshot", &[])?],
            )?;
        }
        Ok(js.undefined())
    }

    fn board_host(&self) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            ("lead", self.host("lead")?),
            ("signal", self.host("signal")?),
            (
                "assertMember",
                self.bind(|state, [name, _, _, _]| {
                    state.assert_member(&name)?;
                    Ok(state.js.undefined())
                })?,
            ),
            ("beforeChange", self.bind(Self::before_change)?),
            ("changed", self.bind(Self::changed)?),
        ])
    }

    fn before_change(self, [actor, action, task, signal]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        if !matches!(js.text(&action).as_deref(), Some("create" | "complete")) {
            return Ok(js.undefined());
        }
        let session = self.part("sessions", "get", &[actor])?;
        if js.is_undefined(&session) {
            return Ok(js.undefined());
        }
        let lifecycle = self.helper("sessionLifecycle", &[session])?;
        js.opt_call(&lifecycle, "task", &[action, task, signal])
    }

    fn changed(self, [before, after, actor, change]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        let operation = js.get(&change, "operation")?;
        let task = js.get(&change, "task")?;
        self.timeline(&[
            ("kind", js.string("board-operation")),
            ("member", actor.clone()),
            ("taskId", js.get(&task, "id")?),
            ("operation", operation),
            ("revision", js.get(&task, "revision")?),
            ("status", js.get(&task, "status")?),
        ])?;
        if !js.equal(&actor, &self.host("lead")?) {
            self.state("managedCollaborationActivity", &[])?;
        }
        self.part("notifications", "changed", &[before, after])
    }

    fn timeline(&self, fields: &[(&str, J::Value)]) -> JsResult<J> {
        self.helper("recordTeamTimeline", &[self.host("team")?, self.js.record(fields)?])
    }
}
