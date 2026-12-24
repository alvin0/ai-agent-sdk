use super::*;

pub(super) fn rust_host_agent_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("definitionInput")],
        "./definition-input.ts",
    );
    link(module, false, &[Binding::Value("materialize")], "./plain.ts");
    link(
        module,
        false,
        &[
            Binding::Type("AgentDefinition"),
            Binding::Type("AgentDefinitionInput"),
            Binding::Type("AgentDefinitionOverrides"),
        ],
        "../../agent/define/definition.ts",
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
        &[Binding::Value("resolveMemoryConfig")],
        "../../agent/memory/memory.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("resolveCompactionConfig")],
        "../../agent/memory/compaction-config.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("resolveSkillOptions"),
            Binding::Value("validateSkillId"),
            Binding::Value("validateSkillSource"),
        ],
        "../../agent/skill/index.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("bindCodeMode"),
            Binding::Value("captureAgentCodeMode"),
            Binding::Value("codeModeField"),
        ],
        "../../agent/tool/code-mode.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("TOOL_DEFINITION_LIMITS")],
        "../../agent/tool/config.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("snapshotJsonObject")],
        "../../primitives/json-snapshot.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ModelOutputFormat")],
        "../../contract/output-format.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    constant_hooks(
        module,
        "intrinsics",
        &[
            ("trim", Packet::Intrinsic(&["String", "prototype", "trim"])),
            ("regexTest", Packet::Intrinsic(&["RegExp", "prototype", "test"])),
            ("regexExec", Packet::Intrinsic(&["RegExp", "prototype", "exec"])),
            ("isInteger", Packet::Property("Number", "isInteger")),
            ("isSafeInteger", Packet::Property("Number", "isSafeInteger")),
            ("identifier", Packet::Pattern("^[a-zA-Z][a-zA-Z0-9_-]*$")),
        ],
        false,
    );
    forward(
        module,
        "bridge",
        FunctionKind::Local,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("name", named("string")),
                Parameter::rest("args", Type::Array(Box::new(named("unknown")), false)),
            ],
            result: named("T"),
        },
        vec![],
        &[],
        Invoke::RuntimeHooks("requireAgentRuntime", "definitionHost"),
        &[
            Packet::Argument("name"),
            Packet::Hooks(&[
                ("", Packet::Spread("intrinsics")),
                ("definitionInput", Packet::Argument("definitionInput")),
                ("materialize", Packet::Argument("materialize")),
                ("captureContextSections", Packet::Argument("captureContextSections")),
                ("resolveMemoryConfig", Packet::Argument("resolveMemoryConfig")),
                ("resolveCompactionConfig", Packet::Argument("resolveCompactionConfig")),
                ("resolveSkillOptions", Packet::Argument("resolveSkillOptions")),
                ("validateSkillId", Packet::Argument("validateSkillId")),
                ("validateSkillSource", Packet::Argument("validateSkillSource")),
                ("bindCodeMode", Packet::Argument("bindCodeMode")),
                ("captureAgentCodeMode", Packet::Argument("captureAgentCodeMode")),
                ("codeModeField", Packet::Argument("codeModeField")),
                ("snapshotJsonObject", Packet::Argument("snapshotJsonObject")),
                ("toolLimits", Packet::Argument("TOOL_DEFINITION_LIMITS")),
            ]),
            Packet::Spread("args"),
        ],
    );
    forward(
        module,
        "capturedDefinition",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("input", named("AgentDefinitionInput"))],
            named("AgentDefinition"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("define"), Packet::Argument("input")],
    );
    forward(
        module,
        "mergeAgentDefinition",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("source", named("AgentDefinition")),
                Parameter::required(
                    "overrides",
                    Type::Intersection(vec![
                        named("AgentDefinitionOverrides"),
                        Type::Object(vec![member("id", named("string"), true, MemberFormat::Readonly, &[])]),
                    ]),
                ),
            ],
            named("AgentDefinitionInput"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("merge"),
            Packet::Argument("source"),
            Packet::Argument("overrides"),
        ],
    );
    forward(
        module,
        "captureAgentOutputFormat",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required(
                "value",
                Type::Union(vec![named("ModelOutputFormat"), named("undefined")]),
            )],
            Type::Union(vec![named("ModelOutputFormat"), named("undefined")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("output"), Packet::Argument("value")],
    );
}
