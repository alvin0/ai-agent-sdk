//! The snapshot for an interactive sign-in precedes the first HTTP request.
//! Both authorization paths exchange exactly once before the conditional write.
use std::future::Future;

/// Effects of a browser or device sign-in. The caller supplies storage, transport and progress.
pub trait Enrollment: Sized {
    /// Provider or store failure.
    type Error;
    /// Snapshot captured before the approval interaction. Empty for a new login.
    type Revision;
    /// Prompt displayed by the application.
    type Prompt;
    /// Grant, optionally including a browser redirect or verifier.
    type Grant;
    /// Uncommitted credential or token set.
    type Credential;
    /// Result released only once the store accepts the grant.
    type Output;

    /// Read the current revision. Do not create a missing file.
    fn revision(&mut self) -> impl Future<Output = Result<Self::Revision, Self::Error>>;
    /// Request a device code from the configured issuer.
    fn request(&mut self) -> impl Future<Output = Result<Self::Prompt, Self::Error>>;
    /// Display a prompt once.
    fn present(&mut self, code: &Self::Prompt) -> impl Future<Output = Result<(), Self::Error>>;
    /// Poll for approval within the configured device grant deadline.
    fn poll(&mut self, prompt: Self::Prompt) -> impl Future<Output = Result<Self::Grant, Self::Error>>;
    /// Construct the credential, exchanging the grant first if the service requires it.
    fn issue(&mut self, grant: Self::Grant) -> impl Future<Output = Result<Self::Credential, Self::Error>>;
    /// Commit against the captured revision.
    fn commit(
        self,
        tokens: Self::Credential,
        expected: Self::Revision,
    ) -> impl Future<Output = Result<Self::Output, Self::Error>>;
}

/// Use a verified browser callback, or request device approval when no callback was supplied.
pub async fn enroll<P: Enrollment>(mut effects: P, callback: Option<P::Grant>) -> Result<P::Output, P::Error> {
    let revision = effects.revision().await?;
    let grant = if let Some(code) = callback {
        code
    } else {
        let prompt = effects.request().await?;
        effects.present(&prompt).await?;
        effects.poll(prompt).await?
    };
    let tokens = effects.issue(grant).await?;
    effects.commit(tokens, revision).await
}

/// Choose whether to refresh a stored grant. The default renews only expiring tokens.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Renewal {
    /// Inspect the current token without contacting the service.
    Never,
    /// Honor rotation age and expiry.
    #[default]
    IfNeeded,
    /// Request an explicit refresh.
    Force,
}

impl Renewal {
    pub(crate) fn rotate<E>(
        self,
        exists: impl FnOnce() -> Result<bool, E>,
        due: impl FnOnce() -> Result<bool, E>,
    ) -> Result<bool, E> {
        match self {
            Self::Never => Ok(false),
            Self::IfNeeded => Ok(exists()? && due()?),
            Self::Force => Ok(true),
        }
    }
}
