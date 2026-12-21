use super::*;

pub(super) fn rust_host_ledger_host(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("applyModelCallUsagePolicy")],
        "../../agent/accounting/ledger-policy.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("applyReceipt"),
            Binding::Value("deliverySummary"),
            Binding::Value("errorData"),
            Binding::Value("ledgerSpanInput"),
            Binding::Value("ledgerEvent"),
            Binding::Value("ledgerLimit"),
            Binding::Value("ledgerResource"),
            Binding::Value("ledgerSerializedBytes"),
            Binding::Value("mergeDelivery"),
            Binding::Value("observationMode"),
            Binding::Value("openSpan"),
            Binding::Value("resolveLimits"),
            Binding::Value("resolveUsagePolicy"),
        ],
        "../../agent/accounting/ledger-support.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("AgentSdkError")],
        "../../errors/index.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("NOOP_OBSERVATION_PORT"),
            Binding::Value("createObservationRunScope"),
            Binding::Value("createOperationId"),
            Binding::Value("safeErrorRecord"),
            Binding::Value("validateCaptureReceipt"),
        ],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ModelCallReport"), Binding::Type("OperationStatus")],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("deepFreeze")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("GenerateOptions")],
        "../../contract/index.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("EndRunOperationInput"),
            Binding::Type("ModelCallPolicyDecision"),
            Binding::Type("StartRunOperationInput"),
        ],
        "../../agent/accounting/contracts.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("LegacyRunReport"), Binding::Type("TrackedOperationKind")],
        "../../agent/accounting/report.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("aggregateUsage")],
        "../../agent/accounting/usage.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("accountingError")],
        "../../agent/accounting/common.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunLedgerOptions")],
        "../../agent/accounting/ledger.ts",
    );
    module.item::<Decl<201>>();
    ReceiverClass {
        name: "LedgerHost",
        runtime: "requireAgentRuntime",
        operation: "ledgerHost",
        constructor: Signature::new(
            vec![
                Parameter::required("options", named("RunLedgerOptions")),
                Parameter::required("owner", named("object")),
            ],
            named("void"),
        ),
        bindings: &[],
        packet: &[
            Packet::Argument("this"),
            Packet::Argument("options"),
            Packet::Argument("owner"),
            Packet::Hooks(&[
                (
                    "applyModelCallUsagePolicy",
                    Packet::Argument("applyModelCallUsagePolicy"),
                ),
                ("aggregateUsage", Packet::Argument("aggregateUsage")),
                ("accountingError", Packet::Argument("accountingError")),
                ("applyReceipt", Packet::Argument("applyReceipt")),
                ("deliverySummary", Packet::Argument("deliverySummary")),
                ("errorData", Packet::Argument("errorData")),
                ("ledgerSpanInput", Packet::Argument("ledgerSpanInput")),
                ("ledgerEvent", Packet::Argument("ledgerEvent")),
                ("ledgerLimit", Packet::Argument("ledgerLimit")),
                ("ledgerResource", Packet::Argument("ledgerResource")),
                ("ledgerSerializedBytes", Packet::Argument("ledgerSerializedBytes")),
                ("mergeDelivery", Packet::Argument("mergeDelivery")),
                ("observationMode", Packet::Argument("observationMode")),
                ("openSpan", Packet::Argument("openSpan")),
                ("resolveLimits", Packet::Argument("resolveLimits")),
                ("resolveUsagePolicy", Packet::Argument("resolveUsagePolicy")),
                ("AgentSdkError", Packet::Argument("AgentSdkError")),
                ("deepFreeze", Packet::Argument("deepFreeze")),
                ("NOOP_OBSERVATION_PORT", Packet::Argument("NOOP_OBSERVATION_PORT")),
                (
                    "createObservationRunScope",
                    Packet::Argument("createObservationRunScope"),
                ),
                ("createOperationId", Packet::Argument("createOperationId")),
                ("safeErrorRecord", Packet::Argument("safeErrorRecord")),
                ("validateCaptureReceipt", Packet::Argument("validateCaptureReceipt")),
            ]),
        ],
    }
    .emit(module);
}
impl Schema<201> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "LedgerHost",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "usageStop",
                    Type::Union(vec![named("ModelCallPolicyDecision"), named("undefined")]),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "startOperation",
                    Type::Callback(
                        vec![
                            argument("kind", named("TrackedOperationKind"), false, false),
                            argument("input", named("StartRunOperationInput"), true, false),
                        ],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "endOperation",
                    Type::Callback(
                        vec![
                            argument("id", named("string"), false, false),
                            argument("status", named("OperationStatus"), false, false),
                            argument("input", named("EndRunOperationInput"), true, false),
                        ],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "recordModelCall",
                    Type::Callback(
                        vec![
                            argument("report", named("ModelCallReport"), false, false),
                            argument("request", named("GenerateOptions"), false, false),
                        ],
                        Box::new(Type::Apply("Promise", vec![named("ModelCallPolicyDecision")])),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "recordError",
                    Type::Callback(
                        vec![argument("error", named("unknown"), false, false)],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "finalize",
                    Type::Callback(
                        vec![
                            argument("status", named("OperationStatus"), false, false),
                            argument("completed", named("boolean"), false, false),
                            argument("error", named("unknown"), true, false),
                        ],
                        Box::new(Type::Apply("Promise", vec![named("LegacyRunReport")])),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
