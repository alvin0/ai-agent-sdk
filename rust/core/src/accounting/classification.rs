//! Disjoint classes for one logical provider bill.
use super::{CounterSum, UsageValidation};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
/// How much of a provider bill is known.
pub enum Coverage {
    /// Complete final counters.
    Complete,
    /// At least one reported counter but no complete final bill.
    Partial,
    /// An estimate is available.
    Estimated,
    /// No reported counters for potentially billed work.
    Missing,
    /// No provider work was dispatched.
    NotApplicable,
}

impl Coverage {
    pub(crate) fn classify(sent: bool, complete: bool, reported: bool, estimated: bool) -> Self {
        if !sent {
            Self::NotApplicable
        } else if complete {
            Self::Complete
        } else if reported {
            Self::Partial
        } else if estimated {
            Self::Estimated
        } else {
            Self::Missing
        }
    }

    pub(crate) fn bucket<T>(self, fields: [&mut T; 5]) -> &mut T {
        let [complete, partial, estimated, missing, not_applicable] = fields;
        match self {
            Self::Complete => complete,
            Self::Partial => partial,
            Self::Estimated => estimated,
            Self::Missing => missing,
            Self::NotApplicable => not_applicable,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Partial => "partial",
            Self::Estimated => "estimated",
            Self::Missing => "missing",
            Self::NotApplicable => "not-applicable",
        }
    }
}

pub(crate) const INVALID: &str = "usage counters must be validated before aggregation";

impl CounterSum {
    pub(crate) fn push(&mut self, validation: UsageValidation) -> Result<(), UsageValidation> {
        if validation.invalid_fields != 0 || validation.invalid_relationships != 0 {
            return Err(validation);
        }
        self.extend(validation);
        Ok(())
    }
}

pub(crate) fn has<E>(mut present: impl FnMut(usize, &'static str) -> Result<bool, E>) -> Result<bool, E> {
    for (index, key) in crate::observation::constants::COUNTER_KEYS.into_iter().enumerate() {
        if present(index, key)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl super::UsageCounters {
    pub(crate) fn has_any(self) -> bool {
        let values = self.values();
        let Ok(present) =
            has(|index, _| Ok::<_, std::convert::Infallible>(values.get(index).is_some_and(Option::is_some)));
        present
    }
}

pub(crate) fn authoritative(exact: bool, input: bool, output: bool) -> bool {
    exact && input && output
}

/// Facts are requested separately to preserve the short circuiting of live provider reports.
pub(crate) trait Attempts {
    type Error;
    fn len(&self) -> usize;
    fn sent(&mut self, index: usize) -> Result<bool, Self::Error>;
    fn reported(&mut self, index: usize) -> Result<bool, Self::Error>;
    fn complete(&mut self, index: usize) -> Result<bool, Self::Error>;
    fn estimated(&mut self) -> Result<bool, Self::Error>;

    fn missing(&mut self) -> Result<u64, Self::Error> {
        let mut missing = 0;
        for index in 0..self.len() {
            if self.sent(index)? && !self.reported(index)? {
                missing += 1
            }
        }
        Ok(missing)
    }

    fn any_dispatched(&mut self) -> Result<bool, Self::Error> {
        for index in 0..self.len() {
            if self.sent(index)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn any_reported(&mut self, sent: Vec<usize>) -> Result<bool, Self::Error> {
        for index in sent {
            if self.reported(index)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn classify(&mut self) -> Result<Coverage, Self::Error> {
        if !self.any_dispatched()? {
            return Ok(Coverage::NotApplicable);
        }
        let mut sent = Vec::new();
        for index in 0..self.len() {
            if self.sent(index)? {
                sent.push(index)
            }
        }
        let mut complete = !sent.is_empty();
        for &index in &sent {
            if !self.complete(index)? {
                complete = false;
                break;
            }
        }
        let reported = !complete && self.any_reported(sent)?;
        Ok(Coverage::classify(
            true,
            complete,
            reported,
            !complete && !reported && self.estimated()?,
        ))
    }
}

pub(crate) fn flag(mask: f64, bit: f64) -> bool {
    (mask / bit).floor() % 2.0 == 1.0
}

pub(crate) fn keys(mask: f64) -> impl Iterator<Item = &'static str> {
    crate::observation::constants::COUNTER_KEYS
        .into_iter()
        .zip([1., 2., 4., 8., 16., 32.])
        .filter_map(move |(key, bit)| flag(mask, bit).then_some(key))
}
