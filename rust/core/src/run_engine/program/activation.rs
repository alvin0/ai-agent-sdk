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

pub(in crate::run_engine) struct Programs {
    results: std::sync::Arc<std::sync::Mutex<Store>>,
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
            results: std::sync::Arc::new(std::sync::Mutex::new(Store::new(limits, run_seed))),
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
        let mut store = self.results.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        parent.work.resume(reply, &mut store)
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
        let mut store = self.results.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        match store.load(&handle, (owner, source), at) {
            Ok(record) => encode(&Loaded { ok: true, record }),
            Err(cause) => {
                let (code, message) = unavailable(cause);
                encode(&result::refused(code.into(), message))
            }
        }
    }

    pub(super) fn release(&mut self, id: EffectId, handle: &str) -> Result<bool, WireFault> {
        let owner = self.parent(id).map(|parent| parent.owner);
        let mut store = self.results.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        Ok(owner.is_some_and(|owner| store.release(handle, owner)))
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
        if let Ok(mut store) = self.results.lock() {
            store.close();
        }
        self.active.take().map(|parent| parent.work.finish())
    }

    fn parent(&mut self, id: EffectId) -> Option<&mut Parent> {
        self.active.as_mut().filter(|parent| parent.id == id)
    }
}

pub(super) fn unavailable(cause: Unavailable) -> (&'static str, String) {
    let status = match cause {
        Unavailable::Closed => "closed",
        Unavailable::Unknown => "not available to this program",
        Unavailable::Expired => "expired",
        Unavailable::Stale => "stale",
    };
    (
        crate::agent_loop::program_constants::RESULT_UNAVAILABLE,
        format!("the retained result is {status}"),
    )
}

use super::work::native::{ChildTicket, ProgramStep};
use crate::code_mode::{CodeModeError, NestedLoadResult, Provenance};

/// Read authority for one program and its captured tool generations. Expires with the turn.
pub struct StoredResults {
    store: std::sync::Arc<std::sync::Mutex<Store>>,
    owner: ToolId,
    sources: std::collections::BTreeMap<String, Definition>,
    /// Call that owns this program, used for nested event provenance.
    pub parent: String,
}

impl StoredResults {
    pub(super) fn release(&self, handle: &str) -> bool {
        self.store
            .lock()
            .is_ok_and(|mut store| store.release(handle, self.owner))
    }

    /// Retrieve a retained result after checking owner, tool version and expiration time.
    pub fn load(&self, handle: &str, at: u64) -> Result<NestedLoadResult, CodeModeError> {
        let mut store = self.store.lock().map_err(|_| CodeModeError::internal())?;
        let definition = store.source_name(handle).and_then(|key| self.sources.get(key)).copied();
        let row = store.load(handle, (self.owner, definition), at).map_err(|reason| {
            let (code, message) = unavailable(reason);
            CodeModeError::new(code, message)
        })?;
        let p = &row.provenance;
        Ok(NestedLoadResult {
            value: serde_json::from_str(row.value.get()).map_err(|_| CodeModeError::internal())?,
            schema: row.schema.into(),
            provenance: Provenance {
                tool_name: p.tool_name.clone(),
                call_id: p.call_id.clone(),
                parent_call_id: p.parent_call_id.clone(),
                stored_at: p.stored_at,
            },
        })
    }
}

impl Programs {
    pub(in crate::run_engine) fn reader(&self, id: EffectId) -> Result<StoredResults, WireFault> {
        let parent = self
            .active
            .as_ref()
            .filter(|p| p.id == id)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(StoredResults {
            store: self.results.clone(),
            owner: parent.owner,
            sources: parent.work.sources(),
            parent: parent.work.parent_call().into(),
        })
    }

    pub(in crate::run_engine) fn native_start(
        &mut self,
        id: EffectId,
        name: String,
        call: (&serde_json::value::RawValue, bool),
    ) -> Result<ProgramStep, WireFault> {
        let parent = self.parent(id).ok_or(WireFault::Run(Fault::CompletionOrder))?;
        parent.work.request(name, call.0, call.1)
    }

    pub(in crate::run_engine) fn native_resume(
        &mut self,
        ticket: ChildTicket,
        receipt: (Option<crate::run_engine::Completion>, bool),
        at: u64,
    ) -> Result<ProgramStep, WireFault> {
        let parent = self
            .active
            .as_mut()
            .filter(|p| p.id == ticket.owner)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let reply = parent.work.receipt(ticket, receipt, at)?;
        let mut store = self.results.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        parent.work.resume(reply, &mut store)
    }
}
