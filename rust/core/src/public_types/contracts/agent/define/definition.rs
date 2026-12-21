//! Core contract schema for `agent/define/definition.ts`.

use crate::public_types::AgentResumeSessionOptions;
use crate::public_types::AgentSessionOptions;
use crate::public_types::contracts::agent::context::types::ContextSection;
use crate::public_types::contracts::agent::memory::compaction_config::AgentCompactionConfig;
use crate::public_types::contracts::agent::memory::compaction_config::AgentCompactionOptions;
use crate::public_types::contracts::agent::memory::state::AgentMemoryConfig;
use crate::public_types::contracts::agent::memory::state::AgentMemoryConfigInput;
use crate::public_types::contracts::agent::mode::run_agent_contract::AgentMode;
use crate::public_types::contracts::agent::skill::tools::AgentSkillOptions;
use crate::public_types::contracts::agent::skill::tools::ResolvedAgentSkillOptions;
use crate::public_types::contracts::agent::tool::definition::ToolDefinition;
use crate::public_types::contracts::contract::model_info::ModelModality;
use crate::public_types::contracts::contract::tool::NativeToolSchema;
use crate::public_types::contracts::contract::tool::ToolChoice;
use crate::public_types::*;
schema_ref!(host ExperimentalCodeModeConfig => "ExperimentalCodeModeConfig");
schema_ref!(host SkillSource => "SkillSource");
schema_ref!(data ModelOutputFormat [ModelOutputFormat] => "ModelOutputFormat");
schema_ref!(brand ReasoningEffort [ReasoningEffortId] => "ReasoningEffort");
schema_ref!(host AgentSession => "AgentSession");

record! {
    #[doc = "Fields to hand a provider's HTTP adapter for this agent's calls: extra"]
    #[doc = "headers, or fields deep-merged into the serialized request body. The"]
    #[doc = "caller's value always wins, even over a field the route itself set;"]
    #[doc = "`null` in `body` deletes a field the route set."]
    exported named data AgentProviderOptions {
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
    }
}

union! {
    internal inline host AgentDefinitionInputExperimentalCodeModeUnion {
        LiteralType(Bool<true>),
        ExperimentalCodeModeConfig(Box<ExperimentalCodeModeConfig>),
    }
}

literals! {
    internal inline AgentDefinitionInputMaxTurnsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentDefinitionInputMaxTurnsUnion {
        Number(f64),
        Auto(AgentDefinitionInputMaxTurnsAutoValue),
    }
}

union! {
    internal inline data AgentDefinitionInputMaxToolCallsUnion {
        Number(f64),
        Auto(AgentDefinitionInputMaxTurnsAutoValue),
    }
}

literals! {
    internal inline AgentDefinitionInputCommentaryValue {
        Auto => "auto",
        Concise => "concise",
        Off => "off",
    }
}

union! {
    internal inline data AgentDefinitionInputCompactionUnion {
        AgentCompactionOptions(Box<AgentCompactionOptions>),
        LiteralType(Bool<false>),
    }
}

