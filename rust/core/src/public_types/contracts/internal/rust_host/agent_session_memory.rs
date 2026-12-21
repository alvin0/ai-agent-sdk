//! Core contract schema for `internal/rust-host/agent-session-memory.ts`.

use crate::public_types::contracts::agent::memory::persistence_types::MemoryLoadState;
use crate::public_types::*;
schema_ref!(host AgentMemory => "AgentMemory");
schema_ref!(host RunLedger => "RunLedger");

record! {
    exported named host PreparedRuntimeMemory {
        readonly state: MemoryLoadState => "state";
        readonly memory: AgentMemory => "memory", "Option::is_none";
    }
}

record! {
    internal inline host ContextShape {
        mutable signal: AbortSignal => "signal";
        mutable ledger: RunLedger => "ledger";
    }
}

alias! {
    internal Context = ContextShape;
}

literals! {
    internal inline StoreContextLoggerValueSourceKeyValue {
        ModelInvocation => "modelInvocation",
    }
}

literals! {
    internal inline StoreContextLoggerValueKeyValue {
        Logger => "logger",
    }
}

record! {
    internal inline host StoreContextShape {
        mutable logger: NonNullable<Index<Index<RunLedger, StoreContextLoggerValueSourceKeyValue>,
            StoreContextLoggerValueKeyValue>> => "logger";
        mutable signal: AbortSignal => "signal";
    }
}

record! {
    internal inline data StoreResultValueShape {
        mutable status: String => "status";
        mutable error: Unknown => "error", "Option::is_none";
    }
}

alias! {
    internal Store = JsFn<(Arg<symbols::Context, StoreContextShape>,), Promise<StoreResultValueShape>>;
}

literals! {
    internal inline CommitStateArgument2StatusValue {
        Disabled => "disabled",
    }
}

record! {
    internal inline data CommitStateArgument2Shape {
        readonly status: CommitStateArgument2StatusValue => "status";
    }
}

alias! {
    internal CommitState = Exclude<MemoryLoadState, CommitStateArgument2Shape>;
}

publish_schema! {
    emit {
        binding([type AgentMemoryConfig] ",");
        binding([type AgentMemorySnapshot] "");
        section();
        link(type_only [[RunLedger]] from "../../agent/accounting/ledger.ts");
        link(type_only [[RunAccountingPort]] from "../../agent/accounting/contracts.ts");
        link(type_only [[MemoryLoadState], [RuntimeMemoryPersistence]] from "../../agent/memory/persistence-types.ts");
        section();
        binding([type UserMessage] "");
        section();
        link(type_only [[History]] from "../../agent/history/history.ts");
        section();
        item(PreparedRuntimeMemory);
        item(Context);
        item(Store);
        item(CommitState);
        link(type_export [[Store]]);
    }
}
