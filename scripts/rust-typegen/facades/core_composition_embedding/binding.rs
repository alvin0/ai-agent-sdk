use super::*;

pub(in crate::facades) fn emit_composition_embedding_usage(module: &mut Module) {
    usage_types(module);
    declare_interface(
        module,
        true,
        "EmbeddingUsageAggregation",
        &[],
        vec![],
        vec![],
        vec![
            field("report", named("EmbeddingUsageReport"), true, false, &[]),
            field(
                "warnings",
                Type::Array(
                    Box::new(Type::Import("../../embedding/result.ts", "EmbeddingWarning", vec![])),
                    true,
                ),
                true,
                false,
                &[],
            ),
        ],
    );
    link(module, true, &[Val("aggregateEmbeddingUsage")], "./usage-host.ts");
}

fn usage_types(module: &mut Module) {
    link(module, false, &[Ty("EmbeddingUsageReport")], "../../embedding/usage.ts");
    declare_interface(
        module,
        true,
        "EmbeddingBatchUsageEvidence",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "itemIndexes",
                Type::Array(Box::new(named("number")), true),
                true,
                false,
                &[],
            ),
            field("attempts", named("number"), true, false, &[]),
            field("usage", named("unknown"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "EmbeddingUsageAggregationInput",
        &[],
        vec![],
        vec![],
        vec![
            field("inputCount", named("number"), true, false, &[]),
            field(
                "batches",
                Type::Array(Box::new(named("EmbeddingBatchUsageEvidence")), true),
                true,
                false,
                &[],
            ),
        ],
    );
}

pub(in crate::facades) fn emit_composition_embedding_input_host(module: &mut Module) {
    link(
        module,
        false,
        &[Val("EmbeddingError"), Ty("EmbeddingErrorOptions")],
        "../../embedding/errors.ts",
    );
    link(
        module,
        false,
        &[Ty("PolicyFault")],
        "../../internal/rust-host/policy.ts",
    );
    let arg = Parameter::required;
    core_composition_shapes::construct_fault(
        module,
        "embeddingFault",
        Signature::new(
            vec![arg(
                "fault",
                Type::Intersection(vec![named("PolicyFault"), named("EmbeddingErrorOptions")]),
            )],
            named("EmbeddingError"),
        ),
        "EmbeddingError",
        &[("message", false), ("code", true)],
        true,
        true,
    );
    link(module, true, &[Val("captureEmbeddingItems")], "./input-transport.ts");
}

pub(in crate::facades) fn emit_composition_embedding_call_host(module: &mut Module) {
    link(module, true, &[Val("embeddingHandle")], "./call-driver.ts");
}

pub(in crate::facades) fn emit_composition_embedding_retry_host(module: &mut Module) {
    alias(
        module,
        "export",
        &[("embeddingRetryLedger", "embeddingRetryLedger", false)],
        Some("./retry-driver.ts"),
    );
}

// Ordered host reads for observation packets. Rust chooses the phase, privacy
// projection, parent, delivery and error policy. The host only samples its
// clock and entropy, advances the supplied scope and attaches opaque values.
fn observation_packets(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationRunScope")],
        "../../observation/context.ts",
    );
    module.line("function sampleSpan(scope: ObservationRunScope, name: string, runId: string, correlation: object) {");
    module.line("  return { name, runId, correlation, startedAt: new Date().toISOString(),");
    module.line("    monotonicMs: scope.monotonicMs() }");
    module.line("}");
    module.line("function sampleEvent(scope: ObservationRunScope, port: ObservationPort, supplied: unknown,");
    module.line("  resource: ObservationResource, name: string, phase: string, correlation: object, data: object) {");
    module.line("  captureEmbeddingEvent(port, [createOperationId(), scope.nextSequence(), name, phase,");
    module.line("    new Date().toISOString(), scope.monotonicMs(), resource, correlation, data], supplied)");
    module.line("}");
}

pub(in crate::facades) fn emit_composition_embedding_observation_host(module: &mut Module) {
    use constants_shape::Value;
    use core_composition_shapes::ArgumentDefault;
    observation_imports(module);
    observation_packets(module);
    constants_shape::emit(
        module,
        false,
        "anonymous",
        Some(named("ObservationResource")),
        Value::Record(vec![
            ("sdkName", Value::Text("ai-agent-sdk")),
            ("sdkVersion", Value::reference("SDK_VERSION")),
            ("runtime", Value::Text("unknown")),
        ])
        .freeze(),
    );
    hooks(
        module,
        "hooks",
        &[
            "anonymous",
            "sampleSpan",
            "sampleEvent",
            "createObservationRunScope",
            "createOperationId",
            "createCoreSpan",
            "NOOP_OBSERVATION_PORT",
            "isInactiveObservationPort",
            "hostBatch",
            "snapshotObservationSpan",
            "deepFreeze",
            "safeEmbeddingFailure",
        ],
    );
    Call::Configure("bindObservation", "hooks").emit_defaults(
        module,
        "observeEmbeddingCall",
        &[],
        Signature::new(
            vec![
                Parameter::required("facts", named("EmbeddingCallObservationFacts")),
                Parameter::required("dependencies", named("EmbeddingObservationDependencies")),
                Parameter::required("state", applied("ReturnType", vec![Type::Query("embeddingState")])),
            ],
            named("EmbeddingCallObservation"),
        ),
        false,
        &[("state", ArgumentDefault::Factory("embeddingState"))],
    );
}

fn observation_imports(module: &mut Module) {
    link(module, false, &[Val("bindObservation")], "./local-spans.ts");
    observation_port(module);
    link(
        module,
        false,
        &[Val("isInactiveObservationPort"), Val("captureEmbeddingEvent")],
        "./observation-capability.ts",
    );
    link(
        module,
        false,
        &[Val("hostBatch")],
        "../../internal/rust-host/host-batch.ts",
    );
    link(
        module,
        false,
        &[Val("snapshotObservationSpan")],
        "../../observation/port.ts",
    );
    link(module, false, &[Val("deepFreeze")], "../../primitives/freeze.ts");
    link(module, false, &[Val("SDK_VERSION")], "../../primitives/version.ts");
    link(
        module,
        false,
        &[Val("safeEmbeddingFailure")],
        "./observation-channel.ts",
    );
    link(
        module,
        false,
        &[
            Ty("EmbeddingCallObservation"),
            Ty("EmbeddingCallObservationFacts"),
            Ty("EmbeddingObservationDependencies"),
        ],
        "./observation-types.ts",
    );
    link(module, false, &[Val("embeddingState")], "./state.ts");
}

fn observation_port(module: &mut Module) {
    link(
        module,
        false,
        &[Val("createObservationRunScope"), Val("createOperationId")],
        "../../observation/context.ts",
    );
    link(
        module,
        false,
        &[Ty("ObservationResource")],
        "../../observation/event.ts",
    );
    link(
        module,
        false,
        &[
            Ty("ObservationPort"),
            Val("createCoreSpan"),
            Val("NOOP_OBSERVATION_PORT"),
        ],
        "../../observation/port.ts",
    );
}
