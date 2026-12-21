use super::effects::Effects;
use crate::{
    execution::{TurnAction, TurnFeedback},
    io::{Host, bridge::policy_fault},
};
use serde_json::{Value, json};
use std::cell::Cell;

#[derive(Default)]
pub(super) struct LifecycleEffects {
    can_continue: Cell<bool>,
}

impl LifecycleEffects {
    pub async fn feedback<H: Host>(&self, action: TurnAction, host: &Effects<'_, H>) -> Result<TurnFeedback, Value> {
        use TurnAction as Action;
        match action {
            Action::RequestWorkRound => request(host).await,
            Action::DispatchTools => gate(host, "dispatchTools").await,
            Action::OpenFinalizeWindow => gate(host, "openFinalizeWindow").await,
            Action::BeforeCompletion => continuation(host.get("beforeCompletion").await?),
            Action::EnsureTerminalAnswer => {
                host.get("ensureTerminalAnswer").await?;
                Ok(TurnFeedback::Continue)
            }
            Action::AfterTurn => self.after_turn(host).await,
            Action::RecheckTerminalAnswer => {
                if !self.can_continue.get() && host.flag("needsRecheck").await? {
                    host.get("recheckTerminalAnswer").await?;
                }
                Ok(TurnFeedback::Stop)
            }
            Action::Finish | Action::Yield => Err(policy_fault("Error", "Unexpected terminal turn action")),
        }
    }

    async fn after_turn<H: Host>(&self, host: &Effects<'_, H>) -> Result<TurnFeedback, Value> {
        host.get("captureCandidate").await?;
        let can_continue = host.flag("canContinueWork").await?;
        self.can_continue.set(can_continue);
        let action = continuation(host.call("afterTurn", json!(can_continue)).await?)?;
        if action == TurnFeedback::Continue {
            host.get("resume").await?;
        }
        Ok(action)
    }
}

async fn request<H: Host>(host: &Effects<'_, H>) -> Result<TurnFeedback, Value> {
    if !host.flag("canStartWorkRound").await? || !host.flag("prepareWorkRound").await? {
        return Ok(TurnFeedback::Stop);
    }
    match host.get("requestWorkRound").await?.as_str() {
        Some("retry") => Ok(TurnFeedback::Continue),
        Some("dispatch") => Ok(TurnFeedback::Dispatch),
        Some("stop") => {
            host.get("setRoundStop").await?;
            Ok(TurnFeedback::Stop)
        }
        _ => Err(policy_fault("Error", "Invalid model round disposition")),
    }
}

async fn gate<H: Host>(host: &Effects<'_, H>, name: &str) -> Result<TurnFeedback, Value> {
    Ok(if host.flag(name).await? {
        TurnFeedback::Continue
    } else {
        TurnFeedback::Stop
    })
}

fn continuation(choice: Value) -> Result<TurnFeedback, Value> {
    match choice.as_str() {
        Some("continue") => Ok(TurnFeedback::Continue),
        Some("end") => Ok(TurnFeedback::Stop),
        Some("yield") => Ok(TurnFeedback::Yield),
        _ => Err(policy_fault("Error", "Invalid turn continuation disposition")),
    }
}
