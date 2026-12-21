pub const TEXT_SHAPE: [&str; 3] = ["text", "user", "user"];
pub const MAX_TIMER_MS: u32 = 2_147_483_647;
pub const DRAIN_BATCHES_PER_STEP: u32 = 4;
pub const DRAIN_BACKOFF_MIN_MS: u32 = 250;
pub const DRAIN_BACKOFF_MAX_MS: u32 = 30_000;
pub const DRAIN_BACKGROUND_ATTEMPTS: u32 = 3;
pub const DRAIN_SHED_PRESSURE: f64 = 0.5;

pub const PLATFORM_RANDOM_ATTEMPTS: u32 = 8;
pub const PLATFORM_MAX_RANDOM_BYTES: u32 = 32;
pub const UNIVERSAL_FEATURES: [&str; 12] = [
    "AbortController",
    "AbortSignal.any",
    "AbortSignal.timeout",
    "DOMException",
    "ReadableStream",
    "TextDecoder",
    "TextEncoder",
    "URL",
    "crypto.getRandomValues",
    "performance.now",
    "structuredClone",
    "timers",
];

pub const CAPABILITY_OPERATIONS: &[(&str, &[&str])] = &[
    ("core-provider", &["setup"]),
    ("core-credential", &["resolve", "read", "commit"]),
    ("core-tool-source", &["snapshot"]),
    ("core-skill-provider", &["list", "load", "read-resource"]),
    ("core-memory-store", &["load", "commit"]),
];

pub const SDK_PRODUCT: &str = "ai-agent-sdk";
pub const SDK_URL: &str = "https://github.com/dinh-ai/ai-agent-sdk";
