//! Exactly-once compact worker result claims and managed progress retries.

use std::collections::BTreeMap;

type OutcomeClaims = BTreeMap<Vec<u16>, f64>;

/// Tracks the latest delivered outcome identity for each recipient and worker.
/// Outcome payloads and the aborted-join requeue remain owned by the host.
#[derive(Debug, Default)]
pub struct TeamResultClaims {
    delivered: BTreeMap<Vec<u16>, OutcomeClaims>,
}

impl TeamResultClaims {
    /// Reserve before rendering or publishing the results so reentrant claims
    /// see the outcome as delivered.
    pub fn claim(&mut self, recipient: &[u16], worker: &[u16], outcome: f64) -> bool {
        if self.is_claimed(recipient, worker, outcome) {
            return false;
        }
        if let Some(claims) = self.delivered.get_mut(recipient) {
            claims.insert(worker.to_vec(), outcome);
        } else {
            self.delivered
                .insert(recipient.to_vec(), BTreeMap::from([(worker.to_vec(), outcome)]));
        }
        true
    }

    #[must_use]
    pub fn is_claimed(&self, recipient: &[u16], worker: &[u16], outcome: f64) -> bool {
        self.delivered.get(recipient).and_then(|claims| claims.get(worker)) == Some(&outcome)
    }

    /// Return a cancelled wait's reservation only if it is still the latest
    /// delivery. An old collector must never release a later outcome.
    pub fn release(&mut self, recipient: &[u16], worker: &[u16], outcome: f64) -> bool {
        let Some(claims) = self.delivered.get_mut(recipient) else {
            return false;
        };
        if claims.get(worker) != Some(&outcome) {
            return false;
        }
        claims.remove(worker);
        if claims.is_empty() {
            self.delivered.remove(recipient);
        }
        true
    }

    pub fn forget_recipient(&mut self, name: &[u16]) {
        self.delivered.remove(name);
    }

    pub fn forget_worker(&mut self, name: &[u16]) {
        self.delivered.retain(|_, claims| {
            claims.remove(name);
            !claims.is_empty()
        });
    }

    pub fn clear(&mut self) {
        self.delivered.clear();
    }
}

/// Decode a bridge address whose first two units hold the recipient length.
#[must_use]
pub fn decode_team_claim_address(words: &[u16]) -> Option<(&[u16], &[u16])> {
    let [high, low, address @ ..] = words else {
        return None;
    };
    let split = (usize::from(*high) << 16) | usize::from(*low);
    address.split_at_checked(split)
}

/// Derive one worker's share of the managed settlement envelope.
#[must_use]
pub fn managed_settlement_budget(message_byte_limit: f64, reports: f64) -> f64 {
    if message_byte_limit.is_nan() {
        return f64::NAN;
    }
    (((message_byte_limit.min(48.0 * 1024.0) - 1024.0) / reports).floor() - 256.0).clamp(256.0, 8192.0)
}

#[derive(Debug)]
pub struct TeamProgressRetry {
    failures: u32,
    limit: u32,
}

impl TeamProgressRetry {
    #[must_use]
    pub const fn new(limit: u32) -> Self {
        Self { failures: 0, limit }
    }

    pub fn failed(&mut self) -> bool {
        self.failures = self.failures.saturating_add(1);
        self.failures >= self.limit
    }

    pub fn delivered(&mut self) {
        self.failures = 0;
    }
}

#[must_use]
pub fn team_progress_delay(interval: f64, elapsed: f64, max_duration: f64) -> f64 {
    let remaining = max_duration - elapsed;
    if remaining.is_nan() || interval.is_nan() {
        return f64::NAN;
    }
    interval.min(remaining).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_idempotently_per_recipient_and_releases_only_exact_latest_outcome() {
        let mut index = TeamResultClaims::default();
        let lead = [0xd800];
        let other = [0xfffd];
        let worker = [42];
        assert_eq!(
            decode_team_claim_address(&[0, 1, lead[0], worker[0]]),
            Some((&lead[..], &worker[..]))
        );
        assert!(decode_team_claim_address(&[0, 2, lead[0]]).is_none());
        assert!(index.claim(&lead, &worker, 1.0));
        assert!(!index.claim(&lead, &worker, 1.0));
        assert!(index.claim(&other, &worker, 1.0));
        assert!(index.claim(&lead, &worker, 2.0));
        assert!(!index.release(&lead, &worker, 1.0));
        assert!(index.is_claimed(&lead, &worker, 2.0));
        assert!(index.release(&lead, &worker, 2.0));
        assert!(index.claim(&lead, &worker, 2.0));
        assert!(index.is_claimed(&other, &worker, 1.0));
        index.forget_recipient(&lead);
        assert!(!index.is_claimed(&lead, &worker, 2.0));
        index.forget_worker(&worker);
        assert!(!index.is_claimed(&other, &worker, 1.0));
        assert!(index.delivered.is_empty());
    }

    #[test]
    fn only_successful_delivery_resets_the_retry_limit_and_the_deadline_bounds_delay() {
        let mut retry = TeamProgressRetry::new(2);
        assert!(!retry.failed());
        retry.delivered();
        assert!(!retry.failed());
        assert!(retry.failed());
        assert_eq!(team_progress_delay(100.0, 96.0, 100.0), 4.0);
        assert_eq!(team_progress_delay(100.0, 101.0, 100.0), 0.0);
        assert_eq!(managed_settlement_budget(48.0 * 1024.0, 8.0), 5760.0);
    }
}
