use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[AgentRunEvent]] from "../mode/run-agent.ts");
    ts_link!(module, type_only [[AgentTeamEvent]] from "./types.ts");
    ts_link!(module, type_only [[LocalMemberRuntime]] from "./team-runtime-types.ts");
    ts_link!(module, mixed [[createRustHost], [runRustTask]] from "../../internal/rust-host/index.ts");
    ts_link!(module, mixed [[requireTeamRuntime]] from "./team-runtime.ts");
    ts_link!(module, mixed [[errorMessage]] from "./common.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[recordAnsweredWake], [recordWakeResponse], [answeredWake]] from "./team-support.ts");
    struct WakeHost;
    impl Declaration for WakeHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "WakeHost",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "emit",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentTeamEvent"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "observeAgentEvent",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "member",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "event",
                                    optional: false,
                                    rest: false,
                                    ty: named("AgentRunEvent"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<WakeHost>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Arrow,
        vec![
            Capability::Binding("createRustHost"),
            Capability::Binding("runRustTask"),
            Capability::Binding("requireTeamRuntime"),
            Capability::Binding("errorMessage"),
            Capability::Binding("recordAnsweredWake"),
            Capability::Binding("recordWakeResponse"),
            Capability::Binding("answeredWake"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "runWakeLoop",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("member", named("LocalMemberRuntime")),
                    Parameter::required("signal", named("AbortSignal")),
                    Parameter::required("host", named("WakeHost")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("void")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamWake"),
                Slot::Packet(&[Slot::Value("member"), Slot::Value("signal"), Slot::Value("host")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
