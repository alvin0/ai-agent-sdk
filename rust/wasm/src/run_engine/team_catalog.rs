//! Typed managed tool catalog and host-effect receipts.
use super::RunEventsHandle;
use super::{TeamSessionEngine, error};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl TeamSessionEngine {
    #[wasm_bindgen(js_name = acquireDrive)]
    pub fn acquire_drive(&self, member: f64) -> Result<bool, JsError> {
        self.0.update(|team| team.acquire_drive(member, None)).map_err(error)
    }

    #[wasm_bindgen(js_name = acquireStreamDrive)]
    pub fn acquire_stream_drive(&self, member: f64, events: &RunEventsHandle) -> Result<bool, JsError> {
        self.0
            .update(|team| team.acquire_drive(member, Some(&events.0)))
            .map_err(error)
    }

    #[wasm_bindgen(js_name = releaseDrive)]
    pub fn release_drive(&self, member: f64) -> Result<(), JsError> {
        self.0.update(|team| team.release_drive(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = driveBusy)]
    pub fn drive_busy(&self, member: Option<f64>) -> Result<bool, JsError> {
        self.0.inspect(|team| team.drive_busy(member)).map_err(error)
    }

    #[wasm_bindgen(js_name = hasMember)]
    pub fn has_member(&self, member: f64) -> Result<bool, JsError> {
        self.0.has_member(member).map_err(error)
    }

    #[wasm_bindgen(js_name = stageStart)]
    pub fn stage_start(&self, packet: &str) -> Result<String, JsError> {
        crate::heap::prepare(packet.len());
        self.0.update(|team| team.stage_start(packet)).map_err(error)
    }

    #[wasm_bindgen(js_name = teamMemory)]
    pub fn team_memory(&self, packet: &str) -> Result<String, JsError> {
        self.0.update(|team| team.team_memory(packet)).map_err(error)
    }

    #[wasm_bindgen(js_name = boardCommand)]
    pub fn board_command(&self, packet: &str) -> Result<String, JsError> {
        self.0.update(|team| team.board_command(packet)).map_err(error)
    }

    #[wasm_bindgen(js_name = finishMail)]
    pub fn finish_mail(&self, packet: &str) -> Result<String, JsError> {
        self.0.update(|team| team.finish_mail(packet)).map_err(error)
    }

    #[wasm_bindgen(js_name = cancelMember)]
    pub fn cancel_member(&self, member: f64, packet: &str) -> Result<String, JsError> {
        self.0.update(|team| team.cancel_member(member, packet)).map_err(error)
    }

    #[wasm_bindgen(js_name = membersView)]
    pub fn members_view(&self, activity: Option<String>) -> Result<String, JsError> {
        self.0
            .inspect(|team| team.members_view_with_activity(activity.as_deref()))
            .map_err(error)
    }

    #[wasm_bindgen(js_name = recordMemberOutcome)]
    pub fn record_member_outcome(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.record_member_outcome(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = linkPeer)]
    pub fn link_peer(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.link_peer(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = attachPeer)]
    pub fn attach_peer(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.attach_peer(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = unlinkPeer)]
    pub fn unlink_peer(&self, peer: u32, running: bool) -> Result<String, JsError> {
        self.0.update(|team| team.unlink_peer(peer, running)).map_err(error)
    }

    #[wasm_bindgen(js_name = beginHostWait)]
    pub fn begin_host_wait(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.begin_host_wait(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = finishHostWait)]
    pub fn finish_host_wait(&self, token: u32) -> Result<(), JsError> {
        self.0
            .update(|team| {
                team.finish_host_wait(token);
                Ok::<(), ai_agent_sdk_core::run_engine::WireFault>(())
            })
            .map_err(error)
    }

    #[wasm_bindgen(js_name = peerInstructions)]
    pub fn peer_instructions(&self, name: &str) -> Result<Option<String>, JsError> {
        self.0.inspect(|team| team.peer_instructions(name)).map_err(error)
    }

    #[wasm_bindgen(js_name = finishPeerWake)]
    pub fn finish_peer_wake(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.finish_peer_wake(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = finishLinkedSend)]
    pub fn finish_linked_send(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.finish_linked_send(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = controlCatalog)]
    pub fn control_catalog(
        &self,
        member: f64,
        public: Option<bool>,
        reporting: Option<bool>,
    ) -> Result<String, JsError> {
        self.0
            .inspect(|team| team.control_catalog(member, public, reporting))
            .map_err(error)
    }

    #[wasm_bindgen(js_name = startControl)]
    pub fn start_control(&self, member: f64, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.start_control(member, input)).map_err(error)
    }

    #[wasm_bindgen(js_name = resumeControl)]
    pub fn resume_control(&self, member: f64, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.resume_control(member, input)).map_err(error)
    }

    #[wasm_bindgen(js_name = beginLeadJoin)]
    pub fn begin_lead_join(&self) -> Result<String, JsError> {
        self.0.update(|team| team.begin_lead_join()).map_err(error)
    }

    #[wasm_bindgen(js_name = advanceLeadJoin)]
    pub fn advance_lead_join(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.advance_lead_join(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = endLeadJoin)]
    pub fn end_lead_join(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.end_lead_join(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = beginWorkerSetups)]
    pub fn begin_worker_setups(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.begin_worker_setups(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = finishWorkerSetups)]
    pub fn finish_worker_setups(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.finish_worker_setups(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = progressAction)]
    pub fn progress_action(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.progress_action(input)).map_err(error)
    }

    #[wasm_bindgen(js_name = progressView)]
    pub fn progress_view(&self, input: &str) -> Result<String, JsError> {
        self.0.inspect(|team| team.progress_view(input)).map_err(error)
    }
    #[wasm_bindgen(js_name = progressObserver)]
    pub fn progress_observer(&self, installed: bool) -> Result<(), JsError> {
        self.0.update(|team| team.progress_observer(installed)).map_err(error)
    }
    #[wasm_bindgen(js_name = sendLocalMessage)]
    pub fn send_local_message(&self, input: &str) -> Result<String, JsError> {
        self.0.update(|team| team.send_local_message(input)).map_err(error)
    }
}

/// One model control, initially checked and not yet started.
#[wasm_bindgen]
pub struct ControlTicket(ai_agent_sdk_core::run_engine::ControlTicket);

#[wasm_bindgen]
impl TeamSessionEngine {
    /// Check the control and supply defaults before dispatching callbacks.
    #[wasm_bindgen(js_name = prepareControl)]
    pub fn prepare_control(&self, member: f64, input: &str) -> Result<ControlTicket, JsError> {
        self.0.prepare_control(member, input).map(ControlTicket).map_err(error)
    }
}

#[wasm_bindgen]
impl ControlTicket {
    /// Read the argument object exposed to policies.
    #[wasm_bindgen]
    pub fn arguments(&self) -> Result<String, JsError> {
        self.0.arguments().map_err(error)
    }

    /// Execute this request once. A second call is rejected.
    #[wasm_bindgen]
    pub fn start(&mut self, input: &str) -> Result<String, JsError> {
        self.0.start(input).map_err(error)
    }
}
