//! Core contract schema for `agent/accounting/ledger-policy.ts`.

use crate::public_types::contracts::agent::accounting::contracts::ModelCallPolicyDecision;
use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::*;
schema_ref!(host ResolvedUsagePolicy => "ResolvedUsagePolicy");

record! {
    internal named host UsagePolicyInput {
        mutable report: ModelCallReport => "report";
        mutable request: GenerateOptions => "request";
        mutable action: f64 => "action";
        mutable usage_policy: ResolvedUsagePolicy => "usagePolicy";
        mutable run_id: String => "runId";
        mutable signal: AbortSignal => "signal";
        mutable closed: JsFn<(), bool> => "closed";
        mutable errors: Vec<SafeErrorRecord> => "errors";
        mutable policy_error_index: f64 => "policyErrorIndex";
        mutable finish: JsFn<(Arg<symbols::Result2, UsagePolicyResult>,), ModelCallPolicyDecision> => "finish";
    }
}

record! {
    exported named data UsagePolicyResult {
        mutable accepted: ModelCallReport => "accepted";
        mutable usage_required: bool => "usageRequired";
        mutable closed: bool => "closed";
    }
}

publish_schema! {
    emit_imports {
        link(type_only [[ModelCallReport], [SafeErrorRecord]] from "../../observation/index.ts");
        link(type_only [[GenerateOptions]] from "../../contract/index.ts");
        link(type_only [[ModelCallPolicyDecision]] from "./contracts.ts");
        link(type_only [[ResolvedUsagePolicy]] from "./ledger-support.ts");
    }
}

publish_schema! {
    emit_types {
        item(UsagePolicyInput);
        item(UsagePolicyResult);
    }
}
