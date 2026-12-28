//! Turn receipts carry a numeric command, the first effect ordinal out
//! of band. Additional replies retain their own ordinals.
//! Only data supplied by the host goes through the JSON codec.
mod refusal;

use super::{AbortStep, JsonSession, ModelTiming, Resume, Stamp, commands::AccountingStop, decode};
use crate::run_engine::{self as engine, Completion, EffectId, Fault, report::ModelRecord, wire::WireFault};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Metadata {
    #[serde(default)]
    registry_changed: bool,
    background: Option<engine::lifecycle_hooks::dispatch::Background>,
    estimated_usage: Option<super::usage_policy::Reply>,
    observation: Option<engine::observation::wave::Replies>,
    provider_sequence: Option<engine::observation::LeaseReceipt>,
    model_report: Option<ModelRecord>,
    accounting_stop: Option<AccountingStop>,
    model_timing: Option<ModelTiming>,
}

#[derive(Deserialize)]
struct Payload<T>(
    T,
    Vec<Completion>,
    String,
    f64,
    Option<engine::work_clock::Sample>,
    Metadata,
    bool,
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cancellation {
    reaction: Option<engine::abort_moment::Reaction>,
    model_report: Option<ModelRecord>,
    model_timing: Option<ModelTiming>,
    provider_sequence: Option<engine::observation::LeaseReceipt>,
    message: Option<String>,
    code: Option<String>,
    cause_types: Option<Vec<String>>,
    #[serde(default)]
    teardown_expired: bool,
    #[serde(default)]
    sealed: bool,
    #[serde(default)]
    before_model_dispatch: bool,
    #[serde(default)]
    performed: bool,
    #[serde(default)]
    threw: bool,
    #[serde(default)]
    event_buffer_overflow: bool,
    host_failure: Option<super::commands::HostError>,
    deaf_slot: Option<engine::SlotId>,
    #[serde(default)]
    caller_aborted: bool,
    tail: Option<engine::turn::StreamTail>,
}

// The reader is waiting and this is the sole reply. Keep the original
// chunk slice for the same byte charge and open-field decoder as a full turn.
fn single_read(id: EffectId, body: &str) -> Result<Resume, WireFault> {
    type Row<'a> = ([&'a RawValue; 1], Option<engine::turn::ReadReceipt>, String, f64);
    let (chunks, wait, at, now): Row<'_> = serde_json::from_str(body).map_err(WireFault::Input)?;
    let payload = Payload((), Vec::new(), at, now, None, Metadata::default(), true);
    Ok(payload
        .complete(|()| Some(decode::model_chunks(id, &chunks, false, wait)))
        .0)
}

impl super::Active {
    /// Keep why the engine refused a reply of the host.
    pub(super) fn refuse(&mut self, fault: &WireFault) {
        self.refused = Some(refusal::reason(fault));
    }
}

impl JsonSession {
    fn accept_turn(&mut self, id: EffectId, data: &str) -> Result<String, WireFault> {
        if let Some(body) = data.strip_prefix('^') {
            let receipt = single_read(id, body)?;
            return self.accept_resume(receipt, true, true);
        }
        let (receipt, waiting) = self.turn_input(id, data)?;
        self.accept_resume(receipt, waiting, false)
    }

