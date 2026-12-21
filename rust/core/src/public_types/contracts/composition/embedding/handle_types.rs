//! Core contract schema for `composition/embedding/handle-types.ts`.

use crate::public_types::contracts::composition::lifecycle::types::OperationLease;
use crate::public_types::contracts::composition::lifecycle::types::OperationOptions;
use crate::public_types::contracts::contract::retry_policy::ResolvedRetryPolicy;
use crate::public_types::contracts::embedding::handle::EmbeddingModelOptions;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::*;
schema_ref!(host EmbeddingAdapter => "EmbeddingAdapter");

literals! {
    internal inline EmbeddingOperationSchedulerExecuteKindValue {
        EmbeddingCall => "embedding-call",
    }
}

record! {
    exported named host EmbeddingOperationScheduler {
        method execute: GenericFn<symbols::T, Unconstrained, (Arg<symbols::Kind,
            EmbeddingOperationSchedulerExecuteKindValue>, Arg<symbols::Options, OperationOptions>,
            Arg<symbols::Work, JsFn<(Arg<symbols::Lease, OperationLease>,), Promise<Parameter<symbols::T>>>>,
            ), Promise<Parameter<symbols::T>>> => "execute";
    }
}

record! {
    exported named data EmbeddingFallbackDeclaration {
        readonly model: String => "model";
        readonly compatibility_identity: String => "compatibilityIdentity";
    }
}

record! {
    exported named host EmbeddingHandleOptions extends [EmbeddingModelOptions] flatten [base: EmbeddingModelOptions] {
        readonly compatibility_identity: String => "compatibilityIdentity", "Option::is_none";
        readonly fallback: ReadonlyArray<EmbeddingFallbackDeclaration> => "fallback", "Option::is_none";
    }
}

literals! {
    internal inline EmbeddingHandleDependenciesAdapterArgument2Value {
        PrepareEmbeddingCall => "prepareEmbeddingCall",
    }
}

record! {
    exported named host EmbeddingHandleDependencies {
        readonly operations: EmbeddingOperationScheduler => "operations";
        readonly adapter: Pick<EmbeddingAdapter, EmbeddingHandleDependenciesAdapterArgument2Value> => "adapter";
        readonly options: EmbeddingHandleOptions => "options";
        readonly retry_policy: ResolvedRetryPolicy => "retryPolicy", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        readonly observation: ObservationPort => "observation", "Option::is_none";
        readonly resource: ObservationResource => "resource", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[ResolvedRetryPolicy]] from "../../contract/retry-policy.ts");
        link(type_only [[EmbeddingAdapter]] from "../../embedding/adapter.ts");
        link(type_only [[EmbeddingModelOptions]] from "../../embedding/handle.ts");
        link(type_only [[ObservationResource]] from "../../observation/event.ts");
        link(type_only [[ObservationPort]] from "../../observation/port.ts");
        link(type_only [[ModelInvocationContext]] from "../../observation/report.ts");
        link(type_only [[OperationLease], [OperationOptions]] from "../lifecycle/types.ts");
        item(EmbeddingOperationScheduler);
        item(EmbeddingFallbackDeclaration);
        item(EmbeddingHandleOptions);
        item(EmbeddingHandleDependencies);
    }
}
