use super::super::super::*;
use super::super::decision_adapter::types::DecisionDescription;
use super::super::decision_adapter::types::DecisionResult;
pub use super::types::DecisionQuestions;

external! { host ModelInvocationContext => TypeModelInvocationContext }

record! {
    exported named host DecisionCallOptions {
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
    }
}

record! {
    exported named host DecisionBatchOptions
        extends [DecisionCallOptions]
        flatten [base: DecisionCallOptions] {
        #[doc = "Concurrent logical calls, including their retries. Default: 4."]
        readonly concurrency: f64 => "concurrency", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
    }
}

literals! {
    internal inline DecisionBatchItemShapeFirstStatus {
        Fulfilled => "fulfilled",
    }
}

record! {
    internal inline data DecisionBatchItemShapeFirst<Q> {
        readonly status: DecisionBatchItemShapeFirstStatus => "status";
        readonly value: DecisionResult<Q> => "value";
    }
}

literals! {
    internal inline DecisionBatchItemShapeSecondStatus {
        Rejected => "rejected",
    }
}

record! {
    internal inline data DecisionBatchItemShapeSecond {
        readonly status: DecisionBatchItemShapeSecondStatus => "status";
        readonly reason: Unknown => "reason";
    }
}

alias! {
    exported DecisionBatchItem<Q : DecisionQuestions> =
        Either<DecisionBatchItemShapeFirst<Q>, DecisionBatchItemShapeSecond>;
}

publish! {
    emit_0
    imports []
    items [
        DecisionCallOptions,
        DecisionBatchOptions,
        DecisionBatchItem<Parameter<symbols::Q>>,
    ]
}

record! {
    exported named host DecisionTaskOptions<Q : DecisionQuestions> {
        readonly questions: Q => "questions";
        #[doc = "Per-state logical deadline. The batch deadline is configured separately."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
    }
}

record! {
    exported named host DecisionTask<Q : DecisionQuestions> {
        readonly questions: Q => "questions";
        method evaluate:
            JsFn<
                (
                    Arg<symbols::State, DecisionDescription>,
                    OptArg<symbols::Options, DecisionCallOptions>,
                    OptArg<symbols::Context, ModelInvocationContext>,
                ),
                Promise<DecisionResult<Q>>,
            > => "evaluate";
        method evaluate_batch:
            JsFn<
                (
                    Arg<symbols::States, ReadonlyArray<DecisionDescription>>,
                    OptArg<symbols::Options, DecisionBatchOptions>,
                ),
                Promise<ReadonlyArray<DecisionBatchItem<Q>>>,
            > => "evaluateBatch";
    }
}

publish! {
    emit_1
    imports []
    items [
        DecisionTaskOptions<Parameter<symbols::Q>>,
        DecisionTask<Parameter<symbols::Q>>,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Options => "options",
        Q => "Q",
        State => "state",
        States => "states",
        TypeModelInvocationContext => "ModelInvocationContext",
    }
}
