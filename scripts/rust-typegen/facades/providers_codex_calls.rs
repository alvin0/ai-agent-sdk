use super::super::{
    Binding::{Type, Value},
    Body, Function, Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use crate::render::{Declaration, Item, Type as Ty};

pub(super) fn oauth_http(module: &mut Module) {
    link(module, false, &[Value("readResponse")], "./catalog.ts");
    link(module, false, &[Value("rejectCodexRedirect")], "./common/no-follow.ts");
    link(
        module,
        false,
        &[
            Value("DEFAULT_CODEX_ISSUER"),
            Value("CODEX_CLIENT_ID"),
            Type("CodexOAuthOptions"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy"), Value("task")],
        "./common/runtime.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("policy"),
            Hook::Value("task"),
            Hook::Value("readResponse"),
            Hook::Value("rejectCodexRedirect"),
            Hook::Alias("issuer", "DEFAULT_CODEX_ISSUER"),
            Hook::Alias("clientId", "CODEX_CLIENT_ID"),
        ],
    );
    let options = || required("options", "CodexOAuthOptions");
    let response = || required("response", "Response");
    let promise = |ty| applied("Promise", vec![ty]);
    let record = || applied("Record", vec![named("string"), named("unknown")]);
    for (name, operation) in [("issuerOf", "codexIssuer"), ("clientIdOf", "codexClientId")] {
        dispatch(module, name, operation, vec![options()], named("string"), false);
    }
    dispatch(
        module,
        "oauthFetch",
        "codexFetch",
        vec![
            options(),
            Parameter::required("input", Ty::Union(vec![named("string"), named("URL")])),
            required("init", "RequestInit"),
        ],
        promise(named("Response")),
        true,
    );
    dispatch(
        module,
        "readResponseText",
        "codexReadText",
        vec![response(), options()],
        promise(named("string")),
        true,
    );
    dispatch(
        module,
        "positiveSafeInteger",
        "codexPositive",
        vec![required("value", "number"), required("field", "string")],
        named("number"),
        false,
    );
    dispatch(
        module,
        "readJson",
        "codexReadJson",
        vec![response(), required("what", "string"), options()],
        promise(record()),
        true,
    );
    dispatch(
        module,
        "requireString",
        "codexRequired",
        vec![
            Parameter::required("source", record()),
            required("key", "string"),
            required("what", "string"),
        ],
        named("string"),
        false,
    );
}

pub(super) fn adapter_options(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ResponsesDialect")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
    link(
        module,
        false,
        &[Value("codexResponseMediaFetch")],
        "./common/response-media.ts",
    );
    link(
        module,
        false,
        &[
            Value("CODEX_BASE_URL"),
            Type("CodexAdapterOptions"),
            Type("CodexRevisionedAdapterOptions"),
        ],
        "./adapter-types.ts",
    );
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy")],
        "./common/runtime.ts",
    );
    declaration!(
        module,
        Alias {
            exported: false,
            name: "Options",
            docs: &[],
            generic: vec![],
            ty: Ty::Union(vec![
                named("CodexAdapterOptions"),
                named("CodexRevisionedAdapterOptions")
            ]),
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "Plan",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("promptCacheKey", named("string"), false, false, &[]),
                field(
                    "dialect",
                    applied("Partial", vec![named("ResponsesDialect")]),
                    false,
                    false,
                    &[]
                ),
                field("clientVersion", named("string"), false, false, &[]),
                field(
                    "catalogLimits",
                    Ty::Object(
                        ["maxBytes", "maxModels", "maxChunks", "timeoutMs"]
                            .into_iter()
                            .map(|name| field(name, named("number"), false, false, &[]))
                            .collect()
                    ),
                    false,
                    false,
                    &[],
                ),
            ],
        }
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("policy"),
            Hook::Alias("base", "CODEX_BASE_URL"),
            Hook::Value("codexResponseMediaFetch"),
        ],
    );
    dispatch(
        module,
        "adapterPlan",
        "codexAdapterPlan",
        vec![required("options", "Options")],
        named("Plan"),
        false,
    );
    dispatch(
        module,
        "adapterOptions",
        "codexAdapterOptions",
        vec![required("options", "Options")],
        named("unknown"),
        false,
    );
}

fn required(name: &'static str, ty: &'static str) -> Parameter {
    Parameter::required(name, named(ty))
}

fn dispatch(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    params: Vec<Parameter>,
    result: Ty,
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
        comments: &[],
        overloads: vec![],
        signature: Signature::new(params, result),
        body,
    }
    .emit(module);
}
