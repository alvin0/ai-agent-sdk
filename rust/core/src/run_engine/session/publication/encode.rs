use super::{Delta, Fault, Publication, WireFault, model_messages};
impl Publication<'_> {
    pub(in crate::run_engine::session) fn encode(mut self) -> Result<String, WireFault> {
        let messages = self
            .encoded_history
            .then(|| model_messages(self.step.effects))
            .flatten();
        self.step.sideband = messages.map(|(effect, _)| effect);
        if let Some(body) = self.body.take() {
            let mut head = Vec::new();
            body.encode(&self, &mut head)?;
            let mut json = body.literal;
            let events = self
                .events
                .as_ref()
                .ok_or(WireFault::Run(Fault::HostFailure))?
                .as_json();
            json.reserve_exact(head.len() + events.len() + 16);
            json.insert(0, '~');
            json.push('\n');
            json.push_str(std::str::from_utf8(&head).map_err(|_| WireFault::Run(Fault::HostFailure))?);
            json.pop();
            json.push_str(r#","events":"#);
            json.push_str(events);
            json.push('}');
            return Ok(crate::js_json_utf16::decode_with(json, true));
        }
        let mut value = crate::js_json_utf16::decode_with(self.protected_json()?, true);
        if let Some((_, messages)) = messages {
            value.insert(0, '!');
            value.push('\n');
            value.push_str(&crate::run_engine::wire::encode(&messages)?);
        }
        Ok(value)
    }

    pub(in crate::run_engine::session) fn protected_json(&self) -> Result<String, WireFault> {
        #[derive(serde::Serialize)]
        struct Envelope<'a, 'b> {
            #[serde(flatten)]
            publication: &'a Publication<'b>,
            #[serde(skip_serializing_if = "Option::is_none")]
            dispatch: Option<Dispatch>,
        }
        let mut json = serde_json::to_string(&Envelope {
            publication: self,
            dispatch: self.dispatch(),
        })
        .map_err(WireFault::Output)?;
        if let Some(events) = &self.events {
            json.reserve_exact(events.as_json().len() + 11);
            json.pop();
            json.push_str(r#","events":"#);
            json.push_str(events.as_json());
            json.push('}');
        } else if let Some(Delta {
            stream,
            event,
            reserved: true,
        }) = self.delta
        {
            json.pop();
            json.push_str(r#","events":"#);
            json.push_str(&stream.encode_event(event)?);
            json.push('}');
        }
        Ok(json)
    }
}
// One private receipt per engine transition. The existing optional fields
// carry the arguments for the ordered notifications. Select the last action
// here, after the observation layer has finished decorating the step.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum Dispatch {
    Observe,
    Estimate,
    Resume,
    Apply,
    Capability,
}

impl Publication<'_> {
    fn dispatch(&self) -> Option<Dispatch> {
        use super::{Effect, effects::Plan};

        if self.response.is_some() || self.turn_exit.is_some() || self.admission_failure.is_some() {
            return None;
        }
        use crate::run_engine::host_plan::publication::{Delivery, delivery};
        let Ok(first) = delivery(!self.observations.is_empty(), || {
            Ok::<_, std::convert::Infallible>(self.estimate_usage.is_some())
        });
        match first {
            Delivery::Observe => return Some(Dispatch::Observe),
            Delivery::Estimate => return Some(Dispatch::Estimate),
            Delivery::Proceed => {}
        }
        Some(
            if self.hook_timing.is_some()
                || matches!(self.step.plan, Some(Plan::Commit | Plan::Cleanup | Plan::Late))
                || self.heard.is_some()
            {
                Dispatch::Resume
            } else if matches!(
                self.step.effects,
                [Effect::Model { .. }
                    | Effect::Pull { .. }
                    | Effect::DispatchModel { .. }
                    | Effect::CloseModel { .. }
                    | Effect::CheckpointModel { .. }
                    | Effect::BeforeStep { .. }
                    | Effect::Listen { .. }]
            ) {
                Dispatch::Capability
            } else {
                Dispatch::Apply
            },
        )
    }
}

// A single emitter keeps the generic publication path shared across commands.
pub(in crate::run_engine::session) fn packet(value: Publication<'_>) -> Result<String, WireFault> {
    value.encode()
}

#[cfg(test)]
mod tests {
    use super::{Dispatch, Publication};
    use crate::run_engine::{Effect, EffectId, session::publication::effects::Plan};

    #[test]
    fn dispatch_preserves_special_resume_and_rejection() {
        let effects = [Effect::Pull { id: EffectId(1) }];
        let mut packet = Publication::admission(&effects);
        assert!(matches!(packet.dispatch(), Some(Dispatch::Capability)));
        packet.step.plan = Some(Plan::Cleanup);
        assert!(matches!(packet.dispatch(), Some(Dispatch::Resume)));
        let rejection = super::super::AdmissionFailure {
            typed: None,
            report: serde_json::Value::Null,
            code: "STOP".into(),
            error: None,
            message: String::new(),
            aborted: false,
        };
        let failure = Publication::admission_rejection(rejection, Default::default(), Vec::new());
        assert!(failure.dispatch().is_none());
    }
}
