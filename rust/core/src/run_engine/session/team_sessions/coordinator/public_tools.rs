//! Run the control tools that the host calls, one step at a time.
use super::super::{
    JsonTeamSessions,
    controls::{self, LocalResult},
    wait_tools::WaitEnd,
    waits,
    worker_setup::{barriers::Caller, continuations::Released},
};
use super::{ManagedFault, MemberId};
use crate::run_engine::{EffectId, Fault, ToolOutcome, session::Stamp, wire::WireFault};
use crate::team::managed_catalog::Tool;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Start<'a> {
    tool: Tool,
    public: Option<bool>,
    #[serde(default)]
    aborted: bool,
    #[serde(borrow)]
    arguments: Option<&'a serde_json::value::RawValue>,
    stamp: Stamp,
    #[serde(skip)]
    checked: Option<Box<controls::Checked>>,
}

mod catalog;
mod held;
mod host;
pub(in crate::run_engine::session::team_sessions) use held::HeldCall;
use host::{Callback, Ticket};

enum WaitWake {
    Progress,
    Cancelled,
    Failed,
    Interrupted,
    TimedOut,
}

enum ResultStep {
    Cancel {
        command: super::closing::Cancel,
    },
    Complete {
        result: Box<ToolOutcome>,
        preserve: bool,
    },
    Preparing {
        effect: EffectId,
        targets: Vec<MemberId>,
    },
    Waiting {
        effect: EffectId,
        targets: Vec<serde_json::Value>,
        remaining_ms: Option<f64>,
    },
}
impl ResultStep {
    fn complete(result: impl Into<Box<ToolOutcome>>) -> Self {
        Self::Complete {
            result: result.into(),
            preserve: false,
        }
    }
}

/// This call is a method of the host, which has no arguments of a tool.
fn name_no_arguments(result: &mut ToolOutcome) {
    if let Some(error) = &mut result.error
        && let Some(message) = error.message.strip_prefix("invalid arguments: ")
    {
        error.message = message.into();
    }
}

impl super::Coordinator {
    fn controls(&self, member: MemberId, tool: Tool, public: Option<bool>) -> bool {
        if let Some(full) = public {
            return self.catalog.public(full).any(|(entry, _)| entry == tool);
        }
        // The host sends in a collaborating team without a tool of the model.
        let mut visible = self.catalog.visible(self.tool_access(member));
        visible.any(|(entry, _)| entry == tool) || (tool == Tool::Message && self.collaborating())
    }
}

impl JsonTeamSessions {
    fn begin(&mut self, member: MemberId, start: Start<'_>) -> Result<ResultStep, ManagedFault> {
        let Start {
            tool,
            public,
            aborted,
            arguments,
            stamp,
            mut checked,
        } = start;
        let arguments = arguments.map_or("{}", serde_json::value::RawValue::get);
        if aborted {
            self.record_aborted_control(tool, arguments, &stamp);
            let stopped = controls::failure("TOOL_ABORTED", "the call was cancelled".into());
            return Ok(ResultStep::complete(stopped));
        }
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if owner.closing || !owner.controls(member, tool, public) {
            return Err(ManagedFault::Argument {
                code: "TEAM_CONTROL_UNAVAILABLE",
                message: format!("team control '{}' is unavailable", tool.name()),
            });
        }
        let effect = EffectId(self.0.next_control);
        self.0.next_control = self
            .0
            .next_control
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        if let Some(targets) = self
            .0
            .hold_call((member, effect), (tool, arguments, public), &mut checked)
        {
            return Ok(ResultStep::Preparing { effect, targets });
        }
        self.run_control((member, effect), (tool, arguments, public, checked), stamp)
    }

