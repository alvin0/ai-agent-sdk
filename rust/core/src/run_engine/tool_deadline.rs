use super::{ToolOutcome, protocol::ToolFailure};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(transparent)]
pub struct BodyDeadline(f64);

impl<'de> Deserialize<'de> for BodyDeadline {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(decoder)?;
        crate::tool::definition::timeout(value)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("invalid tool body timeout"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(transparent)]
pub(in crate::run_engine) struct PipelineDeadline(BodyDeadline);

impl PipelineDeadline {
    pub(super) fn timed(duration: std::time::Duration) -> Option<Self> {
        BodyDeadline::new(duration.as_secs_f64() * 1000.0).map(Self)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDeadline {
    milliseconds: BodyDeadline,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pipeline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    unref: bool,
}

impl ToolDeadline {
    pub(super) const fn pipeline(deadline: PipelineDeadline) -> Self {
        Self {
            milliseconds: deadline.0,
            pipeline: true,
            unref: false,
        }
    }

    pub(super) fn earlier(body: Option<BodyDeadline>, pipeline: Option<PipelineDeadline>) -> Option<Self> {
        let select_body = body.filter(|time| pipeline.is_none_or(|maximum| time.0 < maximum.0.0));
        select_body
            .map(|milliseconds| Self {
                milliseconds,
                pipeline: false,
                unref: false,
            })
            .or_else(|| {
                pipeline.map(|limit| Self {
                    milliseconds: limit.0,
                    pipeline: true,
                    unref: false,
                })
            })
    }

    // A fixed outer duration is an AbortSignal-style limit. Body deadlines
    // and pausable program clocks own a live timer until the call retires.
    pub(super) fn for_call(mut self, program: bool) -> Self {
        self.unref = self.pipeline && !program;
        self
    }

    pub(super) fn result(self) -> ToolOutcome {
        if self.pipeline {
            return Self::pipeline_outcome(true);
        }
        self.milliseconds.result()
    }

    pub(super) fn expired(
        self,
        meta: Option<serde_json::Value>,
        unshared: Option<Box<super::thrown::Thrown>>,
    ) -> ToolOutcome {
        let mut result = self.result();
        result.meta = meta;
        result.unshared = unshared;
        result
    }

    pub(super) fn pipeline_outcome(admitted: bool) -> ToolOutcome {
        ToolOutcome {
            admitted,
            error: Some(Self::pipeline_error()),
            ..ToolOutcome::default()
        }
    }

    pub(super) fn pipeline_error() -> ToolFailure {
        ToolFailure {
            extra: Default::default(),
            code: "TOOL_TIMEOUT".into(),
            message: "the tool exceeded its configured time limit".into(),
        }
    }
}

impl BodyDeadline {
    pub(super) fn new(ms: f64) -> Option<Self> {
        crate::tool::definition::timeout(ms).map(Self)
    }

    pub(super) fn result(self) -> ToolOutcome {
        ToolOutcome {
            error: Some(ToolFailure {
                extra: Default::default(),
                code: "TOOL_TIMEOUT".into(),
                message: format!("the tool exceeded its {}ms time limit", self.0),
            }),
            admitted: true,
            ..ToolOutcome::default()
        }
    }
}

impl ToolDeadline {
    /// Whether a nested wait for a person suspends this deadline.
    pub fn pauses_for_person(self) -> bool {
        self.pipeline
    }

    /// Maximum time that the host should wait for this body.
    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(self.milliseconds.0 / 1000.0)
    }
}

impl super::catalog::Registration {
    pub(super) fn pipeline(self, default: Option<PipelineDeadline>) -> Option<PipelineDeadline> {
        if self.awaits_person {
            self.timeout.map(PipelineDeadline)
        } else {
            default
        }
    }
}
