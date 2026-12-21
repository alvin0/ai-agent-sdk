//! Core contract schema for `agent/accounting/ledger.ts`.

use crate::public_types::contracts::agent::accounting::report::RunLedgerLimits;
use crate::public_types::contracts::agent::accounting::report::UsagePolicy;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::context::CorrelationContext;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::*;

record! {
    internal inline data RunLedgerOptionsProviderOptionsShape {
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
    }
}

literals! {
    internal inline RunLedgerOptionsMaxTurnsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data RunLedgerOptionsMaxTurnsUnion {
        Number(f64),
        Auto(RunLedgerOptionsMaxTurnsAutoValue),
    }
}

literals! {
    internal inline RunLedgerOptionsDefectModeValue {
        Production => "production",
        Test => "test",
    }
}

record! {
    exported named host RunLedgerOptions {
        readonly run_id: String => "runId", "Option::is_none";
        readonly observation: ObservationPort => "observation", "Option::is_none";
        readonly resource: ObservationResource => "resource", "Option::is_none";
        readonly parent: CorrelationContext => "parent", "Option::is_none";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly session_id: String => "sessionId", "Option::is_none";
        readonly agent_id: String => "agentId";
        #[doc = "Extra headers/body fields for this agent's provider requests."]
        readonly provider_options: RunLedgerOptionsProviderOptionsShape => "providerOptions", "Option::is_none";
        readonly mode: String => "mode";
        readonly max_turns: RunLedgerOptionsMaxTurnsUnion => "maxTurns";
        readonly usage_policy: UsagePolicy => "usagePolicy", "Option::is_none";
        readonly cumulative_token_budget: bool => "cumulativeTokenBudget", "Option::is_none";
        readonly limits: RunLedgerLimits => "limits", "Option::is_none";
        readonly logger: JsFn<(Arg<symbols::Correlation, CorrelationContext>,), SdkLogger> => "logger",
            "Option::is_none";
        #[doc = "Contract tests throw immediately; production records health and finalizes unknown."]
        readonly defect_mode: RunLedgerOptionsDefectModeValue => "defectMode", "Option::is_none";
    }
}

publish_schema! {
    emit_request_import {
        link(type_only [[GenerateOptions]] from "../../contract/index.ts");
    }
}

publish_schema! {
    emit_options {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[CorrelationContext], [DeliveryMode], [ModelCallReport], [ModelInvocationContext],
            [ObservationPort], [ObservationResource], [OperationStatus]] from "../../observation/index.ts");
        link(type_only [[EndRunOperationInput], [ModelCallPolicyDecision], [RunAccountingPort],
            [StartRunOperationInput]] from "./contracts.ts");
        link(type_only [[LegacyRunReport], [RunLedgerLimits], [TrackedOperationKind], [UsagePolicy]] from
            "./report.ts");
        item(RunLedgerOptions);
    }
}

publish_schema! {
    emit_usage {
        link(type_export [[UsageTotals]] from "./usage.ts");
    }
}
