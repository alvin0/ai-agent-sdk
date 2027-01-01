//! Local team tools issue typed effects, reusing the same mailbox, request parsers and public results.
use super::{
    super::{ManagedFault, controls::compatibility},
    Connected, Delivery, Error, Join, Local, Moment, Profile, Record, mailbox, managed_catalog, team,
};
use crate::{
    run_engine::{
        agent::{Definition, RequestTemplate, Session, ToolBudget, ToolSchema},
        session::managed_members::MemberView,
    },
    team::{
        managed_catalog::{Tool, WaitLimits},
        managed_prompt::Tools,
        membership,
    },
};
use serde_json::Value;

/// A model-callable team control on an attached session.
#[derive(Clone)]
pub struct Control {
    tool: Tool,
    schema: ToolSchema,
}

/// Result of one control call. A wake runs independently of its delivery receipt.
pub enum ControlResult {
    /// Return the value to the model.
    Ready(Value),
    /// Inject before returning a delivery receipt.
    Local(Box<super::Injection>),
    /// Block only this call until the next change or timeout.
    Wait(Join),
    /// A reply from the linked transport completes this tool.
    Linked(super::super::resident::LinkedReservation),
}

fn wire(value: impl serde::Serialize) -> Result<Value, Error> {
    serde_json::to_value(value).map_err(|error| Error::host(error.to_string()))
}

impl Local {
    pub(super) fn view(&self) -> Result<Value, Error> {
        wire(self.metadata())
    }

    pub(super) fn metadata(&self) -> MemberView<'_> {
        let failed = self.error.as_deref();
        let identity = (
            self.name.as_str(),
            self.agent.as_str(),
            Some(self.conversation.as_str()),
            self.description.as_deref(),
        );
        MemberView::attached(
            identity,
            self.role,
            (self.running || self.requested(), self.held(), failed),
        )
    }
}

pub(super) struct Guidance {
    pub(super) external: bool,
    access: Tools,
    extra: Option<String>,
}

impl Guidance {
    fn view(&self) -> (Tools, Option<&str>) {
        (self.access, self.extra.as_deref())
    }
}

impl Connected {
    /// Access and guidance of the current local member. Unknown addresses get the default team prompt.
    pub fn instructions_for(&self, name: &str) -> Result<String, Error> {
        membership::address(name).map_err(|error| Error::config(error.message))?;
        let member = self.roster.lookup(name, true).and_then(|slot| self.members.get(&slot));
        Ok(membership::instructions(
            &self.id,
            name,
            member.map(|m| m.options.view()),
        ))
    }

    /// Controls may be requested before attachment. Resolve the sender when a control is used.
    pub fn tools_for(&self, name: &str, access: Option<Tools>) -> Result<Vec<Control>, Error> {
        self.active()?;
        membership::address(name).map_err(|error| Error::config(error.message))?;
        Control::catalog(access.unwrap_or(membership::DEFAULT_ACCESS), self.wait_limits())
    }

    /// Resolve a tool sender against the active team. No implicit sender by default.
    pub fn sender(&self, name: &str) -> Result<u32, Error> {
        self.active()?;
        self.local_named(name)
    }
}

impl Profile {
    /// Configure a port's visibility before attaching it to a local roster.
    pub fn set_access(&mut self, access: Tools) {
        self.tools = Some(!matches!(access, Tools::Disabled));
        self.reporting = matches!(access, Tools::Reporting);
    }

    /// Local tool visibility. Defaults to full.
    pub fn access(&self) -> Tools {
        membership::access(self.tools == Some(false), self.reporting)
    }

    /// Mark an application-defined control plane. Its tools and guidance replace the built-in team surface.
    pub fn external(&mut self) {
        self.external = true;
    }

    pub(super) fn guidance(&self) -> Guidance {
        let access = self.access();
        Guidance {
            external: self.external,
            access,
            extra: self.instructions.clone(),
        }
    }

    /// Apply the member's explicit conversation id before the shared default, preserving the session id otherwise.
    pub fn bind(
        &self,
        session: &mut Session,
        template: &mut RequestTemplate,
        (shared, role): (Option<&str>, super::TeamRole),
    ) -> Result<String, Error> {
        if let Some(id) = self.conversation_id.as_deref().or(shared) {
            session.team_identity(template, id);
        }
        if let Some(host) = session.state.lifecycle.as_mut() {
            host.worker = crate::run_engine::lifecycle_hooks::session::Worker::attached(
                role == super::TeamRole::Peer,
                &template.definition.id,
                self.agent_type.as_deref(),
                self.lifecycle_task.as_deref(),
            );
        }
        session
            .conversation_id()
            .map(str::to_owned)
            .ok_or_else(|| Error::host("missing conversation id"))
    }

