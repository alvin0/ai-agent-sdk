pub const BASE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";
pub const AUTHORIZATION_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const BROWSER_CALLBACK_PORT: u64 = 51121;
pub const BROWSER_CALLBACK_PATH: &str = "/oauth-callback";
pub const USER_AGENT: &str = "antigravity/hub/2.24.0 (aidev_client)";
pub const SCOPES: &[&str] = &[
    "https://www.googleapis.com/auth/cloud-platform",
    "https://www.googleapis.com/auth/userinfo.email",
    "https://www.googleapis.com/auth/userinfo.profile",
    "https://www.googleapis.com/auth/cclog",
    "https://www.googleapis.com/auth/experimentsandconfigs",
];
