//! Core contract schema for `agent/memory/persistence-types.ts`.

use crate::public_types::contracts::agent::memory::state::AgentMemorySnapshot;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(host Error => "Error");

record! {
    exported named host MemoryStoreOptions {
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger";
    }
}

record! {
    exported named data MemoryLoadResult {
        readonly snapshot: AgentMemorySnapshot => "snapshot";
        readonly revision: String => "revision";
    }
}

union! {
    internal inline data MemoryCommitInputExpectedRevisionUnion {
        String(String),
        Null(Null),
    }
}

record! {
    exported named data MemoryCommitInput {
        readonly key: String => "key";
        readonly snapshot: AgentMemorySnapshot => "snapshot";
        readonly expected_revision: MemoryCommitInputExpectedRevisionUnion => "expectedRevision";
    }
}

record! {
    exported named data MemoryCommitResult {
        readonly revision: String => "revision";
    }
}

literals! {
    internal inline MemoryStoreKindValue {
        MemoryStore => "memory-store",
    }
}

union! {
    internal inline data MemoryStoreLoadResultValueUnion {
        MemoryLoadResult(Box<MemoryLoadResult>),
        Undefined(Undefined),
    }
}

record! {
    exported named host MemoryStore {
        readonly kind: MemoryStoreKindValue => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly load: JsFn<(Arg<symbols::Key, String>, Arg<symbols::Options, MemoryStoreOptions>,),
            Promise<MemoryStoreLoadResultValueUnion>> => "load";
        readonly commit: JsFn<(Arg<symbols::Input, MemoryCommitInput>, Arg<symbols::Options,
            MemoryStoreOptions>,), Promise<MemoryCommitResult>> => "commit";
    }
}

literals! {
    internal inline MemoryStoreDefinitionArgument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

alias! {
    exported MemoryStoreDefinition = Omit<MemoryStore, MemoryStoreDefinitionArgument2Value>;
}

literals! {
    internal inline MemoryScopeConversationKindValue {
        Conversation => "conversation",
    }
}

record! {
    internal inline data MemoryScopeConversationShape {
        readonly kind: MemoryScopeConversationKindValue => "kind";
        readonly namespace: String => "namespace";
    }
}

literals! {
    internal inline MemoryScopeFixedKindValue {
        Fixed => "fixed",
    }
}

record! {
    internal inline data MemoryScopeFixedShape {
        readonly kind: MemoryScopeFixedKindValue => "kind";
        readonly key: String => "key";
        readonly shared_across_sessions: Bool<true> => "sharedAcrossSessions";
    }
}

literals! {
    internal inline TeamScopeKind { Team => "team", }
}
record! {
    internal inline data TeamScope {
        readonly kind: TeamScopeKind => "kind";
        readonly namespace: String => "namespace";
    }
}
union! {
    exported named data MemoryScope {
        Team(Box<TeamScope>),
        Conversation(Box<MemoryScopeConversationShape>),
        Fixed(Box<MemoryScopeFixedShape>),
    }
}

literals! {
    internal inline MemoryBindingRequirementValue {
        Required => "required",
        BestEffort => "best-effort",
    }
}

record! {
    exported named host MemoryBinding {
        readonly store: MemoryStore => "store";
        readonly binding_id: String => "bindingId";
        readonly scope: MemoryScope => "scope";
        readonly requirement: MemoryBindingRequirementValue => "requirement";
    }
}

record! {
    exported named host CapturedMemoryBinding extends [MemoryBinding] flatten [base: MemoryBinding] {
    }
}

literals! {
    internal inline MemoryLoadStateLoadedStatusValue {
        Loaded => "loaded",
    }
}

record! {
    internal inline data MemoryLoadStateLoadedShape {
        readonly status: MemoryLoadStateLoadedStatusValue => "status";
        readonly snapshot: AgentMemorySnapshot => "snapshot";
        readonly revision: String => "revision";
    }
}

literals! {
    internal inline MemoryLoadStateNotFoundStatusValue {
        NotFound => "not-found",
    }
}

record! {
    internal inline data MemoryLoadStateNotFoundShape {
        readonly status: MemoryLoadStateNotFoundStatusValue => "status";
        readonly revision: Null => "revision";
    }
}

literals! {
    internal inline MemoryLoadStateDisabledStatusValue {
        Disabled => "disabled",
    }
}

record! {
    internal inline host MemoryLoadStateDisabledShape {
        readonly status: MemoryLoadStateDisabledStatusValue => "status";
        readonly error: Error => "error";
    }
}

union! {
    exported named host MemoryLoadState {
        Loaded(Box<MemoryLoadStateLoadedShape>),
        NotFound(Box<MemoryLoadStateNotFoundShape>),
        Disabled(Box<MemoryLoadStateDisabledShape>),
    }
}

literals! {
    internal inline MemoryCommitStateCommittedStatusValue {
        Committed => "committed",
    }
}

record! {
    internal inline data MemoryCommitStateCommittedShape {
        readonly status: MemoryCommitStateCommittedStatusValue => "status";
        readonly revision: String => "revision";
    }
}

record! {
    internal inline host MemoryCommitStateDisabledShape {
        readonly status: MemoryLoadStateDisabledStatusValue => "status";
        readonly error: Error => "error";
    }
}

union! {
    exported named host MemoryCommitState {
        Committed(Box<MemoryCommitStateCommittedShape>),
        Disabled(Box<MemoryCommitStateDisabledShape>),
    }
}

literals! {
    internal inline RuntimeMemoryPersistenceCommitInputArgument2Value {
        Snapshot => "snapshot",
        ExpectedRevision => "expectedRevision",
    }
}

record! {
    exported named host RuntimeMemoryPersistence {
        readonly binding_id: String => "bindingId";
        method load: JsFn<(Arg<symbols::ConversationId, String>, Arg<symbols::Signal, AbortSignal>,
            Arg<symbols::Logger, SdkLogger>,), Promise<MemoryLoadState>> => "load";
        method commit: JsFn<(Arg<symbols::ConversationId, String>, Arg<symbols::Input,
            Pick<MemoryCommitInput, RuntimeMemoryPersistenceCommitInputArgument2Value>>, Arg<symbols::Signal,
            AbortSignal>, Arg<symbols::Logger, SdkLogger>,), Promise<MemoryCommitState>> => "commit";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[AgentMemorySnapshot]] from "./memory.ts");
        item(MemoryStoreOptions);
        item(MemoryLoadResult);
        item(MemoryCommitInput);
        item(MemoryCommitResult);
        item(MemoryStore);
        item(MemoryStoreDefinition);
        item(MemoryScope);
        item(MemoryBinding);
        item(CapturedMemoryBinding);
        item(MemoryLoadState);
        item(MemoryCommitState);
        item(RuntimeMemoryPersistence);
    }
}
