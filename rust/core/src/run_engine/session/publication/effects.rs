use crate::run_engine::{Effect, EffectId, ModelStage};
use serde::{Serialize, Serializer};

type Prompt<'a> = (SidebandEffect, &'a [std::sync::Arc<crate::model::Message>]);

pub(super) fn model_messages(effects: &[Effect]) -> Option<Prompt<'_>> {
    let (kind, id, stage, messages) = match effects {
        [Effect::Model { id, messages, stage }] => (ModelEffectKind::Model, id, stage, messages),
        [Effect::CheckpointModel { id, messages, stage }] => (ModelEffectKind::CheckpointModel, id, stage, messages),
        _ => return None,
    };
    Some((
        SidebandEffect {
            kind,
            id: *id,
            stage: *stage,
        },
        messages,
    ))
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum ModelEffectKind {
    Model,
    CheckpointModel,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct SidebandEffect {
    kind: ModelEffectKind,
    id: EffectId,
    #[serde(skip_serializing_if = "ModelStage::is_standard")]
    stage: ModelStage,
}

pub(super) struct Effects<'a> {
    pub(super) effects: &'a [Effect],
    pub(super) plan: Option<Plan>,
    pub(super) sideband: Option<SidebandEffect>,
}

impl Serialize for Effects<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Packet<T> {
            effects: T,
            #[serde(skip_serializing_if = "Option::is_none")]
            plan: Option<Plan>,
        }

        if let Some(sideband) = self.sideband {
            Packet {
                plan: self.plan,
                effects: [sideband],
            }
            .serialize(serializer)
        } else {
            Packet {
                plan: self.plan,
                effects: self.effects,
            }
            .serialize(serializer)
        }
    }
}

/// These are properties of the issued batch, independent of the identities
/// of the JS functions. In particular the commit receipt survives abort.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Plan {
    Commit,
    Cleanup,
    Adapter,
    Transport,
    AdapterOrTransport,
}

impl Plan {
    pub(super) fn select(
        effects: &[Effect],
        aborted: bool,
        host: Option<&super::super::commands::ModelHost>,
    ) -> Option<Self> {
        match effects {
            [Effect::MemoryStore { .. }] => Some(Self::Commit),
            [Effect::TerminalHook { .. }] if aborted => Some(Self::Cleanup),
            [Effect::Model { .. } | Effect::DispatchModel { .. }] => Self::model(host?),
            _ => None,
        }
    }

    fn model(host: &super::super::commands::ModelHost) -> Option<Self> {
        if host.accounting || host.native || host.report || host.policy || host.projected {
            return None;
        }
        // The adapter gets a direct call as it is. The transport checks it.
        match (host.observer, host.checked) {
            (true, true) => None,
            (true, false) => Some(Self::Adapter),
            (false, true) => Some(Self::Transport),
            (false, false) => Some(Self::AdapterOrTransport),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::super::commands::ModelHost, Plan};

    #[test]
    fn only_unaccounted_models_may_bypass_the_registry() {
        for mask in 0_u8..128 {
            let host = ModelHost {
                accounting: mask & 1 != 0,
                native: mask & 2 != 0,
                report: mask & 4 != 0,
                policy: mask & 8 != 0,
                observer: mask & 16 != 0,
                projected: mask & 32 != 0,
                checked: mask & 64 != 0,
            };
            let expected = match mask {
                0 => Some(Plan::AdapterOrTransport),
                16 => Some(Plan::Adapter),
                64 => Some(Plan::Transport),
                _ => None,
            };
            assert_eq!(Plan::model(&host), expected);
        }
    }
}
