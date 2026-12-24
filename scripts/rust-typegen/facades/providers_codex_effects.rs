use super::super::{
    Binding::{Type, Value},
    Body, DefaultValue, Function, Module, Parameter, Signature, applied, field, hooks, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Declaration, Item, Type as Ty, literal};

pub(super) fn device(module: &mut Module) {
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy"), Value("task")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CodexAuthFile"), Type("CodexTokens")],
        "./auth.ts",
    );
    link(
        module,
        false,
        &[
            Type("CodexOAuthOptions"),
            Type("CodexDeviceCode"),
            Type("CodexLoginProgress"),
            Type("AuthorizationGrant"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[
            Value("issuerOf"),
            Value("clientIdOf"),
            Value("oauthFetch"),
            Value("readJson"),
        ],
        "./oauth-http.ts",
    );
    let options = || Parameter::required("options", named("CodexOAuthOptions"));
    device_call(
        module,
        "requestDeviceCode",
        "codexDeviceCode",
        &["Start a device authorization."],
        vec![Parameter::defaulted(
            "options",
            named("CodexOAuthOptions"),
            DefaultValue::EmptyObject,
        )],
        promise("CodexDeviceCode"),
        true,
    );
    device_call(
        module,
        "pollForAuthorization",
        "codexDevicePoll",
        &["Poll until the user approves the code or authorization expires."],
        vec![
            Parameter::required("code", named("CodexDeviceCode")),
            options(),
            Parameter::required("progress", named("CodexLoginProgress")),
        ],
        promise("AuthorizationGrant"),
        true,
    );
    device_call(
        module,
        "exchangeCodeForTokens",
        "codexExchangeCode",
        &["Exchange an approved authorization code for tokens."],
        vec![
            Parameter::required("grant", named("AuthorizationGrant")),
            options(),
            Parameter::optional("redirectUri", named("string")),
        ],
        promise("CodexTokens"),
        true,
    );
    device_call(
        module,
        "authFileFor",
        "codexAuthFile",
        &["Build the credential file for a freshly issued token set."],
        vec![Parameter::required("tokens", named("CodexTokens"))],
        named("CodexAuthFile"),
        false,
    );
    hooks(
        module,
        "hooks",
        &["policy", "task", "issuerOf", "clientIdOf", "oauthFetch", "readJson"],
    );
}

pub(super) fn refresh(module: &mut Module) {
    link(
        module,
        false,
        &[Value("withCredentialRefresh"), Value("credentialLoginId")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[Type("CredentialOperationOptions")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("resolveAccountId"), Value("shouldRefresh"), Type("CodexTokens")],
        "./auth.ts",
    );
    link(
        module,
        false,
        &[Value("captureCodexStore")],
        "./common/store-capture.ts",
    );
    link(
        module,
        false,
        &[
            Type("AnyCodexStore"),
            Type("CodexOAuthOptions"),
            Type("CodexStoreSnapshot"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[
            Value("issuerOf"),
            Value("clientIdOf"),
            Value("oauthFetch"),
            Value("readResponseText"),
            Value("readJson"),
        ],
        "./oauth-http.ts",
    );
    link(
        module,
        false,
        &[Value("readStore"), Value("commitStore")],
        "./oauth-store.ts",
    );
    link(
        module,
        false,
        &[Value("CodexRefreshError"), Value("requireRefreshTokens")],
        "./common/oauth-errors.ts",
    );
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy"), Value("task")],
        "./common/runtime.ts",
    );
    Call {
        name: "refreshCodexTokensWithOperation",
        docs: &["Internal runtime path that preserves the caller's bound credential logger."],
        signature: Signature::new(
            vec![
                Parameter::required("store", named("AnyCodexStore")),
                Parameter::required("options", named("CodexOAuthOptions")),
                Parameter::required(
                    "operation",
                    Ty::Indexed(Box::new(named("RefreshOperation")), Box::new(literal("operation"))),
                ),
                Parameter::optional("initial", named("CodexStoreSnapshot")),
            ],
            promise("CodexTokens"),
        ),
        target: Target::Function("codexGlue"),
        args: vec![
            Arg::Text("codexRefreshWithOperation"),
            Arg::Array(vec![Arg::Array(
                ["store", "options", "operation", "initial"]
                    .into_iter()
                    .map(Arg::Ref)
                    .collect(),
            )]),
            Arg::Ref("hooks"),
        ],
        cast: false,
        returns: true,
    }
    .emit_async(module, vec![]);
    declaration!(
        module,
        Interface {
            exported: false,
            name: "RefreshOperation",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("current", named("CodexTokens"), false, false, &[]),
                field("loginId", named("string"), false, false, &[]),
                field("options", named("CodexOAuthOptions"), false, false, &[]),
                field("operation", named("CredentialOperationOptions"), false, false, &[]),
            ],
        }
    );
    hooks(
        module,
        "hooks",
        &[
            "captureCodexStore",
            "resolveAccountId",
            "shouldRefresh",
            "withCredentialRefresh",
            "credentialLoginId",
            "issuerOf",
            "clientIdOf",
            "oauthFetch",
            "readResponseText",
            "readJson",
            "readStore",
            "commitStore",
            "CodexRefreshError",
            "requireRefreshTokens",
            "policy",
            "task",
        ],
    );
}

fn promise(name: &'static str) -> Ty {
    applied("Promise", vec![named(name)])
}

fn device_call(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    comments: super::super::Docs,
    params: Vec<Parameter>,
    output: Ty,
    asynchronous: bool,
) {
    let body = if asynchronous {
        Body::AsyncGlue {
            entry: "codexGlue",
            operation,
            hooks: "hooks",
        }
    } else {
        Body::Glue {
            entry: "codexGlue",
            operation,
            hooks: "hooks",
        }
    };
    Function {
        name,
        comments,
        overloads: vec![],
        signature: Signature::new(params, output),
        body,
    }
    .emit(module);
}
