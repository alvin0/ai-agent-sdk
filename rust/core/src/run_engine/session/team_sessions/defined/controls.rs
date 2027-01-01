//! Local team tools issue typed effects, reusing the same mailbox, request parsers and public results.
use super::{
    super::{ManagedFault, controls::compatibility},
    Connected, Delivery, Error, Join, Local, Moment, Profile, Record, mailbox, managed_catalog, member_support, team,
};
use crate::{
    run_engine::{
        agent::{Definition, RequestTemplate, Session, ToolBudget, ToolSchema},
        session::managed_members::MemberView,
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
    pub fn install(
        &self,
        definition: &mut Definition,
        (team, name): (&str, &str),
        (minimum, timeout): (u32, Option<u32>),
    ) -> Result<Vec<Control>, Error> {
        let access = member_support::access(self.tools == Some(false), || Ok::<_, Error>(self.reporting))?;
        let disabled = access.is_none();
        let full = access == Some("full");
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
        let limits = WaitLimits { minimum, timeout };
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
                let (receipt, schedule) =
                    team.send(sender, (name, mailbox::Input::Text(text.into())), (delivery, now))?;
                let receipt = wire(receipt)?;
                return Ok(match schedule {
                    Some(slot) => ControlResult::Wake(slot, receipt),
                    None => ControlResult::Ready(receipt),
                });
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
    ) -> Result<(mailbox::OwnedReceipt, Option<u32>), Error> {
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
        let member = self
            .members
            .get_mut(&slot)
            .ok_or_else(|| Error::host("team recipient detached"))?;
        let accepted = self.mailbox.deliver(frame, |message| {
            member.input.push_back(message);
            Ok::<_, ManagedFault>(())
        })?;
        self.last_message = counter;
        self.timeline.message_accepted(accepted.clone());
        let schedule =
            (delivery == Delivery::Wakeup && member.request(&now, self.limits.operation_timeout_ms)).then_some(slot);
        Ok((accepted.owned_receipt(), schedule))
    }
}
