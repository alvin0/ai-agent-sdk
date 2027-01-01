//! Public waits and model joins own independent references to their dependencies.
use crate::{interop::WaitGraph, js_json_utf16::units, run_engine::agent::Error};
use std::sync::{Arc, Mutex, Weak};

/// A live wait between team members. Drop releases only this wait, including on cancellation.
/// A reservation never keeps a team, worker or model task alive.
#[must_use = "keep the reservation until the wait ends"]
#[derive(Debug)]
pub struct WaitReservation {
    graph: Weak<Mutex<WaitGraph>>,
    sender: Vec<u16>,
    targets: Vec<Vec<u16>>,
}

impl WaitReservation {
    pub(crate) fn begin<'a>(
        graph: &Arc<Mutex<WaitGraph>>,
        sender: &str,
        targets: impl IntoIterator<Item = &'a str>,
        projected: Option<&WaitGraph>,
    ) -> Option<Self> {
        let sender = units(sender);
        let targets = targets.into_iter().map(units).collect::<Vec<_>>();
        let mut held = graph.lock().unwrap_or_else(|e| e.into_inner());
        let check = projected.unwrap_or(&held);
        if targets.iter().any(|target| check.would_cycle(&sender, target)) {
            return None;
        }
        for target in &targets {
            held.hold(&sender, target);
        }
        Some(Self {
            graph: Arc::downgrade(graph),
            sender,
            targets,
        })
    }

    pub(crate) fn cycle() -> Error {
        Error::Tool {
            code: "TEAM_WAIT_CYCLE".into(),
            message: super::CYCLE.into(),
        }
    }
}

impl Drop for WaitReservation {
    fn drop(&mut self) {
        if let Some(graph) = self.graph.upgrade() {
            let mut held = graph.lock().unwrap_or_else(|e| e.into_inner());
            for target in &self.targets {
                held.release(&self.sender, target);
            }
        }
    }
}
