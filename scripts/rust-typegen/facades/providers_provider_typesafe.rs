use super::super::Binding::{Type, Value};
use super::super::{Module, applied, field, link, named};
use crate::render::Type as Ty;
use crate::render::{Declaration, Item};

pub(super) fn adapter(module: &mut Module) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[
            Value("DecisionAdapter"),
            Value("defineDecisionProviderPlugin"),
            Type("DecisionProviderPlugin"),
        ],
        "@alvin0/ai-agent-sdk-decision-adapter",
    );
    let options = [Type("TypesafeAdapterOptions"), Type("TypesafePluginOptions")];
    link(module, false, &options, "./types.ts");
    link(module, true, &options, "./types.ts");
    super::plugin_shape::PluginFactory {
        adapter: "DecisionAdapter",
        define: "defineDecisionProviderPlugin",
        plugin: "DecisionProviderPlugin",
        symbol: "@alvin0/ai-agent-sdk/native-decision-adapter",
        family: "typesafe",
        package: "provider-typesafe",
        create_adapter: "typesafeAdapter",
        create_plugin: "typesafePlugin",
        adapter_options: "TypesafeAdapterOptions",
        plugin_options: "TypesafePluginOptions",
    }
    .emit(module);
}

pub(super) fn types(module: &mut Module) {
    link(
        module,
        false,
        &[Type("CredentialInput"), Type("RetryPolicyConfig")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "TypesafeAdapterOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("apiKey", named("CredentialInput"), true, false, &[]),
                field(
                    "baseUrl",
                    Ty::Union(vec![named("string"), named("URL")]),
                    true,
                    true,
                    &["API root including /v1. Default: https://api.typesafe.ai/v1"]
                ),
                field("fetch", Ty::Query("globalThis.fetch"), true, true, &[]),
                field(
                    "headers",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])]
                    ),
                    true,
                    true,
                    &[]
                ),
                field("requestTimeoutMs", named("number"), true, true, &[]),
                field("maxRequestBytes", named("number"), true, true, &[]),
                field("maxResponseBytes", named("number"), true, true, &[]),
                field("retryPolicy", named("RetryPolicyConfig"), true, true, &[]),
                field(
                    "allowInsecureHttp",
                    named("boolean"),
                    true,
                    true,
                    &["For explicitly configured development endpoints only."]
                )
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "TypesafePluginOptions",
            docs: &[],
            generic: vec![],
            bases: vec![named("TypesafeAdapterOptions")],
            members: vec![
                field("id", named("string"), true, true, &[]),
                field("routes", Ty::Array(Box::new(named("string")), true), true, true, &[])
            ]
        }
    );
}
