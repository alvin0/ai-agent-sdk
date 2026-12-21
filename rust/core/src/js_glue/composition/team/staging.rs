use super::{Js, JsResult, Team, callback_with, freeze};
use crate::team::composed_runtime::{Projection, projection};

type PreparedMember<V> = (V, V);

impl<J: Js> Team<J> {
    pub(super) fn initialize(&self, raw: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let options = self.hook("captureRuntimeTeamOptions", &[raw])?;
        let prepared = self.preflight(&js.get_static(&options, "members")?)?;
        self.set("options", options.clone())?;
        self.set("pendingEvents", js.array(&[])?)?;
        self.set("lifecycle", js.new_instance("AbortController", &[])?)?;
        self.set("team", self.control_plane(&options)?)?;
        self.set("sessions", js.new_instance("Map", &[])?)?;
        self.set("activeRuns", js.new_instance("Set", &[])?)?;
        if let Err(error) = self.stage_sessions(prepared) {
            let error = js.caught(error)?;
            self.call(
                "lifecycle",
                "abort",
                &[js.new_instance("Error", &[js.string("Runtime agent team construction failed")])?],
            )?;
            js.call(&self.call("team", "dispose", &[])?, "catch", &[self.noop()?])?;
            return Err(js.throw(error));
        }
        self.flush_events()
    }

    fn preflight(&self, members: &J::Value) -> JsResult<J, Vec<PreparedMember<J::Value>>> {
        let js = self.js;
        js.elements(members)?
            .into_iter()
            .map(|member| {
                let tools = js.get_static(&member, "tools")?;
                let tool_names = if js.equal(&tools, &js.boolean(false)) {
                    js.array(&[])?
                } else {
                    self.field("hooks", "teamToolNames")?
                };
                let create = self.hook(
                    "preflightRuntimeTeamMember",
                    &[
                        self.get("host")?,
                        js.get_static(&member, "agent")?,
                        js.get_static(&member, "session")?,
                        tool_names,
                    ],
                )?;
                Ok((member, create))
            })
            .collect()
    }

    fn control_plane(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let config = js.record_static(&[
            ("id", js.get_static(options, "id")?),
            ("maxMembers", self.field("hooks", "members")?),
        ])?;
        self.copy_defined(
            &config,
            options,
            &[
                "maxMessages",
                "maxMessageBytes",
                "operationTimeoutMs",
                "observerTimeoutMs",
            ],
        )?;
        if !js.is_undefined(&js.get_static(options, "onEvent")?) {
            let event = self.callback(|team, args| team.on_event(team.arg(args, 0)))?;
            js.set_static(&config, "onEvent", &event)?;
        }
        self.copy_defined(&config, options, &["onAgentEvent"])?;
        let acquire = self.callback(|team, args| team.acquire(team.arg(args, 0)))?;
        js.construct(&self.field("hooks", "AgentTeam")?, &[config, acquire])
    }

    fn acquire(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let lease = self.call(
            "operations",
            "acquire",
            &[js.string("team-operation"), js.record_static(&[("signal", signal)])?],
        )?;
        callback_with(js, &lease, |js, lease, _| js.call_static(&lease, "settle", &[]))
    }

    fn flush_events(&self) -> JsResult<J, ()> {
        let js = self.js;
        let queued = self.get("pendingEvents")?;
        self.set("pendingEvents", js.undefined())?;
        for event in js.elements(&queued)? {
            self.emit(event)?;
        }
        Ok(())
    }

    pub(super) fn emit(&self, event: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.text(&self.field("operations", "status")?).as_deref() != Some("closed") {
            js.opt_call(&self.get("options")?, "onEvent", &[event])?;
        }
        Ok(())
    }

    fn on_event(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        if let Some(event) = self.project(&event)? {
            let queued = self.get("pendingEvents")?;
            if js.is_undefined(&queued) {
                self.emit(event)?;
            } else {
                js.call_static(&queued, "push", &[event])?;
            }
        }
        Ok(js.undefined())
    }

