//! Copilot device authorization with a private file and a GitHub grant.
use super::{CopilotFile, LoginError, LoginFile};
use super::{CredentialStore, storage::Store};
pub use crate::core::provider_copilot::device::{CopilotCode, CopilotProgress, CopilotTimer};
use crate::core::{
    composition::login::enrollment::{Enrollment, enroll},
    provider_copilot::device::Approved,
};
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
    file: Store<CopilotFile>,
    device: Device,
}

impl CopilotLogin {
    /// Use GitHub with the Copilot CLI client and read:user scope by default.
    pub fn new(file: LoginFile<CopilotFile>) -> Self {
        Self::bind(Store::File(file))
    }

    /// Use an application-managed store with the same defaults and revision checks as a file.
    pub fn with_store(store: impl CredentialStore<CopilotFile>) -> Self {
        Self::bind(Store::custom(store))
    }

    fn bind(file: Store<CopilotFile>) -> Self {
        Self {
            file,
            device: Device::default(),
        }
    }

    /// Override the GitHub issuer. Only loopback may use cleartext HTTP.
    pub fn issuer(mut self, issuer: &str) -> Result<Self, LoginError> {
        let url = Url::parse(issuer).map_err(|_| Device::invalid_url())?;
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
        let port = DeviceSignIn {
            login: self,
            timer,
            progress: notify,
            client: None,
        };
        enroll(port, None).await
    }
}

struct DeviceSignIn<'a, T, F> {
    login: &'a CopilotLogin,
    timer: &'a T,
    progress: F,
    client: Option<TokioHost>,
}

impl<T: CopilotTimer, F: FnMut(CopilotProgress<'_>)> Enrollment for DeviceSignIn<'_, T, F> {
    type Error = LoginError;
    type Revision = Option<String>;
    type Prompt = CopilotCode;
    type Grant = Approved;
    type Credential = CopilotFile;
    type Output = CopilotFile;

    async fn revision(&mut self) -> Result<Option<String>, LoginError> {
        let initial = self.login.file.read().await?;
        self.client = Some(TokioHost::new().map_err(|_| LoginError::host("Cannot initialize Copilot client"))?);
        Ok(initial.map(|record| record.revision))
    }

    async fn request(&mut self) -> Result<CopilotCode, LoginError> {
        let host = self.client.as_ref().ok_or_else(not_started)?;
        self.login
            .device
            .begin(host, |raw| {
                let url = Url::parse(raw).ok()?;
                Some((url.to_string(), format!("{}:", url.scheme())))
            })
            .await
    }

    async fn present(&mut self, code: &CopilotCode) -> Result<(), LoginError> {
        (self.progress)(CopilotProgress::Prompt(code));
        Ok(())
    }

    async fn poll(&mut self, prompt: CopilotCode) -> Result<Approved, LoginError> {
        let host = self.client.as_ref().ok_or_else(not_started)?;
        self.login
            .device
            .approve(host, &prompt, (self.timer, &mut self.progress))
            .await
    }

    async fn issue(&mut self, grant: Approved) -> Result<CopilotFile, LoginError> {
        grant.document(super::timestamp(self.timer.now())?)
    }

    async fn commit(self, file: CopilotFile, expected: Option<String>) -> Result<CopilotFile, LoginError> {
        self.login.file.commit(&file, expected.as_deref()).await?;
        Ok(file)
    }
}

fn not_started() -> LoginError {
    LoginError::host("Copilot sign-in has not started")
}
