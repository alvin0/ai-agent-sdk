//! Core contract schema for `runtime/registry-call.ts`.

use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::contract::model_info::ModelContext;
use crate::public_types::contracts::contract::model_info::ModelModality;
use crate::public_types::contracts::contract::model_info::ResolvedModelInfo;
use crate::public_types::contracts::contract::model_info::RuntimeDefaults;
use crate::public_types::contracts::contract::retry_policy::ResolvedRetryPolicy;
use crate::public_types::contracts::observation::report::ModelCallHandle;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::runtime::model_stream::PreparedDispatch;
use crate::public_types::contracts::runtime::model_stream::RuntimeAdapterRegistration;
use crate::public_types::*;
schema_ref!(data CallConfig [CallConfig] => "CallConfig");
schema_ref!(data CallConfigAdapterDefaults [CallConfigAdapterDefaults] => "CallConfigAdapterDefaults");

record! {
    #[doc = "One call whose configuration and adapter registration were resolved together."]
    exported named host PreparedCall {
        #[doc = "Detached, deep-frozen config with any adapter-owned default materialized."]
        readonly config: CallConfig => "config";
        #[doc = "Immutable retry policy captured with the adapter registration."]
        readonly retry_policy: ResolvedRetryPolicy => "retryPolicy";
        #[doc = "Context capacity resolved with the registration-bound call."]
        readonly context: ModelContext => "context", "Option::is_none";
        #[doc = "Exact model modalities captured with the dispatch generation."]
        readonly input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        #[doc = "Complete validated capability snapshot bound to this adapter generation."]
        readonly model: ResolvedModelInfo => "model";
        #[doc = "Which config fields the adapter supplied rather than the caller."]
        readonly adapter_defaults: CallConfigAdapterDefaults => "adapterDefaults";
        #[doc = "Dispatch this call ONCE, through the registration captured at preparation."]
        #[doc = "@param options - the assembled request, carrying the prepared config."]
        #[doc = "@returns the chunk stream, including middleware."]
        method stream: JsFn<(Arg<symbols::Options, GenerateOptions>, OptArg<symbols::Context,
            ModelInvocationContext>,), ModelCallHandle> => "stream";
    }
}

union! {
    internal inline host PreparedCallHostDispatchContextUnion {
        ModelInvocationContext(Box<ModelInvocationContext>),
        Undefined(Undefined),
    }
}

record! {
    internal named host PreparedCallHost {
        readonly max_catalog_bytes: f64 => "maxCatalogBytes";
        readonly defaults: RuntimeDefaults => "defaults";
        method registration: JsFn<(Arg<symbols::Provider, String>,), RuntimeAdapterRegistration> => "registration";
        method dispatch: JsFn<(Arg<symbols::Options, GenerateOptions>, Arg<symbols::Context,
            PreparedCallHostDispatchContextUnion>, Arg<symbols::Prepared, PreparedDispatch>,),
            ModelCallHandle> => "dispatch";
    }
}

publish_schema! {
    emit {
        binding([type CallConfig] ",");
        binding([type CallConfigAdapterDefaults] "");
        section();
        link(type_only [[GenerateOptions]] from "../contract/generate-options.ts");
        link(type_only [[ModelContext], [ModelModality], [ResolvedModelInfo], [RuntimeDefaults]] from
            "../contract/model-info.ts");
        link(type_only [[ResolvedRetryPolicy]] from "../contract/retry-policy.ts");
        section();
        link(type_only [[ModelCallHandle], [ModelInvocationContext]] from "../observation/report.ts");
        section();
        link(type_only [[PreparedDispatch], [RuntimeAdapterRegistration]] from "./model-stream.ts");
        item(PreparedCall);
        item(PreparedCallHost);
    }
}
