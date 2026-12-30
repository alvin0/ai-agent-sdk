//! OAuth defaults also exported by the TypeScript provider.
/// GitHub's public issuer.
pub const ISSUER: &str = "https://github.com";
/// Public OAuth application id.
pub const CLIENT: &str = "Iv1.b507a08c87ecfe98";
/// Minimum account permission requested by default.
pub const SCOPE: &str = "read:user";
/// Begin a device authorization.
pub const CODE: &str = "/login/device/code";
/// Check for an approved grant.
pub const TOKEN: &str = "/login/oauth/access_token";
