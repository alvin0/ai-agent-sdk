//! Stable embedding failures and their host-visible facts.

macro_rules! codes {
    ($($key:ident => $description:literal),+ $(,)?) => {
        $(
            #[doc = $description]
            pub const $key: &str = concat!("EMBEDDING_", stringify!($key));
        )+
        /// Ordered properties of the public embedding failure table.
        pub const CODES: &[(&str, &str, &str)] = &[
            $((stringify!($key), $key, $description)),+
        ];
    };
}

codes! {
    ADAPTER_MISSING => "No `Embedding_Adapter` is registered for the requested route/model.",
    REQUEST_INVALID => "Malformed at the SDK boundary: missing purpose, empty values, empty item.",
    DIMENSIONS_UNSUPPORTED => "`dimensions` is not among the widths the route declares support for.",
    INPUT_TOO_LARGE => "Input exceeds the declared max input tokens; carries `itemIndexes` and `limit`.",
    SPACE_INCOMPATIBLE => "The expected `Space_Id` is incompatible with the `Prepared_Embedding_Call`.",
    PURPOSE_UNSUPPORTED => "The route has no way to express this purpose and the caller demands the distinction.",
    TRUNCATION_UNSUPPORTED => "The caller asked for truncation but the provider has no equivalent parameter.",
    VECTOR_COUNT_MISMATCH => "The response carried a different number of vectors than inputs sent.",
    VECTOR_INDEX_INVALID => "A vector index is duplicated, missing, or out of range.",
    VECTOR_VALUE_INVALID => "A vector contains `NaN` or `Infinity`.",
    VECTOR_DIMENSIONS_MISMATCH => "A vector's width differs from the requested `dimensions`.",
    RESPONSE_MALFORMED => "The response does not satisfy the embedding contract structurally.",
    ABORTED => "The caller's signal or a runtime close aborted the call.",
    CONFIGURATION_INVALID => "Invalid handle configuration: cache enabled without scope, fallback outside the group.",
    UNKNOWN => "Nothing in this taxonomy classified the embedding failure.",
}

/// JavaScript name for the public embedding error.
pub const NAME: &str = "EmbeddingError";
/// Synchronous policy operation for validating an embedding error.
pub const VALIDATION_OPERATION: &str = "embeddingError";

/// Interpretation of an optional embedding error fact.
#[derive(Clone, Copy)]
pub enum FactKind {
    /// Sparse array of item positions.
    Indexes,
    /// Positive finite bound.
    Limit,
    /// Nonempty text.
    Text,
}

/// Read order and representation of facts carried by the public error.
pub const FACTS: &[(&str, FactKind, &[&str])] = &[
    (
        "itemIndexes",
        FactKind::Indexes,
        &["Request item indexes this failure belongs to, when input-specific."],
    ),
    (
        "limit",
        FactKind::Limit,
        &["The applied limit, when the failure is a limit violation."],
    ),
    ("provider", FactKind::Text, &["Provider id of the failing route."]),
    ("model", FactKind::Text, &["Model id of the failing route."]),
    (
        "space",
        FactKind::Text,
        &["The embedding space involved in the failure."],
    ),
];
