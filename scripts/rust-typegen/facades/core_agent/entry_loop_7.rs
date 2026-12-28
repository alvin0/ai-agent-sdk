use super::super::{Docs, Module, Parameter, Signature, Type, applied, field, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, literal};

/// One exported `agentGlue` forward.
pub(super) fn forward(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    (params, result): (Vec<Parameter>, Type),
    arguments: &'static [Slot],
) {
    emit_forward(
        module,
        Forward {
            name,
            docs,
            signature: Signature {
                params,
                generic: vec![],
                result,
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments,
            result: ResultMode::Return,
        },
    );
}

pub(super) fn hooks(module: &mut Module, form: TableForm, bindings: &[&'static str]) {
    let values = bindings.iter().map(|name| Capability::Binding(name)).collect();
    emit_table(module, "hooks", false, form, values);
}

pub(super) fn promise(ty: Type) -> Type {
    applied("Promise", vec![ty])
}

/// `(event: AgentEvent) => Promise<void>`.
pub(super) fn emitter(event: &'static str) -> Type {
    Type::Callback(
        vec![Argument {
            rest: false,
            name: "event",
            optional: false,
            ty: named(event),
        }],
        Box::new(promise(named("void"))),
    )
}

pub(super) fn reason() -> Type {
    Type::Indexed(Box::new(named("TurnOutcome")), Box::new(literal("reason")))
}

fn options() -> Parameter {
    Parameter::required("options", named("RunTurnOptions"))
}

pub(super) fn loop_turn_context(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[createUserMessage]] from "../../../message/index.ts");
    ts_link!(module, mixed [[ContextSectionRuntime]] from "../../context/section.ts");
    ts_link!(module, mixed [[runHook]] from "./hooks.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    // A factory: `runHook` and the section runtime may still be initializing in an import cycle.
    hooks(module, TableForm::Factory, &["createUserMessage", "ContextSectionRuntime", "runHook"]);
    let appender = Type::Callback(
        vec![Argument {
            rest: false,
            name: "text",
            optional: false,
            ty: named("string"),
        }],
        Box::new(named("void")),
    );
    forward(
        module,
        ("createBudgetNoticeAppender", &[]),
        (vec![options()], appender),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[Slot::Label("noticeAppender"), Slot::Value("options")]),
            Slot::Capture("hooks", &[]),
        ],
    );
    let sections = Type::Union(vec![named("ContextSectionRuntime"), named("undefined")]);
    forward(
        module,
        ("createTurnContextSections", &[]),
        (
            vec![options(), Parameter::required("signal", named("AbortSignal"))],
            sections,
        ),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[Slot::Label("contextSections"), Slot::Value("options"), Slot::Value("signal")]),
            Slot::Capture("hooks", &[]),
        ],
    );
}

struct FinalizedAnswer;
impl Declaration for FinalizedAnswer {
    fn declaration() -> Item {
        let origin = applied(
            "Extract",
            vec![
                reason(),
                Type::Union(vec![
                    Type::Object(vec![field("kind", literal("budget-exhausted"), false, false, &[])]),
                    Type::Object(vec![field("kind", literal("completed"), false, false, &[])]),
                ]),
            ],
        );
        let optional = |name| Type::Union(vec![named(name), named("undefined")]);
        Item::Alias {
            exported: false,
            name: "FinalizedAnswer",
            docs: &[],
            generic: vec![],
            ty: Type::Object(vec![
                field("finalizePromptSeq", optional("number"), false, false, &[]),
                field("options", named("RunTurnOptions"), false, false, &[]),
                field("emit", emitter("AgentEvent"), false, false, &[]),
                field("root", named("TraceRef"), false, false, &[]),
                field("reason", reason(), false, false, &[]),
                field("text", named("string"), false, false, &[]),
                field("forcedText", named("string"), false, false, &[]),
                field("forcedMessage", optional("Message"), false, false, &[]),
                field("finalizeOrigin", origin, false, false, &[]),
            ]),
        }
    }
}

pub(super) fn loop_turn_finalized_answer(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[createMessage], [type Message]] from "../../../message/index.ts");
    ts_link!(module, type_only [[TraceRef]] from "../../trace/trace.ts");
    ts_link!(module, type_only [[AgentEvent], [TurnOutcome]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    module.item::<FinalizedAnswer>();
    hooks(module, TableForm::Record, &["createMessage"]);
    let result = Type::Object(vec![
        field("text", named("string"), false, false, &[]),
        field("reason", reason(), false, false, &[]),
    ]);
    forward(
        module,
        ("preserveFinalizedAnswer", &[]),
        (
            vec![Parameter::required("ctx", named("FinalizedAnswer"))],
            promise(result),
        ),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[Slot::Label("preserve"), Slot::Value("ctx")]),
            Slot::Value("hooks"),
        ],
    );
}
