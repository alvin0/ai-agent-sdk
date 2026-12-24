use super::*;

pub(super) fn rust_host_agent_session_input_state(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("History")],
        "../../agent/history/history.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("resolveHistoryLimits")],
        "../../agent/history/config.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("preRetentionLimits")],
        "../../agent/history/image-retention-storage.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("isManagedTeamNotice")],
        "../../agent/history/input-work.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("bindModelRequestBoundary"),
            Binding::Value("bindQueuedInput"),
        ],
        "../../agent/loop/turn/model-request-boundary.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentRunEvent"), Binding::Type("AgentRunOutcome")],
        "../../agent/mode/run-agent.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentInput"), Binding::Type("AgentSessionOptions")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("userMessage")],
        "./agent-session-common.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("hasOutstandingInput")],
        "./agent-session-outstanding-input.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("injectOwnedTurn"),
            Binding::Value("hasOwnedTurnInput"),
            Binding::Value("snapshotOwnedTurnInput"),
        ],
        "./run-turn-input.ts",
    );
    module.item::<Decl<200>>();
    constant_hooks(
        module,
        "hooks",
        &[
            ("History", Packet::Argument("History")),
            ("userMessage", Packet::Argument("userMessage")),
            ("resolveHistoryLimits", Packet::Argument("resolveHistoryLimits")),
            ("preRetentionLimits", Packet::Argument("preRetentionLimits")),
            ("isManagedTeamNotice", Packet::Argument("isManagedTeamNotice")),
            ("hasOutstandingInput", Packet::Argument("hasOutstandingInput")),
            ("bindModelRequestBoundary", Packet::Argument("bindModelRequestBoundary")),
            ("bindQueuedInput", Packet::Argument("bindQueuedInput")),
            ("injectOwnedTurn", Packet::Argument("injectOwnedTurn")),
            ("hasOwnedTurnInput", Packet::Argument("hasOwnedTurnInput")),
            ("snapshotOwnedTurnInput", Packet::Argument("snapshotOwnedTurnInput")),
        ],
        false,
    );
    DriverClass {
        name: "SessionInputState",
        driver: "driver",
        runtime: "requireAgentRuntime",
        operation: "sessionInput",
        constructor: Signature::new(
            vec![Parameter::required("host", named("SessionInputHost"))],
            named("void"),
        ),
        packet: &[Packet::Argument("host"), Packet::Argument("hooks")],
        fields: vec![member(
            "driver",
            Type::Apply(
                "Pick",
                vec![
                    named("SessionInputState"),
                    Type::KeyOf(Box::new(named("SessionInputState"))),
                ],
            ),
            false,
            MemberFormat::PrivateReadonly,
            &[],
        )],
        expose: &[],
        methods: vec![
            DriverMethod {
                name: "inject",
                signature: Signature::new(vec![Parameter::required("input", named("AgentInput"))], named("number")),
                asynchronous: false,
            },
            DriverMethod {
                name: "observeRoundBoundary",
                signature: Signature::new(
                    vec![Parameter::required("event", named("AgentRunEvent"))],
                    named("void"),
                ),
                asynchronous: false,
            },
            DriverMethod {
                name: "drainInjections",
                signature: Signature::new(vec![], named("void")),
                asynchronous: false,
            },
            DriverMethod {
                name: "hasUnansweredInput",
                signature: Signature::new(vec![], named("boolean")),
                asynchronous: false,
            },
            DriverMethod {
                name: "lastOutcome",
                signature: Signature::new(vec![], Type::Union(vec![named("AgentRunOutcome"), named("undefined")])),
                asynchronous: false,
            },
            DriverMethod {
                name: "snapshotHistory",
                signature: Signature::new(
                    vec![],
                    Type::Apply(
                        "ReturnType",
                        vec![Type::Indexed(Box::new(named("History")), Box::new(literal("snapshot")))],
                    ),
                ),
                asynchronous: false,
            },
            DriverMethod {
                name: "reset",
                signature: Signature::new(vec![], named("void")),
                asynchronous: false,
            },
            DriverMethod {
                name: "releaseRound",
                signature: Signature::new(vec![], named("void")),
                asynchronous: false,
            },
            DriverMethod {
                name: "bindBoundaries",
                signature: Signature::new(vec![], named("void")),
                asynchronous: false,
            },
        ],
    }
    .emit(module);
}

impl Schema<200> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "SessionInputHost",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "history",
                    Type::Callback(vec![], Box::new(named("History"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "historyLimits",
                    Type::Callback(
                        vec![],
                        Box::new(Type::Indexed(
                            Box::new(named("AgentSessionOptions")),
                            Box::new(literal("historyLimits")),
                        )),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "isRunning",
                    Type::Callback(vec![], Box::new(named("boolean"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
