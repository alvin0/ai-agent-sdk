//! Settle independent calls without folding their retry bills into reported counters.
use crate::accounting::{
    UsageCounterTotal, UsageCounters,
    budget::{self, AttemptDispatch, Attempts},
};

/// A source supplies one column at a time so callers can observe property reads in order.
pub(crate) trait Evidence {
    type Error;
    fn totals(&mut self, estimates: bool) -> Result<Option<UsageCounterTotal>, Self::Error>;
    fn charges(&mut self, cost: &mut Charges) -> Result<(), Self::Error>;
    fn exact(&mut self) -> Result<bool, Self::Error>;
}

#[derive(Default)]
pub(crate) struct Charges {
    total: Option<f64>,
    warnings: Vec<&'static str>,
}

impl Charges {
    fn unpack(&mut self, total: UsageCounterTotal) -> UsageCounters {
        self.aggregation(total.overflow);
        total.counters
    }

    pub(crate) fn aggregation(&mut self, overflow: bool) {
        if overflow {
            self.warnings.push("usage aggregation");
        }
    }

    pub(crate) fn finish(self) -> (Option<f64>, Vec<&'static str>) {
        (self.total, self.warnings)
    }

    pub(crate) fn record(
        &mut self,
        logical: Option<f64>,
        attempts: impl Iterator<Item = (AttemptDispatch, Option<f64>)>,
    ) {
        let mut cost = Attempts::default();
        for (dispatch, amount) in attempts {
            if cost.include(dispatch, amount) {
                self.warnings.push("attempt usage budget");
            }
        }
        if budget::accumulate(&mut self.total, cost.charge(logical)) {
            self.warnings.push("usage budget");
        }
    }
}

pub(crate) struct Summary {
    pub reported: UsageCounters,
    pub estimated: Option<UsageCounters>,
    pub budget: Option<f64>,
    pub authoritative: bool,
    pub warnings: Vec<&'static str>,
}

pub(crate) fn summarize<S: Evidence>(source: &mut S, empty: bool) -> Result<Summary, S::Error> {
    if empty {
        return Ok(Summary {
            reported: UsageCounters {
                input_tokens: Some(0.),
                output_tokens: Some(0.),
                total_tokens: Some(0.),
                ..Default::default()
            },
            estimated: None,
            budget: None,
            authoritative: true,
            warnings: Vec::new(),
        });
    }
    let mut charges = Charges::default();
    let reported = source
        .totals(false)?
        .map(|total| charges.unpack(total))
        .unwrap_or_default();
    let estimated = source.totals(true)?.map(|total| charges.unpack(total));
    source.charges(&mut charges)?;
    Ok(Summary {
        reported,
        estimated,
        budget: charges.total,
        authoritative: source.exact()? && charges.warnings.is_empty(),
        warnings: charges.warnings,
    })
}