record! {
    exported named host AgentDefinitionInput {
        readonly experimental_code_mode: AgentDefinitionInputExperimentalCodeModeUnion =>
            "experimentalCodeMode", "Option::is_none";
        #[doc = "Stable code-owned identity used by traces and catalogs."]
        readonly id: String => "id";
        #[doc = "Human-readable display name; defaults to `id`."]
        readonly name: String => "name", "Option::is_none";
        readonly description: String => "description", "Option::is_none";
        #[doc = "Provider route; defaults to `codex`."]
        readonly provider: String => "provider", "Option::is_none";
        #[doc = "Provider model id; defaults to `gpt-5.6-luna`."]
        readonly model: String => "model", "Option::is_none";
        #[doc = "Provider reasoning effort. Omitted means no preference."]
        #[doc = ""]
        #[doc = "Pure pass-through: omitted, no effort field reaches the wire request at"]
        #[doc = "all; set, the exact string is forwarded to the provider's own effort"]
        #[doc = "field verbatim. The SDK never validates it against a ladder or invents a"]
        #[doc = "default — an unsupported value is the provider's rejection to make, in"]
        #[doc = "its own error shape, not a guess this package would get stale."]
        readonly effort: String => "effort", "Option::is_none";
        #[doc = "Requested output budget; omission uses the selected model's declared default/cap."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        readonly context_window: f64 => "contextWindow", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        readonly input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        #[doc = "The agent's stable system instructions."]
        readonly instructions: String => "instructions";
        #[doc = "Execution policy; defaults to `basic`."]
        readonly mode: AgentMode => "mode", "Option::is_none";
        #[doc = "Host-executed tools owned by this definition."]
        readonly tools: ReadonlyArray<ToolDefinition<Any>> => "tools", "Option::is_none";
        #[doc = "Provider-executed tools such as web search or image generation."]
        readonly native_tools: ReadonlyArray<NativeToolSchema> => "nativeTools", "Option::is_none";
        #[doc = "Inline web skills and/or lazy providers such as filesystem discovery."]
        readonly skills: ReadonlyArray<SkillSource> => "skills", "Option::is_none";
        #[doc = "Optional allowlist resolved across definition and per-session skill sources."]
        readonly skill_ids: ReadonlyArray<String> => "skillIds", "Option::is_none";
        #[doc = "Progressive-disclosure catalog and resource limits."]
        readonly skill_options: AgentSkillOptions => "skillOptions", "Option::is_none";
        #[doc = "Model-visible context this agent always recomputes before a model round."]
        #[doc = ""]
        #[doc = "Sections are platform-neutral callbacks. A filesystem-backed one (project"]
        #[doc = "instruction files, working-tree state) is built by a platform package and"]
        #[doc = "mounted here or per session."]
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections", "Option::is_none";
        readonly tool_choice: ToolChoice => "toolChoice", "Option::is_none";
        #[doc = "Constrain visible model output to plain text or a named JSON Schema."]
        readonly output_format: ModelOutputFormat => "outputFormat", "Option::is_none";
        #[doc = "Model steps per prompt; defaults to 'auto' (no step ceiling). Set a number to opt in to a cap."]
        readonly max_turns: AgentDefinitionInputMaxTurnsUnion => "maxTurns", "Option::is_none";
        #[doc = "Host tool calls per prompt; defaults to 'auto' (no cap). Set a number to opt in to a cap."]
        readonly max_tool_calls: AgentDefinitionInputMaxToolCallsUnion => "maxToolCalls", "Option::is_none";
        #[doc = "Public progress narration policy; defaults to `auto` (caller-defined style)."]
        readonly commentary: AgentDefinitionInputCommentaryValue => "commentary", "Option::is_none";
        #[doc = "Durable task facts injected outside compactable conversation history."]
        readonly memory: AgentMemoryConfigInput => "memory", "Option::is_none";
        #[doc = "Automatic context checkpointing; false disables it. Defaults to enabled."]
        readonly compaction: AgentDefinitionInputCompactionUnion => "compaction", "Option::is_none";
        #[doc = "Extra headers/body fields for this agent's provider requests;"]
        #[doc = "this agent's value wins where it collides with the route's own."]
        readonly provider_options: AgentProviderOptions => "providerOptions", "Option::is_none";
    }
}

union! {
    internal inline host AgentDefinitionExperimentalCodeModeUnion {
        LiteralType(Bool<true>),
        ExperimentalCodeModeConfig(Box<ExperimentalCodeModeConfig>),
    }
}

