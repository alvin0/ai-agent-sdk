//! Keep accepted worker inputs in order until their own activation can consume them.
use super::{Generation, MemberId};
use std::collections::{BTreeMap, VecDeque};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    Capacity { limit: usize },
    Exhausted,
    Stale,
}

pub(super) struct InputQueue<Task> {
    limit: usize,
    outstanding: usize,
    next_ticket: u64,
    members: BTreeMap<MemberId, Chain<Task>>,
    ready: BTreeMap<u64, MemberId>,
}

struct Chain<Task> {
    active: Option<(Generation, bool)>,
    last: Option<Generation>,
    audit_count: usize,
    audit_bytes: u64,
    tasks: VecDeque<Job<Task>>,
}

struct Job<Task> {
    /// The number of host messages that this task holds, and their size.
    audit: Option<(usize, u64)>,
    generation: Generation,
    ticket: u64,
    input: Task,
}

impl<Task> Default for Chain<Task> {
    fn default() -> Self {
        Self {
            active: None,
            last: None,
            audit_count: 0,
            audit_bytes: 0,
            tasks: VecDeque::new(),
        }
    }
}

impl<Task> InputQueue<Task> {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            outstanding: 0,
            next_ticket: 0,
            members: BTreeMap::new(),
            ready: BTreeMap::new(),
        }
    }

    /// The number of accepted inputs, when there is no room for another one.
    pub(super) fn full(&self) -> Option<usize> {
        (self.outstanding >= self.limit).then_some(self.outstanding)
    }

    pub(super) fn check_replacement(&self, member: MemberId, current: Generation) -> Result<(), Fault> {
        let chain = self.members.get(&member);
        let prior = chain
            .and_then(|chain| chain.last)
            .map_or(current, |last| last.max(current));
        if self.outstanding >= self.limit {
            return Err(Fault::Capacity { limit: self.limit });
        }
        if self.next_ticket == u64::MAX || prior.checked_next().is_none() {
            return Err(Fault::Exhausted);
        }
        Ok(())
    }

    pub(super) fn accept(
        &mut self,
        (member, current, available): (MemberId, Generation, bool),
        input: Task,
    ) -> Result<Generation, Fault> {
        if self.outstanding == self.limit {
            return Err(Fault::Capacity { limit: self.limit });
        }
        self.admit((member, current, available), input, None)
    }

    pub(super) fn accept_host(
        &mut self,
        slot: (MemberId, Generation, bool),
        input: Task,
        bytes: u64,
    ) -> Result<Generation, Fault> {
        self.admit(slot, input, Some(bytes))
    }

    /// The last task of a member, when it holds host messages and has not started. One run reads them all.
    pub(super) fn join_host(&mut self, member: MemberId, bytes: u64) -> Option<&mut Task> {
        let chain = self.members.get_mut(&member)?;
        let job = chain.tasks.back_mut()?;
        let (count, size) = job.audit.as_mut()?;
        *count += 1;
        *size += bytes;
        chain.audit_count += 1;
        chain.audit_bytes += bytes;
        Some(&mut job.input)
    }

    pub(super) fn audit_reservations(&self, member: MemberId) -> (usize, u64) {
        self.members
            .get(&member)
            .map_or((0, 0), |chain| (chain.audit_count, chain.audit_bytes))
    }

    fn admit(
        &mut self,
        (member, current, available): (MemberId, Generation, bool),
        input: Task,
        audit_bytes: Option<u64>,
    ) -> Result<Generation, Fault> {
        let chain = self.members.entry(member).or_default();
        let prior = chain.last.map_or(current, |reserved| reserved.max(current));
        let generation = prior.checked_next().ok_or(Fault::Exhausted)?;
        let ticket = self.next_ticket;
        self.next_ticket = ticket.checked_add(1).ok_or(Fault::Exhausted)?;
        if available && chain.active.is_none() && chain.tasks.is_empty() {
            self.ready.insert(ticket, member);
        }
        chain.last = Some(generation);
        chain.tasks.push_back(Job {
            audit: audit_bytes.map(|bytes| (1, bytes)),
            generation,
            ticket,
            input,
        });
        if let Some(bytes) = audit_bytes {
            chain.audit_count += 1;
            chain.audit_bytes += bytes;
        } else {
            self.outstanding += 1;
        }
        Ok(generation)
    }

    pub(super) fn generations(&self, member: MemberId) -> impl Iterator<Item = Generation> + '_ {
        self.members
            .get(&member)
            .into_iter()
            .flat_map(|chain| chain.tasks.iter().map(|job| job.generation))
    }

    pub(super) fn queued(&self, member: MemberId) -> bool {
        self.generations(member).next().is_some()
    }

    pub(super) fn available(&mut self, member: MemberId) {
        if let Some(chain) = self.members.get(&member)
            && chain.active.is_none()
            && let Some(first) = chain.tasks.front()
        {
            self.ready.insert(first.ticket, member);
        }
    }

    pub(super) fn candidates(&self) -> impl Iterator<Item = MemberId> + '_ {
        self.ready.values().copied()
    }

    pub(super) fn next(&self, member: MemberId) -> Option<(Generation, &Task)> {
        let chain = self.members.get(&member)?;
        if chain.active.is_some() {
            return None;
        }
        chain.tasks.front().map(|job| (job.generation, &job.input))
    }

    pub(super) fn start(&mut self, member: MemberId, generation: Generation) -> Result<Task, Fault> {
        let chain = self.members.get_mut(&member).ok_or(Fault::Stale)?;
        if chain.active.is_some() || !chain.tasks.front().is_some_and(|job| job.generation == generation) {
            return Err(Fault::Stale);
        }
        let job = chain.tasks.pop_front().ok_or(Fault::Stale)?;
        self.ready.remove(&job.ticket);
        if let Some((count, bytes)) = job.audit {
            chain.audit_count -= count;
            chain.audit_bytes -= bytes;
        }
        chain.active = Some((generation, job.audit.is_none()));
        Ok(job.input)
    }

    pub(super) fn settle(&mut self, member: MemberId, generation: Generation) -> bool {
        let Some(chain) = self.members.get_mut(&member) else {
            return false;
        };
        let Some((_, counted)) = chain.active.filter(|(active, _)| *active == generation) else {
            return false;
        };
        self.outstanding -= usize::from(counted);
        chain.active = None;
        if let Some(job) = chain.tasks.front() {
            self.ready.insert(job.ticket, member);
        }
        true
    }

    pub(super) fn expire(&mut self, member: MemberId, generation: Generation) -> bool {
        let Some(chain) = self.members.get_mut(&member) else {
            return false;
        };
        let Some(index) = chain
            .tasks
            .iter()
            .position(|job| job.generation == generation && job.audit.is_none())
        else {
            return false;
        };
        let Some(job) = chain.tasks.remove(index) else {
            return false;
        };
        self.outstanding -= 1;
        if self.ready.remove(&job.ticket).is_some() {
            self.available(member);
        }
        true
    }

    pub(super) fn cancel_queued(&mut self, member: MemberId) -> Vec<Generation> {
        let Some(chain) = self.members.get_mut(&member) else {
            return Vec::new();
        };
        if let Some(job) = chain.tasks.front() {
            self.ready.remove(&job.ticket);
        }
        self.outstanding -= chain.tasks.iter().filter(|job| job.audit.is_none()).count();
        chain.audit_count = 0;
        chain.audit_bytes = 0;
        chain.tasks.drain(..).map(|job| job.generation).collect()
    }

    pub(super) fn remove(&mut self, member: MemberId) {
        drop(self.cancel_queued(member));
        if self
            .members
            .remove(&member)
            .and_then(|chain| chain.active)
            .is_some_and(|(_, counted)| counted)
        {
            self.outstanding -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, Generation, InputQueue, MemberId};

    #[test]
    fn a_chained_task_does_not_share_the_active_workers_generation() -> Result<(), Fault> {
        let mut queue = InputQueue::new(3);
        let a = MemberId(1);
        let b = MemberId(2);
        let zero = Generation::default();
        let first = queue.accept((a, zero, false), "first")?;
        let second = queue.accept((a, zero, false), "second")?;
        let _other = queue.accept((b, zero, true), "other")?;
        assert_eq!(
            queue.accept((b, zero, true), "overflow"),
            Err(Fault::Capacity { limit: 3 })
        );
        assert_eq!(queue.generations(a).collect::<Vec<_>>(), [first, second]);
        assert_eq!(queue.candidates().collect::<Vec<_>>(), [b]);
        queue.available(a);
        assert_eq!(queue.candidates().collect::<Vec<_>>(), [a, b]);
        assert_eq!(queue.next(a), Some((first, &"first")));
        assert_eq!(queue.start(a, second), Err(Fault::Stale));
        assert_eq!(queue.start(a, first), Ok("first"));
        assert_eq!(queue.next(a), None);
        assert_eq!(queue.candidates().collect::<Vec<_>>(), [b]);
        assert!(!queue.settle(a, second));
        assert!(queue.settle(a, first));
        assert_eq!(queue.candidates().collect::<Vec<_>>(), [a, b]);
        Ok(())
    }

    #[test]
    fn replacing_pending_work_preserves_monotonic_generation_and_fifo_order() -> Result<(), Fault> {
        let mut queue = InputQueue::new(3);
        let a = MemberId(1);
        let b = MemberId(2);
        let zero = Generation::default();
        let first = queue.accept((a, zero, true), "first")?;
        let second = queue.accept((a, zero, true), "second")?;
        let other = queue.accept((b, zero, true), "other")?;
        assert_eq!(queue.start(a, first), Ok("first"));
        assert!(queue.settle(a, first));
        assert_eq!(queue.cancel_queued(a), [second]);
        assert!(queue.generations(a).next().is_none());
        let replacement = queue.accept((a, first, true), "replacement")?;
        assert!(replacement > second);
        assert_eq!(queue.start(a, second), Err(Fault::Stale));
        assert_eq!(queue.candidates().collect::<Vec<_>>(), [b, a]);
        assert_eq!(queue.start(b, other), Ok("other"));
        queue.remove(b);
        assert!(!queue.settle(b, other));
        Ok(())
    }
}
