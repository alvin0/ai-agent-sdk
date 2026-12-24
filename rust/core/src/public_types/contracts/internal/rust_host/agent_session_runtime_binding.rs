//! Core contract schema for `internal/rust-host/agent-session-runtime-binding.ts`.

use crate::public_types::AgentInput;
use crate::public_types::AgentInvocationOptions;
use crate::public_types::AgentRunHandle;
use crate::public_types::contracts::agent::accounting::report::LegacyRunReport;
use crate::public_types::contracts::agent::memory::persistence_types::{
    CapturedMemoryBinding, RuntimeMemoryPersistence,
};
use crate::public_types::contracts::agent::tool::output_budget::types::SpillStore;
use crate::public_types::contracts::agent::tool::source_types::ToolSourceRunReference;
use crate::public_types::contracts::agent::tool::source_types::ToolSourceRunSnapshot;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::*;
schema_ref!(data CallConfig [CallConfig] => "CallConfig");
schema_ref!(data CompactionResult [CompactionResult] => "CompactionResult");
schema_ref!(host AgentSession => "AgentSession");

literals! {
    internal inline RuntimeSessionConfigurationBase1ValueArgument2Value {
        Provider => "provider",
        Model => "model",
        ReasoningEffort => "reasoningEffort",
        MaxTokens => "maxTokens",
    }
}

record! {
    internal inline host OwnedMemoryStore {
        readonly binding: CapturedMemoryBinding => "binding";
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
    }
}

record! {
    exported named host RuntimeSessionConfiguration extends [Readonly<Pick<CallConfig,
        RuntimeSessionConfigurationBase1ValueArgument2Value>>] flatten [base: Readonly<Pick<CallConfig,
        RuntimeSessionConfigurationBase1ValueArgument2Value>>] {
        readonly one_shot: bool => "oneShot", "Option::is_none";
        readonly logger: JsFn<(Arg<symbols::Correlation, CorrelationContext>,), SdkLogger> => "logger",
            "Option::is_none";
        readonly prepare_tools: JsFn<(Arg<symbols::Signal, AbortSignal>, Arg<symbols::Logger, SdkLogger>,
            Arg<symbols::OccupiedNames, ReadonlyArray<String>>,), ToolSourceRunSnapshot> => "prepareTools",
            "Option::is_none";
        readonly memory: RuntimeMemoryPersistence => "memory", "Option::is_none";
        readonly owned_memory_store: OwnedMemoryStore => "ownedMemoryStore", "Option::is_none";
        readonly memory_binding_id: String => "memoryBindingId", "Option::is_none";
        readonly spill_store: SpillStore => "spillStore", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeSessionRunHandlePart2SealResultKeyValue {
        Report => "report",
    }
}

record! {
    internal inline host RuntimeSessionRunHandlePart2Shape {
        readonly trace_id: String => "traceId";
        readonly tool_source_snapshots: Promise<ReadonlyArray<ToolSourceRunReference>> => "toolSourceSnapshots";
        readonly events_settled: Promise<Void> => "eventsSettled";
        method abort: JsFn<(OptArg<symbols::Reason, Unknown>,), Void> => "abort";
        method seal: JsFn<(), Index<AgentRunHandle, RuntimeSessionRunHandlePart2SealResultKeyValue>> => "seal";
    }
}

alias! {
    exported RuntimeSessionRunHandle = And<AgentRunHandle, RuntimeSessionRunHandlePart2Shape>;
}

alias! {
    internal RuntimeStream = JsFn<(Arg<symbols::Input, AgentInput>, Arg<symbols::Invocation,
        AgentInvocationOptions>, OptArg<symbols::AdditionalInstructions, String>,), AgentRunHandle>;
}

alias! {
    internal RuntimePendingStream = JsFn<(Arg<symbols::Invocation, AgentInvocationOptions>,), AgentRunHandle>;
}

union! {
    internal inline data RuntimeCompactionOutcomeResultUnion {
        CompactionResult(Box<CompactionResult>),
        Null(Null),
    }
}

record! {
    exported named data RuntimeCompactionOutcome {
        readonly result: RuntimeCompactionOutcomeResultUnion => "result";
        readonly report: LegacyRunReport => "report";
        readonly failure: Unknown => "failure", "Option::is_none";
    }
}

alias! {
    internal RuntimeCompact = JsFn<(Arg<symbols::Invocation, AgentInvocationOptions>,),
        Promise<RuntimeCompactionOutcome>>;
}

alias! {
    internal Binding = GenericFn<symbols::T, Unconstrained, (Arg<symbols::Operation, String>,
        Arg<symbols::Session, AgentSession>, OptArg<symbols::Args, Unknown>,), Parameter<symbols::T>>;
}

publish_schema! {
    emit {
        link(type_only [[CallConfig]] from "../../contract/index.ts");
        link(type_only [[CorrelationContext]] from "../../observation/index.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[CapturedMemoryBinding], [RuntimeMemoryPersistence]] from
            "../../agent/memory/persistence-types.ts");
        link(type_only [[SpillStore]] from "../../agent/tool/output-budget/types.ts");
        link(type_only [[ToolSourceRunReference], [ToolSourceRunSnapshot]] from "../../agent/tool/source-types.ts");
        link(type_only [[AgentSession]] from "../../agent/define/session.ts");
        link(type_only [[AgentInput], [AgentInvocationOptions], [AgentRunHandle]] from
            "../../agent/define/session-contract.ts");
        link(type_only [[CompactionResult]] from "../../agent/memory/compaction.ts");
        link(type_only [[LegacyRunReport]] from "../../agent/accounting/report.ts");
        item(RuntimeSessionConfiguration);
        item(RuntimeSessionRunHandle);
        item(RuntimeStream);
        item(RuntimePendingStream);
        item(RuntimeCompactionOutcome);
        item(RuntimeCompact);
        item(Binding);
    }
}
