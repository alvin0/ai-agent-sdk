use super::super::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, link, named,
};
use super::http_host_shape::{branded_definition, forward_iterator, identity_marker};
use crate::render::{Argument, Generic, Type as Ty};

pub(super) fn request_log(module: &mut Module) {
    module.module_docs(&["Optional request sinks can be absent without changing the public adapter declaration."]);
    identity_marker(module, "markRequestLogUnread", "isRequestLogUnread");
}

pub(super) fn response_log(module: &mut Module) {
    module.module_docs(&["Adapters whose response logger has no reader do not need retained raw SSE frames."]);
    identity_marker(module, "markResponseLogUnread", "isResponseLogUnread");
}

pub(super) fn session(module: &mut Module) {
    link(module, false, &[Value("rawBridge")], "./bridge.ts");
    link(
        module,
        false,
        &[Type("HttpTransportRequestInput"), Type("HttpTransportSession")],
        "./session-types.ts",
    );
    module.star("./session-types.ts");
    module.line("/** Present the live Web Response to callers that implement their own decoder. */");
    forward_iterator(
        module,
        "withTransportSession",
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("input", named("HttpTransportRequestInput")),
                Parameter::required(
                    "use",
                    Ty::Callback(
                        vec![Argument {
                            name: "session",
                            rest: false,
                            optional: false,
                            ty: named("HttpTransportSession"),
                        }],
                        Box::new(applied("AsyncIterable", vec![named("T")])),
                    ),
                ),
            ],
            result: applied("AsyncGenerator", vec![named("T")]),
        },
        "rawBridge",
    );
}

pub(super) fn definition(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeWireProtocol"), Type("WireProtocolDefinition")],
        "./runtime-types.ts",
    );
    branded_definition(
        module,
        "defineWireProtocol",
        "isDefinedProtocol",
        "WireProtocolDefinition",
        "RuntimeWireProtocol",
        "defineProtocol",
        "isDefinedProtocol",
    );
}