union! {
    internal inline data AgentDefinitionDescriptionUnion {
        String(String),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionEffortUnion {
        ReasoningEffort(Box<ReasoningEffort>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionMaxTokensUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionContextWindowUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionInputModalitiesUnion {
        TypeOperator(ReadonlyArray<ModelModality>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionSkillIdsUnion {
        TypeOperator(ReadonlyArray<String>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionToolChoiceUnion {
        ToolChoice(Box<ToolChoice>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionOutputFormatUnion {
        ModelOutputFormat(Box<ModelOutputFormat>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data AgentDefinitionMaxTurnsUnion {
        Number(f64),
        Auto(AgentDefinitionInputMaxTurnsAutoValue),
    }
}

union! {
    internal inline data AgentDefinitionMaxToolCallsUnion {
        Number(f64),
        Auto(AgentDefinitionInputMaxTurnsAutoValue),
    }
}

union! {
    internal inline data AgentDefinitionCompactionUnion {
        AgentCompactionConfig(Box<AgentCompactionConfig>),
        LiteralType(Bool<false>),
    }
}

union! {
    internal inline data AgentDefinitionProviderOptionsUnion {
        AgentProviderOptions(Box<AgentProviderOptions>),
        Undefined(Undefined),
    }
}

record! {
    exported named host AgentDefinition {
        readonly experimental_code_mode: AgentDefinitionExperimentalCodeModeUnion => "experimentalCodeMode",
            "Option::is_none";
        readonly id: String => "id";
        readonly name: String => "name";
        readonly description: AgentDefinitionDescriptionUnion => "description";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly effort: AgentDefinitionEffortUnion => "effort";
        readonly max_tokens: AgentDefinitionMaxTokensUnion => "maxTokens";
        readonly context_window: AgentDefinitionContextWindowUnion => "contextWindow";
        readonly input_modalities: AgentDefinitionInputModalitiesUnion => "inputModalities";
        readonly instructions: String => "instructions";
        readonly mode: AgentMode => "mode";
        readonly tools: ReadonlyArray<ToolDefinition<Any>> => "tools";
        readonly native_tools: ReadonlyArray<NativeToolSchema> => "nativeTools";
        readonly skills: ReadonlyArray<SkillSource> => "skills";
        readonly skill_ids: AgentDefinitionSkillIdsUnion => "skillIds";
        readonly skill_options: ResolvedAgentSkillOptions => "skillOptions";
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections";
        readonly tool_choice: AgentDefinitionToolChoiceUnion => "toolChoice";
        readonly output_format: AgentDefinitionOutputFormatUnion => "outputFormat";
        readonly max_turns: AgentDefinitionMaxTurnsUnion => "maxTurns";
        readonly max_tool_calls: AgentDefinitionMaxToolCallsUnion => "maxToolCalls";
        readonly commentary: AgentDefinitionInputCommentaryValue => "commentary";
        readonly memory: AgentMemoryConfig => "memory";
        readonly compaction: AgentDefinitionCompactionUnion => "compaction";
        readonly provider_options: AgentDefinitionProviderOptionsUnion => "providerOptions";
    }
}

record! {
    exported named host DefinedAgent extends [AgentDefinition] flatten [base: AgentDefinition] {
        #[doc = "Start an isolated, multi-turn conversation for this definition."]
        method create_session: JsFn<(Arg<symbols::Options, AgentSessionOptions>,), AgentSession> => "createSession";
        #[doc = "Resume a snapshot without manually hydrating history and memory."]
        method resume_session: JsFn<(Arg<symbols::Options, AgentResumeSessionOptions>,), AgentSession> =>
            "resumeSession";
        #[doc = "Derive a definition while preserving all unspecified settings."]
        method with: JsFn<(Arg<symbols::Overrides, AgentDefinitionOverrides>,), DefinedAgent> => "with";
    }
}

literals! {
    internal inline AgentDefinitionOverridesValueArgument2Value {
        Id => "id",
    }
}

alias! {
    exported AgentDefinitionOverrides = Partial<Omit<AgentDefinitionInput,
        AgentDefinitionOverridesValueArgument2Value>>;
}

record! {
    internal inline data CloneAgentOverridesPart2Shape {
        readonly id: String => "id";
    }
}

alias! {
    exported CloneAgentOverrides = And<AgentDefinitionOverrides, CloneAgentOverridesPart2Shape>;
}

record! {
    internal named host DefinedAgentValue extends [AgentDefinition] flatten [base: AgentDefinition] {
    }
}

publish_schema! {
    emit {
        link(type_only [[ExperimentalCodeModeConfig]] from "../tool/code-mode.ts");
        link(type_only [[ModelOutputFormat], [ToolChoice], [NativeToolSchema], [ModelModality]] from
            "../../contract/index.ts");
        link(type_only [[ReasoningEffortId as ReasoningEffort]] from "../../primitives/index.ts");
        link(type_only [[AgentMode]] from "../mode/run-agent.ts");
        link(type_only [[ToolDefinition]] from "../tool/definition.ts");
        link(type_only [[ContextSection]] from "../context/types.ts");
        link(mixed [[type AgentSkillOptions], [type ResolvedAgentSkillOptions], [type SkillSource]] from
            "../skill/index.ts");
        link(mixed [[type AgentCompactionConfig], [type AgentCompactionOptions]] from "../memory/compaction-config.ts");
        link(mixed [[type AgentMemoryConfig], [type AgentMemoryConfigInput]] from "../memory/memory.ts");
        section();
        binding([type AgentResumeSessionOptions] ",");
        binding([type AgentSessionOptions] ",");
        section();
        item(AgentProviderOptions);
        item(AgentDefinitionInput);
        item(AgentDefinition);
        item(DefinedAgent);
        item(AgentDefinitionOverrides);
        item(CloneAgentOverrides);
        item(DefinedAgentValue);
    }
}
