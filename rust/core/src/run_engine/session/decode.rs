//! Measure provider chunk bytes directly from the one incoming JSON packet.
use super::{ModelTiming, Resume, Stamp, commands::AccountingStop};
use crate::{
    js_json_utf16,
    run_engine::{Completion, EffectId, report::ModelRecord, wire::WireFault},
};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Model,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Envelope<T> {
    replies: Vec<T>,
    background: Option<crate::run_engine::lifecycle_hooks::dispatch::Background>,
    stamp: Stamp,
    model_report: Option<ModelRecord>,
    accounting_stop: Option<AccountingStop>,
    model_timing: Option<ModelTiming>,
    provider_sequence: Option<crate::run_engine::observation::LeaseReceipt>,
}

impl<T> Envelope<T> {
    fn complete(self, convert: impl Fn(T) -> Completion) -> Resume {
        Resume {
            registry_changed: false,
            background: self.background,
            replies: self.replies.into_iter().map(convert).collect(),
            stamp: self.stamp,
            model_report: self.model_report,
            accounting_stop: self.accounting_stop,
            model_timing: self.model_timing,
            provider_sequence: self.provider_sequence,
            observation: None,
            estimated_usage: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum CatalogKind {
    ModelCatalogCaptured,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    #[serde(rename = "kind")]
    _kind: CatalogKind,
    id: EffectId,
    snapshot: crate::run_engine::model_catalog::Snapshot,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model<'a> {
    #[serde(rename = "kind")]
    _kind: Kind,
    id: EffectId,
    #[serde(borrow)]
    chunks: Vec<&'a RawValue>,
    eof: bool,
    wait: Option<crate::run_engine::turn::ReadReceipt>,
}

#[derive(Clone, Copy)]
pub(super) enum Expected {
    Model,
    Catalog,
    Other,
}

impl super::JsonSession {
    pub(super) fn expected(&self) -> Expected {
        use crate::run_engine::Pending;
        match self.active.as_ref().map(|active| active.run.pending.as_slice()) {
            Some([Pending::CaptureCatalog(_)]) => Expected::Catalog,
            Some([Pending::Model(_) | Pending::CloseModel(_)]) => Expected::Model,
            _ => Expected::Other,
        }
    }
}

pub(super) fn resume(input: &str, expected: Expected) -> Result<Resume, WireFault> {
    protected_resume(&js_json_utf16::encode(input), expected)
}

pub(super) fn protected_resume(input: &str, expected: Expected) -> Result<Resume, WireFault> {
    if matches!(expected, Expected::Model)
        && let Ok(envelope) = serde_json::from_str::<Envelope<Model<'_>>>(input)
    {
        return Ok(envelope.complete(model));
    }
    // A captured program catalog includes entire schemas. The standard
    // internally tagged enum buffers them into serde Content first. The
    // pending effect selects a decoder, never bypassing receipt validation.
    if matches!(expected, Expected::Catalog)
        && let Ok(envelope) = serde_json::from_str::<Envelope<Catalog>>(input)
    {
        return Ok(envelope.complete(|reply| Completion::ModelCatalogCaptured {
            id: reply.id,
            snapshot: reply.snapshot,
        }));
    }
    serde_json::from_str(input).map_err(WireFault::Input)
}

pub(in crate::run_engine) fn batch(input: &str, model_pending: bool) -> Result<Vec<Completion>, WireFault> {
    protected_batch(&js_json_utf16::encode(input), model_pending)
}

pub(super) fn protected_batch(input: &str, model_pending: bool) -> Result<Vec<Completion>, WireFault> {
    if model_pending && let Ok(replies) = serde_json::from_str::<Vec<Model<'_>>>(input) {
        return Ok(replies.into_iter().map(model).collect());
    }
    serde_json::from_str(input).map_err(WireFault::Input)
}

fn model(
    Model {
        _kind: _,
        id,
        chunks,
        eof,
        wait,
    }: Model<'_>,
) -> Completion {
    model_chunks(id, chunks, eof, wait)
}

pub(super) fn model_chunks(
    id: EffectId,
    chunks: Vec<&RawValue>,
    eof: bool,
    wait: Option<crate::run_engine::turn::ReadReceipt>,
) -> Completion {
    let mut sizes = Vec::with_capacity(chunks.len());
    let mut decoded = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let raw = chunk.get();
        decoded.push(crate::run_engine::turn::decode_chunk(raw));
        let size = if raw.contains(js_json_utf16::MARKER) {
            js_json_utf16::decode_with(raw.to_owned(), false).len()
        } else {
            raw.len()
        };
        sizes.push(size);
    }
    Completion::Model {
        id,
        chunks: decoded,
        eof,
        sizes,
        wait,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_hint_preserves_order_independence_and_strict_fields() -> Result<(), WireFault> {
        let row = r#"{"kind":"modelCatalogCaptured","id":8,"snapshot":{"paired":true,"tools":[],"programFacts":[]}}"#;
        let canonical = format!(r#"{{"replies":[{row}],"stamp":{{"at":"now","monotonicMs":0}}}}"#);
        for expected in [Expected::Catalog, Expected::Other] {
            for packet in [
                canonical.clone(),
                canonical.replace(
                    r#""kind":"modelCatalogCaptured","id":8"#,
                    r#""id":8,"kind":"modelCatalogCaptured""#,
                ),
            ] {
                let receipt = resume(&packet, expected)?;
                assert!(matches!(receipt.replies.as_slice(),
                    [Completion::ModelCatalogCaptured {id: EffectId(8), snapshot}] if snapshot.paired
                ));
                let extra = packet.replace("true", r#"true,"extra":1"#);
                let negative = packet.replace(r#""id":8"#, r#""id":-1"#);
                assert!(resume(&extra, expected).is_err());
                assert!(resume(&negative, expected).is_err());
            }
        }
        Ok(())
    }
}
