//! One attempt per SDK operation. Observers never own the outcome of a request.
use crate::{IntegrationOperation, IntegrationStatus, OperationEvidence};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::Instant,
};

#[derive(Clone, Default)]
pub(super) struct Observer(Option<Arc<dyn Fn(OperationEvidence) + Send + Sync>>);

pub(super) struct Scope {
    observer: Observer,
    ops: Vec<(IntegrationOperation, IntegrationOperation)>,
    started: Instant,
}

impl Observer {
    pub(super) fn new(callback: impl Fn(OperationEvidence) + Send + Sync + 'static) -> Self {
        Self(Some(Arc::new(callback)))
    }
    pub(super) fn scoped(&self, logger: Option<crate::observability::Logger>) -> Self {
        let Some(logger) = logger else { return self.clone() };
        let callback = self.clone();
        Self::new(move |event| {
            callback.record(Some(event.clone()));
            log(logger.clone(), &event);
        })
    }
    #[cfg(feature = "companion-a2a")]
    pub(super) fn server(&self, names: &[&str]) -> Scope {
        self.begin("a2a-server", names)
    }
    pub(super) fn begin(&self, family: &str, names: &[&str]) -> Scope {
        let mut scope = Scope {
            observer: self.clone(),
            ops: Vec::new(),
            started: Instant::now(),
        };
        if self.0.is_none() {
            return scope;
        }
        for name in names {
            let (Ok(id), Ok(attempt_id)) = (identifier(), identifier()) else {
                break;
            };
            let op = IntegrationOperation::new(family, *name, id);
            let attempt = op.attempt(attempt_id, 1);
            self.record(op.start().ok());
            self.record(attempt.start().ok());
            scope.ops.push((op, attempt));
        }
        scope
    }
    fn record(&self, event: Option<OperationEvidence>) {
        if let (Some(handler), Some(event)) = (&self.0, event) {
            let _observed = catch_unwind(AssertUnwindSafe(|| handler(event)));
        }
    }
}
impl Scope {
    #[cfg(feature = "companion-a2a")]
    pub(super) fn finish(mut self, status: IntegrationStatus) {
        self.end(
            status,
            (status == IntegrationStatus::Error).then_some("A2A_OPERATION_FAILED"),
        );
    }
    #[cfg(feature = "companion-mcp")]
    pub(super) fn complete(mut self, status: IntegrationStatus, code: Option<&str>) {
        self.end(status, code);
    }
    fn end(&mut self, status: IntegrationStatus, code: Option<&str>) {
        for (op, attempt) in std::mem::take(&mut self.ops) {
            for step in [attempt, op] {
                self.observer
                    .record(step.terminal(status, self.started.elapsed(), code).ok());
            }
        }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.end(IntegrationStatus::Aborted, None);
    }
}
fn log(mut logger: crate::observability::Logger, event: &OperationEvidence) {
    let (level, message) = event.log_entry();
    let Ok(serde_json::Value::Object(fields)) = serde_json::to_value(event) else {
        return;
    };
    for (key, value) in fields {
        logger = logger.field(key, value);
    }
    let _receipt = logger.log(level, message);
}

fn identifier() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(crate::core::io::uuid_bytes(bytes))
}
