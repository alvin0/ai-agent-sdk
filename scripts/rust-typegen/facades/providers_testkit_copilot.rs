//! Copilot conformance data modules of the testkit. The frames, model id and run declarations
//! are Rust constants; these modules only state them as frozen JavaScript data.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::codex_surface::{comment, verbatim};

#[path = "../../../rust/core/src/testkit/copilot_conformance.rs"]
mod data;

fn text(value: &str) -> String {
    assert!(!value.contains(['\'', '\\']), "conformance text must not need escaping");
    format!("'{value}'")
}

/// `Object.freeze([ ...prelude, terminal ])` as literal rows.
fn frames(module: &mut Module, key: &str, prelude: &[&str], terminal: Option<&str>) {
    module.line(&format!("  {key}: Object.freeze(["));
    for row in prelude.iter().copied().chain(terminal) {
        module.line(&format!("    {},", text(row)));
    }
    module.line("  ]),");
}

fn frame_set(module: &mut Module, name: &str, prelude: &[&str], terminals: &[Option<&str>; 3]) {
    module.line(&format!(
        "export const {name}: CopilotConformanceFrames = Object.freeze({{"
    ));
    for (key, terminal) in ["completeFrames", "missingUsageFrames", "malformedUsageFrames"]
        .iter()
        .zip(terminals)
    {
        frames(module, key, prelude, *terminal);
    }
    module.line("})");
}

const FRAMES_TYPE: &str = "/** The three stream variants the generic conformance runner drives. */
export interface CopilotConformanceFrames {
  /** A complete stream whose usage is authoritative and internally consistent. */
  readonly completeFrames: readonly string[]
  /** The same stream with no usage payload at all. */
  readonly missingUsageFrames: readonly string[]
  /** The same stream with a total that contradicts its own parts. */
  readonly malformedUsageFrames: readonly string[]
}";

pub(super) fn frames_module(module: &mut Module) {
    comment(
        module,
        &[
            "SSE frames for the two wire protocols one Copilot route serves.",
            "",
            "Copilot is the only provider in this repository whose single route dispatches",
            "to TWO endpoints — `/responses` and `/chat/completions` — so the conformance",
            "data has to exist twice: the request bodies differ (`input` versus `messages`)",
            "and so do the stream shapes. Everything else about a conformance run is shared,",
            "which is why only the frames and the endpoint override live here and no",
            "assertion does.",
            "",
            "Each protocol declares the same three variants the generic runner asks for:",
            "a complete stream with authoritative usage, one with the usage payload absent,",
            "and one whose usage contradicts itself. Totals match across both protocols",
            "(3 input + 2 output = 5) so the two runs can share `expectedTotalTokens`.",
            "",
            "@module ai-agent-sdk/testkit/provider/copilot/frames",
        ],
        0,
    );
    verbatim(module, FRAMES_TYPE);
    comment(
        module,
        &["Text body every complete stream produces, on both protocols."],
        0,
    );
    module.line(&format!(
        "export const COPILOT_CONFORMANCE_TEXT = {}",
        text(data::COPILOT_CONFORMANCE_TEXT)
    ));
    comment(
        module,
        &[
            "`/responses` frames.",
            "",
            "Usage rides on the terminal `response.completed` event, which is where this",
            "endpoint reports it.",
        ],
        0,
    );
    frame_set(
        module,
        "COPILOT_RESPONSES_FRAMES",
        &data::RESPONSES_PRELUDE,
        &data::RESPONSES_TERMINALS,
    );
    comment(
        module,
        &[
            "`/chat/completions` frames.",
            "",
            "Usage arrives AFTER the terminal finish, on a chunk carrying no choices — the",
            "opposite placement from `/responses`, and the reason the two protocols need",
            "separate data rather than a shared template.",
        ],
        0,
    );
    frame_set(
        module,
        "COPILOT_CHAT_COMPLETIONS_FRAMES",
        &data::CHAT_PRELUDE,
        &data::CHAT_TERMINALS,
    );
}

