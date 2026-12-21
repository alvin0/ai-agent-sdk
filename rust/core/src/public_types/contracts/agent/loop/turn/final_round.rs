//! Core contract schema for `agent/loop/turn/final-round.ts`.

use crate::public_types::contracts::agent::r#loop::event_types::AgentEvent;
use crate::public_types::contracts::agent::r#loop::event_types::AgentMaintenanceEvent;
use crate::public_types::contracts::agent::r#loop::event_types::TurnOutcome;
use crate::public_types::contracts::agent::r#loop::turn::types::RoundResult;
use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::agent::trace::types::TraceRef;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::*;
schema_ref!(host RequestRetryState => "RequestRetryState");

alias! {
    internal FinalRound = RoundResult;
}

record! {
    internal inline data FinalRoundContextPart2PositionResultShape {
        mutable work_step: f64 => "workStep";
        mutable finalizing: bool => "finalizing";
    }
}

literals! {
    internal inline FinalRoundContextPart2AdmissionStopResultIndexedAccessTypeKeyValue {
        Reason => "reason",
    }
}

union! {
    internal inline data FinalRoundContextPart2AdmissionStopResultUnion {
        IndexedAccessType(Index<TurnOutcome, FinalRoundContextPart2AdmissionStopResultIndexedAccessTypeKeyValue>),
        Undefined(Undefined),
    }
}

record! {
    internal inline host FinalRoundContextPart2Shape {
        mutable options: RunTurnOptions => "options";
        mutable signal: AbortSignal => "signal";
        mutable emit: JsFn<(Arg<symbols::Event, AgentEvent>,), Promise<Void>> => "emit";
        mutable emit_maintenance: JsFn<(Arg<symbols::Event, AgentMaintenanceEvent>,), Promise<Void>> =>
            "emitMaintenance";
        mutable root: TraceRef => "root";
        mutable turn: f64 => "turn";
        mutable steps: f64 => "steps";
        mutable retried_rounds: f64 => "retriedRounds";
        mutable text: String => "text";
        mutable model_call_reports: Vec<ModelCallReport> => "modelCallReports";
        mutable position: JsFn<(), FinalRoundContextPart2PositionResultShape> => "position";
        mutable admission_stop: JsFn<(OptArg<symbols::PendingReport, ModelCallReport>,),
            FinalRoundContextPart2AdmissionStopResultUnion> => "admissionStop";
    }
}

alias! {
    exported FinalRoundContext = And<RequestRetryState, FinalRoundContextPart2Shape>;
}

publish_schema! {
    emit {
        link(type_only [[ModelCallReport]] from "../../../observation/index.ts");
        link(type_only [[TraceRef]] from "../../trace/trace.ts");
        link(type_only [[AgentEvent], [AgentMaintenanceEvent], [ExhaustedBudget], [TurnOutcome]] from "../types.ts");
        link(type_only [[RequestRetryState]] from "./request-round.ts");
        link(type_only [[RoundResult], [RunTurnOptions]] from "./types.ts");
        section();
        item(FinalRound);
        item(FinalRoundContext);
    }
}
