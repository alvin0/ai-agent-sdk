//! Normalize owned model metadata with the same decisions as live registry adapters.
use super::metadata::{ContextWindow, ResolvedModelInfo};
use crate::{
    model_limits::metadata::{MetadataFact as Fact, validate},
    run_engine::agent::{Error, InputModality},
};
use std::collections::HashSet;

/// Defaults for fields omitted by a model adapter.
#[derive(Clone, Debug, Default)]
pub struct ModelDefaults {
    /// Total context capacity. Defaults to 200,000 tokens.
    pub context_window: Option<u32>,
    /// Accepted media. Defaults to text, image and document.
    pub input_modalities: Option<Vec<InputModality>>,
}

pub(crate) fn inherited<T, E>(
    model: Option<T>,
    registry: impl FnOnce() -> Result<Option<T>, E>,
    fallback: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(value) = model {
        return Ok(value);
    }
    registry()?.map_or_else(fallback, Ok)
}

pub(crate) fn default_inputs() -> Vec<InputModality> {
    vec![InputModality::Text, InputModality::Image, InputModality::Document]
}

pub(crate) fn over_budget(order: Option<std::cmp::Ordering>) -> bool {
    order == Some(std::cmp::Ordering::Greater)
}

pub(crate) fn issue_message<T>(provider: T, model: T, reason: T, text: impl Fn(&'static str) -> T) -> [T; 5] {
    [provider, text("\" resolved model \""), model, text("\" with "), reason]
}

pub(crate) const PREFIX: &str = "route \"";
pub(crate) const TOO_LARGE: &str = "\" model metadata exceeds the configured registry limit";
pub(crate) const INVALID_INFO: &str = "INVALID_MODEL_INFO";
pub(crate) const UNSERIALIZABLE: &str = "adapter model metadata must be JSON-serializable";

fn duplicated<T: Eq + std::hash::Hash>(items: impl Iterator<Item = T>) -> bool {
    let mut seen = HashSet::new();
    items.into_iter().any(|value| !seen.insert(value))
}

fn number(value: Option<u32>) -> f64 {
    value.map_or(f64::NEG_INFINITY, f64::from)
}

fn invalid_capability<T: AsRef<str>>(list: Option<&[T]>) -> bool {
    let entries = list.unwrap_or_default();
    let Ok(invalid) = crate::model_limits::metadata::invalid_capability(
        list.is_some(),
        || Ok::<_, std::convert::Infallible>(duplicated(entries.iter().map(AsRef::as_ref))),
        || Ok(entries.iter().any(|entry| entry.as_ref().is_empty())),
    );
    invalid
}

impl ResolvedModelInfo {
    /// Check the requested identity and capacities before filling defaults.
    /// Enforce the configured byte limit on the normalized result, not the adapter input.
    pub fn normalize(mut self, target: (&str, &str), defaults: &ModelDefaults, bytes: u32) -> Result<Self, Error> {
        let (provider, id) = target;
        let Ok(result) = validate(|fact| Ok::<_, std::convert::Infallible>(self.fact(fact, provider, id)));
        if let Some(reason) = result.reason() {
            let message = issue_message(provider, id, reason, |s| s).concat();
            return Err(Error::model(INVALID_INFO, format!("{PREFIX}{message}")));
        }
        let window = inherited(
            self.context.as_ref().map(|c| c.context_window),
            || Ok::<_, Error>(defaults.context_window),
            || Ok(crate::model_limits::DEFAULT_WINDOW),
        )?;
        self.context.get_or_insert(ContextWindow {
            context_window: window,
            default_context_window: None,
            max_context_window: None,
            standard_price_input_tokens: None,
            pricing_warning: None,
        });
        self.input_modalities = Some(inherited(
            self.input_modalities,
            || Ok::<_, Error>(defaults.input_modalities.clone()),
            || Ok(default_inputs()),
        )?);
        let encoded = serde_json::to_vec(&self).map_err(|_| Error::model(INVALID_INFO, UNSERIALIZABLE))?;
        if over_budget(
            u64::try_from(encoded.len())
                .ok()
                .map(|count| count.cmp(&u64::from(bytes))),
        ) {
            return Err(Error::model(INVALID_INFO, format!("{PREFIX}{provider}{TOO_LARGE}")));
        }
        Ok(self)
    }

    fn fact(&self, fact: Fact, provider: &str, id: &str) -> f64 {
        let ctx = self.context.as_ref();
        let window = ctx.map(|c| c.context_window);
        let maximum = ctx.and_then(|c| c.max_context_window);
        let default = ctx.and_then(|c| c.default_context_window);
        let output = self.default_max_tokens;
        let cap = self.max_output_tokens;
        let above = |value: Option<u32>, max| value.zip(max).is_some_and(|(n, m)| n > m);
        let full = |value: Option<u32>| value.zip(window).is_some_and(|(n, m)| n >= m);
        let efforts = self
            .reasoning
            .as_ref()
            .map(|r| r.efforts.as_slice())
            .unwrap_or_default();
        let yes = match fact {
            Fact::ProviderMatches => self.model.provider == provider,
            Fact::IdMatches => self.model.id == id,
            Fact::NameIsString => true,
            Fact::NameIsEmpty => self.model.name.is_empty(),
            Fact::HasContext => ctx.is_some(),
            Fact::ContextWindow | Fact::CurrentContextWindow => return number(window),
            Fact::HasDefaultOutput => output.is_some(),
            Fact::DefaultOutput | Fact::CurrentDefaultOutput => return number(output),
            Fact::ContextMaximum => return number(maximum),
            Fact::ContextDefault => return number(default),
            Fact::StandardPriceInputTokens => return number(ctx.and_then(|c| c.standard_price_input_tokens)),
            Fact::HasContextMaximum => maximum.is_some(),
            Fact::ContextWindowAboveMaximum => above(window, maximum),
            Fact::ContextDefaultAboveMaximum => above(default, maximum),
            Fact::HasMaxOutput => cap.is_some(),
            Fact::MaxOutput | Fact::CurrentMaxOutput => return number(cap),
            Fact::DefaultOutputAboveMaximum => above(output, cap),
            Fact::DefaultOutputClosesContext => full(output),
            Fact::MaxOutputClosesContext => full(cap),
            Fact::HasReasoning => self.reasoning.is_some(),
            Fact::ReasoningIsEmpty => efforts.is_empty(),
            Fact::ReasoningDuplicates => duplicated(efforts.iter().map(|e| &e.id)),
            Fact::ReasoningHasInvalidEntry => efforts.iter().any(|e| e.id.is_empty() || e.name.is_empty()),
            Fact::InvalidInputModalities => invalid_capability(self.input_modalities.as_deref()),
            Fact::InvalidOutputModalities => invalid_capability(self.output_modalities.as_deref()),
            Fact::InvalidNativeTools => invalid_capability(self.native_tools.as_deref()),
        };
        f64::from(yes)
    }
}
