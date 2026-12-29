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
        &[Binding::Value("SDK_VERSION")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("ownData")],
        "../../composition/common/data.ts",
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
                ("ownData", Packet::Argument("ownData")),
                ("bytes", Packet::Argument("bytes")),
                ("DeliveryDataError", Packet::Argument("DeliveryDataError")),
                ("sdkVersion", Packet::Argument("SDK_VERSION")),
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
    module.line("export { bindAttempt, bindCheckpoint } from '../../composition/delivery/checkpoint-host.ts'");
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
