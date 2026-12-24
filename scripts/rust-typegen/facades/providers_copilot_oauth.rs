use super::super::{
    Binding::{Type, Value},
    Body, DefaultValue, Function, Hook, Module, Parameter, Signature, applied, emit_hooks, link, named,
};
use crate::companions::provider_copilot::oauth;

pub(super) fn oauth_facade(module: &mut Module) {
    module.module_docs(&[
        "The OAuth device flow behind the Copilot credential file.",
        "",
        "Device code rather than a browser redirect for the same reason the Codex",
        "provider chose it: this SDK has no business binding a localhost port, and the",
        "flow has to work over SSH, in containers, and in CI with no callback server.",
        "",
        "## Client identity",
        "",
        "`COPILOT_OAUTH_CLIENT_ID` is one of three `Client_Identity_Constants` in this",
        "package — the other two are `COPILOT_EDITOR_VERSION` and",
        "`COPILOT_EDITOR_PLUGIN_VERSION` in `./adapter.ts`. All three default to values",
        "that make this SDK identify itself AS AN EDITOR CLIENT when it signs in and",
        "when it calls the Copilot surface. That is not a side effect; it is what makes",
        "the surface answer at all, because `copilot_internal/v2/token` only accepts a",
        "token minted by an OAuth App on GitHub's allowlist and a personal access token",
        "cannot stand in for one.",
        "",
        "Because presenting as another client is a decision the caller should be able",
        "to see and change, all three are EXPORTED, OVERRIDABLE constants rather than",
        "hidden values buried in a request builder — the same reason",
        "`CODEX_CLIENT_VERSION` is an exported constant in `provider-codex`. Each also",
        "has a matching named option (`clientId` here, `editorHeaders` on the adapter),",
        "so overriding one needs no fork. See the README and the \"Client identity\"",
        "section of the docs for the full tradeoff, and prefer a provider's official",
        "first-party surface for production.",
        "",
        "## The two legs, and what is load-bearing about each",
        "",
        "```text",
        "POST {issuer}/login/device/code        → { device_code, user_code,",
        "  Accept: application/json               verification_uri, expires_in, interval }",
        "",
        "POST {issuer}/login/oauth/access_token → { access_token, token_type, scope }",
        "  Accept: application/json               or HTTP 200 { error, interval? }",
        "```",
        "",
        "`Accept: application/json` is mandatory on BOTH legs, and the error channel on",
        "the second leg is an HTTP 200 carrying `error` — see",
        "{@link pollForCopilotToken} for why each of those changes the shape of the",
        "code rather than just its headers.",
        "",
        "@module ai-agent-sdk/providers/copilot/oauth",
    ]);
    link(
        module,
        false,
        &[Value("copilotUrl"), Value("issuerOf")],
        "./common/http.ts",
    );
    link(
        module,
        false,
        &[Value("captureCopilotStore")],
        "./common/store-capture.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotAuthStore"), Type("CopilotCredentialStore")],
        "./common/store-types.ts",
    );
    link(
        module,
        false,
        &[
            Value("DEFAULT_COPILOT_OAUTH_ISSUER"),
            Value("COPILOT_OAUTH_CLIENT_ID"),
            Value("COPILOT_OAUTH_SCOPE"),
            Value("DEVICE_CODE_PATH"),
            Value("NEVER_ABORTED_SIGNAL"),
            Value("NULL_LOGGER"),
            Type("CopilotOAuthOptions"),
            Type("CopilotDeviceCode"),
            Type("CopilotLoginProgress"),
            Type("CopilotLoginResult"),
            Type("AnyCopilotStore"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("DEFAULT_COPILOT_OAUTH_ISSUER"),
            Value("COPILOT_OAUTH_CLIENT_ID"),
            Value("COPILOT_OAUTH_SCOPE"),
            Value("COPILOT_DEVICE_CODE_MAX_WAIT_MS"),
            Value("COPILOT_DEFAULT_POLL_INTERVAL_SECONDS"),
            Value("COPILOT_SLOW_DOWN_INCREMENT_SECONDS"),
            Value("COPILOT_DEVICE_LOGIN_WARNING"),
            Value("DEFAULT_COPILOT_TIMER"),
        ],
        "./oauth-types.ts",
    );
    oauth::emit_0(module);
    link(module, false, &[Value("verificationUrlOf")], "./oauth-http.ts");
    link(module, false, &[Value("copilotHttpTask")], "./common/bridge-http.ts");
    link(
        module,
        false,
        &[Value("copilotEffect"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Value("timerOf"), Value("readStore"), Value("commitStore")],
        "./oauth-support.ts",
    );
    link(module, false, &[Value("pollForCopilotToken")], "./oauth-poll.ts");
    super::family_shape::runtime_dispatch(module, "dispatch", "requireCopilotRuntime");
    Function {
        name: "requestCopilotDeviceCode",
        comments: &["Start a device authorization."],
        overloads: vec![],
        signature: Signature::new(
            vec![option("options", "CopilotOAuthOptions", true)],
            promise("CopilotDeviceCode"),
        ),
        body: dispatch("copilotDeviceCode"),
    }
    .emit(module);
    let login = |store, defaults| {
        Signature::new(
            vec![
                Parameter::required("store", named(store)),
                option("options", "CopilotOAuthOptions", defaults),
                option("progress", "CopilotLoginProgress", defaults),
            ],
            promise("CopilotLoginResult"),
        )
    };
    Function {
        name: "runCopilotDeviceLogin",
        comments: &[],
        overloads: vec![login("CopilotCredentialStore", false), login("CopilotAuthStore", false)],
        signature: login("AnyCopilotStore", true),
        body: dispatch("copilotDeviceLogin"),
    }
    .emit(module);
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("issuerOf"),
            Hook::Value("copilotUrl"),
            Hook::Value("copilotHttpTask"),
            Hook::Value("verificationUrlOf"),
            Hook::Value("captureCopilotStore"),
            Hook::Value("copilotEffect"),
            Hook::Value("readStore"),
            Hook::Value("commitStore"),
            Hook::Value("timerOf"),
            Hook::Value("requestCopilotDeviceCode"),
            Hook::Value("pollForCopilotToken"),
            Hook::Alias("issuer", "DEFAULT_COPILOT_OAUTH_ISSUER"),
            Hook::Alias("clientId", "COPILOT_OAUTH_CLIENT_ID"),
            Hook::Alias("scope", "COPILOT_OAUTH_SCOPE"),
            Hook::Alias("path", "DEVICE_CODE_PATH"),
            Hook::Alias("neverAborted", "NEVER_ABORTED_SIGNAL"),
            Hook::Alias("logger", "NULL_LOGGER"),
        ],
    );
}

fn dispatch(operation: &'static str) -> Body {
    Body::AsyncGlue {
        entry: "dispatch",
        operation,
        hooks: "hooks",
    }
}

fn option(name: &'static str, ty: &'static str, defaults: bool) -> Parameter {
    if defaults {
        Parameter::defaulted(name, named(ty), DefaultValue::EmptyObject)
    } else {
        Parameter::optional(name, named(ty))
    }
}

fn promise(name: &'static str) -> super::super::Type {
    applied("Promise", vec![named(name)])
}
