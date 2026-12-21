pub const COMPOSITION_LIMITS: &[(&str, u32)] = &[
    ("providers", 128),
    ("exporters", 128),
    ("routesPerProvider", 128),
    ("identityBytes", 256),
    ("displayNameBytes", 1_024),
    ("modelIdBytes", 1_024),
];

pub const MODEL_TARGET_INVALID: &str = "MODEL_TARGET_INVALID";
pub const MODEL_ROUTE_UNAVAILABLE: &str = "MODEL_ROUTE_UNAVAILABLE";
pub const MODEL_DEFAULT_MISSING: &str = "MODEL_DEFAULT_MISSING";
pub const MODEL_DEFAULT_AMBIGUOUS: &str = "MODEL_DEFAULT_AMBIGUOUS";
