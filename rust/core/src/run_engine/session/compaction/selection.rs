//! Select the summary generation ceiling after the provider metadata effect.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SummaryLimits<T = f64> {
    requested: T,
    output: Option<T>,
    context: Option<T>,
}

impl<T> SummaryLimits<T>
where
    T: Copy + PartialOrd + From<u8> + std::ops::Sub<Output = T>,
{
    pub(super) fn new(requested: T, output: Option<T>, context: Option<T>) -> Self {
        Self {
            requested,
            output,
            context,
        }
    }

    pub(super) fn maximum(&self) -> T {
        crate::memory::summary_policy::maximum(self.requested, self.output, self.context)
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
