use super::super::super::*;
use super::super::testkit::provider_types::ProviderConformanceCheckId;
use super::super::testkit::provider_types::ProviderConformanceScenario;

external! { host ComposableRuntimeProviderPlugin => TypeComposableRuntimeProviderPlugin }
external! { data EmbeddingPurpose => TypeEmbeddingPurpose }
external! { brand EmbeddingSpaceId => TypeEmbeddingSpaceId }
external! { host ResolvedEmbeddingBatchLimits => TypeResolvedEmbeddingBatchLimits }

literals! {
    internal inline EmbeddingConformanceScenarioShapeArgument2Second {
        GenerationOnlyPlugin => "generation-only-plugin",
    }
}

literal_filters! {
    EmbeddingCheck includes prefix "embedding-";
}

alias! {
    #[doc = "The twelve embedding scenarios, derived from {@link ProviderConformanceScenario}."]
    exported EmbeddingConformanceScenario =
        FilteredString<ProviderConformanceScenario, super::provider_types::EmbeddingScenario> as Extract<
            ProviderConformanceScenario,
            Either<TemplatePrefix<symbols::PrefixEmbedding, String>, EmbeddingConformanceScenarioShapeArgument2Second>,
        >;
}

alias! {
    #[doc = "The sixteen embedding check ids, derived from {@link ProviderConformanceCheckId}."]
    exported EmbeddingConformanceCheckId = FilteredString<ProviderConformanceCheckId, EmbeddingCheck>
        as Extract<ProviderConformanceCheckId, TemplatePrefix<symbols::PrefixEmbedding, String>>;
}

publish! {
    emit_0
    imports []
    items [
        EmbeddingConformanceScenario,
        EmbeddingConformanceCheckId,
    ]
}

record! {
    #[doc = "What the harness asks a fixture to build."]
    exported named data EmbeddingConformanceCaseInput {
        readonly scenario: EmbeddingConformanceScenario => "scenario";
        readonly id: String => "id";
        readonly route: String => "route";
        #[doc = "Raw value the scenario must place only in an internal cause/error."]
        readonly private_sentinel: String => "privateSentinel";
        #[doc = "The exact texts this case will embed, in `Logical_Call` order."]
        #[doc = ""]
        #[doc = "Handed over so a fixture can script one response per input — the harness"]
        #[doc = "will send these and nothing else, and index `i` of this array is item index"]
        #[doc = "`i` of the call."]
        readonly inputs: ReadonlyArray<String> => "inputs";
        #[doc = "The purpose the harness will declare for this case."]
        readonly purpose: EmbeddingPurpose => "purpose";
    }
}

record! {
    #[doc = "One `Provider_Attempt` the fixture actually served."]
    exported named data EmbeddingConformanceDispatch {
        #[doc = "Model id the request went out under; a fallback would show up as a different value."]
        readonly model: String => "model";
        #[doc = "Item indexes of the batch, in `Logical_Call` numbering."]
        readonly item_indexes: ReadonlyArray<f64> => "itemIndexes";
        #[doc = "Bytes of the request payload the fixture put on the wire."]
        readonly byte_count: f64 => "byteCount";
        #[doc = "The attempt ended in a failure the fixture scripted."]
        readonly failed: bool => "failed";
    }
}

record! {
    exported named data EmbeddingConformanceControlSnapshot {
        readonly setup_calls: f64 => "setupCalls";
        readonly cleanup_calls: f64 => "cleanupCalls";
        #[doc = "One entry per `Provider_Attempt`, in dispatch order."]
        readonly dispatches: ReadonlyArray<EmbeddingConformanceDispatch> => "dispatches";
        #[doc = "Highest number of attempts that were ever in flight at the same moment."]
        readonly peak_in_flight: f64 => "peakInFlight";
        #[doc = "Highest sum of in-flight request payload bytes; the memory bound (Requirement 17.4)."]
        readonly peak_in_flight_bytes: f64 => "peakInFlightBytes";
    }
}

record! {
    exported named host EmbeddingConformanceControl {
        method snapshot: JsFn<(), EmbeddingConformanceControlSnapshot> => "snapshot";
        #[doc = "Resolves once the fixture has entered its FIRST dispatch."]
        #[doc = ""]
        #[doc = "Required by `embedding-abort-in-flight`: without it, \"abort while a batch is"]
        #[doc = "on the wire\" is a race the harness hopes to win rather than a fact."]
        method wait_for_dispatch: JsFn<(), Promise<Void>> => "waitForDispatch", "Option::is_none";
        #[doc = "The values the provider returned for each item index, BEFORE any"]
        #[doc = "post-processing the profile records."]
        #[doc = ""]
        #[doc = "This is the honest reference for index fidelity: comparing the published"]
        #[doc = "vector against the provider's own output is the only way to catch a"]
        #[doc = "permutation, since comparing the SDK against itself always agrees."]
        method provider_vectors: JsFn<(), ReadonlyMap<f64, ReadonlyArray<f64>>> => "providerVectors";
    }
}

