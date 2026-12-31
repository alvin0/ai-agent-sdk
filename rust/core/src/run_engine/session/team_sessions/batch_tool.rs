//! Route local spawn batches and joins without calling back into the host for each worker.
use super::{
    JsonSession, ManagedFault, MemberId, TeamRun,
    batch_input::{Dispatch, SpawnBatch},
    batch_refusals,
    controls::{self, LocalResult},
    coordinator::batch::BatchMember,
    wait_receipts::Receipts,
    wait_tools::WaitEnd,
    waits::Request,
    worker_setup::continuations::{Attempt, Continuation, Spawn},
};
use crate::run_engine::{
    EffectId, Fault, ToolOutcome,
    session::{Stamp, managed_queue::Status},
    wire::WireFault,
};
use crate::team::settlement_queue::{Report, Status as ReportStatus};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Batch {
    members: Vec<BatchMember>,
    workers: Vec<Worker>,
    guidance: Option<&'static str>,
}

#[derive(Serialize)]
struct Worker {
    target: String,
    status: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Default, Serialize)]
struct Coverage<'a> {
    completed: u32,
    failed: Vec<&'a str>,
    pending: Vec<&'a str>,
    deficit: Vec<&'a str>,
}

pub(super) fn perform(
    team: &mut TeamRun,
    (caller, session): (MemberId, &JsonSession),
    (id, arguments): (EffectId, &str),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let raw = match controls::read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => {
            return Ok(LocalResult::complete(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            }));
        }
    };
    let attempts = batch_refusals::attempted(team, &raw);
    let request = match SpawnBatch::parse(raw, u16::MAX) {
        Ok(request) => request,
        Err(error) => return Ok(LocalResult::complete(controls::invalid(&error.message()))),
    };
    admit(team, (caller, session), (id, request, attempts), stamp)
}

pub(super) fn admit(
    team: &mut TeamRun,
    (caller, session): (MemberId, &JsonSession),
    (id, request, attempts): (EffectId, SpawnBatch, Vec<batch_refusals::Attempt>),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let dispatch = request.dispatch;
    let (members, guidance) = match team.spawn_batch_from_model(session, request, stamp) {
        Ok(prepared) => prepared,
        Err(error @ (ManagedFault::Argument { .. } | ManagedFault::Roster { .. })) => {
            team.reject_batch(attempts, batch_refusals::reason(&error), stamp);
            return Ok(LocalResult::complete(controls::failure(
                "TOOL_FAILED",
                error.to_string(),
            )));
        }
        Err(error) => return Err(error),
    };
    let (mut batch, budget_ms) = prepare_batch(team, members, guidance)?;
    match dispatch {
        Dispatch::Push => team.register_push(&batch.members, None)?,
        Dispatch::Join => team.join_workers(&batch.targets(), true),
    }
    let ready = team.initially_ready_for(&batch);
    if !ready.is_empty() {
        let batch = Box::new(batch);
        let continuation = match dispatch {
            Dispatch::Push => Continuation::Push(batch),
            Dispatch::Join => Continuation::Join { batch, budget_ms },
        };
        return Ok(LocalResult::Prepare(Spawn {
            effect: id,
            ready,
            continuation,
        }));
    }
    batch.guidance = batch.guidance.or(team.take_setup_guidance()?);
    match dispatch {
        Dispatch::Push => Ok(LocalResult::complete(team.finish_batch(caller, batch, None)?)),
        Dispatch::Join => join_batch(
            team,
            batch,
            id,
            budget_ms.map(|budget| stamp.monotonic_ms + f64::from(budget)),
        ),
    }
}

fn join_batch(
    team: &TeamRun,
    batch: Batch,
    effect: EffectId,
    expires_at: Option<f64>,
) -> Result<LocalResult, ManagedFault> {
    let targets = batch.targets();
    let receipts = team.model_wait_receipts(&targets)?;
    Ok(LocalResult::Park(Request {
        receipts: Some(receipts),
        effect,
        targets,
        expires_at,
        compatibility: None,
        batch: Some(Box::new(batch)),
    }))
}

fn prepare_batch(
    team: &TeamRun,
    members: Vec<BatchMember>,
    guidance: Option<&'static str>,
) -> Result<(Batch, Option<u32>), ManagedFault> {
    let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let workers = members
        .iter()
        .map(|row| {
            if let Some((target, error)) = &row.refusal {
                return Ok(Worker {
                    target: target.clone(),
                    status: "failed",
                    warnings: Vec::new(),
                    error: Some(crate::team::compact_worker_error(error)),
                });
            }
            let (target, status, warnings) = managed.batch_status(row.member)?;
            Ok::<_, ManagedFault>(Worker {
                target,
                status: label(status),
                warnings,
                error: None,
            })
        })
        .collect::<Result<_, _>>()?;
    let batch = Batch {
        members,
        workers,
        guidance,
    };
    let budget_ms = managed.batch_wait_budget();
    Ok((batch, budget_ms))
}

fn label(status: Status) -> &'static str {
    match status {
        Status::Pending => "queued",
        Status::Running => "running",
        Status::Completed => "completed",
        Status::Failed => "failed",
        Status::Closed => "cancelled",
    }
}

type Joined = (WaitEnd, Receipts);

