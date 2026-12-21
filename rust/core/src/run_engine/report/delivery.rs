//! Terminal delivery evidence for a run or model call.
use crate::accounting::policy::{self, Boundary};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum DeliveryMode {
    #[default]
    Operational,
    Reliable,
    Audit,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum DeliveryBoundary {
    #[default]
    None,
    LocalDurable,
    RemoteAcknowledged,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Delivery {
    mode: DeliveryMode,
    required_boundary: DeliveryBoundary,
    reached_boundary: DeliveryBoundary,
    complete: bool,
    accepted_critical: u64,
    rejected_critical: u64,
    pending_critical: u64,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl From<Boundary> for DeliveryBoundary {
    fn from(boundary: Boundary) -> Self {
        match boundary {
            Boundary::None => Self::None,
            Boundary::LocalDurable => Self::LocalDurable,
            Boundary::RemoteAcknowledged => Self::RemoteAcknowledged,
        }
    }
}

impl From<DeliveryBoundary> for Boundary {
    fn from(boundary: DeliveryBoundary) -> Self {
        match boundary {
            DeliveryBoundary::None => Self::None,
            DeliveryBoundary::LocalDurable => Self::LocalDurable,
            DeliveryBoundary::RemoteAcknowledged => Self::RemoteAcknowledged,
        }
    }
}

impl Delivery {
    pub(in crate::run_engine) fn observed(mode: DeliveryMode) -> Self {
        let mut delivery = Self {
            mode,
            ..Self::disabled()
        };
        delivery.plan();
        delivery
    }

    pub(in crate::run_engine) fn with_requirement(mut self, required: DeliveryBoundary) -> Self {
        self.required_boundary = required;
        self.complete = self.rejected_critical == 0 && self.pending_critical == 0 && self.reached_boundary >= required;
        self
    }

    pub(in crate::run_engine) fn capture(&mut self, accepted: bool, reached: DeliveryBoundary) {
        if accepted {
            self.accepted_critical = self.accepted_critical.saturating_add(1);
            self.reached_boundary = self.reached_boundary.max(reached);
        } else {
            self.rejected_critical = self.rejected_critical.saturating_add(1);
        }
        self.plan();
    }

    pub(in crate::run_engine) fn absorb(&mut self, model: &Self) {
        self.accepted_critical = self.accepted_critical.saturating_add(model.accepted_critical);
        self.rejected_critical = self.rejected_critical.saturating_add(model.rejected_critical);
        self.pending_critical = self.pending_critical.saturating_add(model.pending_critical);
        self.reached_boundary = self.reached_boundary.max(model.reached_boundary);
        if let Some(error) = model.extra.get("lastFailure") {
            self.extra.insert("lastFailure".into(), error.clone());
        }
        self.plan();
    }

    pub(in crate::run_engine) fn failure(&mut self, safe_error: Value) {
        self.extra.insert("lastFailure".into(), safe_error);
    }

    pub(in crate::run_engine) const fn mode(&self) -> DeliveryMode {
        self.mode
    }

    pub(in crate::run_engine) fn with_pending(&self, pending: usize) -> Self {
        let mut updated = self.clone();
        updated.pending_critical = updated.pending_critical.saturating_add(pending as u64);
        updated.plan();
        updated
    }

    fn plan(&mut self) {
        // The policy uses the counts only to test whether either is nonzero.
        let plan = policy::delivery_plan(
            self.reached_boundary.into(),
            self.mode == DeliveryMode::Operational,
            f64::from(u8::from(self.rejected_critical != 0)),
            f64::from(u8::from(self.pending_critical != 0)),
        );
        self.required_boundary = plan.required.into();
        self.complete = plan.complete;
    }

    pub(super) fn detached_team(rejected_critical: u64) -> Self {
        Self {
            complete: false,
            rejected_critical,
            ..Self::disabled()
        }
    }

    pub(in crate::run_engine) fn disabled() -> Self {
        Self {
            mode: DeliveryMode::Operational,
            required_boundary: DeliveryBoundary::None,
            reached_boundary: DeliveryBoundary::None,
            complete: true,
            accepted_critical: 0,
            rejected_critical: 0,
            pending_critical: 0,
            extra: Map::new(),
        }
    }
}
