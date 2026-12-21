use super::{Fault, Publication, WireFault, model_messages};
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
        let mut json = serde_json::to_string(self).map_err(WireFault::Output)?;
        if let Some(events) = &self.events {
            json.reserve_exact(events.as_json().len() + 11);
            json.pop();
            json.push_str(r#","events":"#);
            json.push_str(events.as_json());
            json.push('}');
        }
        Ok(json)
    }
}
