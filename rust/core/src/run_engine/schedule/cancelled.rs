//! Close each announced or queued tool call before an interrupted turn ends.
use super::{AgentRun, Fault, Pending, Phase, Step, ToolCall, ToolOutcome, announce_tool};
use crate::run_engine::protocol::ToolFailure;

impl AgentRun {
    pub(in crate::run_engine) fn abort_tools(&mut self, step: &mut Step) -> Result<(), Fault> {
        let (unfinished, unannounced) = match &mut self.phase {
            Phase::Tools(queue) => {
                let unfinished = self
                    .pending
                    .iter()
                    .filter_map(|pending| match pending {
                        Pending::Tool(_, call) => Some((call.clone(), true)),
                        _ => None,
                    })
                    .collect();
                (unfinished, std::mem::take(queue))
            }
            Phase::ScheduledTools(scheduled) => {
                let pending = scheduled
                    .post
                    .as_mut()
                    .into_iter()
                    .flat_map(|(post, _, _)| post.unfinished());
                let mut unfinished = pending.map(|row| (row.call, row.admitted)).collect::<Vec<_>>();
                unfinished.extend(
                    std::mem::take(&mut scheduled.calls)
                        .into_iter()
                        .map(|(slot, call)| (call, scheduled.started.contains(&slot))),
                );
                let unannounced = scheduled.queue.unannounced().collect();
                (unfinished, unannounced)
            }
            _ => return Ok(()),
        };
        for (call, admitted) in unfinished {
            self.cancel_tool(step, call, admitted)?;
        }
        for call in unannounced {
            announce_tool(step, &call, self.config.emit_events);
            self.cancel_tool(step, call, false)?;
        }
        Ok(())
    }

    fn cancel_tool(&mut self, step: &mut Step, call: ToolCall, admitted: bool) -> Result<(), Fault> {
        let result = ToolOutcome {
            error: Some(ToolFailure {
                code: "TOOL_ABORTED".into(),
                message: "the call was cancelled".into(),
            }),
            ..ToolOutcome::default()
        };
        let result = result.project(self.config.legacy_tool_errors)?;
        self.publish_tool_result(step, call, (result, (admitted, false)))
    }
}
