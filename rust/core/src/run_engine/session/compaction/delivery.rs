//! Session-owned summary delivery. Observations suspend the current stage.
//! Decode only the envelope, keeping large reports and message arrays borrowed.
use super::{JsonSession, WireFault};
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction, WireReply};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
pub(in crate::run_engine::session) enum Stage {
    #[default]
    Direct,
    Selection,
    Prepared,
    Stream,
    Estimated,
    Failed,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Ports {
    observer: bool,
    scope: bool,
    hooks: bool,
}

#[derive(Serialize, Default)]
struct Dispatch<'a> {
    forget: Option<&'a RawValue>,
    open: bool,
    report: bool,
    notify: bool,
    error: Option<&'static str>,
    #[serde(rename = "hookError")]
    hook_error: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimator: Option<&'static str>,
    next: &'static str,
}

type Packet<'a> = BTreeMap<String, &'a RawValue>;
type Args<'a> = (&'a RawValue, Dispatch<'a>);
type Action<'a> = WireAction<&'static str, Args<'a>, &'a RawValue>;

fn call<'a>(key: &'static str, args: Args<'a>) -> Action<'a> {
    WireAction::CallUser {
        key,
        args,
        watch: false,
    }
}

fn truthy(value: Option<&&RawValue>) -> bool {
    value.is_some_and(|raw| match raw.get() {
        "null" | "false" | "\"\"" => false,
        text => text.parse::<f64>() != Ok(0.0),
    })
}

struct Delivery<'a> {
    stage: Stage,
    packet: &'a RawValue,
    ports: Ports,
}

impl<'a> HostOperation for Delivery<'a> {
    type Effect = Action<'a>;
    type Output = &'a RawValue;
    type Error = std::convert::Infallible;
    type Receipt = Packet<'a>;

    fn resume(&mut self, notice: Self::Receipt) -> HostAction<Self::Effect, Self::Output, Self::Error> {
        let stage = self.stage;
        let observing = notice.contains_key("maintenanceObservation");
        let scope = !observing && notice.contains_key("providerScope");
        let mut dispatch = Dispatch {
            forget: self
                .ports
                .observer
                .then(|| notice.get("forgetSpans").copied())
                .flatten(),
            open: scope && self.ports.scope,
            ..Dispatch::default()
        };
        let error = if observing && !self.ports.observer {
            Some("Missing compaction observer")
        } else if scope && !self.ports.scope {
            Some("Missing compaction observation scope capability")
        } else {
            None
        };
        dispatch.error = error;
        if observing {
            return HostAction::Effect(call("observe", (self.packet, dispatch)));
        }
        let kind = notice
            .get("kind")
            .and_then(|k| serde_json::from_str::<String>(k.get()).ok());
        let overflow = truthy(notice.get("overflow"));
        let stream = matches!(stage, Stage::Stream | Stage::Estimated);
        if (stream || matches!(stage, Stage::Failed)) && kind.as_deref() == Some("estimateUsage") {
            dispatch.estimator = Some("Missing summary usage estimator capability");
            return HostAction::Effect(call("estimate", (self.packet, dispatch)));
        }
        let publish = stream && notice.contains_key("kind");
        dispatch.report = publish && matches!(stage, Stage::Estimated) && notice.contains_key("modelReport");
        dispatch.notify = (publish || !stream) && truthy(notice.get("eventsReady"));
        dispatch.next = match stage {
            Stage::Selection if notice.contains_key("hook") => "before",
            Stage::Selection if notice.contains_key("stop") => "stop",
            Stage::Selection if !overflow => "prepare",
            Stage::Selection | Stage::Failed => "return",
            Stage::Stream | Stage::Estimated => match kind.as_deref() {
                _ if overflow => "overflow",
                Some("pull") => return HostAction::Effect(call("pull", (self.packet, dispatch))),
                Some("closeSummary") => "close",
                Some("failed") => "reject",
                Some("done") => "complete",
                _ => "return",
            },
            Stage::Direct | Stage::Prepared => return HostAction::Finish(self.packet),
        };
        if notice.contains_key("hook") && !self.ports.hooks && matches!(dispatch.next, "before" | "complete") {
            dispatch.hook_error = Some("Missing compaction hook capabilities");
        }
        let key = if publish { "publish" } else { "receive" };
        HostAction::Effect(WireAction::Emit {
            key,
            args: (self.packet, dispatch),
        })
    }
}

