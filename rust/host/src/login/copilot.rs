//! Copilot device authorization with a private file and a GitHub grant.
use super::{CopilotFile, LoginError, LoginFile};
pub use crate::core::provider_copilot::device::{CopilotCode, CopilotProgress, CopilotTimer};
use crate::{TokioHost, core::provider_copilot::device::Device};
use reqwest::Url;
use std::{
    net::IpAddr,
    time::{Duration, SystemTime},
};

struct Timer;

impl CopilotTimer for Timer {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
    async fn sleep(&self, delay: Duration) {
        tokio::time::sleep(delay).await
    }
}

/// Sign in with GitHub's device flow. The API access token is never
/// persisted. A successful login saves the GitHub grant atomically.
pub struct CopilotLogin {
    file: LoginFile<CopilotFile>,
    device: Device,
}

impl CopilotLogin {
    /// Use GitHub with the Copilot CLI client and read:user scope by default.
    pub fn new(file: LoginFile<CopilotFile>) -> Self {
        Self {
            file,
            device: Device::default(),
        }
    }

    /// Override the GitHub issuer. Only loopback may use cleartext HTTP.
    pub fn issuer(mut self, issuer: &str) -> Result<Self, LoginError> {
        let url = Url::parse(issuer).map_err(|_| LoginError::host("Invalid OAuth URL"))?;
        let local = url.host_str().is_some_and(|name| {
            name == "localhost"
                || name
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
        let credentials = !url.username().is_empty() || url.password().is_some();
        self.device.issuer(url.as_str(), url.scheme(), (credentials, local))?;
        Ok(self)
    }

    /// Use a custom OAuth client id.
    pub fn client_id(mut self, id: impl Into<String>) -> Self {
        self.device.client_id = id.into();
        self
    }

    /// Override the requested GitHub OAuth scope.
    pub fn scope(mut self, scope: impl Into<String>) -> Self {
        self.device.scope = scope.into();
        self
    }

    /// Start a login using the Tokio clock. Approval expires after fifteen minutes
    /// or the shorter issuer deadline. Each request and body gets 30 seconds.
    pub async fn device(&self, notify: impl FnMut(CopilotProgress<'_>)) -> Result<CopilotFile, LoginError> {
        self.device_with_timer(&Timer, notify).await
    }

    /// Use an application clock for authorization deadlines and the stored timestamp.
    pub async fn device_with_timer(
        &self,
        timer: &impl CopilotTimer,
        notify: impl FnMut(CopilotProgress<'_>),
    ) -> Result<CopilotFile, LoginError> {
        let revision = self.file.read().await?.map(|entry| entry.revision);
        let host = TokioHost::new().map_err(|_| LoginError::host("Cannot initialize Copilot client"))?;
        let code = self
            .device
            .begin(&host, |raw| {
                let url = Url::parse(raw).ok()?;
                Some((url.to_string(), format!("{}:", url.scheme())))
            })
            .await?;
        let grant = self.device.approve(&host, &code, (timer, notify)).await?;
        let file = grant.document(super::timestamp(timer.now())?)?;
        self.file.commit(&file, revision.as_deref()).await?;
        Ok(file)
    }
}
