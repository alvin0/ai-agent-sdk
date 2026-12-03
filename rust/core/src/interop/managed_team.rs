use super::managed_worker_state;
use std::collections::BTreeSet;
use std::fmt;

const SETTLED: u32 = 2;
const PENDING: u32 = 4;

/// Require settlement and absence of conflicting follow-up work, reading host
/// facts only when the previously observed facts make them relevant.
pub fn dependencies_ready<E>(count: u32, mut read: impl FnMut(u32, u32) -> Result<u32, E>) -> Result<bool, E> {
    for index in 0..count {
        if managed_worker_state(read(index, 0)?) & SETTLED == 0 {
            return Ok(false);
        }
        if read(index, 1)? != 0 && read(index, 2)? != 0 && read(index, 3)? != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Select a snapshot of ready dependents in roster order before starting any
/// worker, since a start may change later host observations.
pub fn dependent_release_plan<E>(count: u32, mut read: impl FnMut(u32, u32) -> Result<u32, E>) -> Result<Vec<u32>, E> {
    let mut ready = Vec::new();
    for index in 0..count {
        if managed_worker_state(read(index, 0)?) & PENDING != 0
            && read(index, 1)? == 0
            && read(index, 2)? != 0
            && read(index, 3)? != 0
        {
            ready.push(index);
        }
    }
    Ok(ready)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidManagedTeamState;

impl fmt::Display for InvalidManagedTeamState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid managed team policy input or exhausted slots")
    }
}

impl std::error::Error for InvalidManagedTeamState {}

/// Monotonic handles order pending spawn reservations. Removing a reservation
/// immediately drops its entry, including when the head is blocked for capacity.
#[derive(Debug, Default)]
pub struct ManagedSpawnOrder {
    next: u32,
    entries: BTreeSet<u32>,
}

impl ManagedSpawnOrder {
    pub fn enqueue(&mut self) -> Result<u32, InvalidManagedTeamState> {
        let next = self.next.checked_add(1).ok_or(InvalidManagedTeamState)?;
        self.next = next;
        self.entries.insert(next);
        Ok(next)
    }

    pub fn cancel(&mut self, id: u32) -> bool {
        self.entries.remove(&id)
    }

    /// A negative result denotes a full worker roster; zero denotes an empty queue.
    pub fn shift(&mut self, free: f64) -> f64 {
        if free > 0.0 {
            f64::from(self.entries.pop_first().unwrap_or(0))
        } else {
            -1.0
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct CoverageItem {
    status: u32,
    usable: bool,
}

impl CoverageItem {
    fn terminal(self) -> bool {
        (3..=5).contains(&self.status)
    }
}

/// Status and usability by stable host slot. IDs and waiter promises stay host-side.
#[derive(Debug, Default)]
pub struct ManagedBatchState {
    items: Vec<CoverageItem>,
}

impl ManagedBatchState {
    pub fn assign(&mut self, slot: u32) -> Result<(), InvalidManagedTeamState> {
        let index = usize::try_from(slot).map_err(|_| InvalidManagedTeamState)?;
        if index == self.items.len() {
            self.items.push(CoverageItem::default());
            return Ok(());
        }
        *self.get_mut(index)? = CoverageItem::default();
        Ok(())
    }

    pub fn update(&mut self, slot: u32, status: u32, usable: bool) -> Result<bool, InvalidManagedTeamState> {
        if status > 5 {
            return Err(InvalidManagedTeamState);
        }
        let index = usize::try_from(slot).map_err(|_| InvalidManagedTeamState)?;
        let current = self.get_mut(index)?;
        if current.terminal() {
            return Ok(false);
        }
        *current = CoverageItem { status, usable };
        Ok(current.terminal())
    }

    /// Completed usable count, failed and pending counts, then failed, pending
    /// and deficit slots. Each category follows assignment order.
    pub fn view(&self) -> Result<Vec<u32>, InvalidManagedTeamState> {
        let mut completed = 0;
        let mut failed = Vec::new();
        let mut pending = Vec::new();
        let mut deficit = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| InvalidManagedTeamState)?;
            if item.status == 3 && item.usable {
                completed += 1;
            }
            if item.status == 4 {
                failed.push(index);
            }
            if !item.terminal() {
                pending.push(index);
            } else if !item.usable {
                deficit.push(index);
            }
        }
        let failed_count = u32::try_from(failed.len()).map_err(|_| InvalidManagedTeamState)?;
        let pending_count = u32::try_from(pending.len()).map_err(|_| InvalidManagedTeamState)?;
        let mut result = vec![completed, failed_count, pending_count];
        result.extend(failed);
        result.extend(pending);
        result.extend(deficit);
        Ok(result)
    }

    fn get_mut(&mut self, index: usize) -> Result<&mut CoverageItem, InvalidManagedTeamState> {
        self.items.get_mut(index).ok_or(InvalidManagedTeamState)
    }
}

#[cfg(test)]
mod tests {
    use super::{ManagedBatchState, ManagedSpawnOrder, dependencies_ready, dependent_release_plan};

    #[test]
    fn short_circuits_host_reads_and_preserves_original_failure() {
        let mut facts = Vec::new();
        assert_eq!(
            dependencies_ready(4, |index, fact| {
                facts.push((index, fact));
                Ok::<u32, ()>(0)
            }),
            Ok(false)
        );
        assert_eq!(facts, vec![(0, 0)]);
        assert_eq!(
            dependencies_ready(1, |_, fact| match fact {
                0 => Ok(3),
                _ => Err("host fact failed"),
            }),
            Err("host fact failed")
        );
    }

    #[test]
    fn plans_ready_dependents_in_roster_order() {
        let facts = [[0, 0, 1, 1], [0, 1, 1, 1], [1, 0, 1, 1], [0, 0, 1, 1]];
        assert_eq!(
            dependent_release_plan(4, |index, fact| facts
                .get(index as usize)
                .and_then(|row| row.get(fact as usize))
                .copied()
                .ok_or(())),
            Ok(vec![0, 3])
        );
    }

    #[test]
    fn cancelled_reservations_cannot_dispatch_or_consume_capacity() {
        let mut queue = ManagedSpawnOrder::default();
        assert_eq!(queue.enqueue(), Ok(1));
        assert_eq!(queue.enqueue(), Ok(2));
        assert_eq!(queue.enqueue(), Ok(3));
        assert!(queue.cancel(2));
        assert!(!queue.cancel(2));
        assert_eq!(queue.shift(f64::NAN), -1.0);
        assert_eq!(queue.shift(1.0), 1.0);
        assert_eq!(queue.shift(1.0), 3.0);
        assert_eq!(queue.shift(1.0), 0.0);
    }

    #[test]
    fn keeps_terminal_coverage_and_assignment_order() {
        let mut batch = ManagedBatchState::default();
        for slot in 0..4 {
            assert_eq!(batch.assign(slot), Ok(()));
        }
        assert_eq!(batch.update(0, 3, true), Ok(true));
        assert_eq!(batch.update(1, 4, false), Ok(true));
        assert_eq!(batch.update(2, 5, false), Ok(true));
        assert_eq!(batch.update(1, 3, true), Ok(false));
        assert_eq!(batch.view(), Ok(vec![1, 1, 1, 1, 3, 1, 2]));
        assert_eq!(batch.assign(1), Ok(()));
        assert_eq!(batch.view(), Ok(vec![1, 0, 2, 1, 3, 2]));
    }
}
