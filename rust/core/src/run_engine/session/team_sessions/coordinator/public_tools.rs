//! Publish the same disclosed tool descriptors used by the model request.
use super::super::JsonTeamSessions;
use super::{ManagedFault, MemberId, Schema};
use crate::run_engine::{
    Fault,
    wire::{WireFault, encode},
};
use crate::team::managed_catalog::Tool;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    tool: Tool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    budget_exempt: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    concurrent: bool,
    handler: &'static str,
    schema: &'a Schema,
}

impl<'a> Entry<'a> {
    fn new((tool, schema): (Tool, &'a Schema), attached: bool) -> Self {
        Self {
            tool,
            schema,
            budget_exempt: tool.budget_exempt(),
            handler: if attached && matches!(tool, Tool::Progress) {
                "progress"
            } else {
                "control"
            },
            concurrent: tool.concurrent() || matches!(tool, Tool::Wait),
        }
    }
}

impl JsonTeamSessions {
    pub fn control_catalog(
        &self,
        member: f64,
        public: Option<bool>,
        reporting: Option<bool>,
    ) -> Result<String, ManagedFault> {
        let member = MemberId::from_js(member)?;
        self.session(member)?;
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        use crate::team::managed_catalog::Access;
        let access = match (owner.tool_access(member), reporting.unwrap_or(false)) {
            (Access::Full, true) => Access::Reporting,
            (access, _) => access,
        };
        let attached = member == MemberId::LEAD && public.is_none() && reporting.is_none();
        let entries: Vec<Entry<'_>> = match public {
            Some(full) => owner
                .catalog
                .public(full)
                .filter(|(tool, _)| !tool.is_memory() || owner.memory_allowed(member))
                .map(|row| Entry::new(row, attached))
                .collect(),
            None => owner
                .catalog
                .visible(access)
                .filter(|(tool, _)| !tool.is_memory() || owner.memory_allowed(member))
                .map(|row| Entry::new(row, attached))
                .collect(),
        };
        Ok(encode(&entries)?)
    }
}

use super::super::{
    controls::{self, LocalResult},
    wait_tools::WaitEnd,
    waits,
    worker_setup::{barriers::Caller, continuations::Released},
};
use crate::run_engine::{EffectId, ToolOutcome, session::Stamp};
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
}

mod host;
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
        targets: Vec<MemberId>,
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

impl JsonTeamSessions {
    fn begin(&mut self, member: MemberId, start: Start<'_>) -> Result<ResultStep, ManagedFault> {
        let Start {
            tool,
            public,
            aborted,
            arguments,
            stamp,
        } = start;
        let arguments = arguments.map_or("{}", serde_json::value::RawValue::get);
        if aborted {
            self.record_aborted_control(tool, arguments, &stamp);
            let stopped = controls::failure("TOOL_ABORTED", "the call was cancelled".into());
            return Ok(ResultStep::complete(stopped));
        }
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let available = match public {
            Some(full) => owner.catalog.public(full).any(|(entry, _)| entry == tool),
            None => owner
                .catalog
                .visible(owner.tool_access(member))
                .any(|(entry, _)| entry == tool),
        };
        if owner.closing || !available {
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
        let session = self
            .0
            .sessions
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let started = controls::perform(
            &mut self.0,
            (member, &session),
            (effect, tool, arguments, public.is_some()),
            &stamp,
        );
        self.0.sessions.insert(member, session);
        match started? {
            LocalResult::Complete(result) => Ok(ResultStep::complete(result)),
            LocalResult::Park(wait) => self.advance_control(member, wait, stamp.monotonic_ms),
            LocalResult::Cancel(command) => Ok(ResultStep::Cancel { command }),
            LocalResult::Prepare(spawn) => {
                let effect = spawn.effect;
                self.0.register_worker_setup(Caller::Public(member, effect), spawn)?;
                self.advance_setup((member, effect), stamp)
            }
        }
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
        if let Some(outcome) = self.0.direct_setup_wakes.remove(&(member, effect)) {
            return match outcome {
                Released::Complete(result) => Ok(ResultStep::complete(result)),
                Released::Join(request) => self.advance_control(member, request, stamp.monotonic_ms),
            };
        }
        let caller = Caller::Public(member, effect);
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
        if outstanding.is_empty() || remaining_ms == Some(0.0) {
            let result = self
                .0
                .wait_result(owner, wait, (WaitEnd::timed(!outstanding.is_empty()), now))?;
            return Ok(ResultStep::complete(result));
        }
        if self
            .0
            .waits
            .can_reach(outstanding.iter().copied(), owner, &self.0.direct_controls)
        {
            let result = controls::failure("TOOL_FAILED", "wait_agents would create a coordination cycle".into());
            return Ok(ResultStep::complete(result));
        }
        let effect = wait.effect;
        self.0.direct_controls.insert(effect, (owner, wait));
        Ok(ResultStep::Waiting {
            effect,
            targets: outstanding,
            remaining_ms,
        })
    }
}
