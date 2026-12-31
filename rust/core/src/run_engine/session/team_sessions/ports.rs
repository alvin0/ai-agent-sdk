//! Keep a session's public views on its team-owned Rust state.
use super::{JsonTeamSessions, MemberId};
use crate::run_engine::{Fault, image_text, wire::WireFault};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct SharedTeam(Arc<Mutex<JsonTeamSessions>>);

impl SharedTeam {
    pub fn inspect<T, E>(&self, read: impl FnOnce(&JsonTeamSessions) -> Result<T, E>) -> Result<T, E>
    where
        E: From<WireFault>,
    {
        image_text::idle()?;
        let team = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        read(&team)
    }

    pub fn update<T, E>(&self, write: impl FnOnce(&mut JsonTeamSessions) -> Result<T, E>) -> Result<T, E>
    where
        E: From<WireFault>,
    {
        image_text::idle()?;
        let mut team = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        write(&mut team)
    }

    /// Check an external port or a delayed redirect without allocating a
    /// session wrapper. Normal commands validate membership during decode.
    pub fn has_member(&self, id: f64) -> Result<bool, WireFault> {
        let id = MemberId::from_js(id)?;
        self.inspect(|team| Ok(team.0.sessions.contains_key(&id)))
    }

    pub fn member(&self, id: f64) -> Result<MemberSession, WireFault> {
        let id = MemberId::from_js(id)?;
        self.inspect(|team| {
            if !team.0.retired.contains_key(&id) {
                team.session(id)?;
            }
            Ok(MemberSession { team: self.clone(), id })
        })
    }
}

pub struct MemberSession {
    team: SharedTeam,
    id: MemberId,
}

impl MemberSession {
    /// Advance the member's skill callbacks, with no activations before discovery.
    pub fn skill_lifecycle(&self, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.skill_lifecycle(input))
    }

    pub fn end_lifecycle(&self, input: &str) -> Result<String, WireFault> {
        self.team.update(|team| {
            let Some(mut host) = team.0.retired.remove(&self.id) else {
                return team.session_mut(self.id)?.end_lifecycle(input);
            };
            let result = host.end(input, &mut 0, false)?;
            if host.is_ending() {
                team.0.retired.insert(self.id, host);
            }
            Ok(result)
        })
    }

    pub fn finish_lifecycle(&self, input: &str) -> Result<String, WireFault> {
        self.team.update(|team| team.0.finish_lifecycle(self.id, input))
    }

    pub fn start_program_child(&self, id: u32, input: &str, stamp: Option<&str>) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.start_program_child(id, input, stamp))
    }

    pub fn resume_program_child(&self, id: u32, input: &str, stamp: Option<&str>) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.resume_program_child(id, input, stamp))
    }

    pub fn observe_program_child(&self, id: u32, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.observe_program_child(id, input))
    }

    pub fn load_program_result(&self, id: u32, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.load_program_result(id, input))
    }

    pub fn release_program_result(&self, id: u32, input: &str) -> Result<bool, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.release_program_result(id, input))
    }

    pub fn reach_history(&self, event: &str) -> Result<(), WireFault> {
        self.team.update(|team| team.session_mut(self.id)?.reach_history(event))
    }

    pub fn history_view(&self, input: &str) -> Result<String, WireFault> {
        self.team.inspect(|team| team.session(self.id)?.history_view(input))
    }

    pub fn history_append(&self, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.history_append(input))
    }

    pub fn history_generation(&self) -> Result<u32, WireFault> {
        self.team
            .inspect(|team| Ok(team.session(self.id)?.history_generation()))
    }

    pub fn snapshot(&self) -> Result<String, WireFault> {
        self.team.inspect(|team| team.session(self.id)?.snapshot())
    }

    pub fn closed_checkpoint(&self) -> Result<String, WireFault> {
        self.team.inspect(|team| team.session(self.id)?.detached_checkpoint())
    }

    pub fn checkpoint(&self) -> Result<String, WireFault> {
        self.team.inspect(|team| team.session(self.id)?.checkpoint())
    }

    pub fn inject(&self, input: &str) -> Result<u32, WireFault> {
        self.team.update(|team| team.session_mut(self.id)?.inject(input))
    }

    pub fn has_unanswered_input(&self) -> Result<bool, WireFault> {
        self.team
            .inspect(|team| Ok(team.session(self.id)?.has_unanswered_input()))
    }

    pub fn memory_snapshot(&self) -> Result<String, WireFault> {
        self.team.inspect(|team| team.session(self.id)?.memory_snapshot())
    }

    pub fn memory_remember(&self, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.memory_remember(input))
    }

    pub fn memory_forget(&self, id: &str) -> Result<bool, WireFault> {
        self.team.update(|team| team.session_mut(self.id)?.memory_forget(id))
    }

    pub fn memory_render(&self, max_chars: f64) -> Result<String, WireFault> {
        self.team
            .inspect(|team| team.session(self.id)?.memory_render(max_chars))
    }

    pub fn memory_capture(&self, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.memory_capture(input))
    }

    pub fn memory_rewrite(&self, input: &str) -> Result<(), WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.memory_rewrite(input))
    }

    pub fn can_compact(&self) -> Result<bool, WireFault> {
        self.team.inspect(|team| Ok(team.session(self.id)?.can_compact()))
    }

    pub fn select_compaction(&self, input: &str) -> Result<String, WireFault> {
        self.team
            .update(|team| team.session_mut(self.id)?.select_host_compaction(input))
    }

    pub fn commit_compaction(&self, input: &str) -> Result<String, WireFault> {
        self.team.update(|team| {
            let (session, owner) = team.summary_scope(self.id)?;
            session.commit_member_compaction(input, Some(owner))
        })
    }
}

