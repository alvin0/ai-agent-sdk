//! Start the run behind its admission hooks.
use super::{Host, Input, Ready, publication};
use crate::run_engine::session::{JsonSession, WireFault};

impl JsonSession {
    pub(super) fn finish_lifecycle_start<T>(
        &mut self,
        mut host: Box<Host>,
        ready: Ready,
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        host.admission = None;
        let Ready {
            mut start,
            queue,
            delivery,
            input,
        } = ready;
        let message = input.map(|message| {
            if delivery.rewritten {
                crate::run_engine::lifecycle_hooks::prompts::rewritten_prompt(
                    message.into(),
                    crate::run_engine::trace::message_id(b"agent-sdk lifecycle input\0", start.run_id.as_bytes(), 0),
                )
            } else {
                message.into()
            }
        });
        if let Some(message) = &message {
            host.mark_submitted(message);
        }
        self.lifecycle = Some(host);
        if let Some(message) = message {
            start.input = Some(Input::Captured(message));
        }
        start.lifecycle_delivery = Some(delivery);
        self.start_admitted(start, queue, emit)
    }
}

impl super::Pending {
    pub(super) fn messages(&mut self) -> Result<crate::run_engine::event_queue::Delivery, WireFault> {
        let Some(queue) = &self.queue else {
            return Ok(Default::default());
        };
        let events: Vec<_> = self
            .machine
            .take_messages()
            .into_iter()
            .map(|(event, message)| crate::run_engine::Event::HookSystemMessage {
                run_id: self.start.run_id.clone(),
                conversation_id: self.identity.conversation_id.clone(),
                hook_event_name: event.name(),
                message,
                turn: None,
                step: None,
            })
            .collect();
        if self.start.trace_details.typed {
            return Ok(crate::run_engine::session_stream::typed::admission(
                &events,
                false,
                self.start.trace_details.hook_message_events,
            ));
        }
        queue.publish_batch(&events, (false, self.start.trace_details.surface.batch_mode()), None)
    }
}

impl super::Pending {
    pub(in crate::run_engine::session) fn callback_identity(&self) -> (&str, &str) {
        (&self.start.run_id, &self.identity.conversation_id)
    }
}