const ENDPOINT_TYPE: &str = "/** The two endpoints one Copilot route dispatches to. */
export type CopilotConformanceEndpoint = 'responses' | 'chat-completions'";

const RUN_TYPE: &str = "/** One pass of the shared generation scenario set, pinned to one endpoint. */
export interface CopilotGenerationRun {
  /** The endpoint this pass exercises. */
  readonly endpoint: CopilotConformanceEndpoint
  /** Label for the surrounding test case. */
  readonly label: string
  /** Wire model id; identical across passes. */
  readonly model: string
  /** Frames for this endpoint's stream shape. */
  readonly frames: CopilotConformanceFrames
  /**
   * The router pin, ready to spread into `CopilotProviderOptions`.
   *
   * Stated for BOTH passes, including the one that matches the router's default.
   * A pass that relied on the default would still be green if the default moved,
   * while claiming to have tested the endpoint it named.
   */
  readonly endpointOverrides: Readonly<Record<string, CopilotConformanceEndpoint>>
}";

pub(super) fn generation_module(module: &mut Module) {
    comment(
        module,
        &[
            "The generation scenario module for Copilot: the SAME conformance run, declared",
            "twice, once per endpoint.",
            "",
            "The point of this module is what it does NOT contain. There is no assertion",
            "here, and no second copy of the conformance contract. The existing generation",
            "scenario set — inert construction, marker and route preflight, rollback, stream",
            "order, usage honesty, retries, cancellation, bounded-stream failure, redaction,",
            "cleanup containment, catalog states — runs unchanged; this module only supplies",
            "the two things that differ between the two passes: which endpoint the router is",
            "pinned to, and the frames that endpoint speaks.",
            "",
            "That is deliberate. Copilot's risk is not that one endpoint is broken, it is",
            "that the two endpoints DIVERGE — one serializes `input`, the other `messages`;",
            "one reports usage on the terminal event, the other on a trailing chunk with no",
            "choices. A shared assertion set is the only way to state \"both branches owe the",
            "same contract\" as something a run can fail.",
            "",
            "The endpoint is pinned with `endpointOverrides` rather than chosen by model id.",
            "A conformance run must not depend on the prefix allowlist or on a catalog",
            "disclosure, both of which are facts about a remote endpoint that will change;",
            "an override is the one source in the router's decision order that the test",
            "owns.",
            "",
            "@module ai-agent-sdk/testkit/provider/copilot/generation",
        ],
        0,
    );
    let frames: Vec<_> = data::COPILOT_ENDPOINTS
        .iter()
        .map(|(_, _, frames)| Value(*frames))
        .collect();
    let mut bindings = frames;
    bindings.push(Type("CopilotConformanceFrames"));
    link(module, false, &bindings, "./frames.ts");
    verbatim(module, ENDPOINT_TYPE);
    comment(
        module,
        &["Model id both passes use, so the only difference between them is the override."],
        0,
    );
    module.line(&format!(
        "export const COPILOT_CONFORMANCE_MODEL = {}",
        text(data::COPILOT_CONFORMANCE_MODEL)
    ));
    verbatim(module, RUN_TYPE);
    comment(
        module,
        &[
            "Both passes, in the order a suite should run them.",
            "",
            "`/responses` goes first because it is the branch an override has to create:",
            "`copilot-conformance` matches no responses prefix, so without the pin the",
            "router would answer `/chat/completions` and the first pass would silently be a",
            "duplicate of the second.",
        ],
        0,
    );
    module.line("export const COPILOT_GENERATION_RUNS: readonly CopilotGenerationRun[] = Object.freeze([");
    for (endpoint, path, frames) in data::COPILOT_ENDPOINTS {
        let model = text(data::COPILOT_CONFORMANCE_MODEL);
        module.line("  Object.freeze({");
        module.line(&format!("    endpoint: {},", text(endpoint)));
        module.line(&format!(
            "    label: {},",
            text(&format!("Copilot generation over {path}"))
        ));
        module.line(&format!("    model: {model},"));
        module.line(&format!("    frames: {frames},"));
        module.line(&format!(
            "    endpointOverrides: Object.freeze({{ [{model}]: {} as const }}),",
            text(endpoint)
        ));
        module.line("  }),");
    }
    module.line("])");
}

