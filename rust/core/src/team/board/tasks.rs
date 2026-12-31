//! Owned collaboration task views. Reading a view never acquires the board's write reservation.
use super::{Board, ready};
use serde::Serialize;

/// A point-in-time snapshot in creation order.
#[derive(Clone, Debug, Serialize)]
pub struct CollaborationBoardSnapshot {
    /// All task states, including completed tasks.
    pub tasks: Vec<Task>,
}

/// Task with readiness computed at read time.
#[derive(Clone, Debug, Serialize)]
pub struct CollaborationTaskView {
    /// The immutable snapshot of this revision.
    #[serde(flatten)]
    pub task: Task,
    /// All prerequisites have completed.
    pub ready: bool,
}

impl std::ops::Deref for CollaborationTaskView {
    type Target = Task;
    fn deref(&self) -> &Task {
        &self.task
    }
}

impl Board {
    pub(crate) fn snapshot(&self) -> CollaborationBoardSnapshot {
        CollaborationBoardSnapshot {
            tasks: self.tasks.clone(),
        }
    }
    pub(crate) fn tasks(&self, filter: &TaskFilter) -> Vec<CollaborationTaskView> {
        self.tasks
            .iter()
            .filter(|task| {
                filter.status.is_none_or(|s| task.status == s)
                    && filter.ids.as_ref().is_none_or(|ids| ids.contains(&task.id))
            })
            .map(|task| CollaborationTaskView {
                task: task.clone(),
                ready: ready(task, &self.tasks),
            })
            .collect()
    }
}

/// Select matching tasks in creation order. Includes every task by default.
#[derive(Clone, Debug, Default)]
pub struct TaskFilter {
    /// Select only the given ids. An empty selection returns nothing.
    pub ids: Option<Vec<String>>,
    /// Restrict to a status. Unset by default.
    pub status: Option<Status>,
}

/// A pending task with a stable id. Initially has no notes or dependencies.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCollaborationTask {
    id: String,
    title: String,
    blocked_by: Vec<String>,
    notes: String,
}
impl CreateCollaborationTask {
    /// Create an unassigned task with no prerequisites.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            blocked_by: vec![],
            notes: String::new(),
        }
    }
    /// Require all these existing task ids to complete first.
    pub fn blocked_by(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.blocked_by = ids.into_iter().map(Into::into).collect();
        self
    }
    /// Set the shared scratchpad.
    pub fn notes(mut self, text: impl Into<String>) -> Self {
        self.notes = text.into();
        self
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Claim,
    Release,
    Complete,
    Reopen,
    Annotate,
}

/// A single edit checked against the revision observed by the caller.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCollaborationTask {
    id: String,
    expected_revision: u64,
    action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
}
impl UpdateCollaborationTask {
    fn edit(id: impl Into<String>, expected_revision: u64, action: Action) -> Self {
        Self {
            id: id.into(),
            expected_revision,
            action,
            result: None,
            notes: None,
        }
    }
    /// Take ownership of a pending task.
    pub fn claim(id: impl Into<String>, revision: u64) -> Self {
        Self::edit(id, revision, Action::Claim)
    }
    /// Release this task for another worker.
    pub fn release(id: impl Into<String>, revision: u64) -> Self {
        Self::edit(id, revision, Action::Release)
    }
    /// Complete a task with the given result. An empty result is permitted.
    pub fn complete(id: impl Into<String>, revision: u64, result: impl Into<String>) -> Self {
        Self {
            result: Some(result.into()),
            ..Self::edit(id, revision, Action::Complete)
        }
    }
    /// Reopen a completed task, clearing its owner and result.
    pub fn reopen(id: impl Into<String>, revision: u64) -> Self {
        Self::edit(id, revision, Action::Reopen)
    }
    /// Change only the task's notes.
    pub fn annotate(id: impl Into<String>, revision: u64, notes: impl Into<String>) -> Self {
        Self::edit(id, revision, Action::Annotate).notes(notes)
    }
    /// Replace notes along with this edit. By default the current notes are preserved.
    pub fn notes(mut self, text: impl Into<String>) -> Self {
        self.notes = Some(text.into());
        self
    }
}

/// A single revision, never a live reference to the board.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// Stable team-local identifier.
    pub id: String,
    /// Revision to supply on update. Starts at one.
    pub revision: u64,
    /// Original objective.
    pub title: String,
    /// Initially pending.
    pub status: Status,
    /// Prerequisite task ids. Empty by default.
    pub blocked_by: Vec<String>,
    /// Shared notes. Empty by default.
    pub notes: String,
    /// Completion result. Empty until supplied.
    pub result: String,
    /// Claiming member. Absent before claim or after release.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// Task progress. New tasks are pending.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Available for a claim.
    Pending,
    /// Owned by a member.
    Claimed,
    /// Finished until explicitly reopened.
    Completed,
}