    pub fn advance_turn(&mut self, kind: u32, id: u32, data: &str) -> Result<String, WireFault> {
        let data = crate::js_json_utf16::encode(data);
        match kind {
            0 => {
                let accepted = self.accept_turn(EffectId(id), &data);
                if let (Err(fault), Some(active)) = (&accepted, &mut self.active) {
                    active.refuse(fault);
                }
                accepted
            }
            1 if id == 0 => {
                let (at, monotonic_ms, work, meta): (_, _, _, Cancellation) =
                    serde_json::from_str(&data).map_err(WireFault::Input)?;
                let stamp = Stamp { at, monotonic_ms, work };
                if meta.event_buffer_overflow {
                    let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
                    let mut step = engine::Step::default();
                    active.run.finish(&mut step, engine::Reason::EventBufferOverflow);
                    // The rejected publication already completed observation and
                    // journal commit. Settle at the same point as a synchronous
                    // enqueue failure, without starting another observer wave.
                    step.effects.clear();
                    return self.finish_step(
                        step,
                        ((&[], &[]), stamp, engine::event_queue::Delivery::default()),
                        |p| p.encode(),
                    );
                }
                self.accept_abort(AbortStep {
                    stamp,
                    reaction: meta.reaction,
                    model_report: meta.model_report,
                    model_timing: meta.model_timing,
                    provider_sequence: meta.provider_sequence,
                    message: meta.message,
                    code: meta.code,
                    cause_types: meta.cause_types,
                    teardown_expired: meta.teardown_expired,
                    sealed: meta.sealed,
                    performed: meta.performed,
                    threw: meta.threw,
                    before_model_dispatch: meta.before_model_dispatch,
                    host_failure: meta.host_failure,
                    deaf_slot: meta.deaf_slot,
                    caller_aborted: meta.caller_aborted,
                    tail: meta.tail,
                })
            }
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ModelKind {
    Model,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model<'a> {
    #[serde(rename = "kind")]
    _kind: ModelKind,
    #[serde(borrow)]
    chunks: Vec<&'a RawValue>,
    eof: bool,
    wait: Option<engine::turn::ReadReceipt>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum PreparedKind {
    ToolPrepared,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prepared {
    #[serde(rename = "kind")]
    _kind: PreparedKind,
    preparation: engine::protocol::ToolPreparation,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum SettledKind {
    ToolsSettled,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settled {
    #[serde(rename = "kind")]
    _kind: SettledKind,
    results: Vec<engine::protocol::ToolSettlement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ToolKind {
    Tool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tool {
    #[serde(rename = "kind")]
    _kind: ToolKind,
    result: Box<engine::protocol::ToolOutcome>,
}

impl<T> Payload<T> {
    fn complete(self, first: impl FnOnce(T) -> Option<Completion>) -> (Resume, bool) {
        let Payload(reply, mut replies, at, monotonic_ms, work, meta, waiting) = self;
        if let Some(reply) = first(reply) {
            replies.insert(0, reply);
        }
        (
            Resume {
                registry_changed: meta.registry_changed,
                replies,
                stamp: Stamp { at, monotonic_ms, work },
                background: meta.background,
                model_report: meta.model_report,
                model_timing: meta.model_timing,
                accounting_stop: meta.accounting_stop,
                provider_sequence: meta.provider_sequence,
                observation: meta.observation,
                estimated_usage: meta.estimated_usage,
            },
            waiting,
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum CatalogKind {
    ModelCatalogCaptured,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    #[serde(rename = "kind")]
    _kind: CatalogKind,
    snapshot: engine::model_catalog::Snapshot,
}

impl JsonSession {
    // Select the first reply type from the pending effect before scanning
    // the envelope. Only individual chunks need borrowed raw slices for
    // byte accounting.
    fn turn_input(&mut self, id: EffectId, data: &str) -> Result<(Resume, bool), WireFault> {
        use engine::Pending;
        match self.active.as_ref().and_then(|a| a.run.pending.first()) {
            Some(Pending::CaptureCatalog(_)) if let Ok(packet) = serde_json::from_str::<Payload<Capture>>(data) => {
                return Ok(packet.complete(|reply| {
                    Some(Completion::ModelCatalogCaptured {
                        id,
                        snapshot: reply.snapshot,
                    })
                }));
            }
            Some(Pending::Model(_)) if let Ok(packet) = serde_json::from_str::<Payload<Model<'_>>>(data) => {
                return Ok(
                    packet.complete(|reply| Some(decode::model_chunks(id, &reply.chunks, reply.eof, reply.wait)))
                );
            }
            Some(Pending::ExecuteTool(..) | Pending::Tool(..))
                if let Ok(packet) = serde_json::from_str::<Payload<Tool>>(data) =>
            {
                return Ok(packet.complete(|reply| {
                    Some(Completion::Tool {
                        id,
                        result: reply.result,
                    })
                }));
            }
            Some(Pending::PrepareTool(..) | Pending::ExclusiveProgram(..))
                if let Ok(packet) = serde_json::from_str::<Payload<Prepared>>(data) =>
            {
                return Ok(packet.complete(|reply| {
                    Some(Completion::ToolPrepared {
                        id,
                        preparation: reply.preparation,
                    })
                }));
            }
            Some(Pending::SettleTools(..)) if let Ok(packet) = serde_json::from_str::<Payload<Settled>>(data) => {
                return Ok(packet.complete(|reply| {
                    Some(Completion::ToolsSettled {
                        id,
                        results: reply.results,
                    })
                }));
            }
            _ => {}
        }
        let packet: Payload<&RawValue> = serde_json::from_str(data).map_err(WireFault::Input)?;
        let first = packet.0.get();
        if first == "{}" {
            if id.0 != 0 || !packet.1.is_empty() {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return Ok(packet.complete(|_| None));
        }
        // Uncommon hooks and failure replies use the existing strict decoder.
        // The RawValue is already UTF-16 protected. Never re-encode its fields.
        let fields = first.strip_prefix('{').ok_or(WireFault::Run(Fault::CompletionKind))?;
        let reply = serde_json::from_str(&format!(r#"{{"id":{id},{fields}"#, id = id.0)).map_err(WireFault::Input)?;
        Ok(packet.complete(|_| Some(reply)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_host_decimal_spelling_and_chunk_width() -> serde_json::Result<()> {
        let raw = r#"{"type":"text-delta","index":2,"text":"a😀\u0000\ud800\n\"","ext":[null,false,0.000001,{}]}"#;
        let input = format!(r#"[{{"kind":"model","chunks":[{raw}],"eof":true}},[],"now",0,null,{{}},false]"#);
        let protected = crate::js_json_utf16::encode(&input);
        let Payload(reply, ..) = serde_json::from_str::<Payload<Model<'_>>>(&protected)?;
        assert!(reply.chunks.iter().any(|chunk| chunk.get().contains("0.000001")));
        let Completion::Model { chunks, sizes, .. } = decode::model_chunks(EffectId(1), &reply.chunks, true, None)
        else {
            return Err(serde::de::Error::custom("expected a model completion"));
        };
        assert_eq!(sizes, [raw.len()]);
        let host = crate::js_json_utf16::encode(raw);
        let expected = serde_json::from_str::<crate::model::StreamChunk>(&host)?;
        assert_eq!(serde_json::to_value(chunks)?, serde_json::to_value([expected])?);
        Ok(())
    }

    #[test]
    fn ordinary_chunks_preserve_explicit_usage_nulls() -> serde_json::Result<()> {
        let raw = r#"{"type":"usage","usage":{"inputTokens":null}}"#;
        let decoded = crate::run_engine::turn::decode_chunk(raw);
        assert_eq!(
            serde_json::to_value(decoded)?,
            serde_json::json!({"type":"usage","usage":{"inputTokens":null}})
        );
        Ok(())
    }
}
