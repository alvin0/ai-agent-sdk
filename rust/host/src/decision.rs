//! Typed decision providers. No model chat session or Node runtime is required.
use crate::client::worker::{Service, Worker};
pub use crate::core::decision::{
    client::TypesafeOptions,
    policy::*,
    types::{
        Answer, Attempt, AttemptError, BooleanCriteria, Decision, End, Evaluation, Evidence, Failure, Question, Report,
        Start, Usage,
    },
};
use crate::{TokioHost, core::decision::client::Deployment};

struct Endpoint {
    deployment: Deployment,
    token: String,
}

impl Service for Endpoint {
    type Input = Decision;
    type Output = Evaluation;
    async fn send(&self, host: &TokioHost, input: Decision) -> Evaluation {
        self.deployment.evaluate(host, &self.token, input).await
    }
}

/// A TypeSafe deployment and bearer credential. Clones share an HTTP pool
/// and one I/O thread. No ambient credentials, redirects or automatic retries.
#[derive(Clone)]
pub struct Typesafe {
    jobs: Worker<Endpoint>,
}

impl Typesafe {
    /// Configure a new deployment with an explicit API key. Requests are
    /// dispatched concurrently and reuse the deployment's connections.
    pub fn new(options: TypesafeOptions, token: impl Into<String>) -> Result<Self, Failure> {
        let deployment = Deployment::typesafe(options)?;
        let token = token.into();
        let bytes = token.bytes();
        if !crate::core::provider_http::policy::credential_allowed(bytes.clone().min().zip(bytes.max())) {
            return Err(Failure::transport("Invalid TypeSafe credential"));
        }
        let jobs = Worker::new("sdk-typesafe", Endpoint { deployment, token })
            .map_err(|_| Failure::transport("Could not start TypeSafe worker"))?;
        Ok(Self { jobs })
    }

    /// Evaluate a decision and report the attempt even on refusal or malformed
    /// answers. Dropping this future cancels its pending HTTP operation.
    pub async fn evaluate(&self, decision: Decision) -> Evaluation {
        self.jobs.send(decision).await.unwrap_or_else(unavailable)
    }
}

fn unavailable() -> Evaluation {
    Evaluation {
        attempt: None,
        result: Err(Failure::transport("TypeSafe worker stopped")),
    }
}
