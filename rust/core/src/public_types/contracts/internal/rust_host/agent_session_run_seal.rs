//! Core contract schema for `internal/rust-host/agent-session-run-seal.ts`.

use crate::public_types::AgentResponse;
use crate::public_types::contracts::agent::accounting::delivery_types::RunReport;
use crate::public_types::contracts::agent::accounting::delivery_types::ToolSourceRunReference;
use crate::public_types::contracts::agent::mode::run_agent_contract::AgentRunEvent;
use crate::public_types::*;
schema_ref!(host RunLedger => "RunLedger");
schema_ref!(host RunEventBuffer => "RunEventBuffer"; P1);
schema_ref!(host Deferred => "Deferred"; P1);
schema_ref!(host RuntimeLeaseState => "RuntimeLeaseState");

literals! {
    internal inline RuntimeRunSealInputTerminalArgument2Value {
        Seal => "seal",
    }
}

record! {
    internal named host RuntimeRunSealInput {
        readonly ledger: RunLedger => "ledger";
        readonly buffer: RunEventBuffer<AgentRunEvent> => "buffer";
        readonly report: Deferred<RunReport> => "report";
        readonly result: Deferred<AgentResponse> => "result";
        readonly tool_sources: Deferred<ReadonlyArray<ToolSourceRunReference>> => "toolSources";
        readonly current_tool_sources: JsFn<(), ReadonlyArray<ToolSourceRunReference>> => "currentToolSources";
        readonly terminal: Pick<RuntimeLeaseState, RuntimeRunSealInputTerminalArgument2Value> => "terminal";
        readonly abort: JsFn<(), Void> => "abort";
        readonly release: JsFn<(), Void> => "release";
    }
}

publish_schema! {
    emit {
        link(type_only [[RunLedger]] from "../../agent/accounting/ledger.ts");
        link(type_only [[RunEventBuffer]] from "../../agent/accounting/event-buffer.ts");
        link(type_only [[RunReport], [ToolSourceRunReference]] from "../../agent/accounting/delivery-types.ts");
        section();
        link(type_only [[AgentRunEvent]] from "../../agent/mode/run-agent.ts");
        link(type_only [[AgentResponse]] from "../../agent/define/session-contract.ts");
        link(type_only [[Deferred]] from "./agent-session-common.ts");
        link(type_only [[RuntimeLeaseState]] from "../rust-runtime/index.ts");
        item(RuntimeRunSealInput);
    }
}
