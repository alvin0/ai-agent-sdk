//! Keep the maintenance packet suspended while the installed observer settles.
use super::{Action, ProviderContext, Record, Replies, Run, SpanHandle, Stamp, WireFault, observation_fault};
use crate::run_engine::{
    Fault,
    observation::record::{Ended, Note},
    wire::encode,
};
use serde::Serialize;

pub(super) struct Pending {
    id: String,
    packet: String,
    borrow_provider: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Capture<'a> {
    maintenance_observation: &'a [Action],
    forget_spans: &'a [SpanHandle],
}

impl Run {
    pub(in crate::run_engine::session) fn open_compaction(
        &mut self,
        stamp: &Stamp,
        (id, hooks, name): (&str, Vec<Note>, String),
        packet: String,
    ) -> Result<String, WireFault> {
        if self.compaction.is_some() || self.paused() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let actions = self
            .wave
            .open_compaction((&mut self.observer, stamp), (hooks, name))
            .map_err(observation_fault)?;
        self.compaction = Some(Pending {
            id: id.into(),
            packet,
            borrow_provider: true,
        });
        self.publish_compaction(actions, Vec::new())
    }

    /// Lend the scope of the run to the summary call of a compaction that has its own events.
    pub(in crate::run_engine::session) fn lend_provider(
        &mut self,
        (id, hooks): (&str, Vec<Vec<Record>>),
        stamp: &Stamp,
        packet: String,
    ) -> Result<String, WireFault> {
        let actions = self.tell(hooks, stamp)?;
        self.compaction = Some(Pending {
            id: id.into(),
            packet,
            borrow_provider: true,
        });
        self.publish_compaction(actions, Vec::new())
    }

    pub(in crate::run_engine::session) fn close_compaction(
        &mut self,
        stamp: &Stamp,
        (id, ended): (&str, Ended),
        packet: String,
    ) -> Result<String, WireFault> {
        if self.compaction.is_some() || self.paused() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let actions = self
            .wave
            .close_compaction((&mut self.observer, stamp), ended)
            .map_err(observation_fault)?;
        self.compaction = Some(Pending {
            id: id.into(),
            packet,
            borrow_provider: false,
        });
        self.publish_compaction(actions, Vec::new())
    }

    pub(in crate::run_engine::session) fn resume_compaction(
        &mut self,
        id: &str,
        stamp: &Stamp,
        replies: Replies,
    ) -> Result<String, WireFault> {
        if self.compaction.as_ref().is_none_or(|pending| pending.id != id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (actions, forget) = self
            .wave
            .receive(&mut self.observer, replies, stamp)
            .map_err(observation_fault)?;
        self.publish_compaction(actions, forget)
    }

    fn publish_compaction(&mut self, actions: Vec<Action>, forget: Vec<SpanHandle>) -> Result<String, WireFault> {
        if !actions.is_empty() {
            return encode(&Capture {
                maintenance_observation: &actions,
                forget_spans: &forget,
            });
        }
        let Pending {
            mut packet,
            borrow_provider,
            ..
        } = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let provider = borrow_provider.then(|| self.provider()).transpose()?;
        if provider.is_some() || !forget.is_empty() {
            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct Extras<'a> {
                #[serde(skip_serializing_if = "Option::is_none")]
                provider_scope: Option<ProviderContext>,
                forget_spans: &'a [SpanHandle],
            }
            let extra = encode(&Extras {
                provider_scope: provider,
                forget_spans: &forget,
            })?;
            let fields = extra.get(1..).ok_or(WireFault::Run(Fault::CompletionKind))?;
            if packet.pop() != Some('}') {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            packet.push(',');
            packet.push_str(fields);
        }
        Ok(packet)
    }
}
