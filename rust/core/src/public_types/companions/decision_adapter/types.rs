use super::super::super::*;

external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data UsageCounters => TypeUsageCounters }

record! {
    internal inline data DecisionJsonObject
        index [entries: IndexField<symbols::Key, String, DecisionJson> => readonly_index] {
    }
}

union! {
    exported named data DecisionJson {
        Variant(Null),
        Bool(bool),
        F64(f64),
        String(String),
        Variant2(ReadonlyArray<DecisionJson>),
        Object(DecisionJsonObject),
    }
}

record! {
    internal inline data DecisionDescriptionObject
        index [entries: IndexField<symbols::Key, String, DecisionJson> => readonly_index] {
    }
}

union! {
    exported named data DecisionDescription {
        String(String),
        Variant(ReadonlyArray<DecisionJson>),
        Object(DecisionDescriptionObject),
    }
}

literals! {
    internal inline ChoiceQuestionType {
        Choice => "choice",
    }
}

record! {
    exported named data ChoiceQuestion<Options : String = String> {
        readonly r#type: ChoiceQuestionType => "type";
        readonly instructions: DecisionDescription => "instructions";
        readonly options: Readonly<Record<Options, Either<DecisionDescription, Null>>> => "options";
    }
}

literals! {
    internal inline ScoreQuestionType {
        Score => "score",
    }
}

record! {
    exported named data ScoreQuestion {
        readonly r#type: ScoreQuestionType => "type";
        readonly instructions: DecisionDescription => "instructions";
        #[doc = "Ordered rubric, indexed from zero."]
        readonly levels: ReadonlyArray<DecisionDescription> => "levels";
    }
}

literals! {
    internal inline BooleanQuestionType {
        Boolean => "boolean",
    }
}

record! {
    internal inline data BooleanQuestionCriteria {
        readonly r#true: DecisionDescription => "true", "Option::is_none";
        readonly r#false: DecisionDescription => "false", "Option::is_none";
    }
}

record! {
    exported named data BooleanQuestion {
        readonly r#type: BooleanQuestionType => "type";
        readonly instructions: DecisionDescription => "instructions";
        readonly criteria: BooleanQuestionCriteria => "criteria", "Option::is_none";
    }
}

union! {
    exported named data DecisionQuestion {
        ChoiceQuestion(WithoutTypeArguments<ChoiceQuestion>),
        ScoreQuestion(ScoreQuestion),
        BooleanQuestion(BooleanQuestion),
    }
}

alias! {
    exported DecisionQuestions = Readonly<Record<String, DecisionQuestion>>;
}

literals! {
    #[doc = "Evidence provenance is explicit; none of these tags promises empirical calibration."]
    exported named DecisionProbabilitySource {
        Provider => "provider",
        TokenLogprobs => "token-logprobs",
        ModelGenerated => "model-generated",
    }
}

record! {
    exported named data DecisionEvidence {
        readonly confidence: f64 => "confidence", "Option::is_none";
        readonly probability_source: DecisionProbabilitySource => "probabilitySource", "Option::is_none";
    }
}

literals! {
    internal inline ChoiceAnswerType {
        Choice => "choice",
    }
}

record! {
    exported named data ChoiceAnswer<Options : String = String>
        extends [DecisionEvidence]
        flatten [base: DecisionEvidence] {
        readonly r#type: ChoiceAnswerType => "type";
        readonly choice: Options => "choice";
        readonly probabilities: Readonly<Record<Options, f64>> => "probabilities", "Option::is_none";
    }
}

literals! {
    internal inline ScoreAnswerType {
        Score => "score",
    }
}

record! {
    exported named data ScoreAnswer
        extends [DecisionEvidence]
        flatten [base: DecisionEvidence] {
        readonly r#type: ScoreAnswerType => "type";
        #[doc = "Expected zero-based rubric index; fractional values are valid."]
        readonly score: f64 => "score";
        readonly probabilities: Readonly<Record<String, f64>> => "probabilities", "Option::is_none";
    }
}

literals! {
    internal inline BooleanAnswerType {
        Boolean => "boolean",
    }
}

record! {
    exported named data BooleanAnswer
        extends [DecisionEvidence]
        flatten [base: DecisionEvidence] {
        readonly r#type: BooleanAnswerType => "type";
        readonly value: bool => "value";
        readonly probability_true: f64 => "probabilityTrue", "Option::is_none";
    }
}

