//! Core contract schema for `agent/team/team-runtime-types.ts`.

use crate::public_types::AgentMemberOutcome;
use crate::public_types::LinkAgentOptions;
use crate::public_types::contracts::agent::team::contracts::TeamSessionPort;
use crate::public_types::contracts::agent::team::contracts::TeamToolAccess;
use crate::public_types::*;
schema_ref!(host TeamWakeState => "TeamWakeState");

literals! {
    internal inline LocalMemberRuntimeKindValue {
        Local => "local",
    }
}

literals! {
    internal inline LocalMemberRuntimeRoleValue {
        Lead => "lead",
        Peer => "peer",
    }
}

union! {
    internal inline data LocalMemberRuntimeAccessUnion {
        TeamToolAccess(Box<TeamToolAccess>),
        LiteralType(Bool<false>),
    }
}

union! {
    internal inline host LocalMemberRuntimeWakeTaskUnion {
        Promise(Promise<Void>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host LocalMemberRuntimeWakeControllerUnion {
        AbortController(Box<AbortController>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data LocalMemberRuntimeErrorUnion {
        String(String),
        Undefined(Undefined),
    }
}

union! {
    internal inline data LocalMemberRuntimeOutcomeUnion {
        AgentMemberOutcome(Box<AgentMemberOutcome>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host LocalMemberRuntimePendingStartUnion {
        Promise(Promise<Void>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host LocalMemberRuntimeSteerControllerUnion {
        AbortController(Box<AbortController>),
        Undefined(Undefined),
    }
}

record! {
    exported named host LocalMemberRuntime {
        readonly kind: LocalMemberRuntimeKindValue => "kind";
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
        readonly instructions: String => "instructions", "Option::is_none";
        readonly role: LocalMemberRuntimeRoleValue => "role";
        #[doc = "Which team verbs it was attached with; shapes its routing guidance."]
        readonly access: LocalMemberRuntimeAccessUnion => "access";
        readonly session: TeamSessionPort => "session";
        readonly wake_state: TeamWakeState => "wakeState", "Option::is_none";
        mutable wake_task: LocalMemberRuntimeWakeTaskUnion => "wakeTask";
        mutable wake_controller: LocalMemberRuntimeWakeControllerUnion => "wakeController";
        mutable error: LocalMemberRuntimeErrorUnion => "error";
        #[doc = "How its last run ended, for a coordinator that did not await the run."]
        mutable outcome: LocalMemberRuntimeOutcomeUnion => "outcome";
        #[doc = "Set while the host is holding this member back, and resolved when it lets"]
        #[doc = "it start. See {@link AgentTeam.markPending}."]
        mutable pending_start: LocalMemberRuntimePendingStartUnion => "pendingStart";
        #[doc = "Aborted when the user steers something into this member mid-turn."]
        #[doc = ""]
        #[doc = "A member parked in `wait_agents` is not listening to its own conversation:"]
        #[doc = "the wait is bounded by its own budget, so a correction typed while it waits"]
        #[doc = "sits unread for as long as that budget lasts. Codex's `wait_agent` \"ends"]
        #[doc = "early when new user input is steered into the active turn\" for the same"]
        #[doc = "reason. Replaced after each notification, so one interruption ends one"]
        #[doc = "wait."]
        mutable steer_controller: LocalMemberRuntimeSteerControllerUnion => "steerController";
    }
}

literals! {
    internal inline RemoteMemberRuntimeKindValue {
        Remote => "remote",
    }
}

literals! {
    internal inline RemoteMemberRuntimeRoleValue {
        Peer => "peer",
    }
}

literals! {
    internal inline RemoteMemberRuntimeTransportKeyValue {
        Transport => "transport",
    }
}

union! {
    internal inline data RemoteMemberRuntimeErrorUnion {
        String(String),
        Undefined(Undefined),
    }
}

record! {
    exported named host RemoteMemberRuntime {
        mutable outcome: AgentMemberOutcome => "outcome", "Option::is_none";
        readonly kind: RemoteMemberRuntimeKindValue => "kind";
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
        readonly role: RemoteMemberRuntimeRoleValue => "role";
        readonly transport: Index<LinkAgentOptions, RemoteMemberRuntimeTransportKeyValue> => "transport";
        mutable tail: Promise<Void> => "tail";
        mutable pending: f64 => "pending";
        readonly controllers: Set<AbortController> => "controllers";
        mutable error: RemoteMemberRuntimeErrorUnion => "error";
    }
}

union! {
    exported named host AddressableMember {
        LocalMemberRuntime(Box<LocalMemberRuntime>),
        RemoteMemberRuntime(Box<RemoteMemberRuntime>),
    }
}

publish_schema! {
    emit {
        link(type_only [[TeamWakeState]] from "../../internal/rust-runtime/index.ts");
        link(type_only [[TeamSessionPort], [TeamToolAccess]] from "./contracts.ts");
        link(type_only [[AgentMemberOutcome], [LinkAgentOptions]] from "./types.ts");
        item(LocalMemberRuntime);
        item(RemoteMemberRuntime);
        item(AddressableMember);
    }
}
