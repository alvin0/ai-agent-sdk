//! Private read packets. Other publications use the complete JSON envelope.
use super::{Active, Delta, Event, Fault, Publication, WireFault};

// The exchange needs bytes and supplies the remaining idle delay.
#[cfg(any(feature = "js-glue", all(test, feature = "wire-responses")))]
const READ: char = '@';
// The engine issued another pull with an ordinal and a timeout, without a public event.
const SILENT: char = '>';
// The pull header is followed by the complete event that opens this template.
const BLOCK: char = '^';
// The same header is followed by verbatim text for the current template.
const TEXT: char = '+';

#[cfg(any(feature = "js-glue", all(test, feature = "wire-responses")))]
pub(in crate::run_engine::session) fn demand(delay: Option<u32>) -> String {
    format!("{READ}{}", delay.map_or(-1., f64::from))
}

pub(super) fn attach<'a>(active: Option<&'a Active>, frame: Option<(&'a Event, bool)>) -> Option<Delta<'a>> {
    let (event, reserved) = frame?;
    let stream = active?.stream.as_ref()?;
    Some(Delta {
        event,
        stream,
        reserved,
    })
}

impl Publication<'_> {
    // All engine, admission and queue decisions have run. Only a plain
    // pull with no side effects can omit the publication envelope.
    pub(in crate::run_engine::session) fn encode_pull(self, quiet: bool) -> Result<String, WireFault> {
        let Self {
            step:
                super::Effects {
                    effects: [super::Effect::Pull { id }],
                    plan: None,
                    sideband: None,
                },
            model_wait_ms: Some(delay),
            events_ready,
            ref events,
            typed: _,
            ref delta,
            admission_failure: None,
            model_tool_slots: None,
            retire_tool_timers: [],
            hook_timing: None,
            finalizing: false,
            failure: None,
            hook_aborted: false,
            response: None,
            turn_exit: None,
            turn_pull: false,
            grant: None,
            snapshot: None,
            turn_outcome: None,
            heard: None,
            handoff: None,
            notification: None,
            body: None,
            admission: None,
            encoded_history: _,
            tool_source_snapshots: None,
            provider_scope: None,
            observation_opening: false,
            observation_trace_id: None,
            root_correlation: None,
            estimate_usage: None,
            ref hook_failures,
            ref observations,
            ref forget_spans,
        } = self
        else {
            return self.encode();
        };
        if !hook_failures.is_empty() || !observations.is_empty() || !forget_spans.is_empty() {
            return self.encode();
        }
        if quiet && !events_ready && events.is_none() {
            return Ok(format!("{SILENT}{},{}", id.0, delay));
        }
        if let Some(delta) = delta.as_ref().filter(|d| d.reserved || events.is_some()) {
            return delta.packet((id.0, delay), events.as_ref());
        }
        self.encode()
    }
}

impl Delta<'_> {
    fn packet(&self, (id, delay): (u32, f64), events: Option<&super::EncodedEvents>) -> Result<String, WireFault> {
        if self.reserved
            && let super::Event::TextDelta { text, .. } = self.event
        {
            return Ok(format!("{TEXT}{id},{delay}\n{text}"));
        }
        let events = events.ok_or(WireFault::Run(Fault::HostFailure))?;
        self.stream.remember(self.event, events.as_json().len())?;
        Ok(format!("{BLOCK}{id},{delay}\n{}", events.as_json()))
    }
}