/// The same admission point counts a member's model call on both carriers.
pub(in crate::run_engine::session) struct SummaryOwner<'a> {
    id: MemberId,
    managed: Option<&'a mut super::coordinator::Coordinator>,
    detached: Option<&'a mut (String, super::timeline::Timeline)>,
}

impl SummaryOwner<'_> {
    pub(in crate::run_engine::session) fn requested(self, stamp: &super::super::Stamp) {
        if let Some(owner) = self.managed {
            owner.requested_model(self.id, stamp);
        } else if let Some((_, timeline)) = self.detached {
            timeline.report_lead(None, (true, None), stamp);
        }
    }
}

impl JsonTeamSessions {
    pub(super) fn summary_scope(
        &mut self,
        id: MemberId,
    ) -> Result<(&mut super::JsonSession, SummaryOwner<'_>), WireFault> {
        let session = self
            .0
            .sessions
            .get_mut(&id)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let owner = SummaryOwner {
            id,
            managed: self.0.managed.as_mut(),
            detached: self.0.detached_lead.as_mut(),
        };
        Ok((session, owner))
    }
}

use super::{ManagedFault, controls::Checked};
use crate::team::managed_catalog::Tool;

/// A checked model control. Dropping it abandons the request without side effects.
/// It does not keep a closed team alive.
pub struct ControlTicket {
    team: std::sync::Weak<Mutex<JsonTeamSessions>>,
    member: MemberId,
    tool: Tool,
    request: Option<Box<Checked>>,
}

impl SharedTeam {
    /// Parse before calling policies. Each replacement gets a separate, unused ticket.
    pub fn prepare_control(&self, member: f64, input: &str) -> Result<ControlTicket, ManagedFault> {
        let member = MemberId::from_js(member)?;
        let (tool, raw) = crate::run_engine::wire::decode(input)?;
        self.inspect(|team| {
            team.session(member)?;
            let checked = Checked::parse(&team.0, member, tool, raw).map_err(|message| ManagedFault::Argument {
                code: "INVALID_ARGUMENTS",
                message,
            })?;
            Ok(ControlTicket {
                team: Arc::downgrade(&self.0),
                member,
                tool,
                request: Some(Box::new(checked)),
            })
        })
    }
}

impl ControlTicket {
    /// The checked arguments with all defaults applied, before execution.
    pub fn arguments(&self) -> Result<String, WireFault> {
        let request = self.request.as_ref().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        crate::run_engine::wire::encode(&request.view)
    }

    /// Consume this ticket exactly once and return the first control effects.
    pub fn start(&mut self, input: &str) -> Result<String, ManagedFault> {
        let team = SharedTeam(self.team.upgrade().ok_or(WireFault::Run(Fault::Finished))?);
        let request = self.request.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        team.update(|team| team.start_checked(self.member, (self.tool, request), input))
    }
}
