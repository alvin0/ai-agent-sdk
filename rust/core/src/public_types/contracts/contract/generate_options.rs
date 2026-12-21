//! Core contract schema for `contract/generate-options.ts`.

use crate::public_types::contracts::contract::model_info::ModelModality;
use crate::public_types::contracts::contract::tool::ModelToolSchema;
use crate::public_types::contracts::contract::tool::ToolChoice;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::*;
schema_ref!(brand ReasoningEffortId [ReasoningEffortId] => "ReasoningEffortId");
schema_ref!(data ModelOutputFormat [ModelOutputFormat] => "ModelOutputFormat");

literals! {
    internal inline GenerateOptionsImagePolicyValue {
        Strict => "strict",
        Project => "project",
    }
}

record! {
    #[doc = "One fully assembled model request."]
    exported named host GenerateOptions {
        #[doc = "strict rejects text-only models with images; project permits lossy conversion."]
        readonly image_policy: GenerateOptionsImagePolicyValue => "imagePolicy", "Option::is_none";
        #[doc = "strict rejects document-incompatible models; project permits lossy conversion."]
        readonly document_policy: GenerateOptionsImagePolicyValue => "documentPolicy", "Option::is_none";
        #[doc = "Registered provider route, selecting the adapter instance."]
        mutable provider: String => "provider";
        #[doc = "Exact model id, passed to the provider verbatim."]
        #[doc = ""]
        #[doc = "Required, with no SDK-side default. Provider model lineups turn over faster"]
        #[doc = "than this package's release cadence, so any built-in default would eventually"]
        #[doc = "name a retired model and break for everyone who trusted it."]
        mutable model: String => "model";
        #[doc = "Adapter-owned reasoning effort selected for this exact model."]
        mutable reasoning_effort: ReasoningEffortId => "reasoningEffort", "Option::is_none";
        #[doc = "Ordered conversation messages, exactly as the provider will see them."]
        mutable messages: ReadonlyArray<Message> => "messages";
        #[doc = "System prompt text; adapters map it to the provider's system slot."]
        mutable system: String => "system", "Option::is_none";
        #[doc = "Host functions and provider-native tools offered to the model."]
        mutable tools: ReadonlyArray<ModelToolSchema> => "tools", "Option::is_none";
        #[doc = "Tool-selection constraint; omission means the provider's own default."]
        mutable tool_choice: ToolChoice => "toolChoice", "Option::is_none";
        #[doc = "Visible response format; omission uses the provider's ordinary text default."]
        mutable output_format: ModelOutputFormat => "outputFormat", "Option::is_none";
        mutable temperature: f64 => "temperature", "Option::is_none";
        mutable top_p: f64 => "topP", "Option::is_none";
        mutable max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Stop sequences; generation halts on any of them, and the string is excluded from output."]
        mutable stop: ReadonlyArray<String> => "stop", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        mutable context_window: f64 => "contextWindow", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        mutable input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        mutable signal: AbortSignal => "signal", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("One fully assembled model request — the single input every adapter receives.", "",
            "@module ai-agent-sdk/core/contract/generate-options");
        link(type_only [[Message]] from "../message/message.ts");
        link(type_only [[ReasoningEffortId]] from "../primitives/brand.ts");
        link(type_only [[ModelToolSchema], [ToolChoice]] from "./tool.ts");
        link(type_only [[ModelOutputFormat]] from "./output-format.ts");
        link(type_only [[ModelModality]] from "./model-info.ts");
        item(GenerateOptions);
    }
}
