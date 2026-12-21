//! Default failover cooldowns shared with the npm runtime.

pub const AUTH_COOLDOWN_MS: u32 = 5 * 60_000;
pub const QUOTA_COOLDOWN_MS: u32 = 15 * 60_000;
pub const RATE_LIMIT_COOLDOWN_MS: u32 = 30_000;
pub const TRANSIENT_COOLDOWN_MS: u32 = 10_000;
pub const MAX_COOLDOWN_MS: u32 = 24 * 60 * 60_000;

pub const FAILOVER_POLICY: [(&str, u32); 5] = [
    ("authCooldownMs", AUTH_COOLDOWN_MS),
    ("quotaCooldownMs", QUOTA_COOLDOWN_MS),
    ("rateLimitCooldownMs", RATE_LIMIT_COOLDOWN_MS),
    ("transientCooldownMs", TRANSIENT_COOLDOWN_MS),
    ("maxCooldownMs", MAX_COOLDOWN_MS),
];
