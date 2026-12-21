//! Core contract schema for `agent/team/rust-input-host.ts`.

use crate::public_types::AgentMemberOutcome;
use crate::public_types::AgentResponse;
use crate::public_types::WorkerRuntime;
use crate::public_types::*;
schema_ref!(host AgentTeam => "AgentTeam");

union! {
    internal inline data InputHostTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline host InputHostWorkerResultUnion {
        WorkerRuntime(Box<WorkerRuntime>),
        Undefined(Undefined),
    }
}

record! {
    exported named host InputHost {
        readonly team: AgentTeam => "team";
        readonly signal: AbortSignal => "signal";
        readonly timeout_ms: InputHostTimeoutMsUnion => "timeoutMs";
        readonly max_pending_inputs: f64 => "maxPendingInputs";
        method worker: JsFn<(Arg<symbols::Name, String>,), InputHostWorkerResultUnion> => "worker";
        method run: JsFn<(Arg<symbols::Runtime, WorkerRuntime>, Arg<symbols::Signal, AbortSignal>,),
            Promise<AgentResponse>> => "run";
        method report: JsFn<(Arg<symbols::Runtime, WorkerRuntime>, Arg<symbols::Summary, String>,
            Arg<symbols::Outcome, AgentMemberOutcome>,), Promise<Void>> => "report";
        method admit: JsFn<(Arg<symbols::Runtime, WorkerRuntime>,), Void> => "admit";
        method release_dependents: JsFn<(Arg<symbols::Runtime, WorkerRuntime>,), Promise<Void>> => "releaseDependents";
    }
}

record! {
    internal inline host InputBindingOutstandingResultItemShape {
        mutable name: String => "name";
        mutable settled: Promise<Void> => "settled";
    }
}

record! {
    internal named host InputBinding {
        method outstanding: JsFn<(), Vec<InputBindingOutstandingResultItemShape>> => "outstanding";
        method cancel: JsFn<(Arg<symbols::Target, String>,), Void> => "cancel";
        method when_idle: JsFn<(Arg<symbols::Target, String>, OptArg<symbols::Signal, AbortSignal>,),
            Promise<Void>> => "whenIdle";
        method enqueue: JsFn<(Arg<symbols::From, String>, Arg<symbols::Target, String>,
            Arg<symbols::Message2, String>, Arg<symbols::Interrupt, bool>,), Void> => "enqueue";
    }
}

publish_schema! {
    emit {
        link(type_only [[AgentResponse]] from "../define/session.ts");
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[AgentMemberOutcome]] from "./types.ts");
        link(type_only [[WorkerRuntime]] from "./managed-types.ts");
        section();
        item(InputHost);
        item(InputBinding);
    }
}
