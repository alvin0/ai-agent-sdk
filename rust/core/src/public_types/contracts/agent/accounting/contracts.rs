//! Core contract schema for `agent/accounting/contracts.ts`.

use crate::public_types::contracts::agent::accounting::report::LegacyRunReport;
use crate::public_types::contracts::agent::accounting::report::TrackedOperationKind;
use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);

record! {
    exported named data ModelCallPolicyDecision {
        readonly report: ModelCallReport => "report";
        readonly usage_required: bool => "usageRequired";
        readonly usage_unavailable: bool => "usageUnavailable";
    }
}

record! {
    exported named data StartRunOperationInput {
        readonly operation_id: String => "operationId", "Option::is_none";
        readonly data: JsonObject => "data", "Option::is_none";
        readonly tool_call_id: String => "toolCallId", "Option::is_none";
    }
}

record! {
    exported named data EndRunOperationInput {
        readonly data: JsonObject => "data", "Option::is_none";
        readonly error: Unknown => "error", "Option::is_none";
    }
}

union! {
    internal inline data RunAccountingPortUsageStopUnion {
        ModelCallPolicyDecision(Box<ModelCallPolicyDecision>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "Inward instrumentation surface consumed by the agent runtime."]
    exported named host RunAccountingPort {
        #[doc = "First mandatory usage stop in this invocation, including maintenance calls."]
        readonly usage_stop: RunAccountingPortUsageStopUnion => "usageStop";
        readonly run_id: String => "runId";
        readonly trace_id: String => "traceId";
        readonly model_invocation: ModelInvocationContext => "modelInvocation";
        method start_operation: JsFn<(Arg<symbols::Kind, TrackedOperationKind>, OptArg<symbols::Input,
            StartRunOperationInput>,), String> => "startOperation";
        method end_operation: JsFn<(Arg<symbols::OperationId, String>, Arg<symbols::Status, OperationStatus>,
            OptArg<symbols::Input, EndRunOperationInput>,), Void> => "endOperation";
        method record_model_call: JsFn<(Arg<symbols::Report, ModelCallReport>, Arg<symbols::Request,
            GenerateOptions>,), Promise<ModelCallPolicyDecision>> => "recordModelCall";
        method record_error: JsFn<(Arg<symbols::Error, Unknown>,), Void> => "recordError";
        method finalize: JsFn<(Arg<symbols::Status, OperationStatus>, Arg<symbols::Completed, bool>,
            OptArg<symbols::Error, Unknown>,), Promise<LegacyRunReport>> => "finalize";
    }
}

publish_schema! {
    emit {
        link(type_only [[GenerateOptions]] from "../../contract/index.ts");
        link(type_only [[JsonObject]] from "../../primitives/index.ts");
        link(type_only [[ModelCallReport], [ModelInvocationContext], [OperationStatus]] from
            "../../observation/index.ts");
        link(type_only [[LegacyRunReport], [TrackedOperationKind]] from "./report.ts");
        item(ModelCallPolicyDecision);
        item(StartRunOperationInput);
        item(EndRunOperationInput);
        item(RunAccountingPort);
    }
}
