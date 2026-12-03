const CLAIM: u32 = 0;
const RELEASE: u32 = 1;
const COMPLETE: u32 = 2;
const REOPEN: u32 = 3;
const ANNOTATE: u32 = 4;

const PENDING: u32 = 0;
const CLAIMED: u32 = 1;
const COMPLETED: u32 = 2;

const CURRENT_REVISION: u32 = 1;
const ACTOR_IS_LEAD: u32 = 2;
const ACTOR_OWNS_TASK_OR_UNASSIGNED: u32 = 4;
const READY: u32 = 8;
const COMPLETED_DEPENDENT: u32 = 16;

/// Decide a collaboration-board edit after the host resolves revision,
/// identity and dependency facts from the current snapshot.
#[must_use]
pub fn task_edit(action: u32, status: u32, facts: u32) -> u32 {
    if facts & CURRENT_REVISION == 0 {
        return 1;
    }
    if !matches!(action, CLAIM | ANNOTATE) && facts & (ACTOR_IS_LEAD | ACTOR_OWNS_TASK_OR_UNASSIGNED) == 0 {
        return 2;
    }
    match action {
        COMPLETE if facts & READY == 0 => 3,
        REOPEN if facts & ACTOR_IS_LEAD == 0 => 4,
        REOPEN if facts & COMPLETED_DEPENDENT != 0 => 5,
        CLAIM if status != PENDING => 6,
        RELEASE | COMPLETE if status != CLAIMED => 7,
        REOPEN if status != COMPLETED => 7,
        CLAIM => 8,
        RELEASE => 9,
        COMPLETE => 10,
        REOPEN => 11,
        ANNOTATE => 12,
        _ => 13,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct InvalidTaskGraph;

impl core::fmt::Display for InvalidTaskGraph {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("invalid collaboration task graph")
    }
}

impl core::error::Error for InvalidTaskGraph {}

#[derive(Clone, Copy, PartialEq)]
enum VisitState {
    New,
    Visiting,
    Visited,
}

struct Frame {
    node: usize,
    next: usize,
    end: usize,
}

struct TaskGraph<'a> {
    offsets: &'a [u32],
    blockers: &'a [u32],
}

/// Validate the ordered blocker graph. Offsets start at zero and include a
/// terminal offset. A blocker of `u32::MAX` represents an unknown task.
///
/// A positive result is the cycle's node index plus one. A negative result
/// identifies the missing blocker's edge index as `-(index + 1)`. Zero
/// indicates a valid graph.
pub fn check_task_graph(offsets: &[u32], blockers: &[u32]) -> Result<f64, InvalidTaskGraph> {
    let end = u32::try_from(blockers.len()).map_err(|_| InvalidTaskGraph)?;
    if offsets.first() != Some(&0) || offsets.last() != Some(&end) {
        return Err(InvalidTaskGraph);
    }
    let graph = TaskGraph { offsets, blockers };
    let mut states = vec![VisitState::New; offsets.len() - 1];
    let mut pending = Vec::new();
    for root in 0..states.len() {
        if let Some(issue) = graph.visit(root, &mut states, &mut pending)? {
            return Ok(issue);
        }
    }
    Ok(0.0)
}

