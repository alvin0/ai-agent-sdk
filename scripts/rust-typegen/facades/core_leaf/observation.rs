use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, Type, applied, link, named, quote,
};
use super::forward::{
    Forward,
    Slot::{Boolean, Ref, Text},
    Target::{Call, Glue},
    array, required,
};
use crate::render::literal;

#[path = "../../../../rust/core/src/observation/constants.rs"]
mod constants;

const OBSERVATION_HOST: &str = "../internal/rust-host/observation.ts";
const CORE_RUNTIME: &str = "../internal/rust-runtime/index.ts";
const CORE_USAGE: &str = "observationUsage";

pub(super) fn event(module: &mut Module) {
    link(
        module,
        false,
        &[Value("safeErrorFromHost")],
        "../internal/rust-host/observation-error.ts",
    );
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    crate::contracts::observation::event::emit(module);
    let mut safe = Forward::new(
        "safeErrorRecord",
        vec![required("value", "unknown"), required("includeStack", "boolean")],
        named("SafeErrorRecord"),
        Call("safeErrorFromHost"),
        vec![Ref("value"), Ref("includeStack")],
    );
    safe.wrap = Some("deepFreeze");
    safe.defaults = vec![("includeStack", Boolean(false))];
    safe.emit(module);
}

pub(super) fn privacy_keys(module: &mut Module) {
    link(module, false, &[Value("observationPolicy")], OBSERVATION_HOST);
    Forward::new(
        "isSecretKey",
        vec![required("key", "string")],
        named("boolean"),
        Call("observationPolicy"),
        vec![Text("secretKey"), Ref("key")],
    )
    .emit(module);
}

pub(super) fn boundaries(module: &mut Module) {
    link(module, false, &[ImportType("ObservationBoundary")], "./port.ts");
    let values = strings(&constants::EXPORTER_BOUNDARIES);
    module.line(&format!(
        "export const EXPORTER_BOUNDARIES: readonly ObservationBoundary[] = Object.freeze([{values}])"
    ));
}

pub(super) fn coverage(module: &mut Module) {
    let values = strings(&constants::COVERAGE_BY_CODE);
    module.line(&format!("export const coverageByCode = [{values}] as const"));
}

fn strings(entries: &[&str]) -> String {
    entries.iter().map(|value| quote(value)).collect::<Vec<_>>().join(", ")
}

pub(super) fn decode_usage(module: &mut Module) {
    link(module, false, &[Value("requireRustRuntime")], CORE_RUNTIME);
    link(module, false, &[ImportType("UsageValidationResult")], "./usage.ts");
    Forward::new(
        "decodeUsageValidation",
        vec![required("values", "Float64Array")],
        named("UsageValidationResult"),
        Glue("requireRustRuntime", CORE_USAGE),
        vec![Text("decode"), Ref("values")],
    )
    .emit(module);
}

pub(super) fn usage(module: &mut Module) {
    link(module, false, &[Value("requireRustRuntime")], CORE_RUNTIME);
    crate::contracts::observation::usage::emit(module);
    let keys = strings(&constants::COUNTER_KEYS);
    module.line(&format!("const COUNTER_KEYS = [{keys}] as const"));
    crate::contracts::observation::usage::emit_validation(module);

    let mut validate = Forward::new(
        "validateUsageCounters",
        vec![
            required("value", "unknown"),
            required("normalizedProviderReport", "boolean"),
        ],
        named("UsageValidationResult"),
        Glue("requireRustRuntime", CORE_USAGE),
        vec![Text("validate"), Ref("value"), Ref("normalizedProviderReport")],
    );
    validate.defaults = vec![("normalizedProviderReport", Boolean(false))];
    validate.emit(module);
    crate::contracts::observation::usage::emit_addition(module);
    Forward::new(
        "addUsageCounters",
        vec![Parameter::required("values", array("UsageCounters", true))],
        named("UsageAdditionResult"),
        Glue("requireRustRuntime", CORE_USAGE),
        vec![Text("add"), Ref("values")],
    )
    .emit(module);
    Forward::new(
        "hasUsageCounters",
        vec![Parameter::required(
            "value",
            super::forward::union(&["UsageCounters", "undefined"]),
        )],
        named("boolean"),
        Glue("requireRustRuntime", CORE_USAGE),
        vec![Text("has"), Ref("value")],
    )
    .emit(module);
    for (name, operation, result, with_estimate) in [
        ("classifyUsageCoverage", "usageCoverage", "UsageCoverage", true),
        (
            "possiblyBilledAttemptsWithoutUsage",
            "billedWithoutUsage",
            "number",
            false,
        ),
    ] {
        let mut keys = vec![literal("dispatchState")];
        if with_estimate {
            keys.push(literal("coverage"));
        }
        keys.push(literal("reported"));
        let pick = applied("Pick", vec![named("AttemptUsageReport"), Type::Union(keys)]);
        let mut params = vec![Parameter::required("attempts", Type::Array(Box::new(pick), true))];
        let mut slots = vec![Text(operation), Ref("attempts")];
        if with_estimate {
            params.push(Parameter::optional("estimated", named("UsageCounters")));
            slots.push(Ref("estimated"));
        }
        Forward::new(
            name,
            params,
            named(result),
            Glue("requireRustRuntime", CORE_USAGE),
            slots,
        )
        .emit(module);
    }
}

