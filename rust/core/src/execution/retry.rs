use super::policy::{InvalidTurnFacts, bits_from_host};
use std::{error::Error, fmt};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum RetryAdmission {
    Aborted = 0,
    GiveUp = 1,
    Retry = 2,
}

#[derive(Clone, Copy, Debug)]
pub struct RetryFacts {
    pub aborted: bool,
    pub always: bool,
    pub allowed_code: bool,
    pub retries: f64,
    pub max_retries: f64,
}

impl RetryFacts {
    pub fn admission(self) -> RetryAdmission {
        if self.aborted {
            RetryAdmission::Aborted
        } else if self.always || (self.allowed_code && self.retries < self.max_retries) {
            RetryAdmission::Retry
        } else {
            RetryAdmission::GiveUp
        }
    }
}

/// Options, signal and allow-list membership are reduced to scalar host facts.
pub fn retry_admission(flags: f64, retries: f64, max_retries: f64) -> Result<RetryAdmission, InvalidTurnFacts> {
    let bits = bits_from_host(flags, 7)?;
    Ok(RetryFacts {
        aborted: bits & 1 != 0,
        always: bits & 2 != 0,
        allowed_code: bits & 4 != 0,
        retries,
        max_retries,
    }
    .admission())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProviderRetryDelay {
    Local,
    GiveUp,
    Requested(f64),
}

pub fn provider_retry_delay(always: bool, requested: f64, max_delay: f64) -> ProviderRetryDelay {
    let Ok(delay) = provider_delay_with(
        requested,
        || Ok::<_, std::convert::Infallible>(max_delay),
        || Ok(always),
    );
    delay
}

/// Ask for the ceiling only on a positive suggestion and consult the mode only above it.
pub(crate) fn provider_delay_with<E>(
    requested: f64,
    maximum: impl FnOnce() -> Result<f64, E>,
    always: impl FnOnce() -> Result<bool, E>,
) -> Result<ProviderRetryDelay, E> {
    Ok(if !requested.is_finite() || requested <= 0.0 {
        ProviderRetryDelay::Local
    } else if requested <= maximum()? {
        ProviderRetryDelay::Requested(requested)
    } else if always()? {
        ProviderRetryDelay::Local
    } else {
        ProviderRetryDelay::GiveUp
    })
}

/// Positive values are provider delays, zero requests local jitter, and -1
/// refuses an excessive provider delay under the bounded policy.
pub fn retry_delay_plan(always: bool, requested: f64, max_delay: f64) -> f64 {
    match provider_retry_delay(always, requested, max_delay) {
        ProviderRetryDelay::Local => 0.0,
        ProviderRetryDelay::GiveUp => -1.0,
        ProviderRetryDelay::Requested(delay) => delay,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidRetryBackoff {
    WrongFieldCount,
    FractionalExponent,
}

impl fmt::Display for InvalidRetryBackoff {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongFieldCount => formatter.write_str("retry backoff requires five numeric fields"),
            Self::FractionalExponent => formatter.write_str("retry backoff requires an integer exponent"),
        }
    }
}

impl Error for InvalidRetryBackoff {}

#[derive(Clone, Copy, Debug)]
pub struct RetryBackoff {
    pub initial_delay: f64,
    pub max_delay: f64,
    pub jitter_ratio: f64,
}

impl RetryBackoff {
    /// Compute the bounded delay from an already-sampled jitter value.
    /// Fractional exponents are delegated to the JavaScript host, whose
    /// exponentiation may use a different implementation from the platform's.
    pub fn delay(self, attempt: f64, random: f64) -> Result<f64, InvalidRetryBackoff> {
        let exponential = js_min(self.initial_delay * retry_power(attempt)?, self.max_delay);
        let jitter = 1.0 - self.jitter_ratio + 2.0 * self.jitter_ratio * random;
        Ok(js_min(exponential * jitter, self.max_delay))
    }
}

pub(crate) fn retry_power(attempt: f64) -> Result<f64, InvalidRetryBackoff> {
    let exponent = (attempt - 1.0).clamp(0.0, 1024.0);
    if exponent.is_nan() {
        return Ok(f64::NAN);
    }
    if exponent == 1024.0 {
        return Ok(f64::INFINITY);
    }
    if exponent.fract() != 0.0 {
        return Err(InvalidRetryBackoff::FractionalExponent);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamping and the fractional check leave a finite integer in the exponent range"
    )]
    let biased_exponent = (exponent + 1023.0) as u64;
    Ok(f64::from_bits(biased_exponent << 52))
}

pub(crate) fn js_min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else if left < right || (left == right && left.is_sign_negative()) {
        left
    } else {
        right
    }
}

/// Packed host fields carry initial delay, maximum delay, jitter ratio, retry
/// number, and the one random sample drawn for this local retry.
pub fn retry_backoff_delay(values: &[f64]) -> Result<f64, InvalidRetryBackoff> {
    let &[initial_delay, max_delay, jitter_ratio, attempt, random] = values else {
        return Err(InvalidRetryBackoff::WrongFieldCount);
    };
    RetryBackoff {
        initial_delay,
        max_delay,
        jitter_ratio,
    }
    .delay(attempt, random)
}

#[cfg(test)]
mod tests {
    use super::{InvalidRetryBackoff, RetryAdmission, retry_admission, retry_backoff_delay, retry_delay_plan};

    #[test]
    fn bounds_and_aborts_take_priority_over_retries() {
        assert_eq!(retry_admission(7.0, 0.0, 5.0), Ok(RetryAdmission::Aborted));
        assert_eq!(retry_admission(0.0, 0.0, 5.0), Ok(RetryAdmission::GiveUp));
        assert_eq!(retry_admission(4.0, 5.0, 5.0), Ok(RetryAdmission::GiveUp));
        assert_eq!(retry_admission(4.0, 4.0, 5.0), Ok(RetryAdmission::Retry));
        assert_eq!(retry_admission(2.0, 5.0, 0.0), Ok(RetryAdmission::Retry));
    }

    #[test]
    fn provider_delay_can_override_or_refuse_local_backoff() {
        assert_eq!(retry_delay_plan(false, 10.0, 10.0), 10.0);
        assert_eq!(retry_delay_plan(false, 11.0, 10.0), -1.0);
        assert_eq!(retry_delay_plan(true, 11.0, 10.0), 0.0);
        for delay in [f64::INFINITY, f64::NAN, 0.0, -2.0] {
            assert_eq!(retry_delay_plan(false, delay, 10.0), 0.0);
        }
    }

    #[test]
    fn jitter_preserves_javascript_number_semantics() -> Result<(), InvalidRetryBackoff> {
        let delay = |attempt, sample| retry_backoff_delay(&[100.0, 1_000.0, 0.5, attempt, sample]);
        assert_eq!(delay(1.0, 0.0)?, 50.0);
        assert_eq!(delay(3.0, 0.5)?, 400.0);
        assert_eq!(delay(f64::INFINITY, 1.0)?, 1_000.0);
        assert!(delay(f64::NAN, 0.5)?.is_nan());
        assert!(delay(2.0, f64::NAN)?.is_nan());
        assert_eq!(delay(2.5, 0.5), Err(InvalidRetryBackoff::FractionalExponent));
        let negative_zero = retry_backoff_delay(&[0.0, 10.0, 0.5, 1.0, -1.0])?;
        assert_eq!(negative_zero.to_bits(), (-0.0f64).to_bits());
        Ok(())
    }
}
