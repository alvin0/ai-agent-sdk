use super::super::{Module, Type, applied, field, named};
use crate::render::{Declaration, Item};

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
                field(
                    "lastRepeat",
                    Type::Union(vec![repeat, named("undefined")]),
                    false,
                    false,
                    &[],
                ),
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
    ts_link!(module, type_only [[ToolDefinition], [ToolExecutionResult]] from "../../tool/definition.ts");
    ts_link!(module, type_only [[ResolvedTurnBounds]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    module.item::<ToolProgress>();
}
