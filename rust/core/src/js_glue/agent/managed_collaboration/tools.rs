use super::{Collaboration, Js, JsResult, overlay, promise};
use crate::js_glue::team_signals::combine;

impl<J: Js> Collaboration<J> {
    pub(super) fn tools(&self, sender: J::Value, access: J::Value) -> JsResult<J> {
        let js = self.js;
        let access = if js.is_undefined(&access) {
            js.string("full")
        } else {
            access
        };
        let controller = self.controller(&sender)?;
        let base = js.call(&self.host("basePort")?, "toolsFor", &[sender.clone(), access])?;
        let mut tools = Vec::new();
        for tool in js.elements(&base)? {
            if !js.equal(&js.get(&tool, "name")?, &js.string("followup_task")) {
                tools.push(tool);
            }
        }
        for tool in &mut tools {
            let name = js.get(tool, "name")?;
            if js.equal(&name, &js.string("send_message")) {
                *tool = self.message_tool(sender.clone(), js.get(tool, "name")?)?;
            }
        }
        let board = self.helper(
            "collaborationBoardTools",
            &[self.get("board")?, sender.clone(), self.host("lead")?],
        )?;
        tools.extend(js.elements(&board)?);
        let tools = tools
            .into_iter()
            .map(|tool| self.wrap_tool(tool, sender.clone(), controller.clone()))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.call(&js.global_value("Object")?, "freeze", &[js.array(&tools)?])
    }

    fn controller(&self, name: &J::Value) -> JsResult<J> {
        let js = self.js;
        let key = std::slice::from_ref(name);
        if js.truthy(&self.part("sessions", "has", key)?) && !self.has_member(name)? {
            self.close_member(name.clone())?;
        }
        let current = self.part("controllers", "get", key)?;
        if !js.is_undefined(&current) {
            return Ok(current);
        }
        let controller = js.new_instance("AbortController", &[])?;
        self.part("controllers", "set", &[name.clone(), controller.clone()])?;
        Ok(controller)
    }

    fn message_tool(&self, sender: J::Value, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let execute = self.bind(|state, [sender, params, ctx, _]| {
            let js = state.js;
            promise(js, |scope| async move {
                let target = js.get(&params, "target")?;
                let message = js.get(&params, "message")?;
                let result = state.deliver([sender, target, message], js.get(&ctx, "signal")?);
                scope.wait_result(result).await
            })
        })?;
        let limit = js.global_call("String", &[self.get("maxPeerTurnsPerPair")?])?;
        let description = format!(
            concat!(
                "Send attributed context to a collaboration member. Idle recipients start a new turn; ",
                "busy recipients read it at their next step. Returns acceptance only. ",
                "At most {} message-triggered turn credits per pair for this team lifetime.",
            ),
            js.text(&limit).unwrap_or_default()
        );
        self.helper(
            "defineTool",
            &[js.record(&[
                ("name", name),
                ("budgetExempt", js.boolean(true)),
                ("description", js.string(&description)),
                (
                    "parameters",
                    self.helper(
                        "messageToolSchema",
                        &[js.string("Actionable findings or request; avoid acknowledgement loops.")],
                    )?,
                ),
                ("parse", js.get(&self.hooks, "parseMessageTool")?),
                ("execute", js.call(&execute, "bind", &[js.undefined(), sender])?),
            ])?],
        )
    }

    fn wrap_tool(&self, tool: J::Value, sender: J::Value, controller: J::Value) -> JsResult<J> {
        let js = self.js;
        let capture = js.record(&[("tool", tool.clone()), ("sender", sender), ("controller", controller)])?;
        let callback = self.bind(|state, [capture, args, ctx, _]| {
            let js = state.js;
            promise(js, |scope| async move {
                let result = state.execute_tool(&capture, args, ctx)?;
                scope.wait_result(Ok(result)).await
            })
        })?;
        let execute = js.call(&callback, "bind", &[js.undefined(), capture])?;
        self.helper("markControl", &[overlay(js, tool, &[("execute", execute)])?])
    }

    fn execute_tool(&self, capture: &J::Value, args: J::Value, ctx: J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = combine(
            js,
            &[
                js.get(&ctx, "signal")?,
                js.get(&js.get(capture, "controller")?, "signal")?,
                self.host("signal")?,
            ],
        )?;
        js.call(&signal, "throwIfAborted", &[])?;
        self.assert_member(&js.get(capture, "sender")?)?;
        let tool = js.get(capture, "tool")?;
        let execute = js.get(&tool, "execute")?;
        self.user_call(
            "collaborationTool",
            [tool, execute],
            &[args, overlay(js, ctx, &[("signal", signal)])?],
        )
    }

    pub(super) fn send(self, message: [J::Value; 3], signal: J::Value) -> JsResult<J> {
        promise(self.js, |scope| async move {
            let pending = self.deliver(message, signal)?;
            scope.wait_result(Ok(pending)).await
        })
    }

    pub(super) fn send_input(self, message: [J::Value; 3], options: J::Value) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let interrupt = js.truthy(&js.get(&options, "interrupt")?);
            let signal = js.get(&options, "signal")?;
            if !interrupt {
                return scope.wait_result(self.send(message, signal)).await;
            }
            let [sender, target, message] = message;
            self.reserve(&sender, &target, &signal)?;
            self.host_call("redirect", &[sender, target.clone(), message])?;
            js.record(&[("target", target), ("accepted", js.boolean(true))])
        })
    }

    fn deliver(&self, [sender, target, message]: [J::Value; 3], signal: J::Value) -> JsResult<J> {
        let js = self.js;
        self.reserve(&sender, &target, &signal)?;
        self.team_call(
            "sendMessage",
            &[js.record(&[
                ("from", sender),
                ("target", target),
                ("message", message),
                ("delivery", js.string("wakeup")),
                ("signal", combine(js, &[signal, self.host("signal")?])?),
            ])?],
        )
    }

    fn reserve(&self, sender: &J::Value, target: &J::Value, signal: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.assert_member(sender)?;
        self.assert_member(target)?;
        if !js.nullish(signal) {
            js.call(signal, "throwIfAborted", &[])?;
        }
        let permit = self.state(
            "managedCollaborationReserve",
            &[("name", sender.clone()), ("target", target.clone())],
        )?;
        let exhausted = js.truthy(&js.get(&permit, "exhausted")?);
        self.timeline(&[
            ("kind", js.string("budget")),
            ("member", sender.clone()),
            ("budget", js.string("peer-turns")),
            ("action", js.string(if exhausted { "exhausted" } else { "consumed" })),
            ("used", js.get(&permit, "used")?),
            ("limit", js.get(&permit, "limit")?),
        ])?;
        if exhausted {
            return Err(js.throw(self.construct(
                "AgentSdkError",
                &[
                    js.string("peer turn limit reached; publish findings on the task board"),
                    js.string("TEAM_PEER_TURN_LIMIT"),
                ],
            )?));
        }
        Ok(())
    }
}