union! {
    exported named data DecisionAnswer {
        ChoiceAnswer(WithoutTypeArguments<ChoiceAnswer>),
        ScoreAnswer(ScoreAnswer),
        BooleanAnswer(BooleanAnswer),
    }
}

/// Native counterpart of the conditional decision-answer projection.
pub trait QuestionAnswer {
    type Answer;
}

impl<Options: Ord> QuestionAnswer for ChoiceQuestion<Options> {
    type Answer = ChoiceAnswer<Options>;
}

impl QuestionAnswer for ScoreQuestion {
    type Answer = ScoreAnswer;
}

impl QuestionAnswer for BooleanQuestion {
    type Answer = BooleanAnswer;
}

impl QuestionAnswer for DecisionQuestion {
    type Answer = DecisionAnswer;
}

alias! {
    exported DecisionAnswerFor<Q : DecisionQuestion> = <Q as QuestionAnswer>::Answer
        as Conditional<
            Q,
            ChoiceQuestion<Infer<symbols::O>>,
            ChoiceAnswer<Parameter<symbols::O>>,
            Conditional<Q, ScoreQuestion, ScoreAnswer, BooleanAnswer>,
        >;
}

alias! {
    exported DecisionAnswers<Q : DecisionQuestions> = Witness<Record<String, DecisionAnswer>, Q>
        as ReadonlyMapped<
            symbols::K,
            KeyOf<Q>,
            DecisionAnswerFor<Index<Q, Parameter<symbols::K>>>,
        >;
}

record! {
    exported named host DecisionInput<Q : DecisionQuestions = DecisionQuestions> {
        readonly state: DecisionDescription => "state";
        readonly questions: Q => "questions";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Includes preparation, attempts and backoff. No practical deadline by default."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
    }
}

record! {
    exported named host DecisionRequest
        extends [WithoutTypeArguments<DecisionInput>]
        flatten [base: WithoutTypeArguments<DecisionInput>] {
        readonly provider: String => "provider";
        readonly model: String => "model";
    }
}

record! {
    exported named data DecisionResult<Q : DecisionQuestions = DecisionQuestions> {
        readonly model: String => "model";
        readonly answers: DecisionAnswers<Q> => "answers";
        readonly usage: UsageCounters => "usage", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
    }
}

literals! {
    internal inline DecisionCapabilitiesQuestionTypesItemKey {
        Type => "type",
    }
}

record! {
    exported named data DecisionCapabilities {
        readonly question_types:
            ReadonlyArray<
                Index<
                    DecisionQuestion,
                    DecisionCapabilitiesQuestionTypesItemKey,
                >,
            > => "questionTypes", "Option::is_none";
        readonly max_choice_options: f64 => "maxChoiceOptions", "Option::is_none";
        readonly max_score_levels: f64 => "maxScoreLevels", "Option::is_none";
        readonly max_questions: f64 => "maxQuestions", "Option::is_none";
    }
}

record! {
    exported named data DecisionModelInfo {
        readonly provider: String => "provider";
        readonly id: String => "id";
        readonly name: String => "name";
        readonly capabilities: DecisionCapabilities => "capabilities", "Option::is_none";
    }
}

record! {
    exported named host DecisionModelHandle {
        method evaluate:
            GenericFn<
                symbols::Q,
                DecisionQuestions,
                (
                    Arg<symbols::Input, DecisionInput<Parameter<symbols::Q>>>,
                    OptArg<symbols::Context, ModelInvocationContext>,
                ),
                Promise<DecisionResult<Parameter<symbols::Q>>>,
            > => "evaluate";
    }
}

record! {
    exported named data DecisionModelTarget {
        readonly provider: String => "provider";
        readonly model: String => "model";
    }
}

publish! {
    emit_0
    imports []
    items [
        DecisionJson,
        DecisionDescription,
        ChoiceQuestion,
        ScoreQuestion,
        BooleanQuestion,
        DecisionQuestion,
        DecisionQuestions,
        DecisionProbabilitySource,
        DecisionEvidence,
        ChoiceAnswer,
        ScoreAnswer,
        BooleanAnswer,
        DecisionAnswer,
        DecisionAnswerFor<Parameter<symbols::Q>>,
        DecisionAnswers<Parameter<symbols::Q>>,
        DecisionInput,
        DecisionRequest,
        DecisionResult,
        DecisionCapabilities,
        DecisionModelInfo,
        DecisionModelHandle,
        DecisionModelTarget,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Input => "input",
        K => "K",
        Key => "key",
        O => "O",
        Options => "Options",
        Q => "Q",
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeUsageCounters => "UsageCounters",
    }
}
