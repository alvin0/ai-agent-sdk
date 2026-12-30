//! Selection for both the caller-supplied policy and resolved catalog metadata.
use super::{Fault, Value};

pub(in crate::provider_http) struct Facts<T> {
    pub(in crate::provider_http) window: Option<T>,
    pub(in crate::provider_http) default: Option<T>,
    pub(in crate::provider_http) maximum: Option<T>,
    pub(in crate::provider_http) standard: Option<T>,
}

pub(in crate::provider_http) trait Count: Sized {
    fn minimum(self, other: Self) -> Self;
    fn tokens(&self) -> Option<f64>;
}

impl Count for u32 {
    fn minimum(self, other: Self) -> Self {
        self.min(other)
    }

    fn tokens(&self) -> Option<f64> {
        Some(f64::from(*self))
    }
}

impl Count for Value {
    fn minimum(self, other: Self) -> Self {
        if other.is_null() {
            self
        } else {
            super::minimum(&self, &other)
        }
    }

    fn tokens(&self) -> Option<f64> {
        self.as_f64()
    }
}

pub(in crate::provider_http) struct Selected<T> {
    pub(in crate::provider_http) window: T,
    pub(in crate::provider_http) default: Option<T>,
    pub(in crate::provider_http) maximum: Option<T>,
    pub(in crate::provider_http) standard: Option<T>,
    pub(in crate::provider_http) warning: bool,
}

impl<T: Count + Clone> Facts<T> {
    pub(in crate::provider_http) fn resolve(
        self,
        policy: Self,
        configured: Self,
        provider: Option<T>,
    ) -> Result<Option<Selected<T>>, Fault> {
        let default = configured.default.or(policy.default).or(self.default);
        let known = policy.maximum.or(self.maximum);
        let maximum = match (known, configured.maximum) {
            (Some(left), Some(right)) => Some(left.minimum(right)),
            (left, right) => left.or(right),
        };
        let standard = configured.standard.or(policy.standard).or(self.standard);
        let window = configured
            .window
            .or(provider)
            .or_else(|| default.clone())
            .or(self.window);
        let effective = valid("contextWindow", &window)?;
        let normal = valid("defaultContextWindow", &default)?;
        let technical = valid("maxContextWindow", &maximum)?;
        let threshold = valid("standardPriceInputTokens", &standard)?;
        if technical.is_some_and(|cap| effective > Some(cap) || normal > Some(cap)) {
            return Err(Fault::range("contextWindow exceeds maxContextWindow"));
        }
        Ok(window.map(|window| Selected {
            window,
            default,
            maximum,
            standard,
            warning: threshold.is_some_and(|limit| effective > Some(limit)),
        }))
    }
}

fn valid<T: Count>(name: &str, field: &Option<T>) -> Result<Option<f64>, Fault> {
    field
        .as_ref()
        .map(|value| {
            value
                .tokens()
                .filter(|n| crate::tool::definition::positive_safe_integer(*n))
                .ok_or_else(|| Fault::type_error(format!("{name} must be a positive safe integer")))
        })
        .transpose()
}
