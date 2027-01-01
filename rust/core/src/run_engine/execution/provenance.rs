//! A tool may attach metadata to a successful local value. For a failure the
//! outermost interceptor gets the last word before the tool supplies a default.
use super::{ToolDeadline, ToolResult};
use crate::run_engine::{Completion, ToolOutcome, ToolSettlement, protocol::ToolSettlementOutcome};
use serde_json::{Map, Value};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

/// Whether a failed execution still needs its tool's provenance. The promise
/// of a wrapped body cannot decide this while an interceptor holds the result.
pub fn needs_failure_meta(failed: bool, supplied: bool, wrapped: bool) -> bool {
    failed && !supplied && !wrapped
}

pub(crate) type Author = Arc<dyn Fn(Option<&Value>, &Value) -> Option<Map<String, Value>> + Send + Sync>;

/// Synchronous metadata callback bound to one call's final arguments.
/// No metadata is attached by default. Each invocation owns its own argument snapshot.
#[derive(Clone)]
pub struct ToolMetadata {
    author: Author,
    args: Arc<Value>,
}

impl ToolMetadata {
    /// Bind an application callback to the authorized arguments of one tool.
    /// On failure the input value is absent, even when the tool returned null.
    pub fn new(
        args: Value,
        author: impl Fn(Option<&Value>, &Value) -> Option<Map<String, Value>> + Send + Sync + 'static,
    ) -> Self {
        Self::bind(args, Arc::new(author))
    }

    pub(crate) fn bind(args: Value, author: Author) -> Self {
        Self {
            author,
            args: Arc::new(args),
        }
    }

    fn author(&self, value: Option<&Value>) -> Option<Value> {
        catch_unwind(AssertUnwindSafe(|| (self.author)(value, &self.args)))
            .ok()
            .flatten()
            .map(Value::Object)
    }

    /// Attach success metadata before a local continuation returns to its wrapper.
    pub fn rendered(&self, result: &mut ToolResult) {
        if !result.is_error() {
            result.meta = self.author(result.value.as_ref());
        }
    }

    /// Resolve failures after the last wrapper, including one that never called its continuation.
    pub fn reviewed(&self, result: &mut ToolResult) {
        if needs_failure_meta(result.is_error(), result.meta.is_some(), false) {
            result.meta = self.author(None);
        }
    }

    fn ordinary(&self, result: &mut ToolOutcome) {
        if result.unshared.is_some() {
            return;
        }
        let failed = result.error.is_some() || result.facts != 0;
        if !failed {
            result.meta = self.author(result.value.as_ref());
        } else if needs_failure_meta(failed, result.meta.is_some(), false) {
            result.meta = self.author(None);
        }
        result.object_meta = result.meta.is_some();
    }

    /// Attach metadata on the immediate execution route, before validation and publication.
    pub fn completed(&self, reply: &mut Completion) {
        if let Completion::Tool { result, .. } = reply {
            self.ordinary(result);
        }
    }

    /// Apply a local timeout before resolving the default metadata. A pipeline
    /// deadline or a fatal exception does not produce a reviewable tool result.
    pub fn settled(&self, reply: &mut ToolSettlement, deadline: Option<ToolDeadline>) {
        match &mut reply.outcome {
            ToolSettlementOutcome::Result { result } => self.ordinary(result),
            ToolSettlementOutcome::TimedOut { .. } => {
                if let Some(limit) = deadline {
                    let mut result = limit.result();
                    self.ordinary(&mut result);
                    reply.outcome = result.into();
                }
            }
            _ => {}
        }
    }
}
