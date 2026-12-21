//! Core contract schema for `composition/agent/session-host.ts`.

use crate::public_types::contracts::composition::observation::port::RuntimeObservationPort;
use crate::public_types::contracts::composition::provider::types::ProviderSelection;
schema_ref!(host ModelRegistry => "ModelRegistry");
schema_ref!(host RuntimeOperations => "RuntimeOperations");
schema_ref!(data RuntimeObservationResource [RuntimeObservationResource] => "RuntimeObservationResource");
schema_ref!(host RuntimeResources => "RuntimeResources");
schema_ref!(host SessionLifecycleTracker => "SessionLifecycleTracker");

record! {
    exported named host RuntimeAgentHost {
        readonly registry: ModelRegistry => "registry";
        #[doc = "The runtime's captured provider routes."]
        #[doc = ""]
        #[doc = "Held so a per-invocation model override resolves against exactly the same"]
        #[doc = "configuration the agent binding used, rather than a second view of it."]
        readonly selection: ProviderSelection => "selection";
        readonly operations: RuntimeOperations => "operations";
        readonly observation: RuntimeObservationPort => "observation";
        readonly resource: RuntimeObservationResource => "resource";
        readonly resources: RuntimeResources => "resources";
        readonly session_lifecycles: SessionLifecycleTracker => "sessionLifecycles";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelRegistry]] from "../../runtime/registry.ts");
        link(type_only [[ProviderSelection]] from "../provider/types.ts");
        link(type_only [[RuntimeOperations]] from "../lifecycle/operations.ts");
        link(type_only [[RuntimeObservationPort]] from "../observation/port.ts");
        link(type_only [[RuntimeObservationResource]] from "../delivery/resource.ts");
        link(type_only [[RuntimeResources]] from "../../platform/resources.ts");
        link(type_only [[SessionLifecycleTracker]] from "../../agent/hooks/session.ts");
        item(RuntimeAgentHost);
    }
}
