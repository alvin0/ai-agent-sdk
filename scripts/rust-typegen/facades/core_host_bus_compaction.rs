use super::*;

pub(super) fn rust_host_bus_config(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireObservationRuntime")],
        "./observation.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("BusOptions")],
        "../../observability/bus-types.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("ObservationExporterRegistration"),
            Binding::Type("Observability"),
            Binding::Type("ObservabilityOptions"),
            Binding::Type("ObservationProcessor"),
        ],
        "../../observability/types.ts",
    );
    forward(
        module,
        "busOptions",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("input", named("ObservabilityOptions"))],
            named("BusOptions"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireObservationRuntime", "busConfig"),
        &[Packet::Operation("options"), Packet::Argument("input")],
    );
    forward(
        module,
        "busProcessors",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("input", named("ObservabilityOptions"))],
            Type::Array(Box::new(named("ObservationProcessor")), true),
        ),
        vec![],
        &[],
        Invoke::Glue("requireObservationRuntime", "busConfig"),
        &[Packet::Operation("processors"), Packet::Argument("input")],
    );
    forward(
        module,
        "validateRegistrations",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required(
                    "mode",
                    Type::Indexed(Box::new(named("Observability")), Box::new(literal("mode"))),
                ),
                Parameter::required(
                    "registrations",
                    Type::Array(Box::new(named("ObservationExporterRegistration")), true),
                ),
            ],
            Type::Array(Box::new(named("ObservationExporterRegistration")), true),
        ),
        vec![],
        &[],
        Invoke::Glue("requireObservationRuntime", "busConfig"),
        &[
            Packet::Operation("registrations"),
            Packet::Argument("mode"),
            Packet::Argument("registrations"),
        ],
    );
}

pub(super) fn rust_host_compaction_host(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("waitForSettlement")],
        "../../async/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createUserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("rememberDetachedMessage")],
        "../../message/detached.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("appendCheckpoint"),
            Binding::Value("errorCode"),
            Binding::Value("errorMessage"),
            Binding::Value("newCompactionId"),
        ],
        "../../agent/memory/compaction-checkpoint.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("resolveCompactionBudget"),
            Binding::Value("modelCompactionBudget"),
        ],
        "../../agent/memory/compaction-budget.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("compactionSummaryHooks")],
        "../../agent/memory/compaction-summary.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("compactionModelView"),
            Binding::Value("pruneToolResults"),
        ],
        "../../agent/memory/surface-compaction.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("selectMeasuredCompactablePrefix")],
        "../../agent/memory/compaction-prefix.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createCompactionState")],
        "../../agent/memory/compaction-state.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("estimateContextTokens"),
            Binding::Value("estimateMessageTokens"),
            Binding::Value("measureContextWithEstimates"),
        ],
        "../../agent/memory/token-estimator.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("isStoredHistorySurface")],
        "../../agent/history/project.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("ContextCompactor"),
            Binding::Type("ContextCompactorOptions"),
        ],
        "../../agent/memory/compaction.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Value("agentTask")], "./agent-task.ts");
    module.item::<Decl<9>>();
    forward(
        module,
        "createCompactionHost",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("input", named("ContextCompactorOptions")),
                Parameter::required("owner", named("object")),
            ],
            named("CompactionHost"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "compactionHost"),
        &[
            Packet::Argument("input"),
            Packet::Argument("owner"),
            Packet::Hooks(&[
                ("waitForSettlement", Packet::Argument("waitForSettlement")),
                ("createUserMessage", Packet::Argument("createUserMessage")),
                ("rememberDetachedMessage", Packet::Argument("rememberDetachedMessage")),
                ("appendCheckpoint", Packet::Argument("appendCheckpoint")),
                ("errorCode", Packet::Argument("errorCode")),
                ("errorMessage", Packet::Argument("errorMessage")),
                ("newCompactionId", Packet::Argument("newCompactionId")),
                ("resolveCompactionBudget", Packet::Argument("resolveCompactionBudget")),
                ("modelCompactionBudget", Packet::Argument("modelCompactionBudget")),
                ("compactionSummaryHooks", Packet::Argument("compactionSummaryHooks")),
                ("compactionModelView", Packet::Argument("compactionModelView")),
                ("pruneToolResults", Packet::Argument("pruneToolResults")),
                (
                    "selectMeasuredCompactablePrefix",
                    Packet::Argument("selectMeasuredCompactablePrefix"),
                ),
                ("createCompactionState", Packet::Argument("createCompactionState")),
                ("estimateContextTokens", Packet::Argument("estimateContextTokens")),
                ("estimateMessageTokens", Packet::Argument("estimateMessageTokens")),
                (
                    "measureContextWithEstimates",
                    Packet::Argument("measureContextWithEstimates"),
                ),
                ("isStoredHistorySurface", Packet::Argument("isStoredHistorySurface")),
                ("agentTask", Packet::Argument("agentTask")),
            ]),
        ],
    );
}

impl Schema<9> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "CompactionHost",
            docs: &[],
            generic: vec![],
            ty: Type::Apply(
                "Pick",
                vec![
                    named("ContextCompactor"),
                    Type::Union(vec![
                        literal("beforeStep"),
                        literal("onRequestError"),
                        literal("compactNow"),
                    ]),
                ],
            ),
        }
    }
}
