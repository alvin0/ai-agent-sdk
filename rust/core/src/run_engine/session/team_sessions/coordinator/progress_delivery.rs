//! Turn owned scheduler actions into one batch of real timer and observer effects.
use super::super::{
    JsonTeamSessions,
    progress::{
        Effect, Facts, Fault, Frame, Progress, ScheduleId, Stop, Targets, Ticket,
        projection::{Activity, Event},
    },
    timeline::{Member, Timeline},
};
use super::{Coordinator, ManagedFault, MemberId, Stamp};
use crate::run_engine::{
    Fault as RunFault,
    wire::{WireFault, decode, encode},
};
use serde::Serialize;
use serde_json::Value;
mod reactor;
mod scheduling;
pub use reactor::{ProgressEffect, ProgressReceipt, TeamProgressState};

mod receipt;
use receipt::{Command, Receipt};

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Action<'a> {
    Arm {
        schedule: ScheduleId,
        ticket: Ticket,
        delay_ms: f64,
    },
    Disarm {
        schedule: ScheduleId,
        #[serde(skip_serializing_if = "Option::is_none")]
        event: Option<Event<'a, Member>>,
    },
    Deliver {
        ticket: Ticket,
        event: Event<'a, Member>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View<'a> {
    active: bool,
    reports_sent: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    targets: Option<Vec<&'a str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_at_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<Stop>,
}

pub(super) struct Driver {
    pub(super) state: Progress,
    pub(super) activity: Activity,
    output: Vec<(Stamp, Effect)>,
    observing: bool,
}

impl Driver {
    pub(super) fn new(state: Progress, observing: bool) -> Self {
        Self {
            state,
            activity: Activity::default(),
            output: Vec::new(),
            observing,
        }
    }

    pub(super) fn publish(&mut self, stamp: &Stamp, effect: Option<Effect>) {
        if let Some(effect) = effect {
            self.output.push((stamp.clone(), effect));
        }
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn lead_timeline(
        mut self,
        lead: Option<Member>,
    ) -> (String, Timeline) {
        self.timeline.restore_lead(lead);
        (self.identity.team_id, self.timeline)
    }

    pub(in crate::run_engine::session::team_sessions) fn take_timeline(
        &mut self,
    ) -> Result<Option<Box<serde_json::value::RawValue>>, ManagedFault> {
        let Some(events) = self
            .timeline
            .publish(&self.identity.team_id)
            .map_err(WireFault::Output)?
        else {
            return Ok(None);
        };
        Ok(Some(
            serde_json::value::RawValue::from_string(events).map_err(WireFault::Output)?,
        ))
    }

    pub(in crate::run_engine::session::team_sessions) fn final_progress(
        &self,
        stamp: &Stamp,
    ) -> Result<String, ManagedFault> {
        Ok(encode(&self.progress_view(stamp, 0.))?)
    }

    fn progress_view(&self, stamp: &Stamp, epoch: f64) -> View<'_> {
        self.progress_driver.state.view().map_or(
            View {
                active: false,
                reports_sent: 0,
                interval_ms: None,
                targets: None,
                started_at: None,
                next_at_ms: None,
                reason: None,
            },
            |view| View {
                active: view.reason.is_none(),
                reports_sent: view.frame.reports_sent,
                interval_ms: Some(view.frame.interval_ms),
                targets: Some(self.timeline.progress_targets(&view.frame.targets)),
                started_at: Some(view.started_at),
                next_at_ms: view.next_ms.map(|next| epoch + (next - stamp.monotonic_ms)),
                reason: view.reason,
            },
        )
    }

    fn publish_progress_protected(&mut self) -> Result<String, ManagedFault> {
        let output = std::mem::take(&mut self.progress_driver.output);
        let effects = self.progress_actions(&output);
        serde_json::to_string(&effects).map_err(|error| WireFault::Output(error).into())
    }

    fn progress_actions<'a>(&'a self, output: &'a [(Stamp, Effect)]) -> Vec<Action<'a>> {
        output
            .iter()
            .map(|(stamp, action)| {
                let event = |frame: &Frame, reason: Option<Stop>| {
                    self.timeline.progress_event(
                        (&self.identity.team_id, &self.lead_name),
                        (frame, reason),
                        (stamp, &self.progress_driver.activity),
                    )
                };
                match action {
                    Effect::Arm {
                        schedule,
                        ticket,
                        delay_ms,
                    } => Action::Arm {
                        schedule: *schedule,
                        ticket: *ticket,
                        delay_ms: *delay_ms,
                    },
                    Effect::Stop { reason, frame } => Action::Disarm {
                        schedule: frame.schedule,
                        event: self.progress_driver.observing.then(|| event(frame, Some(*reason))),
                    },
                    Effect::Deliver { ticket, frame } => Action::Deliver {
                        ticket: *ticket,
                        event: event(frame, None),
                    },
                }
            })
            .collect()
    }

    fn resume_progress(&mut self, receipt: Receipt) -> Result<String, ManagedFault> {
        let (command, stamp) = receipt.checked()?;
        let receipt = match command {
            Command::Parse(value) => return self.parse_public_progress(&value, &stamp),
            Command::Configure(value) => return self.configure_public_progress(&value, &stamp),
            Command::StopObserved => return Ok("[]".into()),
            Command::Timer(ticket) => ProgressReceipt::Timer(ticket),
            Command::Delivered(ticket, delivered) => ProgressReceipt::Delivered(ticket, delivered),
            Command::Stop(reason) => ProgressReceipt::Stop(reason.into()),
        };
        self.process_progress(receipt, &stamp)?;
        Ok(crate::js_json_utf16::decode_with(
            self.publish_progress_protected()?,
            true,
        ))
    }

    pub(in crate::run_engine::session::team_sessions) fn process_progress(
        &mut self,
        receipt: ProgressReceipt,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let effect = match receipt {
            ProgressReceipt::Timer(ticket) => {
                let targets = self.progress_driver.state.targets().unwrap_or(&Targets::Everyone);
                let facts = self.progress_facts(stamp, targets);
                let effect = self.progress_driver.state.tick(ticket, facts).map_err(progress_fault)?;
                match effect {
                    Some(Effect::Deliver { ticket, .. }) if !self.progress_driver.observing => {
                        self.progress_driver.activity.delivered();
                        self.progress_driver
                            .state
                            .acknowledged(ticket, (true, facts.now))
                            .map_err(progress_fault)?
                    }
                    other => other,
                }
            }
            ProgressReceipt::Delivered(ticket, delivered) => {
                let current = self.progress_driver.state.delivering(ticket);
                let effect = self
                    .progress_driver
                    .state
                    .acknowledged(ticket, (delivered, stamp.monotonic_ms))
                    .map_err(progress_fault)?;
                if current && delivered {
                    self.progress_driver.activity.delivered();
                }
                effect
            }
            ProgressReceipt::Stop(reason) => self.progress_driver.state.stop(reason),
        };
        self.progress_driver.publish(stamp, effect);
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions) fn take_progress(
        &mut self,
    ) -> Result<Option<Box<serde_json::value::RawValue>>, ManagedFault> {
        if self.progress_driver.output.is_empty() {
            return Ok(None);
        }
        let encoded = self.publish_progress_protected()?;
        Ok(Some(
            serde_json::value::RawValue::from_string(encoded).map_err(WireFault::Output)?,
        ))
    }

    pub(in crate::run_engine::session::team_sessions) fn progress_started(&mut self, id: MemberId, stamp: &Stamp) {
        if id == MemberId::LEAD
            && self.progress_driver.state.enabled()
            && !self.progress_driver.state.invocation_active()
        {
            let effect = self.progress_driver.state.begin();
            self.progress_driver.publish(stamp, effect);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn progress_settled(
        &mut self,
        id: MemberId,
        stamp: &Stamp,
        aborted: bool,
    ) {
        if id == MemberId::LEAD && !self.lead_join.active() {
            self.finish_progress(stamp, if aborted { Stop::Aborted } else { Stop::RunEnded });
        } else if id != MemberId::LEAD {
            self.progress_activity(id, stamp);
            if let Some(targets @ Targets::Selected(_)) = self.progress_driver.state.targets()
                && !self.progress_facts(stamp, targets).busy
            {
                let effect = self.progress_driver.state.stop(Stop::Settled);
                self.progress_driver.publish(stamp, effect);
            }
        }
    }

    pub(super) fn finish_progress(&mut self, stamp: &Stamp, reason: Stop) {
        if !self.progress_driver.state.invocation_active() {
            return;
        }
        let current = self.progress_driver.state.targets().unwrap_or(&Targets::Everyone);
        let busy = self.progress_facts(stamp, current).busy;
        let effect = self.progress_driver.state.finish((reason, busy));
        self.progress_driver.publish(stamp, effect);
    }

    pub(in crate::run_engine::session::team_sessions) fn record_progress_tools(
        &mut self,
        id: MemberId,
        effects: &[crate::run_engine::Effect],
        stamp: &Stamp,
    ) {
        if !self.progress_driver.state.enabled() {
            return;
        }
        for effect in effects {
            if let crate::run_engine::Effect::ExecuteTool { call, .. } = effect {
                self.record_progress_tool(id, call, stamp);
            }
        }
    }

    fn record_progress_tool(&mut self, id: MemberId, call: &crate::run_engine::ToolCall, stamp: &Stamp) {
        if id != MemberId::LEAD {
            let parsed = decode::<Value>(&call.raw_arguments).ok();
            self.progress_driver
                .activity
                .record(id, &call.tool_name, parsed.as_ref());
        }
        self.progress_activity(id, stamp);
    }

    pub(in crate::run_engine::session::team_sessions) fn progress_activity(&mut self, id: MemberId, stamp: &Stamp) {
        self.progress_driver.state.activity(id, stamp.monotonic_ms);
    }
}

impl JsonTeamSessions {
    pub fn progress_observer(&mut self, installed: bool) -> Result<(), ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(RunFault::InvalidConfig))?;
        owner.progress_driver.observing = installed;
        owner.timeline.listen(installed);
        Ok(())
    }

    pub fn progress_action(&mut self, input: &str) -> Result<String, ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(RunFault::InvalidConfig))?;
        owner.resume_progress(decode(input)?)
    }

    pub fn progress_view(&self, input: &str) -> Result<String, ManagedFault> {
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(RunFault::InvalidConfig))?;
        let (stamp, epoch): (Stamp, f64) = decode(input)?;
        Ok(encode(&owner.progress_view(&stamp, epoch))?)
    }
}