impl TeamRun {
    pub(super) fn cancel_batch(
        &mut self,
        caller: MemberId,
        mut batch: Batch,
        (receipts, stamp): (Receipts, &Stamp),
    ) -> Result<ToolOutcome, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let retiring = batch
            .members
            .iter()
            .zip(&mut batch.workers)
            .filter_map(|(row, worker)| {
                let queued = owner.queued(row.member);
                if !self.sessions.contains_key(&row.member) || !(queued || owner.timeline.awaits_admission(row.member))
                {
                    return None;
                }
                worker.status = "cancelled";
                Some(row.member)
            })
            .collect::<BTreeSet<_>>();
        self.close_unstarted_setups(retiring, stamp)?;
        self.finish_batch(caller, batch, Some((WaitEnd::Cancelled, receipts)))
    }

    pub(super) fn finish_batch(
        &mut self,
        caller: MemberId,
        batch: Batch,
        join: Option<Joined>,
    ) -> Result<ToolOutcome, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let captured = join.as_ref().map(|(_, receipts)| {
            receipts
                .saved()
                .map(|report| (report.worker.as_str(), report))
                .collect()
        });
        // The call owns a join only until it returns. Transfer its remaining
        // rows to the team with the exact evidence already captured, so a
        // reused member cannot overwrite a settled row.
        let mut retained = matches!(join, Some((WaitEnd::TimedOut | WaitEnd::Interrupted, _)))
            .then(|| Vec::with_capacity(batch.members.len()));
        let coverage = batch.coverage(managed, captured.as_ref(), retained.as_mut())?;
        if !coverage.pending.is_empty()
            && let Some(rows) = retained
        {
            self.register_push(&batch.members, Some(&rows))?;
        }
        if join.is_some() {
            self.join_workers(&batch.targets(), false);
        }
        let (flags, results) = match join {
            Some((end, receipts)) => (
                join_flags(end),
                self.finish_join(caller, (end, receipts), batch.members.len())?,
            ),
            None => (serde_json::Map::new(), Vec::new()),
        };
        let mut flags = flags;
        if let Some(guidance) = batch.guidance {
            flags.insert("guidance".into(), json!(guidance));
        }
        let input = json!({"workers":batch.workers,"coverage":coverage,"flags":Value::Object(flags),"results":results});
        let payload = crate::team::owned_batch_payload(&input).map_err(|fault| ManagedFault::Argument {
            code: "TEAM_BATCH_PAYLOAD_LIMIT",
            message: fault.message,
        })?;
        controls::rendered(payload)
    }

    fn finish_join(
        &mut self,
        caller: MemberId,
        (end, receipts): Joined,
        worker_count: usize,
    ) -> Result<Vec<Value>, ManagedFault> {
        if matches!(end, WaitEnd::Cancelled) {
            self.release_wait_reports(caller, Some(receipts));
            return Ok(Vec::new());
        }
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let count = u32::try_from(worker_count).unwrap_or(u32::MAX);
        let budget = crate::team::compact_results::budget(f64::from(count));
        receipts
            .reports()
            .filter_map(|report| managed.captured_report(caller, &report, budget).transpose())
            .collect()
    }
}

impl Batch {
    pub(super) fn targets(&self) -> Vec<MemberId> {
        self.members
            .iter()
            .filter(|row| row.refusal.is_none())
            .map(|row| row.member)
            .collect()
    }

    pub(super) fn set_guidance(&mut self, guidance: Option<&'static str>) {
        self.guidance = guidance;
    }

    pub(super) fn apply_setup(&mut self, mut attempts: BTreeMap<MemberId, Attempt>) {
        for (member, worker) in self.members.iter().zip(&mut self.workers) {
            match attempts.remove(&member.member) {
                Some(Attempt::Admitted) | None => (),
                Some(Attempt::Failed(error)) => {
                    worker.status = "failed";
                    worker.error = Some(crate::team::compact_worker_error(&error));
                }
                Some(Attempt::Cancelled) => worker.status = "cancelled",
            }
        }
    }

    fn coverage(
        &self,
        managed: &super::coordinator::Coordinator,
        captured: Option<&BTreeMap<&str, &Report>>,
        mut retained: Option<&mut Vec<(Status, bool)>>,
    ) -> Result<Coverage<'_>, ManagedFault> {
        let mut coverage = Coverage::default();
        for (row, worker) in self.members.iter().zip(&self.workers) {
            let (status, usable) = match captured.and_then(|saved| saved.get(worker.target.as_str())) {
                Some(report) => batch_report(report),
                // The team forgets a worker whose setup failed.
                None if worker.status == "failed" => (Status::Failed, false),
                None => managed.batch_coverage_status(row.member)?,
            };
            if let Some(rows) = &mut retained {
                rows.push((status, usable));
            }
            let key = row.coverage_id.as_str();
            match status {
                Status::Pending | Status::Running => coverage.pending.push(key),
                Status::Failed => {
                    coverage.failed.push(key);
                    coverage.deficit.push(key);
                }
                Status::Completed if usable => coverage.completed = coverage.completed.saturating_add(1),
                Status::Closed | Status::Completed => coverage.deficit.push(key),
            }
        }
        Ok(coverage)
    }
}

fn batch_report(report: &Report) -> (Status, bool) {
    match report.status {
        ReportStatus::Completed => (
            Status::Completed,
            report.structured.is_some() || !crate::provider_http::policy::js_trim(&report.text).is_empty(),
        ),
        ReportStatus::Failed | ReportStatus::Timeout => (Status::Failed, false),
        ReportStatus::Cancelled => (Status::Closed, false),
    }
}

fn join_flags(end: WaitEnd) -> serde_json::Map<String, Value> {
    let mut flags = serde_json::Map::new();
    if !matches!(end, WaitEnd::Cancelled) {
        flags.insert("timed_out".into(), json!(matches!(end, WaitEnd::TimedOut)));
    }
    match end {
        WaitEnd::Interrupted => flags.insert("interrupted".into(), json!(true)),
        WaitEnd::Cancelled => flags.insert("cancelled".into(), json!(true)),
        WaitEnd::Settled | WaitEnd::TimedOut => None,
    };
    flags
}
