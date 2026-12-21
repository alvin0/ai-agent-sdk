use super::shapes::{
    Argument, Capability, DefaultArgument, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature,
    default_parameter, hooks, inferred_factory,
};
use crate::{
    facades::{
        Binding::{Type, Value},
        DefaultValue, Module, applied, export_string, field, link, named,
    },
    render::{Declaration, Generic, Item, Type as TsType, literal},
};

#[path = "../../../../rust/core/src/node/auth_oauth_environment.rs"]
mod facts;

const PROVIDER: &str = "@alvin0/ai-agent-sdk-provider-antigravity";

pub(super) fn environment(module: &mut Module) {
    link(module, false, &[Type("AntigravityOAuthOptions")], PROVIDER);
    link(module, false, &[Value("nodeGlue")], "./common/bridge.ts");
    export_string(module, "ANTIGRAVITY_CLIENT_ID_ENV", facts::ANTIGRAVITY_CLIENT_ID_ENV);
    export_string(
        module,
        "ANTIGRAVITY_CLIENT_SECRET_ENV",
        facts::ANTIGRAVITY_CLIENT_SECRET_ENV,
    );
    // This routine's binding owns environment reads so configured credentials remain lazy.
    let _ = (facts::should_check_client_match, facts::use_environment_secret);
    Forward {
        name: "withAntigravityOAuthEnvironment",
        comments: &[
            "Node-only defaults. Explicit options take precedence; Universal code never consults the environment.",
        ],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: Some(named("AntigravityOAuthOptions")),
                default: None,
            }],
            params: vec![
                Parameter::required("options", named("T")),
                default_parameter(
                    "env",
                    applied(
                        "Readonly",
                        vec![applied(
                            "Record",
                            vec![
                                named("string"),
                                TsType::Union(vec![named("string"), named("undefined")]),
                            ],
                        )],
                    ),
                    DefaultArgument::Member("process", "env"),
                ),
            ],
            result: named("T"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authOAuthEnvironment",
            packet: Packet::Array(vec![Argument::Binding("options"), Argument::Binding("env")]),
            hooks: Hooks::Inline(vec![]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}

struct Options;
impl Declaration for Options {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "AntigravityNodeProviderOptions",
            docs: &[],
            generic: vec![],
            bases: vec![applied(
                "Omit",
                vec![named("AntigravityPluginOptions"), literal("authStore")],
            )],
            members: vec![
                field("authStore", named("AntigravityCredentialStore"), true, true, &[]),
                field("account", named("string"), true, true, &[]),
            ],
        }
    }
}

pub(super) fn provider(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("antigravityAdapter"),
            Value("antigravityPlugin"),
            Type("AntigravityCredentialStore"),
            Type("AntigravityPluginOptions"),
            Type("AntigravityProviderOptions"),
        ],
        PROVIDER,
    );
    link(
        module,
        false,
        &[
            Value("antigravityAccountAuthPath"),
            Value("fileAntigravityCredentialStore"),
        ],
        "./antigravity-store.ts",
    );
    link(module, false, &[Value("withDefaultNodeFetch")], "./http2/default.ts");
    link(
        module,
        false,
        &[Value("withAntigravityOAuthEnvironment")],
        "./antigravity-oauth.ts",
    );
    link(module, false, &[Value("nodeGlue")], "./common/bridge.ts");
    module.item::<Options>();
    hooks(
        module,
        "hooks",
        &[
            Capability::Alias("accountPath", "antigravityAccountAuthPath"),
            Capability::Alias("store", "fileAntigravityCredentialStore"),
            Capability::Binding("withDefaultNodeFetch"),
            Capability::Binding("withAntigravityOAuthEnvironment"),
        ],
    );
    for (name, factory) in [
        ("antigravityNodeProviderPlugin", "antigravityPlugin"),
        ("antigravityNodeAdapter", "antigravityAdapter"),
    ] {
        inferred_factory(
            module,
            name,
            factory,
            &Signature::new(
                vec![Parameter::defaulted(
                    "options",
                    named("AntigravityNodeProviderOptions"),
                    DefaultValue::EmptyObject,
                )],
                named("AntigravityProviderOptions"),
            ),
            Dispatch {
                entry: "nodeGlue",
                operation: "authProviderOptions",
                packet: Packet::Array(vec![Argument::Binding("options"), Argument::Text("antigravity")]),
                hooks: Hooks::Named("hooks"),
                tail: vec![],
            },
        );
    }
    link(module, true, &[], PROVIDER);
    link(module, true, &[], "./antigravity-store.ts");
    link(
        module,
        true,
        &[
            Value("ANTIGRAVITY_CLIENT_ID_ENV"),
            Value("ANTIGRAVITY_CLIENT_SECRET_ENV"),
        ],
        "./antigravity-oauth.ts",
    );
    link(
        module,
        true,
        &[
            Value("runAntigravityBrowserLogin"),
            Type("AntigravityBrowserLoginOptions"),
            Type("AntigravityBrowserLoginProgress"),
        ],
        "./antigravity-browser.ts",
    );
}
