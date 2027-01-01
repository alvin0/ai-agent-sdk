//! Tool effects use the same session handles as public turns.
use super::{Error, Shared, resident};
use crate::{PreparedTool, Tool, ToolContext, ToolMode, ToolSchema};
use serde_json::Value;
use std::sync::{Arc, Weak};
use tokio::{sync::watch, time::Instant};

impl super::AgentTeam {
    /// Return the exact team prompt. Unattached addresses get full routing guidance with no extra instructions.
    pub fn instructions_for(&self, name: &str) -> Result<String, Error> {
        self.0.shared.state().core.instructions_for(name)
    }

    /// Make tools for a named sender, even before attachment. Pass None for full access.
    /// The tools hold a weak team reference and resolve the sender on each invocation.
    pub fn tools_for(
        &self,
        name: &str,
        access: impl Into<Option<resident::WorkerTeamTools>>,
    ) -> Result<Vec<Arc<dyn Tool>>, Error> {
        let shared = &self.0.shared;
        let controls = shared.state().core.tools_for(name, access.into())?;
        let sender = Sender::Name(Arc::from(name));
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for control in controls {
            tools.push(Arc::new(LocalTool {
                team: Arc::downgrade(shared),
                sender: sender.clone(),
                control,
            }));
        }
        Ok(tools)
    }
}

#[derive(Clone)]
pub(super) enum Sender {
    Slot(u32),
    Name(Arc<str>),
}

pub(super) struct LocalTool {
    pub(super) team: Weak<Shared>,
    pub(super) sender: Sender,
    pub(super) control: resident::Control,
}

impl Tool for LocalTool {
    fn schema(&self) -> ToolSchema {
        self.control.schema()
    }

    fn prepare(&self, args: Value, _context: ToolContext) -> Result<PreparedTool, Error> {
        let team = self
            .team
            .upgrade()
            .ok_or(Error::Team(super::super::TeamError::Dropped))?;
        let slot = self.sender.clone();
        let control = self.control.clone();
        let mode = if control.concurrent() {
            ToolMode::Parallel
        } else {
            ToolMode::Exclusive
        };
        Ok(PreparedTool::new(mode, async move {
            team.perform(slot, control, args).await
        }))
    }
}

impl Shared {
    async fn perform(self: Arc<Self>, slot: Sender, control: resident::Control, args: Value) -> Result<Value, Error> {
        let changed = self.changed.subscribe();
        let action = {
            let mut state = self.state();
            let sender = match slot {
                Sender::Slot(id) => id,
                Sender::Name(name) => state.core.sender(&name)?,
            };
            control.call(&mut state.core, sender, (args, self.now()))?
        };
        self.publish();
        self.changed.send_replace(());
        match action {
            resident::ControlResult::Ready(value) => Ok(value),
            resident::ControlResult::Linked(start) => {
                let result = self.send(start, crate::Cancel::new()).await?;
                serde_json::to_value(result).map_err(|error| Error::host(error.to_string()))
            }
            resident::ControlResult::Local(input) => {
                let result = self.inject(input, crate::Cancel::new()).await?;
                serde_json::to_value(result).map_err(|error| Error::host(error.to_string()))
            }
            resident::ControlResult::Wait(wait) => self.wait(wait, changed).await,
        }
    }

    async fn wait(&self, wait: resident::Join, mut changed: watch::Receiver<()>) -> Result<Value, Error> {
        let end = wait.deadline().map(|duration| self.epoch + duration);
        loop {
            if let Some(value) = wait.poll(&mut self.state().core, self.now())? {
                return Ok(value);
            }
            match end {
                Some(time) if Instant::now() < time => {
                    let _ = tokio::time::timeout_at(time, changed.changed()).await;
                }
                None => {
                    let _ = changed.changed().await;
                }
                Some(_) => tokio::task::yield_now().await,
            }
        }
    }
}
