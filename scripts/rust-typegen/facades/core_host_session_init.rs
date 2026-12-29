use super::*;

pub(super) fn rust_host_agent_session_init(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("isTopLevelControl")],
        "../../agent/mode/control-tools.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("validateNativeAllow")],
        "../../agent/tool/program-exposure.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("isGeneratedControl")],
        "../../agent/tool/generated-control.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("codeModeSourceIds"),
            Binding::Value("codeModeRoleTools"),
            Binding::Value("defaultSource"),
        ],
        "../../agent/tool/program-grant.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("captureSessionCodeMode"),
            Binding::Value("resolveCodeMode"),
        ],
        "../../agent/tool/code-mode.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("captureGrantList")],
        "../../agent/tool/nested.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("captureContextSections")],
        "../../agent/context/section.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ContextSection")],
        "../../agent/context/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentDefinition")],
        "../../agent/define/definition.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentSessionOptions")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("ToolRegistry")],
        "../../agent/tool/registry.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("toolCatalog")],
        "./agent-session-common.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    constant_hooks(
        module,
        "codeMode",
        &[
            ("captureSessionCodeMode", Packet::Argument("captureSessionCodeMode")),
            ("resolveCodeMode", Packet::Argument("resolveCodeMode")),
            ("validateNativeAllow", Packet::Argument("validateNativeAllow")),
            ("captureGrantList", Packet::Argument("captureGrantList")),
            ("ToolRegistry", Packet::Argument("ToolRegistry")),
            ("isTopLevelControl", Packet::Argument("isTopLevelControl")),
            ("isGeneratedControl", Packet::Argument("isGeneratedControl")),
            ("codeModeSourceIds", Packet::Argument("codeModeSourceIds")),
            ("codeModeRoleTools", Packet::Argument("codeModeRoleTools")),
            ("defaultSource", Packet::Argument("defaultSource")),
            ("toolCatalog", Packet::Argument("toolCatalog")),
        ],
        true,
    );
    forward(
        module,
        "sessionContextSections",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("definition", named("AgentDefinition")),
                Parameter::required("options", named("AgentSessionOptions")),
            ],
            Type::Union(vec![
                Type::Array(Box::new(named("ContextSection")), true),
                named("undefined"),
            ]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "sessionSetup"),
        &[
            Packet::Operation("sections"),
            Packet::Argument("definition"),
            Packet::Argument("options"),
            Packet::Argument("captureContextSections"),
        ],
    );
    forward(
        module,
        "teamAttachmentOptions",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("options", named("AgentSessionOptions"))],
            Type::Apply("Record", vec![named("string"), named("unknown")]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "sessionSetup"),
        &[Packet::Operation("team"), Packet::Argument("options")],
    );
    forward(
        module,
        "sessionCodeMode",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("definition", named("AgentDefinition")),
                Parameter::required("options", named("AgentSessionOptions")),
                Parameter::optional("catalog", named("ToolRegistry")),
            ],
            Type::Object(vec![
                member(
                    "options",
                    named("AgentSessionOptions"),
                    false,
                    MemberFormat::Mutable,
                    &[],
                ),
                member(
                    "catalog",
                    Type::Union(vec![named("ToolRegistry"), named("undefined")]),
                    false,
                    MemberFormat::Mutable,
                    &[],
                ),
            ]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "sessionSetup"),
        &[
            Packet::Operation("codeMode"),
            Packet::Argument("definition"),
            Packet::Argument("options"),
            Packet::Argument("catalog"),
            Packet::Factory("codeMode"),
        ],
    );
}
