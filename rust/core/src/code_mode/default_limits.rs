pub const DEFAULT_LIMITS: [(&str, u32); 6] = [
    ("wallMs", 60_000),
    ("cpuMs", 5_000),
    ("memoryBytes", 16 * 1024 * 1024),
    ("maxSourceBytes", 32 * 1024),
    ("maxLogBytes", 16 * 1024),
    ("maxResultBytes", 16 * 1024),
];
