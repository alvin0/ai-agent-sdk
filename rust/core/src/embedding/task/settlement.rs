//! One admitted embedding batch. Cache writes are strictly sequential for
//! this ticket, while sibling batches can complete in any order.
use crate::run_engine::host_executor::{HostAction, HostOperation};

pub(super) enum Effect<P> {
    Dispatch(P),
    Write { batch: u32, position: usize },
    End { batch: u32 },
}

pub(super) enum Receipt<R, E> {
    Start,
    Settled(R),
    Acknowledged,
    Failed(E),
}

enum Phase<P, R> {
    Admitted(P),
    InFlight,
    Writing(R, std::ops::Range<usize>),
    Closing(R),
    Done,
}

pub(super) struct Batch<P, R, E> {
    phase: Phase<P, R>,
    ordinal: u32,
    writes: Option<fn(&R) -> usize>,
    invalid: fn() -> E,
}

impl<P, R, E> Batch<P, R, E> {
    pub(super) fn new(plan: P, ordinal: u32, writes: Option<fn(&R) -> usize>, invalid: fn() -> E) -> Self {
        Self {
            phase: Phase::Admitted(plan),
            ordinal,
            writes,
            invalid,
        }
    }
}

impl<P, R, E> HostOperation for Batch<P, R, E> {
    type Effect = Effect<P>;
    type Receipt = Receipt<R, E>;
    type Output = (u32, R);
    type Error = E;

    fn resume(&mut self, receipt: Receipt<R, E>) -> HostAction<Effect<P>, (u32, R), E> {
        use HostAction::{Effect as Issue, Finish, Throw};
        let batch = self.ordinal;
        let (result, mut positions) = match (std::mem::replace(&mut self.phase, Phase::Done), receipt) {
            (Phase::Admitted(plan), Receipt::Start) => {
                self.phase = Phase::InFlight;
                return Issue(Effect::Dispatch(plan));
            }
            (Phase::InFlight, Receipt::Settled(result)) => {
                let Some(count) = self.writes else {
                    return Finish((batch, result));
                };
                let range = 0..count(&result);
                (result, range)
            }
            (Phase::Writing(result, range), Receipt::Acknowledged) => (result, range),
            (Phase::Closing(result), Receipt::Acknowledged) => return Finish((batch, result)),
            (Phase::InFlight | Phase::Writing(..) | Phase::Closing(_), Receipt::Failed(error)) => return Throw(error),
            _ => return Throw((self.invalid)()),
        };
        if let Some(position) = positions.next() {
            self.phase = Phase::Writing(result, positions);
            Issue(Effect::Write { batch, position })
        } else {
            self.phase = Phase::Closing(result);
            Issue(Effect::End { batch })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HostAction::{Effect as Issue, Finish, Throw};

    #[test]
    fn cache_closes_only_after_the_last_write() {
        let mut batch = Batch::new("plan", 7, Some(|n: &usize| *n), || "invalid");
        assert!(matches!(batch.resume(Receipt::Start), Issue(Effect::Dispatch("plan"))));
        assert!(matches!(
            batch.resume(Receipt::Settled(2)),
            Issue(Effect::Write { batch: 7, position: 0 })
        ));
        assert!(matches!(
            batch.resume(Receipt::Acknowledged),
            Issue(Effect::Write { batch: 7, position: 1 })
        ));
        assert!(matches!(
            batch.resume(Receipt::Acknowledged),
            Issue(Effect::End { batch: 7 })
        ));
        assert!(matches!(batch.resume(Receipt::Acknowledged), Finish((7, 2))));
        assert!(matches!(batch.resume(Receipt::Acknowledged), Throw("invalid")));
    }

    #[test]
    fn failed_write_never_emits_success() {
        let mut batch = Batch::new((), 0, Some(|_: &()| 2), || "invalid");
        batch.resume(Receipt::Start);
        batch.resume(Receipt::Settled(()));
        assert!(matches!(batch.resume(Receipt::Failed("store")), Throw("store")));
        assert!(matches!(batch.resume(Receipt::Acknowledged), Throw("invalid")));
    }

    #[test]
    fn uncached_result_is_already_closed() {
        let mut batch = Batch::new((), 4, None, || "invalid");
        batch.resume(Receipt::Start);
        assert!(matches!(batch.resume(Receipt::Settled(9)), Finish((4, 9))));
    }
}
