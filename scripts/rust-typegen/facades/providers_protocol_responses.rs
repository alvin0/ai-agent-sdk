use super::super::{Module, field, named};
use crate::render::Type as Ty;
use crate::render::{Declaration, Item};

pub(super) fn serialize_types(module: &mut Module) {
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ResponsesReasoningState",
            docs: &[
                "Adapter-private state kept on a {@link ReasoningBlock} so a reasoning item can",
                "be echoed back byte-identically on the next request of a tool-use loop."
            ],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("id", named("string"), false, true, &["Server-assigned item id."]),
                field(
                    "encryptedContent",
                    named("string"),
                    false,
                    true,
                    &["Opaque encrypted chain of thought."]
                ),
                field(
                    "summary",
                    Ty::Array(Box::new(named("string")), true),
                    false,
                    true,
                    &["Summary paragraphs, in order."]
                ),
                field(
                    "content",
                    Ty::Array(Box::new(named("string")), true),
                    false,
                    true,
                    &[
                        "Raw reasoning paragraphs (`reasoning_text` parts), in order. Open-weight",
                        "servers (vLLM, gpt-oss, gateways in front of DeepSeek/Qwen) return the",
                        "thoughts themselves instead of an encrypted blob, and expect them back the",
                        "same way."
                    ]
                )
            ]
        }
    );
}
