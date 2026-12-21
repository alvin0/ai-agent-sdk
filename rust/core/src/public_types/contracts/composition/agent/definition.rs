//! Core contract schema for `composition/agent/definition.ts`.

use crate::public_types::RuntimeAgentDefinitionInput;
use crate::public_types::contracts::agent::define::definition::DefinedAgent;
use crate::public_types::contracts::agent::memory::persistence_types::CapturedMemoryBinding;
use crate::public_types::contracts::agent::tool::source_types::CapturedToolSource;
use crate::public_types::contracts::composition::provider::types::ModelTarget;
use crate::public_types::*;

literals! {
    internal inline BoundRuntimeAgentDefinitionLifecycleHooksValueKeyValue {
        LifecycleHooks => "lifecycleHooks",
    }
}

literals! {
    internal inline BoundRuntimeAgentDefinitionExperimentalCodeModeValueKeyValue {
        ExperimentalCodeMode => "experimentalCodeMode",
    }
}

query!(TypeOfReasoningEffortId = JsRef<symbols::ReasoningEffortId> => "ReasoningEffortId");

record! {
    exported named host BoundRuntimeAgentDefinition {
        readonly lifecycle_hooks: NonNullable<Index<RuntimeAgentDefinitionInput,
            BoundRuntimeAgentDefinitionLifecycleHooksValueKeyValue>> => "lifecycleHooks", "Option::is_none";
        readonly experimental_code_mode: NonNullable<Index<RuntimeAgentDefinitionInput,
            BoundRuntimeAgentDefinitionExperimentalCodeModeValueKeyValue>> => "experimentalCodeMode", "Option::is_none";
        readonly model: ModelTarget => "model";
        readonly effort: ReturnType<TypeOfReasoningEffortId> => "effort", "Option::is_none";
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        readonly legacy: DefinedAgent => "legacy";
        readonly tool_sources: ReadonlyArray<CapturedToolSource> => "toolSources";
        readonly memory: CapturedMemoryBinding => "memory", "Option::is_none";
    }
}

publish_schema! {
    emit {
        binding([type ExperimentalCodeModeProvider] "");
        section();
        binding([type DefinedAgent] "");
        section();
        link(type_only [[ModelTarget], [ProviderSelection]] from "../provider/types.ts");
        link(type_only [[RuntimeAgentBindingInput], [RuntimeAgentDefinition], [RuntimeAgentDefinitionInput]]
            from "./types.ts");
        section();
        link(type_only [[CapturedToolSource]] from "../tool-source/types.ts");
        section();
        link(type_only [[CapturedMemoryBinding]] from "../memory/types.ts");
        section();
        item(BoundRuntimeAgentDefinition);
    }
}
