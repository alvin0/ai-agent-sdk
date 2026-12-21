use super::super::Binding::{Type, Value};
use super::super::{Hook, Module, Parameter, Signature, emit_hooks, field, link, named};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Declaration, Item};
use crate::render::{Type as Ty, literal};

pub(super) fn common_store_capture(module: &mut Module) {
    link(module, false, &[Value("codexGlue"), Value("policy")], "../runtime.ts");
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("CREDENTIAL_CAPABILITY_API_VERSION")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Type("CodexAuthStore"), Type("CodexCredentialStore")],
        "./store-types.ts",
    );
    declaration!(
        module,
        Alias {
            exported: true,
            name: "CapturedCodexStore",
            docs: &[],
            generic: vec![],
            ty: Ty::Union(vec![
                Ty::Object(vec![
                    field("kind", literal("legacy"), true, false, &[]),
                    field("label", named("string"), true, false, &[]),
                    field("store", named("CodexAuthStore"), true, false, &[])
                ]),
                Ty::Object(vec![
                    field("kind", literal("versioned"), true, false, &[]),
                    field("label", named("string"), true, false, &[]),
                    field("store", named("CodexCredentialStore"), true, false, &[])
                ])
            ])
        }
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Value("CREDENTIAL_CAPABILITY_API_VERSION"),
            Hook::Value("policy"),
        ],
    );
    Call {
        name: "captureCodexStore",
        docs: &["Capture store identity and methods without invoking accessors or doing storage I/O."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("value", named("unknown"))],
            result: named("CapturedCodexStore"),
        },
        target: Target::Function("codexGlue"),
        args: vec![
            Arg::Text("codexStore"),
            Arg::Array(vec![Arg::Ref("value")]),
            Arg::Ref("hooks"),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
}
