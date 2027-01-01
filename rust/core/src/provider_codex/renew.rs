//! Revision-aware refresh of a Codex application login.
use super::{
    arbitrate::{self, Changes, Rotation},
    auth,
    login::{Grant, Login, fault},
    refresh,
};
use crate::composition::login::enrollment::Renewal;
use crate::{
    composition::login::{CodexFile, CodexTokens, LoginError, LoginField, LoginRecord, transactions::LoginPlan},
    io::Host,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Result of reading the file before entering a per-login wait queue.
pub enum Resolve {
    /// The access token is still current.
    Current(CodexTokens),
    /// Renew this revision after earlier renewals of the same login finish.
    Rotate(Box<Refresh>),
}

/// Original login identity and revision. Contains secrets and is never logged.
pub struct Refresh {
    record: LoginRecord<CodexFile>,
    identity: String,
    label: String,
}

impl Refresh {
    /// Stable identifier shared with the TypeScript refresh queue.
    pub fn identity(&self) -> &str {
        &self.identity
    }

    /// Force renewal or use a current token. A JWT expires five minutes early.
    /// Without an expiry use eight days since the last refresh.
    pub fn prepare(
        record: Option<LoginRecord<CodexFile>>,
        label: &str,
        now: f64,
        mode: Renewal,
    ) -> Result<Resolve, LoginError> {
        let tokens = record.as_ref().and_then(|file| file.value.tokens.value());
        if mode != Renewal::Force {
            auth::require_access(label, tokens.map(|token| token.access_token.as_str())).map_err(fault)?;
            let rotate = mode.rotate(
                || Ok(record.is_some()),
                || Ok::<_, LoginError>(record.as_ref().is_some_and(|file| due(&file.value, now))),
            )?;
            if !rotate && let Some(tokens) = tokens {
                return Ok(Resolve::Current(tokens.clone()));
            }
        }
        let token = tokens.map(|token| token.refresh_token.as_str());
        refresh::current(&json!([token, label])).map_err(fault)?;
        let identity = record
            .as_ref()
            .and_then(|file| file.value.login_id.clone())
            .unwrap_or_else(|| format!("{:x}", Sha256::digest(token.unwrap_or_default())));
        let record = record.ok_or_else(missing)?;
        Ok(Resolve::Rotate(Box::new(Self {
            record,
            identity,
            label: label.to_owned(),
        })))
    }

    /// Check the latest revision under the process-local queue, rotate, and
    /// commit atomically. A conflicting writer must have retained the login id.
    pub async fn execute(
        self,
        context: Context<'_, impl Host>,
        clock: fn() -> Result<String, LoginError>,
    ) -> Result<CodexTokens, LoginError> {
        arbitrate::run(Exchange {
            context,
            clock,
            refresh: self,
            latest: None,
            result: None,
        })
        .await
    }
}

/// Host effects needed after entering the per-grant queue.
pub struct Context<'a, H> {
    /// Issuer and OAuth application.
    pub login: &'a Login,
    /// HTTP, storage and time.
    pub host: &'a H,
    /// The store the original grant came from.
    pub file: &'a LoginPlan<CodexFile>,
}

fn missing() -> LoginError {
    LoginError::host("No current Codex login")
}

fn due(file: &CodexFile, now: f64) -> bool {
    let token = file.tokens.value().map(|token| token.access_token.as_str());
    auth::expiring(token, now).unwrap_or_else(|| {
        let timestamp = file.last_refresh.value().and_then(|value| super::date::utc_ms(value));
        auth::stale(timestamp, now)
    })
}

struct Exchange<'a, H> {
    context: Context<'a, H>,
    clock: fn() -> Result<String, LoginError>,
    refresh: Refresh,
    latest: Option<LoginRecord<CodexFile>>,
    result: Option<Value>,
}

impl<H: Host> Rotation for Exchange<'_, H> {
    type Tokens = CodexTokens;
    type Error = LoginError;

    async fn latest(&mut self) -> Result<Changes, LoginError> {
        self.latest = self.context.file.read(self.context.host).await?;
        let prior = &self.refresh.record;
        let latest = self.latest.as_ref();
        Ok(Changes {
            revision: latest.map(|file| &file.revision) != Some(&prior.revision),
            token: latest
                .and_then(|file| file.value.tokens.value())
                .map(|token| &token.refresh_token)
                != prior.value.tokens.value().map(|token| &token.refresh_token),
        })
    }

    async fn request(&mut self) -> Result<(), LoginError> {
        let tokens = self.refresh.record.value.tokens.value().ok_or_else(missing)?;
        let login = self.context.login;
        let body = login.refresh_body(&tokens.refresh_token);
        let (status, text) = login
            .send(self.context.host, Grant::Refresh, body)
            .await
            .map_err(|_| fault(refresh::unavailable()))?;
        if !(200..300).contains(&status) {
            refresh::failure(&json!([status, text])).map_err(fault)?;
        }
        self.result = Some(super::login::parse(Grant::Refresh, status, text)?);
        Ok(())
    }

    async fn commit(&mut self) -> Result<CodexTokens, LoginError> {
        let file = &mut self.refresh.record;
        let previous = file.value.tokens.value().ok_or_else(missing)?;
        let parsed = self.result.take().ok_or_else(missing)?;
        let updated = refresh::merge(&parsed, |field| {
            Ok(match field {
                refresh::Field::Id => json!(previous.id_token),
                refresh::Field::Access => json!(previous.access_token),
                refresh::Field::Refresh => json!(previous.refresh_token),
                refresh::Field::Account => auth::account(&json!(previous)),
            })
        })
        .map_err(fault)?;
        let tokens: CodexTokens = serde_json::from_value(updated).map_err(|_| missing())?;
        file.value.tokens = LoginField::Value(tokens.clone());
        file.value.login_id = Some(self.refresh.identity.clone());
        file.value
            .auth_mode
            .get_or_insert_with(|| super::login::MODE.to_owned());
        file.value.last_refresh = LoginField::Value((self.clock)()?);
        self.context
            .file
            .commit(self.context.host, &file.value, Some(&file.revision))
            .await?;
        Ok(tokens)
    }

    async fn winner(&self) -> Result<CodexTokens, LoginError> {
        let latest = self.latest.as_ref().map(|record| &record.value);
        let tokens = latest.and_then(|file| file.tokens.value());
        let identity = latest.and_then(|file| file.login_id.as_ref());
        refresh::check_winner(identity == Some(&self.refresh.identity), |test| {
            Ok(match test {
                refresh::Winner::Stale => latest.is_some_and(|file| due(file, self.context.host.now_ms())),
                refresh::Winner::HasTokens => tokens.is_some(),
            })
        })
        .map_err(fault)?;
        let tokens = tokens.ok_or_else(missing)?;
        refresh::check_tokens(&self.refresh.label, |field| {
            Ok(if field == refresh::Field::Access {
                !tokens.access_token.is_empty()
            } else {
                !tokens.refresh_token.is_empty()
            })
        })
        .map_err(fault)?;
        Ok(tokens.clone())
    }

    fn code(error: &LoginError) -> Option<&str> {
        Some(&error.code)
    }
}
