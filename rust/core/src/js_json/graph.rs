//! Admission of reflected object graphs. Descriptor and identity probes
//! are host effects. Rust chooses between rejecting a value, retaining
//! the plain detached graph and delegating to structured clone.

const PLAIN_DEPTH: u32 = 64;

#[path = "graph_flags.rs"]
pub(crate) mod flags;
use flags::*;

const SCALAR: u32 = NON_FINITE | UNDEFINED | BIGINT | FUNCTION | SYMBOL;
const DESCRIPTORS: u32 = EXTRA_KEYS | ACCESSOR | HIDDEN | SYMBOL_KEY | MISSING | NON_INDEX_LENGTH;
pub(crate) const LOSSY: u32 = SCALAR | DESCRIPTORS | EXOTIC | BACK_EDGE;
const CLONE: u32 = FUNCTION | SYMBOL | EXOTIC | ARRAY_SUBCLASS | EXTRA_KEYS | MISSING;

/// Queries 0 and 1 consume the union of descriptor facts. Identity aliases
/// are supported in both modes. Only structured snapshots permit cycles.
/// Query 2 publishes the traversal budget for the host copy operation.
#[must_use]
pub const fn json_graph(query: u32, facts: u32, depth: u32) -> u32 {
    match query {
        0 if facts & LOSSY == 0 => 1,
        1 if facts & CLONE == 0 && depth <= PLAIN_DEPTH => 1,
        2 => PLAIN_DEPTH,
        3 => CLONE,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguish_json_admission_from_cloneability() {
        for flag in [BACK_EDGE, UNDEFINED, NON_FINITE, BIGINT, SYMBOL_KEY, HIDDEN] {
            assert_eq!(json_graph(0, flag, 0), 0);
            assert_eq!(json_graph(1, flag, 0), 1);
        }
        for flag in [SYMBOL, FUNCTION, EXOTIC, EXTRA_KEYS, MISSING] {
            assert_eq!(json_graph(0, flag, 0), 0);
            assert_eq!(json_graph(1, flag, 0), 0);
        }
        assert_eq!(json_graph(0, ARRAY_SUBCLASS, 10_000), 1);
        assert_eq!(json_graph(1, ARRAY_SUBCLASS, 1), 0);
        assert_eq!(json_graph(1, 0, json_graph(2, 0, 0)), 1);
        assert_eq!(json_graph(1, 0, json_graph(2, 0, 0) + 1), 0);
    }
}