    /// Install the control schemas and instructions once. Full coordination is the default.
    pub fn install(
        &self,
        definition: &mut Definition,
        (team, name): (&str, &str),
        (minimum, timeout): (u32, Option<u32>),
    ) -> Result<Vec<Control>, Error> {
        if self.external {
            return Ok(Vec::new());
        }
        let guidance = self.guidance();
        definition.instructions.push_str("\n\n");
        definition
            .instructions
            .push_str(&membership::instructions(team, name, Some(guidance.view())));
        if let Some(extra) = &self.collaboration {
            definition.instructions.push('\n');
            definition.instructions.push_str(extra);
        }
        let controls = Control::catalog(guidance.access, (minimum, timeout))?;
        let mut tools = definition.tools.to_vec();
        for control in &controls {
            let schema = &control.schema;
            let budget = ToolBudget {
                exempt: control.tool.budget_exempt(),
                ..ToolBudget::default()
            };
            definition.tool_budgets.insert(schema.name.clone(), budget);
            tools.push(schema.clone());
        }
        definition.tools = tools.into();
        Ok(controls)
    }
}

impl Control {
    fn catalog(access: Tools, (minimum, timeout): (u32, Option<u32>)) -> Result<Vec<Self>, Error> {
        if matches!(access, Tools::Disabled) {
            return Ok(Vec::new());
        }
        let limits = WaitLimits { minimum, timeout };
        let mut controls = Vec::new();
        for (tool, data) in managed_catalog::compatibility::worker(limits, matches!(access, Tools::Full)) {
            let data = managed_catalog::Schema::from_metadata(data).map_err(|e| Error::config(e.to_string()))?;
            let schema = ToolSchema {
                name: data.name,
                description: data.description,
                parameters: data.parameters,
                timeout: None,
            };
            controls.push(Control { tool, schema });
        }
        Ok(controls)
    }

    /// Shared descriptor, including the default schema and description.
    pub fn schema(&self) -> ToolSchema {
        self.schema.clone()
    }

    /// True only for controls which can run concurrently with other tools.
    pub fn concurrent(&self) -> bool {
        self.tool.concurrent()
    }

    /// Resolve arguments and issue any resulting effect. Errors are returned to the model.
    pub fn call(&self, team: &mut Connected, sender: u32, (raw, now): (Value, Moment)) -> Result<ControlResult, Error> {
        team.active()?;
        let value = match self.tool {
            Tool::List => {
                compatibility::check_roster(&raw).map_err(Error::tool)?;
                Value::Array(
                    team.members
                        .values()
                        .map(Local::view)
                        .chain(team.peers.views().map(wire))
                        .collect::<Result<_, _>>()?,
                )
            }
            Tool::Message | Tool::Followup => {
                let (name, text) = compatibility::message_input(&raw).map_err(Error::tool)?;
                let delivery = if self.tool == Tool::Message {
                    Delivery::Quiet
                } else {
                    Delivery::Wakeup
                };
                if let Some(id) = team.peers.link_named(name) {
                    let send = team.remote(sender, (id, name), (mailbox::Input::Text(text.into()), delivery, now))?;
                    return Ok(ControlResult::Linked(send));
                }
                return team
                    .send(sender, (name, mailbox::Input::Text(text.into())), (delivery, now))
                    .map(ControlResult::Local);
            }
            Tool::Wait => return Join::start(team, sender, (&raw, now)),
            Tool::Result => team.page(raw)?,
            _ => return Err(Error::host("unavailable team control")),
        };
        Ok(ControlResult::Ready(value))
    }
}

impl Connected {
    fn page(&self, raw: Value) -> Result<Value, Error> {
        let args = team::result_page::parse_value(&raw).map_err(|e| Error::tool(e.message))?;
        let name = args
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::tool("missing target"))?;
        if let Some(page) = self.peers.peer_page(name, &args) {
            return Ok(page?);
        }
        let member = self.local(self.lookup(name)?)?;
        let metadata = member.view()?;
        match &member.outcome {
            Some(outcome) => outcome.page(&args, metadata).map_err(|e| Error::tool(e.message)),
            None => Ok(metadata),
        }
    }

    pub(super) fn send(
        &mut self,
        sender: u32,
        (name, input): (&str, mailbox::Input),
        (delivery, now): (Delivery, Moment),
    ) -> Result<Box<super::Injection>, Error> {
        let slot = self.lookup(name)?;
        team::check_recipient(slot == sender).map_err(|e| Error::tool(e.message))?;
        let counter = self
            .last_message
            .checked_add(1)
            .ok_or_else(|| Error::host("message id exhausted"))?;
        let frame = Record::frame(
            (
                &self.id,
                format!("message-{counter}"),
                format!("input-{counter}"),
                &now.at,
            ),
            (self.local(sender)?.address(), self.local(slot)?.address()),
            (input, delivery, self.max_message_bytes),
        )
        .map_err(ManagedFault::from)?;
        let injection = super::Injection::reserve(self, slot, delivery, frame)?;
        self.last_message = counter;
        Ok(injection)
    }
}