literals! {
    internal inline EmbeddingConformanceCaseBatchLimitsArgument1Argument2 {
        EstimateTokens => "estimateTokens",
    }
}

record! {
    #[doc = "One embedding scenario, ready to run."]
    exported named host EmbeddingConformanceCase {
        #[doc = "Normally an `embedding-provider-plugin`. For `generation-only-plugin` it is"]
        #[doc = "deliberately a `model-provider-plugin`, which is the whole point of that"]
        #[doc = "scenario (Requirement 17.9)."]
        readonly plugin: ComposableRuntimeProviderPlugin => "plugin";
        readonly route: String => "route";
        readonly model: String => "model";
        readonly control: EmbeddingConformanceControl => "control";
        #[doc = "Requested vector width; absent means the model default."]
        readonly dimensions: f64 => "dimensions", "Option::is_none";
        #[doc = "In-flight `Physical_Batch` bound. Required by the batching scenarios."]
        readonly concurrency: f64 => "concurrency", "Option::is_none";
        #[doc = "Batch bounds for this case."]
        #[doc = ""]
        #[doc = "`embedding-batch-limits` and `embedding-abort-in-flight` MUST declare"]
        #[doc = "`maxItems`, `maxTokens` and `maxBytes` explicitly, and `maxItems` must be"]
        #[doc = "smaller than `inputs.length`: a case that fits in one batch exercises no"]
        #[doc = "bound and proves nothing about memory."]
        readonly batch_limits:
            Partial<
                Omit<
                    ResolvedEmbeddingBatchLimits,
                    EmbeddingConformanceCaseBatchLimitsArgument1Argument2,
                >,
            > => "batchLimits", "Option::is_none";
        #[doc = "Total `Provider_Attempt`s the scenario is scripted to spend, when it is fixed."]
        readonly expected_attempts: f64 => "expectedAttempts", "Option::is_none";
        #[doc = "The stable code this scenario must fail with."]
        #[doc = ""]
        #[doc = "Required by the three mapping/validation scenarios, and compared against the"]
        #[doc = "code that actually surfaced — that comparison is what holds two different"]
        #[doc = "providers to ONE error taxonomy."]
        readonly expected_failure_code: String => "expectedFailureCode", "Option::is_none";
        #[doc = "A `Space_Id` the resolved call must NOT be compatible with."]
        #[doc = ""]
        #[doc = "Required by `embedding-space-mismatch`. Derive it from a genuinely different"]
        #[doc = "space (another model generation, another width), never by editing a string."]
        readonly incompatible_space: EmbeddingSpaceId => "incompatibleSpace", "Option::is_none";
        #[doc = "A second model id on the same route whose embedding space differs."]
        #[doc = ""]
        #[doc = "Optional. When present, the harness additionally shows the two models are not"]
        #[doc = "interchangeable, so there is no compatible group to silently fall back into."]
        readonly foreign_model: String => "foreignModel", "Option::is_none";
        #[doc = "A second width for the cache scenario, used to show the key reflects dimensions."]
        readonly alternate_dimensions: f64 => "alternateDimensions", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingConformanceFixture {
        #[doc = "MUST synchronously create a new inert provider instance for every call."]
        method create:
            JsFn<(Arg<symbols::Input, EmbeddingConformanceCaseInput>,), EmbeddingConformanceCase> => "create";
    }
}

publish! {
    emit_1
    imports []
    items [
        EmbeddingConformanceCaseInput,
        EmbeddingConformanceDispatch,
        EmbeddingConformanceControlSnapshot,
        EmbeddingConformanceControl,
        EmbeddingConformanceCase,
        EmbeddingConformanceFixture,
    ]
}

pub mod symbols {
    symbols! {
        Input => "input",
        PrefixEmbedding => "embedding-",
        TypeComposableRuntimeProviderPlugin => "ComposableRuntimeProviderPlugin",
        TypeEmbeddingPurpose => "EmbeddingPurpose",
        TypeEmbeddingSpaceId => "EmbeddingSpaceId",
        TypeResolvedEmbeddingBatchLimits => "ResolvedEmbeddingBatchLimits",
    }
}
