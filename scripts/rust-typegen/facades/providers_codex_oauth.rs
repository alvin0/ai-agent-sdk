use super::super::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, applied, hooks, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::companions::provider_codex::oauth;
use crate::render::Type as Ty;

const STORE_TYPES: [&str; 2] = ["CodexCredentialStore", "CodexAuthStore"];

pub(super) fn oauth_facade(module: &mut Module) {
    link(
        module,
        false,
        &[Value("codexGlue"), Value("effect"), Value("policy")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[
            Value("readJwtClaims"),
            Value("requireTokens"),
            Value("shouldRefresh"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
            Type("CodexTokens"),
        ],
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
            Type("GetCodexTokensOptions"),
            Type("CodexLoginProgress"),
            Type("CodexLoginResult"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[Value("credentialOperation"), Value("readStore"), Value("commitStore")],
        "./oauth-store.ts",
    );
    link(
        module,
        false,
        &[
            Value("requestDeviceCode"),
            Value("pollForAuthorization"),
            Value("exchangeCodeForTokens"),
            Value("authFileFor"),
        ],
        "./oauth-device.ts",
    );
    link(
        module,
        false,
        &[Value("refreshCodexTokensWithOperation")],
        "./oauth-refresh.ts",
    );
    link(
        module,
        false,
        &[
            Value("authorizationCodeFrom"),
            Type("CodexBrowserAuthorization"),
            Type("CodexBrowserCallback"),
        ],
        "./oauth-browser.ts",
    );
    link(
        module,
        true,
        &[Value("refreshCodexTokensWithOperation")],
        "./oauth-refresh.ts",
    );
    link(module, true, &[Value("requestDeviceCode")], "./oauth-device.ts");
    link(
        module,
        true,
        &[
            Value("CODEX_BROWSER_CALLBACK_PATH"),
            Value("CODEX_BROWSER_CALLBACK_PORT"),
            Value("createBrowserAuthorization"),
            Type("CodexBrowserAuthorization"),
            Type("CodexBrowserAuthorizationOptions"),
            Type("CodexBrowserCallback"),
        ],
        "./oauth-browser.ts",
    );
    link(module, true, &[Value("CodexRefreshError")], "./common/oauth-errors.ts");
    oauth::emit_1(module);
    link(
        module,
        true,
        &[Value("DEFAULT_CODEX_ISSUER"), Value("CODEX_CLIENT_ID")],
        "./oauth-types.ts",
    );
    oauth::emit_2(module);
    hooks(
        module,
        "hooks",
        &[
            "captureCodexStore",
            "credentialOperation",
            "readStore",
            "commitStore",
            "requestDeviceCode",
            "pollForAuthorization",
            "exchangeCodeForTokens",
            "authFileFor",
            "refreshCodexTokensWithOperation",
            "authorizationCodeFrom",
            "readJwtClaims",
            "requireTokens",
            "shouldRefresh",
            "policy",
            "effect",
        ],
    );
    let get_tokens = Signature::new(
        vec![
            Parameter::required("store", Ty::Union(STORE_TYPES.into_iter().map(named).collect())),
            option("options", "GetCodexTokensOptions", true),
        ],
        promise("CodexTokens"),
    );
    dispatch(
        module,
        "getCodexTokens",
        "codexGetTokens",
        &["Read and refresh Codex tokens from an injected store."],
        get_tokens,
        vec![],
        refs(&["store", "options"]),
    );
    overloaded(
        module,
        "runDeviceCodeLogin",
        "codexDeviceLogin",
        &["Run a device-code login and persist the result."],
        |store, defaults| {
            vec![
                Parameter::required("store", named(store)),
                option("options", "CodexOAuthOptions", defaults),
                option("progress", "CodexLoginProgress", defaults),
            ]
        },
        "CodexLoginResult",
        refs(&["store", "options", "progress"]),
    );
    let mut browser_packet = refs(&["store", "options"]);
    browser_packet.push(Arg::Array(refs(&["authorization", "callback"])));
    overloaded(
        module,
        "completeBrowserLogin",
        "codexBrowserLogin",
        &["Finish browser authorization, exchange its code and persist the tokens."],
        |store, defaults| {
            vec![
                Parameter::required("store", named(store)),
                Parameter::required("authorization", named("CodexBrowserAuthorization")),
                Parameter::required("callback", named("CodexBrowserCallback")),
                option("options", "CodexOAuthOptions", defaults),
            ]
        },
        "CodexLoginResult",
        browser_packet,
    );
    overloaded(
        module,
        "refreshCodexTokens",
        "codexRefreshTokens",
        &["Exchange a refresh token for a fresh token set and persist it."],
        |store, defaults| {
            vec![
                Parameter::required("store", named(store)),
                option("options", "CodexOAuthOptions", defaults),
            ]
        },
        "CodexTokens",
        refs(&["store", "options"]),
    );
}

fn option(name: &'static str, ty: &'static str, defaults: bool) -> Parameter {
    if defaults {
        Parameter::defaulted(name, named(ty), DefaultValue::EmptyObject)
    } else {
        Parameter::optional(name, named(ty))
    }
}

fn promise(name: &'static str) -> Ty {
    applied("Promise", vec![named(name)])
}

fn refs(names: &[&'static str]) -> Vec<Arg> {
    names.iter().copied().map(Arg::Ref).collect()
}

fn overloaded(
    module: &mut Module,
    name: &'static str,
    method: &'static str,
    docs: super::super::Docs,
    params: impl Fn(&'static str, bool) -> Vec<Parameter>,
    output: &'static str,
    args: Vec<Arg>,
) {
    let overloads = STORE_TYPES
        .into_iter()
        .map(|ty| Signature::new(params(ty, false), promise(output)))
        .collect();
    let signature = Signature::new(params("AnyCodexStore", true), promise(output));
    dispatch(module, name, method, docs, signature, overloads, args);
}

fn dispatch(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    docs: super::super::Docs,
    signature: Signature,
    overloads: Vec<Signature>,
    packet: Vec<Arg>,
) {
    Call {
        name,
        docs,
        signature,
        target: Target::Function("codexGlue"),
        args: vec![Arg::Text(operation), Arg::Array(packet), Arg::Ref("hooks")],
        cast: false,
        returns: true,
    }
    .emit_async(module, overloads);
}
