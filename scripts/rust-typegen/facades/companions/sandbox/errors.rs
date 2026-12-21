use super::super::errors::{CodedError, ErrorParameter, Message};
use super::array;
use crate::facades::{Binding::Value, Module, Parameter, link, named};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(module, false, &[Value("call")], "./internal/call.ts");
    let string = |name, property| ErrorParameter {
        param: Parameter::required(name, named("string")),
        property,
        empty_array: false,
    };
    let roots = || array(named("string"), true);
    CodedError {
        name: "SandboxUnavailableError",
        code: "SANDBOX_UNAVAILABLE",
        comments: &["Thrown when no backend on this host can enforce a confining policy."],
        message: Message::Operation {
            entry: "call",
            name: "unavailableMessage",
        },
        params: vec![
            string("platform", true),
            ErrorParameter {
                param: Parameter::required("attempted", roots()),
                property: false,
                empty_array: true,
            },
            ErrorParameter {
                param: Parameter::optional("detail", named("string")),
                property: false,
                empty_array: false,
            },
        ],
        frozen_array: Some((
            "attempted",
            roots(),
            &["Runner ids that were considered for this platform, in chain order."],
        )),
    }
    .emit(module);
    CodedError {
        name: "SandboxDeniedError",
        code: "SANDBOX_DENIED",
        comments: &["Thrown by the in-process fence when a mutation leaves the permitted roots."],
        message: Message::Operation {
            entry: "call",
            name: "deniedMessage",
        },
        params: vec![
            string("path", true),
            string("mode", true),
            ErrorParameter {
                param: Parameter::required("writableRoots", roots()),
                property: true,
                empty_array: false,
            },
        ],
        frozen_array: None,
    }
    .emit(module);
    CodedError {
        name: "SandboxPolicyError",
        code: "SANDBOX_POLICY_INVALID",
        comments: &["Thrown when a policy is structurally unusable before any backend is asked."],
        message: Message::Argument("message"),
        params: vec![string("message", false)],
        frozen_array: None,
    }
    .emit(module);
}
