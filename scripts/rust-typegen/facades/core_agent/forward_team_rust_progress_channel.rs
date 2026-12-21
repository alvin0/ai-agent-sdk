use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_const_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ProgressActivity], [ProgressChannel]] from "./team-progress-internal.ts");
    ts_link!(module, type_only [[TeamProgressEvent]] from "./team-progress.ts");
    ts_link!(module, mixed [[teamSurface]] from "./rust-surface.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct Listener;
    impl Declaration for Listener {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Listener",
                docs: &[],
                generic: vec![],
                ty: Type::Callback(
                    vec![Argument {
                        name: "activity",
                        optional: false,
                        rest: false,
                        ty: named("ProgressActivity"),
                    }],
                    Box::new(named("void")),
                ),
            }
        }
    }
    module.item::<Listener>();
    struct Observer;
    impl Declaration for Observer {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Observer",
                docs: &[],
                generic: vec![],
                ty: Type::Union(vec![
                    Type::Callback(
                        vec![Argument {
                            name: "event",
                            optional: false,
                            rest: false,
                            ty: named("TeamProgressEvent"),
                        }],
                        Box::new(named("void")),
                    ),
                    named("undefined"),
                ]),
            }
        }
    }
    module.item::<Observer>();
    struct ChannelBinding;
    impl Declaration for ChannelBinding {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "ChannelBinding",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "channel",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("ProgressChannel"),
                        docs: &[],
                    },
                    Member {
                        name: "watch",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "listener",
                                optional: false,
                                rest: false,
                                ty: named("Listener"),
                            }],
                            Box::new(Type::Callback(vec![], Box::new(named("void")))),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "activity",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("ProgressActivity"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "deliver",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "event",
                                    optional: false,
                                    rest: false,
                                    ty: named("TeamProgressEvent"),
                                },
                                Argument {
                                    name: "observers",
                                    optional: false,
                                    rest: false,
                                    ty: Type::Callback(
                                        vec![],
                                        Box::new(Type::Array(Box::new(named("Observer")), true)),
                                    ),
                                },
                            ],
                            Box::new(named("boolean")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ChannelBinding>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Record,
        vec![Capability::Binding("teamSurface")],
    );
    emit_const_forward(
        module,
        Forward {
            name: "registerChannel",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("team", named("object")),
                    Parameter::required("channel", named("ProgressChannel")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamProgressChannel"),
                Slot::Packet(&[Slot::Label("register"), Slot::Value("team"), Slot::Value("channel")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "getChannel",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("team", named("object"))],
                generic: vec![],
                result: named("ChannelBinding"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamProgressChannel"),
                Slot::Packet(&[Slot::Label("get"), Slot::Value("team")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "emitActivity",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("team", named("object")),
                    Parameter::required("event", named("ProgressActivity")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamProgressChannel"),
                Slot::Packet(&[Slot::Label("activity"), Slot::Value("team"), Slot::Value("event")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}
