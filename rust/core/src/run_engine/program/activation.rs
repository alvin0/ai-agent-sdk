//! Bind every child command to the parent capability that is still alive.
use super::{
    result,
    result::Publication,
    retained::{Definition, Limits, Store, Unavailable},
    work::{Call, Reply, Summary, Work},
};
use crate::run_engine::{
    EffectId, Fault, ToolId,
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
            return closed();
        };
        // Borrow the raw argument subtree until admission has checked its byte budget.
        let packet = crate::js_json_utf16::encode(packet);
        let request: Call<'_> = serde_json::from_str(&packet).map_err(WireFault::Input)?;
        parent.work.call(request)
    }

    pub(super) fn resume(&mut self, id: EffectId, packet: &str) -> Result<(String, bool), WireFault> {
        let reply: Reply = decode(packet)?;
        let Some(parent) = self.active.as_mut().filter(|parent| parent.id == id) else {
            return Ok((
                closed()?,
                matches!(reply.completion, super::child::Completion::Around { .. }),
            ));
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
            return unavailable("closed");
        };
        if let Some(error) = authority_error {
            parent.work.authority_failed(error);
            return unavailable("closed");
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

    pub(super) fn observed_status(&self, id: EffectId) -> crate::run_engine::report::Status {
        self.active
            .as_ref()
            .filter(|parent| parent.id == id)
            .map_or(crate::run_engine::report::Status::Error, |parent| {
                parent.work.observed_status()
            })
    }

    pub(super) fn active_trace(&self, id: EffectId) -> Option<(&str, &str, &str)> {
        self.active
            .as_ref()
            .filter(|parent| parent.id == id)?
            .work
            .active_trace()
    }

    pub(super) fn close(&mut self) {
        self.active.take();
        self.results.close();
    }

    fn parent(&mut self, id: EffectId) -> Option<&mut Parent> {
        self.active.as_mut().filter(|parent| parent.id == id)
    }
}

pub(in crate::run_engine) fn closed() -> Result<String, WireFault> {
    encode(&Publication::Rejected {
        ok: false,
        code: crate::agent_loop::program_constants::CLOSED,
        message: "the program port is closed".into(),
    })
}

pub(in crate::run_engine) fn unavailable(status: &str) -> Result<String, WireFault> {
    encode(&result::refused(
        crate::agent_loop::program_constants::RESULT_UNAVAILABLE.into(),
        format!("the retained result is {status}"),
    ))
}
