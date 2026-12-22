use super::{Js, JsResult, Tools, bind_callback};

impl<J: Js> Tools<J> {
    pub(super) fn templates(&self) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let current = js.get(&hooks, "fixedTools")?;
        if !js.is_undefined(&current) {
            return Ok(current);
        }
        let list = self.list()?;
        let send = self.message(false)?;
        let followup = self.message(true)?;
        let templates = js.record(&[("list", list), ("send", send), ("followup", followup)])?;
        js.set(&hooks, "fixedTools", &templates)?;
        Ok(templates)
    }

    fn list(&self) -> JsResult<J> {
        let js = self.js;
        let params = js.record(&[
            ("type", js.string("object")),
            ("properties", js.object()?),
            ("additionalProperties", js.boolean(false)),
        ])?;
        let parse = bind_callback(js, &self.get("hooks")?, move |[hooks, raw, _]| {
            js.call(&hooks, "emptyObject", &[raw, js.string("list_agents")])
        })?;
        self.template(
            (
                "list_agents",
                "List local and remote addressable agents, their protocols, supported delivery modes, and status.",
            ),
            [params, parse],
            true,
        )
        .and_then(|tool| self.helper("defineTool", &[tool]))
    }

    fn message(&self, followup: bool) -> JsResult<J> {
        let js = self.js;
        let (name, description, input) = if followup {
            (
                "followup_task",
                concat!(
                    "Send active work to a local agent or interoperable remote A2A peer ",
                    "and return acceptance immediately for local work. Remote calls return their transport result. ",
                    "Use wait_agents to join local work; it returns new settled results."
                ),
                "Follow-up instruction the target must process.",
            )
        } else {
            (
                "send_message",
                concat!(
                    "Send quiet context to another local agent from list_agents, other than yourself.",
                    " This does not start a task or return its final result. Remote A2A peers require followup_task."
                ),
                "Message to add to the target context.",
            )
        };
        let params = self.helper("messageToolSchema", &[js.string(input)])?;
        let parse = js.get(&self.get("hooks")?, "parseMessageTool")?;
        let fields = self.template((name, description), [params, parse], false)?;
        self.helper("defineTool", &[fields])
    }

    fn template(
        &self,
        (name, description): (&str, &str),
        [params, parse]: [J::Value; 2],
        concurrent: bool,
    ) -> JsResult<J> {
        let js = self.js;
        let fields = js.record(&[
            ("name", js.string(name)),
            ("budgetExempt", js.boolean(true)),
            ("description", js.string(description)),
            ("parameters", params),
            ("parse", parse),
            ("execute", js.function(move |_| Ok(js.undefined()))?),
        ])?;
        if concurrent {
            js.define(
                &fields,
                "isConcurrencySafe",
                &js.function(move |_| Ok(js.boolean(true)))?,
            )?;
        }
        Ok(fields)
    }

    pub(super) fn wait_template(&self) -> JsResult<J> {
        let js = self.js;
        let host = self.get("host")?;
        let timeout = js.get(&host, "waitTimeoutMs")?;
        let minimum = js.get(&host, "minWaitTimeoutMs")?;
        let hooks = self.get("hooks")?;
        let shared = js.is_undefined(&timeout) && js.equal(&minimum, &js.get(&hooks, "DEFAULT_MIN_WAIT_TIMEOUT_MS")?);
        if shared {
            let current = js.get(&hooks, "defaultWait")?;
            if !js.is_undefined(&current) {
                return Ok(current);
            }
        }
        let params = self.helper("waitToolSchema", &[timeout.clone(), minimum])?;
        let parse = js.get(&hooks, "parseWaitTool")?;
        let fields = self.template(
            (
                "wait_agents",
                concat!(
                    "Join all selected agents until they settle or the timeout expires. Prefer long waits. ",
                    "Returns compact new results directly, without repeating settlement notices. ",
                    "Returns early with interrupted=true when the user sends you something while you wait, ",
                    "so read that before waiting again."
                ),
            ),
            [params, parse],
            true,
        )?;
        if !js.is_undefined(&timeout) {
            let timeout = (js.numeric(&timeout).unwrap_or_default() + 1_000.0).min(2_147_483_647.0);
            js.set(&fields, "timeoutMs", &js.number(timeout))?;
        }
        let tool = self.helper("defineTool", &[fields])?;
        if shared {
            js.set(&hooks, "defaultWait", &tool)?;
        }
        Ok(tool)
    }
}
