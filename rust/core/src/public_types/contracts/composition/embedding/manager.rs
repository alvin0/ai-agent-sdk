//! Core contract schema for `composition/embedding/manager.ts`.

use crate::public_types::contracts::composition::embedding::handle_types::EmbeddingOperationScheduler;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::*;
schema_ref!(host EmbeddingRegistry => "EmbeddingRegistry");

record! {
    exported named host EmbeddingOperationAdmission extends [EmbeddingOperationScheduler] flatten [base:
        EmbeddingOperationScheduler] {
        method assert_active: JsFn<(), Void> => "assertActive";
    }
}

literals! {
    internal inline EmbeddingAdapterResolverArgument2Value {
        Resolve => "resolve",
        OnAdaptersUpdated => "onAdaptersUpdated",
    }
}

alias! {
    exported EmbeddingAdapterResolver = Pick<EmbeddingRegistry, EmbeddingAdapterResolverArgument2Value>;
}

record! {
    exported named host RuntimeEmbeddingDependencies {
        readonly registry: EmbeddingAdapterResolver => "registry";
        readonly operations: EmbeddingOperationAdmission => "operations";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        readonly observation: ObservationPort => "observation", "Option::is_none";
        readonly resource: ObservationResource => "resource", "Option::is_none";
        readonly options: RuntimeEmbeddingOptions => "options", "Option::is_none";
    }
}

record! {
    exported named data RuntimeEmbeddingOptions {
        #[doc = "Maximum remembered handles. Zero disables caching."]
        readonly max_cached_handles: f64 => "maxCachedHandles", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[ObservationResource]] from "../../observation/event.ts");
        link(type_only [[ObservationPort]] from "../../observation/port.ts");
        link(type_only [[ModelInvocationContext]] from "../../observation/report.ts");
        link(type_only [[EmbeddingOperationScheduler]] from "./handle.ts");
        link(type_only [[EmbeddingRegistry]] from "./registry.ts");
        item(EmbeddingOperationAdmission);
        item(EmbeddingAdapterResolver);
        item(RuntimeEmbeddingDependencies);
        item(RuntimeEmbeddingOptions);
    }
}