// Consecutive observable reads and literal spread are a single host
// capability. Parent selection and identifier policy run before this point.
fn span_packets(module: &mut Module) {
    let packets: [(&str, &str, &str, &[(&str, &str)]); 2] = [
        ("spanCorrelation", "traceId: string, spanId: string, parentSpanId: string | null, input: OpenObservationSpanInput",
         "deepFreeze", &[("traceId", "traceId"), ("spanId", "spanId"), ("parentSpanId", "parentSpanId"),
                         ("runId", "input.runId"), ("...", "input.correlation")]),
        ("spanHandle", "correlation: CorrelationContext, traceparent: string, end: ObservationSpan['end']",
         "Object.freeze", &[("correlation", "correlation"), ("traceparent", "traceparent"), ("end", "end.bind(undefined)")]),
    ];
    for (name, params, publish, fields) in packets {
        module.line(&format!("function {name}({params}) {{"));
        module.line(&format!("  return {publish}({{"));
        for &(key, source) in fields {
            if key == "..." {
                module.line(&format!("    ...{source},"));
            } else {
                module.line(&format!("    {key}: {source},"));
            }
        }
        module.line("  })");
        module.line("}");
    }
}

pub(super) fn port(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("requireObservationRuntime"),
        ],
        OBSERVATION_HOST,
    );
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    link(module, false, &[ImportType("CorrelationContext")], "./context.ts");
    link(module, false, &[Value("entropySource")], "../internal/rust-host/platform-effects.ts");
    crate::contracts::observation::port::emit(module);
    span_packets(module);
    super::super::hooks(module, "hooks", &["deepFreeze", "entropySource", "spanCorrelation", "spanHandle"]);
    let target = Glue("requireObservationRuntime", "observationPort");
    let mut receipt = Forward::new(
        "validateCaptureReceipt",
        vec![required("value", "unknown"), required("eventId", "string")],
        named("CaptureReceipt"),
        target,
        vec![Text("receipt"), Ref("hooks"), Ref("value"), Ref("eventId")],
    );
    receipt.comments = &["Validate an observation receipt against its originating event."];
    receipt.emit(module);
    crate::contracts::observation::port::emit_span(module);
    Forward::new(
        "createCoreSpan",
        vec![required("input", "OpenObservationSpanInput")],
        named("ObservationSpan"),
        target,
        vec![Text("coreSpan"), Ref("hooks"), Ref("input")],
    )
    .emit(module);
    crate::contracts::observation::port::emit_snapshot(module);
    Forward::new(
        "snapshotObservationSpan",
        vec![required("value", "unknown")],
        super::forward::union(&["ObservationSpanSnapshot", "undefined"]),
        target,
        vec![Text("snapshot"), Ref("hooks"), Ref("value")],
    )
    .emit(module);
    let mut valid = Forward::new(
        "validObservationSpan",
        vec![required("value", "unknown")],
        named("ObservationSpan"),
        target,
        vec![Text("valid"), Ref("hooks"), Ref("value")],
    );
    valid.predicate = Some("value");
    valid.emit(module);
    Forward::new(
        "disabledDeliverySummary",
        vec![],
        named("ObservationDeliverySummary"),
        target,
        vec![Text("disabledSummary"), Ref("hooks")],
    )
    .emit(module);
    use super::records::{self, FrozenBody, FrozenField};
    let mut fields = vec![
        FrozenField::Slot("mode", Text("operational")),
        FrozenField::Slot("openSpan", Ref("createCoreSpan")),
    ];
    for (name, result) in [
        ("capture", named("CaptureReceipt")),
        ("checkpoint", applied("Promise", vec![named("CaptureReceipt")])),
    ] {
        fields.push(FrozenField::Method {
            name,
            params: vec![required("event", "ObservationEvent")],
            result: Some(result),
            body: FrozenBody::Glue {
                accessor: "requireObservationRuntime",
                family: "observationPort",
                slots: vec![Text(name), Ref("hooks"), Ref("event")],
            },
        });
    }
    records::frozen(module, "NOOP_OBSERVATION_PORT", "ObservationPort", fields);
}

