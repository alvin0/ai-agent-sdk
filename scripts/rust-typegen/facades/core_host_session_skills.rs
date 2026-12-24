use super::*;

pub(super) fn rust_host_agent_session_skills(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunAccountingPort")],
        "../../agent/accounting/contracts.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("SkillCatalog"), Binding::Type("SkillLookupOptions")],
        "../../agent/skill/index.ts",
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
        &[
            Binding::Type("AgentSessionActivatedSkillSnapshot"),
            Binding::Type("AgentSessionSnapshot"),
        ],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("captureSkillReference")],
        "../../agent/skill/provider/snapshot.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("sameSkillResource")],
        "../../agent/skill/activation-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    module.item::<Decl<7>>();
    constant_hooks(
        module,
        "hooks",
        &[
            ("captureSkillReference", Packet::Argument("captureSkillReference")),
            ("sameSkillResource", Packet::Argument("sameSkillResource")),
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            ("AgentSdkError", Packet::Argument("AgentSdkError")),
        ],
        false,
    );
    forward(
        module,
        "captureResumedSkillActivations",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required(
                    "skills",
                    Type::Indexed(Box::new(named("AgentSessionSnapshot")), Box::new(literal("skills"))),
                ),
                Parameter::required("catalog", Type::Union(vec![named("SkillCatalog"), named("undefined")])),
            ],
            Type::Array(Box::new(named("Activation")), true),
        ),
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "sessionSkills"),
        &[
            Packet::Operation("capture"),
            Packet::Argument("skills"),
            Packet::Argument("catalog"),
            Packet::Argument("undefined"),
            Packet::Argument("undefined"),
            Packet::Argument("hooks"),
        ],
    );
    module.item::<Decl<8>>();
    forward(
        module,
        "prepareSkills",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("definition", named("AgentDefinition")),
                Parameter::required("catalog", Type::Union(vec![named("SkillCatalog"), named("undefined")])),
                Parameter::required("pending", Type::Array(Box::new(named("Activation")), true)),
                Parameter::required("context", named("SkillPreparationContext")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "sessionSkills"),
        &[
            Packet::Operation("prepare"),
            Packet::Argument("definition"),
            Packet::Argument("catalog"),
            Packet::Argument("pending"),
            Packet::Argument("context"),
            Packet::Argument("hooks"),
        ],
    );
}

impl Schema<7> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Activation",
            docs: &[],
            generic: vec![],
            ty: named("AgentSessionActivatedSkillSnapshot"),
        }
    }
}

impl Schema<8> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "SkillPreparationContext",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "skillLookup",
                    Type::Callback(
                        vec![argument("signal", named("AbortSignal"), true, false)],
                        Box::new(named("SkillLookupOptions")),
                    ),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "clearPending",
                    Type::Callback(vec![], Box::new(named("void"))),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "signal",
                    Type::Union(vec![named("AbortSignal"), named("undefined")]),
                    true,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "accounting",
                    Type::Union(vec![named("RunAccountingPort"), named("undefined")]),
                    true,
                    MemberFormat::Readonly,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn rust_host_agent_trace(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Type("AgentProcessSpan"), Binding::Type("TraceEvent")],
        "../../agent/trace/trace.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("deepFreeze")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    forward(
        module,
        "projectTraceTree",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required(
                "events",
                Type::Array(Box::new(named("TraceEvent")), true),
            )],
            Type::Array(Box::new(named("AgentProcessSpan")), true),
        ),
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "projectAgentTrace"),
        &[Packet::Argument("events"), Packet::Argument("deepFreeze")],
    );
}