    fn run_control(
        &mut self,
        (member, effect): (MemberId, EffectId),
        (tool, arguments, public, checked): (Tool, &str, Option<bool>, Option<Box<controls::Checked>>),
        stamp: Stamp,
    ) -> Result<ResultStep, ManagedFault> {
        let mut session = self
            .0
            .sessions
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let started = match checked {
            Some(request) => request.execute(&mut self.0, (member, effect, tool, &session), &stamp),
            None => controls::perform(
                &mut self.0,
                (Caller::Public(member, effect), &session),
                (tool, arguments, public.is_some()),
                &stamp,
            ),
        };
        let told = self.0.tell_caller(&mut session, &stamp);
        self.0.sessions.insert(member, session);
        told?;
        match started? {
            LocalResult::Complete(mut result) => {
                if public.is_some() || tool == Tool::Message {
                    name_no_arguments(&mut result);
                }
                Ok(ResultStep::complete(result))
            }
            LocalResult::Park(wait) => self.advance_control(member, wait, stamp.monotonic_ms),
            LocalResult::Cancel(command) => Ok(ResultStep::Cancel { command }),
            LocalResult::Sending => self.advance_setup((member, effect), stamp),
            LocalResult::Prepare(spawn) => {
                let effect = spawn.effect;
                self.0.register_worker_setup(Caller::Public(member, effect), spawn)?;
                self.advance_setup((member, effect), stamp)
            }
        }
    }

    fn sends_for(&self, caller: Caller) -> bool {
        self.0.managed.as_ref().is_some_and(|owner| owner.sends_for(caller))
    }

    fn record_aborted_control(&mut self, tool: Tool, arguments: &str, stamp: &Stamp) {
        if tool == Tool::SpawnBatch
            && let Ok(raw) = controls::read_arguments(arguments)
        {
            let names = super::super::batch_refusals::attempted(&self.0, &raw);
            self.0
                .reject_batch(names, super::super::timeline::SpawnRejection::Aborted, stamp);
        }
    }

