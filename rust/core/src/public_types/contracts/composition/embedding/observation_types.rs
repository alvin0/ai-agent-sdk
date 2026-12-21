//! Core contract schema for `composition/embedding/observation-types.ts`.

use crate::public_types::contracts::embedding::profile::EmbeddingSpaceId;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::*;
schema_ref!(data EmbeddingPurpose [EmbeddingPurpose] => "EmbeddingPurpose");

record! {
    #[doc = "Safe facts known about one `Logical_Call` before it is dispatched."]
    exported named data EmbeddingCallObservationFacts {
        #[doc = "Route the handle was created for."]
        readonly route: String => "route";
        readonly model: String => "model";
        readonly purpose: EmbeddingPurpose => "purpose";
        #[doc = "Inputs of the `Logical_Call`, cache hits included."]
        readonly item_count: f64 => "itemCount";
    }
}

record! {
    #[doc = "Safe facts describing one `Physical_Batch`; none of them is content."]
    exported named data EmbeddingBatchObservationFacts {
        #[doc = "Plan coordinate of the batch, in input order."]
        readonly batch_index: f64 => "batchIndex";
        readonly item_count: f64 => "itemCount";
        #[doc = "UTF-8 size of the batch's text, as measured by the planner."]
        readonly byte_count: f64 => "byteCount";
        readonly estimated_tokens: f64 => "estimatedTokens";
        #[doc = "Requested output dimensions, when the caller asked for a specific width."]
        readonly dimensions: f64 => "dimensions", "Option::is_none";
    }
}

record! {
    #[doc = "How one `Logical_Call` ended, in numbers only."]
    exported named data EmbeddingCallObservationTerminal {
        readonly status: OperationStatus => "status";
        #[doc = "Space the produced vectors live in; absent when the call never got that far."]
        readonly space_id: EmbeddingSpaceId => "spaceId", "Option::is_none";
        #[doc = "Inputs served from cache, so a cache-shaped cost drop is visible."]
        readonly cache_hits: f64 => "cacheHits";
        #[doc = "`Provider_Attempt`s spent, retries included (Requirement 16.6)."]
        readonly provider_attempts: f64 => "providerAttempts";
        readonly error: Unknown => "error", "Option::is_none";
    }
}

union! {
    internal inline host EmbeddingBatchObservationContextUnion {
        ModelInvocationContext(Box<ModelInvocationContext>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "One `Physical_Batch` record, open until {@link end} is called."]
    exported named host EmbeddingBatchObservation {
        #[doc = "Context to dispatch this batch with."]
        #[doc = ""]
        #[doc = "Attempts started through it are parented under this batch, so retries of one"]
        #[doc = "batch stay distinguishable from attempts on its siblings."]
        readonly context: EmbeddingBatchObservationContextUnion => "context";
        #[doc = "Closes the batch record. Repeat calls are ignored."]
        method end: JsFn<(Arg<symbols::Status, OperationStatus>, OptArg<symbols::Error, Unknown>,), Void> => "end";
    }
}

union! {
    internal inline host EmbeddingCallObservationContextUnion {
        ModelInvocationContext(Box<ModelInvocationContext>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "One `Logical_Call` record and the factory for its batch records."]
    exported named host EmbeddingCallObservation {
        #[doc = "Context for the call-level work: snapshot capture and cache lookup."]
        readonly context: EmbeddingCallObservationContextUnion => "context";
        method begin_batch: JsFn<(Arg<symbols::Facts, EmbeddingBatchObservationFacts>,),
            EmbeddingBatchObservation> => "beginBatch";
        #[doc = "Closes the call record. Repeat calls are ignored."]
        method end: JsFn<(Arg<symbols::Terminal, EmbeddingCallObservationTerminal>,), Void> => "end";
    }
}

record! {
    #[doc = "Where the records go, when anything is listening."]
    exported named host EmbeddingObservationDependencies {
        #[doc = "Caller context; its port, resource, correlation and scope win when present."]
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        #[doc = "Runtime default port, used when the context does not carry one."]
        readonly observation: ObservationPort => "observation", "Option::is_none";
        #[doc = "Runtime resource identity, used when the context does not carry one."]
        readonly resource: ObservationResource => "resource", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[EmbeddingSpaceId]] from "../../embedding/profile.ts");
        link(type_only [[EmbeddingPurpose]] from "../../embedding/purpose.ts");
        link(type_only [[OperationStatus], [ObservationResource]] from "../../observation/event.ts");
        link(type_only [[ObservationPort]] from "../../observation/port.ts");
        link(type_only [[ModelInvocationContext]] from "../../observation/report.ts");
        item(EmbeddingCallObservationFacts);
        item(EmbeddingBatchObservationFacts);
        item(EmbeddingCallObservationTerminal);
        item(EmbeddingBatchObservation);
        item(EmbeddingCallObservation);
        item(EmbeddingObservationDependencies);
    }
}
