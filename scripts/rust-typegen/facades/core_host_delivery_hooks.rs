use super::*;

pub(super) fn rust_host_composition_delivery(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Type("RuntimePlatform")],
        "../../platform/adapter.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RuntimeResources")],
        "../../platform/resources.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("SDK_VERSION")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("deepFreeze")],
        "../../primitives/freeze.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("arrayData"), Binding::Value("ownData")],
        "../../composition/common/data.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("isPreparedBatch")],
        "../../composition/delivery/batch.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("bytes"), Binding::Value("DeliveryDataError")],
        "../../composition/delivery/data.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("validateDeliveryAck")],
        "../../composition/delivery/ack.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("atDeadline"), Binding::Value("BoundaryFailure")],
        "../../composition/lifecycle/bounded.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ObservationDeliveryBatch")],
        "../../composition/exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RuntimeObservationExporterRegistration")],
        "../../composition/exporter/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("DeliveryAttemptReport")],
        "../../composition/delivery/attempt.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("DeliveryCheckpoint")],
        "../../composition/delivery/checkpoint.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("StagingFailure")],
        "../../composition/delivery/staging.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RuntimeObservationResource")],
        "../../composition/delivery/resource.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("compositionPolicy"),
            Binding::Value("compositionTask"),
            Binding::Value("requireCompositionRuntime"),
        ],
        "./composition.ts",
    );
    forward(
        module,
        "bridge",
        FunctionKind::Local,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("method", named("string")),
                Parameter::rest("args", Type::Array(Box::new(named("unknown")), false)),
            ],
            result: named("T"),
        },
        vec![],
        &[],
        Invoke::RuntimeHooks("requireCompositionRuntime", "compositionDelivery"),
        &[
            Packet::Argument("method"),
            Packet::Hooks(&[
                ("compositionPolicy", Packet::Argument("compositionPolicy")),
                ("compositionTask", Packet::Argument("compositionTask")),
                ("deepFreeze", Packet::Argument("deepFreeze")),
                ("arrayData", Packet::Argument("arrayData")),
                ("ownData", Packet::Argument("ownData")),
                ("isPreparedBatch", Packet::Argument("isPreparedBatch")),
                ("bytes", Packet::Argument("bytes")),
                ("DeliveryDataError", Packet::Argument("DeliveryDataError")),
                ("validateDeliveryAck", Packet::Argument("validateDeliveryAck")),
                ("atDeadline", Packet::Argument("atDeadline")),
                ("BoundaryFailure", Packet::Argument("BoundaryFailure")),
                ("sdkVersion", Packet::Argument("SDK_VERSION")),
                ("CompositionAttempt", Packet::Property("runtime", "CompositionAttempt")),
                ("RuntimeLeaseState", Packet::Property("runtime", "RuntimeLeaseState")),
            ]),
            Packet::Spread("args"),
        ],
    );
    forward(
        module,
        "makeResource",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("input", named("unknown")),
                Parameter::required("platform", named("RuntimePlatform")),
            ],
            named("RuntimeObservationResource"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("resource"),
            Packet::Argument("input"),
            Packet::Argument("platform"),
        ],
    );
    forward(
        module,
        "bindAttempt",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("batch", named("ObservationDeliveryBatch")),
                Parameter::required("registration", named("RuntimeObservationExporterRegistration")),
                Parameter::required("resources", named("RuntimeResources")),
            ],
            Type::Object(vec![
                member(
                    "current",
                    Type::Callback(vec![], Box::new(named("DeliveryAttemptReport"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "send",
                    Type::Callback(
                        vec![
                            argument("deadline", named("number"), false, false),
                            argument("caller", named("AbortSignal"), true, false),
                        ],
                        Box::new(Type::Apply("Promise", vec![named("DeliveryAttemptReport")])),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "seal",
                    Type::Callback(vec![], Box::new(named("void"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("attempt"),
            Packet::Argument("batch"),
            Packet::Argument("registration"),
            Packet::Argument("resources"),
        ],
    );
    forward(
        module,
        "bindCheckpoint",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("batch", named("ObservationDeliveryBatch")),
                Parameter::required(
                    "source",
                    Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
                ),
                Parameter::required("resources", named("RuntimeResources")),
            ],
            Type::Apply(
                "Pick",
                vec![
                    named("DeliveryCheckpoint"),
                    Type::Union(vec![literal("seal"), literal("run")]),
                ],
            ),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("checkpoint"),
            Packet::Argument("batch"),
            Packet::Argument("source"),
            Packet::Argument("resources"),
        ],
    );
    forward(
        module,
        "observeStaging",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required(
                    "work",
                    Type::Callback(
                        vec![],
                        Box::new(Type::Union(vec![
                            named("void"),
                            Type::Apply("Promise", vec![named("void")]),
                        ])),
                    ),
                ),
                Parameter::required(
                    "identity",
                    Type::Syntax(Syntax::Tuple(vec![named("number"), named("boolean")], true)),
                ),
                Parameter::required("open", Type::Callback(vec![], Box::new(named("boolean")))),
                Parameter::required(
                    "onFailure",
                    Type::Callback(
                        vec![argument("failure", named("StagingFailure"), false, false)],
                        Box::new(named("void")),
                    ),
                ),
            ],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("stage"),
            Packet::Argument("work"),
            Packet::Argument("identity"),
            Packet::Argument("open"),
            Packet::Argument("onFailure"),
        ],
    );
}
