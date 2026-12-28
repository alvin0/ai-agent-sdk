use super::super::{Module, Parameter, Type, applied, field, named};
use super::capability_tables::TableForm;
use super::entry_loop_7::{forward, hooks};
use super::shapes::Slot;
use crate::render::{Declaration, Item, literal};

fn readonly_array(name: &'static str) -> Type {
    Type::Array(Box::new(named(name)), true)
}

struct ToolProgress;
impl Declaration for ToolProgress {
    fn declaration() -> Item {
        let repeat = Type::Object(vec![
            field("key", named("string"), false, false, &[]),
            field("count", named("number"), false, false, &[]),
            field("callId", named("string"), false, false, &[]),
            field("succeeded", named("boolean"), false, false, &[]),
        ]);
        let success = applied(
            "Extract",
            vec![
                named("ToolExecutionResult"),
                Type::Object(vec![field("isError", Type::Literal("false".into()), true, false, &[])]),
            ],
        );
        let row = Type::Object(vec![
            field("callId", named("string"), true, false, &[]),
            field("rawArguments", named("string"), true, false, &[]),
            field(
                "definition",
                Type::Union(vec![named("ToolDefinition"), named("undefined")]),
                true,
                false,
                &[],
            ),
            field("result", success, true, false, &[]),
        ]);
        Item::Alias {
            exported: true,
            name: "ToolProgress",
            docs: &[],
            generic: vec![],
            ty: Type::Object(vec![
                field("options", named("RunTurnOptions"), false, false, &[]),
                field("bounds", named("ResolvedTurnBounds"), false, false, &[]),
                field("consecutiveErrors", named("number"), false, false, &[]),
                field("repeatedLimit", named("boolean"), false, false, &[]),
                field("lastRepeat", Type::Union(vec![repeat, named("undefined")]), false, false, &[]),
                field(
                    "successfulCalls",
                    applied("Map", vec![named("string"), row]),
                    false,
                    false,
                    &[],
                ),
            ]),
        }
    }
}

pub(super) fn loop_turn_tool_progress(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[createUserMessage]] from "../../../message/index.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../../internal/rust-host/agent-policy.ts");
    ts_link!(module, type_only [[ToolDefinition], [ToolExecutionResult]] from "../../tool/definition.ts");
    ts_link!(module, type_only [[ResolvedTurnBounds]] from "../types.ts");
    ts_link!(module, type_only [[RoundResult], [RunTurnOptions]] from "./types.ts");
    module.item::<ToolProgress>();
    hooks(module, TableForm::Record, &["createUserMessage", "agentPolicy"]);
    let calls = Type::Indexed(Box::new(named("RoundResult")), Box::new(literal("calls")));
    forward(
        module,
        ("recordToolResults", &[]),
        (
            vec![
                Parameter::required("ctx", named("ToolProgress")),
                Parameter::required("calls", calls),
                Parameter::required("results", readonly_array("ToolExecutionResult")),
                Parameter::required("keys", readonly_array("string")),
            ],
            named("void"),
        ),
        &[
            Slot::Label("turnSupport"),
            Slot::Packet(&[
                Slot::Label("toolProgress"),
                Slot::Value("ctx"),
                Slot::Value("calls"),
                Slot::Value("results"),
                Slot::Value("keys"),
            ]),
            Slot::Value("hooks"),
        ],
    );
}
