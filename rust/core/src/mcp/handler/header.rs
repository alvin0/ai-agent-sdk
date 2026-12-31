//! HTTP authority checks for a host accepting MCP traffic.
use super::web::{Answer, failed};
use url::Url;

/// Allowed host names for an HTTP endpoint. Ports are ignored.
pub struct HeaderPolicy(Vec<String>);
impl HeaderPolicy {
    /// An exact list of URL host names. Use brackets for IPv6 literals.
    pub fn new(names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self(names.into_iter().map(Into::into).collect())
    }
    /// Accept localhost and IPv4 and IPv6 loopback.
    pub fn localhost() -> Self {
        Self::new(["localhost", "127.0.0.1", "[::1]"])
    }
    /// Require an allowed Host. Supply an empty string for a missing header.
    pub fn check_host(&self, host: &str) -> Option<Answer> {
        if host.is_empty() {
            return Some(failed(403, -32000, "Missing Host header"));
        }
        self.admit("Host", host, Url::parse(&format!("http://{host}")).ok())
    }
    /// Return a forbidden reply for a present, disallowed Origin. An absent Origin passes.
    pub fn check_origin(&self, origin: &str) -> Option<Answer> {
        if origin.is_empty() {
            return None;
        }
        self.admit("Origin", origin, Url::parse(origin).ok())
    }
    fn admit(&self, kind: &str, raw: &str, url: Option<Url>) -> Option<Answer> {
        let Some((url, host)) = url.as_ref().and_then(|u| Some((u, u.host_str()?))) else {
            return Some(failed(403, -32000, &format!("Invalid {kind} header: {raw}")));
        };
        let scheme = url.scheme();
        let custom = (!matches!(scheme, "http" | "https")).then(|| format!("{scheme}://*"));
        if self.0.iter().any(|name| name == host || Some(name) == custom.as_ref()) {
            return None;
        }
        Some(failed(403, -32000, &format!("Invalid {kind}: {host}")))
    }
}
