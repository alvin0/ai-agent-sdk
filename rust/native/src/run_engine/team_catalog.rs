//! Typed managed tool catalog and host-effect receipts.
use super::RunEventsHandle;
use super::{Result, TeamSessionEngine, binding_error};
use napi_derive::napi;

#[napi]
impl TeamSessionEngine {
    #[napi]
    pub fn acquire_drive(&self, member: f64) -> Result<bool> {
        self.0
            .update(|team| team.acquire_drive(member, None))
            .map_err(binding_error)
    }

    #[napi]
    pub fn acquire_stream_drive(&self, member: f64, events: &RunEventsHandle) -> Result<bool> {
        self.0
            .update(|team| team.acquire_drive(member, Some(&events.0)))
            .map_err(binding_error)
    }

    #[napi]
    pub fn release_drive(&self, member: f64) -> Result<()> {
        self.0.update(|team| team.release_drive(member)).map_err(binding_error)
    }

    #[napi]
    pub fn drive_busy(&self, member: Option<f64>) -> Result<bool> {
        self.0.inspect(|team| team.drive_busy(member)).map_err(binding_error)
    }

    #[napi]
    pub fn has_member(&self, member: f64) -> Result<bool> {
        self.0.has_member(member).map_err(binding_error)
    }

    #[napi]
    pub fn stage_start(&self, packet: String) -> Result<String> {
        self.0.update(|team| team.stage_start(&packet)).map_err(binding_error)
    }

    #[napi]
    pub fn team_memory(&self, packet: String) -> Result<String> {
        self.0.update(|team| team.team_memory(&packet)).map_err(binding_error)
    }

    #[napi]
    pub fn board_command(&self, packet: String) -> Result<String> {
        self.0.update(|team| team.board_command(&packet)).map_err(binding_error)
    }

    #[napi]
    pub fn finish_mail(&self, packet: String) -> Result<String> {
        self.0.update(|team| team.finish_mail(&packet)).map_err(binding_error)
    }

    #[napi]
    pub fn cancel_member(&self, member: f64, packet: String) -> Result<String> {
        self.0
            .update(|team| team.cancel_member(member, &packet))
            .map_err(binding_error)
    }

    #[napi]
    pub fn members_view(&self, activity: Option<String>) -> Result<String> {
        self.0
            .inspect(|team| team.members_view_with_activity(activity.as_deref()))
            .map_err(binding_error)
    }

    #[napi]
    pub fn record_member_outcome(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.record_member_outcome(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn link_peer(&self, input: String) -> Result<String> {
        self.0.update(|team| team.link_peer(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn attach_peer(&self, input: String) -> Result<String> {
        self.0.update(|team| team.attach_peer(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn unlink_peer(&self, peer: u32, running: bool) -> Result<String> {
        self.0
            .update(|team| team.unlink_peer(peer, running))
            .map_err(binding_error)
    }

    #[napi]
    pub fn begin_host_wait(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.begin_host_wait(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish_host_wait(&self, token: u32) -> Result<()> {
        self.0
            .update(|team| {
                team.finish_host_wait(token);
                Ok::<(), ai_agent_sdk_core::run_engine::WireFault>(())
            })
            .map_err(binding_error)
    }

    #[napi]
    pub fn peer_instructions(&self, name: String) -> Result<Option<String>> {
        self.0
            .inspect(|team| team.peer_instructions(&name))
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish_peer_wake(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.finish_peer_wake(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish_linked_send(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.finish_linked_send(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn control_catalog(&self, member: f64, public: Option<bool>, reporting: Option<bool>) -> Result<String> {
        self.0
            .inspect(|team| team.control_catalog(member, public, reporting))
            .map_err(binding_error)
    }

    #[napi]
    pub fn start_control(&self, member: f64, input: String) -> Result<String> {
        self.0
            .update(|team| team.start_control(member, &input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn resume_control(&self, member: f64, input: String) -> Result<String> {
        self.0
            .update(|team| team.resume_control(member, &input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn begin_lead_join(&self) -> Result<String> {
        self.0.update(|team| team.begin_lead_join()).map_err(binding_error)
    }

    #[napi]
    pub fn advance_lead_join(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.advance_lead_join(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn end_lead_join(&self, input: String) -> Result<String> {
        self.0.update(|team| team.end_lead_join(&input)).map_err(binding_error)
    }

    #[napi]
    pub fn begin_worker_setups(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.begin_worker_setups(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish_worker_setups(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.finish_worker_setups(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn progress_action(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.progress_action(&input))
            .map_err(binding_error)
    }

    #[napi]
    pub fn progress_view(&self, input: String) -> Result<String> {
        self.0.inspect(|team| team.progress_view(&input)).map_err(binding_error)
    }
    #[napi]
    pub fn progress_observer(&self, installed: bool) -> Result<()> {
        self.0
            .update(|team| team.progress_observer(installed))
            .map_err(binding_error)
    }
    #[napi]
    pub fn send_local_message(&self, input: String) -> Result<String> {
        self.0
            .update(|team| team.send_local_message(&input))
            .map_err(binding_error)
    }
}

/// One model control, initially checked and not yet started.
#[napi]
pub struct ControlTicket(ai_agent_sdk_core::run_engine::ControlTicket);

#[napi]
impl TeamSessionEngine {
    /// Check the control and supply defaults before dispatching callbacks.
    #[napi]
    pub fn prepare_control(&self, member: f64, input: String) -> Result<ControlTicket> {
        self.0
            .prepare_control(member, &input)
            .map(ControlTicket)
            .map_err(binding_error)
    }
}

#[napi]
impl ControlTicket {
    /// Read the argument object exposed to policies.
    #[napi]
    pub fn arguments(&self) -> Result<String> {
        self.0.arguments().map_err(binding_error)
    }

    /// Execute this request once. A second call is rejected.
    #[napi]
    pub fn start(&mut self, input: String) -> Result<String> {
        self.0.start(&input).map_err(binding_error)
    }
}
