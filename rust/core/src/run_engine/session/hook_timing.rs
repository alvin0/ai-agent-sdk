//! Timers are issued only alongside a user hook effect.
use crate::run_engine::{Effect, EffectId, TerminalHook};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Clone, Copy, Deserialize)]
#[serde(try_from = "RawLimits")]
pub(super) struct Limits {
    timeout_ms: Option<u32>,
    teardown_ms: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawLimits {
    timeout_ms: Option<u32>,
    teardown_ms: Option<u64>,
}

impl TryFrom<RawLimits> for Limits {
    type Error = &'static str;

    fn try_from(raw: RawLimits) -> Result<Self, Self::Error> {
        let teardown_ms = raw.teardown_ms.unwrap_or(30_000);
        if raw.timeout_ms.is_some_and(|ms| !(1..=2_147_483_647).contains(&ms))
            || !(1..=9_007_199_254_740_991).contains(&teardown_ms)
        {
            return Err("invalid hook timing limits");
        }
        Ok(Self {
            timeout_ms: raw.timeout_ms,
            teardown_ms,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Timing {
    id: EffectId,
    pub(super) name: Cow<'static, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) timeout_ms: Option<u32>,
    pub(super) teardown_ms: u64,
}

impl Limits {
    pub(super) fn native(
        timeout: Option<std::time::Duration>,
        teardown: Option<std::time::Duration>,
    ) -> Result<Self, &'static str> {
        let timeout_ms = timeout.map(|d| u32::try_from(d.as_millis()).unwrap_or(u32::MAX));
        let teardown_ms = teardown.map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        RawLimits {
            timeout_ms,
            teardown_ms,
        }
        .try_into()
    }

    pub(super) fn for_effects(self, effects: &[Effect]) -> Option<Timing> {
        let [effect] = effects else { return None };
        let (id, name) = match effect {
            Effect::ResolveContext { id, request } => return Some(self.timing(*id, request.name.to_string())),
            Effect::BeforeStep { id, .. } => (id, "beforeStep"),
            Effect::RequestError { id, .. } => (id, "onRequestError"),
            Effect::CheckpointModel { id, .. } | Effect::CheckpointTool { id, .. } => (id, "checkpoint"),
            Effect::AfterToolBatch { id, .. } => (id, "afterToolBatch"),
            Effect::LifecycleAdmission { id, request, .. } if request.owns_turn_deadline() => (id, "beforeCompletion"),
            Effect::TerminalHook {
                id,
                hook: TerminalHook::BeforeCompletion,
                ..
            } => (id, "beforeCompletion"),
            Effect::TerminalHook {
                id,
                hook: TerminalHook::OnTurnEnd,
                ..
            } => (id, "onTurnEnd"),
            _ => return None,
        };
        Some(self.timing(*id, name))
    }

    fn timing(self, id: EffectId, name: impl Into<Cow<'static, str>>) -> Timing {
        Timing {
            id,
            name: name.into(),
            timeout_ms: self.timeout_ms,
            teardown_ms: self.teardown_ms,
        }
    }
}