struct PrivacyOptions;
impl crate::render::Declaration for PrivacyOptions {
    fn declaration() -> crate::render::Item {
        use super::super::field;
        crate::render::Item::Interface {
            exported: false,
            name: "PrivacyOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("content", named("ObservationContentPolicy"), true, false, &[]),
                field("redactors", array("ContentRedactor", true), true, false, &[]),
                field("includeErrorStacks", named("boolean"), true, false, &[]),
            ],
        }
    }
}

pub(super) fn privacy(module: &mut Module) {
    use super::super::field;
    use super::forward::Slot::Undefined;
    use super::text_bridge::{self, OptionalUtf16Result};
    link(module, false, &[ImportType("JsonObject")], "../primitives/index.ts");
    link(
        module,
        false,
        &[Value("utf16StringFromWords"), Value("utf16Units")],
        "../primitives/utf16.ts",
    );
    link(module, false, &[Value("requireObservationRuntime")], OBSERVATION_HOST);
    link(
        module,
        false,
        &[Value("safeErrorRecord"), ImportType("ObservationEvent")],
        "./event.ts",
    );
    link(
        module,
        false,
        &[ImportType("ContentRedactor"), ImportType("ObservationContentPolicy")],
        "./telemetry-types.ts",
    );
    link(module, true, &[Value("isSecretKey")], "./privacy-keys.ts");
    text_bridge::bounded_integer(module, "MAX_EVENT_BYTES", constants::MAX_EVENT_BYTES);
    module.item::<PrivacyOptions>();
    OptionalUtf16Result {
        name: "redactInlineSecrets",
        accessor: "requireObservationRuntime",
        native: "redactObservationTextString",
        words: "redactObservationText",
        encode: "utf16Units",
        decode: "utf16StringFromWords",
    }
    .emit(module);
    let content = || Type::Union(vec![literal("none"), literal("metadata")]);
    text_bridge::identity_cache(
        module,
        "state",
        ("stable", applied("WeakMap", vec![named("ObservationEvent"), content()])),
        ("stringify", "JSON.stringify"),
    );

    let target = Glue("requireObservationRuntime", "observationPrivacy");
    let bind = |name, operation, params, result, value, options| {
        Forward::new(
            name,
            params,
            named(result),
            target,
            vec![Text(operation), value, options, Ref("state"), Ref("safeErrorRecord")],
        )
    };
    bind(
        "sanitizeObservationData",
        "sanitizeData",
        vec![required("value", "unknown"), required("options", "PrivacyOptions")],
        "JsonObject",
        Ref("value"),
        Ref("options"),
    )
    .emit(module);
    bind(
        "sanitizeObservationEvent",
        "sanitizeEvent",
        vec![required("event", "unknown"), required("options", "PrivacyOptions")],
        "ObservationEvent",
        Ref("event"),
        Ref("options"),
    )
    .emit(module);
    bind(
        "usesDefaultEventSerializer",
        "usesDefaultSerializer",
        vec![],
        "boolean",
        Undefined,
        Undefined,
    )
    .emit(module);
    bind(
        "sanitizeForDelivery",
        "sanitizeDeliveryEvent",
        vec![
            required("event", "ObservationEvent"),
            Parameter::required(
                "options",
                Type::Intersection(vec![
                    named("PrivacyOptions"),
                    Type::Object(vec![field("content", content(), false, false, &[])]),
                ]),
            ),
        ],
        "ObservationEvent",
        Ref("event"),
        Ref("options"),
    )
    .emit(module);
    bind(
        "hasStableDeliveryPrivacy",
        "stableDelivery",
        vec![
            required("event", "ObservationEvent"),
            Parameter::required("content", content()),
        ],
        "boolean",
        Ref("event"),
        Ref("content"),
    )
    .emit(module);
    bind(
        "serializedEventBytes",
        "serializedBytes",
        vec![required("event", "ObservationEvent")],
        "number",
        Ref("event"),
        Undefined,
    )
    .emit(module);
}
