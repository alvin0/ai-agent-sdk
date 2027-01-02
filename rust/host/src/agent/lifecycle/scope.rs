//! A parent session lends its callbacks and identity to a direct call. Each call owns its pending work.
use super::{Inbox, Lifecycle, Registration};
use crate::{Session, SessionBuilder, core::run_engine::agent::DirectEntry};
use std::sync::{Arc, Weak};

// Each event list numbers its own callback slots. The session owns pending tasks across direct calls.
#[derive(Default)]
pub(super) struct Replies {
    agent: Inbox,
    turn: Inbox,
}

impl Replies {
    fn get(&self, entry: DirectEntry) -> &Inbox {
        match entry {
            DirectEntry::Agent => &self.agent,
            DirectEntry::Turn => &self.turn,
        }
    }
}

pub(super) struct Owner {
    replies: Option<Weak<Replies>>,
    entry: DirectEntry,
    pub(super) conversation_id: Option<String>,
}

/// Session lifecycle bindings for a direct turn or agent run. Clones retain no live session or journal.
#[derive(Clone)]
pub struct LifecycleScope {
    entries: Arc<[Arc<Registration>]>,
    replies: Option<Weak<Replies>>,
    conversation_id: Option<String>,
}

impl Session {
    /// Borrow the current handler registrations and conversation identity for independent runs.
    /// Starting and ending the lifecycle remain the responsibility of this session.
    pub fn lifecycle_scope(&self) -> LifecycleScope {
        let lifecycle = &self.resources.handlers.lifecycle;
        let replies = lifecycle.pending.as_ref().map(|_| {
            let mut generation = lifecycle.borrowed.lock().unwrap_or_else(|e| e.into_inner());
            Arc::downgrade(generation.get_or_insert_with(Default::default))
        });
        LifecycleScope {
            entries: lifecycle.entries.clone().into(),
            replies,
            conversation_id: self.conversation_id().map(str::to_owned),
        }
    }
}

impl SessionBuilder {
    /// Attach an existing lifecycle to a direct call. Without a scope, direct agents run their own hooks.
    /// The owner keeps background replies until the next direct call of the same kind or session close.
    /// Foreground cancellation and deadlines are local to each run.
    pub fn lifecycle_scope(mut self, scope: LifecycleScope) -> Self {
        self.handlers.lifecycle.attached = Some(scope);
        self
    }
}

impl Lifecycle {
    pub(in crate::agent) fn for_direct(&mut self, entry: DirectEntry) {
        let Some(scope) = self.attached.take() else { return };
        self.entries.clear();
        self.pending = None;
        for registration in scope.entries.iter().filter(|r| r.hook.attached(entry)) {
            self.add(registration.clone());
        }
        self.owner = Some(Owner {
            replies: scope.replies,
            entry,
            conversation_id: scope.conversation_id,
        });
    }
}

impl Lifecycle {
    fn previous(&self) -> Option<Inbox> {
        let owner = self.owner.as_ref()?;
        let queues = owner.replies.as_ref()?.upgrade()?;
        Some(queues.get(owner.entry).clone())
    }

    pub(in crate::agent) fn transferred(
        &self,
        session: &mut crate::core::run_engine::agent::Session,
    ) -> Result<(), crate::Error> {
        if let Some(queue) = self.previous() {
            session.transfer_background(queue.drain()?)?;
        }
        Ok(())
    }
}

impl Drop for Lifecycle {
    fn drop(&mut self) {
        let Some(target) = self.previous() else {
            return;
        };
        let Some(active) = &self.pending else { return };
        let mut pending = std::mem::take(&mut *active.0.lock().unwrap_or_else(|e| e.into_inner()));
        target.0.lock().unwrap_or_else(|e| e.into_inner()).append(&mut pending);
    }
}
