//! Complete team-local waits using the same compact result policy as public projections.
use super::{
    ManagedFault, MemberId, TeamRun, controls, coordinator::Coordinator, wait_receipts::Receipts, waits::Request,
};
use crate::run_engine::session::host_member_outcome::HostReport;
use crate::run_engine::{Fault, ToolOutcome, wire::WireFault};
use serde_json::json;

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
    pub(super) fn wait_result(
        &mut self,
        sender: MemberId,
        request: Request,
        (end, now): (WaitEnd, f64),
    ) -> Result<ToolOutcome, ManagedFault> {
        let timed_out = matches!(end, WaitEnd::TimedOut);
        if let Some(batch) = request.batch {
            let receipts = request.receipts.ok_or(WireFault::Run(Fault::CompletionKind))?;
            return self.finish_batch(sender, *batch, Some((end, receipts)));
        }
        if matches!(end, WaitEnd::Cancelled) {
            return Err(WireFault::Run(Fault::CompletionKind).into());
        }
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let count = u32::try_from(request.targets.len()).unwrap_or(u32::MAX);
        let budget = crate::team::compact_results::budget(f64::from(count));
        let compatibility = request
            .compatibility
            .map(|settings| {
                managed.wait_members(&request.targets).and_then(|(names, agents)| {
                    let names = serde_json::to_value(names).map_err(WireFault::Output)?;
                    let agents = serde_json::to_value(agents).map_err(WireFault::Output)?;
                    Ok((settings, names, agents))
                })
            })
            .transpose()?;
        let mut explicit = Vec::new();
        for &target in &request.targets {
            if let HostReport::Available(report) = managed.take_recorded_report(sender, target, budget)? {
                let order = self.settlement_order.get(&target).copied().unwrap_or_default();
                explicit.push((order, report));
            }
        }
        if let Some(receipts) = request.receipts {
            return lean_result(combine_receipts(managed, sender, receipts, explicit)?, end);
        }
        let mut targets = request.targets;
        targets.sort_by_key(|member| self.settlement_order.get(member).copied().unwrap_or_default());
        let mut results = explicit.into_iter().map(|(_, report)| report).collect::<Vec<_>>();
        for target in targets {
            let claimed = (sender, target);
            let generation = managed.worker_generation(target).unwrap_or_default();
            if !managed.has_recorded_member(target)
                && self.wait_claims.get(&claimed) != Some(&generation)
                && let Some(report) = managed.wait_report(sender, target, budget)?
            {
                self.wait_claims.insert(claimed, generation);
                results.push(report);
            }
        }
        if let Some((compatibility, names, agents)) = compatibility {
            let waited = compatibility
                .timeout_ms
                .unwrap_or_else(|| (now - compatibility.opened_at).max(0.0));
            render_compatibility(
                json!({
                    "agents": agents, "results": results,
                    "settled": (!timed_out).then_some(names), "timedOut": timed_out, "waitedMs": waited,
                }),
                end,
            )
        } else {
            lean_result(results, end)
        }
    }
}

fn render_compatibility(mut response: serde_json::Value, end: WaitEnd) -> Result<ToolOutcome, ManagedFault> {
    if matches!(end, WaitEnd::Interrupted)
        && let Some(fields) = response.as_object_mut()
    {
        fields.insert("interrupted".into(), json!(true));
    }
    controls::rendered(response)
}

fn combine_receipts(
    owner: &mut Coordinator,
    sender: MemberId,
    receipts: Receipts,
    mut explicit: Vec<(usize, serde_json::Value)>,
) -> Result<Vec<serde_json::Value>, ManagedFault> {
    let count = u32::try_from(receipts.report_count()).unwrap_or(u32::MAX);
    let budget = crate::team::compact_results::budget(f64::from(count));
    for (order, report) in receipts.ordered_reports() {
        if !owner.has_recorded_report(report.id)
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
