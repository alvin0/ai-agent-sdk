use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    Module, link, named,
};

pub(super) fn auth_node_common_account_path(module: &mut Module) {
    link(module, false, &[Value("policy"), Type("Provider")], "./bridge.ts");
    Forward {
        name: "accountAuthPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("provider", named("Provider")),
                Parameter::required("name", named("string")),
            ],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "account",
            packet: Packet::Record(vec![
                ("provider", Argument::Binding("provider")),
                ("name", Argument::Binding("name")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
