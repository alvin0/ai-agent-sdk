//! The caps that an application sets on the ledger of one run. They are off by
//! default. A run that needs more than a cap allows ends with an error.
use super::ModelRecord;
use serde::Deserialize;
use serde_json::Value;

/// About the size of the two records that a ledger keeps for an operation.
const OPERATION_BYTES: usize = 140;
/// Each run has a turn and a search for skills.
const RUN_OPERATIONS: usize = 2;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "Value")]
struct Cap(f64);

impl From<Value> for Cap {
    fn from(value: Value) -> Self {
        Self(value.as_f64().unwrap_or(f64::INFINITY))
    }
}

impl Default for Cap {
    fn default() -> Self {
        Self(f64::INFINITY)
    }
}

impl Cap {
    /// The number to report if `needed` is more than this cap allows.
    fn broken_by(self, needed: usize) -> Option<f64> {
        (needed as f64 > self.0).then_some(self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(in crate::run_engine) struct Caps {
    max_model_calls: Cap,
    max_attempts_per_call: Cap,
    max_tool_calls: Cap,
    max_serialized_bytes: Cap,
}

/// Per-run limits on retained operation records. Each omitted cap is unbounded.
#[derive(Clone, Copy, Debug, Default)]
pub struct LedgerLimits {
    /// Logical model calls including failed calls.
    pub max_model_calls: Option<u32>,
    /// Physical attempts per logical model call.
    pub max_attempts_per_call: Option<u32>,
    /// Recorded tool calls including failures.
    pub max_tool_calls: Option<u32>,
    /// Serialized ledger size in bytes.
    pub max_serialized_bytes: Option<u32>,
}

impl From<LedgerLimits> for Caps {
    fn from(limits: LedgerLimits) -> Self {
        let cap = |value: Option<u32>| value.map(|n| Cap(n.into())).unwrap_or_default();
        Self {
            max_model_calls: cap(limits.max_model_calls),
            max_attempts_per_call: cap(limits.max_attempts_per_call),
            max_tool_calls: cap(limits.max_tool_calls),
            max_serialized_bytes: cap(limits.max_serialized_bytes),
        }
    }
}

/// The cap on tool calls, for a program that makes its own calls.
#[derive(Clone, Copy)]
pub(in crate::run_engine) struct ToolCap {
    cap: Cap,
    used: usize,
}

impl ToolCap {
    pub(in crate::run_engine) fn refuses(self, more: u32) -> bool {
        let more = usize::try_from(more).unwrap_or(usize::MAX);
        self.cap.broken_by(self.used.saturating_add(more)).is_some()
    }
}

/// What one run has used of its caps.
#[derive(Default)]
pub(in crate::run_engine) struct Ledger {
    caps: Caps,
    tools: usize,
    pub(in crate::run_engine) unmatched_tools: Option<usize>,
    model_bytes: usize,
    refused: Option<String>,
    models: usize,
    failures: Vec<Failure>,
    turn_ended: bool,
}

/// A failed operation, for the errors of the report.
#[derive(Clone)]
pub(in crate::run_engine) struct Failure {
    /// How many model calls had ended before.
    pub(in crate::run_engine) after: usize,
    pub(in crate::run_engine) code: Option<String>,
    /// The turn had its end before.
    pub(in crate::run_engine) late: bool,
}

impl Ledger {
    pub(in crate::run_engine) fn new(caps: Option<Caps>) -> Self {
        Self {
            caps: caps.unwrap_or_default(),
            ..Self::default()
        }
    }

    pub(in crate::run_engine) const fn tool_cap(&self) -> ToolCap {
        ToolCap {
            cap: self.caps.max_tool_calls,
            used: self.tools,
        }
    }

    /// Count tool calls before they start. The run ends if this returns false.
    pub(in crate::run_engine) fn start_tools(&mut self, count: u32) -> bool {
        self.tools = self.tools.saturating_add(usize::try_from(count).unwrap_or(usize::MAX));
        if let Some(limit) = self.caps.max_tool_calls.broken_by(self.tools) {
            self.refused = Some(format!("run exceeded {limit} tool calls"));
        }
        self.refused.is_none()
    }

    /// Keep an error for the report. It names the code and never the message.
    pub(in crate::run_engine) fn fail(&mut self, code: Option<&str>) {
        self.failures.push(Failure {
            after: self.models,
            code: code.map(str::to_owned),
            late: self.turn_ended,
        });
    }

    pub(in crate::run_engine) fn end_turn(&mut self) {
        self.turn_ended = true;
    }

    pub(in crate::run_engine) fn failures(&self) -> &[Failure] {
        &self.failures
    }

    /// Errors from here on come behind this many model calls.
    pub(in crate::run_engine) fn pass_models(&mut self, count: usize) {
        self.models = count;
    }

    /// Count a finished model call. `earlier` calls came before it.
    pub(in crate::run_engine) fn finish_model(&mut self, earlier: usize, report: Option<&ModelRecord>) {
        self.models = earlier + 1;
        if let Some(limit) = self.caps.max_model_calls.broken_by(earlier + 1) {
            self.refused = Some(format!("run exceeded {limit} logical model calls"));
            return;
        }
        let Some(report) = report else { return };
        if let Some(limit) = self.caps.max_attempts_per_call.broken_by(report.attempts.len()) {
            let id = &report.model_call_id;
            self.refused = Some(format!("model call '{id}' exceeded {limit} attempts"));
        } else if self.caps.max_serialized_bytes.0.is_finite() {
            self.model_bytes += serde_json::to_vec(report).map_or(0, |bytes| bytes.len());
        }
    }

    /// Compare the size of the ledger with its cap. `operations` counts the
    /// hooks and the uses of the memory.
    pub(in crate::run_engine) fn check_size(&mut self, operations: u64) {
        let operations = usize::try_from(operations)
            .unwrap_or(usize::MAX)
            .saturating_add(RUN_OPERATIONS)
            .saturating_add(self.tools);
        let bytes = operations
            .saturating_mul(OPERATION_BYTES)
            .saturating_add(self.model_bytes);
        if let (None, Some(limit)) = (&self.refused, self.caps.max_serialized_bytes.broken_by(bytes)) {
            self.refused = Some(format!("run ledger exceeded {limit} serialized bytes"));
        }
    }

    pub(in crate::run_engine) fn take_refusal(&mut self) -> Option<String> {
        self.refused.take()
    }
}

#[cfg(test)]
mod tests {
    use super::Ledger;
    use serde_json::json;

    #[test]
    fn a_cap_refuses_only_what_exceeds_it() -> serde_json::Result<()> {
        let caps = json!({"maxToolCalls":2,"maxModelCalls":"auto","maxSerializedBytes":700,"later":1});
        let mut ledger = Ledger::new(serde_json::from_value(caps)?);
        assert!(ledger.start_tools(1) && !ledger.tool_cap().refuses(1) && ledger.start_tools(1));
        assert!(ledger.tool_cap().refuses(1));
        ledger.finish_model(9, None);
        ledger.check_size(1);
        assert_eq!(ledger.take_refusal(), None);
        ledger.check_size(2);
        assert_eq!(
            ledger.take_refusal().as_deref(),
            Some("run ledger exceeded 700 serialized bytes")
        );
        assert!(!ledger.start_tools(1));
        assert_eq!(ledger.take_refusal().as_deref(), Some("run exceeded 2 tool calls"));
        Ok(())
    }
}
