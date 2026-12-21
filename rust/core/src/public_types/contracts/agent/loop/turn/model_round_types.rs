//! Core contract schema for `agent/loop/turn/model-round-types.ts`.

use crate::public_types::contracts::agent::r#loop::event_types::AgentEvent;
use crate::public_types::contracts::agent::r#loop::event_types::AgentMaintenanceEvent;
use crate::public_types::contracts::agent::r#loop::turn::types::ModelRoundPhase;
use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::agent::trace::types::TraceRef;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");
schema_ref!(host BlockAssembler => "BlockAssembler");

record! {
    internal inline data ModelRoundInputPositionShape {
        readonly work_step: f64 => "workStep";
        readonly finalizing: bool => "finalizing";
    }
}

record! {
    exported named host ModelRoundInput {
        readonly options: RunTurnOptions => "options";
        readonly signal: AbortSignal => "signal";
        readonly emit: JsFn<(Arg<symbols::Event, AgentEvent>,), Promise<Void>> => "emit";
        readonly emit_maintenance: JsFn<(Arg<symbols::Event, AgentMaintenanceEvent>,), Promise<Void>> =>
            "emitMaintenance";
        readonly root: TraceRef => "root";
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
        readonly phase: ModelRoundPhase => "phase";
        readonly position: ModelRoundInputPositionShape => "position", "Option::is_none";
    }
}

record! {
    internal inline data ModelRoundContextPositionShape {
        readonly work_step: f64 => "workStep";
        readonly finalizing: bool => "finalizing";
    }
}

record! {
    exported named host ModelRoundContext extends [ModelRoundInput] flatten [base: ModelRoundInput] {
        readonly position: ModelRoundContextPositionShape => "position";
        readonly trace: TraceRef => "trace";
        readonly forced_final: bool => "forcedFinal";
        readonly final_output: bool => "finalOutput";
        readonly initial_messages: ReadonlyArray<Message> => "initialMessages";
        readonly after_tool_call_ids: ReadonlyArray<ToolCallId> => "afterToolCallIds";
        readonly generation: f64 => "generation";
        readonly entries: f64 => "entries";
    }
}

record! {
    exported named host ModelStreamResult {
        readonly assembler: BlockAssembler => "assembler";
        readonly model_call_report: ModelCallReport => "modelCallReport", "Option::is_none";
        readonly usage_required: bool => "usageRequired";
        readonly usage_unavailable: bool => "usageUnavailable";
    }
}

publish_schema! {
    emit {
        link(type_only [[Message]] from "../../../message/index.ts");
        link(type_only [[BlockAssembler]] from "../../../stream/index.ts");
        link(type_only [[ModelCallReport]] from "../../../observation/index.ts");
        link(type_only [[ToolCallId]] from "../../../primitives/index.ts");
        link(type_only [[TraceRef]] from "../../trace/trace.ts");
        link(type_only [[AgentEvent], [AgentMaintenanceEvent]] from "../types.ts");
        link(type_only [[ModelRoundPhase], [RunTurnOptions]] from "./types.ts");
        item(ModelRoundInput);
        item(ModelRoundContext);
        item(ModelStreamResult);
    }
}
