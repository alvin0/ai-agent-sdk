//! Complete team-local waits using the same compact result policy as public projections.
use super::{
    ManagedFault, MemberId, TeamRun, controls, coordinator::Coordinator, wait_receipts::Receipts, waits::Request,
};
use crate::run_engine::session::host_member_outcome::HostReport;
use crate::run_engine::{EffectId, Fault, ToolOutcome, wire::WireFault};
use serde_json::json;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) enum WaitEnd {
    Settled,
    TimedOut,
    Interrupted,
    Cancelled,
}

impl WaitEnd {
    pub(super) const fn timed(timed_out: bool) -> Self {
        if timed_out { Self::TimedOut } else { Self::Settled }
    }
}

impl TeamRun {
    /// Several calls of one reply can wait for a worker. Its report goes to the first of them.
    fn awaited_before(&self, sender: MemberId, effect: EffectId) -> BTreeSet<MemberId> {
        self.direct_controls
            .iter()
            .filter(|(earlier, (caller, _))| *caller == sender && **earlier < effect)
            .flat_map(|(_, (_, request))| request.targets.iter().copied())
            .collect()
    }

    pub(super) fn wait_result(
        &mut self,
        sender: MemberId,
        request: Request,
        (end, now): (WaitEnd, f64),
    ) -> Result<ToolOutcome, ManagedFault> {
        if let Some(batch) = request.batch {
            let receipts = request.receipts.ok_or(WireFault::Run(Fault::CompletionKind))?;
            return self.finish_batch(sender, *batch, Some((end, receipts)));
        }
        if matches!(end, WaitEnd::Cancelled) {
            return Err(WireFault::Run(Fault::CompletionKind).into());
        }
        let taken = self.awaited_before(sender, request.effect);
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let count = request
            .compatibility
            .as_ref()
            .map_or(request.targets.len(), |settings| settings.names.len());
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        let budget = crate::team::compact_results::budget(f64::from(count));
        let compatibility = request
            .compatibility
            .map(|settings| {
                let mut agents = managed
                    .wait_members(&request.targets)?
                    .into_iter()
                    .map(serde_json::to_value)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(WireFault::Output)?;
                let peers = managed.peers.peer_reports(&settings, (sender, budget), &mut agents)?;
                Ok::<_, ManagedFault>((settings, agents, peers))
            })
            .transpose()?;
        let mut explicit = Vec::new();
        for &target in &request.targets {
            if let HostReport::Available(report) = managed.take_recorded_report(sender, target, budget)? {
                let order = self.settlement_order.get(&target).copied().unwrap_or_default();
                explicit.push((order, report));
            }
        }
        if let Some(receipts) = request.receipts.filter(|_| compatibility.is_none()) {
            return lean_result(combine_receipts(managed, (sender, &taken), receipts, explicit)?, end);
        }
        let mut targets = request.targets;
        targets.sort_by_key(|member| self.settlement_order.get(member).copied().unwrap_or_default());
        let mut results = explicit.into_iter().map(|(_, report)| report).collect::<Vec<_>>();
        for target in targets {
            let claimed = (sender, target);
            let generation = managed.worker_generation(target).unwrap_or_default();
            if !managed.has_recorded_member(target)
                && !taken.contains(&target)
                && self.wait_claims.get(&claimed) != Some(&generation)
                && let Some(report) = managed.wait_report(sender, target, budget)?
            {
                self.wait_claims.insert(claimed, generation);
                results.push(report);
            }
        }
        complete(compatibility, results, end, now)
    }
}

type PublicWait = (
    super::waits::Compatibility,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
);

pub(super) fn complete(
    compatibility: Option<PublicWait>,
    mut results: Vec<serde_json::Value>,
    end: WaitEnd,
    now: f64,
) -> Result<ToolOutcome, ManagedFault> {
    let timed_out = matches!(end, WaitEnd::TimedOut);
    if let Some((compatibility, agents, mut peers)) = compatibility {
        peers.append(&mut results);
        let results = peers;
        let names = compatibility.names;
        let waited = compatibility
            .timeout_ms
            .unwrap_or_else(|| (now - compatibility.opened_at).max(0.0).round());
        render_compatibility(
            json!({
                "agents": agents, "results": results,
                "settled": matches!(end, WaitEnd::Settled).then_some(names),
                "timedOut": timed_out, "waitedMs": js_number(waited),
            }),
            end,
        )
    } else {
        lean_result(results, end)
    }
}

/// Write a whole number without a fraction, as JavaScript does.
pub(super) fn js_number(value: f64) -> serde_json::Value {
    value
        .to_string()
        .parse::<serde_json::Number>()
        .map_or(serde_json::Value::Null, serde_json::Value::Number)
}

fn render_compatibility(mut response: serde_json::Value, end: WaitEnd) -> Result<ToolOutcome, ManagedFault> {
    if matches!(end, WaitEnd::Interrupted)
        && let Some(fields) = response.as_object_mut()
    {
        fields.insert("interrupted".into(), json!(true));
    }
    controls::indented(response)
}

fn combine_receipts(
    owner: &mut Coordinator,
    (sender, taken): (MemberId, &BTreeSet<MemberId>),
    receipts: Receipts,
    mut explicit: Vec<(usize, serde_json::Value)>,
) -> Result<Vec<serde_json::Value>, ManagedFault> {
    let count = u32::try_from(receipts.report_count()).unwrap_or(u32::MAX);
    let budget = crate::team::compact_results::budget(f64::from(count));
    for (_, row) in &mut explicit {
        *row = crate::team::settlement_queue::lean_row(row);
    }
    for (order, report) in receipts.ordered_reports() {
        let goes_elsewhere = owner
            .address(&report.worker)
            .is_some_and(|worker| taken.contains(&worker));
        if !goes_elsewhere
            && !owner.has_recorded_report(report.id)
            && let Some(row) = owner.captured_report(sender, &report, budget)?
        {
            explicit.push((order, row));
        }
    }
    explicit.sort_by_key(|(order, _)| *order);
    Ok(explicit.into_iter().map(|(_, report)| report).collect())
}

fn lean_result(results: Vec<serde_json::Value>, end: WaitEnd) -> Result<ToolOutcome, ManagedFault> {
    let timed_out = matches!(end, WaitEnd::TimedOut);
    if matches!(end, WaitEnd::Interrupted) {
        controls::rendered(json!({"results":results,"timed_out":false,"interrupted":true}))
    } else {
        controls::rendered(json!({"results":results,"timed_out":timed_out}))
    }
}
