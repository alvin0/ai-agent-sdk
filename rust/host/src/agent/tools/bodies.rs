//! Bodies of launched calls stay unpolled until the scheduler drives this group.
use super::{Error, PreparedTool, SlotId, ToolSettlement};
use crate::core::run_engine::execution::{LocalTool, ToolDeadline};
use std::task::{Context, Poll};

pub(super) enum Running {
    Local(PreparedTool),
    Wrapped(LocalTool),
}

impl Running {
    pub(super) fn poll(&mut self, slot: SlotId, cx: &mut Context<'_>) -> Poll<ToolSettlement> {
        match self {
            Self::Local(tool) => tool
                .body
                .as_mut()
                .poll(cx)
                .map(|value| ToolSettlement::settled(slot, Some(value))),
            Self::Wrapped(job) => job
                .as_mut()
                .poll(cx)
                .map(|result| ToolSettlement::executed(slot, result)),
        }
    }
}

/// The host arms the tool timer only when a backend polls local work.
/// Remote execution and recovery do not start or time a local tool.
pub(super) fn local(mut work: PreparedTool, deadline: Option<ToolDeadline>) -> LocalTool {
    Box::pin(async move {
        let Some(time) = deadline else {
            return PreparedTool::local_outcome(work.body.await);
        };
        tokio::select! {
            biased;
            ()=tokio::time::sleep(time.duration())=>time.elapsed_result(),
            value=work.body.as_mut()=>PreparedTool::local_outcome(value),
        }
    })
}

pub(super) fn launch(
    work: PreparedTool,
    deadline: Option<ToolDeadline>,
    layers: Option<Vec<crate::core::run_engine::execution::PolicyId>>,
    host: (&super::Resources, Option<&crate::ToolReview>),
) -> Result<(Running, Option<std::time::Duration>), Error> {
    let Some(layers) = layers else {
        return Ok((Running::Local(work), deadline.map(|d| d.duration())));
    };
    let (host, review) = host;
    let call = review.ok_or_else(|| Error::host("missing execution context"))?;
    let wrapped = crate::core::run_engine::execution::execution_chain(
        layers,
        call,
        |index, input, next| host.handlers.execution(index, input, next),
        local(work, deadline),
    )?;
    Ok((Running::Wrapped(wrapped), None))
}
