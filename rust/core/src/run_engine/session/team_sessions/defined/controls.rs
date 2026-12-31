//! Local team tools issue typed effects, reusing the same mailbox, request parsers and public results.
use super::{
    super::{ManagedFault, controls::compatibility},
    Connected, Delivery, Error, Join, Local, Moment, Profile, Record, defaults, mailbox, managed_catalog,
    member_support, team,
};
use crate::{
    run_engine::{
        agent::{Definition, RequestTemplate, Session, ToolBudget, ToolSchema},
        session::{host_member_outcome::HostOutcome, managed_members::MemberView},
    },
    team::managed_catalog::{Tool, WaitLimits},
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
    /// Return the receipt immediately and start the recipient.
    Wake(u32, Value),
    /// Block only this call until the next change or timeout.
    Wait(Join),
}

fn wire(value: impl serde::Serialize) -> Result<Value, Error> {
    serde_json::to_value(value).map_err(|error| Error::host(error.to_string()))
}

impl Local {
    pub(super) fn view(&self) -> Result<Value, Error> {
        let failed = self.outcome.as_ref().and_then(HostOutcome::error);
        let identity = (
            self.name.as_str(),
            self.agent.as_str(),
            Some(self.conversation.as_str()),
            self.description.as_deref(),
        );
        wire(MemberView::attached(
            identity,
            self.role,
            (self.running || self.requested(), false, failed),
        ))
    }
}

impl Profile {
    /// Apply the member's explicit conversation id before the shared default, preserving the session id otherwise.
    pub fn bind(
        &self,
        session: &mut Session,
        template: &mut RequestTemplate,
        shared: Option<&str>,
    ) -> Result<String, Error> {
        if let Some(id) = self.conversation_id.as_deref().or(shared) {
            session.team_identity(template, id);
        }
        session
            .conversation_id()
            .map(str::to_owned)
            .ok_or_else(|| Error::host("missing conversation id"))
    }

    /// Install the control schemas and instructions once. Full coordination is the default.
    pub fn install(&self, definition: &mut Definition, team: &str, name: &str) -> Result<Vec<Control>, Error> {
        let disabled = self.tools == Some(false);
        let full = !self.reporting && !disabled;
        let instructions = member_support::instructions(team, name, full, disabled);
        definition.instructions.push_str("\n\n");
        definition.instructions.push_str(&instructions);
        if let Some(extra) = &self.collaboration {
            definition.instructions.push('\n');
            definition.instructions.push_str(extra);
        }
        if disabled {
            return Ok(Vec::new());
        }
        let limits = WaitLimits {
            minimum: super::super::resident::DEFAULT_MIN_WAIT_TIMEOUT_MS,
            timeout: None,
        };
        let mut tools = definition.tools.to_vec();
        let mut controls = Vec::new();
        for (tool, data) in managed_catalog::compatibility::worker(limits, full) {
            let data = managed_catalog::Schema::from_metadata(data).map_err(|e| Error::config(e.to_string()))?;
            let schema = ToolSchema {
                name: data.name,
                description: data.description,
                parameters: data.parameters,
                timeout: None,
            };
            let budget = ToolBudget {
                exempt: tool.budget_exempt(),
                ..ToolBudget::default()
            };
            definition.tool_budgets.insert(schema.name.clone(), budget);
            tools.push(schema.clone());
            controls.push(Control { tool, schema });
        }
        definition.tools = tools.into();
        Ok(controls)
    }
}

impl Control {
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
                Value::Array(team.members.values().map(Local::view).collect::<Result<_, _>>()?)
            }
            Tool::Message | Tool::Followup => {
                let (name, text) = compatibility::message_input(&raw).map_err(Error::tool)?;
                let delivery = if self.tool == Tool::Message {
                    Delivery::Quiet
                } else {
                    Delivery::Wakeup
                };
                return team.send(sender, (name, text), (delivery, now));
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
        let member = self.local(self.lookup(name)?)?;
        let metadata = member.view()?;
        match &member.outcome {
            Some(outcome) => outcome.page(&args, metadata).map_err(|e| Error::tool(e.message)),
            None => Ok(metadata),
        }
    }

    fn send(
        &mut self,
        sender: u32,
        (name, text): (&str, &str),
        (delivery, now): (Delivery, Moment),
    ) -> Result<ControlResult, Error> {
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
            (mailbox::Input::Text(text.into()), delivery, defaults::MESSAGE_BYTES),
        )
        .map_err(ManagedFault::from)?;
        let member = self
            .members
            .get_mut(&slot)
            .ok_or_else(|| Error::host("team recipient detached"))?;
        let accepted = self.mailbox.deliver(frame, |message| {
            member.input.push_back(message);
            Ok::<_, ManagedFault>(())
        })?;
        self.last_message = counter;
        let receipt = wire(accepted.owned_receipt())?;
        let schedule = member.request(delivery, counter);
        Ok(if schedule {
            ControlResult::Wake(slot, receipt)
        } else {
            ControlResult::Ready(receipt)
        })
    }
}
