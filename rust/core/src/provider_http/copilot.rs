//! A prepared Copilot generation. The HTTP session owns the request budget,
//! send ledger, response reader, SSE decoder, usage and terminal evidence.
//! Each prepared operation owns its immutable admission and encoded body.
//! Dispatches lease that admission with a fresh cancellation and evidence
//! scope. Two concurrent dispatches must never share a reader or receipt.
use super::{BridgeTask, PreparedBody, Request, SyncEffects, plan, run_bridge};
use serde_json::{Value, json};

use std::{cell::RefCell, rc::Rc};

/// A prepared call holds at most one plan. Compare the entire admission,
/// including user codec options, observation flags and transport bounds.
/// Configuration changes never inherit a prior admission.
#[derive(Default)]
pub(crate) struct Session {
    current: RefCell<Option<Rc<Operation>>>,
}

#[derive(PartialEq)]
pub(crate) struct Admission {
    pub(crate) text: String,
    pub(crate) transport: Value,
    pub(crate) sse: Value,
}

pub(crate) struct Operation {
    packet: Admission,
    request: Rc<Request>,
    base: String,
}

impl Session {
    pub(crate) fn matching(
        &self,
        [display, provider, model]: [&str; 3],
        transport: &Value,
        sse: &Value,
    ) -> Option<Rc<Operation>> {
        self.current
            .borrow()
            .as_ref()
            .filter(|op| {
                op.request.display_name == display
                    && op.request.provider == provider
                    && op.request.model == model
                    && op.packet.transport == *transport
                    && op.packet.sse == *sse
            })
            .cloned()
    }

    pub(crate) fn capture(&self, packet: Admission, base: String) -> serde_json::Result<Rc<Operation>> {
        if let Some(current) = self.current.borrow().as_ref()
            && current.packet == packet
            && current.base == base
        {
            return Ok(Rc::clone(current));
        }
        let current = Rc::new(Operation {
            request: Rc::new(plan::prepared(&packet)?),
            packet,
            base,
        });
        self.current.replace(Some(Rc::clone(&current)));
        Ok(current)
    }
}

impl Operation {
    pub(crate) fn packets(&self) -> bool {
        use crate::wire::protocol_constants::{
            ANTHROPIC_MESSAGES, GEMINI_INTERACTIONS, OPENAI_CHAT_COMPLETIONS, OPENAI_RESPONSES,
        };
        self.request.codec.as_ref().is_some_and(|codec| {
            matches!(
                codec.id.as_str(),
                OPENAI_RESPONSES | OPENAI_CHAT_COMPLETIONS | ANTHROPIC_MESSAGES | GEMINI_INTERACTIONS
            )
        })
    }

    pub(crate) fn flags(&self) -> (bool, bool) {
        (self.request.admission, self.request.error_code)
    }

    pub(crate) fn start(self: Rc<Self>, sync: SyncEffects, body: PreparedBody) -> (BridgeTask, Route) {
        let request = Rc::clone(&self.request);
        let task = BridgeTask::new(sync, |host, signal| async move {
            run_bridge(&host, request, &signal, Some(body)).await
        });
        (task, Route(self.base.clone()))
    }
}

pub(crate) struct Route(String);

impl Route {
    // The SDK default authority and the two fixed protocol paths are
    // canonical. Arbitrary overrides still require the WHATWG host parser.
    pub(crate) fn resolve(&self, path: &str) -> Option<Value> {
        const ORIGIN: &str = "https://api.githubcopilot.com";
        if self.0.trim_end_matches('/') != ORIGIN || !matches!(path, "/responses" | "/chat/completions") {
            return None;
        }
        Some(json!({"url":format!("{ORIGIN}{path}"),"origin":ORIGIN}))
    }
}

#[cfg(test)]
mod tests {
    use super::Route;

    #[test]
    fn only_reuses_an_identical_admission() -> serde_json::Result<()> {
        let state = super::Session::default();
        let packet = |observe: bool| super::Admission {
            text: serde_json::json!([
                "display",
                "p",
                "model",
                [],
                [],
                {},
                if observe { "function" } else { "undefined" },
                "undefined"
            ])
            .to_string(),
            sse: serde_json::json!({"maxEvents":50,"maxEventChars":256}),
            transport: serde_json::json!({"requestTimeoutMs":1000,"requestLoggerTimeoutMs":50,
                "maxRequestBytes":100, "maxErrorBodyBytes":1024,"maxResponseBytes":2048,"maxResponseChunks":20}),
        };
        let first = state.capture(packet(true), "a".into())?;
        let same = state.capture(packet(true), "a".into())?;
        let changed = state.capture(packet(false), "a".into())?;
        let moved = state.capture(packet(false), "b".into())?;
        assert!(std::rc::Rc::ptr_eq(&first, &same));
        assert!(!std::rc::Rc::ptr_eq(&first, &changed));
        assert!(!std::rc::Rc::ptr_eq(&changed, &moved));
        assert!(first.request.admission && !changed.request.admission);
        let mut smaller = packet(false);
        if let Some(limit) = smaller.sse.get_mut("maxEvents") {
            *limit = serde_json::json!(2);
        }
        let narrowed = state.capture(smaller, "b".into())?;
        assert_eq!(narrowed.request.limits.max_events, 2);
        assert_eq!(moved.request.limits.max_events, 50);
        let mut tighter = packet(false);
        if let Some(limit) = tighter.transport.get_mut("maxRequestBytes") {
            *limit = serde_json::json!(9);
        }
        let restricted = state.capture(tighter, "b".into())?;
        assert_eq!(restricted.request.max_request_bytes, 9);
        Ok(())
    }

    #[test]
    fn only_canonical_generation_targets_are_local() {
        let route = Route("https://api.githubcopilot.com/".into());
        for path in ["/chat/completions", "/responses"] {
            assert_eq!(
                route.resolve(path).and_then(|v| v.get("url").cloned()),
                Some(serde_json::json!(format!("https://api.githubcopilot.com{path}")))
            );
        }
        for path in ["//other", "/responses?key=x", "/../responses"] {
            assert!(route.resolve(path).is_none());
        }
        assert!(
            Route("https://api.githubcopilot.com@other".into())
                .resolve("/responses")
                .is_none()
        );
    }
}
