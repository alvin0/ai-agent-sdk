use super::*;

pub(super) fn rust_host_skill_catalog(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Value("agentTask")], "./agent-task.ts");
    link(
        module,
        false,
        &[Binding::Type("SkillCatalog"), Binding::Type("SkillCatalogOptions")],
        "../../agent/skill/catalog.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("defineSkill"),
            Binding::Value("skillSummary"),
            Binding::Value("validateSkillId"),
            Binding::Value("validateSkillResourcePath"),
        ],
        "../../agent/skill/definition.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("skillProviderLogger")],
        "../../agent/skill/provider/context.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("SKILL_ERROR_CODES")],
        "../../agent/skill/provider/config.ts",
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
        &[Binding::Type("RuntimeSkillSource")],
        "../../agent/skill/provider/types.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("catalogEntryBytes"),
            Binding::Value("addUnique"),
            Binding::Value("captureCatalogSources"),
            Binding::Value("freezeSummaries"),
            Binding::Value("isRuntimeProvider"),
            Binding::Value("referenceInvalid"),
            Binding::Value("referenceOnly"),
            Binding::Value("referenceUnavailable"),
            Binding::Value("summaryFromReferenceInput"),
            Binding::Value("validateResourceContent"),
            Binding::Value("loadLegacyEntry"),
            Binding::Value("readLegacyResource"),
        ],
        "../../agent/skill/catalog-entries.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("sameCatalogEntry")],
        "../../agent/skill/catalog-equality.ts",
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
        &[Binding::Value("collectCatalogEntries")],
        "../../agent/skill/catalog-discovery.ts",
    );
    forward(
        module,
        "createSkillCatalogHost",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("owner", named("SkillCatalog")),
                Parameter::required("sources", Type::Array(Box::new(named("RuntimeSkillSource")), true)),
                Parameter::required("options", named("SkillCatalogOptions")),
            ],
            named("SkillCatalog"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "skillCatalog"),
        &[
            Packet::Argument("owner"),
            Packet::Argument("sources"),
            Packet::Argument("options"),
            Packet::Hooks(&[
                ("agentTask", Packet::Argument("agentTask")),
                ("defineSkill", Packet::Argument("defineSkill")),
                ("skillSummary", Packet::Argument("skillSummary")),
                ("validateSkillId", Packet::Argument("validateSkillId")),
                (
                    "validateSkillResourcePath",
                    Packet::Argument("validateSkillResourcePath"),
                ),
                ("AgentSdkError", Packet::Argument("AgentSdkError")),
                ("skillProviderLogger", Packet::Argument("skillProviderLogger")),
                (
                    "referenceInvalidCode",
                    Packet::Property("SKILL_ERROR_CODES", "REFERENCE_INVALID"),
                ),
                ("captureSkillReference", Packet::Argument("captureSkillReference")),
                ("catalogEntryBytes", Packet::Argument("catalogEntryBytes")),
                ("addUnique", Packet::Argument("addUnique")),
                ("captureCatalogSources", Packet::Argument("captureCatalogSources")),
                ("freezeSummaries", Packet::Argument("freezeSummaries")),
                ("isRuntimeProvider", Packet::Argument("isRuntimeProvider")),
                ("referenceInvalid", Packet::Argument("referenceInvalid")),
                ("referenceOnly", Packet::Argument("referenceOnly")),
                ("referenceUnavailable", Packet::Argument("referenceUnavailable")),
                (
                    "summaryFromReferenceInput",
                    Packet::Argument("summaryFromReferenceInput"),
                ),
                ("validateResourceContent", Packet::Argument("validateResourceContent")),
                ("loadLegacyEntry", Packet::Argument("loadLegacyEntry")),
                ("readLegacyResource", Packet::Argument("readLegacyResource")),
                ("sameCatalogEntry", Packet::Argument("sameCatalogEntry")),
                ("sameSkillResource", Packet::Argument("sameSkillResource")),
                ("collectCatalogEntries", Packet::Argument("collectCatalogEntries")),
            ]),
        ],
    );
}

pub(super) fn rust_host_turn_hook(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(module, false, &[Binding::Value("createRustHost")], "./host.ts");
    link(module, false, &[Binding::Value("runRustTask")], "./executor.ts");
    link(
        module,
        false,
        &[Binding::Value("StreamAbortError")],
        "../../agent/loop/turn/cancellation.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("codedRuntimeError")],
        "../../agent/loop/turn/common.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunTurnOptions")],
        "../../agent/loop/turn/types.ts",
    );
    module.item::<Decl<19>>();
    module.link("export type", &["Fault"], None);
    constant_hooks(
        module,
        "hooks",
        &[
            ("requireAgentRuntime", Packet::Argument("requireAgentRuntime")),
            ("createRustHost", Packet::Argument("createRustHost")),
            ("runRustTask", Packet::Argument("runRustTask")),
            ("StreamAbortError", Packet::Argument("StreamAbortError")),
            ("codedRuntimeError", Packet::Argument("codedRuntimeError")),
        ],
        false,
    );
    forward(
        module,
        "driveTurnHook",
        FunctionKind::Async,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("pending", Type::Apply("Promise", vec![named("T")])),
                Parameter::required("options", named("RunTurnOptions")),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required(
                    "metadata",
                    Type::Object(vec![
                        member("name", named("string"), false, MemberFormat::Mutable, &[]),
                        member(
                            "onCancellation",
                            Type::Callback(
                                vec![argument("reason", named("unknown"), false, false)],
                                Box::new(named("void")),
                            ),
                            true,
                            MemberFormat::Mutable,
                            &[],
                        ),
                    ]),
                ),
            ],
            result: Type::Apply("Promise", vec![named("T")]),
        },
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "driveTurnHook"),
        &[
            Packet::Argument("pending"),
            Packet::Argument("options"),
            Packet::Argument("signal"),
            Packet::Argument("metadata"),
            Packet::Argument("hooks"),
        ],
    );
}

impl Schema<19> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Fault",
            docs: &[],
            generic: vec![],
            ty: Type::Object(vec![
                member("code", named("string"), false, MemberFormat::Mutable, &[]),
                member("message", named("string"), false, MemberFormat::Mutable, &[]),
            ]),
        }
    }
}
