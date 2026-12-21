//! Core contract schema for `agent/team/managed-join-host.ts`.

use crate::public_types::WorkerRuntime;
use crate::public_types::*;
schema_ref!(host ManagedSettlements => "ManagedSettlements");
schema_ref!(host AgentTeam => "AgentTeam");
schema_ref!(host AgentSession => "AgentSession");

union! {
    internal inline host JoinHostJoinCollaborationResultUnion {
        Promise(Promise<Void>),
        Undefined(Undefined),
    }
}

record! {
    internal named host JoinHost {
        readonly settlements: ManagedSettlements => "settlements";
        readonly team: AgentTeam => "team";
        readonly lead_name: String => "leadName";
        method lead: JsFn<(), AgentSession> => "lead";
        method workers: JsFn<(), ReadonlyArray<WorkerRuntime>> => "workers";
        method preparing: JsFn<(), ReadonlyArray<Unknown>> => "preparing";
        method worker_busy: JsFn<(Arg<symbols::Runtime, WorkerRuntime>,), bool> => "workerBusy";
        method has_inputs: JsFn<(), bool> => "hasInputs";
        method needs_synthesis: JsFn<(), bool> => "needsSynthesis";
        method closing: JsFn<(), ReadonlyArray<Promise<Unknown>>> => "closing";
        method join_members: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<Void>> => "joinMembers";
        method join_collaboration: JsFn<(OptArg<symbols::Signal, AbortSignal>,),
            JoinHostJoinCollaborationResultUnion> => "joinCollaboration";
    }
}

publish_schema! {
    emit {
        link(type_only [[AgentSession]] from "../define/session.ts");
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[ManagedSettlements]] from "./managed-settlements.ts");
        link(type_only [[WorkerRuntime]] from "./managed-types.ts");
        section();
        item(JoinHost);
    }
}
