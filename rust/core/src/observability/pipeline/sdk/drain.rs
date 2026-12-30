//! Registration, scheduling and delivery decisions for native observation buses.
use super::{CaptureReceipt, Queue, Result, Selection, Targets, invalid, valid_ack};
use crate::observability::{
    bus, bus_config, checkpoint_receipt,
    delivery::{DeliveryError, ExportAck, ObservationBoundary},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Whether a checkpoint requires durable delivery.
#[derive(Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryMode {
    /// Default. Capture without waiting for delivery.
    #[default]
    Operational,
    /// Wait for required exporters at critical checkpoints.
    Reliable,
    /// Require audited delivery of critical observations.
    Audit,
}

/// What to do when an exporter rejects a batch.
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ExportRequirement {
    /// Retain pending events for replay.
    Required,
    /// Settle failed explicit deliveries.
    BestEffort,
}

/// One validated destination of an observation.
#[derive(Clone, Serialize)]
pub struct Destination {
    /// Unique id, 1–64 safe identifier characters.
    pub id: String,
    /// Whether failure retains its pending entries.
    pub requirement: ExportRequirement,
    /// Strongest delivery guarantee requested by this registration.
    pub boundary: ObservationBoundary,
}

/// The result of draining one observation snapshot.
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlushResult {
    /// All targeted events were delivered with no failures.
    pub complete: bool,
    /// Events fully acknowledged during this flush.
    pub exported_events: u64,
    /// Remaining events in this snapshot.
    pub pending_events: u64,
    /// Cumulative refusals of critical observations.
    pub rejected_critical: u64,
    /// The export deadline elapsed.
    pub timed_out: bool,
    #[serde(skip_serializing)]
    required_complete: bool,
}

/// Completion of a checkpoint or an outstanding critical subset.
pub enum Checkpoint {
    /// No export is needed.
    Receipt(CaptureReceipt),
    /// Wait for these critical observations.
    Pending(Targets),
}

/// Next action for the background worker.
pub enum Step {
    /// No work until new arrivals.
    Idle,
    /// Sleep until the first paused sink may retry.
    Wake(f64),
    /// Deliver at most one background step.
    Deliver(Targets),
}

/// State local to a single delivery pass.
pub struct Pass {
    pub(super) targets: Targets,
    background: bool,
    before: u64,
    failures: Vec<String>,
    skipped: Vec<String>,
    progressed: bool,
}

impl Queue {
    /// Validate distinct ids and delivery capabilities before accepting work.
    pub fn configure(&mut self, mode: DeliveryMode, registrations: Vec<(Destination, bool)>) -> Result<()> {
        let mut seen = HashSet::new();
        let mode_text = json!(mode);
        let name = mode_text.as_str().ok_or_else(invalid)?;
        let mut durable = false;
        let mut sinks = Vec::new();
        for (sink, supported) in registrations {
            let id = &sink.id;
            bus_config::reserve(&mut seen, id).map_err(|e| DeliveryError::new(e.message))?;
            if !supported {
                let b = json!(sink.boundary);
                return Err(DeliveryError::new(format!(
                    "observation exporter {id} does not support {}",
                    b.as_str().ok_or_else(invalid)?
                )));
            }
            let required = sink.requirement == ExportRequirement::Required;
            bus_config::requirement(name, required).map_err(|e| DeliveryError::new(e.message))?;
            durable |= required && sink.boundary != ObservationBoundary::None;
            sinks.push(sink);
        }
        bus_config::durability(name, durable).map_err(|e| DeliveryError::new(e.message))?;
        self.mode = mode;
        self.sinks = sinks;
        self.diagnostics = true;
        Ok(())
    }

    pub(super) fn ids(&self) -> Vec<&str> {
        self.sinks.iter().map(|s| s.id.as_str()).collect()
    }

    /// Collect the exact critical subset belonging to this run and checkpoint.
    pub fn checkpoint(&mut self, receipt: &CaptureReceipt) -> Result<Checkpoint> {
        let reply = self.command("checkpoint", json!({"receipt":receipt,"mode":self.mode}))?;
        match reply.get("targets") {
            Some(t) => Ok(Checkpoint::Pending(Targets(t.clone()))),
            None => Ok(Checkpoint::Receipt(serde_json::from_value(
                reply.get("receipt").cloned().ok_or_else(invalid)?,
            )?)),
        }
    }

    /// Mark a checkpoint durable only if no required delivery remains outstanding.
    pub fn receipt(&self, id: &str, report: FlushResult) -> Result<CaptureReceipt> {
        let required = self
            .sinks
            .iter()
            .filter(|s| s.requirement == ExportRequirement::Required);
        let boundary = bus::required_boundary(&json!(required.map(|s| s.boundary).collect::<Vec<_>>()));
        let answer = checkpoint_receipt(id, boundary.as_str().filter(|_| report.required_complete));
        Ok(serde_json::from_value(answer)?)
    }

    /// Apply pacing, pressure and the per-step limit shared with the binding.
    pub fn step(&mut self, now: f64, force: bool) -> Result<Step> {
        if self.bus.closing {
            return Ok(Step::Idle);
        }
        let packet = json!({"exporters":self.sinks,"now":now,"force":force});
        if self.command("backlog", packet.clone())? == true {
            let ids = self.command("step", packet)?;
            if !ids.is_null() {
                return Ok(Step::Deliver(Targets(ids)));
            }
        }
        let wake = self.command("wake", json!({"ids":self.ids(),"now":now}))?;
        Ok(wake
            .as_f64()
            .map_or(Step::Idle, |at| Step::Wake((at - now).max(0.) + 1.)))
    }

