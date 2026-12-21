//! Core contract schema for `agent/skill/provider/types.ts`.

use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(data SkillInvocationPolicy [SkillInvocationPolicy] => "SkillInvocationPolicy");
schema_ref!(data SkillResourceBase [SkillResourceBase] => "SkillResourceBase");
schema_ref!(host SkillLookupOptions => "SkillLookupOptions");
schema_ref!(data SkillDefinitionInput [SkillDefinitionInput] => "SkillDefinitionInput");
schema_ref!(data SkillDefinition [SkillDefinition] => "SkillDefinition");
schema_ref!(host SkillProvider => "SkillProvider");

record! {
    exported named data RuntimeSkillCandidate {
        readonly id: String => "id";
        readonly name: String => "name";
        readonly description: String => "description";
        readonly when_to_use: String => "whenToUse", "Option::is_none";
        readonly invocation: SkillInvocationPolicy => "invocation", "Option::is_none";
        readonly source: String => "source";
        readonly provider: String => "provider";
        readonly locator: JsonValue => "locator", "Option::is_none";
    }
}

record! {
    exported named data SkillCatalogSnapshot {
        readonly revision: String => "revision";
        readonly candidates: ReadonlyArray<RuntimeSkillCandidate> => "candidates";
    }
}

record! {
    exported named data SkillReference {
        readonly id: String => "id";
        readonly source: String => "source";
        readonly provider: String => "provider";
        readonly catalog_revision: String => "catalogRevision";
        readonly locator: JsonValue => "locator", "Option::is_none";
    }
}

record! {
    exported named data ActivatedSkillSnapshot extends [SkillReference] flatten [base: SkillReference] {
        readonly resource_base: SkillResourceBase => "resourceBase", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeSkillLookupOptionsPart1Argument2Value {
        Signal => "signal",
    }
}

record! {
    internal inline host RuntimeSkillLookupOptionsPart2Shape {
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger";
    }
}

alias! {
    exported RuntimeSkillLookupOptions = And<Omit<SkillLookupOptions,
        RuntimeSkillLookupOptionsPart1Argument2Value>, RuntimeSkillLookupOptionsPart2Shape>;
}

literals! {
    internal inline SkillProviderPluginKindValue {
        SkillProvider => "skill-provider",
    }
}

query!(TypeOfSKILLPROVIDERAPIVERSION = Int<1> => "SKILL_PROVIDER_API_VERSION");

record! {
    internal inline data SkillProviderPluginListOptionsPart2Shape {
        readonly allowed_skill_ids: ReadonlyArray<String> => "allowedSkillIds", "Option::is_none";
    }
}

union! {
    internal inline data SkillProviderPluginLoadResultValueUnion {
        SkillDefinitionInput(Box<SkillDefinitionInput>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data SkillProviderPluginReadResourceResultValueUnion {
        String(String),
        Undefined(Undefined),
    }
}

record! {
    exported named host SkillProviderPlugin {
        readonly kind: SkillProviderPluginKindValue => "kind";
        readonly api_version: TypeOfSKILLPROVIDERAPIVERSION => "apiVersion";
        readonly id: String => "id";
        readonly list: JsFn<(Arg<symbols::Options, And<RuntimeSkillLookupOptions,
            SkillProviderPluginListOptionsPart2Shape>>,), Promise<SkillCatalogSnapshot>> => "list";
        readonly load: JsFn<(Arg<symbols::Reference, SkillReference>, Arg<symbols::Options,
            RuntimeSkillLookupOptions>,), Promise<SkillProviderPluginLoadResultValueUnion>> => "load";
        readonly read_resource: JsFn<(Arg<symbols::Reference, SkillReference>, Arg<symbols::Path, String>,
            Arg<symbols::Options, RuntimeSkillLookupOptions>,),
            Promise<SkillProviderPluginReadResourceResultValueUnion>> => "readResource", "Option::is_none";
    }
}

literals! {
    internal inline SkillProviderPluginDefinitionArgument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

alias! {
    exported SkillProviderPluginDefinition = Omit<SkillProviderPlugin, SkillProviderPluginDefinitionArgument2Value>;
}

alias! {
    exported SkillProviderDefinition = SkillProviderPluginDefinition;
}

record! {
    exported named host CapturedSkillProviderPlugin extends [SkillProviderPlugin] flatten [base: SkillProviderPlugin] {
    }
}

union! {
    exported named host RuntimeSkillSource {
        SkillDefinition(Box<SkillDefinition>),
        SkillProvider(Box<SkillProvider>),
        SkillProviderPlugin(Box<SkillProviderPlugin>),
    }
}

publish_schema! {
    emit {
        link(type_only [[JsonValue]] from "../../../primitives/index.ts");
        link(type_only [[SdkLogger]] from "../../../logging/types.ts");
        link(type_only [[SkillDefinition], [SkillDefinitionInput], [SkillInvocationPolicy],
            [SkillLookupOptions], [SkillProvider], [SkillResourceBase]] from "../definition.ts");
        link(type_only [[SKILL_PROVIDER_API_VERSION]] from "./config.ts");
        item(RuntimeSkillCandidate);
        item(SkillCatalogSnapshot);
        item(SkillReference);
        item(ActivatedSkillSnapshot);
        item(RuntimeSkillLookupOptions);
        item(SkillProviderPlugin);
        item(SkillProviderPluginDefinition);
        item(SkillProviderDefinition);
        item(CapturedSkillProviderPlugin);
        item(RuntimeSkillSource);
    }
}
