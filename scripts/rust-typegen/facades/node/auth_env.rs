use super::{
    classes::CallableHandle,
    shapes::{Parameter, Signature, alias},
};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, link, named,
    },
    render::Type as TsType,
};

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("policy")], "./common/bridge.ts");
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("MISSING_CREDENTIAL_CODE")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("defineCredentialSource"), Type("CredentialSource")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    CallableHandle {
        name: "envCredential",
        docs: &["Read a credential lazily while preserving the historical callable view."],
        signature: Signature::new(
            vec![Parameter::required("envVar", named("string"))],
            TsType::Intersection(vec![
                named("CredentialSource"),
                TsType::Callback(vec![], Box::new(named("string"))),
            ]),
        ),
        policy: "policy",
        identifier_operation: "envName",
        read_operation: "envValue",
        input_key: "name",
        environment: ("process", "env"),
        error: ("AgentSdkError", "MISSING_CREDENTIAL_CODE"),
        constructor: "defineCredentialSource",
        metadata: &["kind", "apiVersion", "id", "resolve"],
    }
    .emit(module);
    alias(
        module,
        "apiKeyFromEnv",
        "envCredential",
        &["@deprecated Use {@link envCredential}."],
    );
}