fn publish(stage: Stage, packet: &str, ports: Ports) -> Result<String, WireFault> {
    let raw: &RawValue = serde_json::from_str(packet).map_err(WireFault::Input)?;
    let action: Action<'_> = match stage {
        Stage::Prepared if raw.get() == "null" => call("pull", (raw, Dispatch::default())),
        Stage::Prepared | Stage::Direct => WireAction::Finish { value: raw },
        _ if raw.get() == "null" => WireAction::Finish { value: raw },
        _ => {
            let mut delivery = Delivery {
                stage,
                packet: raw,
                ports,
            };
            match delivery.resume(serde_json::from_str(packet).map_err(WireFault::Input)?) {
                HostAction::Effect(action) => action,
                HostAction::Finish(value) => WireAction::Finish { value },
                HostAction::Throw(never) => match never {},
            }
        }
    };
    serde_json::to_string(&action).map_err(WireFault::Output)
}

impl JsonSession {
    pub fn select_host_compaction(&mut self, encoded: &str) -> Result<String, WireFault> {
        let reply: WireReply<Ports, &RawValue> = serde_json::from_str(encoded).map_err(WireFault::Input)?;
        let packet = self.select_compaction(reply.value.get())?;
        self.compaction_stage = Stage::Selection;
        publish(self.compaction_stage, &packet, reply.key)
    }

    pub fn commit_host_compaction(&mut self, encoded: &str) -> Result<String, WireFault> {
        self.commit_member_compaction(encoded, None)
    }

    pub(in crate::run_engine::session) fn commit_member_compaction(
        &mut self,
        encoded: &str,
        owner: Option<super::SummaryOwner<'_>>,
    ) -> Result<String, WireFault> {
        let reply: WireReply<Ports, &RawValue> = serde_json::from_str(encoded).map_err(WireFault::Input)?;
        let packet = self.commit_summary_packet(reply.value.get(), owner)?;
        publish(self.compaction_stage, &packet, reply.key)
    }
}

#[cfg(test)]
mod tests {
    use super::{Ports, Stage, publish};
    use serde_json::{Value, json};

    fn action(stage: Stage, packet: &str) -> Result<Value, String> {
        serde_json::from_str(
            &publish(
                stage,
                packet,
                Ports {
                    observer: true,
                    scope: true,
                    hooks: true,
                },
            )
            .map_err(|fault| format!("{fault:?}"))?,
        )
        .map_err(|error| error.to_string())
    }

    #[test]
    fn delivery_obeys_presence_and_js_truthiness() -> Result<(), String> {
        let observed = action(
            Stage::Stream,
            r#"{"maintenanceObservation":null,"providerScope":{},"forgetSpans":[7]}"#,
        )?;
        assert_eq!(observed.pointer("/key"), Some(&json!("observe")));
        assert_eq!(observed.pointer("/args/1/forget"), Some(&json!([7])));
        assert_eq!(observed.pointer("/args/1/open"), Some(&json!(false)));
        for (overflow, key) in [
            ("[]", "publish"),
            ("1", "publish"),
            ("false", "pull"),
            ("-0.0", "pull"),
            ("\"\"", "pull"),
        ] {
            let packet = format!(r#"{{"kind":"p\u0075ll","overflow":{overflow}}}"#);
            assert_eq!(action(Stage::Stream, &packet)?.pointer("/key"), Some(&json!(key)));
        }
        Ok(())
    }

    #[test]
    fn missing_kind_cannot_publish() -> Result<(), String> {
        let a = action(
            Stage::Estimated,
            r#"{"eventsReady":true,"modelReport":{},"providerScope":null}"#,
        )?;
        assert_eq!(a.pointer("/key"), Some(&json!("receive")));
        assert_eq!(a.pointer("/args/1/report"), Some(&json!(false)));
        assert_eq!(a.pointer("/args/1/notify"), Some(&json!(false)));
        assert_eq!(a.pointer("/args/1/open"), Some(&json!(true)));
        let b = action(
            Stage::Estimated,
            r#"{"kind":"done","eventsReady":1,"modelReport":null}"#,
        )?;
        assert_eq!(b.pointer("/args/1/report"), Some(&json!(true)));
        assert_eq!(b.pointer("/args/1/notify"), Some(&json!(true)));
        assert_eq!(action(Stage::Selection, "null")?.pointer("/op"), Some(&json!("finish")));
        assert_eq!(action(Stage::Prepared, "null")?.pointer("/key"), Some(&json!("pull")));
        Ok(())
    }
}