    fn settle(&mut self, member: MemberId, callback: Callback) -> Result<ResultStep, ManagedFault> {
        let wake = callback.wake();
        let stamp = callback.stamp;
        let effect = match callback.ticket {
            Ticket::Prepare(effect) => return self.resume_setup((member, effect), (stamp, wake)),
            Ticket::Cancel(cancellation) => {
                let (_, result) = self.0.settle_model_close(member, cancellation, &stamp)?;
                return Ok(ResultStep::complete(result));
            }
            Ticket::Wait(effect) => effect,
        };
        let Some((caller, _)) = self.0.direct_controls.get(&effect) else {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        };
        if *caller != member {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        let (_, wait) = self
            .0
            .direct_controls
            .remove(&effect)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        match wake {
            WaitWake::Progress => self.advance_control(member, wait, stamp.monotonic_ms),
            WaitWake::Cancelled if wait.batch.is_some() => self.cancel_batch_wait(member, wait, &stamp),
            WaitWake::Cancelled | WaitWake::Failed => {
                self.0.release_wait_reports(member, wait.receipts);
                self.0.flush_lead_notices(Some(&stamp))?;
                let rejected = if matches!(wake, WaitWake::Failed) {
                    controls::failure("TOOL_FAILED", "managed wait failed".into())
                } else {
                    controls::failure("TOOL_ABORTED", "managed tool cancelled".into())
                };
                Ok(ResultStep::complete(rejected))
            }
            WaitWake::Interrupted | WaitWake::TimedOut => {
                let end = if matches!(wake, WaitWake::Interrupted) {
                    WaitEnd::Interrupted
                } else {
                    WaitEnd::TimedOut
                };
                let result = self.0.wait_result(member, wait, (end, stamp.monotonic_ms))?;
                Ok(ResultStep::complete(result))
            }
        }
    }

    fn advance_setup(
        &mut self,
        (member, effect): (MemberId, EffectId),
        stamp: Stamp,
    ) -> Result<ResultStep, ManagedFault> {
        if let Some(held) = self.0.held_calls.remove(&effect) {
            let mut checked = held.checked;
            let call = (held.tool, held.arguments.as_str(), held.public);
            // Another call that was held can have started a worker meanwhile.
            if let Some(targets) = self.0.hold_call((member, effect), call, &mut checked) {
                return Ok(ResultStep::Preparing { effect, targets });
            }
            return self.run_control(
                (member, effect),
                (held.tool, &held.arguments, held.public, checked),
                stamp,
            );
        }
        if let Some(outcome) = self.0.direct_setup_wakes.remove(&(member, effect)) {
            return match outcome {
                Released::Complete(result) => Ok(ResultStep::complete(result)),
                Released::Join(request) => self.advance_control(member, request, stamp.monotonic_ms),
            };
        }
        let caller = Caller::Public(member, effect);
        if self.sends_for(caller) {
            // Without a setup to wait for, the host waits for its own sender.
            let targets = Vec::new();
            return Ok(ResultStep::Preparing { effect, targets });
        }
        let targets = self
            .0
            .preparing
            .waiting(caller)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(ResultStep::Preparing { effect, targets })
    }

    fn resume_setup(
        &mut self,
        caller: (MemberId, EffectId),
        (stamp, wake): (Stamp, WaitWake),
    ) -> Result<ResultStep, ManagedFault> {
        match wake {
            WaitWake::Cancelled | WaitWake::Failed => self.cancel_setup(caller, stamp),
            WaitWake::Progress | WaitWake::Interrupted | WaitWake::TimedOut => self.advance_setup(caller, stamp),
        }
    }

    fn cancel_setup(
        &mut self,
        (member, effect): (MemberId, EffectId),
        stamp: Stamp,
    ) -> Result<ResultStep, ManagedFault> {
        if let Some(released) = self.0.direct_setup_wakes.remove(&(member, effect)) {
            let result = match released {
                Released::Complete(result) => *result,
                Released::Join(wait) => return self.cancel_batch_wait(member, wait, &stamp),
            };
            return Ok(ResultStep::Complete {
                result: result.into(),
                preserve: true,
            });
        }
        let caller = Caller::Public(member, effect);
        if self.0.held_calls.remove(&effect).is_some() || self.sends_for(caller) {
            let stopped = controls::failure("TOOL_ABORTED", "managed tool cancelled".into());
            return Ok(ResultStep::complete(stopped));
        }
        let (pending, plan) = self
            .0
            .preparing
            .cancel(caller)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let receipts = self.0.preparing.captures().release(caller);
        let result = plan.cancel(&mut self.0, member, (receipts, &stamp, pending))?;
        Ok(ResultStep::Complete {
            preserve: result.error.is_none(),
            result: result.into(),
        })
    }

    fn cancel_batch_wait(
        &mut self,
        caller: MemberId,
        wait: waits::Request,
        stamp: &Stamp,
    ) -> Result<ResultStep, ManagedFault> {
        let batch = wait.batch.ok_or(WireFault::Run(Fault::CompletionKind))?;
        let receipts = wait.receipts.ok_or(WireFault::Run(Fault::CompletionKind))?;
        let result = self.0.cancel_batch(caller, *batch, (receipts, stamp))?;
        self.0.flush_lead_notices(Some(stamp))?;
        Ok(ResultStep::Complete {
            result: result.into(),
            preserve: true,
        })
    }

    fn advance_control(&mut self, owner: MemberId, wait: waits::Request, now: f64) -> Result<ResultStep, ManagedFault> {
        let managed = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let outstanding = if let Some(receipts) = &wait.receipts {
            receipts.outstanding().collect::<Vec<_>>()
        } else {
            wait.targets
                .iter()
                .copied()
                .filter(|&target| managed.pending(target))
                .collect()
        };
        let remaining_ms = wait.expires_at.map(|until| (until - now).max(0.0));
        let peers = managed.active_peers(wait.compatibility.as_ref());
        let ready = outstanding.is_empty() && peers.is_empty();
        if ready || remaining_ms == Some(0.0) {
            let result = self.0.wait_result(owner, wait, (WaitEnd::timed(!ready), now))?;
            return Ok(ResultStep::complete(result));
        }
        if self.0.waits.can_reach(
            outstanding.iter().copied(),
            owner,
            (&self.0.direct_controls, Some(managed)),
        ) {
            let result = controls::failure("TOOL_FAILED", crate::team::coordination::CYCLE.into());
            return Ok(ResultStep::complete(result));
        }
        let effect = wait.effect;
        self.0.direct_controls.insert(effect, (owner, wait));
        Ok(ResultStep::Waiting {
            effect,
            targets: outstanding
                .into_iter()
                .map(|id| serde_json::Value::from(id.0))
                .chain(peers.into_iter().map(serde_json::Value::String))
                .collect(),
            remaining_ms,
        })
    }
}
