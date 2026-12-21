//! Core contract schema for `agent/team/rust-progress-host.ts`.

use crate::public_types::contracts::agent::team::team_progress::TeamProgressState;
use crate::public_types::contracts::agent::team::team_progress::TeamProgressStopReason;
use crate::public_types::*;
schema_ref!(host AgentTeam => "AgentTeam");
schema_ref!(host AgentSession => "AgentSession");
schema_ref!(data ProgressRequest [ProgressRequest] => "ProgressRequest");

record! {
    exported named host ProgressHost {
        readonly team: AgentTeam => "team";
        readonly lead: String => "lead";
        readonly signal: AbortSignal => "signal";
        method session: JsFn<(), AgentSession> => "session";
        method workers: JsFn<(), ReadonlyArray<String>> => "workers";
        method busy: JsFn<(Arg<symbols::Name, String>,), bool> => "busy";
    }
}

union! {
    internal inline data ProgressBindingFinishOwnerUnion {
        Number(f64),
        Null(Null),
    }
}

record! {
    internal inline data ProgressBindingConfigureResultShape {
        mutable scheduled: bool => "scheduled";
        mutable interval_ms: f64 => "interval_ms", "Option::is_none";
        mutable targets: ReadonlyArray<String> => "targets", "Option::is_none";
    }
}

record! {
    internal named host ProgressBinding {
        mutable enabled: bool => "enabled";
        method begin: JsFn<(Arg<symbols::Signal, AbortSignal>,), f64> => "begin";
        method finish: JsFn<(Arg<symbols::Reason, TeamProgressStopReason>, OptArg<symbols::Owner,
            ProgressBindingFinishOwnerUnion>,), Void> => "finish";
        method state: JsFn<(), TeamProgressState> => "state";
        method configure: JsFn<(Arg<symbols::Request, ProgressRequest>,),
            ProgressBindingConfigureResultShape> => "configure";
        method stop: JsFn<(OptArg<symbols::Reason, TeamProgressStopReason>,), Void> => "stop";
        method dispose: JsFn<(), Void> => "dispose";
    }
}

publish_schema! {
    emit {
        link(type_only [[AgentSession]] from "../define/session.ts");
        section();
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[TeamProgressOptions], [TeamProgressState], [TeamProgressStopReason]] from
            "./team-progress.ts");
        section();
        link(type_only [[ProgressRequest]] from "./managed-progress-tool.ts");
        section();
        item(ProgressHost);
        item(ProgressBinding);
    }
}