fn fault_message(fault: Fault) -> String {
    match fault {
        Fault::InvalidLimits => "invalid progress timer limit".into(),
        Fault::Disabled => "progress updates disabled".into(),
        Fault::OutsideInvocation => "progress updates require a live lead invocation".into(),
        Fault::Publishing => "progress schedule is delivering; retry after delivery".into(),
        Fault::Blocked(Stop::Host) => "progress updates were stopped by the host for this run".into(),
        Fault::Blocked(reason) => format!("progress updates were stopped ({}) for this run", reason.label()),
        Fault::Exhausted => "progress schedule identity limit reached".into(),
    }
}

fn progress_fault(fault: Fault) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_PROGRESS_STATE",
        message: fault_message(fault),
    }
}

#[cfg(test)]
mod receipt_tests {
    use super::{Command, Receipt, decode};

    #[test]
    fn decodes_fractional_timestamps_for_all_progress_receipts() -> Result<(), Box<dyn std::error::Error>> {
        for packet in [
            r#"{"kind":"timer","ticket":1,"stamp":{"at":"now","monotonicMs":1.25}}"#,
            r#"{"kind":"delivered","ticket":1,"delivered":false,"stamp":{"at":"now","monotonicMs":1.25}}"#,
            r#"{"kind":"stop","reason":"host","stamp":{"at":"now","monotonicMs":1.25}}"#,
        ] {
            let receipt: Receipt = decode(packet)?;
            let (_, stamp) = receipt.checked()?;
            assert!((stamp.monotonic_ms - 1.25).abs() < f64::EPSILON);
        }
        let invalid: Receipt =
            decode(r#"{"kind":"stop","reason":"host","ticket":1,"stamp":{"at":"now","monotonicMs":1.25}}"#)?;
        assert!(invalid.checked().is_err());
        let timer: Receipt = decode(r#"{"kind":"timer","ticket":1,"stamp":{"at":"now","monotonicMs":1.25}}"#)?;
        assert!(matches!(timer.checked()?.0, Command::Timer(_)));
        Ok(())
    }
}
