//! A callback sees the same terminal evidence as an estimator. A decision is
//! admitted through the existing model receipt, before tools can be dispatched.
use super::{
    AccountingFuture, Error, ModelCallPolicyDecision, ModelRequest, Packet, Receipts, Resume, RunAccountingPort,
    Session,
};
use crate::run_engine::session::commands::AccountingStop;

/// A model ledger callback in progress. Keep it alive across polls of the reader.
pub struct Settlement {
    receipt: Resume,
    pending: AccountingFuture<ModelCallPolicyDecision>,
}

impl Settlement {
    /// Wait for exactly one caller decision. An interrupted wait may be resumed.
    pub async fn wait(&mut self) -> Result<ModelCallPolicyDecision, Error> {
        self.pending.as_mut().await
    }
}

/// Direct-turn accounting never holds up a non-model receipt.
pub enum AccountingStep {
    /// No callback. Forward these completions as usual.
    Forward(Receipts),
    /// One logical call has settled and is waiting for its billing decision.
    Record(Box<Settlement>),
}

impl Session {
    /// Prepare the callback at the final read. The model request is retained only by the callback.
    pub fn accounting_step(
        &mut self,
        receipts: Receipts,
        port: &dyn RunAccountingPort,
        request: &mut Option<Box<ModelRequest>>,
    ) -> Result<AccountingStep, Error> {
        if receipts.model.is_none() || !Resume::final_read(&receipts.replies) {
            return Ok(AccountingStep::Forward(receipts));
        }
        let mut receipt = Resume::from(receipts);
        let active = self
            .state
            .active
            .as_mut()
            .ok_or_else(|| Error::host("inactive accounting turn"))?;
        receipt.bill(active)?;
        let record = receipt
            .model_report
            .as_ref()
            .ok_or_else(|| Error::host("missing model report"))?;
        let report = record.owned_call();
        let request = if self.state.config.usage_policy.is_some() {
            request.clone()
        } else {
            request.take()
        }
        .ok_or_else(|| Error::host("missing billing request"))?;
        Ok(AccountingStep::Record(Box::new(Settlement {
            receipt,
            pending: port.record_model_call(report, *request),
        })))
    }

    /// Consume a pending settlement. Reject a decision attributed to a different call.
    pub fn accounted(
        &mut self,
        settlement: Box<Settlement>,
        decision: ModelCallPolicyDecision,
        port: &dyn RunAccountingPort,
    ) -> Result<Packet, Error> {
        let mut input = settlement.receipt;
        let record = input
            .model_report
            .as_mut()
            .ok_or_else(|| Error::host("missing recorded model call"))?;
        record.accept(decision.report)?;
        input.accounting_stop =
            AccountingStop::select(decision.usage_required, decision.usage_unavailable).or_else(|| {
                port.usage_stop()
                    .and_then(|answer| AccountingStop::select(answer.usage_required, answer.usage_unavailable))
            });
        self.state.config.external_accounting = true;
        self.resume_input(input)
    }
}

impl Session {
    /// Interrupt a suspended decision without discarding the already billed provider evidence.
    pub fn stop_accounting(
        &mut self,
        now: super::Moment,
        reason: String,
        settlement: Box<Settlement>,
    ) -> Result<Packet, Error> {
        let report = settlement.receipt.model_report;
        self.stop_inner(now, reason, ((None, true), report))
    }
}
