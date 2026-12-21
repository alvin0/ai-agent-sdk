use super::super::{DefaultValue, Module, Parameter, Type, applied, field, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::entry_loop_7::{emitter, forward, promise};
use super::shapes::Slot;
use crate::render::{Declaration, Item, inferred_literal, literal};

fn blocks() -> Parameter {
    Parameter::required("blocks", Type::Array(Box::new(named("ContentBlock")), true))
}

fn history() -> Parameter {
    Parameter::required("history", named("History"))
}

fn options() -> Parameter {
    Parameter::required("options", named("RunTurnOptions"))
}

struct AssistantEntry;
impl Declaration for AssistantEntry {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "AssistantEntry",
            docs: &[],
            generic: vec![],
            ty: applied(
                "Extract",
                vec![
                    named("HistoryEvent"),
                    Type::Object(vec![field("kind", literal("assistant"), false, false, &[])]),
                ],
            ),
        }
    }
}

/// `agentGlue('turnContent', [...], host)` forwards; the operation table lives in Rust.
pub(super) fn loop_turn_content(module: &mut Module) {
    ts_link!(module, type_only [[ModelFailure]] from "../../../errors/index.ts");
    ts_link!(module, mixed [[createMessage], [type ContentBlock], [type Message]] from "../../../message/index.ts");
    ts_link!(module, type_only [[ToolCallId]] from "../../../primitives/index.ts");
    ts_link!(module, mixed [[canonicalHistoryEntries], [type History]] from "../../history/history.ts");
    ts_link!(module, mixed [[assistantIdSnapshot]] from "../../history/assistant-tool-ids.ts");
    ts_link!(module, type_only [[HistoryEvent], [SurfaceOp]] from "../../history/types.ts");
    ts_link!(module, mixed [[createSpanId], [type TraceRef]] from "../../trace/trace.ts");
    ts_link!(module, type_only [[AgentEvent], [AgentMaintenanceEvent], [AssistantContentTiming]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions], [RoundResult]] from "./types.ts");
    ts_link!(module, mixed [[now]] from "./common.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    let host = ["canonicalHistoryEntries", "assistantIdSnapshot", "createSpanId", "createMessage", "now"];
    emit_table(module, "host", false, TableForm::Record, host.map(Capability::Binding).into());
    module.item::<AssistantEntry>();
    emit_content(module);
    emit_records(module);
}

