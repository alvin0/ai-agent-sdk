use super::{Fault, ManagedFault, MemberId, TeamRun, Tool, ToolOutcome, WireFault, failure, invalid, rendered};
pub(super) fn memory(
    team: &mut TeamRun,
    member: MemberId,
    (tool, arguments): (Tool, &str),
    at: &str,
) -> Result<ToolOutcome, ManagedFault> {
    let owner = team.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    if tool == Tool::MemoryNote && owner.memory.as_ref().is_some_and(|m| m.durable()) {
        return Ok(failure(
            "TEAM_MEMORY_FAILED",
            "team memory requires a store receipt".into(),
        ));
    }
    match owner.memory_tool(member, (tool, arguments), at) {
        Ok(crate::team::journal::Step::Ready(value)) => rendered(value),
        Ok(crate::team::journal::Step::Call { .. }) => Err(WireFault::Run(Fault::CompletionOrder).into()),
        Err(message) => Ok(invalid(message)),
    }
}
