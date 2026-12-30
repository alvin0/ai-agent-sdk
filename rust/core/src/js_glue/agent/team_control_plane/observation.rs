use super::{Js, JsResult, Team, overlay};
use crate::team::composed_runtime::{Observation, Settlement};

impl<J: Js> Team<J> {
    pub(super) fn progress_activity(&self, member: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = js.record(&[
            ("kind", js.string("invocation")),
            ("member", member),
            ("signal", signal),
        ])?;
        self.helper("progressActivity", &[self.instance.clone(), event])
    }

    pub(super) fn record_outcome(&self, [name, outcome, report]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        self.helper("recordOutcome", &[self.local(name.clone())?, outcome.clone()])?;
        let mut published = Vec::new();
        for instance in js.elements(&self.member_list()?)? {
            let item = if js.equal(&js.get(&instance, "name")?, &name) {
                overlay(
                    js,
                    instance,
                    &[(
                        "status",
                        js.string(crate::team::member_support::member_status(false, false, false)),
                    )],
                )?
            } else {
                instance
            };
            published.push(item);
        }
        self.part("results", "publish", &[js.array(&published)?])?;
        self.part("observation", "outcome", &[name, outcome, report])
    }

    pub(super) fn emit(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let tag = js.get(&event, "type")?;
        let tag = js.text(&tag).unwrap_or_default();
        let tag = Observation::from_tag(&tag);
        if tag == Observation::Progress {
            let listeners = self.get("listenersForProgress")?;
            let listeners = if js.is_undefined(&listeners) {
                let bound = self.bound(|team, _| team.progress_listeners())?;
                self.set("listenersForProgress", bound.clone())?;
                bound
            } else {
                listeners
            };
            return self.helper("deliverProgressEvent", &[self.instance.clone(), event, listeners]);
        }
        self.observe_lifecycle(&event, tag)?;
        self.publish_settlement(&event, tag)?;
        let mut delivered = js
            .opt_call(&self.instance, "onEvent", std::slice::from_ref(&event))
            .is_ok();
        self.for_set("listeners", |listener| {
            if js
                .invoke(&listener, &js.undefined(), std::slice::from_ref(&event))
                .is_err()
            {
                delivered = false;
            }
            Ok(())
        })?;
        Ok(js.boolean(delivered))
    }

    fn progress_listeners(&self) -> JsResult<J> {
        let js = self.js;
        let mut handlers = vec![self.get("onEvent")?];
        self.for_set("listeners", |value| {
            handlers.push(value);
            Ok(())
        })?;
        js.array(&handlers)
    }

    fn observe_lifecycle(&self, event: &J::Value, tag: Observation) -> JsResult<J, ()> {
        let js = self.js;
        if matches!(tag, Observation::Attach | Observation::Link) {
            self.part("observation", "attach", &[js.get(event, "member")?])?;
        }
        if tag == Observation::Message {
            let message = js.get(event, "message")?;
            self.observe_message(&message)?;
        }
        Ok(())
    }

    fn observe_message(&self, message: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.part("observation", "input", &[js.get(message, "target")?])?;
        self.part(
            "observation",
            "accepted",
            &[js.get(message, "target")?, js.get(message, "sender")?],
        )?;
        if Observation::wakes(js.text(&js.get(message, "delivery")?).as_deref()) {
            self.part(
                "observation",
                "wake",
                &[
                    js.get(message, "target")?,
                    js.string("message"),
                    js.get(message, "sender")?,
                ],
            )?;
        }
        Ok(())
    }

    fn publish_settlement(&self, event: &J::Value, tag: Observation) -> JsResult<J, ()> {
        let js = self.js;
        let Some(settlement) = tag.settlement() else {
            return Ok(());
        };
        let name = js.get(event, "member")?;
        let outcome = if let Settlement::Cancelled { kind, status, message } = settlement {
            js.record(&[
                ("kind", js.string(kind)),
                ("status", js.string(status)),
                ("message", js.string(message)),
            ])?
        } else {
            js.opt_get(&self.member_by_name(&name)?, "outcome")?
        };
        self.part("results", "publish", &[self.member_list()?])?;
        if !js.is_undefined(&outcome) {
            let report = if js.has(event, "response")? {
                js.opt_get(&js.get(event, "response")?, "report")?
            } else {
                js.undefined()
            };
            self.part("observation", "outcome", &[name, outcome, report])?;
        }
        Ok(())
    }

    pub(super) fn observe_agent_event(&self, member: J::Value, event: J::Value) -> JsResult<J> {
        let js = self.js;
        let host = js.record(&[
            ("roster", js.get(&self.get("roster")?, "locals")?),
            ("onAgentEvent", self.get("onAgentEvent")?),
            ("observerTimeoutMs", self.get("observerTimeoutMs")?),
            ("emit", self.emitter()?),
        ])?;
        self.helper("observeAgentEvent", &[host, member, event])
    }
}
