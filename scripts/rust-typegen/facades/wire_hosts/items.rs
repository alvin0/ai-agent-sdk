//! The iterator and estimator are supplied by the application. The index
//! getter is observable, so capture only the indexes the pass can report.
use super::Module;
enum Fact {
    TextLength,
    Estimate,
}
struct Scan {
    name: &'static str,
    fact: Fact,
    binding: &'static str,
}
const PASSES: &[Scan] = &[
    Scan {
        name: "scanEmptyInput",
        fact: Fact::TextLength,
        binding: "embeddingMatchingPositions",
    },
    Scan {
        name: "scanOversizeInput",
        fact: Fact::Estimate,
        binding: "embeddingTokenViolations",
    },
];
pub(super) fn scans(m: &mut Module) {
    m.import("import", &["requireRustRuntime"], "../internal/rust-runtime/index.ts");
    m.import("import type", &["PreparedEmbeddingCall"], "./adapter.ts");
    m.import("import type", &["EmbeddingItem"], "./request.ts");
    m.import("import", &["observations", "textOf"], "./item-cursor.ts");
    for pass in PASSES {
        let (extra, op, limit) = match pass.fact {
            Fact::TextLength => ("", "===", "0"),
            Fact::Estimate => (", prepared: PreparedEmbeddingCall, limit: number", ">", "limit"),
        };
        m.line("");
        m.line(&format!(
            "export function {}(items: readonly EmbeddingItem[]{extra}): number[] {{",
            pass.name
        ));
        m.line("  const indexes: (number | undefined)[] = []");
        m.line("  const facts: number[] = []");
        m.line("  for (const item of observations(items)) {");
        match pass.fact {
            Fact::TextLength => m.line("    const fact = item.contentParts.length === 0 ? 0 : textOf(item).length"),
            Fact::Estimate => {
                m.line("    const estimate = prepared.limits.estimateTokens(textOf(item))");
                m.line("    const fact = typeof estimate === 'number' ? estimate : Number(estimate)");
            }
        }
        m.line("    facts.push(fact)");
        m.line(&format!("    indexes.push(fact {op} {limit} ? item.index : undefined)"));
        m.line("  }");
        m.line(&format!(
            "  const positions = requireRustRuntime().{}(Float64Array.from(facts), {limit})",
            pass.binding
        ));
        m.line("  return Array.from(positions, position => indexes[position]!)");
        m.line("}");
    }
}
