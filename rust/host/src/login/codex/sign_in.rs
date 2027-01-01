//! Application I/O for the shared browser and device sign-in sequence.
use super::{CodexLogin, CodexTokens, DeviceCode, DeviceProgress, LoginError, TokioHost, host, now, parse};
use crate::core::{
    composition::login::enrollment::Enrollment,
    provider_codex::login::{Code, Login},
};

pub(super) struct SignIn<'a, P> {
    login: &'a CodexLogin,
    client: Option<TokioHost>,
    progress: P,
}

impl<'a, P> SignIn<'a, P> {
    pub(super) fn new(login: &'a CodexLogin, progress: P) -> Self {
        Self {
            login,
            progress,
            client: None,
        }
    }
    fn host(&self) -> Result<&TokioHost, LoginError> {
        self.client
            .as_ref()
            .ok_or_else(|| LoginError::host("Codex sign-in has not started"))
    }
}

impl<P: FnMut(DeviceProgress<'_>)> Enrollment for SignIn<'_, P> {
    type Error = LoginError;
    type Revision = Option<String>;
    type Prompt = DeviceCode;
    type Grant = Code;
    type Credential = CodexTokens;
    type Output = CodexTokens;

    async fn revision(&mut self) -> Result<Option<String>, LoginError> {
        let prior = self.login.file.read().await?;
        self.client = Some(host()?);
        Ok(prior.map(|row| row.revision))
    }

    async fn request(&mut self) -> Result<DeviceCode, LoginError> {
        self.login.login.request_prompt(self.host()?).await
    }

    async fn present(&mut self, code: &DeviceCode) -> Result<(), LoginError> {
        (self.progress)(DeviceProgress::Prompt(code));
        Ok(())
    }

    async fn poll(&mut self, prompt: DeviceCode) -> Result<Code, LoginError> {
        let host = self
            .client
            .as_ref()
            .ok_or_else(|| LoginError::host("Codex sign-in has not started"))?;
        self.login
            .login
            .wait_for_approval(host, prompt, &mut self.progress)
            .await
    }

    async fn issue(&mut self, code: Code) -> Result<CodexTokens, LoginError> {
        let form = self.login.login.exchange_form(code)?;
        let mut url = parse("http://localhost")?;
        url.query_pairs_mut().extend_pairs(form);
        self.login
            .login
            .exchange(self.host()?, url.query().unwrap_or_default().to_owned())
            .await
    }

    async fn commit(self, tokens: CodexTokens, expected: Option<String>) -> Result<CodexTokens, LoginError> {
        let file = Login::document(self.host()?, tokens, &now()?)?;
        self.login.file.commit(&file, expected.as_deref()).await?;
        file.tokens
            .value()
            .cloned()
            .ok_or_else(|| LoginError::host("No tokens in login"))
    }
}
