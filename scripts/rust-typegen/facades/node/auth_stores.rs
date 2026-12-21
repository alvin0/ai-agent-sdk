use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

struct CodexAuthPathOptions;
impl Declaration for CodexAuthPathOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CodexAuthPathOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "cwd",
                    named("string"),
                    true,
                    true,
                    &["Base for relative paths. Defaults to `process.cwd()`."],
                ),
                field(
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
                    true,
                    true,
                    &["Environment source. Defaults to `process.env`."],
                ),
            ],
        }
    }
}

pub(super) fn auth_node_codex_store(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineCredentialStore")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Value("accountAuthPath")], "./common/account-path.ts");
    link(
        module,
        false,
        &[
            Value("authPath"),
            Value("credential"),
            Value("nodeGlue"),
            Value("validateRevision"),
        ],
        "./common/bridge.ts",
    );
    link(
        module,
        false,
        &[Type("CodexAuthStore"), Type("CodexCredentialStore")],
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    module.module_docs(&[]);
    crate::facades::export_string(
        module,
        "DEFAULT_CODEX_AUTH_PATH",
        super::auth_paths::DEFAULT_CODEX_AUTH_PATH,
    );
    module.module_docs(&[]);
    crate::facades::export_string(module, "CODEX_AUTH_PATH_ENV", super::auth_paths::CODEX_AUTH_PATH_ENV);
    module.item::<CodexAuthPathOptions>();
    Forward {
        name: "codexAccountAuthPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("name", named("string"))],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "accountAuthPath",
            operation: "codex",
            packet: Packet::Flat(vec![Argument::Binding("name")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "resolveCodexAuthPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("explicitPath", named("string")),
                Parameter::defaulted("options", named("CodexAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "authPath",
            operation: "codex",
            packet: Packet::Flat(vec![
                Argument::Binding("explicitPath"),
                Argument::Binding("options"),
                Argument::Binding("CODEX_AUTH_PATH_ENV"),
                Argument::Binding("DEFAULT_CODEX_AUTH_PATH"),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Text("provider", "codex"),
            Capability::Text("id", "codex-file-credentials"),
            Capability::Text("label", "Codex file credential store"),
            Capability::Alias("resolveAuthPath", "resolveCodexAuthPath"),
            Capability::Binding("defineCredentialStore"),
            Capability::Binding("credential"),
            Capability::Binding("validateRevision"),
        ],
    );
    Forward {
        name: "fileCodexAuthStore",
        comments: &["@deprecated Use the revisioned {@link fileCodexCredentialStore}."],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("path", named("string")),
                Parameter::defaulted("options", named("CodexAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("CodexAuthStore"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authFileStore",
            packet: Packet::Array(vec![
                Argument::Binding("path"),
                Argument::Binding("options"),
                Argument::Boolean(false),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "fileCodexCredentialStore",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("path", named("string")),
                Parameter::defaulted("options", named("CodexAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("CodexCredentialStore"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authFileStore",
            packet: Packet::Array(vec![
                Argument::Binding("path"),
                Argument::Binding("options"),
                Argument::Boolean(true),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}

struct CopilotAuthPathOptions;
impl Declaration for CopilotAuthPathOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CopilotAuthPathOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "cwd",
                    named("string"),
                    true,
                    true,
                    &["Base for relative paths. Defaults to `process.cwd()`."],
                ),
                field(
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
                    true,
                    true,
                    &["Environment source. Defaults to `process.env`."],
                ),
            ],
        }
    }
}

pub(super) fn auth_node_copilot_store(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineCredentialStore")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Value("accountAuthPath")], "./common/account-path.ts");
    link(
        module,
        false,
        &[
            Value("authPath"),
            Value("credential"),
            Value("nodeGlue"),
            Value("validateRevision"),
        ],
        "./common/bridge.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotAuthStore"), Type("CopilotCredentialStore")],
        "@alvin0/ai-agent-sdk-provider-copilot",
    );
    module.module_docs(&[]);
    crate::facades::export_string(
        module,
        "DEFAULT_COPILOT_AUTH_PATH",
        super::auth_paths::DEFAULT_COPILOT_AUTH_PATH,
    );
    module.module_docs(&[]);
    crate::facades::export_string(
        module,
        "COPILOT_AUTH_PATH_ENV",
        super::auth_paths::COPILOT_AUTH_PATH_ENV,
    );
    module.item::<CopilotAuthPathOptions>();
    Forward {
        name: "copilotAccountAuthPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("name", named("string"))],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "accountAuthPath",
            operation: "copilot",
            packet: Packet::Flat(vec![Argument::Binding("name")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "resolveCopilotAuthPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("explicitPath", named("string")),
                Parameter::defaulted("options", named("CopilotAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "authPath",
            operation: "copilot",
            packet: Packet::Flat(vec![
                Argument::Binding("explicitPath"),
                Argument::Binding("options"),
                Argument::Binding("COPILOT_AUTH_PATH_ENV"),
                Argument::Binding("DEFAULT_COPILOT_AUTH_PATH"),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Text("provider", "copilot"),
            Capability::Text("id", "copilot-file-credentials"),
            Capability::Text("label", "Copilot file credential store"),
            Capability::Alias("resolveAuthPath", "resolveCopilotAuthPath"),
            Capability::Binding("defineCredentialStore"),
            Capability::Binding("credential"),
            Capability::Binding("validateRevision"),
        ],
    );
    Forward {
        name: "fileCopilotAuthStore",
        comments: &["@deprecated Use the revisioned {@link fileCopilotCredentialStore}."],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("path", named("string")),
                Parameter::defaulted("options", named("CopilotAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("CopilotAuthStore"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authFileStore",
            packet: Packet::Array(vec![
                Argument::Binding("path"),
                Argument::Binding("options"),
                Argument::Boolean(false),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "fileCopilotCredentialStore",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::optional("path", named("string")),
                Parameter::defaulted("options", named("CopilotAuthPathOptions"), DefaultValue::EmptyObject),
            ],
            result: named("CopilotCredentialStore"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authFileStore",
            packet: Packet::Array(vec![
                Argument::Binding("path"),
                Argument::Binding("options"),
                Argument::Boolean(true),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
