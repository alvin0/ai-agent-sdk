//! Bind every child command to the parent capability that is still alive.
use super::{
    closed::{self, cancelled, nothing_retained},
    result,
    retained::{Definition, Limits, Store, Unavailable},
    work::{Approval, Call, Ending, Reply, Summary, Work},
};
use crate::run_engine::{
    EffectId, Fault, ToolId,
    thrown::Thrown,
    wire::{WireFault, decode, encode},
};
use serde::{Deserialize, Serialize};

pub(super) struct Programs {
    results: Store,
    active: Option<Parent>,
}

struct Parent {
    id: EffectId,
    owner: ToolId,
    work: Work,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lookup {
    handle: String,
    source: Option<Definition>,
    authority_error: Option<u32>,
    at: u64,
}

#[derive(Serialize)]
struct Loaded<'a> {
    ok: bool,
    #[serde(flatten)]
    record: &'a super::retained::Value,
}

impl Programs {
    pub(super) fn new(limits: Limits, run_seed: String) -> Self {
        Self {
            results: Store::new(limits, run_seed),
            active: None,
        }
    }

    pub(super) fn activate(&mut self, id: EffectId, owner: ToolId, work: Work) -> Result<(), Fault> {
        if self.active.is_some() {
            return Err(Fault::AlreadyStarted);
        }
        self.active = Some(Parent { id, owner, work });
        Ok(())
    }

    pub(super) fn call(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        let Some(parent) = self.parent(id) else {
            return cancelled();
        };
        // Borrow the raw argument subtree until admission has checked its byte budget.
        let packet = crate::js_json_utf16::encode(packet);
        let request: Call<'_> = serde_json::from_str(&packet).map_err(WireFault::Input)?;
        parent.work.call(request)
    }

    pub(super) fn resume(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        let reply: Reply = decode(packet)?;
        let Some(parent) = self.active.as_mut().filter(|parent| parent.id == id) else {
            return closed::left(&reply);
        };
        parent.work.resume(reply, &mut self.results)
    }

    pub(super) fn load(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        let Lookup {
            handle,
            source,
            authority_error,
            at,
        } = decode(packet)?;
        let Some(parent) = self.parent(id) else {
            return nothing_retained();
        };
        if let Some(error) = authority_error {
            parent.work.authority_failed(error);
        }
        if parent.work.is_stopped() {
            return nothing_retained();
        }
        let owner = parent.owner;
        match self.results.load(&handle, (owner, source), at) {
            Ok(record) => encode(&Loaded { ok: true, record }),
            Err(cause) => {
                let status = match cause {
                    Unavailable::Closed => "closed",
                    Unavailable::Unknown => "not available to this program",
                    Unavailable::Expired => "expired",
                    Unavailable::Stale => "stale",
                };
                unavailable(status)
            }
        }
    }

    pub(super) fn release(&mut self, id: EffectId, handle: &str) -> Result<bool, WireFault> {
        Ok(self
            .parent(id)
            .map(|parent| parent.owner)
            .is_some_and(|owner| self.results.release(handle, owner)))
    }

    pub(super) fn finish(&mut self, id: EffectId) -> Result<Summary, Fault> {
        if self.active.as_ref().is_none_or(|parent| parent.id != id) {
            return Err(Fault::CompletionOrder);
        }
        let parent = self.active.take().ok_or(Fault::CompletionOrder)?;
        Ok(parent.work.finish())
    }

    pub(super) fn ending(&self, id: EffectId) -> Ending {
        self.active
            .as_ref()
            .filter(|parent| parent.id == id)
            .map_or(Ending::failed(None), |parent| parent.work.ending().clone())
    }

    pub(super) fn active_trace(&self, id: EffectId) -> Option<(&str, &str, &str)> {
        self.active
            .as_ref()
            .filter(|parent| parent.id == id)?
            .work
            .active_trace()
    }

    pub(super) fn take_approval(&mut self, id: EffectId) -> Approval {
        self.parent(id)
            .map_or_else(Approval::default, |parent| parent.work.approval.take())
    }

    /// The error of a child that ends the run, even if the run ends for another reason.
    pub(super) fn fatal(&self) -> Option<&Thrown> {
        self.active.as_ref()?.work.fatal()
    }

    /// Returns what a program did that the run stopped.
    pub(super) fn close(&mut self) -> Option<Summary> {
        self.results.close();
        self.active.take().map(|parent| parent.work.finish())
    }

    fn parent(&mut self, id: EffectId) -> Option<&mut Parent> {
        self.active.as_mut().filter(|parent| parent.id == id)
    }
}

fn unavailable(status: &str) -> Result<String, WireFault> {
    encode(&result::refused(
        crate::agent_loop::program_constants::RESULT_UNAVAILABLE.into(),
        format!("the retained result is {status}"),
    ))
}