    /// Begin a serialized pass and remember the initial delivery count.
    pub fn begin(&mut self, targets: Targets, background: bool) -> Result<Pass> {
        let before = self.command("before", Value::Null)?.as_u64().ok_or_else(invalid)?;
        Ok(Pass {
            targets,
            background,
            before,
            failures: Vec::new(),
            skipped: Vec::new(),
            progressed: false,
        })
    }

    /// Skip paused sinks in the background, shedding best-effort work under pressure.
    pub fn skip(&mut self, pass: &mut Pass, sink: &Destination, now: f64) -> Result<bool> {
        if !pass.background {
            return Ok(false);
        }
        let pace = self.command("pacing", json!({"id":sink.id,"now":now}))?;
        if pace.get("paused") != Some(&Value::Bool(true)) {
            return Ok(false);
        }
        pass.skipped.push(sink.id.clone());
        if sink.requirement == ExportRequirement::BestEffort
            && pace.get("down") == Some(&Value::Bool(true))
            && self.command("pressure", Value::Null)? == true
        {
            self.command("shed", json!({"id":sink.id,"targets":pass.targets.0}))?;
        }
        Ok(true)
    }

    /// Retire valid acknowledged ids. Return false to stop this sink's current pass.
    pub fn acknowledge(
        &mut self,
        pass: &mut Pass,
        job: &Selection,
        (reply, at): (Option<ExportAck>, String),
    ) -> Result<bool> {
        let Some(reply) = reply.filter(|r| valid_ack(&job.batch, r)) else {
            return Ok(false);
        };
        let accepted = reply.accepted_event_ids;
        let keys = job
            .keys
            .iter()
            .zip(&job.batch.events)
            .filter_map(|(key, event)| accepted.contains(&event.event_id).then_some(key))
            .collect::<Vec<_>>();
        if !keys.is_empty() {
            self.command("ack", json!({"keys":keys,"id":job.sink.id,"at":at}))?;
            pass.progressed = true;
        }
        Ok(keys.len() == job.keys.len())
    }

    /// Apply retention and the tentative-failure policy. True requests a diagnostic.
    pub fn fail(&mut self, pass: &mut Pass, job: Selection, now: f64) -> Result<bool> {
        let sink = job.sink;
        pass.failures.push(sink.id.clone());
        let pace = self.command("pacing", json!({"id":sink.id,"now":now}))?;
        let tentative = pace.get("tentative") == Some(&Value::Bool(true));
        let action = crate::delivery::delivery_failure_action(
            sink.requirement == ExportRequirement::BestEffort,
            pass.background,
            tentative,
        );
        if action.settle || (action.when_pressured && self.command("pressure", Value::Null)? == true) {
            self.command("settle", json!({"id":sink.id,"keys":job.keys}))?;
        }
        if !action.record {
            return Ok(false);
        }
        self.failure(&sink)?;
        Ok(self.diagnostics && self.command("reserveFailure", json!(sink.id))? == true)
    }

    /// Account for a sink failure, including a failed shutdown.
    pub fn failure(&mut self, sink: &Destination) -> Result<()> {
        self.command(
            "failure",
            json!({"kind":"exporter","requirement":sink.requirement,
            "error":{"type":"Error","message":"Observation exporter failed"}}),
        )?;
        Ok(())
    }

    /// Capture a protected failure record once per exporter.
    pub fn diagnostic(&mut self, sink: &Destination, p: super::LogPoint) -> Result<()> {
        self.command(
            "publishFailure",
            json!({"id":p.id,"sequence":p.sequence,"key":sink.id,
            "at":p.moment.at,"clock":p.moment.elapsed_ms,"direct":true,"ids":self.ids(),
            "correlation":{"traceId":p.trace_id,"spanId":p.span_id,"runId":"observer","parentSpanId":null},
            "resource":{"sdkName":"ai-agent-sdk","sdkVersion":env!("CARGO_PKG_VERSION"),"runtime":"unknown"},
            "error":{"type":"Error","message":"Observation exporter failed"}}),
        )?;
        Ok(())
    }

    /// Apply backoff and compute pending and exported counts for the original snapshot.
    pub fn finish(&mut self, pass: Pass, now: f64, timed_out: bool) -> Result<FlushResult> {
        self.command("pause", json!({"failures":pass.failures,"now":now}))?;
        if timed_out && !pass.background {
            self.command(
                "failure",
                json!({"kind":"timeout",
                "error":{"type":"TimeoutError","message":"observation deadline exceeded"}}),
            )?;
        }
        let required = self
            .sinks
            .iter()
            .filter(|s| s.requirement == ExportRequirement::Required)
            .map(|s| s.id.clone())
            .collect::<Vec<_>>();
        let reply = self.command(
            "outcome",
            json!({
                "failed":!pass.failures.is_empty(),"timedOut":timed_out,"progressed":pass.progressed,
                "before":pass.before,"targets":pass.targets.0,"required":required,"skipped":pass.skipped
            }),
        )?;
        Ok(serde_json::from_value(reply)?)
    }
}

impl Pass {
    /// Explicit delivery has priority before every background batch.
    pub fn yield_to(&self, waiting: bool) -> bool {
        self.background && waiting
    }
}
