//! Tool effects use the same session handles as public turns.
use super::{Error, Shared, resident};
use crate::{PreparedTool, Tool, ToolContext, ToolMode, ToolSchema};
use serde_json::Value;
use std::sync::{Arc, Weak};
use tokio::{sync::watch, time::Instant};

pub(super) struct LocalTool {
    pub(super) team: Weak<Shared>,
    pub(super) sender: u32,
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
        let slot = self.sender;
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
    async fn perform(self: Arc<Self>, slot: u32, control: resident::Control, args: Value) -> Result<Value, Error> {
        let changed = self.changed.subscribe();
        let action = control.call(&mut self.state().core, slot, (args, self.now()))?;
        self.publish();
        self.changed.send_replace(());
        match action {
            resident::ControlResult::Ready(value) => Ok(value),
            resident::ControlResult::Linked(start) => {
                let result = self.send(start, crate::Cancel::new()).await?;
                serde_json::to_value(result).map_err(|error| Error::host(error.to_string()))
            }
            resident::ControlResult::Wake(target, value) => {
                self.wake(target);
                Ok(value)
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