impl TaskGraph<'_> {
    fn visit(
        &self,
        root: usize,
        states: &mut [VisitState],
        pending: &mut Vec<Frame>,
    ) -> Result<Option<f64>, InvalidTaskGraph> {
        if states.get(root) == Some(&VisitState::Visited) {
            return Ok(None);
        }
        self.push(root, states, pending)?;
        while let Some(frame) = pending.last_mut() {
            if frame.next == frame.end {
                *states.get_mut(frame.node).ok_or(InvalidTaskGraph)? = VisitState::Visited;
                pending.pop();
                continue;
            }
            let edge = frame.next;
            frame.next += 1;
            let target = *self.blockers.get(edge).ok_or(InvalidTaskGraph)?;
            if target == u32::MAX {
                return Ok(Some(-graph_index(edge)?));
            }
            let node = usize::try_from(target).map_err(|_| InvalidTaskGraph)?;
            match states.get(node).ok_or(InvalidTaskGraph)? {
                VisitState::Visiting => return Ok(Some(f64::from(target) + 1.0)),
                VisitState::New => self.push(node, states, pending)?,
                VisitState::Visited => {}
            }
        }
        Ok(None)
    }

    fn push(&self, node: usize, states: &mut [VisitState], pending: &mut Vec<Frame>) -> Result<(), InvalidTaskGraph> {
        let next = offset(self.offsets, node)?;
        let end = offset(self.offsets, node + 1)?;
        if next > end || end > self.blockers.len() {
            return Err(InvalidTaskGraph);
        }
        *states.get_mut(node).ok_or(InvalidTaskGraph)? = VisitState::Visiting;
        pending.push(Frame { node, next, end });
        Ok(())
    }
}

fn offset(offsets: &[u32], index: usize) -> Result<usize, InvalidTaskGraph> {
    let value = *offsets.get(index).ok_or(InvalidTaskGraph)?;
    usize::try_from(value).map_err(|_| InvalidTaskGraph)
}

fn graph_index(index: usize) -> Result<f64, InvalidTaskGraph> {
    u32::try_from(index)
        .map(|value| f64::from(value) + 1.0)
        .map_err(|_| InvalidTaskGraph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_collaboration_precedence_and_reopen_policy() {
        assert_eq!(task_edit(REOPEN, PENDING, 0), 1);
        assert_eq!(task_edit(COMPLETE, PENDING, CURRENT_REVISION), 2);
        let peer = CURRENT_REVISION | ACTOR_OWNS_TASK_OR_UNASSIGNED;
        assert_eq!(task_edit(COMPLETE, PENDING, peer), 3);
        assert_eq!(task_edit(REOPEN, CLAIMED, peer), 4);
        let lead = CURRENT_REVISION | ACTOR_IS_LEAD;
        assert_eq!(task_edit(REOPEN, CLAIMED, lead | COMPLETED_DEPENDENT), 5);
        assert_eq!(task_edit(CLAIM, CLAIMED, peer), 6);
        assert_eq!(task_edit(RELEASE, PENDING, peer), 7);
        assert_eq!(task_edit(CLAIM, PENDING, CURRENT_REVISION), 8);
        assert_eq!(task_edit(RELEASE, CLAIMED, lead), 9);
        assert_eq!(task_edit(COMPLETE, CLAIMED, peer | READY), 10);
        assert_eq!(task_edit(REOPEN, COMPLETED, lead), 11);
        assert_eq!(task_edit(ANNOTATE, COMPLETED, CURRENT_REVISION), 12);
        assert_eq!(task_edit(100, COMPLETED, lead), 13);
    }

    #[test]
    fn reports_first_cycle_or_missing_blocker_in_traversal_order() {
        let ordered = [2, u32::MAX, 0];
        let missing_first = [u32::MAX, 2, 0];
        let offsets = [0, 2, 2, 3];
        assert!(matches!(check_task_graph(&offsets, &ordered), Ok(1.0)));
        assert!(matches!(check_task_graph(&offsets, &missing_first), Ok(-1.0)));
        assert!(matches!(check_task_graph(&[0, 0, 2], &[0, u32::MAX]), Ok(-2.0)));
    }

    #[test]
    fn handles_shared_predecessors_and_invalid_edges() {
        assert!(matches!(check_task_graph(&[0, 0, 1, 3], &[0, 1, 0]), Ok(0.0)));
        assert!(check_task_graph(&[0], &[0]).is_err());
        assert!(check_task_graph(&[0, 1], &[2]).is_err());
        assert!(check_task_graph(&[0, 2, 1], &[0]).is_err());
    }
}
