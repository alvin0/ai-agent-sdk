//! Select the summary generation ceiling after the provider metadata effect.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SummaryLimits {
    requested: f64,
    output: Option<f64>,
    context: Option<f64>,
}

impl SummaryLimits {
    pub(super) fn new(requested: f64, output: Option<f64>, context: Option<f64>) -> Self {
        Self {
            requested,
            output,
            context,
        }
    }

    pub(super) fn maximum(&self) -> f64 {
        let available = self.context.map_or(f64::INFINITY, |context| (context - 1.0).max(1.0));
        self.requested.min(self.output.unwrap_or(f64::INFINITY)).min(available)
    }
}

#[cfg(test)]
mod tests {
    use super::SummaryLimits;

    #[test]
    fn summary_reserves_one_context_token() {
        for (context, output, limit) in [
            (None, None, 256.0),
            (None, Some(64.0), 64.0),
            (Some(17.0), Some(64.0), 16.0),
            (Some(1.0), None, 1.0),
        ] {
            assert_eq!(
                SummaryLimits {
                    requested: 256.0,
                    context,
                    output
                }
                .maximum(),
                limit
            );
        }
    }
}
