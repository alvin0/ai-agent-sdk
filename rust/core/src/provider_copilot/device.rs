//! Device sign-in and progress for a GitHub Copilot login.
mod constants;
use super::{config, oauth};
use crate::{
    composition::login::{CopilotFile, LoginError},
    io::{AbortController, Host},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};

pub(crate) const VERSION: u32 = 1;
pub(crate) const MEDIA: &str = "application/json";
pub(crate) const METHOD: &str = "POST";
pub(crate) const VERIFY_INVALID: &str = "the device-code endpoint returned an unusable verification URL";
pub(crate) const VERIFY_SECURE: &str = "the device-code verification URL must use https";

pub(crate) fn verification_allowed(protocol: &str, insecure: bool) -> bool {
    protocol == "https:" || (insecure && protocol == "http:")
}

pub(crate) fn error_key(reason: &str) -> Option<String> {
    match reason {
        "aborted" => Some("ABORTED".into()),
        "denied" | "expired" | "timeout" | "failed" => Some(format!("DEVICE_LOGIN_{}", reason.to_ascii_uppercase())),
        _ => None,
    }
}

fn failure(error: Value) -> LoginError {
    let mut failure = LoginError::from_fault(error);
    if let Some(reason) = &failure.reason
        && let Some(code) = error_key(reason)
    {
        failure.code = if code == "ABORTED" {
            code
        } else {
            format!("COPILOT_{code}")
        };
    }
    failure
}

/// Time source for the device flow. Applications normally use the default Tokio clock.
pub trait CopilotTimer {
    /// Time for the login timestamp and polling deadlines.
    fn now(&self) -> SystemTime;
    /// Sleep without blocking the executor.
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()>;
}

/// User verification details. Keep the device code private.
pub struct CopilotCode {
    /// Page to show to the user.
    pub verification_url: String,
    /// Short code to enter at the verification page.
    pub user_code: String,
    /// Private grant identifier sent only to the issuer.
    pub device_code: String,
    /// Initial polling interval, five seconds by default.
    pub interval: Duration,
    /// Issuer-supplied lifetime, fifteen minutes by default.
    pub expires_in: Duration,
}

