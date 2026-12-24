//! Embedding conformance case helpers of the testkit: every operation forwards to the Rust
//! `embeddingCase` glue with the host values it reads.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, forward, surfaces};
use super::codex_surface::verbatim;

/// `runEmbeddingCase(name, ...params)`.
fn case(name: &'static str, params: Params, result: &'static str) -> Surface {
    Surface::new(name, params, result, name)
        .bridge("", "runEmbeddingCase")
        .operation(name)
        .layout(&[Slot::Params], None)
        .flat()
}

const TYPES: &str = "type Candidate = EmbeddingConformanceCase
type Limits = { readonly maxItems: number; readonly maxTokens: number; readonly maxBytes: number }

export interface BatchingEvidence {
  readonly limits: Limits
  readonly concurrency: number
  readonly inputs: readonly string[]
  readonly snapshot: EmbeddingConformanceControlSnapshot
  readonly corpusBytes: number
}";

pub(super) fn case_support(module: &mut Module) {
    link(
        module,
        false,
        &[Value("createAgentRuntime"), Type("AgentRuntime")],
        "@alvin0/ai-agent-sdk-core",
    );
    let embedding = [
        Type("EmbeddingModelOptions"),
        Type("EmbeddingPurpose"),
        Type("EmbeddingSpaceId"),
    ];
    link(module, false, &embedding, "@alvin0/ai-agent-sdk-core/embedding");
    link(
        module,
        false,
        &[Value("requireRuntime")],
        "../../internal/rust-runtime.ts",
    );
    link(module, false, &[Value("PROVIDER_CONFORMANCE_DEFAULTS")], "../config.ts");
    let report = [
        Value("callFixture"),
        Value("ConformanceAssertionError"),
        Value("ConformanceTimeoutError"),
        Value("within"),
        Type("ResolvedConformanceTimeouts"),
    ];
    link(module, false, &report, "../report.ts");
    link(
        module,
        false,
        &[Value("MAPPING_CODES"), Value("VECTOR_CODES"), Type("CheckContext")],
        "./check-context.ts",
    );
    link(
        module,
        false,
        &[
            Value("EMBEDDING_CONFORMANCE_DEFAULTS"),
            Value("embeddingConformanceInputs"),
        ],
        "./config.ts",
    );
    let types = [
        Type("EmbeddingConformanceCase"),
        Type("EmbeddingConformanceControlSnapshot"),
        Type("EmbeddingConformanceFixture"),
        Type("EmbeddingConformanceScenario"),
    ];
    link(module, false, &types, "./types.ts");
    module.line("const hooks = {");
    module.line("  createAgentRuntime, callFixture, ConformanceAssertionError, ConformanceTimeoutError, within,");
    module.line("  mappingCodes: MAPPING_CODES, vectorCodes: VECTOR_CODES,");
    module.line("  embeddingConformanceInputs, config: EMBEDDING_CONFORMANCE_DEFAULTS,");
    module.line("  failureSentinel: PROVIDER_CONFORMANCE_DEFAULTS.failureSentinel,");
    module.line("}");
    verbatim(module, TYPES);
    let run = Surface::new(
        "runEmbeddingCase",
        &[("operation", "string"), ("...args", "unknown[]")],
        "T",
        "",
    )
    .bridge("requireRuntime", "glue")
    .operation("embeddingCase")
    .layout(
        &[Slot::Raw("operation"), Slot::Raw("args")],
        Some("{ ...hooks, policy: requireRuntime().policy }"),
    )
    .generic();
    let timeouts = ("timeouts", "ResolvedConformanceTimeouts");
    let task = ("task", "(runtime: AgentRuntime) => Promise<void>");
    let scenario = &[
        ("fixture", "EmbeddingConformanceFixture"),
        ("scenario", "EmbeddingConformanceScenario"),
        ("inputs", "readonly string[]"),
        ("purpose?", "EmbeddingPurpose"),
    ];
    surfaces(module, vec![run]);
    let check = &[("name", "string"), ("context", "CheckContext")];
    forward(
        module,
        ("runEmbeddingCheck", "runEmbeddingCase"),
        (check, "Promise<void>"),
        [None, None],
    );
    surfaces(
        module,
        vec![
            case("createCase", scenario, "Candidate"),
            case(
                "embeddingOptions",
                &[
                    ("candidate", "Candidate"),
                    ("overrides?", "Partial<EmbeddingModelOptions>"),
                ],
                "EmbeddingModelOptions",
            ),
            case(
                "withRuntime",
                &[("candidate", "Candidate"), timeouts, task],
                "Promise<void>",
            ),
            case(
                "declaredLimits",
                &[("candidate", "Candidate"), ("count", "number")],
                "Limits",
            ),
            case("declaredConcurrency", &[("candidate", "Candidate")], "number"),
            case("requiredSpace", &[("candidate", "Candidate")], "EmbeddingSpaceId"),
        ],
    );
}
