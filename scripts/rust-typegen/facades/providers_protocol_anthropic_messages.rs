use super::super::{Module, applied, field, named};
use super::call_shape::export_number;
use crate::render::{Declaration, Item};
use crate::render::{Type as Ty, literal};

pub(super) fn serialize_types(module: &mut Module) {
    declaration!(
        module,
        Interface {
            exported: true,
            name: "AnthropicReasoningState",
            docs: &[
                "Adapter-private state kept on a {@link ReasoningBlock} so a thinking block can",
                "be echoed back exactly.",
                "",
                "The signature is the load-bearing part: this API verifies it to confirm the",
                "block is genuinely the model's own reasoning, and a thinking block sent back",
                "without it is rejected."
            ],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "kind",
                    Ty::Union(vec![literal("thinking"), literal("redacted_thinking")]),
                    false,
                    false,
                    &["`thinking` for an ordinary block, `redacted_thinking` for an opaque one."]
                ),
                field(
                    "signature",
                    named("string"),
                    false,
                    true,
                    &["Cryptographic signature over the thinking content."]
                ),
                field(
                    "data",
                    named("string"),
                    false,
                    true,
                    &["Opaque payload of a redacted block."]
                )
            ]
        }
    );
    declaration!(
        module,
        Alias {
            exported: true,
            name: "ThinkingBudgets",
            docs: &[
                "How a reasoning effort becomes a thinking token budget, for `reasoningFormat: 'thinking-budget'`."
            ],
            generic: vec![],
            ty: applied(
                "Readonly",
                vec![applied("Record", vec![named("string"), named("number")])]
            )
        }
    );
    declaration!(
        module,
        Alias {
            exported: true,
            name: "AnthropicReasoningFormat",
            docs: &["Which field carries reasoning effort on the wire."],
            generic: vec![],
            ty: Ty::Union(vec![literal("output-config"), literal("thinking-budget")])
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "AnthropicSerializeOptions",
            docs: &["Options controlling how the request is built."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "reasoningFormat",
                    named("AnthropicReasoningFormat"),
                    false,
                    true,
                    &[
                        "`'output-config'` (default, current models): effort is pass-through —",
                        "sent verbatim as `output_config.effort`, exactly what the caller gave.",
                        "`'thinking-budget'` (older models, or a gateway that only understands a",
                        "token budget): effort is looked up in `budgets` and converted to",
                        "`thinking.budget_tokens` instead — the SDK does the conversion because the",
                        "endpoint has no `effort` field to receive the raw string at all."
                    ]
                ),
                field(
                    "budgets",
                    named("ThinkingBudgets"),
                    false,
                    false,
                    &["Effort id to thinking-token budget; only consulted under `'thinking-budget'`."]
                ),
                field(
                    "thinking",
                    Ty::Union(vec![literal("adaptive"), literal("disabled")]),
                    false,
                    true,
                    &[
                        "Extended-thinking mode, sent only when set — omission means \"say nothing\",",
                        "which is this API's own way of leaving the model's default behavior alone.",
                        "Ignored under `'thinking-budget'`, which derives `thinking` from the effort instead."
                    ]
                ),
                field(
                    "promptCaching",
                    named("boolean"),
                    false,
                    true,
                    &[
                        "Mark the stable prefix of one request as a cache breakpoint: the system",
                        "prompt, the last tool definition (if any), and every message but the",
                        "newest — up to 3 of this API's 4-breakpoint ceiling, leaving one spare.",
                        "A conversation resending its whole history on every turn (this API is",
                        "stateless) pays full price for that history without this; with it, a",
                        "later turn reads the unchanged prefix at a steep discount instead of",
                        "paying to reprocess it.",
                        "",
                        "Off by default: not every account or Anthropic-COMPATIBLE gateway",
                        "behind this same adapter understands `cache_control`, and a route that",
                        "doesn't should not silently be asked to. See `dialectOf()` in",
                        "`provider-anthropic/src/adapter.ts` for the live-discovered fallback",
                        "that turns this off automatically, permanently, the first time a",
                        "gateway rejects it."
                    ]
                ),
                field(
                    "promptCachingTtl",
                    Ty::Union(vec![literal("5m"), literal("1h")]),
                    false,
                    true,
                    &["Cache breakpoint lifetime. Defaults to this API's own default (5 minutes)."]
                )
            ]
        }
    );
    export_number(
        module,
        "DEFAULT_MAX_TOKENS",
        super::protocols::constants::ANTHROPIC_MAX_TOKENS,
    );
}
