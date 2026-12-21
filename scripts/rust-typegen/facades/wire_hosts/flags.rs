use super::{Module, quote};
#[path = "../../../../rust/core/src/js_json/graph.rs"]
mod graph;
#[path = "../../../../rust/core/src/js_json/graph_flags.rs"]
mod mask;

// Scalar fields use typeof discriminators. All other observations come
// from the host descriptor and identity walks, shared by both clone modes.
const SCALARS: &[(&str, &str, u32)] = &[
    ("number", "nonFinite", mask::NON_FINITE),
    ("undefined", "undefined", mask::UNDEFINED),
    ("bigint", "bigint", mask::BIGINT),
    ("function", "function", mask::FUNCTION),
    ("symbol", "symbol", mask::SYMBOL),
];
const EDGES: &[(&str, u32)] = &[
    ("exotic", mask::EXOTIC),
    ("arraySubclass", mask::ARRAY_SUBCLASS),
    ("extraKeys", mask::EXTRA_KEYS),
    ("accessor", mask::ACCESSOR),
    ("hidden", mask::HIDDEN),
    ("symbolKey", mask::SYMBOL_KEY),
    ("missing", mask::MISSING),
    ("ancestor", mask::BACK_EDGE),
    ("nonIndexLength", mask::NON_INDEX_LENGTH),
];
pub(super) fn emit(m: &mut Module) {
    snapshot_depths(m);
    m.line("export const descriptor = {");
    for (name, flag) in SCALARS.iter().map(|&(_, k, f)| (k, f)).chain(EDGES.iter().copied()) {
        m.line(&format!("  {name}: {flag},"));
    }
    m.line("} as const");
    m.line("export function scalarFacts(value: unknown): number {");
    m.line("  switch (typeof value) {");
    for (ty, field, _) in SCALARS {
        let prefix = if *ty == "number" {
            "Number.isFinite(value) ? 0 : "
        } else {
            ""
        };
        m.line(&format!("    case {}: return {prefix}descriptor.{field}", quote(ty)));
    }
    m.line("    default: return 0");
    m.line("  }");
    m.line("}");
}

// Partial evaluation of the Rust snapshot policy. The walk stops at the
// first inadmissible node, so only depths through budget + 1 can occur.
// Rows group 128 adjacent masks. Intern equal rows to avoid emitting the
// same decisions thousands of times. Reject a non-prefix depth policy
// instead of silently reducing it to a depth threshold.
fn snapshot_depths(m: &mut Module) {
    let bits = SCALARS
        .iter()
        .map(|&(_, _, bit)| bit)
        .chain(EDGES.iter().map(|&(_, bit)| bit))
        .fold(0, |all, bit| all | bit);
    let budget = graph::json_graph(2, 0, 0);
    let mut rows = Vec::new();
    let mut indices = Vec::new();
    for base in (0..=bits).step_by(128) {
        let mut row = Vec::new();
        for facts in base..base + 128 {
            let mut limit = -1_i64;
            for depth in 0..=budget + 1 {
                if graph::json_graph(1, facts, depth) == 1 {
                    assert_eq!(limit + 1, i64::from(depth));
                    limit += 1;
                }
            }
            assert!(limit <= i64::from(budget));
            row.push(limit);
        }
        let index = rows.iter().position(|other| other == &row).unwrap_or_else(|| {
            rows.push(row);
            rows.len() - 1
        });
        indices.push(index);
    }
    m.line("// Maximum admitted depth per descriptor mask. A negative depth rejects the copy.");
    m.line(&format!("const depthRows = {rows:?}"));
    m.line(&format!("const rowIndices = {indices:?}"));
    m.line("export function snapshotAdmitted(facts: number, depth: number): boolean {");
    m.line("  return depth <= depthRows[rowIndices[facts >>> 7]!]![facts & 127]!");
    m.line("}");
}
