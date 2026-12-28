use super::{JsonMemory, JsonSession, Stamp, memory_storage::Storage};
use crate::model::Message;
use crate::run_engine::{
    Fault,
    history_log::WithQueue as HistorySnapshot,
    memory::{Seed, Snapshot as MemorySnapshot},
    wire::{WireFault, decode, encode},
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Store {
    seed: Seed,
    stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capture {
    message: Message,
    stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rewrite {
    originals: Vec<Message>,
    rewritten: Message,
    stamp: Stamp,
}

#[derive(Serialize)]
struct SessionState<'a> {
    history: HistorySnapshot<'a>,
    memory: Option<MemorySnapshot<'a>>,
    #[serde(rename = "memoryBindingId", skip_serializing_if = "Option::is_none")]
    memory_binding_id: Option<&'a str>,
}

impl JsonSession {
    pub fn attach_memory(&mut self, handle: &JsonMemory) -> Result<(), WireFault> {
        self.check_admission()?;
        if self.memory_policy.is_none() || matches!(self.memory, Some(Storage::Shared(_))) {
            return Err(WireFault::Run(Fault::InvalidMemory));
        }
        self.memory = Some(Storage::Shared(handle.clone()));
        Ok(())
    }

    fn encode_checkpoint(&self, state: &SessionState<'_>) -> Result<String, WireFault> {
        // Use the admitted byte tally as a capacity hint. Serializing a
        // single large row otherwise doubles the output on its closing quote.
        let capacity = self.log.encoded_capacity();
        if capacity < crate::run_engine::text::LARGE {
            return encode(state);
        }
        let mut data = Vec::with_capacity(capacity.saturating_add(4096));
        serde_json::to_writer(&mut data, state).map_err(WireFault::Output)?;
        let json = String::from_utf8(data).map_err(|_| WireFault::Run(Fault::HostFailure))?;
        Ok(crate::js_json_utf16::decode_with(json, true))
    }

    pub fn checkpoint(&self) -> Result<String, WireFault> {
        if let Some(storage) = &self.memory {
            return storage.read(|memory| {
                self.encode_checkpoint(&SessionState {
                    history: self.checkpoint_history(),
                    memory: Some(memory.snapshot()),
                    memory_binding_id: self.memory_binding.as_ref().map(|binding| binding.id.as_str()),
                })
            });
        }
        self.encode_checkpoint(&SessionState {
            history: self.checkpoint_history(),
            memory: None,
            memory_binding_id: self.memory_binding.as_ref().map(|binding| binding.id.as_str()),
        })
    }

    /// Export the final checkpoint before dropping the WASM-owned session.
    /// The leading flag provides unanswered status without decoding the journal.
    pub fn closed_checkpoint(&self) -> Result<String, WireFault> {
        if self.active.is_some() || self.compaction.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        self.detached_checkpoint()
    }

    // A view can detach while its team retains ownership of the member.
    pub(super) fn detached_checkpoint(&self) -> Result<String, WireFault> {
        let mut checkpoint = self.checkpoint()?;
        checkpoint.insert(0, if self.has_unanswered_input() { '1' } else { '0' });
        Ok(checkpoint)
    }

    pub fn memory_snapshot(&self) -> Result<String, WireFault> {
        self.memory
            .as_ref()
            .map_or_else(|| Ok("null".into()), |storage| storage.read(memory_snapshot))
    }

    pub fn memory_remember(&mut self, input: &str) -> Result<String, WireFault> {
        self.memory_mut()?.write(|memory| memory_remember(memory, input))
    }

    pub fn memory_forget(&mut self, id: &str) -> Result<bool, WireFault> {
        self.memory_mut()?
            .write(|memory| memory.forget(id).map_err(WireFault::Run))
    }

    pub fn memory_capture(&mut self, input: &str) -> Result<String, WireFault> {
        self.memory_mut()?.write(|memory| memory_capture(memory, input))
    }

    pub fn memory_rewrite(&mut self, input: &str) -> Result<(), WireFault> {
        self.memory_mut()?.write(|memory| memory_rewrite(memory, input))
    }

    pub fn memory_render(&self, max_chars: f64) -> Result<String, WireFault> {
        self.memory
            .as_ref()
            .ok_or(WireFault::Run(Fault::InvalidMemory))?
            .read(|memory| memory_render(memory, max_chars))
    }

    fn memory_mut(&mut self) -> Result<&mut Storage, WireFault> {
        self.memory.as_mut().ok_or(WireFault::Run(Fault::InvalidMemory))
    }
}

use crate::run_engine::memory::Memory;

impl JsonMemory {
    pub fn snapshot(&self) -> Result<String, WireFault> {
        self.read(memory_snapshot)
    }

    pub fn remember(&self, input: &str) -> Result<String, WireFault> {
        self.write(|memory| memory_remember(memory, input))
    }

    pub fn forget(&self, id: &str) -> Result<bool, WireFault> {
        self.write(|memory| memory.forget(id).map_err(WireFault::Run))
    }

    pub fn capture(&self, input: &str) -> Result<String, WireFault> {
        self.write(|memory| memory_capture(memory, input))
    }

    pub fn rewrite(&self, input: &str) -> Result<(), WireFault> {
        self.write(|memory| memory_rewrite(memory, input))
    }

    pub fn render(&self, max_chars: f64) -> Result<String, WireFault> {
        self.read(|memory| memory_render(memory, max_chars))
    }
}

fn memory_snapshot(memory: &Memory) -> Result<String, WireFault> {
    encode(&memory.snapshot())
}

fn memory_remember(memory: &mut Memory, input: &str) -> Result<String, WireFault> {
    let Store { seed, stamp } = decode(input)?;
    match memory.remember(seed, &stamp.at) {
        Ok(item) => encode(item),
        Err(Fault::MemoryCapacity { message }) => encode(&serde_json::json!({"rangeError":message})),
        Err(fault) => Err(WireFault::Run(fault)),
    }
}

fn memory_capture(memory: &mut Memory, input: &str) -> Result<String, WireFault> {
    let Capture { message, stamp } = decode(input)?;
    let stored = memory.capture_once(&message, &stamp.at).map_err(WireFault::Run)?;
    encode(&stored)
}

fn memory_rewrite(memory: &mut Memory, input: &str) -> Result<(), WireFault> {
    let Rewrite {
        originals,
        rewritten,
        stamp,
    } = decode(input)?;
    memory
        .rewrite_objective(&originals, &rewritten, &stamp.at)
        .map_err(WireFault::Run)
}

fn memory_render(memory: &Memory, max_chars: f64) -> Result<String, WireFault> {
    encode(&memory.render(max_chars).map_err(WireFault::Run)?)
}
