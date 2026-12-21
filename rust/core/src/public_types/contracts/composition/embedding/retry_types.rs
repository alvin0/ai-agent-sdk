//! Core contract schema for `composition/embedding/retry-types.ts`.

use crate::public_types::contracts::contract::retry_policy::ResolvedRetryPolicy;
use crate::public_types::contracts::embedding::request::EmbeddingBatchRequest;
use crate::public_types::contracts::embedding::result::EmbeddingBatchResult;
use crate::public_types::contracts::embedding::result::EmbeddingVector;
use crate::public_types::contracts::embedding::result::EmbeddingWarning;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::observation::usage::DispatchState;
use crate::public_types::*;
schema_ref!(host EmbeddingError => "EmbeddingError");

literals! {
    internal inline BatchStatePendingPhaseValue {
        Pending => "pending",
    }
}

record! {
    internal inline data BatchStatePendingShape {
        readonly phase: BatchStatePendingPhaseValue => "phase";
    }
}

literals! {
    internal inline BatchStateInFlightPhaseValue {
        InFlight => "in-flight",
    }
}

record! {
    internal inline data BatchStateInFlightShape {
        readonly phase: BatchStateInFlightPhaseValue => "phase";
        readonly attempt: f64 => "attempt";
    }
}

literals! {
    internal inline BatchStateSucceededPhaseValue {
        Succeeded => "succeeded",
    }
}

record! {
    internal inline data BatchStateSucceededShape {
        readonly phase: BatchStateSucceededPhaseValue => "phase";
        readonly vectors: ReadonlyArray<EmbeddingVector> => "vectors";
    }
}

literals! {
    internal inline BatchStateFailedPhaseValue {
        Failed => "failed",
    }
}

record! {
    internal inline host BatchStateFailedShape {
        readonly phase: BatchStateFailedPhaseValue => "phase";
        readonly error: EmbeddingError => "error";
        readonly retryable: bool => "retryable";
        readonly dispatch: DispatchState => "dispatch";
    }
}

union! {
    exported named host BatchState {
        Pending(Box<BatchStatePendingShape>),
        InFlight(Box<BatchStateInFlightShape>),
        Succeeded(Box<BatchStateSucceededShape>),
        Failed(Box<BatchStateFailedShape>),
    }
}

record! {
    exported named data EmbeddingRetryAttempt {
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly batch_index: f64 => "batchIndex";
        readonly attempt: f64 => "attempt";
        readonly max_retries: f64 as Either<f64, Undefined> => "maxRetries", "Option::is_none", required;
        readonly failure_code: String => "failureCode";
        readonly dispatch: DispatchState => "dispatch";
        readonly delay_ms: f64 => "delayMs";
    }
}

literals! {
    internal inline EmbeddingAttemptRecordOutcomeValue {
        Success => "success",
        Failure => "failure",
    }
}

record! {
    exported named data EmbeddingAttemptRecord {
        readonly attempt: f64 => "attempt";
        readonly outcome: EmbeddingAttemptRecordOutcomeValue => "outcome";
        readonly dispatch: DispatchState => "dispatch";
        readonly failure_code: String => "failureCode", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingBatchOutcome {
        readonly batch_index: f64 => "batchIndex";
        readonly item_indexes: ReadonlyArray<f64> => "itemIndexes";
        readonly state: BatchState => "state";
        readonly attempts: f64 => "attempts";
        readonly attempt_records: ReadonlyArray<EmbeddingAttemptRecord> => "attemptRecords";
        readonly usage: Unknown => "usage", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        readonly warnings: ReadonlyArray<EmbeddingWarning> => "warnings";
    }
}

record! {
    exported named host EmbeddingBatchDispatcher {
        method embed_batch: JsFn<(Arg<symbols::Batch, EmbeddingBatchRequest>, OptArg<symbols::Context,
            ModelInvocationContext>,), Promise<EmbeddingBatchResult>> => "embedBatch";
    }
}

record! {
    exported named host EmbeddingRetryOptions {
        readonly policy: ResolvedRetryPolicy => "policy", "Option::is_none";
        readonly random: JsFn<(), f64> => "random", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        readonly on_retry: JsFn<(Arg<symbols::Attempt, EmbeddingRetryAttempt>,), Void> => "onRetry", "Option::is_none";
        readonly sleep: JsFn<(Arg<symbols::DelayMs, f64>, OptArg<symbols::Signal, AbortSignal>,),
            Promise<bool>> => "sleep", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingRetryLedger {
        method dispatch: JsFn<(Arg<symbols::BatchIndex, f64>, Arg<symbols::Request, EmbeddingBatchRequest>,
            OptArg<symbols::Context, ModelInvocationContext>,), Promise<EmbeddingBatchOutcome>> => "dispatch";
        method state_of: JsFn<(Arg<symbols::BatchIndex, f64>,), BatchState> => "stateOf";
        method states: JsFn<(), ReadonlyMap<f64, BatchState>> => "states";
    }
}

publish_schema! {
    emit {
        link(type_only [[ResolvedRetryPolicy]] from "../../contract/retry-policy.ts");
        link(type_only [[EmbeddingError]] from "../../embedding/errors.ts");
        link(type_only [[EmbeddingBatchRequest]] from "../../embedding/request.ts");
        link(type_only [[EmbeddingBatchResult], [EmbeddingVector], [EmbeddingWarning]] from
            "../../embedding/result.ts");
        link(type_only [[ModelInvocationContext]] from "../../observation/report.ts");
        link(type_only [[DispatchState]] from "../../observation/usage.ts");
        item(BatchState);
        item(EmbeddingRetryAttempt);
        item(EmbeddingAttemptRecord);
        item(EmbeddingBatchOutcome);
        item(EmbeddingBatchDispatcher);
        item(EmbeddingRetryOptions);
        item(EmbeddingRetryLedger);
    }
}
