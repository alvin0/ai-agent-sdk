//! Validate model metadata before reading credentials or opening a connection.
use super::{ModelRequest, named::ResolvedModel};
use crate::{
    model_limits::{DEFAULT_WINDOW, reservation::Ceiling, window::capacity},
    run_engine::agent::Error,
};

#[derive(Clone, Copy, Default)]
pub(super) struct Budget {
    window: Option<u32>,
    technical: Option<u32>,
    output: Option<u32>,
    default: Option<u32>,
}

impl From<&ResolvedModel> for Budget {
    fn from(value: &ResolvedModel) -> Self {
        let context = value.context.as_ref();
        Self {
            window: context.map(|ctx| ctx.context_window),
            technical: context.and_then(|ctx| ctx.max_context_window),
            output: value.max_output_tokens,
            default: value.default_max_tokens,
        }
    }
}

fn number(count: Option<u32>) -> f64 {
    count.map_or(f64::NAN, f64::from)
}

impl Budget {
    pub(super) fn apply(self, request: &mut ModelRequest) -> Result<(), Error> {
        let issue = capacity(
            number(self.window),
            number(self.technical),
            number(self.default),
            number(self.output),
        );
        if let Some(reason) = issue.reason() {
            let route = &request.provider;
            let model = &request.model;
            let message = format!("route \"{route}\" resolved model \"{model}\" with {reason}");
            return Err(Error::model("INVALID_MODEL_INFO", message));
        }
        let window = request
            .context_window
            .or(self.window)
            .map_or(f64::from(DEFAULT_WINDOW), f64::from);
        let technical = number(self.technical);
        if Ceiling::Context.exceeded(window, technical) {
            return Err(rejected(request, Ceiling::Context, window, technical));
        }
        let Some(tokens) = request.max_tokens.map(f64::from) else {
            // The encoder still applies the provider default when no reservation fits.
            request.max_tokens = self.default;
            return Ok(());
        };
        let limit = |kind| match kind {
            Ceiling::Output => number(self.output),
            _ => window,
        };
        if let Some(kind) = Ceiling::output(|kind| Ok::<_, Error>(kind.exceeded(tokens, limit(kind))))? {
            return Err(rejected(request, kind, tokens, limit(kind)));
        }
        Ok(())
    }
}

fn rejected(request: &ModelRequest, kind: Ceiling, requested: f64, limit: f64) -> Error {
    let detail = kind
        .detail(requested.to_string(), limit.to_string(), String::from)
        .concat();
    let message = format!("model \"{}\" on route \"{}\"{detail}", request.model, request.provider);
    Error::model(kind.code(), message)
}