pub(super) fn index_module(module: &mut Module) {
    comment(
        module,
        &[
            "Copilot conformance data, as one registry entry.",
            "",
            "Everything here is DATA and helpers over data. Nothing in this directory",
            "imports `provider-copilot`, and nothing can: the testkit's only workspace",
            "dependency is `core`, and inverting that to reach a provider would make the",
            "package that validates providers depend on one of them. So the adapter is",
            "injected by the caller, and this module supplies the frames, the endpoint pins",
            "and the token-exchange responder that a Copilot run needs on top of the generic",
            "conformance contract.",
            "",
            "The harness itself is untouched: no new check id, no new report field, no",
            "`schemaVersion` bump. A Copilot pass produces exactly the report shape every",
            "other provider produces, which is the property that lets the two endpoint",
            "passes be compared against each other at all.",
            "",
            "@module ai-agent-sdk/testkit/provider/copilot",
        ],
        0,
    );
    link(
        module,
        false,
        &[Value("COPILOT_GENERATION_RUNS"), Type("CopilotGenerationRun")],
        "./generation.ts",
    );
    let exchange = [
        Value("COPILOT_CONFORMANCE_API_TOKEN"),
        Value("COPILOT_CONFORMANCE_GITHUB_TOKEN"),
        Value("COPILOT_TOKEN_EXCHANGE_PATH"),
        Value("withCopilotTokenExchange"),
    ];
    link(module, true, &exchange, "./exchange.ts");
    let frames = [
        Value("COPILOT_CHAT_COMPLETIONS_FRAMES"),
        Value("COPILOT_CONFORMANCE_TEXT"),
        Value("COPILOT_RESPONSES_FRAMES"),
        Type("CopilotConformanceFrames"),
    ];
    link(module, true, &frames, "./frames.ts");
    let generation = [
        Value("COPILOT_CONFORMANCE_MODEL"),
        Value("COPILOT_GENERATION_RUNS"),
        Type("CopilotConformanceEndpoint"),
        Type("CopilotGenerationRun"),
    ];
    link(module, true, &generation, "./generation.ts");
    verbatim(
        module,
        "/**
 * The Copilot scenario groups this package ships.
 *
 * One key today. It is a record rather than a bare array because the groups that
 * follow — embedding, and the Copilot-specific endpoint/header/credential/refresh
 * groups — are separate sets with separate data, and a caller should be able to
 * ask for one by name instead of filtering a flat list.
 */
export interface CopilotConformanceRegistry {
  /** The shared generation scenario set, once per endpoint. */
  readonly generation: readonly CopilotGenerationRun[]
}
",
    );
    comment(
        module,
        &["Copilot's entry in the testkit's provider conformance registry."],
        0,
    );
    module.line("export const COPILOT_CONFORMANCE_REGISTRY: CopilotConformanceRegistry = Object.freeze({ generation: COPILOT_GENERATION_RUNS })");
}

pub(super) fn exchange_config(module: &mut Module) {
    const CONSTANTS: [(&[&str], &str, &str); 3] = [
        (
            &["Path fragment identifying the exchange request, on any GitHub API base."],
            "COPILOT_TOKEN_EXCHANGE_PATH",
            data::COPILOT_TOKEN_EXCHANGE_PATH,
        ),
        (
            &["The long-lived GitHub token a conformance credential store holds."],
            "COPILOT_CONFORMANCE_GITHUB_TOKEN",
            data::COPILOT_CONFORMANCE_GITHUB_TOKEN,
        ),
        (
            &["The short-lived API token the exchange hands back, kept distinct from the tier above."],
            "COPILOT_CONFORMANCE_API_TOKEN",
            data::COPILOT_CONFORMANCE_API_TOKEN,
        ),
    ];
    for (docs, name, value) in CONSTANTS {
        comment(module, docs, 0);
        module.line(&format!("export const {name} = {}", text(value)));
    }
}
