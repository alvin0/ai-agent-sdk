//! The same wait parser, report claims and wire projection as managed sessions.
use super::{
    super::{
        wait_input,
        wait_tools::{self, WaitEnd},
        waits::Compatibility,
    },
    Connected, ControlResult, Error, Moment, team,
};
use crate::interop::WaitGraph;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Target {
    Local(u32),
    Remote(super::super::resident::LinkId, bool),
}

/// A wait reservation. The host observes changes until the core returns a value.
pub struct Join {
    sender: u32,
    started: f64,
    budget: Option<f64>,
    targets: Vec<(String, Target)>,
    graph: Arc<Mutex<WaitGraph>>,
    address: Vec<u16>,
}

impl Join {
    pub(super) fn start(
        team: &mut Connected,
        sender: u32,
        (args, now): (&Value, Moment),
    ) -> Result<ControlResult, Error> {
        let request = wait_input::Input::parse(args, true).map_err(|e| Error::tool(e.message()))?;
        let budget = request
            .budget(
                f64::from(team.limits.min_wait_timeout_ms),
                team.limits.wait_timeout_ms.map(f64::from),
            )
            .map_err(|e| Error::tool(e.message()))?;
        let names = request
            .targets
            .ok_or_else(|| Error::tool(wait_input::Invalid::Targets.message()))?;
        let mut targets = Vec::new();
        let address: Vec<_> = team.local(sender)?.name.encode_utf16().collect();
        let mut graph = team.graph.lock().unwrap_or_else(|e| e.into_inner());
        for name in names {
            let slot = match team.peers.link_named(name) {
                Some(id) => Target::Remote(id, team.peers.busy(id)),
                None => Target::Local(team.lookup(name)?),
            };
            if graph.would_cycle(&address, &name.encode_utf16().collect::<Vec<_>>()) {
                return Err(Error::tool(team::coordination::CYCLE));
            }
            targets.push((name.to_owned(), slot));
        }
        for (name, _) in &targets {
            graph.hold(&address, &name.encode_utf16().collect::<Vec<_>>());
        }
        drop(graph);
        let wait = Self {
            graph: team.graph.clone(),
            address,
            sender,
            started: now.elapsed_ms,
            budget,
            targets,
        };
        Ok(match wait.poll(team, now)? {
            Some(result) => ControlResult::Ready(result),
            None => ControlResult::Wait(wait),
        })
    }

    /// The deadline, relative to the team clock. Absent for an unbounded wait.
    pub fn deadline(&self) -> Option<Duration> {
        self.budget
            .map(|budget| Duration::from_secs_f64((self.started + budget) / 1000.0))
    }

    /// Yield only when a supplied target or the timer changes the join outcome.
    pub fn poll(&self, team: &mut Connected, now: Moment) -> Result<Option<Value>, Error> {
        team.active()?;
        let mut waiting = false;
        for (_, target) in &self.targets {
            waiting |= match target {
                Target::Local(slot) => {
                    let m = team.local(*slot)?;
                    m.running || m.wake.is_some()
                }
                Target::Remote(id, _) => team.peers.busy(*id),
            };
        }
        let elapsed = now.elapsed_ms - self.started;
        if waiting && self.budget.is_none_or(|budget| elapsed < budget) {
            return Ok(None);
        }
        self.finish(team, now, waiting).map(Some)
    }

    fn finish(&self, team: &mut Connected, now: Moment, timed: bool) -> Result<Value, Error> {
        let mut metadata = Compatibility {
            names: self.targets.iter().map(|(name, _)| name.clone()).collect(),
            peers: Vec::new(),
            opened_at: self.started,
            timeout_ms: self.budget.filter(|_| timed),
        };
        let mut results = Vec::new();
        let mut agents = Vec::new();
        let count = u32::try_from(self.targets.len()).unwrap_or(u32::MAX);
        let limit = team::compact_results::budget(f64::from(count));
        for (name, target) in &self.targets {
            let slot = match target {
                Target::Remote(id, busy) => {
                    metadata.peers.push((id.number(), *busy));
                    results.extend(team.peers.peer_reports(
                        &metadata,
                        (super::MemberId(self.sender), limit),
                        &mut agents,
                    )?);
                    metadata.peers.clear();
                    continue;
                }
                Target::Local(slot) => *slot,
            };
            let member = team.member(slot)?;
            agents.push(member.view()?);
            if let Some(outcome) = &mut member.outcome {
                results.extend(
                    outcome
                        .take_report(self.sender, name, limit)
                        .map_err(|e| Error::host(e.to_string()))?,
                );
            }
        }

        wait_tools::complete(
            Some((metadata, agents, results)),
            Vec::new(),
            WaitEnd::timed(timed),
            now.elapsed_ms,
        )?
        .value
        .ok_or_else(|| Error::host("missing team wait result"))
    }
}

impl Drop for Join {
    fn drop(&mut self) {
        let mut graph = self.graph.lock().unwrap_or_else(|e| e.into_inner());
        for (name, _) in &self.targets {
            graph.release(&self.address, &name.encode_utf16().collect::<Vec<_>>());
        }
    }
}
