use super::Module;
#[path = "../../../../rust/core/src/js_json/graph_flags.rs"]
mod mask;

// Names of the facts that a pass over a caller's graph collects.
const FACTS: &[(&str, u32)] = &[
    ("nonFinite", mask::NON_FINITE),
    ("undefined", mask::UNDEFINED),
    ("bigint", mask::BIGINT),
    ("function", mask::FUNCTION),
    ("symbol", mask::SYMBOL),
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
    m.line("export const descriptor = {");
    for (name, flag) in FACTS {
        m.line(&format!("  {name}: {flag},"));
    }
    m.line("} as const");
}
