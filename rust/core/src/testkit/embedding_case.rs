use super::assert;
use crate::io::bridge::sync_policy::Fault;

#[derive(Clone, Copy)]
pub enum Check {
    Object,
    Identity,
    Route,
    Model,
    Inert,
    Setup,
    Cleanup,
    Limits,
    Concurrency,
    Space,
    Dispatch,
    Private,
}

impl Check {
    pub fn verify(self, condition: bool) -> Result<(), Fault> {
        let message = match self {
            Self::Object => "embedding fixture did not return a case",
            Self::Identity => "embedding fixture changed the requested identity",
            Self::Route => "embedding fixture changed the requested route",
            Self::Model => "embedding fixture returned no model id",
            Self::Inert => "embedding fixture performed provider work at construction time",
            Self::Setup => "embedding provider setup count is not one",
            Self::Cleanup => "embedding provider cleanup count is not one",
            Self::Limits => "a batching scenario must declare maxItems, maxTokens and maxBytes explicitly",
            Self::Concurrency => "a batching scenario must declare a positive concurrency",
            Self::Space => "a compatibility scenario must declare an incompatible Space_Id",
            Self::Dispatch => "this scenario has no dispatch barrier; abort would be a race",
            Self::Private => "a private provider value crossed the failure boundary",
        };
        assert(condition, message)
    }
}

pub fn concurrency(value: Option<f64>) -> Result<(), Fault> {
    Check::Concurrency.verify(value.is_some_and(|value| value > 0.0 && value.fract() == 0.0))
}

pub fn batch_limit(items: f64, count: f64, items_label: &str, count_label: &str) -> Result<(), Fault> {
    assert(
        items < count,
        &format!("the declared maxItems of {items_label} covers the whole corpus of {count_label} inputs"),
    )
}

pub fn batch_size(vectors: f64, count: f64) -> Result<(), Fault> {
    assert(
        vectors == count,
        &format!("a batched call published {vectors} vectors for {count} inputs"),
    )
}

/// A case takes its snapshot before either close. Both close calls precede
/// publication, and a close failure takes precedence over the task failure.
pub async fn run_and_close<R, V, E>(
    runtime: &R,
    task: impl AsyncFnOnce(&R) -> Result<V, E>,
    close: impl AsyncFn(&R) -> Result<(), E>,
) -> Result<V, E> {
    let result = task(runtime).await;
    close(runtime).await?;
    close(runtime).await?;
    result
}

pub fn fault(condition: bool, message: &str) -> Result<(), Fault> {
    assert(condition, message)
}
