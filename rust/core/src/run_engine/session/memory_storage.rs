//! Memory can be shared by caller-owned sessions without copying records.
use crate::run_engine::{
    Fault,
    memory::{Config, Memory, Restored},
    wire::{WireFault, decode},
};
use serde::Deserialize;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct JsonMemory(Arc<Mutex<Memory>>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Initial {
    config: Config,
    at: String,
    restored: Option<Restored>,
    next_id: Option<f64>,
}

pub(super) fn initialize(config: &mut super::config::SessionConfig) -> Result<Option<Memory>, WireFault> {
    config
        .memory
        .take()
        .map(|config_memory| {
            let at = config.initialized_at.as_deref().ok_or(Fault::InvalidMemory)?;
            if let Some(snapshot) = config.restored_memory.take() {
                Memory::restore(config_memory, snapshot, at)
            } else {
                Memory::new(config_memory, at)
            }
        })
        .transpose()
        .map_err(WireFault::Run)
}

impl JsonMemory {
    pub fn new(input: &str) -> Result<Self, WireFault> {
        let Initial {
            config,
            at,
            restored,
            next_id,
        } = decode(input)?;
        let mut memory = match restored {
            Some(snapshot) => Memory::restore(config, snapshot, &at),
            None => Memory::new(config, &at),
        }
        .map_err(WireFault::Run)?;
        if let Some(next) = next_id {
            memory.retain_next_id(next).map_err(WireFault::Run)?;
        }
        Ok(Self(Arc::new(Mutex::new(memory))))
    }

    pub(super) fn read<T>(&self, operation: impl FnOnce(&Memory) -> Result<T, WireFault>) -> Result<T, WireFault> {
        let borrowed = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        operation(&borrowed)
    }

    pub(super) fn write<T>(&self, operation: impl FnOnce(&mut Memory) -> Result<T, WireFault>) -> Result<T, WireFault> {
        let mut borrowed = self.0.lock().map_err(|_| WireFault::Run(Fault::HostFailure))?;
        operation(&mut borrowed)
    }
}

pub(super) enum Storage {
    Owned(Box<Memory>),
    Shared(JsonMemory),
}

impl Storage {
    pub(super) fn read<T>(&self, operation: impl FnOnce(&Memory) -> Result<T, WireFault>) -> Result<T, WireFault> {
        match self {
            Self::Owned(local) => operation(local),
            Self::Shared(shared) => shared.read(operation),
        }
    }

    pub(super) fn write<T>(
        &mut self,
        operation: impl FnOnce(&mut Memory) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        match self {
            Self::Owned(local) => operation(local),
            Self::Shared(shared) => shared.write(operation),
        }
    }
}