    fn project(&self, event: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let event_type = js.get_static(event, "type")?;
        let event_type = js.text(&event_type).unwrap_or_default();
        let data = match projection(&event_type) {
            Projection::Hide => return Ok(None),
            Projection::Forward => return Ok(Some(event.clone())),
            Projection::Attached => js.record_static(&[
                ("type", js.string(&event_type)),
                ("member", js.get(&js.get_static(event, "member")?, "name")?),
            ])?,
            Projection::Linked => self.linked_event(event)?,
            Projection::Message => {
                let message = js.get_static(event, "message")?;
                js.record_static(&[
                    ("type", js.string(&event_type)),
                    ("messageId", js.get_static(&message, "id")?),
                    ("target", js.get_static(&message, "target")?),
                ])?
            }
            Projection::Run(kind) => {
                js.record_static(&[("type", js.string(kind)), ("member", js.get_static(event, "member")?)])?
            }
            Projection::Failed => js.record_static(&[
                ("type", js.string(&event_type)),
                ("member", js.get_static(event, "member")?),
                ("error", self.failure_event()?),
            ])?,
        };
        Ok(Some(freeze(js, data)?))
    }

    fn linked_event(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let member = js.get_static(event, "member")?;
        let protocol = js.get_static(&member, "protocol")?;
        js.record_static(&[
            ("type", js.string("member-linked")),
            ("member", js.get_static(&member, "name")?),
            (
                "protocol",
                if js.nullish(&protocol) {
                    js.string("unknown")
                } else {
                    protocol
                },
            ),
        ])
    }

    fn failure_event(&self) -> JsResult<J> {
        let js = self.js;
        let failure = self.get("runFailure")?;
        if !js.is_undefined(&failure) {
            return Ok(failure);
        }
        let failure = freeze(
            js,
            js.record_static(&[
                ("code", js.string("TEAM_MEMBER_RUN_FAILED")),
                ("stage", js.string("team-operation")),
                ("message", js.string("Runtime team member operation failed")),
                ("usageCoverage", self.field("hooks", "NOT_APPLICABLE_USAGE_COVERAGE")?),
                ("possiblyBilledAttemptsWithoutUsage", js.number(0.0)),
            ])?,
        )?;
        self.set("runFailure", failure.clone())?;
        Ok(failure)
    }

    fn stage_sessions(&self, prepared: Vec<PreparedMember<J::Value>>) -> JsResult<J, ()> {
        let js = self.js;
        let attachments = js.array(&[])?;
        let staging = self.staging_port(&attachments)?;
        let ports = js.new_instance("Map", &[])?;
        let owner = self.field("lifecycle", "signal")?;
        for (member, create) in prepared {
            let name = js.get_static(&member, "name")?;
            let team = js.record_static(&[
                ("team", staging.clone()),
                ("name", name.clone()),
                ("role", js.get_static(&member, "role")?),
            ])?;
            self.copy_defined(&team, &member, &["description", "instructions", "tools"])?;
            let input = js.record_static(&[("team", team), ("ownerSignal", owner.clone())])?;
            let created = js.invoke(&create, &js.undefined(), &[input])?;
            self.call("sessions", "set", &[name.clone(), js.get_static(&created, "view")?])?;
            js.call_static(&ports, "set", &[name, js.get_static(&created, "port")?])?;
        }
        for attachment in js.elements(&attachments)? {
            let name = self.hook("memberName", &[js.get_static(&attachment, "name")?])?;
            let port = js.call_static(&ports, "get", std::slice::from_ref(&name))?;
            if js.is_undefined(&port) {
                return Err(js.error(
                    "Error",
                    &format!(
                        "Runtime team session '{}' was not staged",
                        js.text(&name).unwrap_or_default()
                    ),
                ));
            }
            self.call("team", "attach", &[port, attachment])?;
        }
        Ok(())
    }

    fn staging_port(&self, attachments: &J::Value) -> JsResult<J> {
        let js = self.js;
        let attach = callback_with(js, attachments, |js, attachments, args| {
            let attachment = args.get(1).cloned().unwrap_or_else(|| js.undefined());
            let attachment = if js.is_undefined(&attachment) {
                js.object()?
            } else {
                attachment
            };
            js.call_static(&attachments, "push", &[attachment])?;
            Ok(js.undefined())
        })?;
        let port = js.record_static(&[("attach", attach)])?;
        let team = self.get("team")?;
        for name in ["toolsFor", "instructionsFor"] {
            let callback = callback_with(js, &team, move |js, team, args| {
                let value = args.first().cloned().unwrap_or_else(|| js.undefined());
                js.call(&team, name, &[value])
            })?;
            js.set(&port, name, &callback)?;
        }
        freeze(js, port)
    }
}
