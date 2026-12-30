use crate::accounting::is_safe_integer;

pub(crate) const THRESHOLD_RATIO: f64 = 0.8;
pub(crate) const RETAIN_RATIO: f64 = 0.2;
pub(crate) const SUMMARY_INPUT_CHARS: u32 = 12_000;
pub(crate) const SUMMARY_REQUEST_CHARS: u32 = 256_000;
pub(crate) const SUMMARY_REQUEST_BYTES: u32 = 33_554_432;
pub(crate) const SUMMARY_RESPONSE_BYTES: u32 = 8_388_608;
pub(crate) const SUMMARY_EVENTS: u32 = 50_000;
pub(crate) const TOOL_RESULT_CHARS: u32 = 24_000;
pub(crate) const SUMMARY_TOKENS: u32 = 4096;
pub(crate) const RETRIES: u32 = 1;
pub(crate) const TEARDOWN_MS: u32 = 30_000;
const UNDEFINED: f64 = f64::NEG_INFINITY;
const NO_DEFAULT: f64 = f64::NAN;
const HOST_VALIDATED: f64 = f64::INFINITY;
const MAX_TIMEOUT: f64 = 2_147_483_647.0;

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Fact {
    HasRetainRatio,
    HasRetainTokens,
    HasProvider,
    HasModel,
    HasSummaryTimeout,
    Auto,
    MaxInputTokens,
    ThresholdRatio,
    RetainRatio,
    RetainTokens,
    Provider,
    Model,
    Effort,
    MaxSummaryTokens,
    CompactionRetries,
    MaxOverflowRetries,
    MaxSummaryInputChars,
    MaxSummaryRequestChars,
    MaxSummaryRequestBytes,
    MaxSummaryResponseBytes,
    MaxSummaryStreamEvents,
    SummaryTimeout,
    TeardownTimeout,
    MaxToolResultChars,
    CompareRatios,
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Error {
    RetainOptions = 1,
    IncompleteProvider,
    ThresholdRatio,
    RetainRatio,
    RatioOrder,
    MaxInputTokens,
    RetainTokens,
    Provider,
    Model,
    Effort,
    MaxSummaryTokens,
    CompactionRetries,
    MaxOverflowRetries,
    MaxSummaryInputChars,
    MaxSummaryRequestChars,
    MaxSummaryRequestBytes,
    MaxSummaryResponseBytes,
    MaxSummaryStreamEvents,
    Timeout,
    MaxToolResultChars,
}

fn ratio(value: f64) -> bool {
    value == HOST_VALIDATED || (value > 0.0 && value < 1.0)
}

fn integer(value: f64, minimum: f64) -> bool {
    value == HOST_VALIDATED || (value >= minimum && is_safe_integer(value))
}

fn timeout(value: f64) -> bool {
    value == HOST_VALIDATED || (integer(value, 1.0) && value <= MAX_TIMEOUT)
}

fn validate_choices<E>(read: &mut impl FnMut(Fact, f64) -> Result<f64, E>) -> Result<Option<Error>, E> {
    if read(Fact::HasRetainRatio, NO_DEFAULT)? == 1.0 && read(Fact::HasRetainTokens, NO_DEFAULT)? == 1.0 {
        return Ok(Some(Error::RetainOptions));
    }
    if read(Fact::HasProvider, NO_DEFAULT)? != read(Fact::HasModel, NO_DEFAULT)? {
        return Ok(Some(Error::IncompleteProvider));
    }
    let threshold = read(Fact::ThresholdRatio, THRESHOLD_RATIO)?;
    if !ratio(threshold) {
        return Ok(Some(Error::ThresholdRatio));
    }
    if read(Fact::HasRetainTokens, NO_DEFAULT)? == 0.0 {
        let retain = read(Fact::RetainRatio, RETAIN_RATIO)?;
        if !ratio(retain) {
            return Ok(Some(Error::RetainRatio));
        }
        if reaches_threshold(&mut *read, retain, threshold)? {
            return Ok(Some(Error::RatioOrder));
        }
    }
    Ok(None)
}

fn reaches_threshold<E>(
    read: &mut impl FnMut(Fact, f64) -> Result<f64, E>,
    retain: f64,
    threshold: f64,
) -> Result<bool, E> {
    if retain == HOST_VALIDATED || threshold == HOST_VALIDATED {
        return Ok(read(Fact::CompareRatios, NO_DEFAULT)? == 1.0);
    }
    Ok(retain >= threshold)
}

fn validate_base<E>(read: &mut impl FnMut(Fact, f64) -> Result<f64, E>) -> Result<Option<Error>, E> {
    read(Fact::Auto, 1.0)?;
    for (fact, minimum, error) in [
        (Fact::MaxInputTokens, 1.0, Error::MaxInputTokens),
        (Fact::RetainTokens, 0.0, Error::RetainTokens),
    ] {
        let value = read(fact, NO_DEFAULT)?;
        if value != UNDEFINED && !integer(value, minimum) {
            return Ok(Some(error));
        }
    }
    for (fact, error) in [
        (Fact::Provider, Error::Provider),
        (Fact::Model, Error::Model),
        (Fact::Effort, Error::Effort),
    ] {
        if read(fact, NO_DEFAULT)? != 0.0 {
            return Ok(Some(error));
        }
    }
    Ok(None)
}

fn validate_counts<E>(read: &mut impl FnMut(Fact, f64) -> Result<f64, E>) -> Result<Option<Error>, E> {
    for (fact, minimum, default, error) in [
        (
            Fact::MaxSummaryTokens,
            1.0,
            f64::from(SUMMARY_TOKENS),
            Error::MaxSummaryTokens,
        ),
        (
            Fact::CompactionRetries,
            0.0,
            f64::from(RETRIES),
            Error::CompactionRetries,
        ),
        (
            Fact::MaxOverflowRetries,
            0.0,
            f64::from(RETRIES),
            Error::MaxOverflowRetries,
        ),
        (
            Fact::MaxSummaryInputChars,
            1.0,
            f64::from(SUMMARY_INPUT_CHARS),
            Error::MaxSummaryInputChars,
        ),
        (
            Fact::MaxSummaryRequestChars,
            1.0,
            f64::from(SUMMARY_REQUEST_CHARS),
            Error::MaxSummaryRequestChars,
        ),
        (
            Fact::MaxSummaryRequestBytes,
            1.0,
            f64::from(SUMMARY_REQUEST_BYTES),
            Error::MaxSummaryRequestBytes,
        ),
        (
            Fact::MaxSummaryResponseBytes,
            1.0,
            f64::from(SUMMARY_RESPONSE_BYTES),
            Error::MaxSummaryResponseBytes,
        ),
        (
            Fact::MaxSummaryStreamEvents,
            1.0,
            f64::from(SUMMARY_EVENTS),
            Error::MaxSummaryStreamEvents,
        ),
    ] {
        if !integer(read(fact, default)?, minimum) {
            return Ok(Some(error));
        }
    }
    Ok(None)
}

/// Request host values in their original order, with one request per observable access.
pub fn validate_compaction_config<E>(mut read: impl FnMut(Fact, f64) -> Result<f64, E>) -> Result<Option<Error>, E> {
    if let Some(error) = validate_choices(&mut read)? {
        return Ok(Some(error));
    }
    if let Some(error) = validate_base(&mut read)? {
        return Ok(Some(error));
    }
    if let Some(error) = validate_counts(&mut read)? {
        return Ok(Some(error));
    }
    if read(Fact::HasSummaryTimeout, NO_DEFAULT)? == 1.0 && !timeout(read(Fact::SummaryTimeout, NO_DEFAULT)?) {
        return Ok(Some(Error::Timeout));
    }
    if !timeout(read(Fact::TeardownTimeout, f64::from(TEARDOWN_MS))?) {
        return Ok(Some(Error::Timeout));
    }
    if !integer(read(Fact::MaxToolResultChars, f64::from(TOOL_RESULT_CHARS))?, 1.0) {
        return Ok(Some(Error::MaxToolResultChars));
    }
    Ok(None)
}

pub fn error_details(error: Error) -> (&'static str, &'static str) {
    let class = match error {
        Error::RetainOptions | Error::IncompleteProvider | Error::Provider | Error::Model | Error::Effort => {
            "TypeError"
        }
        _ => "RangeError",
    };
    let message = match error {
        Error::RetainOptions => "agent compaction retainRatio and retainTokens are mutually exclusive",
        Error::IncompleteProvider => {
            "agent compaction summarizationProvider and summarizationModel must be set together"
        }
        Error::ThresholdRatio => "agent compaction thresholdRatio must be > 0 and < 1",
        Error::RetainRatio => "agent compaction retainRatio must be > 0 and < 1",
        Error::RatioOrder => "agent compaction retainRatio must be lower than thresholdRatio",
        Error::MaxInputTokens => "agent compaction maxInputTokens must be a positive safe integer",
        Error::RetainTokens => "agent compaction retainTokens must be a non-negative safe integer",
        Error::Provider => "agent compaction summarizationProvider must be non-empty",
        Error::Model => "agent compaction summarizationModel must be non-empty",
        Error::Effort => "agent compaction summarizationEffort must be non-empty",
        Error::MaxSummaryTokens => "agent compaction maxSummaryTokens must be a positive safe integer",
        Error::CompactionRetries => "agent compaction compactionRetries must be a non-negative safe integer",
        Error::MaxOverflowRetries => "agent compaction maxOverflowRetries must be a non-negative safe integer",
        Error::MaxSummaryInputChars => "agent compaction maxSummaryInputChars must be a positive safe integer",
        Error::MaxSummaryRequestChars => "agent compaction maxSummaryRequestChars must be a positive safe integer",
        Error::MaxSummaryRequestBytes => "agent compaction maxSummaryRequestBytes must be a positive safe integer",
        Error::MaxSummaryResponseBytes => "agent compaction maxSummaryResponseBytes must be a positive safe integer",
        Error::MaxSummaryStreamEvents => "agent compaction maxSummaryStreamEvents must be a positive safe integer",
        Error::Timeout => "Timeout must be a bounded integer number of milliseconds",
        Error::MaxToolResultChars => "agent compaction maxToolResultChars must be a positive safe integer",
    };
    (class, message)
}

#[cfg(test)]
mod tests {
    use super::{Error, Fact, validate_compaction_config};

    #[test]
    fn compaction_uses_defaults_and_preserves_initial_fact_order() {
        let mut order = Vec::new();
        let result = validate_compaction_config(|fact, default| {
            order.push(fact as u32);
            Ok::<f64, ()>(match fact {
                Fact::HasRetainRatio
                | Fact::HasRetainTokens
                | Fact::HasProvider
                | Fact::HasModel
                | Fact::HasSummaryTimeout
                | Fact::Provider
                | Fact::Model
                | Fact::Effort => 0.0,
                Fact::MaxInputTokens | Fact::RetainTokens => f64::NEG_INFINITY,
                _ => default,
            })
        });
        assert_eq!(result, Ok(None));
        assert!(order.starts_with(&[0, 2, 3, 7, 1, 8, 5, 6, 9]));
        assert!(order.ends_with(&[4, 22, 23]));
    }

    #[test]
    fn short_circuits_conflicts_and_propagates_host_errors() {
        let mut reads = 0;
        assert_eq!(
            validate_compaction_config(|_, _| {
                reads += 1;
                Ok::<_, ()>(1.0)
            }),
            Ok(Some(Error::RetainOptions))
        );
        assert_eq!(reads, 2);
        assert_eq!(validate_compaction_config(|_, _| Err("host error")), Err("host error"));
    }
}