fn emit_content(module: &mut Module) {
    forward(
        module,
        ("maintenanceEmitter", &[]),
        (
            vec![
                Parameter::required("emit", emitter("AgentEvent")),
                Parameter::required("root", named("TraceRef")),
            ],
            emitter("AgentMaintenanceEvent"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("maintenance"), Slot::Value("emit"), Slot::Value("root")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("emitAssistantContent", &[]),
        (
            vec![
                Parameter::required("round", named("RoundResult")),
                Parameter::required("emit", emitter("AgentEvent")),
            ],
            promise(named("void")),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("emit"), Slot::Value("round"), Slot::Value("emit")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("classifyTextPhases", &[]),
        (
            vec![
                blocks(),
                Parameter::defaulted("processRound", named("boolean"), DefaultValue::Boolean(false)),
                Parameter::optional("hasCalls", named("boolean")),
            ],
            Type::Array(Box::new(named("ContentBlock")), false),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[
                Slot::Label("classify"),
                Slot::Value("blocks"),
                Slot::Value("processRound"),
                Slot::Value("hasCalls"),
            ]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("invalidHostToolCall", &[]),
        (
            vec![blocks(), Parameter::required("_history", named("History"))],
            Type::Union(vec![named("ModelFailure"), named("undefined")]),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("invalid"), Slot::Value("blocks")]),
            Slot::Value("host"),
        ],
    );
    let deduplicated = Type::Object(vec![
        field("blocks", Type::Array(Box::new(named("ContentBlock")), true), false, false, &[]),
        field("dropped", Type::Array(Box::new(named("string")), false), false, false, &[]),
    ]);
    forward(
        module,
        ("dropDuplicateToolCalls", &[]),
        (vec![blocks(), history()], deduplicated),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("deduplicate"), Slot::Value("blocks"), Slot::Value("history")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("contentTiming", &[]),
        (
            vec![
                Parameter::required("hasToolCalls", named("boolean")),
                Parameter::required("followsToolResults", named("boolean")),
            ],
            named("AssistantContentTiming"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[
                Slot::Label("timing"),
                Slot::Value("hasToolCalls"),
                Slot::Value("followsToolResults"),
            ]),
            Slot::Value("host"),
        ],
    );
}

fn emit_records(module: &mut Module) {
    forward(
        module,
        ("recentToolResultIds", &[]),
        (vec![history()], Type::Array(Box::new(named("ToolCallId")), true)),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("recent"), Slot::Value("history")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("systemText", &[]),
        (
            vec![options(), Parameter::required("forced", named("boolean"))],
            named("string"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("system"), Slot::Value("options"), Slot::Value("forced")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("createAssistant", &[]),
        (
            vec![
                options(),
                Parameter::required("content", Type::Array(Box::new(named("ContentBlock")), true)),
                Parameter::required("replayState", named("unknown")),
            ],
            named("Message"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[
                Slot::Label("create"),
                Slot::Value("options"),
                Slot::Value("content"),
                Slot::Value("replayState"),
            ]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("hasImageOutput", &[]),
        (vec![blocks()], named("boolean")),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("image"), Slot::Value("blocks")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("recordAssistant", &[]),
        (
            vec![
                history(),
                Parameter::required("entry", named("AssistantEntry")),
                Parameter::optional("surfaceOp", named("SurfaceOp")),
            ],
            named("void"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[
                Slot::Label("record"),
                Slot::Value("history"),
                Slot::Value("entry"),
                Slot::Value("surfaceOp"),
            ]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("answeredWithImage", &[]),
        (
            vec![Parameter::required(
                "history",
                applied("Pick", vec![named("History"), literal("entries")]),
            )],
            named("boolean"),
        ),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("answered"), Slot::Value("history")]),
            Slot::Value("host"),
        ],
    );
    forward(
        module,
        ("textOf", &[]),
        (vec![blocks()], named("string")),
        &[
            Slot::Label("turnContent"),
            Slot::Packet(&[Slot::Label("text"), Slot::Value("blocks")]),
            Slot::Value("host"),
        ],
    );
}

fn recovery_message() -> Type {
    let source = Type::Object(vec![
        field("kind", inferred_literal("app"), false, false, &[]),
        field("producer", named("string"), false, false, &[]),
    ]);
    let block = Type::Object(vec![
        field("type", inferred_literal("text"), false, false, &[]),
        field("text", named("string"), false, false, &[]),
        field("phase", inferred_literal("final-answer"), false, false, &[]),
    ]);
    Type::Intersection(vec![
        Type::Object(vec![
            field("role", inferred_literal("assistant"), false, false, &[]),
            field("source", source, false, false, &[]),
            field("content", Type::Array(Box::new(block), false), false, false, &[]),
        ]),
        applied("Pick", vec![named("Message"), inferred_literal("id")]),
    ])
}

pub(super) fn loop_turn_terminal_answer(module: &mut Module) {
    ts_link!(module, mixed [[createMessage], [type Message]] from "../../../message/index.ts");
    ts_link!(module, mixed [[canonicalHistoryEntries], [type History]] from "../../history/history.ts");
    ts_link!(module, mixed [[indexedUnansweredInput], [usesRawHistorySnapshots]] from "../../history/journal-indexes.ts");
    ts_link!(module, type_only [[ToolCatalog]] from "../../tool/registry.ts");
    ts_link!(module, type_only [[TurnEndReason], [TurnHooks]] from "../types.ts");
    ts_link!(module, type_only [[TurnState]] from "./state.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[agentTask]] from "../../../internal/rust-host/agent-task.ts");
    ts_link!(module, mixed [[answeredWithImage], [emitAssistantContent], [textOf]] from "./content.ts");
    ts_link!(module, mixed [[deliverQueuedInput], [hasQueuedInput]] from "./model-request-boundary.ts");
    let mut values = [
        "createMessage",
        "canonicalHistoryEntries",
        "indexedUnansweredInput",
        "usesRawHistorySnapshots",
        "agentTask",
        "answeredWithImage",
        "emitAssistantContent",
        "textOf",
        "deliverQueuedInput",
        "hasQueuedInput",
    ]
    .map(Capability::Binding)
    .into_iter()
    .collect::<Vec<_>>();
    values.push(Capability::Property("historyFindLast", "Array.prototype", "findLast"));
    emit_table(module, "hooks", false, TableForm::Record, values);
    let format = applied(
        "NonNullable",
        vec![Type::Indexed(Box::new(named("TurnHooks")), Box::new(literal("onTerminalRecovery")))],
    );
    let input = Type::Object(vec![
        field("history", named("History"), true, false, &[]),
        field("reason", named("TurnEndReason"), true, false, &[]),
        field("text", named("string"), true, true, &[]),
        field("tools", named("ToolCatalog"), true, true, &[]),
        field("format", format, true, true, &[]),
    ]);
    forward(
        module,
        (
            "createTerminalRecoveryMessage",
            &[
                "Provider-free last resort for an accepted user-facing run. The caller owns",
                "appending/persisting this message; creating it does not mark work complete.",
            ],
        ),
        (vec![Parameter::required("input", input)], recovery_message()),
        &[
            Slot::Label("terminalAnswer"),
            Slot::Packet(&[Slot::Label("message"), Slot::Value("input")]),
            Slot::Value("hooks"),
        ],
    );
    forward(
        module,
        ("hasUnansweredUserInput", &["Input accepted after the last model answer still belongs to this run."]),
        (vec![history()], named("boolean")),
        &[
            Slot::Label("terminalAnswer"),
            Slot::Packet(&[Slot::Label("unanswered"), Slot::Value("history")]),
            Slot::Value("hooks"),
        ],
    );
    forward(
        module,
        ("ensureTerminalAnswer", &[]),
        (
            vec![Parameter::required("state", named("TurnState"))],
            promise(named("void")),
        ),
        &[
            Slot::Label("terminalAnswer"),
            Slot::Packet(&[Slot::Label("ensure"), Slot::Value("state")]),
            Slot::Value("hooks"),
        ],
    );
}
