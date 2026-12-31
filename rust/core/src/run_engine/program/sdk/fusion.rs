//! An action fusion uses a normal program grant. It never calls children beyond the first failure.
use super::CodeModeError;
use serde::Serialize;

const PREPARE_FAILED: &str = "The host could not prepare this step; completed steps were not rolled back.";
pub(crate) const SIZE: &str = "fusion requires 1..64 steps";
pub(crate) const DEFINITION: &str = "fusion steps require a distinct child tool and an arguments callback";
#[cfg(feature = "js-glue")]
pub(crate) const DENSE: &str = "fusion steps must be a dense list of objects";

pub(crate) fn grant_required() -> CodeModeError {
    CodeModeError::new(
        "FUSION_GRANT_REQUIRED",
        "Mount the fusion grant in experimentalPrograms.",
    )
}
pub(super) const MAX: u16 = 64;

/// The two bounds are read independently. A getter may throw or replace the list between reads.
pub(crate) fn check_size<E>(array: bool, mut length: impl FnMut() -> Result<Option<f64>, E>) -> Result<bool, E> {
    if !array {
        return Ok(false);
    }
    let lower = length()?.unwrap_or_default();
    if lower < 1.0 {
        return Ok(false);
    }
    Ok(length()?.unwrap_or_default() <= f64::from(MAX))
}

pub(crate) enum Callback {
    Arguments,
    Accept,
}

pub(crate) fn check_step<E>(
    string: bool,
    nonempty: impl FnOnce() -> Result<bool, E>,
    recursive: impl FnOnce() -> Result<bool, E>,
    mut callable: impl FnMut(Callback) -> Result<bool, E>,
) -> Result<bool, E> {
    let named = string && nonempty()?;
    let recursive = named && recursive()?;
    Ok(named && !recursive && callable(Callback::Arguments)? && callable(Callback::Accept)?)
}

fn valid_child(parent: &str, name: &str) -> bool {
    // The Rust type guarantees the argument and optional acceptance callbacks are callable.
    let Ok(valid) = check_step::<std::convert::Infallible>(
        true,
        || Ok(name.encode_utf16().any(|unit| !crate::js_text::is_js_whitespace(unit))),
        || Ok(name == parent),
        |_| Ok(true),
    );
    valid
}

pub(super) fn checked<'a>(parent: &str, names: impl ExactSizeIterator<Item = &'a str>) -> Result<Plan, &'static str> {
    let count = u32::try_from(names.len()).map_err(|_| SIZE)?;
    let Ok(valid) = check_size::<std::convert::Infallible>(true, || Ok(Some(f64::from(count))));
    if !valid {
        return Err(SIZE);
    }
    let mut allow = Vec::new();
    for name in names {
        if !valid_child(parent, name) {
            return Err(DEFINITION);
        }
        allow.push(name.to_owned());
    }
    Ok(Plan::capture(allow.into_iter(), String::eq))
}

pub(crate) struct Plan<N = String> {
    pub(crate) allow: Vec<N>,
    pub(crate) maximum: u32,
}

impl<N> Plan<N> {
    /// The host has checked both bounds before copying any step.
    /// A JavaScript getter may supply a different array during the copy.
    pub(crate) fn capture(names: impl ExactSizeIterator<Item = N>, equal: impl Fn(&N, &N) -> bool) -> Self {
        let maximum = u32::try_from(names.len()).unwrap_or(u32::MAX);
        let mut allow = Vec::new();
        for name in names {
            if !allow.iter().any(|seen| equal(seen, &name)) {
                allow.push(name);
            }
        }
        Self { allow, maximum }
    }
}

/// Live objects always stay with their owner. Only the admitted operations cross the boundary.
pub(crate) trait Effects<S, N> {
    fn text(&self, text: &'static str) -> N;
    type Value;
    type Error;
    fn before(&self) -> Result<(), Self::Error>;
    fn arguments(&self, step: &S, previous: &[Self::Value]) -> Result<Option<Self::Value>, Self::Error>;
    async fn call(&mut self, name: &N, args: Self::Value) -> Result<Result<Self::Value, Failure<N>>, Self::Error>;
    fn accept(&self, step: &S, value: &Self::Value) -> Result<Option<bool>, Self::Error>;
}

#[derive(Serialize)]
pub(crate) struct Failure<N> {
    pub(crate) code: N,
    pub(crate) message: N,
}

#[derive(Serialize)]
pub(crate) struct Completed<V, N> {
    pub(crate) tool: N,
    pub(crate) value: V,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report<V, N> {
    pub(crate) ok: bool,
    pub(crate) completed_steps: u32,
    pub(crate) results: Vec<Completed<V, N>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) failed_tool: Option<N>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<Failure<N>>,
}

pub(crate) async fn run<S, N: Clone, T: Effects<S, N>>(
    steps: impl IntoIterator<Item = (N, S)>,
    host: &mut T,
) -> Result<Report<T::Value, N>, T::Error> {
    let mut names = Vec::new();
    let mut values = Vec::new();
    let mut failure = None;
    for (name, step) in steps {
        host.before()?;
        let Some(args) = host.arguments(&step, &values)? else {
            failure = Some((
                name,
                Failure {
                    code: host.text("FUSION_ARGUMENTS_FAILED"),
                    message: host.text(PREPARE_FAILED),
                },
            ));
            break;
        };
        let value = match host.call(&name, args).await? {
            Ok(value) => value,
            Err(error) => {
                failure = Some((name, error));
                break;
            }
        };
        let rejected = (host.accept(&step, &value)? == Some(false)).then(|| name.clone());
        names.push(name);
        values.push(value);
        if let Some(failed) = rejected {
            failure = Some((
                failed,
                Failure {
                    code: host.text("FUSION_STEP_REJECTED"),
                    message: host.text("The step did not meet the host success condition."),
                },
            ));
            break;
        }
    }
    let (failed_tool, error) = failure.unzip();
    Ok(Report {
        ok: error.is_none(),
        completed_steps: u32::try_from(values.len()).unwrap_or(u32::MAX),
        results: names
            .into_iter()
            .zip(values)
            .map(|(tool, value)| Completed { tool, value })
            .collect(),
        failed_tool,
        error,
    })
}
