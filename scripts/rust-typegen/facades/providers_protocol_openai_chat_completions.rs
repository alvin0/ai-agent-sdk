use super::super::{Module, field, named};
use crate::render::{Declaration, Item};
use crate::render::{Type as Ty, literal};

pub(super) fn reasoning(module: &mut Module) {
    declaration!(
        module,
        Alias {
            exported: true,
            name: "ChatCompletionsReasoningField",
            docs: &["Wire field a streamed reasoning block arrived on."],
            generic: vec![],
            ty: Ty::Union(vec![
                literal("reasoning_content"),
                literal("reasoning"),
                literal("think-tag")
            ])
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ChatCompletionsReasoningState",
            docs: &[
                "Adapter-private state kept on a reasoning block read by this protocol, so a",
                "later request knows which field (if any) the endpoint understands."
            ],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("protocol", literal("openai-chat-completions"), true, false, &[]),
                field("field", named("ChatCompletionsReasoningField"), true, false, &[]),
                field(
                    "model",
                    named("string"),
                    true,
                    true,
                    &["Wire model id that produced the block."]
                )
            ]
        }
    );
}