/// Progress is reported synchronously before the first poll and each repeat.
pub enum CopilotProgress<'a> {
    /// Prompt the user once.
    Prompt(&'a CopilotCode),
    /// An immediate poll or a repeat after the indicated delay.
    Poll {
        /// Time since polling started.
        elapsed: Duration,
        /// Current interval including any server slowdowns.
        interval: Duration,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prompt {
    verification_url: String,
    user_code: String,
    device_code: String,
    interval_seconds: f64,
    expires_in_seconds: f64,
}

fn seconds(value: f64) -> Duration {
    Duration::try_from_secs_f64(value).unwrap_or(Duration::MAX)
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, LoginError> {
    serde_json::from_value(value).map_err(|_| LoginError::host("Invalid Copilot device reply"))
}

/// OAuth application and validated issuer.
pub struct Device {
    issuer: String,
    /// Client id. Defaults to the Copilot CLI client.
    pub client_id: String,
    /// Account permissions. Defaults to read:user.
    pub scope: String,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            issuer: constants::ISSUER.into(),
            client_id: constants::CLIENT.into(),
            scope: constants::SCOPE.into(),
        }
    }
}

/// A GitHub token approved for persistence.
pub struct Approved {
    token: Value,
    client_id: String,
}

pub(crate) const OPTIONAL_FIELDS: [&str; 2] = ["tokenType", "scope"];

impl Approved {
    /// Construct an interoperable credential document with the host's ISO timestamp.
    pub fn document(self, obtained_at: String) -> Result<CopilotFile, LoginError> {
        let mut github = json!({"token":self.token.get("accessToken")});
        for key in OPTIONAL_FIELDS {
            if let Some(value) = self.token.get(key) {
                crate::provider_http::put(&mut github, key, value.clone());
            }
        }
        let mut file = json!({"version":VERSION,"github":github});
        if let Some(account) = self.token.get("account") {
            crate::provider_http::put(&mut file, "account", account.clone());
        }
        crate::provider_http::put(&mut file, "clientId", json!(self.client_id));
        crate::provider_http::put(&mut file, "obtainedAt", json!(obtained_at));
        decode(file)
    }
}

impl Device {
    /// Report a malformed issuer before credentials are resolved.
    pub fn invalid_url() -> LoginError {
        LoginError::setting(config::malformed_origin("oauthIssuer").task_value())
    }

    /// Pin the OAuth issuer. HTTP requires a verified loopback host.
    pub fn issuer(&mut self, href: &str, scheme: &str, (credentials, local): (bool, bool)) -> Result<(), LoginError> {
        let url = json!({"href":href,"protocol":format!("{scheme}:"),"credentials":credentials});
        let facts = json!({"url":url,"field":"oauthIssuer","allowInsecureIssuer":local});
        let pin = config::origin("copilot:issuer", &facts).map_err(|error| failure(error.task_value()))?;
        self.issuer = decode(pin.get("href").cloned().unwrap_or_default())?;
        Ok(())
    }

    fn request(&self, poll: bool) -> Value {
        let (path, operation, stage) = if poll {
            (constants::TOKEN, "device token", "token")
        } else {
            (constants::CODE, "device code", "code")
        };
        let headers = [("accept", MEDIA), ("content-type", MEDIA)];
        json!({"request":{"method":METHOD,"headers":headers,"url":format!("{}{path}",self.issuer)},
            "device":stage,"clientId":self.client_id,"scope":self.scope,"operation":operation})
    }

    /// Ask for one device code and validate the verification URL before display.
    pub async fn begin(
        &self,
        host: &impl Host,
        url: impl FnOnce(&str) -> Option<(String, String)>,
    ) -> Result<CopilotCode, LoginError> {
        let input = self.request(false);
        let signal = AbortController::new().signal();
        let raw = oauth::read_code(host, &signal, &input, async |uri| {
            let Some((href, protocol)) = url(uri) else {
                return Err(oauth::failure("failed", VERIFY_INVALID, None));
            };
            if !verification_allowed(&protocol, false) {
                return Err(oauth::failure("failed", VERIFY_SECURE, None));
            }
            Ok(json!(href))
        })
        .await
        .map_err(failure)?;
        let prompt: Prompt = decode(raw)?;
        Ok(CopilotCode {
            verification_url: prompt.verification_url,
            user_code: prompt.user_code,
            device_code: prompt.device_code,
            interval: seconds(prompt.interval_seconds),
            expires_in: seconds(prompt.expires_in_seconds),
        })
    }

    /// Poll for approval after displaying the device prompt. The issuer can shorten the fifteen minute deadline.
    pub async fn approve(
        &self,
        host: &impl Host,
        code: &CopilotCode,
        (timer, progress): (&impl CopilotTimer, impl FnMut(CopilotProgress<'_>)),
    ) -> Result<Approved, LoginError> {
        let mut input = self.request(true);
        crate::provider_http::put(
            &mut input,
            "code",
            json!({"deviceCode":code.device_code,
            "intervalSeconds":code.interval.as_secs_f64(),"expiresInSeconds":code.expires_in.as_secs_f64()}),
        );
        let signal = AbortController::new().signal();
        let mut effects = Progress { timer, progress };
        let token = oauth::poll(host, &signal, &input, &mut effects)
            .await
            .map_err(failure)?;
        Ok(Approved {
            token,
            client_id: self.client_id.clone(),
        })
    }
}

struct Progress<'a, T, F> {
    timer: &'a T,
    progress: F,
}

impl<T: CopilotTimer, F: FnMut(CopilotProgress<'_>)> oauth::Effects for Progress<'_, T, F> {
    async fn now(&self) -> Result<f64, Value> {
        Ok(self
            .timer
            .now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64()
            * 1000.0)
    }

    async fn report(&mut self, elapsed: f64, interval: f64) {
        (self.progress)(CopilotProgress::Poll {
            elapsed: seconds(elapsed / 1000.0),
            interval: seconds(interval),
        })
    }

    async fn sleep(&self, delay: f64) -> Result<(), Value> {
        self.timer.sleep(seconds(delay / 1000.0)).await;
        Ok(())
    }
}
