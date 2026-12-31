//! Classify one provider chunk after checking its exact wire size.
use crate::{
    model::{KnownStreamChunk as Chunk, StreamChunk},
    protocol::{Admission, ChunkKind, StreamAdmission},
    run_engine::protocol::ModelFailure,
};
use serde::Deserialize;

const DEFAULT_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Limits {
    pub(in crate::run_engine) max_model_response_bytes: Option<u64>,
    pub(in crate::run_engine) max_model_stream_events: Option<u64>,
    pub(super) deadlines: Option<super::model_timers::Limits>,
}

impl Limits {
    pub(in crate::run_engine) fn timed(
        total: Option<std::time::Duration>,
        idle: Option<std::time::Duration>,
    ) -> Option<Self> {
        let deadlines = super::model_timers::Limits::from_durations(total, idle)?;
        Some(Self {
            deadlines: Some(deadlines),
            ..Self::default()
        })
    }

    pub(in crate::run_engine) fn valid(self) -> bool {
        self.deadlines.is_none_or(super::model_timers::Limits::valid)
            && [self.max_model_response_bytes, self.max_model_stream_events]
                .into_iter()
                .flatten()
                .all(|value| (1..=9_007_199_254_740_991).contains(&value))
    }

    fn response_bytes(self) -> u64 {
        self.max_model_response_bytes.unwrap_or(DEFAULT_RESPONSE_BYTES)
    }
}

#[derive(Debug)]
pub(super) struct AdmissionState {
    limits: Limits,
    tracker: StreamAdmission,
    failure: Option<ModelFailure>,
}

impl Default for AdmissionState {
    fn default() -> Self {
        Self::new(Limits::default())
    }
}

impl AdmissionState {
    pub(super) fn new(limits: Limits) -> Self {
        // Session admission bounds these integers to JavaScript's exact range.
        let to_number = |value: u64| value as f64;
        Self {
            limits,
            tracker: StreamAdmission::new(
                limits.max_model_stream_events.map_or(f64::INFINITY, to_number),
                to_number(limits.response_bytes()),
            ),
            failure: None,
        }
    }

    pub(super) fn charge(&mut self, bytes: usize) -> bool {
        let size = u32::try_from(bytes).map_or(f64::INFINITY, f64::from);
        match self.tracker.check(size) {
            Admission::Publish => true,
            Admission::Suppress => false,
            Admission::EventLimit => {
                let limit = self.limits.max_model_stream_events.unwrap_or_default();
                self.failure = Some(ModelFailure::response_limit(format!("{limit}-event")));
                false
            }
            Admission::ByteLimit => {
                let limit = self.limits.response_bytes();
                self.failure = Some(ModelFailure::response_limit(format!("{limit}-byte")));
                false
            }
            Admission::AfterFinish => {
                self.failure = Some(ModelFailure::after_finish());
                false
            }
        }
    }

    pub(super) fn observable(&mut self, chunk: &StreamChunk) -> bool {
        let (kind, index) = position(chunk);
        self.tracker.observe(kind, Some(index)) == Admission::Publish
    }

    pub(super) fn validate(&mut self, chunk: &StreamChunk) -> bool {
        match super::validation::validate(chunk, self.limits.max_model_stream_events) {
            Ok(()) => true,
            Err(message) => {
                self.failure = Some(ModelFailure::invalid_chunk(&message));
                false
            }
        }
    }

    pub(super) fn reject_timeout(&mut self, failure: ModelFailure) {
        self.failure.get_or_insert(failure);
    }

    pub(super) fn replace_with_teardown_error(&mut self, limit: String) {
        self.failure = Some(ModelFailure::local(
            "MODEL_TEARDOWN_TIMEOUT",
            format!(
                "model stream ignored cancellation for more than {limit}ms; the adapter operation may still be running"
            ),
        ));
    }

    /// Tell the failure in the words of the request that the stream answers.
    pub(super) fn describe(&mut self, words: impl FnOnce(ModelFailure) -> ModelFailure) {
        self.failure = self.failure.take().map(words);
    }

    pub(super) fn failure(&self) -> Option<&ModelFailure> {
        self.failure.as_ref()
    }

    pub(super) fn into_failure(self) -> Option<ModelFailure> {
        self.failure
    }
}

fn position_number(index: u64) -> f64 {
    serde_json::Number::from(index).as_f64().unwrap_or_default()
}

fn position(chunk: &StreamChunk) -> (ChunkKind, f64) {
    match chunk {
        StreamChunk::Known(
            Chunk::TextDelta { index, .. } | Chunk::ReasoningDelta { index, .. } | Chunk::ToolCallDelta { index, .. },
        ) => (ChunkKind::BlockDelta, position_number(*index)),
        StreamChunk::Known(Chunk::BlockEnd { index, .. }) => (ChunkKind::BlockEnd, position_number(*index)),
        StreamChunk::Known(Chunk::Finish { .. }) => (ChunkKind::Finish, 0.0),
        StreamChunk::Known(
            Chunk::BlockStart { .. } | Chunk::ImageDelta { .. } | Chunk::Usage { .. } | Chunk::UsageProgress { .. },
        )
        | StreamChunk::Extension { .. } => (ChunkKind::Other, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{AdmissionState, Limits};
    use crate::model::StreamChunk;

    #[test]
    fn suppressed_and_straggling_deltas_keep_their_limit_charge() -> serde_json::Result<()> {
        for bytes in [64, 128, 256] {
            let closed: StreamChunk =
                serde_json::from_str(r#"{"type":"block-end","index":0,"block":{"type":"text","text":"closed"}}"#)?;
            let delta: StreamChunk = serde_json::from_str(r#"{"type":"text-delta","index":0,"text":"unpublished"}"#)?;
            let mut gate = AdmissionState::new(Limits {
                max_model_response_bytes: Some(bytes),
                max_model_stream_events: Some(2),
                ..Limits::default()
            });
            let charge = usize::try_from(bytes / 2).unwrap_or_default();
            assert!(gate.charge(charge));
            assert!(gate.observable(&closed));
            assert!(gate.charge(charge));
            assert!(!gate.observable(&delta));
            assert!(gate.failure().is_none());
            assert!(!gate.charge(1));
            assert!(gate.failure().is_some_and(|failure| failure.message.contains("-event")));
        }
        Ok(())
    }
}
